//! The documents of workflows (docs/WORKFLOWS.md), as src/lib/workflow-model.ts reads and writes them:
//! a saved workflow, its graph of steps and their settings, a run and all it keeps, and the summary
//! lists show. What a document may hold, and what is filled in where it leaves something out, are the
//! window's zod schemas, which `workflow.schema.json` is written from (src/lib/workflow-schema.test.ts);
//! the types here only give what passed them names. Change both together.
use super::js;
use crate::{
    relay_sync::{
        json::{list, text},
        schema::{compile, Rule},
    },
    sends::places::Place,
};
use jiff::{tz::TimeZone, Timestamp};
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::OnceLock,
};

/// How many of its latest alerts a run keeps for devices to show; each shows them once.
pub const KEPT_ALERTS: usize = 20;
/// An account choice that follows the workflow's own chat: the account of the orchestrator of the
/// dynamic workflow that started the run, else of the workflow's assistant, connected where the
/// agent runs.
pub const WORKFLOW_ACCOUNT: &str = "workflow";

// ---- The schemas ---------------------------------------------------------------------------------

struct Schemas {
    documents: HashMap<String, Rule>,
    configs: HashMap<String, Rule>,
    tools: HashMap<String, Rule>,
}

fn schemas() -> &'static Schemas {
    static SCHEMAS: OnceLock<Schemas> = OnceLock::new();
    SCHEMAS.get_or_init(|| {
        let all: Value = serde_json::from_str(include_str!("workflow.schema.json"))
            .expect("the workflow schemas are JSON");
        let each = |schemas: &Value| -> HashMap<String, Rule> {
            let schemas = schemas.as_object().into_iter().flatten();
            schemas
                .map(|(name, schema)| {
                    let rule = compile(schema);
                    (name.clone(), rule.expect("the workflow schemas compile"))
                })
                .collect()
        };
        let mut documents = all.clone();
        if let Some(documents) = documents.as_object_mut() {
            documents.remove("configs");
            documents.remove("tools");
        }
        Schemas {
            documents: each(&documents),
            configs: each(&all["configs"]),
            tools: each(&all["tools"]),
        }
    })
}

/// `value` as the window's schema `rule` parses it, or where it breaks it.
fn read<T: DeserializeOwned>(rule: &Rule, value: &Value) -> Result<T, String> {
    if let Some(problem) = rule.check(value, &mut Vec::new()) {
        return Err(problem);
    }
    serde_json::from_value(rule.parsed(value)).map_err(|error| error.to_string())
}

/// A document, or a part of one, by the schema of its name.
pub fn document<T: DeserializeOwned>(name: &str, value: &Value) -> Result<T, String> {
    let rule = schemas().documents.get(name).ok_or("Unknown document")?;
    read(rule, value)
}

/// Reads a run body, filling in what a release that wrote it may have left out.
pub fn read_run(body: &Value) -> Option<Run> {
    document("run", body).ok()
}

/// Reads a saved workflow. A name is trimmed, and a pause that does not read counts as none, as the
/// window's schema has both.
pub fn read_definition(body: &Value) -> Option<Definition> {
    let mut body = body.clone();
    let fields = body.as_object_mut()?;
    if let Some(Value::String(name)) = fields.get_mut("name") {
        *name = js::trim(name).to_owned();
    }
    if fields
        .get("automatic")
        .is_some_and(|value| !value.is_boolean())
    {
        fields.remove("automatic");
    }
    document("definition", &body).ok()
}

/// Where the settings of a trigger's days and hours do not read, they are left out rather than lose
/// the rest of its settings.
fn without_unread_hours(config: &Value, rule: &Rule) -> Option<Value> {
    let hours = config.get("hours")?;
    let reads = rule
        .property("hours")
        .is_none_or(|rule| rule.check(hours, &mut Vec::new()).is_none());
    if reads {
        return None;
    }
    let mut config = config.clone();
    config.as_object_mut()?.remove("hours");
    Some(config)
}

/// The settings a step of type `kind` wrote, parsed as the window's schema parses them, or where
/// they break it.
pub fn parsed_config(kind: &str, config: &Value) -> Option<Result<Value, String>> {
    let rule = schemas().configs.get(kind)?;
    let kept = without_unread_hours(config, rule);
    let config = kept.as_ref().unwrap_or(config);
    Some(match rule.check(config, &mut Vec::new()) {
        Some(problem) => Err(problem),
        None => Ok(rule.parsed(config)),
    })
}

/// A step's settings with defaults, or the defaults when its settings no longer fit (`nodeConfig`).
pub fn config<T: DeserializeOwned + Default>(node: &Node, kind: &str) -> T {
    let written = Value::Object(node.config.clone());
    let parsed = match parsed_config(kind, &written) {
        Some(Ok(parsed)) => parsed,
        Some(Err(_)) => parsed_config(kind, &Value::Object(Map::new()))
            .and_then(Result::ok)
            .unwrap_or_default(),
        None => return T::default(),
    };
    serde_json::from_value(parsed).unwrap_or_default()
}

/// A trigger's settings of one kind, as a summary carries them.
pub fn trigger_config<T: DeserializeOwned + Default>(kind: &str, config: &Map<String, Value>) -> T {
    schemas()
        .configs
        .get("start")
        .and_then(|rule| rule.property(kind))
        .and_then(|rule| read(rule, &Value::Object(config.clone())).ok())
        .unwrap_or_default()
}

/// Days and hours as written, with a zone filled in where they name none (`hoursSchema`).
pub fn read_hours(value: &Value) -> Option<Hours> {
    let rule = schemas().configs.get("start")?.property("hours")?;
    read(rule, value).ok()
}

/// What an agent's tool call gives, by the tool's schema: the texts `trimmed` names without the
/// spaces around them, as the window's schemas trim them first.
pub fn taken<T: DeserializeOwned>(
    tool: &str,
    input: &Value,
    trimmed: &[&str],
) -> Result<T, String> {
    let mut input = match input {
        Value::Null => Value::Object(Map::new()),
        input => input.clone(),
    };
    for name in trimmed {
        if let Some(Value::String(text)) = input.get_mut(*name) {
            *text = js::trim(text).to_owned();
        }
    }
    let rule = schemas().tools.get(tool).ok_or("Unknown tool")?;
    read(rule, &input).map_err(|problem| format!("Invalid {tool} input: {problem}"))
}

// ---- Words ---------------------------------------------------------------------------------------

macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $word:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
        pub enum $name {
            $(#[serde(rename = $word)] $variant),*
        }
        impl $name {
            pub fn word(self) -> &'static str {
                match self { $(Self::$variant => $word),* }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str(self.word())
            }
        }
    };
}

