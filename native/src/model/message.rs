//! A chat's messages as the window shows them, with everything a reply recorded
//! (`messageSchema` in src/lib/domain.ts). A part that is not what this version knows is left out,
//! as the page's schemas leave it out: a later release's kind of record never hides its message.
use super::{
    cut_off::{AfterStop, CutOff},
    read::{each, maybe},
};
use crate::format::{self, Millis};
use agent_studio_core::command_reads::{self, Act, Reads};
use gpui_kit::SharedString;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, value::RawValue};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Codex,
    Claude,
    Gemini,
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::Codex, Self::Claude, Self::Gemini];

    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.id() == id)
    }

    /// What its agent is called.
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    User,
    Assistant,
}

/// How a message stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Complete,
    Running,
    Error,
    Cancelled,
}

/// How a call, a sub-agent or a hook stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityStatus {
    Running,
    Complete,
    Error,
    Blocked,
    Cancelled,
    #[default]
    #[serde(other)]
    Unknown,
}

pub(super) fn no(value: &bool) -> bool {
    !value
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_model: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_thinking_tokens: Option<u64>,
    /// A JSON schema, as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compact_tokens: Option<u64>,
    /// Codex's Persistent mode; `reasoning` is the level the chat goes back to. False once it is
    /// turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<SharedString>,
    pub provider: Provider,
    /// Empty for the CLI's own choice.
    #[serde(default)]
    pub model: SharedString,
    /// Empty for the model's own level.
    #[serde(default)]
    pub reasoning: SharedString,
    #[serde(default)]
    pub instructions: SharedString,
}

impl ChatSettings {
    pub fn plans(&self) -> bool {
        self.plan_mode == Some(true)
    }

    pub fn fast(&self) -> bool {
        self.fast_mode == Some(true)
    }

    pub fn persists(&self) -> bool {
        self.persistent == Some(true)
    }
}

/// The folder a chat works in, or none of its own with an empty path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub computer_id: SharedString,
    pub environment_id: SharedString,
    /// Where its CLI runs, when that is not where the folder is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_environment_id: Option<SharedString>,
    #[serde(default)]
    pub path: SharedString,
}

/// One part of a message: reasoning, its answer, or a call, a comment or a note of its work.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    Reasoning(Reasoning),
    Markdown { text: SharedString },
    Activity(Box<Activity>),
}

// Read by its type first: serde's own reading of a tagged enum keeps no text for the parts that
// may be unknown.
impl<'de> Deserialize<'de> for Block {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Kind<'a> {
            #[serde(rename = "type", borrow)]
            kind: Cow<'a, str>,
        }
        #[derive(Deserialize)]
        struct Markdown {
            text: SharedString,
        }
        let raw = Box::<RawValue>::deserialize(from)?;
        let text = raw.get();
        let wrong = |error: serde_json::Error| serde::de::Error::custom(error);
        let kind: Kind = serde_json::from_str(text).map_err(wrong)?;
        Ok(match kind.kind.as_ref() {
            "markdown" => {
                let Markdown { text } = serde_json::from_str(text).map_err(wrong)?;
                Self::Markdown { text }
            }
            "reasoning" => Self::Reasoning(serde_json::from_str(text).map_err(wrong)?),
            "activity" => Self::Activity(serde_json::from_str(text).map_err(wrong)?),
            other => {
                return Err(serde::de::Error::unknown_variant(
                    other,
                    &["markdown", "reasoning", "activity"],
                ));
            }
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reasoning {
    pub id: SharedString,
    #[serde(default)]
    pub revision: u64,
    pub text: SharedString,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub text: SharedString,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub tool: Option<Box<Tool>>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub progress: Option<Progress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<u64>,
}

/// Which progress comment a block holds, and which report of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub id: SharedString,
    pub revision: u64,
}

/// A call a reply made, as its computer recorded it (`toolActivitySchema`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub id: SharedString,
    #[serde(default)]
    pub revision: u64,
    pub category: Category,
    pub name: SharedString,
    pub status: ActivityStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_truncated: Option<bool>,
    /// How large its result is, which its computer keeps and is read on demand.
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub output: Option<OutputSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    /// When it began, in milliseconds into its reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    /// How much of that the model took to write the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_ms: Option<u64>,
    /// Claude Code holds it until calls before it in its message end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<bool>,
    /// How much of `elapsed_ms` it waited so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u64>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub progress: Option<ToolProgress>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<SharedString>,
    /// The sub-agent a message to one went to, by what its CLI knows that by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_agent: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_run: Option<bool>,
    /// The launch returned while its task runs on; the status then follows the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// When a rest of the agent's ends by itself, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    #[serde(default, deserialize_with = "each")]
    pub facts: Vec<Fact>,
    #[serde(default, deserialize_with = "each")]
    pub sources: Vec<Link>,
    #[serde(default, deserialize_with = "each")]
    pub agents: Vec<Agent>,
    /// Shared by the copies of this call: one with another command has one of its own.
    #[serde(skip)]
    pub looked: Looked,
}

