//! What a reply can wait on, and who spends that time (src/lib/time-report.ts).
use crate::look::Tokens;
use gpui_kit::Hsla;

/// What a reply waited on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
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

impl Kind {
    /// The kind a ledger names: one a later release adds counts with the rest.
    pub fn of(name: &str) -> Self {
        match name {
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

    pub fn name(self) -> &'static str {
        match self {
            Self::Commands => "Commands",
            Self::Tools => "Tools",
            Self::Agents => "Sub-agents",
            Self::Hooks => "Hooks",
            Self::Thinking => "Thinking",
            Self::Writing => "Writing",
            Self::Calls => "Writing calls",
            Self::Waiting => "Waiting for the model",
            Self::User => "Waiting for you",
            Self::Background => "Background work",
            Self::Held => "Waiting for the computer",
            Self::Slot => "Waiting for a build slot",
            Self::Turn => "Waiting for its turn",
            Self::Resting => "Resting",
            Self::Compaction => "Compacting",
            Self::Startup => "Starting",
            Self::Other => "Other",
            Self::Unrecorded => "Not recorded",
        }
    }

    /// What a name alone does not say, for hover.
    pub fn hint(self) -> Option<&'static str> {
        Some(match self {
            Self::Calls => "The model writing commands, file contents and other calls",
            Self::Waiting => "From each request until its answer began",
            Self::Background => "The reply waited for work it left running",
            Self::Held => "Another chat had the computer reserved for a measurement",
            Self::Slot => "The builds running left no room for its build",
            Self::Turn => "Another chat held what it reserved, such as its repository’s landing",
            Self::Resting => "The agent slept between its checks",
            Self::Startup => "Before the agent took the message",
            Self::Unrecorded => "Replies from before this was recorded, or cut off",
            _ => return None,
        })
    }

    pub fn family(self) -> Family {
        match self {
            Self::Waiting | Self::Thinking | Self::Writing | Self::Calls => Family::Model,
            Self::Commands | Self::Tools | Self::Agents | Self::Hooks => Family::Work,
            Self::User
            | Self::Background
            | Self::Held
            | Self::Slot
            | Self::Turn
            | Self::Resting => Family::Hold,
            Self::Startup | Self::Compaction | Self::Other => Family::Overhead,
            Self::Unrecorded => Family::Unknown,
        }
    }
}

/// Kinds that belong together, by who spent the time, which a chart shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Model,
    Work,
    Hold,
    Overhead,
    Unknown,
}

impl Family {
    const ALL: [Self; 5] = [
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

    pub fn color(self, look: &Tokens) -> Hsla {
        match self {
            Self::Model => look.time_model,
            Self::Work => look.time_work,
            Self::Hold => look.time_hold,
            Self::Overhead => look.time_overhead,
            Self::Unknown => look.time_unknown,
        }
    }
}

/// Milliseconds by family.
pub(super) type Spent = [f64; 5];

/// A family's part of a stretch of time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub family: Family,
    pub ms: f64,
    pub share: f64,
}

/// What a stretch of time was made of, in the families' order.
pub type Makeup = Vec<Share>;

/// What a stretch is made of whose families took so long.
pub(super) fn makeup(spent: &Spent) -> Makeup {
    let total: f64 = spent.iter().sum();
    let shares = Family::ALL.into_iter().filter_map(|family| {
        let ms = spent[family as usize];
        (ms > 0.).then(|| Share {
            family,
            ms,
            share: if total != 0. { ms / total } else { 0. },
        })
    });
    shares.collect()
}
