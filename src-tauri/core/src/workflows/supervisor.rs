//! The computer's side of workflows (docs/decisions/workflows-outside-chats.md), which a window did
//! before the app took it over (docs/decisions/one-core.md) (`WorkflowClient` in
//! src/lib/workflow-client.svelte.ts): which store it uses, this computer's own or the relay's once
//! it has one, the runs it claims, drives and hands over, and the schedules and triggers it
//! watches. Change both together.
//!
//! One computer drives each active run, the one holding its lease: renewed every 15 seconds, lost
//! after 60 without. A run goes to the computer it prefers, else, when that one is offline, to one it
//! may continue on: a server at once, a desktop after 30 seconds, any after two minutes without a
//! driver. A look every two seconds advances each run driven here on a thread of its own, so a step
//! that waits long, as a screen's action does, holds up no other run.
use super::{
    backend::Backend,
    engine::{static_run, Driver, Firing, Source},
    host::{Host, Writer, Written},
    js,
    model::{
        self, config, may_continue, read_definition, read_run, starts_by_itself, trigger_of, Actor,
        Definition, DocKind, EventInput, Overlap, Run, RunStatus, StartConfig, Summary,
        TriggerKind,
    },
    schedule::latest_slot,
    store::{Lease, Store, Write},
    studio::Studio,
    triggers::{self, Fire, TriggerWatch},
    watch::{self, Handed, Memory, Queued, Started, Verdict},
};
use crate::{relay_sync::json::text, App};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::{Duration, Instant},
};

/// How long a lease lasts, and how often its driver renews it.
pub const LEASE: i64 = 60_000;
const RENEW: Duration = Duration::from_secs(15);
/// How often the app looks at its workflows, and reads the store again.
const TICK: Duration = Duration::from_secs(2);
const REFRESH: Duration = Duration::from_secs(10);
/// How long the app waits, as it starts, for a window to end the replies its last stop interrupted,
/// as sends.rs does: what runs then needs no window.
const WINDOW_WAIT: Duration = Duration::from_secs(60);
/// How long the app waits, as it starts, for a relay it is paired with to name its store.
const RELAY_WAIT: Duration = Duration::from_secs(20);
const DAY: i64 = 24 * 60 * 60 * 1000;
/// What the window hears when what it shows of workflows changed.
pub const EVENT: &str = "studio-workflows";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A Watch trigger's last look on this computer, or the one it takes now.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub looking: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What the look waits for at its computer's reservations gate before it starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
}

/// A run driven here.
pub struct Held {
    pub driver: Mutex<Driver>,
    /// Its run as its last look left it, for those that follow it.
    pub run: Mutex<Arc<Run>>,
    renewed: Mutex<Instant>,
    busy: AtomicBool,
}

#[derive(Default)]
pub(super) struct Inner {
    pub backend: Option<Backend>,
    pub mode: &'static str,
    pub revision: u64,
    /// The store's clock less this computer's.
    pub offset: i64,
    pub summaries: BTreeMap<String, Summary>,
    pub leases: BTreeMap<String, Lease>,
    pub error: String,
    pub memory_error: String,
    /// The latest copies of runs that others drive, for the runs here that follow them.
    pub known: HashMap<String, (u64, Arc<Run>)>,
    pub definitions: HashMap<String, (u64, Arc<Definition>)>,
    fired: HashMap<String, i64>,
    unstarted: Vec<Fire>,
    looking: HashSet<String>,
    pub watches: BTreeMap<String, WatchStatus>,
    /// Chats of runs driven here that the store has not listed yet.
    pub own: BTreeSet<String>,
    refreshed: Option<Instant>,
    /// Whether the chosen store was read, so the chats its workflows drive are known.
    listed: bool,
    /// Whether the chosen store is this computer's own only while the relay it is paired with has
    /// yet to answer: the chats its runs name are not all the workflows', which the window keeps
    /// with them meanwhile.
    stand_in: bool,
    /// Whether sends heard of them once.
    roles_told: bool,
    /// What the window last heard.
    told: Value,
}

/// The app's workflows, for its life.
pub struct Workflows {
    pub(super) inner: Mutex<Inner>,
    pub(super) drivers: Mutex<HashMap<String, Arc<Held>>>,
    pub(super) woken: tokio::sync::Notify,
    started: Instant,
    /// The relay's store, as the poll of each pairing found it named, by the pairing.
    relay: Mutex<Option<(u64, u64)>>,
    /// Asks the next look to read the store again.
    pub(super) stale: AtomicBool,
    /// One look at a time.
    looking: Mutex<()>,
    /// One claim at a time, taken before `drivers`: a look and a run just created both claim.
    claiming: Mutex<()>,
    /// Whether a look ran since the app started, which a tool call waits for.
    pub(super) looked: AtomicBool,
    /// Whether a window told that it started, or none came in time.
    window: AtomicBool,
    watch: Mutex<TriggerWatch>,
    memory: Mutex<Option<Memory>>,
    memory_root: Mutex<Option<std::path::PathBuf>>,
    memory_saving: Mutex<()>,
    pub(super) host: Mutex<Option<Arc<Studio>>>,
    local: Mutex<Option<Arc<Store>>>,
}

impl Default for Workflows {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            drivers: Mutex::default(),
            woken: tokio::sync::Notify::new(),
            started: Instant::now(),
            relay: Mutex::default(),
            stale: AtomicBool::new(true),
            looking: Mutex::default(),
            claiming: Mutex::default(),
            looked: AtomicBool::new(false),
            window: AtomicBool::new(false),
            watch: Mutex::default(),
            memory: Mutex::default(),
            memory_root: Mutex::default(),
            memory_saving: Mutex::default(),
            host: Mutex::default(),
            local: Mutex::default(),
        }
    }
}

impl Workflows {
    pub(super) fn shared(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }
    /// The time in the store's clock.
    pub fn now(&self) -> i64 {
        crate::diagnostics::now_ms() as i64 + self.shared().offset
    }
    /// Looks again soon, reading the store first.
    pub fn nudge(&self) {
        self.stale.store(true, Ordering::SeqCst);
        self.woken.notify_one();
    }
    /// Looks again soon, as after a reply ended that a run may wait for.
    pub fn wake(&self) {
        self.woken.notify_one();
    }
    pub fn held(&self, id: &str) -> Option<Arc<Held>> {
        lock(&self.drivers).get(id).cloned()
    }
    /// Whether the app went on by itself after it started: a window told it began, or none came.
    pub fn going(&self) -> bool {
        self.window.load(Ordering::SeqCst) || self.started.elapsed() >= WINDOW_WAIT
    }
    /// The latest copy of a run: its driver's here, else the one last read.
    pub fn known_run(&self, id: &str) -> Option<Arc<Run>> {
        if let Some(held) = self.held(id) {
            return Some(lock(&held.run).clone());
        }
        self.shared().known.get(id).map(|(_, run)| run.clone())
    }
    /// This computer's own store.
    fn local(&self, app: &App) -> Option<Arc<Store>> {
        let mut local = lock(&self.local);
        if local.is_none() {
            let root = app.path().app_local_data_dir().ok()?.join("workflows");
            *local = Some(Arc::new(Store::new(root)));
        }
        local.clone()
    }
    pub(super) fn backend(&self) -> Option<Backend> {
        self.shared().backend.clone()
    }
}

/// What the window learns of the relay's store from each of its polls: the store's revision, which
/// names it (`workflows` in the revision answer).
pub fn probed(app: &App, link: u64, probe: Option<&Value>) {
    let Some(flows) = app.try_state::<Workflows>() else {
        return;
    };
    let revision = probe.and_then(|probe| probe["workflows"].as_u64());
    let next = revision.map(|revision| (link, revision));
    let moved = {
        let mut relay = lock(&flows.relay);
        let moved = *relay != next;
        if next.is_some() || relay.is_some_and(|(held, _)| held == link) {
            *relay = next;
        }
        moved
    };
    if moved {
        flows.nudge();
    }
}