/// What a call's command tells, worked out once for all copies of the call: every row that is drawn of it
/// asks, and with each call of a reply all it has made, thousands in a long one.
#[derive(Clone, Default)]
pub struct Looked(Arc<OfCommand>);

#[derive(Default)]
struct OfCommand {
    /// What it only looks at.
    reads: OnceLock<Option<Reads>>,
    names_text: OnceLock<bool>,
}

impl fmt::Debug for Looked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Looked")
    }
}

/// A command nobody told yet what it looks at. Told away from the window's thread, every copy of its call
/// has that then.
pub struct Unlooked {
    command: SharedString,
    shell: Option<SharedString>,
    looked: Looked,
}

impl Unlooked {
    /// How much text that is.
    pub fn long(&self) -> usize {
        self.command.len()
    }

    pub fn look(self) {
        let shell = self.shell.as_deref();
        let told = || command_reads::reads(&self.command, shell);
        self.looked.0.reads.get_or_init(told);
    }
}

/// It goes by the command alone.
impl PartialEq for Looked {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Skill,
    Search,
    Agent,
    #[default]
    Tool,
    Hook,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputSummary {
    #[serde(default)]
    pub lines: u64,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolProgress {
    /// `heartbeat`, `output` or `terminal`.
    pub kind: SharedString,
    pub at_elapsed_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub label: SharedString,
    pub value: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub title: SharedString,
    pub url: SharedString,
}

/// A sub-agent of a call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<SharedString>,
    pub name: SharedString,
    pub status: ActivityStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<SharedString>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub messages: Option<Vec<AgentMessage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages_truncated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<SharedString>,
    /// What its user wrote to it on its page while it worked.
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub told: Vec<AgentTold>,
}

/// What the user wrote to a sub-agent, which reads it at its next step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentTold {
    pub id: SharedString,
    pub text: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<SharedString>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub images: Vec<Image>,
    /// How many of its own calls, and of its messages, were there as it read this. One without waits, or
    /// was never read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentMessage {
    pub id: SharedString,
    pub text: SharedString,
    pub complete: bool,
    /// How many of the sub-agent's own calls came before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
}

/// An image of a message: in the image store by its hash, or carried in the message itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub id: SharedString,
    pub name: SharedString,
    pub media_type: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<SharedString>,
    #[serde(flatten)]
    pub more: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillReference {
    pub name: SharedString,
    pub path: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    /// `file` or `app`.
    pub kind: SharedString,
    pub name: SharedString,
    pub path: SharedString,
    pub token: SharedString,
}

/// What a reply used (`tokenUsageSchema`). Codex's counts are its thread's running totals, and
/// `own` the reply's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_output: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_input: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_window: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_at: Option<f64>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub cache: Option<PromptCache>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_from: Option<f64>,
    /// `session` or `reply`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_credits: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_cost_usd: Option<f64>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub own: Option<OwnUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_credits: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptCache {
    pub at: SharedString,
    /// In seconds.
    pub ttl: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnUsage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_output: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rerouted {
    pub from: SharedString,
    pub to: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<SharedString>,
}

/// A chat's Codex goal as a reply last reported it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    #[serde(default)]
    pub revision: u64,
    pub objective: SharedString,
    /// Codex's own word.
    pub status: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_budget: Option<u64>,
    #[serde(default)]
    pub tokens_used: u64,
    #[serde(default)]
    pub time_used_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared: Option<bool>,
}

