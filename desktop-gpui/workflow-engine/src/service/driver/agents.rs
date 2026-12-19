//! Provider steps preserve native chat/session identity. Successful replies
//! are referenced from the workflow, never copied into the log or document.
use super::*;
use studio_domain::{ABANDONED, COPIED, INTERRUPTED};

impl Driver {
    pub(super) fn target_chat<'a>(
        &self,
        host: &'a Host<'_>,
        index: usize,
        config: &Value,
    ) -> Option<&'a Chat> {
        let step = &self.run.activations[index];
        if config["target"] == "chat" {
            let id = self
                .templates(host)
                .render(text(&config["conversationId"]), step);
            return host.chat(id.trim());
        }
        let node = self
            .run
            .graph
            .nodes
            .iter()
            .find(|n| config["step"] == n.key)?;
        let source = latest(&self.run, &node.id, &step.scope, |a| {
            a.conversation_id.is_some()
        })?;
        host.chat(source.conversation_id.as_deref()?)
    }

    fn follows(&self, id: &str) -> bool {
        self.run.activations.iter().enumerate().any(|(i, a)| {
            a.conversation_id.as_deref() == Some(id)
                && self.node(i).is_some_and(|n| {
                    matches!(n.kind.as_str(), "agent" | "screen")
                        && text(&n.config["connectionId"]).is_empty()
                })
        })
    }

    fn pending_chat(&self, id: &str) -> bool {
        self.pending.values().any(|p| {
            self.activation_ids
                .get(&p.step)
                .is_some_and(|i| self.run.activations[*i].conversation_id.as_deref() == Some(id))
        })
    }

    fn give_way(&mut self, host: &Host<'_>, index: usize, chat: &Chat, limited: bool) -> bool {
        let current = &chat.settings;
        let stuck = match host.readiness(current, chat.location.as_ref()) {
            Ok(()) => limited || host.exhausted(current).is_some(),
            Err(failure) => failure.account,
        };
        if !stuck {
            return false;
        }
        let Some(id) = self.least_used(
            host,
            current,
            chat.location.as_ref(),
            current.connection_id.as_slice(),
        ) else {
            return false;
        };
        let next = Settings {
            connection_id: Some(id.clone()),
            ..current.clone()
        };
        if host.readiness(&next, chat.location.as_ref()).is_err() || host.exhausted(&next).is_some()
        {
            return false;
        }
        let step = self.update(index);
        step.conversation_id = Some(chat.id.clone());
        step.status = "running".into();
        step.reply_id = None;
        if limited {
            step.resume = Some(true);
        }
        self.request(
            index,
            "switchAccount",
            json!({"conversationId":chat.id,"connectionId":id}),
            StepOp::Switch { connection: id },
        );
        true
    }

    /// Both hosts publish the saved chat before answering the request. Announce
    /// only that switch, never a failed save or a stale reply from an older edit.
    pub(super) fn switched(
        &mut self,
        host: &Host<'_>,
        index: usize,
        connection: String,
    ) -> Result<(), String> {
        let chat = self.run.activations[index]
            .conversation_id
            .as_deref()
            .and_then(|id| host.chat(id))
            .filter(|c| c.settings.connection_id.as_ref() == Some(&connection))
            .ok_or("The chat’s account changed before the step could continue.")?;
        let title = if let Some(agent) = self
            .run
            .agents
            .iter_mut()
            .find(|a| a.conversation_id == chat.id)
        {
            agent.connection_id = Some(connection.clone());
            agent.revision += 1;
            agent.title.as_str()
        } else {
            self.label(index)
        };
        let message = format!("{title} continues on {}", host.account_name(&connection));
        self.event("account", message, Some(index));
        // The pending activation already spent its attempt. Readiness checks and
        // account changes leave the step's configured retry count untouched.
        let step = self.update(index);
        step.status = "queued".into();
        step.wait_for = Some("ready".into());
        Ok(())
    }

    pub(super) fn settle_agent(&mut self, id: &str, status: &str, wait: Option<String>) {
        let Some(agent) = self
            .run
            .agents
            .iter_mut()
            .find(|a| a.role == "step" && a.conversation_id == id)
        else {
            return;
        };
        if agent.status == status && agent.wait == wait {
            return;
        }
        agent.status = status.into();
        agent.revision += 1;
        agent.ended_at = (!matches!(status, "running" | "waiting")).then(|| iso(self.now));
        agent.wait = wait;
        self.change();
    }

    fn track_agent(
        &mut self,
        index: usize,
        id: String,
        title: &str,
        env: &str,
        settings: &Settings,
    ) {
        if let Some(existing) = self.run.agents.iter_mut().find(|a| a.conversation_id == id) {
            existing.revision += 1;
            existing.status = "running".into();
            existing.ended_at = None;
            existing.wait = None;
            existing.connection_id = settings.connection_id.clone();
            existing.activation_id = Some(self.run.activations[index].id.clone());
        } else {
            self.run.agents.push(RunAgent {
                conversation_id: id,
                revision: 1,
                role: "step".into(),
                title: title.into(),
                activation_id: Some(self.run.activations[index].id.clone()),
                environment_id: env.into(),
                connection_id: settings.connection_id.clone(),
                provider: settings.provider.id().into(),
                model: settings.model.clone(),
                status: "running".into(),
                started_at: iso(self.now),
                ..Default::default()
            });
        }
        self.change();
    }

    fn await_ready(
        &mut self,
        host: &Host<'_>,
        index: usize,
        settings: &Settings,
        location: Option<&Location>,
    ) -> bool {
        if let Err(blocked) = host.readiness(settings, location) {
            self.wait(index, "ready", blocked.reason, Some(self.now + 30_000));
            return false;
        }
        true
    }
    fn await_chat(&mut self, index: usize) {
        self.wait(
            index,
            "chat",
            "Waiting for its chat".into(),
            Some(self.now + 5_000),
        );
    }

    pub(super) fn start_agent(
        &mut self,
        host: &Host<'_>,
        index: usize,
        node: &WorkflowNode,
        config: &Value,
    ) -> Result<(), String> {
        let step = &self.run.activations[index];
        let screen = node.kind == "screen";
        let location = if let Some(value) = config.get("location") {
            studio_domain::decode::<Location>(value.clone())?
        } else {
            host.local_location()
        };
        let render = |key: &str| self.templates(host).render(text(&config[key]), step);
        let key = render("chatKey");
        let id = step.conversation_id.clone().or_else(|| {
            if !key.trim().is_empty() {
                return Some(keyed_chat_id(
                    self.run.definition.as_ref().map_or(&self.id, |d| &d.id),
                    &node.id,
                    key.trim(),
                ));
            }
            if config["chat"] == "continue" {
                return self
                    .run
                    .activations
                    .iter()
                    .rev()
                    .find(|a| {
                        a.id != step.id
                            && a.node_id == node.id
                            && a.scope == step.scope
                            && a.conversation_id.is_some()
                    })
                    .and_then(|a| a.conversation_id.clone());
            }
            None
        });
        let title = render("title");
        let task = if screen {
            let screen_title = render("screenTitle");
            let screen_id = render("screenId");
            let screen_title = if screen_title.is_empty() {
                &node.title
            } else {
                &screen_title
            };
            let update = if screen_id.is_empty() {
                String::new()
            } else {
                format!(", updating the screen whose id is {screen_id}")
            };
            format!(
                "Build an Agent Studio screen titled \"{screen_title}\" with save_screen{update}. It should: {}\n\nTest any actions with your own shell first. Reply with the screen's id.",
                render("spec")
            )
        } else {
            let mut prompt = render("prompt");
            if config["json"] == true && text(&config["schema"]).trim().is_empty() {
                prompt.push_str("\n\nReply with JSON only.");
            }
            prompt
        };
        let prompt = if step.resume == Some(true) {
            format!(
                "Your previous reply was interrupted before it finished. Continue the task below from where you stopped, checking what is already done first.\n\n{task}"
            )
        } else {
            task
        };
        if id.as_ref().is_some_and(|key| self.pending_chat(key)) {
            self.await_chat(index);
            return Ok(());
        }
        let existing = id.as_deref().and_then(|id| host.chat(id));
        let follows = text(&config["connectionId"]).is_empty();
        if let Some(chat) = existing
            && follows
            && !replying(chat)
            && self.give_way(host, index, chat, false)
        {
            return Ok(());
        }
        let provider = studio_domain::decode::<Provider>(config["provider"].clone())?;
        let mut chosen = !follows && config["connectionId"] != WORKFLOW_ACCOUNT;
        let mut settings = if let Some(chat) = existing {
            chat.settings.clone()
        } else {
            let mut settings = Settings {
                provider,
                model: text(&config["model"]).into(),
                reasoning: text(&config["reasoning"]).into(),
                instructions: text(&config["instructions"]).into(),
                ..Default::default()
            };
            if config["persistent"] == true && provider == Provider::Codex {
                settings.extra.insert("persistent".into(), true.into());
            }
            if !screen && config["json"] == true && !text(&config["schema"]).trim().is_empty() {
                settings
                    .extra
                    .insert("outputSchema".into(), config["schema"].clone());
            }
            settings.connection_id = if config["connectionId"] == WORKFLOW_ACCOUNT {
                let matched = self.workflow_account(host, provider, &location);
                chosen = matched.is_some();
                matched
            } else {
                string(&config["connectionId"])
            };
            if settings.connection_id.is_none() {
                settings.connection_id = self.least_used(host, &settings, Some(&location), &[]);
            }
            settings
        };
        let place = existing
            .and_then(|c| c.location.as_ref())
            .unwrap_or(&location);
        if !self.await_ready(host, index, &settings, Some(place)) {
            return Ok(());
        }
        if let Some(until) = host.exhausted(&settings) {
            let alternate = if !chosen && existing.is_none() {
                self.least_used(
                    host,
                    &settings,
                    Some(&location),
                    settings.connection_id.as_slice(),
                )
                .map(|id| Settings {
                    connection_id: Some(id),
                    ..settings.clone()
                })
            } else {
                None
            };
            if let Some(available) = alternate.filter(|s| {
                host.readiness(s, Some(&location)).is_ok() && host.exhausted(s).is_none()
            }) {
                settings = available;
            } else {
                let due = if follows && existing.is_some() {
                    until.min(self.now + 300_000)
                } else {
                    until
                };
                self.wait(
                    index,
                    "usage",
                    format!("Waiting for a usage reset at {}", clock(until)),
                    Some(due),
                );
                return Ok(());
            }
        }
        if existing.is_some_and(replying) {
            self.await_chat(index);
            return Ok(());
        }
        let id = id.unwrap_or_else(new_id);
        let step = self.update(index);
        step.conversation_id = Some(id.clone());
        step.reply_id = None;
        step.resume = None;
        self.track_agent(index, id.clone(), node.label(), place.target(), &settings);
        host.reserve(settings.connection_id.as_deref());
        let operation = StepOp::Chat {
            wait: true,
            steering: None,
        };
        if existing.is_some() {
            self.request(
                index,
                "sendToChat",
                json!({"conversationId":id,"text":prompt}),
                operation,
            );
        } else {
            let suffix = if title.is_empty() {
                node.label()
            } else {
                &title
            };
            let title = format!("{} · {suffix}", self.run.title);
            self.request(index,"startChat",json!({"id":id,"title":title,"location":location,"settings":settings,"text":prompt}),operation);
        }
        Ok(())
    }

    pub(super) fn message(
        &mut self,
        host: &Host<'_>,
        index: usize,
        config: &Value,
    ) -> Result<(), String> {
        let chat = self
            .target_chat(host, index, config)
            .ok_or("Its chat is not available.")?;
        let body = self
            .templates(host)
            .render(text(&config["text"]), &self.run.activations[index]);
        if self.pending_chat(&chat.id) {
            self.await_chat(index);
            return Ok(());
        }
        if !replying(chat) && self.follows(&chat.id) && self.give_way(host, index, chat, false) {
            return Ok(());
        }
        if !self.await_ready(host, index, &chat.settings, chat.location.as_ref()) {
            return Ok(());
        }
        let running = chat.messages.last().filter(|m| m.running());
        let steering = running.is_some_and(|m| {
            config["mode"] == "steer"
                || m.settings
                    .as_ref()
                    .is_some_and(|s| s.provider == Provider::Codex && s.flag("persistent"))
        });
        if running.is_some() && !steering {
            self.await_chat(index);
            return Ok(());
        }
        let wait = config["wait"] == true;
        let operation = StepOp::Chat {
            wait,
            steering: running.map(|m| m.id.clone()),
        };
        let step = self.update(index);
        step.conversation_id = Some(chat.id.clone());
        step.reply_id = None;
        if !steering {
            host.reserve(chat.settings.connection_id.as_deref());
        }
        self.request(
            index,
            if steering { "steerChat" } else { "sendToChat" },
            json!({"conversationId":chat.id,"text":body}),
            operation,
        );
        Ok(())
    }

    pub(super) fn reconcile_reply(&mut self, host: &Host<'_>, index: usize) {
        let step = &self.run.activations[index];
        let Some(chat) = step.conversation_id.as_deref().and_then(|id| host.chat(id)) else {
            return;
        };
        let Some(reply) = chat
            .messages
            .iter()
            .find(|m| Some(&m.id) == step.reply_id.as_ref())
        else {
            return;
        };
        if reply.status == Status::Running {
            return;
        }
        if reply.status == Status::Complete {
            let node = self.node(index);
            let screen = node.is_some_and(|n| n.kind == "screen");
            let agent = node.is_some_and(|n| n.kind == "agent");
            let data = if node.is_some_and(|n| n.config["json"] == true) && agent {
                reply_json(&reply.text())
            } else {
                None
            };
            self.settle_agent(&chat.id, "done", None);
            if screen {
                let last = reply.list("screens").last();
                let title = last
                    .and_then(|s| string(&s["id"]))
                    .unwrap_or_else(|| reply.text());
                self.finish(
                    host,
                    index,
                    StepOutput {
                        text: Some(title),
                        json: last.cloned(),
                        ..Default::default()
                    },
                    "out",
                );
            } else {
                if agent {
                    self.notify(
                        "releaseChat",
                        json!({"conversationId":chat.id,"closed":false}),
                    );
                }
                let reference = ReplyReference {
                    conversation_id: chat.id.clone(),
                    message_id: reply.id.clone(),
                };
                self.finish(
                    host,
                    index,
                    StepOutput {
                        reference: Some(reference),
                        json: data,
                        ..Default::default()
                    },
                    "out",
                );
            }
            return;
        }
        let error = reply.string("error");
        let lower = error.to_ascii_lowercase();
        if studio_usage::reply_usage_limit(reply).is_some()
            || ["usage limit", "rate limit", "hit your"]
                .iter()
                .any(|s| lower.contains(s))
        {
            if let Some(settings) = &reply.settings {
                self.refresh_usage(settings.connection_id.as_deref(), settings.provider);
                if self.follows(&chat.id) {
                    if chat.settings.connection_id != settings.connection_id {
                        self.resume_step(index);
                        return;
                    }
                    if self.give_way(host, index, chat, true) {
                        return;
                    }
                }
            }
            let until = reply
                .settings
                .as_ref()
                .and_then(|s| host.exhausted(s))
                .unwrap_or(self.now + 15 * 60_000);
            let waiting = format!("Waiting for a usage reset at {}", clock(until));
            self.settle_agent(&chat.id, "waiting", Some(waiting.clone()));
            self.wait(index, "usage", waiting, Some(until));
            self.update(index).resume = Some(true);
        } else if matches!(error, INTERRUPTED | ABANDONED | COPIED) {
            self.resume_step(index);
        } else if [
            "relay",
            "disconnected",
            "request expired",
            "will not be replayed",
            "no longer available",
            "connection lost",
        ]
        .iter()
        .any(|s| lower.contains(s))
        {
            if self.run.activations[index].wait_for.as_deref() != Some("reply") {
                self.wait(
                    index,
                    "reply",
                    "Waiting to hear from its computer".into(),
                    Some(self.now + 300_000),
                );
            }
        } else {
            let cancelled = reply.status == Status::Cancelled;
            let reason = if !error.is_empty() {
                error
            } else if cancelled {
                "Its reply was stopped."
            } else {
                "Its reply failed."
            };
            self.settle_agent(
                &chat.id,
                if cancelled { "stopped" } else { "failed" },
                Some(reason.into()),
            );
            self.fail(host, index, reason.into());
        }
    }
    fn resume_step(&mut self, index: usize) {
        let step = self.update(index);
        step.status = "queued".into();
        step.resume = Some(true);
    }

    /// A crash between a committed intent and the returned host id must not
    /// send twice. Recover a visible reply by conversation and start time.
    pub(super) fn recover(&mut self, host: &Host<'_>, index: usize) {
        let step = &self.run.activations[index];
        if let Some(id) = &step.child_run_id
            && let Some((_, child)) = host.catalogue.runs.get(id)
        {
            self.wait(index, "child", format!("Waiting for {}", child.title), None);
            return;
        }
        let since = step.started_at.as_deref().and_then(parse_time).unwrap_or(0);
        if let Some(id) = &step.conversation_id
            && let Some(chat) = host.chat(id)
            && let Some(reply) = chat.messages.iter().find(|m| {
                m.role == Role::Assistant && parse_time(&m.created_at).is_some_and(|at| at >= since)
            })
        {
            self.update(index).reply_id = Some(reply.id.clone());
            self.reconcile_reply(host, index);
            return;
        }
        if self.now.saturating_sub(since) < 30_000 {
            return;
        }
        let line =
            "The computer restarted before confirming this step. Check its result before retrying.";
        let step = self.update(index);
        step.status = "failed".into();
        step.error = Some(line.into());
        self.stop(host, line.into(), "failed");
    }

    pub(super) fn begin_child(
        &mut self,
        host: &Host<'_>,
        index: usize,
        config: &Value,
    ) -> Result<(), String> {
        let step = &self.run.activations[index];
        if let Some(child) = self.run.children.iter().find(|c| {
            c.activation_id.as_ref() == Some(&step.id)
                && matches!(c.status.as_str(), "running" | "paused")
        }) {
            self.wait(index, "child", format!("Waiting for {}", child.title), None);
            return Ok(());
        }
        let render = |v: &Value| self.templates(host).render(text(v), step);
        let driver = RunDriverChoice {
            preferred: host.local.into(),
            ..self.run.driver.clone()
        };
        let actor = json!({"kind":"workflow","runId":self.id});
        let mut run = if config["kind"] == "dynamic" {
            let goal = render(&config["goal"]).trim().to_owned();
            if goal.is_empty() {
                return Err("Its goal is empty.".into());
            }
            let location = config
                .get("location")
                .map(|value| studio_domain::decode::<Location>(value.clone()))
                .transpose()?;
            let mut orchestrator = AgentChoice {
                provider: text(&config["provider"]).into(),
                connection_id: text(&config["connectionId"]).into(),
                model: text(&config["model"]).into(),
                reasoning: text(&config["reasoning"]).into(),
                ..Default::default()
            };
            if orchestrator.connection_id == WORKFLOW_ACCOUNT {
                let provider = studio_domain::decode::<Provider>(config["provider"].clone())?;
                orchestrator.connection_id = self
                    .workflow_account(
                        host,
                        provider,
                        location.as_ref().unwrap_or(&host.local_location()),
                    )
                    .unwrap_or_default();
            }
            let mission = Mission {
                text: goal,
                location,
                orchestrator,
                workers: None,
            };
            new_mission(
                &render(&config["title"]),
                mission,
                driver,
                actor,
                self.now,
                None,
            )?
        } else {
            let doc = host
                .catalogue
                .definitions
                .get(text(&config["workflowId"]))
                .ok_or("That workflow no longer exists.")?;
            let inputs = config["inputs"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| (key.clone(), render(value)))
                .collect();
            static_run(doc, inputs, driver, actor, self.now, None)?
        };
        let child_id = step
            .child_run_id
            .clone()
            .filter(|id| !self.run.children.iter().any(|c| c.run_id == *id))
            .unwrap_or_else(new_id);
        run.parent = Some(ParentRun {
            run_id: self.id.clone(),
            activation_id: Some(step.id.clone()),
        });
        self.run.children.push(ChildRun {
            run_id: child_id.clone(),
            revision: 1,
            title: run.title.clone(),
            activation_id: Some(step.id.clone()),
            wait: config["wait"] == true,
            status: "running".into(),
            ..Default::default()
        });
        self.update(index).child_run_id = Some(child_id.clone());
        let id = self.register(index, StepOp::Child);
        self.effects.push(Effect::Create {
            id,
            child_id,
            run: Box::new(run),
        });
        Ok(())
    }
    pub(super) fn reconcile_child(&mut self, host: &Host<'_>, index: usize) {
        let step = &self.run.activations[index];
        let Some(child) = self.run.children.iter_mut().find(|c| {
            Some(&c.run_id) == step.child_run_id.as_ref()
                || (step.child_run_id.is_none() && c.activation_id.as_ref() == Some(&step.id))
        }) else {
            return;
        };
        let Some((_, known)) = host
            .catalogue
            .runs
            .get(&child.run_id)
            .filter(|(_, run)| !run.active())
        else {
            return;
        };
        child.status = known.status.clone();
        child.output = known.output.clone();
        child.revision += 1;
        if known.status == "completed" {
            let text = known.output.clone().unwrap_or_default();
            self.finish(
                host,
                index,
                StepOutput {
                    json: reply_json(&text),
                    text: Some(text),
                    ..Default::default()
                },
                "out",
            );
        } else {
            let status = if known.status == "failed" {
                "failed"
            } else {
                "stopped"
            };
            let detail = if known.detail.is_empty() {
                known.output.as_deref().unwrap_or_default()
            } else {
                &known.detail
            };
            self.fail(
                host,
                index,
                format!("{} {status}: {detail}", known.title).trim().into(),
            );
        }
    }
}
