//! Dynamic orchestration. Keep transient requests separate from the 1.x durable
//! run so reopening another installation resumes the same workers and messages.
use super::*;
use std::collections::VecDeque;

mod sessions;
mod workers;

const MINUTE: u64 = 60_000;
const GATHER: u64 = 3_000;
const REMINDERS: &[u64] = &[1, 5, 15, 30, 60];

#[derive(Default)]
pub(super) struct Coordination {
    online: HashMap<String, bool>,
    pub requests: HashMap<String, Request>,
    pub recent: VecDeque<Value>,
}
impl Coordination {
    pub fn remember(&mut self, event: &WorkflowEvent) {
        // A short activity list for dynamic_state. The store retains every event.
        if self.recent.len() >= 50 {
            self.recent.pop_front();
        }
        self.recent
            .push_back(json!({"at":event.at,"kind":event.kind,"text":event.text}));
    }
    fn busy(&self, chat: &str) -> bool {
        self.requests.values().any(|r| r.conversation == chat)
    }
}
pub(super) struct Request {
    pub conversation: String,
    action: Action,
}
enum Action {
    Worker {
        connection: Option<String>,
        pending: PendingMessage,
    },
    Turn {
        opening: bool,
        inbox: HashSet<String>,
    },
    Switch(AccountSwitch),
}

fn due(at: &Option<String>, now: u64) -> bool {
    at.as_deref().and_then(parse_time).is_none_or(|t| t <= now)
}
fn provider(name: &str) -> Option<Provider> {
    Provider::ALL.into_iter().find(|p| p.id() == name)
}
fn limited(reply: &Message) -> bool {
    let error = reply.string("error").to_lowercase();
    studio_usage::reply_usage_limit(reply).is_some()
        || ["usage limit", "rate limit", "hit your"]
            .iter()
            .any(|line| error.contains(line))
}
fn interrupted(reply: &Message) -> bool {
    let error = reply.string("error").to_lowercase();
    [
        "interrupted when the app closed",
        "no longer running",
        "went on in the original",
    ]
    .iter()
    .any(|s| error.contains(s))
}
fn lost(reply: &Message) -> bool {
    let error = reply.string("error").to_lowercase();
    [
        "relay",
        "disconnected",
        "request expired",
        "will not be replayed",
        "no longer available",
        "connection lost",
    ]
    .iter()
    .any(|s| error.contains(s))
}

impl Driver {
    fn dispatch_mission(&mut self, chat: &str, action: Action, method: &'static str, args: Value) {
        let id = new_id();
        self.mission.requests.insert(
            id.clone(),
            Request {
                conversation: chat.into(),
                action,
            },
        );
        self.effects.push(Effect::Call { id, method, args });
    }

    pub(super) fn mission_reply(
        &mut self,
        host: &Host<'_>,
        request: Request,
        result: Result<Value, String>,
    ) {
        if !self.run.active() {
            return;
        }
        let reply_id = |response: Value| {
            string(&response["replyId"])
                .filter(|id| crate::validation::uuid(id))
                .ok_or("The chat did not return a reply id.".into())
        };
        let conversation = request.conversation;
        match request.action {
            Action::Worker {
                connection,
                pending,
            } => {
                let Some(index) = self
                    .run
                    .agents
                    .iter()
                    .position(|a| a.conversation_id == conversation && a.status == "waiting")
                else {
                    return;
                };
                match result.and_then(reply_id) {
                    Ok(reply) => self.worker_started(index, reply, connection, &pending),
                    Err(error) => self.worker_wait(index, error, self.now + MINUTE),
                }
            }
            Action::Turn { opening, inbox } => {
                let Some(index) = self
                    .run
                    .sessions
                    .iter()
                    .position(|s| s.conversation_id == conversation && s.ended_at.is_none())
                else {
                    return;
                };
                match result.and_then(reply_id) {
                    Ok(reply) => {
                        let session = &mut self.run.sessions[index];
                        session.reply_id = Some(reply);
                        session.retry_at = None;
                        if !opening {
                            session.turns += 1;
                        }
                        self.run.inbox.retain(|item| !inbox.contains(&item.id));
                        self.change();
                    }
                    Err(error) => {
                        self.run.sessions[index].retry_at = Some(iso(self.now + MINUTE));
                        self.event(
                            "error",
                            format!("The orchestrator could not be reached: {error}"),
                            None,
                        );
                    }
                }
            }
            Action::Switch(change) => {
                let Some(index) = self
                    .run
                    .sessions
                    .iter()
                    .position(|s| s.conversation_id == conversation && s.ended_at.is_none())
                else {
                    return;
                };
                match result.and_then(|_| change.committed(host.chat(&conversation))) {
                    Ok(_) => {
                        let to = change.connection_id;
                        self.run.sessions[index].connection_id = Some(to.clone());
                        self.run.sessions[index].retry_at = None;
                        if let Some(agent) = self
                            .run
                            .agents
                            .iter_mut()
                            .find(|a| a.conversation_id == conversation)
                        {
                            agent.connection_id = Some(to);
                            agent.revision += 1;
                        }
                        self.event(
                            "usage",
                            "The orchestrator continues on another account",
                            None,
                        );
                        if self.run.status == "running" {
                            self.send_turn(index, MISSION_RESUME.into(), false);
                        }
                    }
                    Err(error) => {
                        self.run.sessions[index].retry_at = Some(iso(self.now + MINUTE));
                        self.event("error", error, None);
                    }
                }
            }
        }
    }