/// What an account's limits read before and after a reply.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    pub version: u64,
    pub revision: u64,
    pub run_id: SharedString,
    #[serde(default, deserialize_with = "maybe")]
    pub before: Option<UsagePoint>,
    #[serde(default, deserialize_with = "maybe")]
    pub after: Option<UsagePoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    pub checked_at: u64,
    #[serde(default, deserialize_with = "each")]
    pub windows: Vec<UsagePointWindow>,
    #[serde(default)]
    pub balance: Option<f64>,
    #[serde(default)]
    pub extra_used: Option<f64>,
    #[serde(default)]
    pub currency: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePointWindow {
    pub id: SharedString,
    pub label: SharedString,
    #[serde(default)]
    pub used_percent: Option<f64>,
    /// A time as text, or in seconds since 1970.
    #[serde(default)]
    pub resets_at: Value,
}

/// Where a reply's time went (`timeSpentSchema`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeSpent {
    pub version: u64,
    pub revision: u64,
    pub run_id: SharedString,
    pub spent: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Timeline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<TimedStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<TimedNote>>,
}

/// For each stretch, its kind's place in `kinds`, then its milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub kinds: Vec<SharedString>,
    pub runs: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimedStep {
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimedNote {
    pub at: u64,
    pub id: SharedString,
}

/// What a reply's computer recorded of the memories and instructions in it (`memoryUseSchema`): what
/// its agent opened and edited itself is told by its calls and its edits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryUse {
    pub version: u64,
    pub revision: u64,
    pub run_id: SharedString,
    /// The files its model was given without its agent asking.
    #[serde(default, deserialize_with = "each")]
    pub given: Vec<GivenFile>,
    /// The memories its commands changed.
    #[serde(default, deserialize_with = "each")]
    pub wrote: Vec<WroteMemory>,
    /// The skills its user named, which load without a call.
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub named: Vec<NamedSkill>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NamedSkill {
    pub name: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GivenFile {
    pub path: SharedString,
    /// Whose it is, as its CLI says it: `User`, `Project`, `Local`, `Managed`, `AutoMem`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<SharedString>,
    /// How much of the context it takes, by the CLI's own count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// The file that had it load, for one that came while the reply ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<SharedString>,
    /// How far into the reply that was, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WroteMemory {
    /// The call whose command wrote it.
    pub id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    pub file: FilePatch,
}

/// The plan a reply works by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<SharedString>,
    pub steps: Vec<PlanStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub id: SharedString,
    pub title: SharedString,
    pub status: StepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_form: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    #[default]
    Pending,
    Running,
    Complete,
    Error,
    Cancelled,
    Paused,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProposedPlan {
    pub id: SharedString,
    pub revision: u64,
    pub text: SharedString,
    pub complete: bool,
    pub truncated: bool,
}

/// A visual a reply shows at its `<!-- visualization:ID -->` marker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Visualization {
    pub id: SharedString,
    pub revision: u64,
    pub title: SharedString,
    pub source: SharedString,
}

/// A page a reply showed with show_artifact.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtifactRecord {
    pub id: SharedString,
    pub revision: u64,
    pub title: SharedString,
    pub source: SharedString,
    /// `html` or `svg`.
    pub language: SharedString,
}

/// An artifact a reply published to claude.ai or opened there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedArtifact {
    pub id: SharedString,
    pub revision: u64,
    pub url: SharedString,
    pub title: SharedString,
}

/// Files one call showed, whose bytes live on the computer that ran it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentFiles {
    pub id: SharedString,
    pub revision: u64,
    pub run_id: SharedString,
    pub tool_id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<SharedString>,
    pub files: Vec<SentFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentFile {
    /// Its place among the call's images, its models, or its other files.
    pub index: u64,
    pub name: SharedString,
    pub media_type: SharedString,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<SharedString>,
}

/// A screen a reply saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenCard {
    pub id: SharedString,
    pub revision: u64,
    pub title: SharedString,
    pub environment_id: SharedString,
}