/// A window started: it ended the replies the app's last stop interrupted, as sends.rs waits for.
pub fn window_started(app: &App) {
    if let Some(flows) = app.try_state::<Workflows>() {
        flows.window.store(true, Ordering::SeqCst);
        flows.woken.notify_one();
    }
}

/// Runs this computer's workflows, for the app's life.
pub fn keep_running(app: &App) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        loop {
            let flows = app.state::<Workflows>();
            tokio::select! {
                _ = tokio::time::sleep(TICK) => {}
                _ = flows.woken.notified() => {}
            }
            if crate::sends::paused(&app) {
                continue;
            }
            let work = app.clone();
            // A panic ends this look alone, with its report (panics.rs).
            let looked = crate::panics::caught(async move {
                crate::panics::spawn_blocking(move || look(&work))
                    .await
                    .map_err(|_| "A look at the workflows ended.".to_owned())
            });
            if looked.await.is_err() {
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        }
    });
}

/// The host the app's runs use.
pub fn host(app: &App) -> Arc<Studio> {
    let flows = app.state::<Workflows>();
    let mut host = lock(&flows.host);
    host.get_or_insert_with(|| Arc::new(Studio::new(app)))
        .clone()
}

/// Whether this app holds a relay pairing that it restores, restored yet or not (relay.rs).
fn restorable(app: &App) -> bool {
    let (Ok(installation), Ok(data)) = (
        crate::profiles::installation(app),
        app.path().app_local_data_dir(),
    ) else {
        return false;
    };
    crate::relay::restorable(&app.config().identifier, &installation.id, &data)
}

/// One look: the store chosen and read again, the runs claimed and advanced, the triggers fired.
pub fn look(app: &App) {
    let flows = app.state::<Workflows>();
    let Ok(_one) = flows.looking.try_lock() else {
        return;
    };
    let host = host(app);
    host.release_waiting();
    // The chats agents started need no store; their starters are woken once a window ended the
    // replies the app's last stop interrupted, as sends.rs waits for.
    if flows.going() {
        crate::started_chats::look(app);
    }
    if !choose(app, &flows) {
        tell(app, &flows);
        return;
    }
    let Some(backend) = flows.backend() else {
        return;
    };
    // What the triggers saw comes first: an event's overlap reads it, and memory that a trigger began
    // empty would neither hold what was saved nor ever be saved.
    flows.load_memory(app);
    let due = lock(&flows.inner)
        .refreshed
        .is_none_or(|at| at.elapsed() >= REFRESH);
    if due || flows.stale.swap(false, Ordering::SeqCst) {
        refresh(&flows, &backend);
    }
    supervise(app, &flows, &host, &backend);
    super::calls::check_waits(app);
    fire_schedules(&flows, &host, &backend);
    fire_triggers(&flows, &host, &backend);
    fire_watches(app, &flows, &host, &backend);
    fire_queue(app, &flows, &backend);
    flows.looked.store(true, Ordering::SeqCst);
    tell(app, &flows);
}

/// Uses the relay's store once it has one, this computer's own otherwise. Answers whether a store is
/// chosen.
fn choose(app: &App, flows: &Workflows) -> bool {
    let link = app
        .try_state::<crate::relay::Relay>()
        .and_then(|relay| relay.link())
        .map(|(_, link, _)| link);
    let verified = |link: u64| {
        app.try_state::<crate::relay_sync::Sync>()
            .is_some_and(|sync| sync.verified(link))
    };
    let named = (*lock(&flows.relay)).filter(|(at, _)| Some(*at) == link && verified(*at));
    // A pairing the app or its window has yet to restore counts as one: until then this computer's
    // store holds none of the relay's workflows, whose triggers' memory it would take for deleted.
    let restoring = link.is_none() && restorable(app);
    let next = match named {
        Some((link, _)) => Backend::Relay {
            app: app.clone(),
            link,
        },
        // A relay it is paired with names its store with the first poll, which a start waits for.
        None if (link.is_some() || restoring) && flows.started.elapsed() < RELAY_WAIT => {
            return false
        }
        None => match flows.local(app) {
            Some(store) => Backend::Local(store),
            None => return false,
        },
    };
    // This computer's own store stands in for the relay's while the relay it is paired with has yet
    // to answer; one that answered without naming a store keeps none, so this computer's is the one.
    flows.shared().stand_in = matches!(next, Backend::Local(_))
        && (restoring || link.is_some_and(|link| !verified(link)));
    let previous = flows.backend();
    if previous
        .as_ref()
        .is_some_and(|previous| previous.same(&next))
    {
        return true;
    }
    // Runs driven against the other store go on from this one.
    lock(&flows.drivers).clear();
    {
        let mut inner = flows.shared();
        inner.summaries.clear();
        inner.leases.clear();
        inner.known.clear();
        inner.revision = 0;
        inner.listed = false;
        inner.mode = next.kind();
        inner.backend = Some(next.clone());
    }
    if let (Backend::Relay { .. }, Some(store)) = (&next, flows.local(app)) {
        if previous.is_none_or(|previous| previous.kind() != "relay") {
            move_up(flows, &store, &next);
        }
    }
    refresh(flows, &next);
    true
}

/// Moves this computer's own workflows to the relay's store, once it has one.
fn move_up(flows: &Workflows, local: &Store, relay: &Backend) {
    let moved = || -> Result<(), String> {
        let docs = local.list(0)?;
        let docs = crate::relay_sync::json::list(&docs, "docs");
        if docs.is_empty() {
            return Ok(());
        }
        let there = relay.list(0)?;
        let there: HashSet<&str> = crate::relay_sync::json::list(&there, "docs")
            .iter()
            .filter_map(|doc| text(doc, "id"))
            .collect();
        for id in docs.iter().filter_map(|doc| text(doc, "id")) {
            let ids = [id.to_owned()];
            let read = local.read(&ids, &BTreeMap::from([(id.to_owned(), 0)]))?;
            let Some(doc) = read["docs"].get(0) else {
                continue;
            };
            if !there.contains(id) {
                let events = read["events"][id].as_array().cloned().unwrap_or_default();
                let events = events.into_iter().map(|mut event| {
                    if let Some(event) = event.as_object_mut() {
                        event.remove("seq");
                    }
                    serde_json::from_value(event).unwrap_or_default()
                });
                relay.put(Write {
                    id: id.to_owned(),
                    kind: serde_json::from_value(doc["kind"].clone()).unwrap_or(DocKind::Run),
                    expected: None,
                    body: doc["body"].clone(),
                    events: events.collect(),
                })?;
            }
            // The relay holds it from now on; a copy kept here would bring it back once deleted
            // there.
            local.remove(id, doc["revision"].as_u64().unwrap_or_default())?;
        }
        Ok(())
    };
    if let Err(error) = moved() {
        flows.shared().error =
            format!("Workflows of this computer could not move to the relay: {error}");
    }
}

