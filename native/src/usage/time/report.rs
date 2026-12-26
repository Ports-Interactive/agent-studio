//! What a time report holds (src/lib/time-report.ts): where the time of a reply, or of a whole
//! chat, went. Worked out from what is saved (reading.rs), and never saved itself.
use super::kinds::{Kind, Makeup};
use crate::{model::ActivityStatus, work::visual::Mark};
use gpui_kit::SharedString;

/// A kind's part of the time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub kind: Kind,
    pub ms: f64,
    pub share: f64,
}

/// Calls that did the same thing, together.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub mark: Mark,
    pub title: SharedString,
    /// The title is a command, shown as code.
    pub code: bool,
    pub detail: Option<SharedString>,
    pub hint: Option<SharedString>,
    pub ms: f64,
    pub count: usize,
    pub failed: usize,
}

/// A stretch of a reply's timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub kind: Kind,
    pub start: f64,
    pub ms: f64,
}

/// Something that ran from `start` for `ms` in a reply, to draw under its timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub title: SharedString,
    pub start: f64,
    pub ms: f64,
}

/// A step of a reply's plan, or the stretch a note of the model's began.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub title: SharedString,
    pub ms: f64,
    pub share: f64,
    pub makeup: Makeup,
    /// When it first began, in milliseconds into its reply.
    pub start: f64,
    /// How many times it was taken up: a plan's step can be left and returned to.
    pub stretches: usize,
    /// Which of the report's replies it belongs to, counted from one.
    pub reply: usize,
    /// Time no step or note covers: before the first, or while no step was in progress.
    pub rest: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub name: SharedString,
    pub task: Option<SharedString>,
    /// Unknown for one that still runs, or that ran before this was recorded.
    pub ms: Option<f64>,
    pub start: Option<f64>,
    pub status: ActivityStatus,
    pub background: bool,
    pub calls: usize,
    pub failed: usize,
    /// What it read, its other calls, and the rest, which is its model.
    pub makeup: Makeup,
    pub reply: usize,
}

impl Agent {
    /// How it ended, in a word, for one that did not simply finish (`agentOutcome`).
    pub fn outcome(&self) -> Option<&'static str> {
        Some(match self.status {
            ActivityStatus::Running if self.background => "In background",
            ActivityStatus::Running => "Running",
            ActivityStatus::Error => "Failed",
            ActivityStatus::Blocked => "Blocked",
            ActivityStatus::Cancelled => "Stopped",
            ActivityStatus::Unknown => "Unconfirmed",
            ActivityStatus::Complete => return None,
        })
    }
}

/// Commands of a kind, or calls that looked at something alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    pub mark: Mark,
    pub ms: f64,
    pub count: usize,
}

impl Group {
    pub fn name(&self) -> &'static str {
        match self.mark {
            Mark::Test => "Tests",
            Mark::Build => "Builds and checks",
            Mark::Lint => "Lint and format",
            Mark::Git => "Git",
            Mark::PullRequest => "Pull requests",
            Mark::Package => "Packages",
            Mark::Server => "Servers",
            Mark::Script => "Scripts",
            Mark::Container => "Containers",
            Mark::Network => "Network",
            Mark::Remote => "Remote computers",
            Mark::List => "Listing files",
            Mark::Read => "Reading files",
            Mark::Search => "Searching",
            Mark::Delete => "Deleting",
            Mark::Create => "Creating",
            Mark::Move => "Moving",
            Mark::Process => "Processes",
            Mark::Wait => "Waiting",
            Mark::Write => "Writing files",
            Mark::AgentCli => "Agent CLIs",
            _ => "Other commands",
        }
    }
}

/// A reply the report covers, named by what was asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub id: SharedString,
    pub label: SharedString,
    pub ms: f64,
    pub makeup: Makeup,
}

/// A measurement a reply made with the computer reserved: whether it ran beside other heavy work,
/// and what that was.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    pub reply: usize,
    pub clean: bool,
    pub beside: Option<SharedString>,
}

/// One reply's time in order, with what ran under it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    pub slices: Vec<Slice>,
    pub steps: Vec<Span>,
    pub agents: Vec<Span>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The replies' recorded time, with how many replies it covers and how many recorded none.
    pub ms: f64,
    pub replies: usize,
    pub missing: usize,
    /// By kind, largest first, kinds that took no time left out.
    pub parts: Vec<Part>,
    /// The same by family.
    pub families: Makeup,
    pub requests: u64,
    pub retries: u64,
    /// The plan's steps in the order they began, then what no step covered.
    pub steps: Vec<Step>,
    /// The stretches between the model's notes, in order.
    pub notes: Vec<Step>,
    pub agents: Vec<Agent>,
    /// What only looked, by what it looked at, longest first.
    pub reading: Vec<Group>,
    /// Commands by what they did, longest first, but those that only looked.
    pub commands: Vec<Group>,
    /// By the time the calls themselves ran, longest first.
    pub ran: Vec<Call>,
    /// By the time the model took to write them, longest first.
    pub written: Vec<Call>,
    /// Each reply the report covers, in order.
    pub list: Vec<Reply>,
    pub measurements: Vec<Measurement>,
    /// Of a report on one reply that recorded it.
    pub timeline: Option<Timeline>,
}

impl Report {
    /// Whether it says more than its total: shares, calls worth a row, or sub-agents.
    pub fn has_details(&self) -> bool {
        self.parts.iter().any(|part| part.kind != Kind::Unrecorded)
            || !self.ran.is_empty()
            || !self.written.is_empty()
            || !self.agents.is_empty()
            || !self.measurements.is_empty()
    }
}
