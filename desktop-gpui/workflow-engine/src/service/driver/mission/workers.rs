use super::*;

impl Driver {
    fn worker(&mut self, i: usize) -> &mut RunAgent {
        self.change();
        let worker = &mut self.run.agents[i];
        worker.revision += 1;
        worker
    }

    pub(super) fn reconcile_workers(&mut self, host: &Host<'_>) {
        for i in 0..self.run.agents.len() {
            let agent = &self.run.agents[i];
            if agent.role == "orchestrator" || agent.status != "running" || agent.reply_id.is_none()
            {
                continue;
            }
            let Some(reply) = host.chat(&agent.conversation_id).and_then(|c| {
                c.messages
                    .iter()
                    .find(|m| Some(&m.id) == agent.reply_id.as_ref())
            }) else {
                continue;
            };
            if reply.status == Status::Running {
                continue;
            }
            let id = agent.conversation_id.clone();
            let title = agent.title.clone();
            let at = iso(self.now);
            if reply.status == Status::Complete {
                let queued = agent.pending.is_some();
                let release = !queued && agent.external != Some(true);
                let task = agent.task_id.clone();
                let worker = self.worker(i);
                worker.status = if queued { "waiting" } else { "done" }.into();
                worker.ended_at = (!queued).then_some(at);
                worker.wait = queued.then(|| "Sending your next message".into());
                worker.wait_until = None;
                self.inbox("agent", format!("Agent \"{title}\" ({id}) finished."));
                let item = self.run.inbox.last_mut().unwrap();
                item.conversation_id = Some(id.clone());
                item.message_id = Some(reply.id.clone());
                self.event("agent", format!("{title} finished"), None);
                let event = self.events.last_mut().unwrap();
                event.conversation_id = Some(id.clone());
                event.task_id = task;
                event.extra.insert("messageId".into(), json!(reply.id));
                if release {
                    self.notify("releaseChat", json!({"conversationId":id,"closed":false}));
                }
                continue;
            }
            let resume = || PendingMessage {
                text: agent_resume("Continue your task."),
                mode: "next".into(),
            };
            if limited(reply) {
                let settings = Settings {
                    provider: provider(&agent.provider).expect("validated provider"),
                    model: agent.model.clone(),
                    connection_id: agent.connection_id.clone(),
                    ..Default::default()
                };
                self.refresh_usage(settings.connection_id.as_deref(), settings.provider);
                let until = host.exhausted(&settings).unwrap_or(self.now + 15 * MINUTE);
                let time = clock(until);
                let worker = self.worker(i);
                worker.status = "waiting".into();
                worker.wait = Some(format!("Waiting for a usage reset at {time}"));
                worker.wait_until = Some(iso(until));
                worker.pending = Some(resume());
                self.event(
                    "usage",
                    format!("{title} waits for a usage reset at {time}"),
                    None,
                );
                self.events.last_mut().unwrap().conversation_id = Some(id);
                continue;
            }
            if interrupted(reply) {
                let worker = self.worker(i);
                worker.status = "waiting".into();
                worker.wait = Some("Interrupted; continuing".into());
                worker.pending = Some(resume());
                worker.wait_until = None;
                continue;
            }
            if lost(reply) {
                if agent.wait_until.is_none() {
                    let until = iso(self.now + 5 * MINUTE);
                    self.worker(i).wait_until = Some(until);
                } else if due(&agent.wait_until, self.now) {
                    let worker = self.worker(i);
                    worker.status = "waiting".into();
                    worker.wait = Some("Lost touch with its computer; continuing".into());
                    worker.wait_until = None;
                    worker.pending = Some(resume());
                }
                continue;
            }
            let cancelled = reply.status == Status::Cancelled;
            let error = reply.string("error");
            let error = if !error.is_empty() {
                error
            } else if cancelled {
                "Its reply was stopped."
            } else {
                "Its reply failed."
            };
            let status = if cancelled { "stopped" } else { "failed" };
            let worker = self.worker(i);
            worker.status = status.into();
            worker.wait = Some(error.into());
            worker.ended_at = Some(at);
            self.inbox(
                "agent",
                format!("Agent \"{title}\" ({id}) {status}: {error}"),
            );
            let item = self.run.inbox.last_mut().unwrap();
            item.conversation_id = Some(id.clone());
            item.message_id = Some(reply.id.clone());
            self.event("agent", format!("{title} {status}: {error}"), None);
            self.events.last_mut().unwrap().conversation_id = Some(id);
        }
    }