/// Takes in what changed in the store since the last look.
pub(super) fn refresh(flows: &Workflows, backend: &Backend) {
    let since = flows.shared().revision;
    let listed = backend.list(since);
    let mut inner = flows.shared();
    inner.refreshed = Some(Instant::now());
    if !inner
        .backend
        .as_ref()
        .is_some_and(|held| held.same(backend))
    {
        return;
    }
    let listed = match listed {
        Ok(listed) => listed,
        Err(error) => {
            inner.error = error;
            return;
        }
    };
    inner.error.clear();
    inner.listed = true;
    if let Some(now) = listed["now"].as_i64() {
        inner.offset = now - crate::diagnostics::now_ms() as i64;
    }
    for doc in crate::relay_sync::json::list(&listed, "docs") {
        // A summary this release cannot read stays out.
        if let Ok(summary) = serde_json::from_value::<Summary>(doc.clone()) {
            inner
                .own
                .retain(|chat| !summary.conversations.contains(chat));
            inner.summaries.insert(summary.id.clone(), summary);
        }
    }
    for id in crate::relay_sync::json::list(&listed, "removed") {
        if let Some(id) = id.as_str() {
            inner.summaries.remove(id);
        }
    }
    inner.leases = serde_json::from_value(listed["leases"].clone()).unwrap_or_default();
    inner.revision = listed["revision"].as_u64().unwrap_or(inner.revision);
}

/// The store, as a driver writes its run there.
struct Store_(Backend);
impl Writer for Store_ {
    fn put(
        &self,
        id: &str,
        expected: u64,
        body: &Value,
        events: &[EventInput],
    ) -> Result<Written, String> {
        let put = self.0.put(Write {
            id: id.into(),
            kind: DocKind::Run,
            expected: Some(expected),
            body: body.clone(),
            events: events.to_vec(),
        })?;
        if put["ok"] == true {
            return Ok(Written::Kept(put["doc"]["revision"].as_u64().unwrap_or(0)));
        }
        let current = &put["current"];
        Ok(Written::Newer(current.is_object().then(|| {
            let revision = current["revision"].as_u64().unwrap_or(0);
            (current["body"].clone(), revision)
        })))
    }
}

/// Whether this computer may drive a run now (`eligible`).
fn eligible(flows: &Workflows, host: &Studio, summary: &Summary, now: i64) -> bool {
    let me = host.here().environment;
    let inner = flows.shared();
    let lease = inner.leases.get(&summary.id);
    if lease.is_some_and(|lease| lease.expires_at > now && lease.holder != me) {
        return false;
    }
    if lease.is_some_and(|lease| lease.holder == me) {
        return true;
    }
    let preferred = summary.preferred.as_deref().unwrap_or_default();
    if preferred == me || preferred.is_empty() {
        return true;
    }
    if !may_continue(summary.elsewhere, summary.continue_on.as_deref(), &me) {
        return false;
    }
    let since = now
        - lease.map_or_else(
            || js::parse_date(&summary.updated_at).unwrap_or(now),
            |lease| lease.expires_at,
        );
    drop(inner);
    // The computer a run prefers drives it while it is online, unless it leaves it for long.
    if host.online(preferred) == Some(true) && since < 120_000 {
        return false;
    }
    since >= if host.server() { 0 } else { 30_000 }
}

/// Claims the runs this computer drives and advances each.
fn supervise(app: &App, flows: &Workflows, host: &Arc<Studio>, backend: &Backend) {
    let me = host.here().environment;
    let now = flows.now();
    let runs: Vec<Summary> = flows
        .shared()
        .summaries
        .values()
        .filter(|summary| summary.is_run())
        .cloned()
        .collect();
    for summary in runs {
        let own = flows.held(&summary.id);
        if !summary.active() {
            if let Some(own) = own {
                let ended = !lock(&own.run).status.active();
                if ended {
                    lock(&flows.drivers).remove(&summary.id);
                    let _ = backend.lease(&summary.id, &me, LEASE, true);
                }
            }
            continue;
        }
        if own.is_some() || !eligible(flows, host, &summary, now) {
            continue;
        }
        // A webhook's run whose trigger lets an earlier run end first waits for it.
        if summary.pending == Some(true) && !pending_may_start(app, flows, &summary.id, backend) {
            continue;
        }
        claim(flows, host, backend, &summary.id);
    }
    let drivers: Vec<(String, Arc<Held>)> = lock(&flows.drivers)
        .iter()
        .map(|(id, held)| (id.clone(), held.clone()))
        .collect();
    for (id, held) in drivers {
        if held.busy.swap(true, Ordering::SeqCst) {
            continue;
        }
        let app = app.clone();
        let (host, backend) = (host.clone(), backend.clone());
        // Each run on a thread of its own, its panic its own (panics.rs).
        crate::runtime::spawn(crate::panics::caught(async move {
            let advanced = crate::panics::spawn_blocking(move || {
                advance(&app, &id, &held, &host, &backend);
                held.busy.store(false, Ordering::SeqCst);
            });
            advanced.await.map_err(|_| "A run's look ended.".to_owned())
        }));
    }
}

/// Takes a run this computer may drive, under its lease. A look and a run just created both claim,
/// and the lease is this computer's either way: one at a time, so the run gets one driver here.
pub(super) fn claim(flows: &Workflows, host: &Arc<Studio>, backend: &Backend, id: &str) -> bool {
    let _one = lock(&flows.claiming);
    if flows.held(id).is_some() {
        return false;
    }
    let me = host.here().environment;
    let granted = backend.lease(id, &me, LEASE, false);
    if !granted.is_ok_and(|lease| lease["granted"] == true) {
        return false;
    }
    let ids = [id.to_owned()];
    let Ok(read) = backend.read(&ids, &BTreeMap::new()) else {
        return false;
    };
    let doc = &read["docs"][0];
    let (Some(mut run), Some(mut revision)) = (read_run(&doc["body"]), doc["revision"].as_u64())
    else {
        return false;
    };
    if run.pending == Some(true) {
        // A webhook's request: the run is built from its workflow here.
        match materialize(flows, host, backend, id, &run, revision) {
            Some((built, at)) => (run, revision) = (built, at),
            None => return false,
        }
    }
    let writer = Arc::new(Store_(backend.clone()));
    let mut driver = Driver::new(id.into(), run.clone(), revision, host.clone(), writer);
    if run.status == RunStatus::Running {
        let name = host.here().name;
        let told = EventInput::new("driver", format!("Driven by {name}"));
        driver.event(told.about("environmentId", &me));
    }
    let held = Arc::new(Held {
        driver: Mutex::new(driver),
        run: Mutex::new(Arc::new(run)),
        renewed: Mutex::new(Instant::now()),
        busy: AtomicBool::new(false),
    });
    lock(&flows.drivers).insert(id.into(), held);
    true
}

/// One look at a run driven here: its lease renewed, what others wrote taken in, then a tick.
fn advance(app: &App, id: &str, held: &Held, host: &Arc<Studio>, backend: &Backend) {
    let flows = app.state::<Workflows>();
    let me = host.here().environment;
    let drop_it = || {
        let mut drivers = lock(&flows.drivers);
        if drivers
            .get(id)
            .is_some_and(|known| std::ptr::eq(&**known, held))
        {
            drivers.remove(id);
        }
    };
    let mut driver = lock(&held.driver);
    if lock(&held.renewed).elapsed() >= RENEW {
        match backend.lease(id, &me, LEASE, false) {
            Ok(lease) if lease["granted"] == true => {
                *lock(&held.renewed) = Instant::now();
                driver.suspended = false;
            }
            // Another computer drives it now.
            Ok(_) => return drop_it(),
            Err(_) => {
                // Without a confirmed lease nothing new starts; past its end, another computer
                // drives.
                driver.suspended = true;
                if lock(&held.renewed).elapsed() > Duration::from_millis(LEASE as u64) {
                    return drop_it();
                }
            }
        }
    }
    let listed = flows
        .shared()
        .summaries
        .get(id)
        .map(|summary| summary.revision);
    if listed.is_some_and(|revision| revision > driver.revision) {
        let ids = [id.to_owned()];
        if let Ok(read) = backend.read(&ids, &BTreeMap::new()) {
            let doc = &read["docs"][0];
            if let (Some(theirs), Some(revision)) =
                (read_run(&doc["body"]), doc["revision"].as_u64())
            {
                driver.absorb(&theirs, revision);
            }
        }
    }
    follow_children(&flows, &driver.run, backend);
    let before = driver.revision;
    if let Err(error) = driver.tick() {
        flows.shared().error = error;
    }
    // What it wrote reaches the window with the next look, which reads the store again.
    if driver.revision != before {
        flows.stale.store(true, Ordering::SeqCst);
    }
    if driver.removed {
        return drop_it();
    }
    publish(app, &flows, held, &driver);
    if !driver.run.status.active() {
        drop_it();
        let _ = backend.lease(id, &me, LEASE, true);
        flows.nudge();
    }
}