/// Questions a reply asks its user.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: SharedString,
    pub revision: u64,
    /// `pending`, `answered` or `cancelled`.
    pub status: SharedString,
    pub questions: Vec<QuestionItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response: Option<QuestionAnswer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_approval: Option<PlanApproval>,
    /// The agent works on without the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonblocking: Option<bool>,
    /// When it was asked, by the computer that runs the reply: none where an earlier release does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionItem {
    #[serde(default)]
    pub id: SharedString,
    #[serde(default)]
    pub header: SharedString,
    #[serde(default)]
    pub question: SharedString,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub multi_select: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: SharedString,
    #[serde(default)]
    pub description: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionAnswer {
    pub request_id: SharedString,
    pub answers: Vec<QuestionValues>,
    #[serde(default)]
    pub skipped: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestionValues {
    pub id: SharedString,
    pub values: Vec<SharedString>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlanApproval {
    /// `enter` or `exit`.
    pub action: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<SharedString>,
}

/// A question its agent is still writing, never saved.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuestionDraft {
    /// The call that writes it.
    pub id: SharedString,
    pub revision: u64,
    pub questions: Vec<QuestionItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
}

/// Input an MCP server asks for, whose form its computer keeps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Elicitation {
    pub id: SharedString,
    pub run_id: SharedString,
    pub revision: u64,
    /// `pending`, `accepted`, `declined` or `cancelled`.
    pub status: SharedString,
    /// `form` or `url`.
    pub mode: SharedString,
    pub server_name: SharedString,
    /// When it asked, as a question says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<SharedString>,
}

/// A message the running reply took.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Steering {
    pub id: SharedString,
    pub text: SharedString,
    pub run_id: SharedString,
    pub sequence: u64,
}

/// The sub-agent a message is about, on whose page its user wrote it: the agent of the chat, which alone can
/// reach that one, is told so (`providers::about` of the core).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    /// Its id among the sub-agents of the chat's replies.
    pub id: SharedString,
    pub name: SharedString,
    /// What its CLI knows it by, where that said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<SharedString>,
}

/// Where a steer arrived among its reply's work: after this many of its records.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SteeringPlace {
    pub id: SharedString,
    pub after: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<SharedString>>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub about: Option<About>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compaction {
    pub id: SharedString,
    pub revision: u64,
    /// `running` or `complete`.
    pub status: SharedString,
    /// `manual`, `auto` or `unknown`.
    pub trigger: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_revision: Option<u64>,
    /// How many of its reply's records came before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
}

/// The files a reply edited.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileChanges {
    pub revision: u64,
    pub edits: Vec<FileEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited: Option<bool>,
}

/// Which of a reply's edits are undone (src/lib/undone-edits.ts), under a revision of its own: of two copies
/// the later stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UndoneEdits {
    pub revision: u64,
    /// The files as the edits name them.
    pub files: Vec<SharedString>,
    #[serde(default, skip_serializing_if = "no")]
    pub all: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileEdit {
    pub id: SharedString,
    pub files: Vec<FilePatch>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePatch {
    pub path: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_path: Option<SharedString>,
    /// `added`, `modified`, `deleted` or `renamed`.
    pub kind: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hunks: Option<Vec<Hunk>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    /// Each after its sign: a space, `-` or `+`.
    pub lines: Vec<SharedString>,
}

/// The steps of a plan another release drove.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowProgress {
    pub revision: u64,
    pub name: SharedString,
    pub steps: Vec<WorkflowStep>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowStep {
    pub title: SharedString,
    pub status: StepStatus,
}

/// Claude Code's own workflows a reply ran.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NativeWorkflows {
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited: Option<bool>,
    pub runs: Vec<NativeRun>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeRun {
    pub id: SharedString,
    pub task_id: SharedString,
    pub run_id: SharedString,
    pub name: SharedString,
    pub status: StepStatus,
    pub description: SharedString,
    pub script_path: SharedString,
    pub error: SharedString,
    pub phases: Vec<NativePhase>,
    pub agents: Vec<NativeAgent>,
    #[serde(default)]
    pub tokens: Option<u64>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NativePhase {
    pub index: u64,
    pub title: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeAgent {
    pub index: u64,
    pub id: SharedString,
    pub label: SharedString,
    #[serde(default)]
    pub phase_index: Option<u64>,
    pub model: SharedString,
    pub status: StepStatus,
    #[serde(default)]
    pub tokens: Option<u64>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    pub result: SharedString,
}

/// A comment the agent sent the user as a message while its reply went on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Interim {
    pub id: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<SharedString>,
}

/// The latest rest of a running reply's agent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resting {
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_next: Option<SharedString>,
}

/// The usage limit that stopped a reply, in the provider's words.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageLimit {
    pub revision: u64,
    pub text: SharedString,
}