words!(Mode { Static = "static", Dynamic = "dynamic" });
words!(RunStatus {
    Running = "running", Paused = "paused", Completed = "completed", Failed = "failed",
    Stopped = "stopped",
});
words!(Stage {
    Queued = "queued", Running = "running", Waiting = "waiting", Done = "done",
    Failed = "failed", Stopped = "stopped", Skipped = "skipped",
});
words!(
    /// What a waiting step waits for.
    WaitFor {
        Time = "time", Retry = "retry", Usage = "usage", Ready = "ready", Question = "question",
        Child = "child", Reply = "reply", Chat = "chat", Merge = "merge",
    }
);
words!(Role { Orchestrator = "orchestrator", Worker = "worker", Step = "step" });
words!(AgentStatus {
    Waiting = "waiting", Running = "running", Done = "done", Failed = "failed",
    Stopped = "stopped", Lost = "lost",
});
words!(TaskStatus {
    Planned = "planned", Running = "running", Done = "done", Failed = "failed",
    Blocked = "blocked", Skipped = "skipped", Cancelled = "cancelled",
});
words!(QuestionStatus { Pending = "pending", Answered = "answered", Cancelled = "cancelled" });
words!(Asker { Step = "step", Orchestrator = "orchestrator" });
words!(TimerStatus { Pending = "pending", Fired = "fired", Cancelled = "cancelled" });
words!(InboxKind {
    Agent = "agent", Answer = "answer", Timer = "timer", Computer = "computer", Note = "note",
    Command = "command", Usage = "usage", User = "user", Workflow = "workflow",
    Reminder = "reminder",
});
words!(SessionReason {
    Start = "start", Driver = "driver", Failure = "failure", Account = "account",
    Restart = "restart",
});
words!(AlertKind {
    Question = "question", Notify = "notify", Completed = "completed", Failed = "failed",
});
words!(CommandKind {
    Pause = "pause", Resume = "resume", Stop = "stop", Retry = "retry", Skip = "skip",
    Driver = "driver",
});
words!(Author { Orchestrator = "orchestrator", User = "user", Workflow = "workflow" });
words!(TriggerKind {
    Manual = "manual", Schedule = "schedule", Chat = "chat", Workflow = "workflow",
    Webhook = "webhook", Computer = "computer", Usage = "usage", Watch = "watch",
});
words!(DocKind { Definition = "definition", Run = "run" });
words!(OnError { Stop = "stop", Continue = "continue" });
words!(Every { Minutes = "minutes", Hours = "hours", Days = "days", Weeks = "weeks" });
words!(Overlap { Parallel = "parallel", Skip = "skip", Queue = "queue" });
words!(Shell { Bash = "bash", Powershell = "powershell" });
words!(Target { Step = "step", Chat = "chat" });
words!(Reads { Reply = "reply", Messages = "messages", Chat = "chat" });
words!(Delivery { Next = "next", Steer = "steer" });

impl RunStatus {
    /// Whether a run in this state goes on, or may (`runActive`).
    pub fn active(self) -> bool {
        matches!(self, Self::Running | Self::Paused)
    }
}
impl Stage {
    /// Whether a step in this state has not ended.
    pub fn open(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Waiting)
    }
}
impl AgentStatus {
    pub fn live(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }
}
impl TriggerKind {
    /// What each kind of trigger is called on its step (`triggerLabels`).
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Schedule => "Schedule",
            Self::Chat => "Chat",
            Self::Workflow => "Workflow ends",
            Self::Webhook => "Webhook",
            Self::Computer => "Computer",
            Self::Usage => "Usage reset",
            Self::Watch => "Watch",
        }
    }
}

// ---- Documents -----------------------------------------------------------------------------------

/// Any value there is, `null` included, which `Option` alone would read as none.
fn present<'de, D: Deserializer<'de>>(json: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(json).map(Some)
}

/// A number that may have a fraction, written without one where it has none, as the window does.
fn plain<S: Serializer>(value: &f64, json: S) -> Result<S::Ok, S::Error> {
    const SAFE: f64 = 9_007_199_254_740_992.0;
    if value.fract() == 0.0 && value.abs() < SAFE {
        json.serialize_i64(*value as i64)
    } else {
        json.serialize_f64(*value)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Position {
    #[serde(serialize_with = "plain")]
    pub x: f64,
    #[serde(serialize_with = "plain")]
    pub y: f64,
}

/// A step. Its settings stay as written, so a step of a newer release survives here; they are read
/// through `config`, which fills in defaults.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub position: Position,
    pub config: Map<String, Value>,
    /// What a failure does when no step follows the error port.
    pub on_error: OnError,
    pub retries: u64,
    #[serde(serialize_with = "plain")]
    pub retry_delay: f64,
    pub notes: String,
}

impl Node {
    /// What the step is called: its title, or its key without one.
    pub fn name(&self) -> &str {
        if self.title.is_empty() {
            &self.key
        } else {
            &self.title
        }
    }
    /// Whether the step starts a chat with an agent.
    pub fn agent_like(&self) -> bool {
        matches!(self.kind.as_str(), "agent" | "screen")
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub id: String,
    pub source: String,
    pub source_port: String,
    pub target: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Graph {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }
}

/// Who made or started something.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Actor {
    User {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        environment_id: Option<String>,
    },
    Agent {
        conversation_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    Schedule {
        schedule_id: String,
    },
    Workflow {
        run_id: String,
    },
    Trigger {
        node_id: String,
        trigger: String,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assistant {
    pub conversation_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definition {
    pub name: String,
    pub description: String,
    pub graph: Graph,
    /// The computer that runs its triggered runs, and whether another may when it is offline: any
    /// computer, or only those `continue_on` names when it does.
    pub runs_on: String,
    pub elsewhere: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_on: Option<Vec<String>>,
    /// The chat in which you change it with an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// False while its triggers start no run by themselves (`starts_by_itself`): it is paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<bool>,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Actor,
    pub updated_by: Actor,
}

/// Where a reply's text stays, which every device holds.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRef {
    pub conversation_id: String,
    pub message_id: String,
}

/// What a step hands on.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Output {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub json: Option<Value>,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reply: Option<MessageRef>,
}

impl Output {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::default()
        }
    }
    pub fn with(text: impl Into<String>, json: Option<Value>) -> Self {
        Self {
            json,
            ..Self::text(text)
        }
    }
}

/// The computer that drives a run, and which may continue it while that one is offline.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverChoice {
    pub preferred: String,
    pub elsewhere: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_on: Option<Vec<String>>,
}