/// A run driver's progress, for those following it, and the chats it started, which the chat lists
/// leave out from the start.
pub(super) fn publish(app: &App, flows: &Workflows, held: &Held, driver: &Driver) {
    let open = |run: &Run| -> Vec<String> {
        let sessions = run
            .sessions
            .iter()
            .filter(|session| session.ended_at.is_none());
        sessions
            .map(|session| session.conversation_id.clone())
            .collect()
    };
    let before = std::mem::replace(&mut *lock(&held.run), Arc::new(driver.run.clone()));
    // An orchestrator's chat that changed is told at once: its next message names its workflow.
    let moved = open(&before) != open(&driver.run);
    let added = {
        let mut inner = flows.shared();
        let owned = driver
            .run
            .agents
            .iter()
            .filter(|agent| driver.run.owns_chat(agent));
        let mut added = false;
        for agent in owned {
            let listed = inner.summaries.get(&driver.id);
            let known = listed
                .is_some_and(|summary| summary.conversations.contains(&agent.conversation_id));
            if !known {
                added |= inner.own.insert(agent.conversation_id.clone());
            }
        }
        added
    };
    if added || moved {
        roles(app, flows);
    }
}

/// Reads the runs a driver's run started once their summary shows they ended.
fn follow_children(flows: &Workflows, run: &Run, backend: &Backend) {
    for child in run.children.iter().filter(|child| child.status.active()) {
        if flows.held(&child.run_id).is_some() {
            continue;
        }
        let (listed, known) = {
            let inner = flows.shared();
            let listed = inner.summaries.get(&child.run_id).cloned();
            let known = inner
                .known
                .get(&child.run_id)
                .map(|(revision, _)| *revision);
            (listed, known)
        };
        let Some(listed) = listed.filter(|listed| !listed.active()) else {
            continue;
        };
        if known.is_some_and(|known| known >= listed.revision) {
            continue;
        }
        let ids = [child.run_id.clone()];
        let Ok(read) = backend.read(&ids, &BTreeMap::new()) else {
            continue;
        };
        let doc = &read["docs"][0];
        if let (Some(found), Some(revision)) = (read_run(&doc["body"]), doc["revision"].as_u64()) {
            let mut inner = flows.shared();
            inner
                .known
                .insert(child.run_id.clone(), (revision, Arc::new(found)));
        }
    }
}

/// The chats the app's workflows work in, which never go on by themselves, and which of them
/// orchestrate a dynamic workflow or assist with a static one (`workflowRoles`).
pub fn roles(app: &App, flows: &Workflows) {
    if !flows.shared().listed {
        return;
    }
    let chats = workflow_chats(flows);
    let mut missions = HashMap::new();
    // Never a driver's own lock: the one advancing may be the caller (`publish`, `adopt`).
    for (id, held) in lock(&flows.drivers).iter() {
        let run = lock(&held.run).clone();
        for session in run
            .sessions
            .iter()
            .filter(|session| session.ended_at.is_none())
        {
            missions.insert(session.conversation_id.clone(), id.clone());
        }
    }
    let assistants = flows
        .shared()
        .summaries
        .values()
        .filter(|summary| !summary.is_run() && summary.parent.is_none())
        .filter_map(|summary| summary.chat.clone())
        .collect();
    let told = crate::sends::WorkflowChats {
        chats,
        missions,
        assistants,
    };
    crate::sends::workflow_chats(app, told);
}

/// Every chat a workflow started or talks in (`chats`).
pub fn workflow_chats(flows: &Workflows) -> HashSet<String> {
    let inner = flows.shared();
    let mut chats: HashSet<String> = inner.own.iter().cloned().collect();
    for summary in inner.summaries.values() {
        chats.extend(summary.owned_chats().cloned());
    }
    chats
}

/// Whether the app knows every workflow there is, or will: its store is listed, and is no stand-in for that of
/// the relay it pairs with.
pub fn is_settled(flows: &Workflows) -> bool {
    let inner = flows.shared();
    inner.listed && !inner.stand_in
}

#[cfg(test)]
impl Workflows {
    /// Has a run of this computer's own the chat, for a test.
    pub(crate) fn owns_for_a_test(&self, chat: &str) {
        self.shared().own.insert(chat.into());
    }
}

/// Whether a chat orchestrates a dynamic workflow this computer drives (`missionOf`).
pub fn orchestrates(flows: &Workflows, chat: &str) -> bool {
    let drivers = lock(&flows.drivers);
    let mut runs = drivers.values().map(|held| lock(&held.run).clone());
    runs.any(|run| {
        let mut sessions = run.sessions.iter();
        sessions.any(|session| session.ended_at.is_none() && session.conversation_id == chat)
    })
}

/// The chats that belong to runs, which raise no alerts of their own (`isolated`).
pub fn run_chats(flows: &Workflows) -> HashSet<String> {
    let inner = flows.shared();
    let mut chats: HashSet<String> = inner.own.iter().cloned().collect();
    for summary in inner.summaries.values().filter(|summary| summary.is_run()) {
        chats.extend(summary.owned_chats().cloned());
    }
    chats
}

// ---- Triggers --------------------------------------------------------------------------------------

/// Whether this computer runs a workflow's triggered runs: the computer it names, or any when it
/// names none, or, while that one is offline, one it may continue on: those it lists, or servers
/// when it lists none (`triggersHere`).
fn triggers_here(host: &Studio, summary: &Summary) -> bool {
    let me = host.here().environment;
    let runs_on = summary.runs_on.clone().filter(|at| !at.is_empty());
    let runs_on = runs_on.unwrap_or_else(|| me.clone());
    if runs_on == me {
        return true;
    }
    if host.online(&runs_on) == Some(true) {
        return false;
    }
    if !may_continue(summary.elsewhere, summary.continue_on.as_deref(), &me) {
        return false;
    }
    summary.continue_on.is_some() || host.server()
}

/// A saved workflow, read again only once it changed (`cachedDefinition`).
fn definition(
    flows: &Workflows,
    backend: &Backend,
    summary: &Summary,
) -> Option<(u64, Arc<Definition>)> {
    let known = flows.shared().definitions.get(&summary.id).cloned();
    if known
        .as_ref()
        .is_some_and(|(revision, _)| *revision >= summary.revision)
    {
        return known;
    }
    let read = read_definition_doc(backend, &summary.id)
        .map(|(revision, body)| (revision, Arc::new(body)));
    if let Some(read) = &read {
        flows
            .shared()
            .definitions
            .insert(summary.id.clone(), read.clone());
    }
    read.or(known)
}

/// A saved workflow as the store holds it now.
pub(super) fn read_definition_doc(backend: &Backend, id: &str) -> Option<(u64, Definition)> {
    let ids = [id.to_owned()];
    let read = backend.read(&ids, &BTreeMap::new()).ok()?;
    let doc = &read["docs"][0];
    (doc["kind"] == "definition").then_some(())?;
    Some((doc["revision"].as_u64()?, read_definition(&doc["body"])?))
}

