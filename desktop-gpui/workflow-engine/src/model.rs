//! Version 1 workflow documents. Configuration and events can carry fields
//! from a newer installation. Preserve them on round trips.
use crate::WorkflowValue;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use studio_domain::Location;
fn object() -> Value {
    json!({})
}
fn optional_boolean<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(d)?.as_bool())
}
pub(crate) fn present_value<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<WorkflowValue>, D::Error> {
    WorkflowValue::deserialize(d).map(Some)
}
fn retry_delay() -> f64 {
    30.0
}
fn yes() -> bool {
    true
}
fn one() -> u64 {
    1
}
fn monday() -> Vec<u8> {
    vec![1]
}
fn week() -> Vec<u8> {
    (0..7).collect()
}
fn stop() -> String {
    "stop".into()
}
fn out() -> String {
    "out".into()
}
fn claude() -> String {
    "claude".into()
}
fn orchestrator() -> String {
    "orchestrator".into()
}
fn planned() -> String {
    "planned".into()
}
fn workflow() -> String {
    "Workflow".into()
}
fn days() -> String {
    "days".into()
}
fn nine() -> String {
    "09:00".into()
}
fn utc() -> String {
    "UTC".into()
}
fn eight() -> String {
    "08:00".into()
}
fn twenty() -> String {
    "20:00".into()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNode {
    pub id: String,
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub position: Point,
    #[serde(default = "object")]
    pub config: Value,
    #[serde(default = "stop")]
    pub on_error: String,
    #[serde(default)]
    pub retries: u64,
    #[serde(default = "retry_delay")]
    pub retry_delay: f64,
    #[serde(default)]
    pub notes: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
impl Default for WorkflowNode {
    fn default() -> Self {
        Self {
            id: String::new(),
            key: String::new(),
            kind: String::new(),
            title: String::new(),
            position: Default::default(),
            config: object(),
            on_error: stop(),
            retries: 0,
            retry_delay: retry_delay(),
            notes: String::new(),
            extra: Default::default(),
        }
    }
}
impl std::fmt::Debug for WorkflowNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkflowNode")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEdge {
    pub id: String,
    pub source: String,
    #[serde(default = "out")]
    pub source_port: String,
    pub target: String,
}
impl Default for WorkflowEdge {
    fn default() -> Self {
        Self {
            id: String::new(),
            source: String::new(),
            source_port: out(),
            target: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowGraph {
    #[serde(default)]
    pub nodes: Vec<WorkflowNode>,
    #[serde(default)]
    pub edges: Vec<WorkflowEdge>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Assistant {
    pub conversation_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDefinition {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub graph: WorkflowGraph,
    #[serde(default)]
    pub runs_on: String,
    #[serde(default = "yes")]
    pub elsewhere: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continue_on: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    #[serde(
        default,
        deserialize_with = "optional_boolean",
        skip_serializing_if = "Option::is_none"
    )]
    pub automatic: Option<bool>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Value,
    pub updated_by: Value,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
impl Default for WorkflowDefinition {
    fn default() -> Self {
        Self {
            name: String::new(),
            description: String::new(),
            graph: Default::default(),
            runs_on: String::new(),
            elsewhere: yes(),
            continue_on: None,
            assistant: None,
            automatic: None,
            created_at: String::new(),
            updated_at: String::new(),
            created_by: Value::Null,
            updated_by: Value::Null,
            extra: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(default = "claude")]
    pub provider: String,
    #[serde(default)]
    pub connection_id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
}
impl Default for AgentChoice {
    fn default() -> Self {
        Self {
            location: None,
            provider: claude(),
            connection_id: String::new(),
            model: String::new(),
            reasoning: String::new(),
            persistent: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDriverChoice {
    pub preferred: String,
    #[serde(default = "yes")]
    pub elsewhere: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continue_on: Option<Vec<String>>,
}
impl Default for RunDriverChoice {
    fn default() -> Self {
        Self {
            preferred: String::new(),
            elsewhere: yes(),
            continue_on: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReplyReference {
    pub conversation_id: String,
    pub message_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepOutput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub json: Option<WorkflowValue>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<ReplyReference>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunCommand {
    pub id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub driver: Option<RunDriverChoice>,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Confirmation {
    pub approve: String,
    pub reject: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunQuestion {
    pub id: String,
    pub revision: u64,
    pub status: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirm: Option<Confirmation>,
    pub created_at: String,
    pub questions: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunNote {
    pub id: String,
    pub revision: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default = "orchestrator")]
    pub author: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
}
impl Default for RunNote {
    fn default() -> Self {
        Self {
            id: String::new(),
            revision: 0,
            title: String::new(),
            text: String::new(),
            author: orchestrator(),
            updated_at: String::new(),
            deleted: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CommandJob {
    pub environment_id: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActivationFrom {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LoopProgress {
    pub items: Vec<WorkflowValue>,
    pub next: u64,
    pub done: u64,
    pub outputs: Vec<String>,
    pub parallel: bool,
    #[serde(default)]
    pub finished: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Activation {
    pub id: String,
    pub revision: u64,
    pub node_id: String,
    #[serde(default)]
    pub scope: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<StepOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<StepOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub attempts: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<CommandJob>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_for: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<ActivationFrom>,
    #[serde(rename = "loop", skip_serializing_if = "Option::is_none")]
    pub iteration: Option<LoopProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arrivals: Option<BTreeMap<String, StepOutput>>,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionTask {
    pub id: String,
    pub revision: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "planned")]
    pub status: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub result: String,
    pub created_at: String,
    pub updated_at: String,
}
impl Default for MissionTask {
    fn default() -> Self {
        Self {
            id: String::new(),
            revision: 0,
            title: String::new(),
            description: String::new(),
            status: planned(),
            depends_on: Vec::new(),
            phase: String::new(),
            result: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PendingMessage {
    pub text: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunAgent {
    pub conversation_id: String,
    pub revision: u64,
    pub role: String,
    #[serde(default)]
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    pub environment_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub reasoning: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external: Option<bool>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asking: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_until: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingMessage>,
    #[serde(default)]
    pub after: Vec<String>,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OrchestratorSession {
    pub conversation_id: String,
    pub environment_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    pub reason: String,
    #[serde(default)]
    pub turns: u64,
    #[serde(default)]
    pub failures: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunTimer {
    pub id: String,
    pub at: String,
    #[serde(default)]
    pub reason: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    pub at: String,
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildRun {
    pub run_id: String,
    pub revision: u64,
    #[serde(default)]
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(default = "yes")]
    pub wait: bool,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}
impl Default for ChildRun {
    fn default() -> Self {
        Self {
            run_id: String::new(),
            revision: 0,
            title: String::new(),
            activation_id: None,
            wait: yes(),
            status: String::new(),
            output: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunAlert {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub text: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Mission {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    pub orchestrator: AgentChoice,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workers: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionRef {
    pub id: String,
    pub revision: u64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunTrigger {
    pub node_id: String,
    pub kind: String,
    #[serde(default)]
    pub text: String,
    #[serde(
        default,
        deserialize_with = "present_value",
        skip_serializing_if = "Option::is_none"
    )]
    pub payload: Option<WorkflowValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ParentRun {
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct IdleReminder {
    pub count: u64,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleSlot {
    pub schedule_id: String,
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRun {
    pub mode: String,
    #[serde(default = "workflow")]
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub detail: String,
    pub created_at: String,
    pub updated_at: String,
    pub started_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    pub created_by: Value,
    pub driver: RunDriverChoice,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<DefinitionRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<RunTrigger>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub graph: WorkflowGraph,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mission: Option<Mission>,
    #[serde(default)]
    pub commands: Vec<RunCommand>,
    #[serde(default)]
    pub handled: Vec<String>,
    #[serde(default)]
    pub questions: Vec<RunQuestion>,
    #[serde(default)]
    pub notes: Vec<RunNote>,
    #[serde(default)]
    pub activations: Vec<Activation>,
    #[serde(default)]
    pub tasks: Vec<MissionTask>,
    #[serde(default)]
    pub agents: Vec<RunAgent>,
    #[serde(default)]
    pub sessions: Vec<OrchestratorSession>,
    #[serde(default)]
    pub timers: Vec<RunTimer>,
    #[serde(default)]
    pub inbox: Vec<InboxItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default)]
    pub children: Vec<ChildRun>,
    #[serde(default)]
    pub alerts: Vec<RunAlert>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<ParentRun>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle: Option<IdleReminder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<ScheduleSlot>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}
impl Default for WorkflowRun {
    fn default() -> Self {
        Self {
            mode: String::new(),
            title: workflow(),
            status: String::new(),
            detail: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            started_at: String::new(),
            ended_at: None,
            created_by: Value::Null,
            driver: Default::default(),
            definition: None,
            trigger: None,
            pending: None,
            inputs: BTreeMap::new(),
            graph: Default::default(),
            mission: None,
            commands: Default::default(),
            handled: Vec::new(),
            questions: Default::default(),
            notes: Default::default(),
            activations: Default::default(),
            tasks: Default::default(),
            agents: Default::default(),
            sessions: Default::default(),
            timers: Default::default(),
            inbox: Default::default(),
            output: None,
            children: Default::default(),
            alerts: Default::default(),
            parent: None,
            idle: None,
            slot: None,
            extra: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDoc {
    pub id: String,
    pub kind: String,
    pub revision: u64,
    pub updated_at: String,
    pub body: Value,
}
impl PartialEq for WorkflowDoc {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.kind == other.kind
            && self.revision == other.revision
            && self.updated_at == other.updated_at
            && crate::store::exact_equal(&self.body, &other.body)
    }
}
impl Clone for WorkflowDoc {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            kind: self.kind.clone(),
            revision: self.revision,
            updated_at: self.updated_at.clone(),
            body: crate::tree::copy(&self.body),
        }
    }
}
impl Drop for WorkflowDoc {
    fn drop(&mut self) {
        crate::tree::discard(self.body.take());
    }
}
impl std::fmt::Debug for WorkflowDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkflowDoc")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowEvent {
    pub seq: u64,
    pub at: String,
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub holder: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default = "days")]
    pub every: String,
    #[serde(default = "one")]
    pub interval: u64,
    #[serde(default = "nine")]
    pub at: String,
    #[serde(default = "monday")]
    pub days: Vec<u8>,
    #[serde(default = "utc")]
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}
impl Default for Schedule {
    fn default() -> Self {
        Self {
            id: String::new(),
            enabled: yes(),
            every: days(),
            interval: one(),
            at: nine(),
            days: monday(),
            timezone: utc(),
            since: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerHours {
    #[serde(default = "week")]
    pub days: Vec<u8>,
    #[serde(default = "eight")]
    pub from: String,
    #[serde(default = "twenty")]
    pub to: String,
    #[serde(default = "utc")]
    pub timezone: String,
}
impl Default for TriggerHours {
    fn default() -> Self {
        Self {
            days: week(),
            from: eight(),
            to: twenty(),
            timezone: utc(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SummarySchedule {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    pub every: String,
    pub interval: u64,
    pub at: String,
    pub days: Vec<u8>,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryTrigger {
    pub node_id: String,
    pub kind: String,
    #[serde(default = "object")]
    pub config: Value,
}
impl Default for SummaryTrigger {
    fn default() -> Self {
        Self {
            node_id: String::new(),
            kind: String::new(),
            config: object(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSummary {
    pub id: String,
    pub kind: String,
    pub revision: u64,
    pub updated_at: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default)]
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    #[serde(default)]
    pub questions: u64,
    #[serde(default)]
    pub running: u64,
    #[serde(default)]
    pub steps: u64,
    #[serde(default)]
    pub alerts: Vec<RunAlert>,
    #[serde(default)]
    pub conversations: Vec<String>,
    #[serde(default)]
    pub listed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continue_on: Option<Vec<String>>,
    #[serde(default)]
    pub schedules: Vec<SummarySchedule>,
    #[serde(default)]
    pub triggers: Vec<SummaryTrigger>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub looking: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OpenDoc {
    pub doc: WorkflowDoc,
    pub events: Vec<WorkflowEvent>,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowIndex {
    pub mode: String,
    pub summaries: BTreeMap<String, WorkflowSummary>,
    pub leases: BTreeMap<String, Lease>,
    pub watches: BTreeMap<String, WatchStatus>,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GraphIssue {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_id: Option<String>,
    pub message: String,
    pub blocking: bool,
}

impl WorkflowDoc {
    pub fn definition(&self) -> Result<WorkflowDefinition, String> {
        if self.kind != "definition" {
            return Err("Expected a saved workflow.".into());
        }
        let body: WorkflowDefinition = crate::tree::typed::decode(&self.body)?;
        body.validate()?;
        Ok(body)
    }
    pub fn run(&self) -> Result<WorkflowRun, String> {
        if self.kind != "run" {
            return Err("Expected a workflow run.".into());
        }
        let body: WorkflowRun = crate::tree::typed::decode(&self.body)?;
        body.validate()?;
        Ok(body)
    }
}
impl WorkflowNode {
    pub fn label(&self) -> &str {
        if self.title.is_empty() {
            &self.key
        } else {
            &self.title
        }
    }
}
impl WorkflowRun {
    pub fn active(&self) -> bool {
        matches!(self.status.as_str(), "running" | "paused")
    }
    pub fn background(&self) -> bool {
        self.parent.is_some()
            || self.created_by["kind"] == "workflow"
            || (self.mode != "dynamic" && self.created_by["kind"] == "agent")
    }
    pub fn automatic(&self) -> bool {
        matches!(
            self.created_by["kind"].as_str(),
            Some("schedule" | "trigger")
        )
    }
    pub fn owns(&self, agent: &RunAgent) -> bool {
        agent.external != Some(true) || self.mode != "dynamic"
    }
}
impl RunDriverChoice {
    pub fn may_continue(&self, id: &str) -> bool {
        self.elsewhere
            && self
                .continue_on
                .as_ref()
                .is_none_or(|allowed| allowed.iter().any(|v| v == id))
    }
}
impl WorkflowSummary {
    pub fn active(&self) -> bool {
        matches!(self.status.as_deref(), Some("running" | "paused"))
    }
}
