//! Orchestrator handover, usage waits, error-retry windows and idle reminders.
use super::*;

impl Driver {
    pub(in crate::service::driver) fn end_session(&mut self, index: usize, status: &str) {
        let session = &mut self.run.sessions[index];
        let at = iso(self.now);
        session.ended_at.get_or_insert_with(|| at.clone());
        if let Some(agent) = self.run.agents.iter_mut().find(|a| {
            a.conversation_id == session.conversation_id
                && matches!(a.status.as_str(), "running" | "waiting")
        }) {
            agent.status = status.into();
            agent.ended_at = Some(at);
            agent.revision += 1;
        }
        self.change();
    }
    pub(super) fn drive_session(&mut self, host: &Host<'_>) {
        for i in 0..self.run.sessions.len() {
            let session = &self.run.sessions[i];
            if session.environment_id != host.local && session.ended_at.is_none() {
                self.end_session(i, "done");
            }
        }
        let Some(i) = self
            .run
            .sessions
            .iter()
            .position(|s| s.ended_at.is_none() && s.environment_id == host.local)
        else {
            self.start_session(host);
            return;
        };
        let session = &self.run.sessions[i];
        let id = session.conversation_id.clone();
        if self.mission.busy(&id) {
            return;
        }
        let Some(chat) = host.chat(&id) else {
            if parse_time(&session.started_at)
                .is_some_and(|at| self.now.saturating_sub(at) < 2 * MINUTE)
            {
                return;
            }
            self.end_session(i, "done");
            self.start_session(host);
            return;
        };
        if replying(chat)
            || session
                .reply_id
                .as_ref()
                .is_some_and(|reply| !chat.messages.iter().any(|m| m.id == *reply))
            || !due(&session.retry_at, self.now)
        {
            return;
        }
        if let Some(last) = chat.messages.last().filter(|m| m.role == Role::Assistant) {
            if last.status != Status::Complete {
                if limited(last) {
                    let settings = &chat.settings;
                    // A saved switch can outlive this driver or arrive while paused.
                    // Resume on the replacement instead of switching straight back.
                    if last
                        .settings
                        .as_ref()
                        .is_some_and(|before| before.connection_id != settings.connection_id)
                        && host.readiness(settings, chat.location.as_ref()).is_ok()
                        && host.exhausted(settings).is_none()
                    {
                        self.send_turn(i, MISSION_RESUME.into(), false);
                        return;
                    }
                    self.refresh_usage(settings.connection_id.as_deref(), settings.provider);
                    let next = self
                        .least_used(
                            host,
                            settings,
                            chat.location.as_ref(),
                            settings.connection_id.as_slice(),
                        )
                        .map(|id| Settings {
                            connection_id: Some(id),
                            ..settings.clone()
                        });
                    if let Some(other) = next.filter(|s| {
                        host.readiness(s, chat.location.as_ref()).is_ok()
                            && host.exhausted(s).is_none()
                    }) {
                        let to = other.connection_id.expect("chosen connection");
                        self.change();
                        let change = AccountSwitch::new(chat, to);
                        let args = json!(change);
                        self.dispatch_mission(&id, Action::Switch(change), "switchAccount", args);
                        return;
                    }
                    if self.run.sessions[i].retry_at.is_none() {
                        let until = host.exhausted(settings).unwrap_or(self.now + 15 * MINUTE);
                        let reason = format!(
                            "The orchestrator waits for a usage reset at {}",
                            clock(until)
                        );
                        self.event("usage", &reason, None);
                        self.set_detail(reason);
                        self.run.sessions[i].retry_at = Some(iso(until));
                        return;
                    }
                    self.run.sessions[i].retry_at = None;
                    self.send_turn(i, MISSION_RESUME.into(), false);
                    return;
                }
                if interrupted(last) {
                    self.send_turn(i, MISSION_RESUME.into(), false);
                    return;
                }
                if last.status == Status::Error {
                    if session.retry_at.is_none() {
                        let failures = session.failures.saturating_add(1);
                        self.run.sessions[i].failures = failures;
                        if failures >= 3 {
                            self.end_session(i, "failed");
                            self.event(
                                "session",
                                "The orchestrator failed three times; starting a new session",
                                None,
                            );
                        } else {
                            self.run.sessions[i].retry_at =
                                Some(iso(self.now + 30_000 * 4u64.pow((failures - 1) as u32)));
                            self.change();
                        }
                        return;
                    }
                    self.run.sessions[i].retry_at = None;
                    self.send_turn(i, mission_retry(last.string("error")), false);
                    return;
                }
            } else if session.failures > 0 {
                self.run.sessions[i].failures = 0;
                self.change();
            }
        }
        if !self.run.inbox.is_empty() {
            let oldest = self
                .run
                .inbox
                .iter()
                .filter_map(|item| parse_time(&item.at))
                .min()
                .unwrap_or(0);
            if self.now.saturating_sub(oldest) < GATHER && self.run.inbox.len() < 8 {
                return;
            }
            let message = self.mission_update(host);
            self.run.idle = None;
            self.send_turn(i, message, true);
            return;
        }
        if self.work_pending() {
            if self.run.idle.take().is_some() {
                self.change();
            }
            return;
        }
        if let Some(reminder) = &self.run.idle {
            if parse_time(&reminder.at).is_some_and(|at| at > self.now) {
                return;
            }
            let count = reminder.count.saturating_add(1);
            let offset = REMINDERS[(count as usize).min(REMINDERS.len() - 1)];
            self.run.idle = Some(IdleReminder {
                count,
                at: iso(self.now + offset * MINUTE),
            });
            if count == 3 {
                self.alert("notify", "The workflow has nothing in progress.");
            }
            self.send_turn(i, mission_reminder(count), false);
        } else {
            self.run.idle = Some(IdleReminder {
                count: 0,
                at: iso(self.now + REMINDERS[0] * MINUTE),
            });
            self.change();
        }
    }