/// Whether a workflow's trigger may start a run by itself at `at`, as it is saved now.
fn automatic_at(
    flows: &Workflows,
    backend: &Backend,
    summary: &Summary,
    node: &str,
    at: i64,
) -> bool {
    definition(flows, backend, summary)
        .is_none_or(|(_, definition)| starts_by_itself(&definition, node, at))
}

/// What a trigger does while a run it started still goes on, as its workflow is saved.
fn overlap_of(flows: &Workflows, backend: &Backend, summary: &Summary, node: &str) -> Overlap {
    let definition = definition(flows, backend, summary);
    let node = definition
        .as_ref()
        .and_then(|(_, definition)| definition.graph.node(node).cloned());
    node.map_or(Overlap::Parallel, |node| {
        config::<StartConfig>(&node, "start").overlap
    })
}

/// What came of an event that starts a run.
#[derive(Debug, PartialEq)]
enum Started_ {
    Start,
    Queue,
    Skip,
    None,
    Failed(String),
}

/// The run a trigger starts, from the workflow as saved now.
fn triggered(
    flows: &Workflows,
    host: &Studio,
    backend: &Backend,
    summary: &Summary,
    firing: Firing,
    actor: Actor,
    now: i64,
) -> Option<Run> {
    let (revision, definition) = read_definition_doc(backend, &summary.id)?;
    let definition = Arc::new(definition);
    flows
        .shared()
        .definitions
        .insert(summary.id.clone(), (revision, definition.clone()));
    let runs_on = Some(definition.runs_on.clone()).filter(|at| !at.is_empty());
    let driver = model::DriverChoice {
        preferred: runs_on.unwrap_or_else(|| host.here().environment),
        elsewhere: definition.elsewhere,
        continue_on: definition.continue_on.clone(),
    };
    let source = Source {
        id: &summary.id,
        revision,
        definition: &definition,
    };
    Some(static_run(
        &source,
        &BTreeMap::new(),
        driver,
        actor,
        Some(firing),
        now,
        || host.new_id(),
    ))
}

/// Starts the run an event calls for, under `id`, the same on every computer that sees the event,
/// unless its trigger lets an earlier run it started (for a Watch trigger, one for the same item)
/// end first (`startTriggered`).
#[allow(clippy::too_many_arguments)]
fn start_triggered(
    flows: &Workflows,
    host: &Studio,
    backend: &Backend,
    summary: &Summary,
    node: &str,
    id: &str,
    handed: Handed,
    actor: Actor,
    events: Vec<EventInput>,
    item: Option<&str>,
    slot: Option<model::Slot>,
) -> Started_ {
    let now = flows.now();
    // A paused workflow, or a trigger outside its days and hours, starts none by itself.
    if !automatic_at(flows, backend, summary, node, now) {
        return Started_::Skip;
    }
    let overlap = overlap_of(flows, backend, summary, node);
    let track = watch::track_of(&summary.id, node, item.unwrap_or_default());
    if overlap != Overlap::Parallel {
        let verdict = {
            let mut memory = lock(&flows.memory);
            let memory = memory.get_or_insert_default();
            let going = memory
                .runs
                .get(&track)
                .is_some_and(|started| still_going(flows, started, now));
            let waiting = memory.queue.iter().any(|queued| queued.track == track);
            watch::verdict(overlap, going, waiting)
        };
        match verdict {
            Verdict::Skip => return Started_::Skip,
            Verdict::Queue => {
                let queued = Queued {
                    track,
                    definition_id: summary.id.clone(),
                    node_id: node.into(),
                    run_id: id.into(),
                    trigger: handed,
                    actor: json!(actor),
                    slot,
                    at: js::iso(now),
                };
                lock(&flows.memory)
                    .get_or_insert_default()
                    .queue
                    .push(queued);
                flows.save_memory();
                return Started_::Queue;
            }
            Verdict::Start => {}
        }
    }
    let firing = Firing {
        node: node.into(),
        kind: Some(handed.kind.clone()),
        text: handed.text.unwrap_or_default(),
        payload: handed.payload,
        key: handed.key,
        previous: handed.previous,
        headers: None,
    };
    let Some(mut run) = triggered(flows, host, backend, summary, firing, actor, now) else {
        return Started_::None;
    };
    run.slot = slot;
    // Another computer that saw the same event already holds its run, or it was deleted: either way
    // the event is handled. A store that could not take it leaves the event to start again.
    let put = backend.put(Write {
        id: id.into(),
        kind: DocKind::Run,
        expected: None,
        body: run.body(),
        events,
    });
    if let Err(error) = put {
        return Started_::Failed(error);
    }
    if overlap != Overlap::Parallel {
        let mut memory = lock(&flows.memory);
        let started = Started {
            run_id: id.into(),
            at: js::iso(now),
        };
        memory.get_or_insert_default().runs.insert(track, started);
        drop(memory);
        flows.save_memory();
    }
    Started_::Start
}

/// Whether a run a trigger started last still goes on (`stillGoing`).
fn still_going(flows: &Workflows, started: &Started, now: i64) -> bool {
    let listed = flows
        .shared()
        .summaries
        .get(&started.run_id)
        .map(|summary| summary.status);
    watch::still_going(started, listed, now)
}

/// Starts the runs schedules call for, once per slot across computers.
fn fire_schedules(flows: &Workflows, host: &Studio, backend: &Backend) {
    let now = flows.now();
    let workflows: Vec<Summary> = flows
        .shared()
        .summaries
        .values()
        .filter(|summary| !summary.is_run() && !summary.schedules.is_empty())
        .cloned()
        .collect();
    let mut fired_any = false;
    for summary in workflows
        .iter()
        .filter(|summary| triggers_here(host, summary))
    {
        for schedule in &summary.schedules {
            let Some(slot) = latest_slot(&schedule.schedule(), now) else {
                continue;
            };
            let key = format!("{}:{}", summary.id, schedule.id);
            let fired = flows.shared().fired.get(&key).copied().unwrap_or(0);
            if fired >= slot {
                continue;
            }
            flows.shared().fired.insert(key.clone(), slot);
            // A slot more than a day old is not started late, nor one that came while its workflow
            // was paused or outside its trigger's days and hours.
            if slot < now - DAY {
                continue;
            }
            let node = schedule.node_id.clone().or_else(|| {
                let (_, definition) = read_definition_doc(backend, &summary.id)?;
                let mut nodes = definition.graph.nodes.into_iter();
                nodes.find(|node| node.kind == "start").map(|node| node.id)
            });
            let Some(node) =
                node.filter(|node| automatic_at(flows, backend, summary, node.as_str(), slot))
            else {
                continue;
            };
            let at = js::iso(slot);
            let handed = Handed {
                kind: "schedule".into(),
                text: Some(at.clone()),
                payload: Some(json!({"scheduledFor": at})),
                key: None,
                previous: None,
            };
            let actor = Actor::Schedule {
                schedule_id: schedule.id.clone(),
            };
            let started = start_triggered(
                flows,
                host,
                backend,
                summary,
                &node,
                &model::slot_run_id(&summary.id, &schedule.id, slot),
                handed,
                actor,
                vec![EventInput::new("started", "Started by its schedule")],
                None,
                Some(model::Slot {
                    schedule_id: schedule.id.clone(),
                    at,
                }),
            );
            // A slot whose run the store could not take starts at the next look, under the same id.
            if matches!(started, Started_::Failed(_)) {
                flows.shared().fired.insert(key, fired);
            }
            fired_any = true;
        }
    }
    if fired_any {
        refresh(flows, backend);
    }
}