    pub(super) fn worker_wait(&mut self, i: usize, reason: String, until: u64) {
        let worker = self.worker(i);
        worker.wait = Some(reason);
        worker.wait_until = Some(iso(until));
    }
    pub(super) fn worker_started(
        &mut self,
        i: usize,
        reply: String,
        connection: Option<String>,
        sent: &PendingMessage,
    ) {
        let worker = self.worker(i);
        worker.status = "running".into();
        worker.reply_id = Some(reply);
        worker.connection_id = connection;
        worker.wait = None;
        worker.wait_until = None;
        worker.ended_at = None;
        if worker.pending.as_ref() == Some(sent) {
            worker.pending = None;
        }
        let title = worker.title.clone();
        let id = worker.conversation_id.clone();
        let env = worker.environment_id.clone();
        let task = worker.task_id.clone();
        self.event("agent", format!("{title} started"), None);
        let event = self.events.last_mut().unwrap();
        event.conversation_id = Some(id);
        event.environment_id = Some(env);
        event.task_id = task;
    }

    pub(super) fn start_waiting(&mut self, host: &Host<'_>) {
        for i in 0..self.run.agents.len() {
            let agent = &self.run.agents[i];
            if agent.role == "orchestrator"
                || agent.status != "waiting"
                || agent.pending.is_none()
                || !due(&agent.wait_until, self.now)
            {
                continue;
            }
            self.start_worker(host, i);
        }
    }

    pub(in crate::service::driver) fn start_worker(&mut self, host: &Host<'_>, i: usize) {
        let agent = &self.run.agents[i];
        let Some(pending) = agent.pending.clone() else {
            return;
        };
        if self.mission.busy(&agent.conversation_id) {
            return;
        }
        let id = agent.conversation_id.clone();
        let existing = host.chat(&id);
        // A restart may have happened after the host inserted the reply, before
        // its acknowledgement reached the driver. Reattach instead of sending twice.
        if agent.wait.as_deref() == Some("Starting")
            && agent.external != Some(true)
            && let Some(chat) = existing
            && let Some(reply) = chat
                .messages
                .last()
                .filter(|r| r.role == Role::Assistant && Some(&r.id) != agent.reply_id.as_ref())
            && chat
                .messages
                .iter()
                .rev()
                .find(|m| m.role == Role::User)
                .is_some_and(|m| m.text() == pending.text)
        {
            self.worker_started(
                i,
                reply.id.clone(),
                chat.settings.connection_id.clone(),
                &pending,
            );
            return;
        }
        if existing.is_some_and(replying) {
            if agent.wait.as_deref() != Some("Waiting for its reply to end") {
                self.worker(i).wait = Some("Waiting for its reply to end".into());
            }
            return;
        }
        let mut settings = existing.map_or_else(
            || {
                let mut settings = Settings {
                    provider: provider(&agent.provider).expect("validated provider"),
                    model: agent.model.clone(),
                    reasoning: agent.reasoning.clone(),
                    connection_id: agent.connection_id.clone(),
                    ..Default::default()
                };
                if agent.persistent == Some(true) && settings.provider == Provider::Codex {
                    settings.extra.insert("persistent".into(), true.into());
                }
                settings
            },
            |chat| chat.settings.clone(),
        );
        let location = existing
            .and_then(|c| c.location.clone())
            .or_else(|| agent.location.clone());
        let title = format!("{} · {}", self.run.title, agent.title);
        if existing.is_none() && settings.connection_id.is_none() {
            settings.connection_id = self.least_used(host, &settings, location.as_ref(), &[]);
        }
        if let Err(blocked) = host.readiness(&settings, location.as_ref()) {
            self.worker_wait(i, blocked.reason, self.now + 30_000);
            return;
        }
        if let Some(until) = host.exhausted(&settings) {
            let next = if existing.is_none() {
                self.least_used(
                    host,
                    &settings,
                    location.as_ref(),
                    settings.connection_id.as_slice(),
                )
                .map(|id| Settings {
                    connection_id: Some(id),
                    ..settings.clone()
                })
            } else {
                None
            };
            let Some(next) = next.filter(|other| {
                host.readiness(other, location.as_ref()).is_ok() && host.exhausted(other).is_none()
            }) else {
                self.worker_wait(
                    i,
                    format!("Waiting for a usage reset at {}", clock(until)),
                    until,
                );
                return;
            };
            settings = next;
        }
        let (method, args) = if existing.is_some() {
            (
                "sendToChat",
                json!({"conversationId":id,"text":pending.text}),
            )
        } else {
            let mut args = json!({"id":id,"title":title,"settings":settings,"text":pending.text});
            if let Some(location) = location {
                args["location"] = json!(location);
            }
            ("startChat", args)
        };
        let worker = self.worker(i);
        worker.connection_id = settings.connection_id.clone();
        worker.wait = Some("Starting".into());
        worker.wait_until = None;
        host.reserve(settings.connection_id.as_deref());
        self.dispatch_mission(
            &id,
            Action::Worker {
                connection: settings.connection_id,
                pending,
            },
            method,
            args,
        );
    }
}