/// Whether `environment` may continue a run its preferred computer left (`mayContinue`).
pub fn may_continue(
    elsewhere: Option<bool>,
    continue_on: Option<&[String]>,
    environment: &str,
) -> bool {
    elsewhere != Some(false) && continue_on.is_none_or(|ids| ids.iter().any(|id| id == environment))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub id: String,
    pub kind: CommandKind,
    /// A step's activation for retry and skip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    /// Where the run continues, for `driver`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<DriverChoice>,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<Choice>,
    pub multi_select: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Answer {
    pub id: String,
    pub values: Vec<String>,
}

/// A Confirm step's two buttons.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Buttons {
    pub approve: String,
    pub reject: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub revision: u64,
    pub status: QuestionStatus,
    pub source: Asker,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<Buttons>,
    pub created_at: String,
    pub questions: Vec<Asked>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<Answer>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_by: Option<String>,
}

impl Question {
    pub fn pending(&self) -> bool {
        self.status == QuestionStatus::Pending
    }
    pub fn cancel(&mut self) {
        self.status = QuestionStatus::Cancelled;
        self.revision += 1;
    }
    /// Everything it asks, on one line.
    pub fn asks(&self) -> String {
        let asked: Vec<&str> = self.questions.iter().map(|q| q.question.as_str()).collect();
        asked.join(" / ")
    }
    /// Its answer in one line of text, as later steps and the orchestrator read it (`answerText`).
    pub fn answer_text(&self) -> String {
        if self.status == QuestionStatus::Cancelled {
            return "(The question was withdrawn.)".into();
        }
        if self.skipped == Some(true) {
            return "(Skipped.)".into();
        }
        let answers = self.answers.as_deref().unwrap_or_default();
        if self.questions.len() == 1 {
            return answers
                .first()
                .map(|answer| answer.values.join(", "))
                .unwrap_or_default();
        }
        let lines: Vec<String> = self
            .questions
            .iter()
            .map(|question| {
                let name = if question.header.is_empty() {
                    &question.question
                } else {
                    &question.header
                };
                let values = answers
                    .iter()
                    .find(|answer| answer.id == question.id)
                    .map(|answer| answer.values.join(", "))
                    .unwrap_or_default();
                format!("{name}: {values}")
            })
            .collect();
        lines.join("\n")
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub revision: u64,
    pub title: String,
    pub text: String,
    pub author: Author,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted: Option<bool>,
}

impl Note {
    pub fn kept(&self) -> bool {
        self.deleted != Some(true)
    }
}

/// A Command step's job, on the computer of its environment.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub environment_id: String,
    pub id: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_id: Option<String>,
}

/// A loop's items and progress.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct LoopState {
    pub items: Vec<Value>,
    pub next: u64,
    pub done: u64,
    /// What each item ended with, by its place. The window's lists may hold none in some.
    #[serde(deserialize_with = "outputs")]
    pub outputs: Vec<String>,
    pub parallel: bool,
    /// Items whose steps ended, by index.
    pub finished: Vec<u64>,
}

fn outputs<'de, D: Deserializer<'de>>(json: D) -> Result<Vec<String>, D::Error> {
    let written: Vec<Option<String>> = Vec::deserialize(json)?;
    Ok(written.into_iter().map(Option::unwrap_or_default).collect())
}

/// One time a step runs.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activation {
    pub id: String,
    pub revision: u64,
    pub node_id: String,
    /// '' for the run itself; each loop item adds `<loop activation>#<index>`, joined by '/'.
    pub scope: String,
    pub status: Stage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Output>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Output>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub attempts: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The reply the step waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_until: Option<String>,
    /// What the step waits for now, in one line, and for what kind of thing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for: Option<WaitFor>,
    /// Whether its next start continues an interrupted reply in the same chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Origin>,
    #[serde(default, rename = "loop", skip_serializing_if = "Option::is_none")]
    pub repeats: Option<LoopState>,
    /// A merge's arrivals, by connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrivals: Option<BTreeMap<String, Output>>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub revision: u64,
    pub title: String,
    pub description: String,
    pub status: TaskStatus,
    pub depends_on: Vec<String>,
    pub phase: String,
    pub result: String,
    pub created_at: String,
    pub updated_at: String,
}

/// A message a workflow sends once the chat's agent can start.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Pending {
    pub text: String,
    pub mode: Delivery,
}

/// A chat of a run: its orchestrator's, an agent's an orchestrator started, or a step's.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub conversation_id: String,
    pub revision: u64,
    pub role: Role,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    /// Where its replies run: its computer's environment, and the account.
    pub environment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub provider: String,
    pub model: String,
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Place>,
    /// A chat of yours a dynamic workflow writes to, which stays yours (`owns_chat`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<bool>,
    pub status: AgentStatus,
    /// What its chat asks you now, until you answer it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asking: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_until: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
    /// The reply the workflow waits for, and a message it sends once the agent can start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// Agents whose work this one continues, for the graph.
    pub after: Vec<String>,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub conversation_id: String,
    pub environment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    pub reason: SessionReason,
    pub turns: u64,
    /// Turns that failed in a row, and when the next try goes out.
    pub failures: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<String>,
    /// The reply the engine sent last, whose end it waits for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timer {
    pub id: String,
    pub at: String,
    pub reason: String,
    pub status: TimerStatus,
    pub created_at: String,
}

/// What the orchestrator has not heard yet, delivered with its next turn.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    pub at: String,
    pub kind: InboxKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Child {
    pub run_id: String,
    pub revision: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
    pub wait: bool,
    pub status: RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Alert {
    pub id: String,
    pub kind: AlertKind,
    pub title: String,
    pub text: String,
    pub at: String,
}

/// Which account and model an agent of a step or dynamic workflow uses. An empty connection takes
/// the least used ready account of the agent on the computer, and `WORKFLOW_ACCOUNT` the workflow
/// chat's; an empty model is the CLI's default.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentChoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Place>,
    pub provider: String,
    pub connection_id: String,
    pub model: String,
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
}

/// What an orchestrator's agents take where it names nothing else.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerChoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Place>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Mission {
    pub text: String,
    /// The project's folder, where its agents work unless the orchestrator chooses another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Place>,
    pub orchestrator: AgentChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workers: Option<WorkerChoice>,
}

/// The saved workflow a run was made from.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Made {
    pub id: String,
    pub revision: u64,
    pub name: String,
}