/// Starts the runs that chat, workflow, computer and usage triggers call for.
fn fire_triggers(flows: &Workflows, host: &Studio, backend: &Backend) {
    let (watched, runs): (Vec<Summary>, Vec<Summary>) = {
        let inner = flows.shared();
        let all = inner.summaries.values();
        let watched = all
            .clone()
            .filter(|summary| !summary.is_run() && !summary.triggers.is_empty())
            .filter(|summary| triggers_here(host, summary))
            .cloned()
            .collect();
        (
            watched,
            all.filter(|summary| summary.is_run()).cloned().collect(),
        )
    };
    let hidden = workflow_chats(flows);
    let watched: Vec<&Summary> = watched.iter().collect();
    let runs: Vec<&Summary> = runs.iter().collect();
    let observed = lock(&flows.watch).observe(host, &watched, &runs, &hidden);
    let mut fires = std::mem::take(&mut flows.shared().unstarted);
    fires.extend(observed);
    let fired = !fires.is_empty();
    for fire in fires {
        let summary = flows.shared().summaries.get(&fire.definition).cloned();
        let Some(summary) = summary else {
            continue;
        };
        let handed = Handed {
            kind: fire.kind.word().into(),
            text: Some(fire.text.clone()),
            payload: Some(fire.payload.clone()),
            key: None,
            previous: None,
        };
        let actor = Actor::Trigger {
            node_id: fire.node.clone(),
            trigger: fire.kind.word().into(),
        };
        let told = format!(
            "Started by its {} trigger",
            fire.kind.label().to_lowercase()
        );
        let started = start_triggered(
            flows,
            host,
            backend,
            &summary,
            &fire.node,
            &triggers::run_id(&fire),
            handed,
            actor,
            vec![EventInput::new("started", told)],
            None,
            None,
        );
        if matches!(started, Started_::Failed(_)) {
            flows.shared().unstarted.push(fire);
        }
    }
    if fired {
        refresh(flows, backend);
    }
}

/// Starts the looks of Watch triggers that are due on this computer, each on a thread of its own
/// while the next looks go on (`fireWatches`).
fn fire_watches(app: &App, flows: &Workflows, host: &Arc<Studio>, backend: &Backend) {
    flows.load_memory(app);
    // What the last looks found before this start, for the triggers' settings.
    {
        let memory = lock(&flows.memory);
        let mut inner = flows.shared();
        for (key, state) in memory.iter().flat_map(|memory| &memory.watches) {
            if inner.watches.contains_key(key) || state.checked_at.is_none() {
                continue;
            }
            let told = WatchStatus {
                looking: false,
                checked_at: state.checked_at.clone(),
                items: state.items,
                error: state.error.clone().filter(|error| !error.is_empty()),
                waiting: None,
            };
            inner.watches.insert(key.clone(), told);
        }
    }
    let now = flows.now();
    let workflows: Vec<Summary> = flows
        .shared()
        .summaries
        .values()
        .filter(|summary| !summary.is_run())
        .cloned()
        .collect();
    for summary in workflows
        .iter()
        .filter(|summary| triggers_here(host, summary))
    {
        let Some((_, definition)) = definition(flows, backend, summary) else {
            continue;
        };
        for node in &definition.graph.nodes {
            if node.kind != "start" || trigger_of(node) != TriggerKind::Watch {
                continue;
            }
            // A watch looks only while it may start runs by itself, and looks at once when it may
            // again, since its interval has passed.
            if !starts_by_itself(&definition, &node.id, now) {
                continue;
            }
            let watch = config::<StartConfig>(node, "start").watch;
            let key = format!("{}:{}", summary.id, node.id);
            if js::trim(&watch.script).is_empty() || flows.shared().looking.contains(&key) {
                continue;
            }
            let signature = watch::signature(&watch);
            let unit = if watch.unit == model::Every::Hours {
                3_600_000
            } else {
                60_000
            };
            let every = watch.every as i64 * unit;
            // Changed settings look at once; otherwise a look waits its interval after the last.
            let due = {
                let memory = lock(&flows.memory);
                let state = memory.as_ref().and_then(|memory| memory.watches.get(&key));
                let last = state
                    .and_then(|state| state.checked_at.as_deref())
                    .and_then(js::parse_date);
                state.is_none_or(|state| state.looked_with.as_deref() != Some(&signature))
                    || last.is_none_or(|last| now - last >= every)
            };
            if !due {
                continue;
            }
            flows.shared().looking.insert(key.clone());
            let (app, host, backend) = (app.clone(), host.clone(), backend.clone());
            let (summary, node) = (summary.clone(), node.id.clone());
            crate::runtime::spawn(crate::panics::caught(async move {
                let looked = crate::panics::spawn_blocking(move || {
                    let flows = app.state::<Workflows>();
                    look_once(&flows, &host, &backend, &summary, &node, &watch, &signature);
                    flows.shared().looking.remove(&key);
                });
                looked.await.map_err(|_| "A watch's look ended.".to_owned())
            }));
        }
    }
    // What watches of workflows deleted since saw goes with them, but not while this computer's store
    // stands in for the relay's, which holds workflows this one does not.
    let (revision, stand_in) = {
        let inner = flows.shared();
        (inner.revision, inner.stand_in)
    };
    if revision > 0 && !stand_in {
        let known: HashSet<String> = flows.shared().summaries.keys().cloned().collect();
        let forgot = {
            let mut memory = lock(&flows.memory);
            memory.as_mut().is_some_and(|memory| {
                let before = memory.watches.len();
                memory.watches.retain(|key, _| {
                    let workflow = key.split(':').next().unwrap_or_default();
                    known.contains(workflow)
                });
                memory.watches.len() != before
            })
        };
        if forgot {
            flows.save_memory();
        }
    }
}