/// When a chat goes on by itself once its limit resets, or that it no longer will.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoContinue {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<SharedString>,
}

/// The chat whose agent wrote a message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FromChat {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_id: Option<SharedString>,
    pub name: SharedString,
}

/// The background work whose report a message is: `monitor`, `command` or `work`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FromWork {
    pub kind: SharedString,
}

/// A chat an agent's message came from, with what came of that chat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sender {
    pub chat_id: SharedString,
    pub name: SharedString,
    /// `complete`, `error`, `cancelled` or `limited`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<SharedString>,
}

/// A message of a chat: the user's, or an agent's reply with its work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: SharedString,
    pub role: Role,
    #[serde(default, deserialize_with = "each")]
    pub blocks: Vec<Block>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub images: Vec<Image>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub skills: Vec<SkillReference>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub mentions: Vec<Mention>,
    /// The sub-agent the user's message is about.
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub about: Option<About>,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub created_at: SharedString,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<SharedString>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub usage: Option<Usage>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub rerouted: Option<Rerouted>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub goal: Option<Goal>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_usage: Option<Box<AccountUsage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_tokens_estimate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub time_spent: Option<Box<TimeSpent>>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub memory: Option<Box<MemoryUse>>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub settings: Option<Box<ChatSettings>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_name: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_label: Option<SharedString>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<SharedString>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub plan: Option<Box<Plan>>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub proposed_plans: Vec<ProposedPlan>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub visualizations: Vec<Visualization>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub artifacts: Vec<ArtifactRecord>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub published_artifacts: Vec<PublishedArtifact>,
    /// The files it showed: read them with `files`, which joins the three lists.
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub sent_files: Vec<SentFiles>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub extra_sent_files: Vec<SentFiles>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub later_sent_files: Vec<SentFiles>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub screens: Vec<ScreenCard>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub questions: Vec<Question>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub elicitations: Vec<Elicitation>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub steering: Vec<Steering>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub steering_places: Vec<SteeringPlace>,
    #[serde(default, skip_serializing_if = "no")]
    pub compact: bool,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub compactions: Vec<Compaction>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub file_changes: Option<Arc<FileChanges>>,
    /// Every one of those edits is undone, as releases before `undone_edits` tell it: read it through
    /// `all_undone`.
    #[serde(default, skip_serializing_if = "no")]
    pub files_undone: bool,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub undone_edits: Option<UndoneEdits>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub workflow: Option<Box<WorkflowProgress>>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub native_workflows: Option<Box<NativeWorkflows>>,
    /// The idle stretch a Claude reply waits in for its background work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_wait: Option<u64>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub interim: Vec<Interim>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub resting: Option<Resting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took_over: Option<SharedString>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub usage_limit: Option<UsageLimit>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub auto_continue: Option<AutoContinue>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub cut_off: Option<CutOff>,
    /// On the app's own message with which a chat goes on after a stop.
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub after_stop: Option<AfterStop>,
    /// `workflow` or `limit`, for a message the user did not write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_by: Option<SharedString>,
    #[serde(default, skip_serializing_if = "no")]
    pub idle_compact: bool,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub from_chat: Option<FromChat>,
    #[serde(
        default,
        deserialize_with = "maybe",
        skip_serializing_if = "Option::is_none"
    )]
    pub from_work: Option<FromWork>,
    #[serde(
        default,
        deserialize_with = "each",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub senders: Vec<Sender>,
    /// The chat among them whose agent needs this chat's answer, though it did not start it: the answer
    /// goes back to it and is nobody else's news.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_to: Option<SharedString>,
    /// The message of its chat with whose request that goes on by this one, for whoever had asked it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_on_with: Option<SharedString>,
    /// It is what this chat's agent had asked another chat's for, with which it goes on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asked_for: bool,
    /// How often this window changed it, which tells what is drawn of it that it is out of date.
    /// Never saved.
    #[serde(skip)]
    pub changes: u64,
    /// A number that stands for the saved text it was read from, until this window changes it.
    #[serde(skip)]
    pub read_as: Option<u64>,
    /// `time_spent` with what the reply read told apart by its calls, where its computer did not yet
    /// (`usage::time::apart`). Never saved.
    #[serde(skip)]
    pub time_told: Option<Box<TimeSpent>>,
}

