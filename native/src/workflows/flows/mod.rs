//! The workflow store as the window holds it. The app keeps the store, this
//! computer's own or the relay's, and drives the runs (src-tauri/core/src/workflows); the window
//! reads it through the app, follows the documents it shows and asks for their changes (changes.rs),
//! as `startOnApp` of src/lib/workflow-client.svelte.ts has 1.x's page do.
mod alerts;
mod docs;
mod rows;

pub use docs::{Body, Look};
pub(super) use docs::{ReadDoc, ReadDocs};
pub use rows::{Runs, TRY, made, tried};

use super::{
    Listed,
    owned::{Known, Owned},
};
use crate::{
    client::{Client, Told},
    format::Millis,
    model::{Device, HasModel as _, Nav, Place, Workspace},
    sidebar,
};
use agent_studio_core::workflows::{
    model::{DriverChoice, Summary},
    store::Lease,
};
use docs::{Doc, Listing, State, StoreKind};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::{Rc, Weak},
    sync::Arc,
    time::Duration,
};

/// What the app tells as its workflows change.
const TOLD: &str = "studio-workflows";
/// How often the store is looked at beside what the app tells.
const LOOK: Duration = Duration::from_secs(10);

/// What stands beside a graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    /// How the step that is chosen is set up, else the workflow, or the run that shows.
    #[default]
    Step,
    Runs,
    /// The chat that makes it.
    Chat,
}

/// What the window keeps of the panel beside a graph, whichever that is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beside {
    pub tab: Tab,
    /// It was closed beside the graph, and opened over it where a window has no room for both.
    pub shut: bool,
    pub over: bool,
}

/// Keeps a document read while a view shows it.
#[derive(Clone)]
pub struct Following {
    _held: Rc<()>,
}

/// The parts of the model workflows read and change.
#[derive(Clone)]
pub struct Parts {
    pub client: Client,
    pub workspace: Entity<Workspace>,
    pub nav: Entity<Nav>,
    pub device: Entity<Device>,
}

pub struct Flows {
    pub(super) client: Client,
    workspace: Entity<Workspace>,
    nav: Entity<Nav>,
    device: Entity<Device>,
    state: State,
    /// Why the store cannot be read, or what the app says is wrong with it.
    error: SharedString,
    summaries: BTreeMap<SharedString, Arc<Summary>>,
    /// What the stores used before named, kept until the one in use has settled.
    previous: BTreeMap<SharedString, Arc<Summary>>,
    /// Whether the store in use listed its documents since it was chosen.
    listed: bool,
    revision: u64,
    /// How far the store's clock is ahead of this computer's.
    ahead: Millis,
    leases: HashMap<String, Lease>,
    docs: HashMap<SharedString, Doc>,
    followed: HashMap<SharedString, Weak<()>>,
    /// The chats this window gave to workflows, until the store lists them.
    mine: HashSet<SharedString>,
    /// Until the store has settled, the chats whose first message a workflow sent.
    began: HashSet<SharedString>,
    owned: Owned,
    rows: Vec<Listed>,
    running: Vec<Listed>,
    /// The runs of each saved workflow.
    of_workflow: HashMap<SharedString, Runs>,
    /// A look at the store is under way, and whether another follows it.
    listing: bool,
    again: bool,
    pub(super) beside: Beside,
    /// The run that tried each step last, by its workflow and its id.
    pub(super) tries: HashMap<(SharedString, SharedString), SharedString>,
    /// The run of a saved workflow the window shows in its place.
    pub(super) runs: HashMap<SharedString, SharedString>,
    /// Where the user chose to run the next dynamic workflow.
    driver: Option<DriverChoice>,
    /// A chat is being made a workflow's.
    converting: bool,
    _looks: Task<()>,
}

