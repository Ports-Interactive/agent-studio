//! What a reply can wait on, and who spends that time (`timeKinds` and `timeFamilies` in
//! src/lib/time-report.ts).

/// What a reply waited on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Waiting,
    Thinking,
    Writing,
    Calls,
    Reading,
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
            "reading" => Self::Reading,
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
            Self::Reading => "Reading",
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

    pub fn family(self) -> Family {
        match self {
            Self::Waiting | Self::Thinking | Self::Writing | Self::Calls => Family::Model,
            Self::Reading => Family::Reading,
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

/// Kinds that belong together, by who spent the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Model,
    Reading,
    Work,
    Hold,
    Overhead,
    Unknown,
}

impl Family {
    const ALL: [Self; 6] = [
        Self::Model,
        Self::Reading,
        Self::Work,
        Self::Hold,
        Self::Overhead,
        Self::Unknown,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Reading => "Reading",
            Self::Work => "Commands and tools",
            Self::Hold => "On hold",
            Self::Overhead => "Overhead",
            Self::Unknown => "Not recorded",
        }
    }
}

/// Milliseconds by family, in the families' order.
pub(super) type Spent = [f64; 6];

/// What a stretch of time was made of: each family's share of it, in the families' order
/// (`makeupOf`).
pub(super) type Makeup = Vec<(Family, f64)>;

pub(super) fn makeup(spent: &Spent) -> Makeup {
    let total: f64 = spent.iter().sum();
    let families = Family::ALL.into_iter().zip(spent);
    families
        .filter(|(_, ms)| **ms > 0.)
        .map(|(family, ms)| (family, ms / total))
        .collect()
}