    pub(super) fn send_turn(&mut self, i: usize, text: String, reads_inbox: bool) {
        let id = self.run.sessions[i].conversation_id.clone();
        let inbox = if reads_inbox {
            self.run.inbox.iter().map(|item| item.id.clone()).collect()
        } else {
            HashSet::new()
        };
        self.change();
        // Leave the inbox in the committed body until the host confirms the
        // reply id. A concurrent message or a failed send must not lose items.
        self.dispatch_mission(
            &id,
            Action::Turn {
                opening: false,
                inbox,
            },
            "sendToChat",
            json!({"conversationId":id,"text":text}),
        );
    }

    fn start_session(&mut self, host: &Host<'_>) {
        let mission = self.run.mission.as_ref().expect("mission checked");
        let choice = &mission.orchestrator;
        let location = mission
            .location
            .as_ref()
            .filter(|l| host.owner(l.target()) == host.local)
            .cloned()
            .unwrap_or_else(|| host.local_location());
        let own = host
            .fleet()
            .connection(&choice.connection_id)
            .filter(|c| host.owner(&c.environment_id) == host.local);
        let mut settings = Settings {
            provider: provider(&choice.provider).expect("validated provider"),
            model: choice.model.clone(),
            reasoning: choice.reasoning.clone(),
            instructions: ORCHESTRATOR_INSTRUCTIONS.into(),
            connection_id: own.map(|c| c.id.clone()),
            ..Default::default()
        };
        if settings.connection_id.is_none() {
            settings.connection_id = self.least_used(host, &settings, Some(&location), &[]);
        }
        if let Err(blocked) = host.readiness(&settings, Some(&location)) {
            self.set_detail(format!("Orchestrator: {}", blocked.reason));
            return;
        }
        if let Some(until) = host.exhausted(&settings) {
            self.set_detail(format!(
                "The orchestrator waits for a usage reset at {}",
                clock(until)
            ));
            return;
        }
        let number = self.run.sessions.len() + 1;
        let id = new_id();
        let reason = match self.run.sessions.last() {
            None => "start",
            Some(s) if s.environment_id != host.local => "driver",
            Some(s) if s.failures >= 3 => "failure",
            _ => "restart",
        };
        self.run.sessions.push(OrchestratorSession {
            conversation_id: id.clone(),
            environment_id: host.local.into(),
            connection_id: settings.connection_id.clone(),
            reason: reason.into(),
            turns: 1,
            started_at: iso(self.now),
            ..Default::default()
        });
        self.run.agents.push(RunAgent {
            conversation_id: id.clone(),
            role: "orchestrator".into(),
            title: format!("Orchestrator {number}"),
            environment_id: host.local.into(),
            connection_id: settings.connection_id.clone(),
            status: "running".into(),
            revision: 1,
            provider: settings.provider.id().into(),
            model: settings.model.clone(),
            reasoning: settings.reasoning.clone(),
            started_at: iso(self.now),
            ..Default::default()
        });
        self.event(
            "session",
            format!(
                "Orchestrator session {number} started on {}",
                host.name(host.local)
            ),
            None,
        );
        let event = self.events.last_mut().unwrap();
        event.conversation_id = Some(id.clone());
        event.environment_id = Some(host.local.into());
        let include: &[&str] =
            if number > 1 || !self.run.tasks.is_empty() || !self.run.notes.is_empty() {
                &[
                    "plan",
                    "agents",
                    "notes",
                    "questions",
                    "timers",
                    "computers",
                    "accounts",
                ]
            } else {
                &["computers", "accounts"]
            };
        let state = serde_json::to_string_pretty(&self.mission_state(host, include)).expect("JSON");
        let text = mission_brief(&self.run, number, &state);
        let title = if number > 1 {
            format!("{} · Orchestrator {number}", self.run.title)
        } else {
            format!("{} · Orchestrator", self.run.title)
        };
        host.reserve(settings.connection_id.as_deref());
        let inbox = self.run.inbox.iter().map(|item| item.id.clone()).collect();
        self.dispatch_mission(&id,Action::Turn{opening:true,inbox},"startChat",
            json!({"id":id,"title":title,"location":location,"settings":settings,"text":text,"mission":{"runId":self.id,"role":"orchestrator"}}));
    }
}