/// One look of a Watch trigger: its command's items, compared with what it saw before.
fn look_once(
    flows: &Workflows,
    host: &Studio,
    backend: &Backend,
    summary: &Summary,
    node: &str,
    watch: &model::Watch,
    signature: &str,
) {
    let key = format!("{}:{node}", summary.id);
    let before = lock(&flows.memory)
        .as_ref()
        .and_then(|memory| memory.watches.get(&key).cloned());
    flows
        .shared()
        .watches
        .entry(key.clone())
        .or_default()
        .looking = true;
    // A look that failed keeps what was seen, and the next one waits its interval.
    let failed = |error: String| {
        let checked_at = js::iso(flows.now());
        let kept = watch::Watched {
            seen: before
                .as_ref()
                .map(|before| before.seen.clone())
                .unwrap_or_default(),
            signature: before
                .as_ref()
                .map(|before| before.signature.clone())
                .unwrap_or_default(),
            items: before.as_ref().and_then(|before| before.items),
            checked_at: Some(checked_at.clone()),
            looked_with: Some(signature.into()),
            error: Some(error.clone()),
        };
        lock(&flows.memory)
            .get_or_insert_default()
            .watches
            .insert(key.clone(), kept);
        let told = WatchStatus {
            looking: false,
            checked_at: Some(checked_at),
            error: Some(error),
            ..WatchStatus::default()
        };
        flows.shared().watches.insert(key.clone(), told);
        flows.save_memory();
    };
    let outcome = match run_watch(flows, host, summary, watch, &key) {
        Ok(outcome) => outcome,
        Err(error) => return failed(error),
    };
    if outcome.interrupted || outcome.stopped {
        return failed("Its command was stopped.".into());
    }
    if outcome.timed_out {
        return failed(format!(
            "Its command ran past its {} seconds.",
            watch.timeout
        ));
    }
    if outcome.exit_code != Some(0) {
        let said = js::trim(&outcome.stderr);
        return failed(if said.is_empty() {
            let code = outcome
                .exit_code
                .map_or("null".into(), |code| code.to_string());
            format!("Its command ended with code {code}.")
        } else {
            said.into()
        });
    }
    let (items, problem) = watch::items(&outcome.stdout, &watch.id, &watch.version);
    if let (Some(problem), true) = (&problem, items.is_empty()) {
        return failed(problem.clone());
    }
    // A command changed since its last look watches anew.
    let seen = before
        .as_ref()
        .filter(|before| before.signature == signature)
        .map(|before| before.seen.clone());
    let changes = watch::changes(seen.as_ref(), &items, watch.initial);
    let changing: HashSet<&str> = changes.iter().map(|(item, _)| item.id.as_str()).collect();
    // Items listed now are kept, those gone are forgotten: one listed again is new.
    let mut next = BTreeMap::new();
    for item in &items {
        if !changing.contains(item.id.as_str()) {
            next.insert(item.id.clone(), item.version.clone());
        } else if let Some(version) = seen.as_ref().and_then(|seen| seen.get(&item.id)) {
            next.insert(item.id.clone(), version.clone());
        }
    }
    let mut unsaved = None;
    for (item, previous) in &changes {
        let handed = Handed {
            kind: "watch".into(),
            text: Some(js::pretty(&item.item)),
            payload: Some(item.item.clone()),
            key: Some(item.id.clone()),
            previous: Some(previous.clone()),
        };
        let id = model::event_run_id(&summary.id, node, &triggers::change_key(item, previous));
        let actor = Actor::Trigger {
            node_id: node.into(),
            trigger: "watch".into(),
        };
        let events = vec![EventInput::new("started", "Started by its watch trigger")];
        let started = start_triggered(
            flows,
            host,
            backend,
            summary,
            node,
            &id,
            handed,
            actor,
            events,
            Some(&item.id),
            None,
        );
        // A change whose run waits starts it later; a skipped one is looked at again, and so is
        // one whose run the store could not take.
        match started {
            Started_::Start | Started_::Queue => {
                next.insert(item.id.clone(), item.version.clone());
            }
            Started_::Failed(error) => unsaved = Some(error),
            _ => {}
        }
    }
    let error = unsaved
        .map(|error| format!("Could not start a run: {error}"))
        .or(problem);
    let checked_at = js::iso(flows.now());
    let watched = watch::Watched {
        seen: next,
        signature: signature.into(),
        checked_at: Some(checked_at.clone()),
        looked_with: Some(signature.into()),
        items: Some(items.len() as u64),
        error: error.clone(),
    };
    lock(&flows.memory)
        .get_or_insert_default()
        .watches
        .insert(key.clone(), watched);
    let told = WatchStatus {
        looking: false,
        checked_at: Some(checked_at),
        items: Some(items.len() as u64),
        error,
        waiting: None,
    };
    flows.shared().watches.insert(key, told);
    flows.save_memory();
    if !changes.is_empty() {
        flows.nudge();
    }
}

