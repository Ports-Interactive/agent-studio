//! What the app answers of the workflows it runs and of their store, and a document of the store as
//! the window holds it.
use crate::{format::Millis, model::read};
use agent_studio_core::workflows::{
    model::{Definition, DocKind, Event, Run, Summary, read_definition, read_run},
    store::Lease,
};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

/// Which store the app uses.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StoreKind {
    /// It has yet to choose one.
    #[default]
    Loading,
    Local,
    Relay,
}

/// A Watch trigger's last look on this computer, or the one it takes now.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    pub looking: bool,
    pub checked_at: Option<String>,
    pub items: Option<u64>,
    pub error: Option<String>,
    /// What the look waits for at its computer's reservations gate before it starts.
    pub waiting: Option<String>,
}

/// What the app shows of the workflows it runs (`state` in the core's workflows/supervisor.rs).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub mode: StoreKind,
    /// Whether its own store stands in for the relay's until the relay it is paired with names one.
    pub stand_in: bool,
    pub revision: u64,
    pub error: SharedString,
    pub memory_error: SharedString,
    /// By `<workflow>:<trigger step>`.
    pub watches: BTreeMap<String, Look>,
    /// How many of the runs it drives go on by themselves.
    pub running: usize,
    /// The run each orchestrator's chat drives here.
    pub missions: HashMap<SharedString, SharedString>,
    /// Chats of runs it drives that the store does not list yet.
    pub own: Vec<SharedString>,
    /// The chats agents started whose starters have yet to hear from them, with their reply's run.
    pub unheard: HashMap<SharedString, SharedString>,
    /// The chats whose agents asked others they did not start for something and have yet to hear it, each
    /// with those.
    pub asked: HashMap<SharedString, Vec<SharedString>>,
}

/// What changed in the store since a revision of it.
#[derive(Debug, Deserialize)]
pub struct Listing {
    pub revision: u64,
    pub now: Millis,
    #[serde(deserialize_with = "read::each")]
    pub docs: Vec<Summary>,
    #[serde(default)]
    pub removed: Vec<SharedString>,
    #[serde(default)]
    pub leases: HashMap<String, Lease>,
    #[serde(default)]
    pub store: StoreKind,
}

/// What a document of the store holds, or none of what this version reads.
#[derive(Clone, Debug)]
pub enum Body {
    Definition(Arc<Definition>),
    Run(Arc<Run>),
    Unread,
}

impl Body {
    fn read(kind: DocKind, body: &Value) -> Self {
        let read = match kind {
            DocKind::Definition => read_definition(body).map(|it| Self::Definition(Arc::new(it))),
            DocKind::Run => read_run(body).map(|it| Self::Run(Arc::new(it))),
        };
        read.unwrap_or(Self::Unread)
    }

    pub fn definition(&self) -> Option<&Arc<Definition>> {
        match self {
            Self::Definition(definition) => Some(definition),
            _ => None,
        }
    }

    pub fn run(&self) -> Option<&Arc<Run>> {
        match self {
            Self::Run(run) => Some(run),
            _ => None,
        }
    }
}

/// A document as a view shows it.
#[derive(Clone, Debug)]
pub struct Doc {
    pub revision: u64,
    pub body: Body,
    /// A run's history, the oldest entry first.
    pub events: Arc<Vec<Event>>,
    pub(super) seq: u64,
}

/// A document as the store answers it, read off the window's thread.
#[derive(Debug, Deserialize)]
#[serde(from = "RawDoc")]
pub struct ReadDoc {
    pub id: SharedString,
    pub revision: u64,
    pub body: Body,
    pub(super) seq: u64,
}

#[derive(Deserialize)]
struct RawDoc {
    id: SharedString,
    kind: DocKind,
    revision: u64,
    body: Value,
    #[serde(default)]
    seq: u64,
}

impl From<RawDoc> for ReadDoc {
    fn from(raw: RawDoc) -> Self {
        Self {
            body: Body::read(raw.kind, &raw.body),
            id: raw.id,
            revision: raw.revision,
            seq: raw.seq,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct ReadDocs {
    #[serde(default)]
    pub docs: Vec<ReadDoc>,
    #[serde(default)]
    pub events: HashMap<SharedString, Vec<Event>>,
}
