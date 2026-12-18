//! Schema checks at service boundaries. Graph issues are separate so the editor can
//! save unfinished steps and graphs written by newer versions.
use crate::*;
use serde_json::Value;

const MAX_WIRE_INTEGER: u64 = (1 << 53) - 1;
pub const RUN_STATUSES: &[&str] = &["running", "paused", "completed", "failed", "stopped"];
pub const TASK_STATUSES: &[&str] = &[
    "planned",
    "running",
    "done",
    "failed",
    "blocked",
    "skipped",
    "cancelled",
];

fn nonempty(s: &str) -> bool {
    !s.is_empty()
}
pub(crate) fn uuid(s: &str) -> bool {
    studio_domain::uuid(s).is_ok()
}
fn optional_uuid(s: &Option<String>) -> bool {
    s.as_deref().is_none_or(uuid)
}
fn optional_time(s: &Option<String>) -> bool {
    s.as_deref().is_none_or(nonempty)
}
pub(crate) fn ids(v: &Option<Vec<String>>) -> bool {
    v.as_ref().is_none_or(|list| list.iter().all(|id| uuid(id)))
}
pub(crate) fn any_id(v: &Value) -> bool {
    v.as_str().is_some_and(|s| s.is_empty() || uuid(s))
}
pub(crate) fn actor(v: &Value) -> bool {
    match v["kind"].as_str() {
        Some("user") => v.get("environmentId").is_none_or(Value::is_string),
        Some("agent") => {
            v["conversationId"].as_str().is_some_and(uuid)
                && v.get("title").is_none_or(Value::is_string)
        }
        Some("workflow") => v["runId"].as_str().is_some_and(uuid),
        Some("schedule") => v["scheduleId"].is_string(),
        Some("trigger") => v["nodeId"].is_string() && v["trigger"].is_string(),
        _ => false,
    }
}
pub fn node_id_valid(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
pub fn node_key_valid(key: &str) -> bool {
    key.len() <= 64 && param_name(key)
}
impl WorkflowGraph {
    pub fn validate(&self) -> Result<(), String> {
        for n in &self.nodes {
            if !node_id_valid(&n.id) {
                return Err("Invalid step id.".into());
            }
            if !node_key_valid(&n.key) {
                return Err("Invalid step key.".into());
            }
            if n.kind.is_empty()
                || !n.position.x.is_finite()
                || !n.position.y.is_finite()
                || !n.config.is_object()
                || !matches!(n.on_error.as_str(), "stop" | "continue")
                || n.retries > MAX_WIRE_INTEGER
                || n.retry_delay < 0.0
                || !n.retry_delay.is_finite()
            {
                return Err("Invalid step.".into());
            }
        }
        for e in &self.edges {
            if e.id.is_empty()
                || e.source_port.is_empty()
                || !node_id_valid(&e.source)
                || !node_id_valid(&e.target)
            {
                return Err("Invalid connection.".into());
            }
        }
        Ok(())
    }
}
impl WorkflowDefinition {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("Name the workflow.".into());
        }
        if self.created_at.is_empty()
            || self.updated_at.is_empty()
            || !actor(&self.created_by)
            || !actor(&self.updated_by)
        {
            return Err("Invalid workflow details.".into());
        }
        if (!self.runs_on.is_empty() && !uuid(&self.runs_on)) || !ids(&self.continue_on) {
            return Err("Invalid workflow computer.".into());
        }
        if self
            .assistant
            .as_ref()
            .is_some_and(|assistant| !uuid(&assistant.conversation_id))
        {
            return Err("Invalid workflow chat.".into());
        }
        self.graph.validate()
    }
}
impl Schedule {
    pub fn valid(&self) -> bool {
        !self.id.is_empty()
            && matches!(self.every.as_str(), "minutes" | "hours" | "days" | "weeks")
            && self.interval > 0
            && clock_valid(&self.at)
            && self.days.iter().all(|&d| d < 7)
            && optional_time(&self.since)
    }
}
impl TriggerHours {
    pub fn valid(&self) -> bool {
        self.days.iter().all(|&d| d < 7) && clock_valid(&self.from) && clock_valid(&self.to)
    }
}
impl RunDriverChoice {
    pub fn valid(&self) -> bool {
        uuid(&self.preferred) && ids(&self.continue_on)
    }
}
impl RunCommand {
    pub fn valid(&self) -> bool {
        uuid(&self.id)
            && !self.at.is_empty()
            && matches!(
                self.kind.as_str(),
                "pause" | "resume" | "stop" | "retry" | "skip" | "driver"
            )
            && self.driver.as_ref().is_none_or(RunDriverChoice::valid)
    }
}
impl RunAlert {
    pub fn valid(&self) -> bool {
        (1..=64).contains(&self.id.len())
            && matches!(
                self.kind.as_str(),
                "question" | "notify" | "completed" | "failed"
            )
            && !self.at.is_empty()
    }
}
pub(crate) fn valid_location(l: &studio_domain::Location) -> bool {
    uuid(&l.computer_id) && uuid(&l.environment_id) && optional_uuid(&l.execution_environment_id)
}
pub(crate) fn valid_provider(provider: &str, reasoning: &str) -> bool {
    matches!(provider, "codex" | "claude" | "gemini")
        && matches!(
            reasoning,
            "" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra"
        )
}
impl AgentChoice {
    pub fn valid(&self) -> bool {
        self.location.as_ref().is_none_or(valid_location)
            && valid_provider(&self.provider, &self.reasoning)
            && (matches!(self.connection_id.as_str(), "" | WORKFLOW_ACCOUNT)
                || uuid(&self.connection_id))
    }
}
impl Mission {
    pub fn valid(&self) -> bool {
        !self.text.is_empty()
            && self.location.as_ref().is_none_or(valid_location)
            && self.orchestrator.valid()
            && self.workers.as_ref().is_none_or(|v| {
                studio_domain::decode::<AgentChoice>(v.clone()).is_ok_and(|a| a.valid())
            })
    }
}
impl StepOutput {
    fn valid(&self) -> bool {
        self.reference
            .as_ref()
            .is_none_or(|v| uuid(&v.conversation_id) && uuid(&v.message_id))
    }
}
impl Activation {
    fn valid(&self) -> bool {
        uuid(&self.id)
            && self.revision <= MAX_WIRE_INTEGER
            && node_id_valid(&self.node_id)
            && matches!(
                self.status.as_str(),
                "queued" | "running" | "waiting" | "done" | "failed" | "stopped" | "skipped"
            )
            && self.input.as_ref().is_none_or(StepOutput::valid)
            && self.output.as_ref().is_none_or(StepOutput::valid)
            && self.attempts <= MAX_WIRE_INTEGER
            && optional_uuid(&self.conversation_id)
            && optional_uuid(&self.reply_id)
            && self
                .job
                .as_ref()
                .is_none_or(|job| uuid(&job.id) && uuid(&job.environment_id))
            && optional_time(&self.wait_until)
            && self.wait_for.as_deref().is_none_or(|w| {
                matches!(
                    w,
                    "time"
                        | "retry"
                        | "usage"
                        | "ready"
                        | "question"
                        | "child"
                        | "reply"
                        | "chat"
                        | "merge"
                )
            })
            && optional_uuid(&self.question_id)
            && optional_uuid(&self.child_run_id)
            && self.iteration.as_ref().is_none_or(|p| {
                p.next <= MAX_WIRE_INTEGER
                    && p.done <= MAX_WIRE_INTEGER
                    && p.finished.iter().all(|&i| i <= MAX_WIRE_INTEGER)
            })
            && self
                .arrivals
                .as_ref()
                .is_none_or(|map| map.values().all(StepOutput::valid))
            && !self.created_at.is_empty()
            && optional_time(&self.started_at)
            && optional_time(&self.ended_at)
    }
}
pub(crate) fn answers_valid(answers: &[Value]) -> bool {
    answers.iter().all(|a| {
        a["id"].as_str().is_some_and(nonempty)
            && a["values"]
                .as_array()
                .is_some_and(|values| values.iter().all(Value::is_string))
    })
}
impl RunQuestion {
    pub fn valid(&self) -> bool {
        uuid(&self.id)
            && self.revision <= MAX_WIRE_INTEGER
            && matches!(self.status.as_str(), "pending" | "answered" | "cancelled")
            && matches!(self.source.as_str(), "step" | "orchestrator")
            && !self.created_at.is_empty()
            && optional_time(&self.answered_at)
            && self.answers.as_deref().is_none_or(answers_valid)
            && !self.questions.is_empty()
            && self.questions.iter().all(|q| {
                q["id"].as_str().is_some_and(nonempty)
                    && q["question"].as_str().is_some_and(nonempty)
                    && q.get("header").is_none_or(Value::is_string)
                    && q.get("multiSelect").is_none_or(Value::is_boolean)
                    && q.get("options").is_none_or(|items| {
                        items.as_array().is_some_and(|values| {
                            values.iter().all(|item| {
                                item["label"].as_str().is_some_and(nonempty)
                                    && item.get("description").is_none_or(Value::is_string)
                            })
                        })
                    })
            })
    }
}
impl RunAgent {
    fn valid(&self) -> bool {
        uuid(&self.conversation_id)
            && self.revision <= MAX_WIRE_INTEGER
            && matches!(self.role.as_str(), "orchestrator" | "worker" | "step")
            && uuid(&self.environment_id)
            && optional_uuid(&self.connection_id)
            && valid_provider(&self.provider, &self.reasoning)
            && self.location.as_ref().is_none_or(valid_location)
            && matches!(
                self.status.as_str(),
                "waiting" | "running" | "done" | "failed" | "stopped" | "lost"
            )
            && optional_time(&self.wait_until)
            && optional_uuid(&self.reply_id)
            && self
                .pending
                .as_ref()
                .is_none_or(|p| matches!(p.mode.as_str(), "next" | "steer"))
            && self.after.iter().all(|id| uuid(id))
            && !self.started_at.is_empty()
            && optional_time(&self.ended_at)
    }
}
impl OrchestratorSession {
    fn valid(&self) -> bool {
        uuid(&self.conversation_id)
            && uuid(&self.environment_id)
            && optional_uuid(&self.connection_id)
            && !self.started_at.is_empty()
            && optional_time(&self.ended_at)
            && matches!(
                self.reason.as_str(),
                "start" | "driver" | "failure" | "account" | "restart"
            )
            && self.turns <= MAX_WIRE_INTEGER
            && self.failures <= MAX_WIRE_INTEGER
            && optional_time(&self.retry_at)
            && optional_uuid(&self.reply_id)
    }
}
impl InboxItem {
    fn valid(&self) -> bool {
        !self.id.is_empty()
            && !self.at.is_empty()
            && matches!(
                self.kind.as_str(),
                "agent"
                    | "answer"
                    | "timer"
                    | "computer"
                    | "note"
                    | "command"
                    | "usage"
                    | "user"
                    | "workflow"
                    | "reminder"
            )
            && optional_uuid(&self.conversation_id)
            && optional_uuid(&self.message_id)
    }
}
impl WorkflowRun {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(self.mode.as_str(), "static" | "dynamic")
            || !RUN_STATUSES.contains(&self.status.as_str())
            || self.created_at.is_empty()
            || self.updated_at.is_empty()
            || self.started_at.is_empty()
            || !optional_time(&self.ended_at)
            || !actor(&self.created_by)
            || !self.driver.valid()
        {
            return Err("Invalid workflow run.".into());
        }
        if self
            .definition
            .as_ref()
            .is_some_and(|d| !uuid(&d.id) || d.revision > MAX_WIRE_INTEGER)
            || self
                .trigger
                .as_ref()
                .is_some_and(|t| !node_id_valid(&t.node_id) || t.kind.is_empty())
            || self
                .parent
                .as_ref()
                .is_some_and(|p| !uuid(&p.run_id) || !optional_uuid(&p.activation_id))
            || self
                .idle
                .as_ref()
                .is_some_and(|i| i.count > MAX_WIRE_INTEGER || i.at.is_empty())
            || self.slot.as_ref().is_some_and(|s| s.at.is_empty())
        {
            return Err("Invalid workflow source.".into());
        }
        self.graph.validate()?;
        if self.mission.as_ref().is_some_and(|m| !m.valid()) {
            return Err("Invalid dynamic workflow.".into());
        }
        if !self.commands.iter().all(RunCommand::valid) {
            return Err("Invalid workflow command.".into());
        }
        if !self.activations.iter().all(Activation::valid) {
            return Err("Invalid workflow step history.".into());
        }
        if !self.questions.iter().all(RunQuestion::valid) {
            return Err("Invalid workflow question.".into());
        }
        if !self.notes.iter().all(|n| {
            !n.id.is_empty()
                && n.revision <= MAX_WIRE_INTEGER
                && !n.updated_at.is_empty()
                && matches!(n.author.as_str(), "orchestrator" | "user" | "workflow")
        }) {
            return Err("Invalid workflow note.".into());
        }
        if !self.tasks.iter().all(|t| {
            !t.id.is_empty()
                && t.revision <= MAX_WIRE_INTEGER
                && TASK_STATUSES.contains(&t.status.as_str())
                && !t.created_at.is_empty()
                && !t.updated_at.is_empty()
        }) {
            return Err("Invalid workflow task.".into());
        }
        if !self.agents.iter().all(RunAgent::valid)
            || !self.sessions.iter().all(OrchestratorSession::valid)
        {
            return Err("Invalid workflow agent.".into());
        }
        if !self.timers.iter().all(|t| {
            !t.id.is_empty()
                && !t.at.is_empty()
                && !t.created_at.is_empty()
                && matches!(t.status.as_str(), "pending" | "fired" | "cancelled")
        }) {
            return Err("Invalid workflow timer.".into());
        }
        if !self.inbox.iter().all(InboxItem::valid) || !self.alerts.iter().all(RunAlert::valid) {
            return Err("Invalid workflow update.".into());
        }
        if !self.children.iter().all(|r| {
            uuid(&r.run_id)
                && r.revision <= MAX_WIRE_INTEGER
                && RUN_STATUSES.contains(&r.status.as_str())
        }) {
            return Err("Invalid child run.".into());
        }
        Ok(())
    }
}
impl WorkflowDoc {
    pub fn valid(&self) -> bool {
        uuid(&self.id)
            && matches!(self.kind.as_str(), "definition" | "run")
            && self.revision <= MAX_WIRE_INTEGER
            && !self.updated_at.is_empty()
            && self.body.is_object()
    }
}