impl Message {
    /// Where its time went, as its report and the panel tell it.
    pub fn time(&self) -> Option<&TimeSpent> {
        self.time_told.as_deref().or(self.time_spent.as_deref())
    }

    /// Counts a change this window made of it.
    pub fn changed(&mut self) {
        self.changes += 1;
        self.read_as = None;
    }

    pub fn is_reply(&self) -> bool {
        self.role == Role::Assistant
    }

    pub fn is_running(&self) -> bool {
        self.status == Status::Running
    }

    /// Whether it tells of steps its agent goes through.
    pub fn has_steps(&self) -> bool {
        match (&self.workflow, &self.plan) {
            (Some(workflow), _) => !workflow.steps.is_empty(),
            (None, Some(plan)) => !plan.steps.is_empty(),
            (None, None) => false,
        }
    }

    /// The parts of its answer, among its work.
    pub fn answers(&self) -> impl Iterator<Item = &str> {
        self.blocks.iter().filter_map(|block| match block {
            Block::Markdown { text } => Some(text.as_ref()),
            _ => None,
        })
    }

    /// Its answer, or what the user wrote (`messageText`).
    pub fn text(&self) -> String {
        let mut answer = self.answers();
        let mut text = answer.next().unwrap_or_default().to_owned();
        for more in answer {
            text.push_str("\n\n");
            text.push_str(more);
        }
        text
    }

    /// The calls of its work, in order.
    pub fn tools(&self) -> impl DoubleEndedIterator<Item = &Tool> {
        self.blocks.iter().filter_map(|block| match block {
            Block::Activity(activity) => activity.tool.as_deref(),
            _ => None,
        })
    }