/// Runs a Watch trigger's command on its computer and waits for its end, saying what it waits for at
/// the reservations gate meanwhile.
fn run_watch(
    flows: &Workflows,
    host: &Studio,
    summary: &Summary,
    watch: &model::Watch,
    key: &str,
) -> Result<super::host::CommandOutcome, String> {
    let place = watch.location.clone().unwrap_or_default();
    let environment = if place.environment_id.is_empty() {
        host.here().environment
    } else {
        place.environment_id
    };
    if host.online(&environment) == Some(false) {
        let name = host.computer_name(&environment);
        return Err(format!(
            "{} is offline.",
            name.unwrap_or_else(|| "Its computer".into())
        ));
    }
    let job = host.start_command(super::host::Command {
        owner: summary.id.clone(),
        environment: environment.clone(),
        folder: place.path,
        shell: watch.shell,
        script: watch.script.clone(),
        params: serde_json::Map::new(),
        timeout: Some(watch.timeout).filter(|seconds| *seconds > 0),
    })?;
    loop {
        match host.poll_command(&environment, &summary.id, &job)? {
            super::host::Progress::Ended(outcome) => return Ok(outcome),
            progress => {
                // A look waits at its computer's reservations gate as a chat's commands do.
                let waiting = match progress {
                    super::host::Progress::Waiting(what) => Some(gate(&what).to_owned()),
                    _ => None,
                };
                let mut inner = flows.shared();
                let shown = inner.watches.entry(key.into()).or_default();
                shown.looking = true;
                shown.waiting = waiting;
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn gate(waiting: &str) -> &'static str {
    match waiting {
        "build" => "Waiting for a build slot",
        "room" => "Waiting for room to run",
        _ => "Waiting for the computer",
    }
}

/// Starts the waiting events whose earlier run ended, one at a time for each trigger and item.
fn fire_queue(app: &App, flows: &Workflows, backend: &Backend) {
    flows.load_memory(app);
    let (revision, stand_in) = {
        let inner = flows.shared();
        (inner.revision, inner.stand_in)
    };
    if revision == 0 {
        return;
    }
    let host = host(app);
    let now = flows.now();
    let mut changed = false;
    let queue = {
        let mut memory = lock(&flows.memory);
        let memory = memory.get_or_insert_default();
        // A run that ended, with nothing waiting for it, needs remembering no longer. While this
        // computer's store stands in for the relay's, it lists none of the relay's runs, which may
        // still go on.
        let tracks: HashSet<String> = memory
            .queue
            .iter()
            .map(|queued| queued.track.clone())
            .collect();
        let runs = std::mem::take(&mut memory.runs);
        for (track, started) in runs {
            if stand_in || still_going(flows, &started, now) || tracks.contains(&track) {
                memory.runs.insert(track, started);
            } else {
                changed = true;
            }
        }
        memory.queue.clone()
    };
    let mut tracks = HashSet::new();
    for event in queue {
        if !tracks.insert(event.track.clone()) {
            continue;
        }
        let summary = flows.shared().summaries.get(&event.definition_id).cloned();
        // The workflow of an event may be the relay's, which a stand-in does not hold: it waits.
        if summary.is_none() && stand_in {
            continue;
        }
        let going = lock(&flows.memory)
            .as_ref()
            .and_then(|memory| memory.runs.get(&event.track).cloned())
            .is_some_and(|started| still_going(flows, &started, now));
        if summary.is_some() && going {
            continue;
        }
        // While its workflow is paused, or its trigger outside its days and hours, its events wait.
        if let Some(summary) = &summary {
            if !automatic_at(flows, backend, summary, &event.node_id, now) {
                continue;
            }
        }
        lock(&flows.memory)
            .get_or_insert_default()
            .queue
            .retain(|queued| queued != &event);
        changed = true;
        // An event of a workflow deleted since starts nothing.
        let Some(summary) = summary else {
            continue;
        };
        let handed = event.trigger.clone();
        let firing = Firing {
            node: event.node_id.clone(),
            kind: Some(handed.kind),
            text: handed.text.unwrap_or_default(),
            payload: handed.payload,
            key: handed.key,
            previous: handed.previous,
            headers: None,
        };
        let Ok(actor) = serde_json::from_value::<Actor>(event.actor.clone()) else {
            continue;
        };
        let Some(mut run) = triggered(flows, &host, backend, &summary, firing, actor, now) else {
            continue;
        };
        run.slot = event.slot.clone();
        let put = backend.put(Write {
            id: event.run_id.clone(),
            kind: DocKind::Run,
            expected: None,
            body: run.body(),
            events: vec![EventInput::new(
                "started",
                "Started once the run before it ended",
            )],
        });
        let mut memory = lock(&flows.memory);
        let memory = memory.get_or_insert_default();
        if put.is_err() {
            // The store could not take it: it waits first in line for the next look.
            memory.queue.insert(0, event);
            continue;
        }
        let started = Started {
            run_id: event.run_id.clone(),
            at: js::iso(now),
        };
        memory.runs.insert(event.track.clone(), started);
    }
    if changed {
        flows.save_memory();
        flows.nudge();
    }
}

/// Whether a run a webhook started may be built now: while an earlier run of its trigger goes on,
/// one whose trigger waits stays pending, and one whose trigger skips is removed
/// (`pendingMayStart`).
fn pending_may_start(app: &App, flows: &Workflows, id: &str, backend: &Backend) -> bool {
    let ids = [id.to_owned()];
    let Ok(read) = backend.read(&ids, &BTreeMap::new()) else {
        return true;
    };
    let doc = &read["docs"][0];
    let Some(run) = read_run(&doc["body"]).filter(|run| run.pending == Some(true)) else {
        return true;
    };
    let revision = doc["revision"].as_u64().unwrap_or_default();
    let (Some(made), Some(trigger)) = (&run.definition, &run.trigger) else {
        return true;
    };
    let Some(summary) = flows.shared().summaries.get(&made.id).cloned() else {
        return true;
    };
    // A request that came while its workflow was paused, or its trigger outside its days and
    // hours, which a relay before them took, starts nothing.
    let created = js::parse_date(&run.created_at).unwrap_or_else(|| flows.now());
    if !automatic_at(flows, backend, &summary, &trigger.node_id, created) {
        let _ = backend.remove(id, revision);
        flows.nudge();
        return false;
    }
    let overlap = overlap_of(flows, backend, &summary, &trigger.node_id);
    if overlap == Overlap::Parallel {
        return true;
    }
    flows.load_memory(app);
    let track = watch::track_of(&summary.id, &trigger.node_id, "");
    let now = flows.now();
    let going = lock(&flows.memory)
        .as_ref()
        .and_then(|memory| memory.runs.get(&track).cloned())
        .is_some_and(|started| still_going(flows, &started, now));
    if !going {
        let started = Started {
            run_id: id.into(),
            at: js::iso(now),
        };
        lock(&flows.memory)
            .get_or_insert_default()
            .runs
            .insert(track, started);
        flows.save_memory();
        return true;
    }
    if overlap == Overlap::Skip {
        let _ = backend.remove(id, revision);
        flows.nudge();
    }
    false
}

/// Builds a run a webhook started through the relay, which knows only its workflow, trigger and
/// request, from the workflow as saved now. None when another computer did, or the workflow is gone
/// (the run then fails).
fn materialize(
    flows: &Workflows,
    host: &Studio,
    backend: &Backend,
    id: &str,
    pending: &Run,
    revision: u64,
) -> Option<(Run, u64)> {
    let made = pending.definition.as_ref()?;
    let summary = flows.shared().summaries.get(&made.id).cloned();
    let trigger = pending.trigger.clone();
    let created = js::parse_date(&pending.created_at).unwrap_or_else(|| flows.now());
    let built = summary.zip(trigger).and_then(|(summary, trigger)| {
        let firing = Firing {
            node: trigger.node_id,
            kind: Some("webhook".into()),
            text: trigger.text,
            payload: trigger.payload,
            key: None,
            previous: None,
            headers: trigger.headers,
        };
        triggered(
            flows,
            host,
            backend,
            &summary,
            firing,
            pending.created_by.clone(),
            created,
        )
    });
    let failed = built.is_none();
    let run = match built {
        Some(built) => Run {
            created_at: pending.created_at.clone(),
            started_at: pending.started_at.clone(),
            driver: pending.driver.clone(),
            pending: None,
            ..built
        },
        None => Run {
            pending: None,
            status: RunStatus::Failed,
            detail: "Its workflow is no longer saved.".into(),
            ended_at: Some(js::iso(flows.now())),
            ..pending.clone()
        },
    };
    let events = if failed {
        vec![EventInput::new(
            "failed",
            "Its workflow is no longer saved.",
        )]
    } else {
        Vec::new()
    };
    let put = backend
        .put(Write {
            id: id.into(),
            kind: DocKind::Run,
            expected: Some(revision),
            body: run.body(),
            events,
        })
        .ok()?;
    if put["ok"] != true || failed {
        return None;
    }
    Some((run, put["doc"]["revision"].as_u64()?))
}

// ---- What this computer keeps of its triggers -------------------------------------------------------

impl Workflows {
    /// Reads `workflows/triggers.json` once.
    fn load_memory(&self, app: &App) {
        let mut memory = lock(&self.memory);
        if memory.is_some() {
            return;
        }
        let root = app
            .path()
            .app_local_data_dir()
            .map(|root| root.join("workflows"));
        let read = root
            .map_err(|_| "Cannot locate app data".to_owned())
            .and_then(|root| crate::workflow_files::read(&root, "triggers.json"));
        match read {
            Ok(text) => *memory = Some(Memory::read(text.as_deref())),
            Err(error) => {
                self.shared().memory_error =
                    format!("Triggers cannot keep what they saw on this computer: {error}");
                *memory = Some(Memory::default());
            }
        }
        let root = app.path().app_local_data_dir().ok();
        *lock(&self.memory_root) = root.map(|root| root.join("workflows"));
    }

    /// Writes what the triggers saw, after each change.
    fn save_memory(&self) {
        let Some(root) = lock(&self.memory_root).clone() else {
            return;
        };
        let text = lock(&self.memory)
            .as_ref()
            .and_then(|memory| serde_json::to_string(memory).ok());
        let Some(text) = text else {
            return;
        };
        let _one = lock(&self.memory_saving);
        let error = crate::workflow_files::write(&root, "triggers.json", &text).err();
        self.shared().memory_error = error
            .map(|error| format!("Triggers cannot keep what they saw on this computer: {error}"))
            .unwrap_or_default();
    }
}

// ---- What the window shows ------------------------------------------------------------------------

/// What the window shows of workflows: the store, what went wrong, the Watch triggers' looks, the
/// runs driven here and the chats they started that the store does not list yet.
pub fn state(app: &App) -> Value {
    let Some(flows) = app.try_state::<Workflows>() else {
        return Value::Null;
    };
    let drivers = lock(&flows.drivers);
    let driving: BTreeSet<String> = drivers.keys().cloned().collect();
    let running = drivers
        .values()
        .filter(|held| lock(&held.run).status == RunStatus::Running)
        .count();
    let mut missions = BTreeMap::new();
    for (id, held) in drivers.iter() {
        let run = lock(&held.run).clone();
        for session in run
            .sessions
            .iter()
            .filter(|session| session.ended_at.is_none())
        {
            missions.insert(session.conversation_id.clone(), id.clone());
        }
    }
    drop(drivers);
    let unheard = app
        .try_state::<crate::started_chats::StartedChats>()
        .map(|chats| chats.unheard())
        .unwrap_or_default();
    let inner = flows.shared();
    json!({
        "mode": if inner.mode.is_empty() { "loading" } else { inner.mode },
        "standIn": inner.stand_in,
        "revision": inner.revision,
        "error": inner.error,
        "memoryError": inner.memory_error,
        "watches": inner.watches,
        "driving": driving,
        "running": running,
        "missions": missions,
        "own": inner.own,
        "looked": flows.looked.load(Ordering::SeqCst),
        "unheard": unheard,
        "asked": crate::started_chats::asked(app),
    })
}

/// Tells the window what changed of what it shows.
pub(super) fn tell(app: &App, flows: &Workflows) {
    let now = state(app);
    let mut inner = flows.shared();
    // Sends hear of the chats once the store was read, the first time whatever else changed.
    let first = inner.listed && !inner.roles_told;
    if inner.told == now && !first {
        return;
    }
    inner.told = now.clone();
    inner.roles_told |= inner.listed;
    drop(inner);
    roles(app, flows);
    let _ = app.emit(EVENT, now);
}