/// The trigger that started a run and what it handed over.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fired {
    pub node_id: String,
    pub kind: String,
    pub text: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub payload: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<BTreeMap<String, String>>,
}

/// The run that started this one.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parent {
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Idle {
    pub count: u64,
    pub at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub schedule_id: String,
    pub at: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub mode: Mode,
    pub title: String,
    pub status: RunStatus,
    /// What the run waits for now, in one line, or nothing.
    pub detail: String,
    pub created_at: String,
    pub updated_at: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    pub created_by: Actor,
    pub driver: DriverChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<Made>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Fired>,
    /// Started by a webhook through the relay: its driver builds the run from its workflow first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
    pub inputs: BTreeMap<String, String>,
    pub graph: Graph,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission: Option<Mission>,
    pub commands: Vec<Command>,
    pub handled: Vec<String>,
    pub questions: Vec<Question>,
    pub notes: Vec<Note>,
    pub activations: Vec<Activation>,
    pub tasks: Vec<Task>,
    pub agents: Vec<Agent>,
    pub sessions: Vec<Session>,
    pub timers: Vec<Timer>,
    pub inbox: Vec<InboxItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    pub children: Vec<Child>,
    pub alerts: Vec<Alert>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Parent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle: Option<Idle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<Slot>,
}

impl Run {
    /// Whether a run's agent's chat belongs to the run: every chat a workflow starts does, and only
    /// a chat of yours a dynamic workflow writes to stays yours (`runOwnsChat`).
    pub fn owns_chat(&self, agent: &Agent) -> bool {
        agent.external != Some(true) || self.mode != Mode::Dynamic
    }
    /// Whether it works in the background for what started it, as a sub-agent works for its chat
    /// (`backgroundRun`): a static run a chat's tool call started, and any run another run started.
    pub fn background(&self) -> bool {
        self.parent.is_some()
            || matches!(self.created_by, Actor::Workflow { .. })
            || self.mode != Mode::Dynamic && matches!(self.created_by, Actor::Agent { .. })
    }
    /// Whether a trigger or a schedule started it, rather than you, an agent or another run
    /// (`automaticRun`).
    pub fn automatic(&self) -> bool {
        matches!(
            self.created_by,
            Actor::Trigger { .. } | Actor::Schedule { .. }
        )
    }
    /// The chat whose agent started it with a tool call, if one did (`runCaller`).
    pub fn caller(&self) -> Option<&str> {
        match &self.created_by {
            Actor::Agent {
                conversation_id, ..
            } if !conversation_id.is_empty() => Some(conversation_id),
            _ => None,
        }
    }
    /// The orchestrator's session that goes on, else its last one.
    pub fn session(&self) -> Option<&Session> {
        self.sessions
            .iter()
            .rev()
            .find(|session| session.ended_at.is_none())
            .or(self.sessions.last())
    }
    pub fn body(&self) -> Value {
        serde_json::to_value(self).unwrap_or_default()
    }
}

/// An entry of a run's history as it is written: its time is the store's where it has none.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct EventInput {
    pub kind: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// What it concerns: a step, a task, a chat, another run.
    #[serde(flatten)]
    pub about: Map<String, Value>,
}

impl EventInput {
    pub fn new(kind: &str, text: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            text: text.into(),
            ..Self::default()
        }
    }
}

/// An entry of a run's history as the store keeps it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Event {
    pub seq: u64,
    pub at: String,
    pub kind: String,
    pub text: String,
    #[serde(flatten)]
    pub about: Map<String, Value>,
}

// ---- Steps' settings -----------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: String,
    pub enabled: bool,
    pub every: Every,
    pub interval: u64,
    /// A day's time, HH:MM, for daily and weekly schedules.
    pub at: String,
    /// Days of the week for weekly schedules, 0 for Sunday.
    pub days: Vec<u8>,
    pub timezone: String,
    /// When the schedule was set, so a computer that was off starts only slots after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