    /// What its answer says first, as one line: a long one ends with its lesser points. A heading is
    /// passed over for what stands under it.
    pub fn first_words(&self) -> Option<String> {
        let mut texts = self.blocks.iter().rev().filter_map(|block| match block {
            Block::Markdown { text } if !text.trim().is_empty() => Some(text.as_ref()),
            _ => None,
        });
        let answer: &str = texts.next()?;
        let parts = || {
            answer
                .split("\n\n")
                .map(str::trim)
                .filter(|part| !part.is_empty())
        };
        let part = parts()
            .find(|part| !part.starts_with('#'))
            .or_else(|| parts().next())?;
        let part = part.trim_start_matches(['#', '>', ' ']);
        let part = part
            .strip_prefix("- ")
            .or(part.strip_prefix("* "))
            .unwrap_or(part);
        Some(part.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    /// Whether it asks something its user has yet to answer (`awaitingAnswer`).
    pub fn awaits_answer(&self) -> bool {
        self.is_running()
            && (self.questions.iter().any(|asked| asked.status == "pending")
                || self
                    .elicitations
                    .iter()
                    .any(|asked| asked.status == "pending"))
    }

    /// Since when it waits for its user: since the first of what they have yet to answer was asked. Nothing where the
    /// computer that runs it noted that of none, or not of all. Of one that was cut off its questions alone can still be
    /// answered: a plan its agent shows again, and a form's server is gone.
    pub fn asks_since(&self) -> Option<Millis> {
        let is_cut = self.cut_off().is_some();
        let questions = self.questions.iter();
        let questions = questions.filter(|asked| !is_cut || asked.plan_approval.is_none());
        let questions = questions.map(|asked| (&asked.status, &asked.asked_at));
        let forms = self.elicitations.iter().filter(|_| !is_cut);
        let forms = forms.map(|asked| (&asked.status, &asked.asked_at));
        let pending = questions
            .chain(forms)
            .filter(|(status, _)| *status == "pending");
        let times: Option<Vec<Millis>> = pending
            .map(|(_, at)| format::parse(at.as_deref()?))
            .collect();
        times?.into_iter().min()
    }

    /// What it asks that its user has yet to answer, in its own words.
    pub fn asks(&self) -> Option<SharedString> {
        let mut asked = self
            .questions
            .iter()
            .filter(|asked| asked.status == "pending");
        let asked = asked.next().filter(|_| self.is_running());
        if let Some(asked) = asked {
            return match &asked.plan_approval {
                Some(_) => Some("A plan to approve".into()),
                None => asked.questions.first().map(|own| own.question.clone()),
            };
        }
        self.awaits_answer().then(|| "Waits for you".into())
    }

    /// Whether it goes no further until its user answers (`heldForAnswer`).
    pub fn held_for_answer(&self) -> bool {
        let holds =
            |asked: &&Question| asked.status == "pending" && asked.nonblocking != Some(true);
        self.is_running()
            && (self.questions.iter().find(holds).is_some()
                || self
                    .elicitations
                    .iter()
                    .any(|asked| asked.status == "pending"))
    }

    /// Whether it compacts its context now: while a compaction of it runs, or, where it is one the
    /// user or the app asked for, until its compaction completed (`compactingNow`).
    pub fn is_compacting(&self) -> bool {
        let any = |status: &str| self.compactions.iter().any(|one| one.status == status);
        self.is_running()
            && if self.compact {
                !any("complete")
            } else {
                any("running")
            }
    }

    /// The rest its agent takes now: until when, and what it will do then (`restsNow`).
    pub fn rests(&self) -> Option<(u64, Option<&SharedString>)> {
        let resting = self.resting.as_ref().filter(|_| self.is_running())?;
        Some((resting.until?, resting.up_next.as_ref()))
    }

    /// Every group of files it showed, each once at its latest revision, the oldest first
    /// (`messageFiles`).
    pub fn files(&self) -> Vec<&SentFiles> {
        let mut groups: Vec<&SentFiles> = self.sent_files.iter().collect();
        for group in self.extra_sent_files.iter().chain(&self.later_sent_files) {
            match groups.iter().position(|known| known.id == group.id) {
                None => groups.push(group),
                Some(at) if groups[at].revision < group.revision => groups[at] = group,
                Some(_) => {}
            }
        }
        groups
    }

    /// What its reasoning, calls, comments and notes count, all but its answer.
    pub fn recorded_work(&self) -> u64 {
        let work = |block: &&Block| !matches!(block, Block::Markdown { .. });
        self.blocks.iter().filter(work).count() as u64
    }
}

impl Tool {
    /// How long it took itself, without the time it waited for the calls before it
    /// (`toolOwnElapsed`).
    pub fn own_elapsed(&self) -> Option<u64> {
        self.elapsed_ms
            .map(|elapsed| elapsed.saturating_sub(self.wait_ms.unwrap_or(0)))
    }

    /// What its command looks at, where all it does is look (`toolReads`). A Monitor's is what it waits
    /// for, and so is one left in the background.
    pub fn looks(&self) -> Option<&Reads> {
        let command = self.looking()?;
        let told = || command_reads::reads(command, self.shell.as_deref());
        self.looked.0.reads.get_or_init(told).as_ref()
    }

    /// Whether its command holds the end of a Markdown file's name, as every memory and every skill is one.
    /// Most do not, and need no reading for these.
    pub fn names_text(&self) -> bool {
        let command = self.command.as_deref().unwrap_or_default();
        let told = || command.contains(".md") || command.contains(".MD");
        *self.looked.0.names_text.get_or_init(told)
    }

    /// Its command, unless that is one that waits.
    fn looking(&self) -> Option<&SharedString> {
        let waits = self.background == Some(true) || self.operation.as_deref() == Some("monitor");
        let command = self.command.as_ref().filter(|own| !own.is_empty());
        command.filter(|_| !waits)
    }

    /// Its command where `looks` has yet to be told of it.
    pub fn unlooked(&self) -> Option<Unlooked> {
        let command = self.looking();
        let command = command.filter(|_| self.looked.0.reads.get().is_none())?;
        Some(Unlooked {
            command: command.clone(),
            shell: self.shell.clone(),
            looked: self.looked.clone(),
        })
    }

    /// What it looked at, by its command or by what its tool does; none where it did more (`toolAct`).
    pub fn act(&self) -> Option<Act> {
        if self.command.as_deref().is_some_and(|own| !own.is_empty()) {
            return self.looks().map(Reads::act);
        }
        match self.operation.as_deref() {
            Some("read" | "viewImage") => Some(Act::Read),
            Some("glob" | "grep") => Some(Act::Search),
            _ => None,
        }
    }

    /// Whether it is a rest of an agent's (`isRest`).
    pub fn is_rest(&self) -> bool {
        self.operation.as_deref() == Some("rest")
    }
}