    pub(super) fn tick_mission(&mut self, host: &Host<'_>) {
        if self.run.mission.is_none() {
            self.stop(
                host,
                "This dynamic workflow is missing its goal.".into(),
                "failed",
            );
            return;
        }
        self.observe_computers(host);
        self.reconcile_workers(host);
        self.observe_inbox(host);
        if self.run.status != "running" {
            return;
        }
        self.start_waiting(host);
        self.drive_session(host);
        self.mission_detail(host);
    }

    fn observe_computers(&mut self, host: &Host<'_>) {
        let mut used = BTreeMap::<String, Vec<String>>::new();
        for a in self
            .run
            .agents
            .iter()
            .filter(|a| matches!(a.status.as_str(), "running" | "waiting"))
        {
            used.entry(a.environment_id.clone())
                .or_default()
                .push(format!("\"{}\"", a.title));
        }
        for (id, titles) in used {
            let Some(online) = host.online(&id) else {
                continue;
            };
            if self
                .mission
                .online
                .insert(id.clone(), online)
                .is_none_or(|before| before == online)
            {
                continue;
            }
            let name = host.name(&id);
            let label = if online {
                format!("{name} is back online")
            } else {
                format!("{name} went offline")
            };
            let line = if online {
                format!("{label}.")
            } else {
                format!("{label}. Agents there wait for it: {}.", titles.join(", "))
            };
            self.inbox("computer", line);
            self.event("computer", label, None);
            self.events.last_mut().unwrap().environment_id = Some(id);
        }
    }

    fn observe_inbox(&mut self, host: &Host<'_>) {
        for i in 0..self.run.timers.len() {
            let timer = &mut self.run.timers[i];
            if timer.status != "pending" || parse_time(&timer.at).is_some_and(|at| at > self.now) {
                continue;
            }
            timer.status = "fired".into();
            let suffix = if timer.reason.is_empty() {
                String::new()
            } else {
                format!(" \"{}\"", timer.reason)
            };
            self.inbox("timer", format!("Timer{suffix} fired."));
        }
        for i in 0..self.run.questions.len() {
            let question = &self.run.questions[i];
            if question.source != "orchestrator" || question.status == "pending" {
                continue;
            }
            let key = format!("q:{}", question.id);
            if self.run.handled.contains(&key) {
                continue;
            }
            self.run.handled.push(key);
            let asked = question
                .questions
                .iter()
                .map(|q| text(&q["question"]))
                .collect::<Vec<_>>()
                .join(" / ");
            let line = if question.status == "cancelled" {
                format!("Your question \"{asked}\" was withdrawn.")
            } else {
                format!("The user answered \"{asked}\": {}", answer_text(question))
            };
            self.inbox("answer", line);
        }
        for i in 0..self.run.children.len() {
            let child = &mut self.run.children[i];
            if !matches!(child.status.as_str(), "running" | "paused") {
                continue;
            }
            let Some((_, known)) = host
                .catalogue
                .runs
                .get(&child.run_id)
                .filter(|(_, run)| !run.active())
            else {
                continue;
            };
            child.status = known.status.clone();
            child.output = known.output.clone();
            child.revision += 1;
            if child.wait {
                let output = child
                    .output
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map_or_else(String::new, |s| format!(" Its output:\n\n{s}"));
                let line = format!(
                    "Workflow \"{}\" ({}) {}.{output}",
                    child.title, child.run_id, child.status
                );
                self.inbox("workflow", line);
            }
            self.change();
        }
    }
    fn work_pending(&self) -> bool {
        self.run
            .agents
            .iter()
            .any(|a| a.role != "orchestrator" && matches!(a.status.as_str(), "waiting" | "running"))
            || self.run.questions.iter().any(|q| q.status == "pending")
            || self.run.timers.iter().any(|t| t.status == "pending")
            || self
                .run
                .children
                .iter()
                .any(|c| c.wait && matches!(c.status.as_str(), "running" | "paused"))
    }
    fn set_detail(&mut self, detail: String) {
        if self.run.detail != detail {
            self.run.detail = detail;
            self.change();
        }
    }
    fn mission_detail(&mut self, host: &Host<'_>) {
        let mut parts = vec![];
        if self
            .run
            .sessions
            .iter()
            .find(|s| s.ended_at.is_none())
            .and_then(|s| host.chat(&s.conversation_id))
            .is_some_and(replying)
        {
            parts.push("Orchestrator working".into());
        }
        let agents = |status: &str| {
            self.run
                .agents
                .iter()
                .filter(|a| a.role != "orchestrator" && a.status == status)
                .count()
        };
        let running = agents("running");
        let waiting = agents("waiting");
        if running > 0 {
            parts.push(format!(
                "{running} agent{} running",
                if running == 1 { "" } else { "s" }
            ));
        }
        if waiting > 0 {
            parts.push(format!("{waiting} waiting"));
        }
        if self.run.questions.iter().any(|q| q.status == "pending")
            || self.run.agents.iter().any(|a| a.asking.is_some())
        {
            parts.push("Waiting for your answer".into());
        }
        if !parts.is_empty()
            || !(self.run.detail.starts_with("Orchestrator:")
                || self.run.detail.starts_with("The orchestrator"))
        {
            self.set_detail(parts.join(" · "));
        }
    }
}