/// The days and hours a trigger starts runs by itself on: `days` (0 for Sunday), from `from` until
/// `to` on `timezone`'s clock (`within_hours`).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Hours {
    pub days: Vec<u8>,
    pub from: String,
    pub to: String,
    pub timezone: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Input {
    pub name: String,
    pub default: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTrigger {
    pub events: Vec<String>,
    pub environment_id: String,
    pub path: String,
    pub provider: String,
    pub title: String,
    pub workflow_chats: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTrigger {
    pub workflow_id: String,
    pub statuses: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerTrigger {
    pub environment_id: String,
    pub event: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTrigger {
    pub connection_id: String,
    pub provider: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Webhook {
    pub secret: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Watch {
    #[serde(default)]
    pub location: Option<Place>,
    pub shell: Shell,
    pub script: String,
    pub timeout: u64,
    pub every: u64,
    pub unit: Every,
    /// Where in each item its id is, and what tells that it changed ('' for the whole item).
    pub id: String,
    pub version: String,
    /// Whether the items listed when watching begins start runs too.
    pub initial: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct StartConfig {
    pub trigger: TriggerKind,
    pub inputs: Vec<Input>,
    pub schedules: Vec<Schedule>,
    pub chat: ChatTrigger,
    pub workflow: WorkflowTrigger,
    pub webhook: Webhook,
    pub watch: Watch,
    pub overlap: Overlap,
    #[serde(default)]
    pub hours: Option<Hours>,
}

impl Default for StartConfig {
    fn default() -> Self {
        let empty = parsed_config("start", &Value::Object(Map::new()));
        let parsed = empty.and_then(Result::ok).unwrap_or_default();
        serde_json::from_value(parsed).expect("a trigger has settings by default")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentConfig {
    #[serde(flatten)]
    pub choice: AgentChoice,
    pub prompt: String,
    /// Ask for a JSON reply, optionally fitting a JSON Schema written as text.
    pub json: bool,
    pub schema: String,
    /// `continue`: a repeated run of the step for the same loop item continues its chat.
    pub chat: String,
    /// A template naming what the chat is for: the step continues the chat it had for the same
    /// value in any run of the workflow.
    pub chat_key: String,
    pub title: String,
    pub instructions: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScreenConfig {
    pub screen_title: String,
    pub spec: String,
    pub screen_id: String,
}

/// The chat a Message or Read step uses: an earlier step's, or a chosen one.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTarget {
    pub target: Target,
    pub step: String,
    pub conversation_id: String,
}

impl Default for ChatTarget {
    fn default() -> Self {
        Self {
            target: Target::Step,
            step: String::new(),
            conversation_id: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct MessageConfig {
    #[serde(flatten)]
    pub chat: ChatTarget,
    pub text: String,
    pub mode: String,
    pub wait: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReadConfig {
    #[serde(flatten)]
    pub chat: ChatTarget,
    pub what: Reads,
    pub count: u64,
}

impl Default for ReadConfig {
    fn default() -> Self {
        Self {
            chat: ChatTarget::default(),
            what: Reads::Reply,
            count: 5,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConditionConfig {
    pub left: String,
    pub op: String,
    pub right: String,
    pub ignore_case: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct LoopConfig {
    pub items: String,
    pub parallel: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct WaitConfig {
    pub mode: String,
    pub amount: f64,
    pub unit: String,
    pub until: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct AskConfig {
    pub header: String,
    pub question: String,
    pub choices: Vec<String>,
    pub multiple: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ConfirmConfig {
    pub header: String,
    pub question: String,
    pub approve: String,
    pub reject: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct NotifyConfig {
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SetValue {
    pub name: String,
    pub value: String,
    pub json: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct SetConfig {
    pub values: Vec<SetValue>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CommandConfig {
    #[serde(default)]
    pub location: Option<Place>,
    pub shell: Shell,
    pub script: String,
    pub timeout: u64,
    pub params: BTreeMap<String, String>,
}

impl Default for CommandConfig {
    fn default() -> Self {
        Self {
            location: None,
            shell: Shell::Bash,
            script: String::new(),
            timeout: 0,
            params: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenActionConfig {
    pub environment_id: String,
    pub screen_id: String,
    pub action: String,
    pub params: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenDataConfig {
    pub environment_id: String,
    pub screen_id: String,
    pub op: String,
    pub key: String,
    pub value: String,
    pub json: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowConfig {
    pub kind: String,
    pub workflow_id: String,
    pub inputs: BTreeMap<String, String>,
    pub goal: String,
    pub title: String,
    #[serde(flatten)]
    pub choice: AgentChoice,
    pub wait: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct EndConfig {
    pub output: String,
    pub status: String,
}

/// The kind of a Trigger step, read from its settings as written (`triggerOf`).
pub fn trigger_of(node: &Node) -> TriggerKind {
    trigger_kind(&Value::Object(node.config.clone()))
}
fn trigger_kind(config: &Value) -> TriggerKind {
    if let Some(kind) = config
        .get("trigger")
        .and_then(|kind| TriggerKind::deserialize(kind).ok())
    {
        return kind;
    }
    // Steps written before triggers had kinds started runs by hand and on their schedules.
    if list(config, "schedules").is_empty() {
        TriggerKind::Manual
    } else {
        TriggerKind::Schedule
    }
}

// ---- Days and hours ------------------------------------------------------------------------------

/// The zone of this name, or UTC for one not known.
pub fn zone(name: &str) -> TimeZone {
    known_zone(name).unwrap_or(TimeZone::UTC)
}

/// The zone an IANA name or an offset such as +03:00 names, as a JavaScript clock reads them.
pub fn known_zone(name: &str) -> Option<TimeZone> {
    if let Ok(zone) = TimeZone::get(name) {
        return Some(zone);
    }
    let (sign, rest) = match name.as_bytes().first()? {
        b'+' => (1, &name[1..]),
        b'-' => (-1, &name[1..]),
        _ => return None,
    };
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    let fits = rest.len() == digits.len() + usize::from(rest.contains(':'));
    let (hours, minutes) = match digits.len() {
        2 => (digits.parse::<i32>().ok()?, 0),
        4 => (digits[..2].parse().ok()?, digits[2..].parse().ok()?),
        _ => return None,
    };
    if !fits || hours > 23 || minutes > 59 {
        return None;
    }
    let offset = jiff::tz::Offset::from_seconds(sign * (hours * 3600 + minutes * 60)).ok()?;
    Some(TimeZone::fixed(offset))
}

fn minutes_of(time: &str) -> i32 {
    let number = |range: std::ops::Range<usize>| {
        time.get(range)
            .and_then(|digits| digits.parse::<i32>().ok())
            .unwrap_or(0)
    };
    number(0..2) * 60 + number(3..5)
}

/// Whether `at` is within a trigger's days and hours: from `from` until `to` (08:00 to 20:00 holds
/// 08:00 and 19:59, not 20:00) on one of its days. An end before the start reaches past midnight
/// into the next day, as a night shift does, and one equal to it holds the whole day
/// (`withinHours`).
pub fn within_hours(hours: Option<&Hours>, at: i64) -> bool {
    let Some(hours) = hours else {
        return true;
    };
    let Ok(at) = Timestamp::from_millisecond(at) else {
        return false;
    };
    let shown = at.to_zoned(zone(&hours.timezone));
    let weekday = i32::from(shown.weekday().to_sunday_zero_offset());
    let minute = i32::from(shown.hour()) * 60 + i32::from(shown.minute());
    let on = |day: i32| {
        hours
            .days
            .contains(&((day + 7) % 7).try_into().unwrap_or(7))
    };
    let (from, to) = (minutes_of(&hours.from), minutes_of(&hours.to));
    match from.cmp(&to) {
        std::cmp::Ordering::Equal => on(weekday),
        std::cmp::Ordering::Less => on(weekday) && minute >= from && minute < to,
        std::cmp::Ordering::Greater => {
            on(weekday) && minute >= from || on(weekday - 1) && minute < to
        }
    }
}

/// Whether a workflow's trigger may start a run by itself at `at`: its automatic runs may be off, or
/// `at` outside the trigger's days and hours (`startsByItself`). Run, workflow_run and Run workflow
/// steps start it anyway.
pub fn starts_by_itself(definition: &Definition, node: &str, at: i64) -> bool {
    if definition.automatic == Some(false) {
        return false;
    }
    let node = definition
        .graph
        .node(node)
        .filter(|node| node.kind == "start");
    node.is_none_or(|node| {
        let config: StartConfig = config(node, "start");
        within_hours(config.hours.as_ref(), at)
    })
}

/// Sets every schedule of a graph from `at`, as when a schedule is added: a change of when its
/// triggers start runs never lets the slots it held back start late (`restartSchedules`).
pub fn restart_schedules(graph: &mut Graph, at: &str) {
    for node in graph.nodes.iter_mut().filter(|node| node.kind == "start") {
        let Some(Value::Array(schedules)) = node.config.get_mut("schedules") else {
            continue;
        };
        for schedule in schedules {
            if let Some(schedule) = schedule.as_object_mut() {
                schedule.insert("since".into(), at.into());
            }
        }
    }
}

// ---- Ids -----------------------------------------------------------------------------------------

/// The chat an Agent step keeps for one value of its chat key, in every run of its workflow
/// (`keyedChatId`).
pub fn keyed_chat_id(workflow: &str, node: &str, key: &str) -> String {
    js::derived_id(&format!(
        "agent-studio-workflow-chat:{workflow}:{node}:{key}"
    ))
}

/// The id of the run an event starts: the same on every computer that sees it (`eventRunId`).
pub fn event_run_id(definition: &str, node: &str, key: &str) -> String {
    js::derived_id(&format!(
        "agent-studio-workflow-event:{definition}:{node}:{key}"
    ))
}

/// The id of the run a schedule's slot starts (`slotRunId`).
pub fn slot_run_id(definition: &str, schedule: &str, slot: i64) -> String {
    js::derived_id(&format!(
        "agent-studio-workflow-slot:{definition}:{schedule}:{slot}"
    ))
}

/// A webhook's secret: 32 random bytes as base64url (`webhookSecret`).
pub fn webhook_secret() -> String {
    use base64::Engine;
    let mut bytes = [0_u8; 32];
    bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// A key made from a title, for steps an agent wrote without one (`keyFrom`).
pub fn key_from(text: &str, used: &HashSet<String>) -> String {
    let folded = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd()
        .normalize(&text.to_lowercase())
        .into_owned();
    let mut stem = String::new();
    for c in folded.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            stem.push(c);
        } else if !stem.ends_with('_') {
            stem.push('_');
        }
    }
    let stem = stem.trim_matches('_');
    let mut stem = if stem.starts_with(|c: char| c.is_ascii_digit()) {
        format!("s_{stem}")
    } else {
        stem.to_owned()
    };
    stem.truncate(48);
    if stem.is_empty() {
        stem = "step".into();
    }
    if !used.contains(&stem) {
        return stem;
    }
    (2..)
        .map(|n| format!("{stem}_{n}"))
        .find(|key| !used.contains(key))
        .unwrap_or(stem)
}

/// A key for a new step of type `kind` that no other step has (`freshKey`).
pub fn fresh_key(kind: &str, used: &HashSet<String>) -> String {
    let mut stem = String::new();
    for c in ports(kind).map_or("step", |_| kind).chars() {
        if c.is_ascii_uppercase() {
            stem.push('_');
        }
        stem.push(c.to_ascii_lowercase());
    }
    (1..)
        .map(|n| format!("{stem}_{n}"))
        .find(|key| !used.contains(key))
        .unwrap_or(stem)
}

pub fn fresh_node_id(id: &str) -> String {
    format!("n{}", &id.replace('-', "")[..10])
}

fn matches(cell: &'static OnceLock<regex::Regex>, source: &str, text: &str) -> bool {
    cell.get_or_init(|| regex::Regex::new(source).expect("the pattern is valid"))
        .is_match(text)
}
/// Whether a text is a step's id, or a step's key, as the window's schemas have them.
pub fn is_node_id(text: &str) -> bool {
    static ID: OnceLock<regex::Regex> = OnceLock::new();
    matches(&ID, "^[A-Za-z0-9_-]{1,64}$", text)
}
pub fn is_node_key(text: &str) -> bool {
    static KEY: OnceLock<regex::Regex> = OnceLock::new();
    matches(&KEY, "^[a-z][a-z0-9_]{0,63}$", text)
}
fn is_param_name(text: &str) -> bool {
    static NAME: OnceLock<regex::Regex> = OnceLock::new();
    matches(&NAME, "^[a-z][a-z0-9_]*$", text)
}

// ---- What each step type offers ------------------------------------------------------------------

/// The ports a step offers, whatever its type, or none of an unknown type (`nodeCatalog`).
pub fn ports(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "start" | "merge" | "wait" | "ask" | "notify" | "set" => &["out"],
        "agent" | "message" | "read" | "command" | "screen" | "screenAction" | "screenData"
        | "workflow" => &["out", "error"],
        "condition" => &["true", "false"],
        "loop" => &["each", "done"],
        "confirm" => &["approved", "rejected"],
        "end" => &[],
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_id: Option<String>,
    pub message: String,
    pub blocking: bool,
}

/// What keeps a workflow from running, and what only deserves a look (`graphIssues`).
pub fn graph_issues(graph: &Graph) -> Vec<Issue> {
    let mut issues = Vec::new();
    let of_node = |node: &str, message: String, blocking: bool| Issue {
        node_id: Some(node.into()),
        edge_id: None,
        message,
        blocking,
    };
    let of_edge = |edge: &str, message: String| Issue {
        node_id: None,
        edge_id: Some(edge.into()),
        message,
        blocking: true,
    };
    let mut ids: HashMap<&str, &Node> = HashMap::new();
    let mut keys: HashSet<&str> = HashSet::new();
    for node in &graph.nodes {
        if ids.insert(&node.id, node).is_some() {
            let message = format!("Step id {} is used twice.", node.id);
            issues.push(of_node(&node.id, message, true));
        }
        if !keys.insert(&node.key) {
            let message = format!("The key {} is used twice.", node.key);
            issues.push(of_node(&node.id, message, true));
        }
        if ports(&node.kind).is_none() {
            let message = format!("{}: unknown step type {}.", node.name(), node.kind);
            issues.push(of_node(&node.id, message, true));
        }
    }
    let starts: Vec<&Node> = graph.nodes.iter().filter(|n| n.kind == "start").collect();
    if starts.is_empty() {
        issues.push(Issue {
            node_id: None,
            edge_id: None,
            message: "Add a trigger.".into(),
            blocking: true,
        });
    }
    let mut edge_ids: HashSet<&str> = HashSet::new();
    for edge in &graph.edges {
        if !edge_ids.insert(&edge.id) {
            issues.push(of_edge(&edge.id, "A connection is listed twice.".into()));
        }
        let (Some(source), Some(target)) =
            (ids.get(edge.source.as_str()), ids.get(edge.target.as_str()))
        else {
            let message = "A connection leads to a missing step.";
            issues.push(of_edge(&edge.id, message.into()));
            continue;
        };
        let offered = ports(&source.kind).unwrap_or(&["out"]);
        if !offered.contains(&edge.source_port.as_str()) {
            let message = format!("{} has no {} output.", source.name(), edge.source_port);
            issues.push(of_edge(&edge.id, message));
        }
        if target.kind == "start" {
            let message = format!("{} takes no input.", target.name());
            issues.push(of_edge(&edge.id, message));
        }
    }
    // Steps a run never reaches.
    let mut reached: HashSet<&str> = HashSet::new();
    let mut queue: Vec<&str> = starts.iter().map(|node| node.id.as_str()).collect();
    while let Some(id) = queue.pop() {
        if reached.insert(id) {
            let next = graph.edges.iter().filter(|edge| edge.source == id);
            queue.extend(next.map(|edge| edge.target.as_str()));
        }
    }
    for node in &graph.nodes {
        if !reached.contains(node.id.as_str()) && node.kind != "start" {
            let message = format!("{} is not connected to a trigger.", node.name());
            issues.push(of_node(&node.id, message, false));
        }
    }
    for node in &graph.nodes {
        for what in missing(node, &keys) {
            let message = format!("{}: {what}", node.name());
            issues.push(of_node(&node.id, message, true));
        }
    }
    issues
}

/// What a step still needs before it can run.
fn missing(node: &Node, keys: &HashSet<&str>) -> Vec<String> {
    let blank = |text: &str| js::trim(text).is_empty();
    let mut missing: Vec<String> = Vec::new();
    let mut lacks = |is: bool, what: &str| {
        if is {
            missing.push(what.into());
        }
    };
    match node.kind.as_str() {
        "start" => {
            let c: StartConfig = config(node, "start");
            let kind = c.trigger;
            lacks(
                kind == TriggerKind::Schedule && !c.schedules.iter().any(|s| s.enabled),
                "add a schedule.",
            );
            lacks(
                kind == TriggerKind::Webhook && js::length(&c.webhook.secret) < 16,
                "create its webhook URL.",
            );
            lacks(
                kind == TriggerKind::Chat && c.chat.events.is_empty(),
                "choose what in a chat starts it.",
            );
            lacks(
                kind == TriggerKind::Workflow && c.workflow.statuses.is_empty(),
                "choose which endings start it.",
            );
            lacks(
                kind == TriggerKind::Watch && blank(&c.watch.script),
                "write its command.",
            );
        }
        "command" => {
            let c: CommandConfig = config(node, "command");
            lacks(blank(&c.script), "write its command.");
            for name in c.params.keys().filter(|name| !is_param_name(name)) {
                let what = format!("name the value {name} with lowercase letters, digits and _.");
                lacks(true, &what);
            }
        }
        "agent" => {
            let c: AgentConfig = config(node, "agent");
            lacks(blank(&c.prompt), "write a prompt.");
        }
        "confirm" => {
            let c: ConfirmConfig = config(node, "confirm");
            lacks(blank(&c.question), "write what to confirm.");
        }
        "screen" => {
            let c: ScreenConfig = config(node, "screen");
            lacks(blank(&c.spec), "describe the screen.");
        }
        "message" => {
            let c: MessageConfig = config(node, "message");
            lacks(blank(&c.text), "write the message.");
            let target = c.chat;
            lacks(
                target.target == Target::Step && !keys.contains(target.step.as_str()),
                "choose the step whose chat it uses.",
            );
            lacks(
                target.target == Target::Chat && target.conversation_id.is_empty(),
                "choose a chat.",
            );
        }
        "read" => {
            let target = config::<ReadConfig>(node, "read").chat;
            lacks(
                target.target == Target::Step && !keys.contains(target.step.as_str()),
                "choose the step whose chat it reads.",
            );
            lacks(
                target.target == Target::Chat && target.conversation_id.is_empty(),
                "choose a chat.",
            );
        }
        "loop" => {
            let c: LoopConfig = config(node, "loop");
            lacks(blank(&c.items), "give the list of items.");
        }
        "ask" => {
            let c: AskConfig = config(node, "ask");
            lacks(blank(&c.question), "write the question.");
        }
        "wait" => {
            let c: WaitConfig = config(node, "wait");
            lacks(
                c.mode == "until" && blank(&c.until),
                "give the time to wait until.",
            );
        }
        "screenAction" => {
            let c: ScreenActionConfig = config(node, "screenAction");
            lacks(
                c.environment_id.is_empty() || c.screen_id.is_empty() || c.action.is_empty(),
                "choose a screen and action.",
            );
        }
        "screenData" => {
            let c: ScreenDataConfig = config(node, "screenData");
            lacks(
                c.environment_id.is_empty() || c.screen_id.is_empty() || blank(&c.key),
                "choose a screen and key.",
            );
        }
        "workflow" => {
            let c: WorkflowConfig = config(node, "workflow");
            lacks(c.kind == "dynamic" && blank(&c.goal), "write its goal.");
            lacks(
                c.kind != "dynamic" && c.workflow_id.is_empty(),
                "choose a workflow.",
            );
        }
        _ => {}
    }
    missing
}

// ---- Summaries -----------------------------------------------------------------------------------

/// A schedule of a saved workflow's, with the Trigger step it starts runs at.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarySchedule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    pub every: Every,
    pub interval: u64,
    pub at: String,
    pub days: Vec<u8>,
    pub timezone: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// The days and hours it starts runs on, where it has any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<Hours>,
}

impl SummarySchedule {
    pub fn schedule(&self) -> Schedule {
        Schedule {
            id: self.id.clone(),
            enabled: true,
            every: self.every,
            interval: self.interval,
            at: self.at.clone(),
            days: self.days.clone(),
            timezone: self.timezone.clone(),
            since: self.since.clone(),
        }
    }
}

/// A trigger the computers running a workflow watch for, with its settings.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryTrigger {
    pub node_id: String,
    pub kind: TriggerKind,
    #[serde(default)]
    pub config: Map<String, Value>,
}

/// What lists and the sidebar show of a document, and what the computers that run it read of it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub kind: DocKind,
    pub revision: u64,
    pub updated_at: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<RunStatus>,
    #[serde(default)]
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<String>,
    #[serde(default)]
    pub questions: u64,
    #[serde(default)]
    pub running: u64,
    #[serde(default)]
    pub steps: u64,
    #[serde(default)]
    pub alerts: Vec<Alert>,
    /// The chats that belong to it, which the chat lists leave out, and chats of yours it writes to.
    #[serde(default)]
    pub conversations: Vec<String>,
    #[serde(default)]
    pub listed: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_on: Option<Vec<String>>,
    #[serde(default)]
    pub schedules: Vec<SummarySchedule>,
    /// Triggers the computers running a workflow watch for. A webhook's secrets never leave its
    /// workflow.
    #[serde(default)]
    pub triggers: Vec<SummaryTrigger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
    /// False while a workflow is paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The chat to open: a workflow's assistant chat, or a dynamic workflow's orchestrator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// What started a run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller: Option<String>,
}

impl Summary {
    pub fn is_run(&self) -> bool {
        self.kind == DocKind::Run
    }
    pub fn active(&self) -> bool {
        self.status.is_some_and(RunStatus::active)
    }
    /// The chats it says belong to its workflow or run. A store older than 2026-12-01 lists apart
    /// the chats an Agent step of a static run kept yours, which belong to their run now too
    /// (`ownedChats`).
    pub fn owned_chats(&self) -> impl Iterator<Item = &String> {
        let kept = self.is_run() && self.mode != Some(Mode::Dynamic);
        self.conversations
            .iter()
            .chain(self.listed.iter().filter(move |_| kept))
    }
}

/// A document of the workflow store: its body is a saved workflow or a run.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Doc {
    pub id: String,
    pub kind: DocKind,
    pub revision: u64,
    pub updated_at: String,
    pub body: Value,
}

/// The summary of a document, read defensively: the store keeps bodies as written, and a summary
/// never fails for a part it does not know (`summarize`).
pub fn summarize(doc: &Doc) -> Summary {
    let body = &doc.body;
    let written = |value: &Value, key: &str| {
        text(value, key)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let ids = |value: &Value| {
        value.as_array().map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(Into::into)
                .collect()
        })
    };
    let mut summary = Summary {
        id: doc.id.clone(),
        kind: doc.kind,
        revision: doc.revision,
        updated_at: doc.updated_at.clone(),
        title: String::new(),
        description: String::new(),
        mode: None,
        status: None,
        detail: String::new(),
        definition_id: None,
        created_at: None,
        ended_at: None,
        questions: 0,
        running: 0,
        steps: list(&body["graph"], "nodes").len() as u64,
        alerts: Vec::new(),
        conversations: Vec::new(),
        listed: Vec::new(),
        preferred: None,
        elsewhere: None,
        continue_on: None,
        schedules: Vec::new(),
        triggers: Vec::new(),
        runs_on: None,
        automatic: None,
        parent: None,
        chat: None,
        trigger: None,
        pending: None,
        background: None,
        caller: None,
    };
    if doc.kind == DocKind::Definition {
        for node in list(&body["graph"], "nodes") {
            if let (Some("start"), Some(id)) = (text(node, "type"), text(node, "id")) {
                summarize_trigger(&mut summary, id, &node["config"]);
            }
        }
        summary.title = written(body, "name").unwrap_or_else(|| "Workflow".into());
        summary.description = written(body, "description").unwrap_or_default();
        summary.runs_on = written(body, "runsOn");
        summary.automatic = (body["automatic"] == false).then_some(false);
        summary.elsewhere = Some(body["elsewhere"] != false);
        summary.continue_on = ids(&body["continueOn"]);
        summary.chat = written(&body["assistant"], "conversationId");
        summary.conversations.extend(summary.chat.clone());
        return summary;
    }
    let dynamic = body["mode"] == "dynamic";
    let agents = list(body, "agents");
    for agent in agents {
        let Some(chat) = text(agent, "conversationId") else {
            continue;
        };
        if agent["external"] != true || !dynamic {
            summary.conversations.push(chat.into());
        } else {
            summary.listed.push(chat.into());
        }
    }
    let sessions = list(body, "sessions");
    let open = |session: &&Value| !crate::relay_sync::json::truthy(session.get("endedAt"));
    let session = sessions.iter().rev().find(open).or(sessions.last());
    let by = &body["createdBy"];
    let by_agent = by["kind"] == "agent";
    let parent = crate::relay_sync::json::truthy(body.get("parent"));
    summary.title = written(body, "title").unwrap_or_else(|| "Workflow".into());
    summary.mode = Some(if dynamic { Mode::Dynamic } else { Mode::Static });
    summary.status = RunStatus::deserialize(&body["status"]).ok();
    summary.detail = written(body, "detail").unwrap_or_default();
    summary.definition_id = written(&body["definition"], "id");
    summary.created_at = written(body, "createdAt");
    summary.ended_at = written(body, "endedAt");
    // Its own questions and those its agents' chats ask you.
    let pending = list(body, "questions")
        .iter()
        .filter(|question| question["status"] == "pending")
        .count();
    let asking = agents
        .iter()
        .filter(|agent| written(agent, "asking").is_some());
    summary.questions = (pending + asking.count()) as u64;
    let running = agents.iter().filter(|agent| agent["status"] == "running");
    summary.running = running.count() as u64;
    summary.preferred = written(&body["driver"], "preferred");
    summary.elsewhere = Some(body["driver"]["elsewhere"] != false);
    summary.continue_on = ids(&body["driver"]["continueOn"]);
    summary.chat = session
        .filter(|_| dynamic)
        .and_then(|session| written(session, "conversationId"));
    summary.trigger = written(&body["trigger"], "kind");
    summary.pending = (body["pending"] == true).then_some(true);
    summary.parent = written(&body["parent"], "runId");
    summary.caller = written(by, "conversationId").filter(|_| by_agent);
    summary.background = Some(parent || by["kind"] == "workflow" || !dynamic && by_agent);
    let alerts: Vec<Alert> = list(body, "alerts")
        .iter()
        .filter_map(|alert| Alert::deserialize(alert).ok())
        .collect();
    summary.alerts = alerts[alerts.len().saturating_sub(5)..].to_vec();
    summary
}

fn summarize_trigger(summary: &mut Summary, node: &str, config: &Value) {
    let kind = trigger_kind(config);
    match kind {
        TriggerKind::Manual => {}
        TriggerKind::Schedule => {
            let rule = schemas()
                .configs
                .get("start")
                .and_then(|rule| rule.property("schedules"))
                .and_then(Rule::each);
            for schedule in list(config, "schedules") {
                let read = rule.and_then(|rule| read::<Schedule>(rule, schedule).ok());
                let Some(schedule) = read.filter(|schedule| schedule.enabled) else {
                    continue;
                };
                summary.schedules.push(SummarySchedule {
                    id: schedule.id,
                    node_id: Some(node.into()),
                    every: schedule.every,
                    interval: schedule.interval,
                    at: schedule.at,
                    days: schedule.days,
                    timezone: schedule.timezone,
                    since: schedule.since.filter(|since| !since.is_empty()),
                    hours: config.get("hours").and_then(read_hours),
                });
            }
        }
        _ => {
            let settings = config
                .get(kind.word())
                .and_then(Value::as_object)
                .filter(|_| kind != TriggerKind::Webhook);
            summary.triggers.push(SummaryTrigger {
                node_id: node.into(),
                kind,
                config: settings.cloned().unwrap_or_default(),
            });
        }
    }
}