impl Flows {
    pub fn new(parts: Parts, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(parts.client.events(), |flows, _, told: &Told, cx| {
                if &*told.event == TOLD
                    && let Some(state) = told.read::<State>()
                {
                    flows.hear(state, cx);
                }
            })
            .detach();
            // Until the store settles, a chat a workflow started is known by its first message.
            cx.observe(&parts.workspace, |flows, _, cx| {
                if !flows.settled() && flows.others_began(cx) {
                    flows.sort_out(cx);
                }
            })
            .detach();
            let looks = cx.spawn(async move |flows, cx| {
                let first = flows.update(cx, |flows: &mut Self, _| {
                    let client = &flows.client;
                    client.call::<Option<State>>("workflows_state", json!({}))
                });
                let Ok(first) = first else { return };
                if let Ok(Some(state)) = first.await
                    && flows.update(cx, |flows, cx| flows.hear(state, cx)).is_err()
                {
                    return;
                }
                loop {
                    cx.background_executor().timer(LOOK).await;
                    if flows.update(cx, |flows, cx| flows.refresh(cx)).is_err() {
                        break;
                    }
                }
            });
            Self {
                client: parts.client,
                workspace: parts.workspace,
                nav: parts.nav,
                device: parts.device,
                state: State::default(),
                error: SharedString::default(),
                summaries: BTreeMap::new(),
                previous: BTreeMap::new(),
                listed: false,
                revision: 0,
                ahead: 0,
                leases: HashMap::new(),
                docs: HashMap::new(),
                followed: HashMap::new(),
                mine: HashSet::new(),
                began: HashSet::new(),
                owned: Owned::default(),
                rows: Vec::new(),
                running: Vec::new(),
                of_workflow: HashMap::new(),
                listing: false,
                again: false,
                beside: Beside::default(),
                tries: HashMap::new(),
                runs: HashMap::new(),
                driver: None,
                converting: false,
                _looks: looks,
            }
        })
    }

    /// What the app tells of the workflows it runs.
    fn hear(&mut self, state: State, cx: &mut Context<Self>) {
        if state.mode != self.state.mode {
            // Its runs go on from the other store.
            self.leave_store();
        }
        let moved =
            state.mode != StoreKind::Loading && (state.revision != self.revision || !self.listed);
        let shown = |state: &State| State {
            revision: 0,
            ..state.clone()
        };
        if shown(&state) != shown(&self.state) {
            let before = &self.state;
            let waited = state.unheard != before.unheard
                || state.asked != before.asked
                || state.missions != before.missions;
            self.error = state.error.clone();
            self.state = state;
            self.sort_out(cx);
            if waited {
                // Which chats wait for one they started hangs on these.
                cx.defer(sidebar::look_again);
            }
            cx.notify();
        } else {
            self.state = state;
        }
        if moved {
            self.refresh(cx);
        }
    }

    /// Keeps what the store left behind names, with what the stores before it named unless it had
    /// settled, until the next one has listed its documents.
    fn leave_store(&mut self) {
        if self.settled() {
            self.previous.clear();
        }
        self.previous.append(&mut self.summaries);
        self.listed = false;
        self.docs.clear();
        self.leases.clear();
        self.revision = 0;
    }

    /// Whether the store's runs name every chat of the workflows: it listed its documents since it
    /// was chosen, and it is the workspace's own, not this computer's standing in while the relay it
    /// is paired with has yet to answer. Until then what the stores before named, and every chat a
    /// workflow started, stays the workflows'.
    pub fn settled(&self) -> bool {
        self.listed && !self.state.stand_in
    }

    /// Takes in what changed in the store since the last look.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.listing {
            self.again = true;
            return;
        }
        // The app has yet to choose its store.
        if self.state.mode == StoreKind::Loading {
            return;
        }
        self.listing = true;
        self.again = false;
        let request = json!({ "request": { "op": "list", "since": self.revision } });
        let asked = self.client.call::<Listing>("workflow_store", request);
        cx.spawn(async move |flows, cx| {
            let listing = asked.await;
            let _ = flows.update(cx, |flows, cx| {
                flows.listing = false;
                flows.take(listing, cx);
                if std::mem::take(&mut flows.again) {
                    flows.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn take(&mut self, listing: Result<Listing, String>, cx: &mut Context<Self>) {
        let listing = match listing {
            Ok(listing) => listing,
            Err(error) => {
                if self.error != error {
                    self.error = error.into();
                    cx.notify();
                }
                return;
            }
        };
        // The app chose another store meanwhile, which it tells next.
        if listing.store != self.state.mode {
            return;
        }
        let now = cx.now();
        self.ahead = listing.now - now;
        let first = !std::mem::replace(&mut self.listed, true);
        let changed = first
            || !listing.docs.is_empty()
            || !listing.removed.is_empty()
            || !self.error.is_empty()
            || self.leases != listing.leases;
        self.error = SharedString::default();
        let mut alerts = Vec::new();
        for summary in listing.docs {
            let summary = Arc::new(summary);
            let raised = summary.alerts.iter().cloned();
            alerts.extend(raised.map(|alert| (summary.clone(), alert)));
            self.summaries.insert(summary.id.clone().into(), summary);
        }
        for id in &listing.removed {
            self.summaries.remove(id);
            self.docs.remove(id);
        }
        self.leases = listing.leases;
        self.revision = listing.revision;
        if self.settled() {
            self.previous.clear();
        }
        if !alerts.is_empty() {
            self.alert_once(&alerts, cx);
        }
        self.followed.retain(|_, held| held.strong_count() > 0);
        let followed = &self.followed;
        self.docs.retain(|id, _| followed.contains_key(id));
        if changed {
            self.sort_out(cx);
            cx.notify();
        }
        // The documents shown that moved.
        let stale: Vec<SharedString> = self
            .followed
            .keys()
            .filter(|id| {
                let known = self.summaries.get(*id);
                let shown = self.docs.get(*id);
                known.is_some_and(|summary| shown.is_none_or(|doc| doc.revision < summary.revision))
            })
            .cloned()
            .collect();
        if !stale.is_empty() {
            self.load(stale, cx).detach();
        }
    }

    /// Whether a workflow began other chats than those known.
    fn others_began(&self, cx: &App) -> bool {
        let rows = self.workspace.read(cx).rows();
        let mut count = 0;
        for row in rows.filter(|row| row.workflow_began) {
            if !self.began.contains(&row.id) {
                return true;
            }
            count += 1;
        }
        count != self.began.len()
    }

    /// Works out whose each chat is, and the rows the lists show, from what is known now.
    fn sort_out(&mut self, cx: &mut Context<Self>) {
        let own: HashSet<SharedString> = self.state.own.iter().chain(&self.mine).cloned().collect();
        let settled = self.settled();
        self.began = match settled {
            true => HashSet::new(),
            false => {
                let rows = self.workspace.read(cx).rows();
                let began = rows.filter(|row| row.workflow_began);
                began.map(|row| row.id.clone()).collect()
            }
        };
        let before = self.previous.iter();
        let before = before.filter(|(id, _)| !settled && !self.summaries.contains_key(*id));
        let owned = Owned::new(&Known {
            store: self.summaries.values().collect(),
            before: before.map(|(_, summary)| summary).collect(),
            own: &own,
            began: &self.began,
        });
        let mut changed = owned != self.owned;
        self.owned = owned;
        self.of_workflow = self.by_workflow();
        let rows = self.list();
        changed |= rows != self.rows;
        self.rows = rows;
        let going = self.summaries.values().filter(|summary| summary.active());
        let mut running: Vec<Listed> = going.map(|run| self.row(run, Some(run))).collect();
        // As the store lists them, the oldest first.
        running.sort_by_key(|run| (run.began, run.id.clone()));
        changed |= running != self.running;
        self.running = running;
        if changed {
            // It reads these as it looks, which it cannot while they change.
            cx.defer(sidebar::look_again);
        }
    }

    /// Whether the window shows the workflow or the run `id`: its page, its chat or the one about to
    /// begin, or a saved workflow's graph with that run in its place (`workflowOnScreen`, `runShown`).
    pub fn shows(&self, id: &str, cx: &App) -> bool {
        let shown = match self.nav.read(cx).place() {
            Place::Workflow(shown) => Some(shown),
            Place::Chat(chat) => self.shown_in(chat),
            Place::NewChat => {
                let draft = cx.model().next.read(cx).scratch();
                draft.and_then(|draft| draft.flow.as_ref()?.id.as_ref())
            }
            _ => None,
        };
        shown.is_some_and(|shown| shown == id || self.runs.get(shown).is_some_and(|run| run == id))
    }

    // ---- What is shown ---------------------------------------------------------------------------

    /// The time on the store's clock.
    pub fn now(&self, cx: &App) -> Millis {
        cx.now() + self.ahead
    }

    pub fn error(&self) -> &SharedString {
        &self.error
    }

    /// Why this computer cannot keep what its triggers saw.
    pub fn memory_error(&self) -> &SharedString {
        &self.state.memory_error
    }

    /// What is wrong with the store, or with what this computer keeps of it.
    pub fn trouble(&self) -> Option<&SharedString> {
        let mut said = [self.error(), self.memory_error()].into_iter();
        said.find(|said| !said.is_empty())
    }

    /// Which store is in use is not known yet.
    pub fn is_loading(&self) -> bool {
        self.state.mode == StoreKind::Loading
    }

    pub fn summary(&self, id: &str) -> Option<&Arc<Summary>> {
        self.summaries.get(id)
    }

    pub fn summaries(&self) -> impl Iterator<Item = &Arc<Summary>> {
        self.summaries.values()
    }

    /// The runs of the workflow `workflow`: the same list until one of them changes.
    pub fn runs_of(&self, workflow: &str) -> Option<&Runs> {
        self.of_workflow.get(workflow)
    }

    /// The run of the workflow `id` that shows in its place.
    pub fn run_shown(&self, id: &str) -> Option<&SharedString> {
        self.runs.get(id)
    }

    /// The run that tried the step `node` of the workflow `id` last.
    pub fn try_of(&self, id: &str, node: &str) -> Option<&SharedString> {
        self.tries
            .get(&(id.to_owned().into(), node.to_owned().into()))
    }

    pub fn lease(&self, run: &str) -> Option<&Lease> {
        self.leases.get(run)
    }

    /// The last look of the Watch trigger `node` of the workflow `id` on this computer.
    pub fn look(&self, id: &str, node: &str) -> Option<&Look> {
        self.state.watches.get(&format!("{id}:{node}"))
    }

    /// How many runs this computer drives that go on by themselves, paused ones aside.
    pub fn driven(&self) -> usize {
        self.state.running
    }

    /// The run whose orchestrator's chat `chat` is, driven here.
    pub fn mission_of(&self, chat: &str) -> Option<&SharedString> {
        self.state.missions.get(chat)
    }

    pub fn unheard(&self) -> &HashMap<SharedString, SharedString> {
        &self.state.unheard
    }

    pub fn asked(&self) -> &HashMap<SharedString, Vec<SharedString>> {
        &self.state.asked
    }

    pub fn listed(&self) -> &[Listed] {
        &self.rows
    }

    pub fn running(&self) -> &[Listed] {
        &self.running
    }

    pub fn owns(&self, chat: &str) -> bool {
        self.owned.all.contains(chat)
    }

    pub fn owned(&self) -> &HashSet<SharedString> {
        &self.owned.all
    }

    pub fn isolates(&self, chat: &str) -> bool {
        self.owned.isolated.contains(chat)
    }

    pub fn read_only(&self, chat: &str) -> bool {
        self.owned.read_only.contains(chat)
    }

    /// The workflow or run the chat `chat` is shown in (`chatWorkflow`).
    pub fn shown_in(&self, chat: &str) -> Option<&SharedString> {
        self.owned.shown_in.get(chat)
    }

    /// The workflow the chat `chat` makes or drives: a static one's assistant, or the orchestrator
    /// of a dynamic one the user started (`workflowOf`).
    pub fn made_in(&self, chat: &str) -> Option<&Arc<Summary>> {
        self.summaries.get(self.owned.made.get(chat)?)
    }

    /// The run the chat `chat` belongs to, or which writes to it (`runOf`).
    pub fn run_of(&self, chat: &str) -> Option<&Arc<Summary>> {
        self.summaries.get(self.owned.runs.get(chat)?)
    }

    /// Keeps `chat` out of the chat lists before the run or workflow it was given to is written.
    pub fn own(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        if self.mine.insert(chat.clone()) {
            self.sort_out(cx);
            cx.notify();
        }
    }

    /// A workflow or a run was just made with the chat `chat`, which shows beside its graph.
    pub(super) fn binds(&mut self, chat: Option<&SharedString>, cx: &mut Context<Self>) {
        self.beside.tab = Tab::Chat;
        if let Some(chat) = chat {
            self.own(chat, cx);
        }
        cx.notify();
    }

    /// Whether `chat` is a static workflow's assistant.
    pub fn assists(&self, chat: &str) -> bool {
        self.made_in(chat).is_some_and(|summary| !summary.is_run())
    }

    pub fn chosen_driver(&self) -> Option<&DriverChoice> {
        self.driver.as_ref()
    }

    pub fn choose_driver(&mut self, driver: DriverChoice, cx: &mut Context<Self>) {
        self.driver = Some(driver);
        cx.notify();
    }

    pub fn converting(&self) -> bool {
        self.converting
    }

    pub(super) fn set_converting(&mut self, converting: bool, cx: &mut Context<Self>) {
        self.converting = converting;
        cx.notify();
    }

    // ---- Documents -------------------------------------------------------------------------------

    /// Follows the document `id` for as long as the answer is held.
    pub fn follow(&mut self, id: &SharedString, cx: &mut Context<Self>) -> Following {
        let held = self.followed.get(id).and_then(Weak::upgrade);
        let held = held.unwrap_or_else(|| {
            let held = Rc::new(());
            self.followed.insert(id.clone(), Rc::downgrade(&held));
            held
        });
        if !self.docs.contains_key(id) {
            self.load(vec![id.clone()], cx).detach();
        }
        Following { _held: held }
    }

    /// The document `id` while something follows it, once it was read.
    pub fn doc(&self, id: &str) -> Option<&Doc> {
        self.docs.get(id)
    }

    /// Reads these documents and what their history gained.
    pub(super) fn load(&mut self, ids: Vec<SharedString>, cx: &mut Context<Self>) -> Task<()> {
        if self.state.mode == StoreKind::Loading {
            return Task::ready(());
        }
        let after: BTreeMap<&SharedString, u64> = ids
            .iter()
            .map(|id| (id, self.docs.get(id).map_or(0, |doc| doc.seq)))
            .collect();
        let request = json!({ "request": { "op": "read", "ids": ids, "events": after } });
        let asked = self.client.call::<ReadDocs>("workflow_store", request);
        let from = self.state.mode;
        cx.spawn(async move |flows, cx| {
            let read = asked.await;
            let _ = flows.update(cx, |flows, cx| {
                if flows.state.mode != from {
                    return;
                }
                match read {
                    Ok(read) => flows.show(read, cx),
                    Err(error) => {
                        flows.error = error.into();
                        cx.notify();
                    }
                }
            });
        })
    }

    fn show(&mut self, read: ReadDocs, cx: &mut Context<Self>) {
        let mut events = read.events;
        for doc in read.docs {
            // Reads may overlap: each entry is taken once, and no copy replaces a newer one.
            let shown = self.docs.remove(&doc.id);
            let known = shown.as_ref().map_or(0, |shown| shown.seq);
            let mut fresh = events.remove(&doc.id).unwrap_or_default();
            fresh.retain(|event| event.seq > known);
            let mut kept = shown.as_ref().map(|shown| shown.events.clone());
            let kept = kept.get_or_insert_default();
            if !fresh.is_empty() {
                Arc::make_mut(kept).extend(fresh);
            }
            let newer = shown.filter(|shown| shown.revision > doc.revision);
            let (revision, body) = match newer {
                Some(shown) => (shown.revision, shown.body),
                None => (doc.revision, doc.body),
            };
            let shown = Doc {
                revision,
                body,
                events: kept.clone(),
                seq: known.max(doc.seq),
            };
            self.docs.insert(doc.id, shown);
        }
        cx.notify();
    }

    /// The document `id` is no longer in the store.
    pub(super) fn forget(&mut self, id: &str, cx: &mut Context<Self>) {
        self.docs.remove(id);
        self.summaries.remove(id);
        self.sort_out(cx);
        cx.notify();
    }
}
