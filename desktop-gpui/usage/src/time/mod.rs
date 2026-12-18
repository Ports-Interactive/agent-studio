//! Duration ledgers, concurrent tools and sub-agents share one report in
//! desktop and the Viewer. A tool can overlap its siblings. Only ledger time
//! contributes to the wall-clock total.
mod analyze;
mod labels;
mod markdown;
use crate::ToolVisual;
pub use analyze::time_report;
pub use labels::*;
pub use markdown::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeFamily {
    Model,
    Work,
    Hold,
    Overhead,
    Unknown,
}

impl TimeFamily {
    pub const ALL: [Self; 5] = [
        Self::Model,
        Self::Work,
        Self::Hold,
        Self::Overhead,
        Self::Unknown,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Work => "Commands and tools",
            Self::Hold => "On hold",
            Self::Overhead => "Overhead",
            Self::Unknown => "Not recorded",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeKind {
    Waiting,
    Thinking,
    Writing,
    Calls,
    Commands,
    Tools,
    Agents,
    Hooks,
    User,
    Background,
    Held,
    Slot,
    Turn,
    Resting,
    Startup,
    Compaction,
    Other,
    Unrecorded,
}
impl TimeKind {
    pub const ALL: [Self; 18] = [
        Self::Waiting,
        Self::Thinking,
        Self::Writing,
        Self::Calls,
        Self::Commands,
        Self::Tools,
        Self::Agents,
        Self::Hooks,
        Self::User,
        Self::Background,
        Self::Held,
        Self::Slot,
        Self::Turn,
        Self::Resting,
        Self::Startup,
        Self::Compaction,
        Self::Other,
        Self::Unrecorded,
    ];
    pub fn parse(key: &str) -> Self {
        match key {
            "waiting" => Self::Waiting,
            "thinking" => Self::Thinking,
            "writing" => Self::Writing,
            "calls" => Self::Calls,
            "commands" => Self::Commands,
            "tools" => Self::Tools,
            "agents" => Self::Agents,
            "hooks" => Self::Hooks,
            "user" => Self::User,
            "background" => Self::Background,
            "held" => Self::Held,
            "slot" => Self::Slot,
            "turn" => Self::Turn,
            "resting" => Self::Resting,
            "startup" => Self::Startup,
            "compaction" => Self::Compaction,
            "unrecorded" => Self::Unrecorded,
            _ => Self::Other,
        }
    }
    pub fn family(self) -> TimeFamily {
        match self {
            Self::Waiting | Self::Thinking | Self::Writing | Self::Calls => TimeFamily::Model,
            Self::Commands | Self::Tools | Self::Agents | Self::Hooks => TimeFamily::Work,
            Self::User
            | Self::Background
            | Self::Held
            | Self::Slot
            | Self::Turn
            | Self::Resting => TimeFamily::Hold,
            Self::Startup | Self::Compaction | Self::Other => TimeFamily::Overhead,
            Self::Unrecorded => TimeFamily::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting for the model",
            Self::Thinking => "Thinking",
            Self::Writing => "Writing",
            Self::Calls => "Writing calls",
            Self::Commands => "Commands",
            Self::Tools => "Tools",
            Self::Agents => "Sub-agents",
            Self::Hooks => "Hooks",
            Self::User => "Waiting for you",
            Self::Background => "Background work",
            Self::Held => "Waiting for the computer",
            Self::Slot => "Waiting for a build slot",
            Self::Turn => "Waiting for its turn",
            Self::Resting => "Resting",
            Self::Startup => "Starting",
            Self::Compaction => "Compacting",
            Self::Other => "Other",
            Self::Unrecorded => "Not recorded",
        }
    }
    pub fn hint(self) -> Option<&'static str> {
        match self {
            Self::Calls => Some("The model writing commands, file contents and other calls"),
            Self::Waiting => Some("From each request until its answer began"),
            Self::Background => Some("The reply waited for work it left running"),
            Self::Held => Some("Another chat had the computer reserved for a measurement"),
            Self::Slot => Some("The builds running left no room for its build"),
            Self::Turn => {
                Some("Another chat held what it reserved, such as its repository’s landing")
            }
            Self::Resting => Some("The agent slept between its checks"),
            Self::Startup => Some("Before the agent took the message"),
            Self::Unrecorded => Some("Replies from before this was recorded, or cut off"),
            _ => None,
        }
    }
}

pub fn command_group_name(icon: &str) -> &'static str {
    match icon {
        "test" => "Tests",
        "build" => "Builds and checks",
        "lint" => "Lint and format",
        "git" => "Git",
        "pullRequest" => "Pull requests",
        "package" => "Packages",
        "server" => "Servers",
        "script" => "Scripts",
        "container" => "Containers",
        "network" => "Network",
        "remote" => "Remote computers",
        "list" => "Listing files",
        "read" => "Reading files",
        "search" => "Searching",
        "delete" => "Deleting",
        "create" => "Creating",
        "move" => "Moving",
        "process" => "Processes",
        "wait" => "Waiting",
        "write" => "Writing files",
        "agentCli" => "Agent CLIs",
        _ => "Other commands",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimePart {
    pub kind: TimeKind,
    pub family: TimeFamily,
    pub name: String,
    pub ms: u64,
    pub share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyTime {
    pub family: TimeFamily,
    pub name: String,
    pub ms: u64,
    pub share: f64,
}

pub type Makeup = Vec<FamilyTime>;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimedCall {
    #[serde(flatten)]
    pub visual: ToolVisual,
    pub ms: u64,
    pub count: usize,
    pub failed: usize,
}

impl std::ops::Deref for TimedCall {
    type Target = ToolVisual;
    fn deref(&self) -> &Self::Target {
        &self.visual
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeSlice {
    pub kind: TimeKind,
    pub family: TimeFamily,
    pub start: u64,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeSpan {
    pub title: String,
    pub start: u64,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeStep {
    pub title: String,
    pub ms: u64,
    pub share: f64,
    pub makeup: Makeup,
    pub start: u64,
    pub stretches: usize,
    pub reply: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rest: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimedAgent {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    pub status: String,
    pub background: bool,
    pub calls: usize,
    pub failed: usize,
    pub makeup: Makeup,
    pub reply: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandGroup {
    pub icon: String,
    pub name: String,
    pub ms: u64,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyTime {
    pub id: String,
    pub label: String,
    pub ms: u64,
    pub makeup: Makeup,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimedMeasurement {
    pub reply: usize,
    pub clean: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beside: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimeReport {
    pub ms: u64,
    pub replies: usize,
    pub missing: usize,
    pub parts: Vec<TimePart>,
    pub families: Makeup,
    pub requests: u64,
    pub retries: u64,
    pub steps: Vec<TimeStep>,
    pub notes: Vec<TimeStep>,
    pub agents: Vec<TimedAgent>,
    pub commands: Vec<CommandGroup>,
    pub ran: Vec<TimedCall>,
    pub written: Vec<TimedCall>,
    pub list: Vec<ReplyTime>,
    pub measurements: Vec<TimedMeasurement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Vec<TimeSlice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_spans: Option<Vec<TimeSpan>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_spans: Option<Vec<TimeSpan>>,
}

impl TimeReport {
    pub fn has_details(&self) -> bool {
        self.parts.iter().any(|p| p.kind != TimeKind::Unrecorded)
            || !self.ran.is_empty()
            || !self.written.is_empty()
            || !self.agents.is_empty()
            || !self.measurements.is_empty()
    }
}
