//! One mutable replica per verified generation. A delayed network result cannot
//! re-open a signed-out shell. Heartbeats and job streams run independently.
#[cfg(not(target_family = "wasm"))]
use crate::leases::{Claim, Leases};
#[cfg(not(target_family = "wasm"))]
use crate::native::{sleep, spawn};
#[cfg(target_family = "wasm")]
use crate::viewer::{sleep, spawn};
use crate::{
    BridgeEvent, Command, Phase, Platform, Recovery, SyncStatus,
    dispatch::{self, Running},
};
use async_channel::{Receiver, Sender};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use studio_domain::{Chat, Patch};
use studio_relay::administration as admin;
use studio_relay::{Changes, Error, Relay, Replica, Result};

pub(crate) struct Envelope {
    pub generation: usize,
    pub action: Action,
}

type Confirmation = Sender<std::result::Result<(), String>>;

pub(crate) enum Action {
    #[cfg(target_family = "wasm")]
    Handoff {
        review: Option<Box<studio_relay::ViewerReview>>,
        done: Sender<Result<Option<Box<studio_relay::ViewerReview>>>>,
    },
    User(Box<Command>),
    Observed(crate::receipts::Report),
    Confirm(Confirmation),
    Administer(admin::Request, Sender<admin::Result<admin::Answer>>),
    Resolve {
        meta: Arc<studio_domain::Meta>,
        order: Vec<String>,
        done: Sender<Result<Recovery>>,
    },
    RetryRestore,
    Failed(Error),
    Poll,
    SaveDrafts,
    #[cfg(not(target_family = "wasm"))]
    CheckJobs,
    #[cfg(not(target_family = "wasm"))]
    Incoming(Result<Vec<Claim>>),
}

#[derive(Clone)]
pub(crate) struct Gate {
    #[cfg(not(target_family = "wasm"))]
    pub views: crate::dispatch::ModelRequests,
    #[cfg(not(target_family = "wasm"))]
    pub leases: Leases,
    generation: usize,
    current: Arc<AtomicUsize>,
    ended: Arc<AtomicBool>,
    poll_pending: Arc<AtomicBool>,
    out: Sender<BridgeEvent>,
    send: Sender<Envelope>,
}
impl Gate {
    pub fn active(&self) -> bool {
        !self.ended.load(Ordering::Acquire)
            && self.current.load(Ordering::Acquire) == self.generation
            && !self.out.is_closed()
    }
    pub fn emit(&self, event: BridgeEvent) {
        if self.active() {
            let _ = self.out.try_send(event);
        }
    }
    #[cfg(not(target_family = "wasm"))]
    pub fn local(&self, event: BridgeEvent) {
        // Desktop-owned replies keep streaming after going offline. Run ids remain unique.
        let _ = self.out.try_send(event);
    }
    pub fn post(&self, action: Action) {
        if self.active() {
            let _ = self.send.try_send(Envelope {
                generation: self.generation,
                action,
            });
        }
    }
    pub fn poll(&self) {
        if !self.poll_pending.swap(true, Ordering::AcqRel) {
            self.post(Action::Poll)
        }
    }
    fn after(&self, milliseconds: u32, action: Action) {
        let gate = self.clone();
        spawn(async move {
            sleep(milliseconds).await;
            gate.post(action);
        });
    }
    fn phase(&self, phase: Phase, detail: impl Into<String>) {
        self.emit(BridgeEvent::Connection {
            phase,
            detail: detail.into(),
        })
    }
}

pub(crate) fn start(
    platform: Platform,
    current: Arc<AtomicUsize>,
    send: Sender<Envelope>,
    receive: Receiver<Envelope>,
    out: Sender<BridgeEvent>,
    sessions: Arc<Mutex<crate::api::Sessions>>,
) {
    let actor = Actor {
        sessions,
        platform,
        current,
        send,
        out: out.clone(),
        local: Local::default(),
        advertise: Arc::new(Mutex::new(Value::Null)),
        session: None,
        running: Running::default(),
        sequence: 0,
    };
    #[cfg(target_family = "wasm")]
    spawn(actor.run(receive));
    #[cfg(not(target_family = "wasm"))]
    {
        let errors = out.clone();
        if std::thread::Builder::new()
            .name("studio-sync".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .thread_name("studio-network")
                    .build()
                {
                    Ok(runtime) => {
                        runtime.block_on(actor.run(receive));
                        runtime.shutdown_background();
                    }
                    Err(_) => {
                        let _ = errors.try_send(BridgeEvent::Error(
                            "Could not start the network worker.".into(),
                        ));
                    }
                }
            })
            .is_err()
        {
            let _ = out.try_send(BridgeEvent::Error(
                "Could not start the sync worker.".into(),
            ));
        }
    }
}

#[derive(Default)]
struct Local {
    authored: Option<Authored>,
    #[cfg(not(target_family = "wasm"))]
    seed: Option<NativeSeed>,
}
#[derive(Clone)]
struct Authored {
    index: Arc<studio_domain::Meta>,
    observed: Option<Arc<studio_domain::Meta>>,
}
impl Authored {
    /// Consecutive edits are based on the previous edit until the editor
    /// actually applies a remote projection. Delivering a poll to the event
    /// queue alone does not change what was on screen.
    fn baseline(previous: Option<&Self>, patch: &Patch) -> Option<Arc<studio_domain::Meta>> {
        let Some(previous) = previous else {
            return patch.observed.clone();
        };
        let unchanged = match (&previous.observed, &patch.observed) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            Some(previous.index.clone())
        } else {
            patch.observed.clone()
        }
    }
}
#[cfg(not(target_family = "wasm"))]
struct NativeSeed {
    meta: Value,
    chats: HashMap<String, Arc<Chat>>,
    restore: HashMap<String, Arc<Vec<String>>>,
}
#[cfg(not(target_family = "wasm"))]
impl NativeSeed {
    fn update(&mut self, patch: &Patch, removed: &[String]) {
        self.meta = patch.index.shared();
        for id in removed {
            self.chats.remove(id);
            self.restore.remove(id);
        }
        for chat in &patch.upsert {
            self.chats.insert(chat.id.clone(), chat.clone());
            self.restore.remove(&chat.id);
        }
        self.restore.extend(patch.restore.clone());
    }
    /// A restored local row can be a newer interruption or a stale observer.
    /// Check the worker feed once, and only for candidate tail replies. The
    /// replica checks ownership and any contradictory job on the next merge.
    async fn interruptions(
        &self,
        platform: &Platform,
        running: &Running,
        relay: &Relay,
        replica: &mut Replica,
    ) {
        let candidates = self.chats.values().flat_map(|chat| {
            chat.messages
                .iter()
                .rev()
                .filter(|m| m.role == studio_domain::Role::Assistant)
                .take_while(|m| {
                    m.status == studio_domain::Status::Cancelled
                        && m.extra.get("error").and_then(Value::as_str)
                            == Some(studio_domain::INTERRUPTED)
                })
                .filter_map(|m| m.run_id.as_deref())
                .map(|id| (chat.id.as_str(), id))
        });
        let mut candidates = candidates.peekable();
        if candidates.peek().is_none() {
            return;
        }
        let Ok(Value::Array(live)) =
            crate::native::call(&platform.client, "live_runs", serde_json::json!({})).await
        else {
            return;
        };
        let Some(live) = live
            .iter()
            .map(|v| v["runId"].as_str())
            .collect::<Option<HashSet<_>>>()
        else {
            return;
        };
        for (chat, run) in candidates {
            if !live.contains(run) && !running.holds(run) {
                // A removed connection or foreign host must not be guessed.
                let _ = replica.interrupted_here(relay, chat, run);
            }
        }
    }
    async fn apply(&self, platform: &Platform, replica: &mut Replica) -> Result<()> {
        replica.set_meta(self.meta.clone())?;
        for (id, chat) in &self.chats {
            let mut value = serde_json::to_value(chat).map_err(|_| Error::InvalidRequest)?;
            if let Some(kept) = self.restore.get(id) {
                platform.unlight(&mut value, kept).await?;
            }
            replica.put_chat(value)?;
        }
        let deleted: Vec<_> = replica
            .chats()
            .filter_map(|v| v["id"].as_str())
            .filter(|id| !self.chats.contains_key(*id))
            .map(str::to_owned)
            .collect();
        for id in deleted {
            replica.delete_chat(&id)?;
        }
        Ok(())
    }
}
impl Local {
    fn track<'a>(&mut self, patch: &'a Patch, initial: bool) -> Result<&'a [String]> {
        let ids: HashSet<_> = patch.order.iter().collect();
        let deletes: HashSet<_> = patch.removed.iter().collect();
        if ids.len() != patch.order.len()
            || deletes.len() != patch.removed.len()
            || !ids.is_disjoint(&deletes)
            || patch
                .removed
                .iter()
                .any(|id| studio_domain::uuid(id).is_err())
            || patch.upsert.iter().any(|c| !ids.contains(&c.id))
            || (initial
                && (!deletes.is_empty()
                    || ids.len()
                        != patch
                            .upsert
                            .iter()
                            .map(|c| &c.id)
                            .collect::<HashSet<_>>()
                            .len()))
        {
            return Err(Error::InvalidRequest);
        }
        // While a poll is in flight the UI can queue a valid save whose
        // order predates a new remote chat. Absence from that order is never
        // evidence of a delete. Store tracks the local intent by revision.
        let removed = patch.removed.as_slice();
        self.authored = Some(Authored {
            index: patch.index.clone(),
            observed: patch.observed.clone(),
        });
        #[cfg(not(target_family = "wasm"))]
        {
            if initial {
                self.seed = Some(NativeSeed {
                    meta: Value::Null,
                    chats: HashMap::new(),
                    restore: HashMap::new(),
                });
            }
            if let Some(seed) = &mut self.seed {
                seed.update(patch, removed);
            }
        }
        Ok(removed)
    }
    fn publish<'a>(
        &mut self,
        patch: &'a Patch,
        events: &Sender<BridgeEvent>,
    ) -> Result<&'a [String]> {
        let result = self.track(patch, false);
        // Actor commands are serialized. Even a failed or disconnected
        // publication is ordered after any earlier in-flight poll. A desktop
        // receipt retires only that local barrier, not the upload itself.
        #[cfg(not(target_family = "wasm"))]
        let _ = events.try_send(BridgeEvent::Published(patch.revision));
        #[cfg(target_family = "wasm")]
        let _ = events;
        result
    }
    fn imported(&mut self, meta: &Option<Arc<Value>>, upsert: &[Arc<Chat>], remove: &[String]) {
        #[cfg(not(target_family = "wasm"))]
        if let Some(seed) = &mut self.seed {
            if let Some(meta) = meta {
                seed.meta = meta.as_ref().clone();
            }
            for id in remove {
                seed.chats.remove(id);
                seed.restore.remove(id);
            }
            for chat in upsert {
                seed.chats.insert(chat.id.clone(), chat.clone());
                seed.restore.remove(&chat.id);
            }
        }
        #[cfg(target_family = "wasm")]
        let _ = (meta, upsert, remove);
    }
}

struct Actor {
    sessions: Arc<Mutex<crate::api::Sessions>>,
    platform: Platform,
    current: Arc<AtomicUsize>,
    send: Sender<Envelope>,
    out: Sender<BridgeEvent>,
    local: Local,
    advertise: Arc<Mutex<Value>>,
    session: Option<Session>,
    running: Running,
    sequence: u64,
}
impl Actor {
    fn gate(&self, generation: usize) -> Gate {
        Gate {
            #[cfg(not(target_family = "wasm"))]
            views: Default::default(),
            #[cfg(not(target_family = "wasm"))]
            leases: Default::default(),
            generation,
            current: self.current.clone(),
            send: self.send.clone(),
            out: self.out.clone(),
            ended: Arc::default(),
            poll_pending: Arc::default(),
        }
    }
    async fn run(mut self, inbox: Receiver<Envelope>) {
        while let Ok(Envelope { generation, action }) = inbox.recv().await {
            let active = self.current.load(Ordering::Acquire) == generation;
            let action = match action {
                Action::RetryRestore if active => {
                    self.open(generation, None).await;
                    continue;
                }
                Action::User(command) => match *command {
                    Command::Shutdown => break,
                    Command::Presence(value) => {
                        *self.advertise.lock().unwrap() = value;
                        continue;
                    }
                    Command::Seed(patch) => {
                        if let Err(error) = self.local.track(&patch, true) {
                            self.gate(generation)
                                .emit(BridgeEvent::Error(error.to_string()));
                        }
                        continue;
                    }
                    #[cfg(not(target_family = "wasm"))]
                    Command::Publish(ref patch) if !active => {
                        let _ = self.local.publish(patch, &self.out);
                        continue;
                    }
                    Command::Disconnect => {
                        self.sign_out(generation).await;
                        continue;
                    }
                    _ if !active => continue,
                    Command::Restore => {
                        self.open(generation, None).await;
                        continue;
                    }
                    Command::Pair { origin, key } => {
                        self.open(generation, Some((origin, key))).await;
                        continue;
                    }
                    _ => Action::User(command),
                },
                _ if !active => continue,
                action => action,
            };
            let Some(session) = self.session.as_mut() else {
                let gate = self.gate(generation);
                if let Action::User(command) = action {
                    match *command {
                        Command::Publish(patch) => {
                            if let Err(error) = self.local.publish(&patch, &gate.out) {
                                gate.emit(BridgeEvent::Error(error.to_string()));
                            }
                            #[cfg(target_family = "wasm")]
                            gate.emit(BridgeEvent::SaveFailed {
                                revision: patch.revision,
                                error: Error::SignedOut.to_string(),
                            });
                        }
                        #[cfg(target_family = "wasm")]
                        Command::Draft { revision, .. } => {
                            gate.emit(BridgeEvent::DraftSaveFailed {
                                revision,
                                error: Error::SignedOut.to_string(),
                            })
                        }
                        Command::Cancel(id) => {
                            dispatch::cancel(&self.platform, &self.running, gate, None, id)
                        }
                        command => unavailable(&gate, command),
                    }
                }
                continue;
            };
            #[cfg(target_family = "wasm")]
            let writing = matches!(
                &action,
                Action::User(command)
                    if matches!(command.as_ref(), Command::Publish(_) | Command::Draft { .. })
            );
            let result = session
                .handle(action, &mut self.local, &mut self.sequence)
                .await;
            if let Err(err) = result {
                // The sender retires this session immediately to prevent queued
                // work from crossing a sign-out. Keep its transport until the
                // queued disconnect can revoke it and clear IndexedDB. A poll
                // finishing in this interval also reports SignedOut.
                if self.current.load(Ordering::Acquire) != generation {
                    continue;
                }
                if err.session_ended() || !session.relay.is_connected() {
                    session.gate.phase(Phase::Disconnected, err.to_string());
                    self.session = None;
                    #[cfg(target_family = "wasm")]
                    {
                        self.local = Local::default();
                    }
                } else {
                    #[cfg(target_family = "wasm")]
                    if writing {
                        session.save_failed(err);
                    }
                    session.problem(err);
                }
            }
        }
    }
    async fn open(&mut self, generation: usize, pair: Option<(String, String)>) {
        self.session = None;
        #[cfg(target_family = "wasm")]
        {
            self.local = Local::default();
        }
        let gate = self.gate(generation);
        let restore = pair.is_none();
        gate.phase(
            if restore {
                Phase::Restoring
            } else {
                Phase::Pairing
            },
            "",
        );
        match self.initialize(&gate, pair).await {
            Ok(None) => gate.phase(Phase::Disconnected, ""),
            Ok(Some(session)) => {
                {
                    let mut listeners = self.sessions.lock().unwrap();
                    if gate.active() {
                        listeners.install(generation, &session.relay);
                    }
                }
                gate.emit(BridgeEvent::Ready {
                    binding: session.relay.binding().clone(),
                    environment_id: session.relay.environment().to_owned(),
                });
                #[cfg(target_family = "wasm")]
                gate.emit(BridgeEvent::ViewerPreferences(
                    session.preferences.initial(),
                ));
                gate.phase(Phase::Connected, "");
                self.platform
                    .listen(gate.clone(), session.relay.clone(), self.advertise.clone());
                let relay = session.relay.clone();
                self.session = Some(session);
                #[cfg(target_family = "wasm")]
                if let Some(session) = &mut self.session {
                    let snapshot = Changes {
                        meta: Some(Arc::new(session.replica.meta().clone())),
                        upsert: session
                            .replica
                            .chats()
                            .filter_map(|v| session.replica.chat_handle(v["id"].as_str()?))
                            .collect(),
                        drafts: session.replica.draft_file()["drafts"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default(),
                        ..Default::default()
                    };
                    if let Err(err) = session.deliver(snapshot, &mut self.local, &mut self.sequence)
                    {
                        gate.phase(Phase::Disconnected, err.to_string());
                        self.session = None;
                        return;
                    }
                }
                spawn(async move {
                    while gate.active() && relay.is_connected() {
                        gate.poll();
                        sleep(2500).await;
                    }
                });
            }
            Err(error) if restore && error.transient() => {
                gate.phase(Phase::Reconnecting, error.to_string());
                gate.after(2500, Action::RetryRestore);
            }
            Err(error) => gate.phase(Phase::Disconnected, error.to_string()),
        }
    }
    async fn initialize(
        &self,
        gate: &Gate,
        pair: Option<(String, String)>,
    ) -> Result<Option<Session>> {
        let Some(relay) = self.platform.connect(pair).await? else {
            return Ok(None);
        };
        let replica = self.platform.replica(&relay).await?;
        #[cfg(not(target_family = "wasm"))]
        let replica = {
            let mut replica = replica;
            let seed = self.local.seed.as_ref().ok_or(Error::Storage)?;
            seed.apply(&self.platform, &mut replica).await?;
            seed.interruptions(&self.platform, &self.running, &relay, &mut replica)
                .await;
            replica
        };
        #[cfg(target_family = "wasm")]
        let listener = {
            let end = gate.clone();
            relay.on_session_end(move || end.post(Action::Failed(Error::WorkspaceChanged)))?
        };
        let session = Session {
            sessions: self.sessions.clone(),
            platform: self.platform.clone(),
            gate: gate.clone(),
            #[cfg(target_family = "wasm")]
            preferences: crate::viewer::Preferences::read(&relay).await?,
            relay,
            replica,
            #[cfg(target_family = "wasm")]
            _listener: listener,
            #[cfg(not(target_family = "wasm"))]
            incoming: Vec::new(),
            #[cfg(not(target_family = "wasm"))]
            checking: false,
            #[cfg(not(target_family = "wasm"))]
            ready_to_claim: false,
            running: self.running.clone(),
            waiting: 0,
            pending: Default::default(),
            confirmations: Vec::new(),
            dirty: None,
            drafts: None,
            draft_timer: false,
            failure: None,
            sync: SyncStatus::default(),
            synced_revision: None,
            #[cfg(target_family = "wasm")]
            reviewed: None,
        };
        Ok(Some(session))
    }
    async fn sign_out(&mut self, generation: usize) {
        let gate = self.gate(generation);
        gate.phase(Phase::SigningOut, "");
        #[cfg(not(target_family = "wasm"))]
        if self.platform.isolated {
            self.platform.fixture.lock().unwrap().take();
        }
        #[cfg(target_family = "wasm")]
        {
            self.local = Local::default();
        }
        let result = if let Some(session) = self.session.take() {
            session.relay.disconnect().await
        } else {
            self.platform.clear_pairing().await
        };
        gate.phase(
            Phase::Disconnected,
            result.err().map(|e| e.to_string()).unwrap_or_default(),
        )
    }
}

fn unavailable(gate: &Gate, command: Command) {
    let message = Error::SignedOut.to_string();
    gate.emit(match command {
        #[cfg(not(target_family = "wasm"))]
        Command::CheckReply(check) => BridgeEvent::ReplyChecked {
            check,
            absent: false,
        },
        Command::Hydrate(id) => BridgeEvent::HydrationFailed { id, error: message },
        Command::Run(run) => BridgeEvent::Finished {
            run_id: run.run_id,
            result: Err(message),
        },
        Command::ReadImage { id, .. } => BridgeEvent::Image {
            id,
            result: Err(message),
        },
        Command::Request { id, .. } | Command::AttachImage { id, .. } => BridgeEvent::Response {
            id,
            result: Err(message),
        },
        _ => return,
    })
}

struct Session {
    sessions: Arc<Mutex<crate::api::Sessions>>,
    platform: Platform,
    gate: Gate,
    relay: Relay,
    replica: Replica,
    running: Running,
    waiting: u64,
    pending: crate::receipts::Pending<studio_relay::EditorRow>,
    confirmations: Vec<Confirmation>,
    dirty: Option<u64>,
    drafts: Option<u64>,
    draft_timer: bool,
    failure: Option<Error>,
    sync: SyncStatus,
    synced_revision: Option<u64>,
    #[cfg(target_family = "wasm")]
    reviewed: Option<(Value, Value)>,
    #[cfg(target_family = "wasm")]
    _listener: studio_relay::SessionListener,
    #[cfg(target_family = "wasm")]
    preferences: crate::viewer::Preferences,
    #[cfg(not(target_family = "wasm"))]
    incoming: Vec<Claim>,
    #[cfg(not(target_family = "wasm"))]
    checking: bool,
    #[cfg(not(target_family = "wasm"))]
    ready_to_claim: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.gate.ended.store(true, Ordering::Release);
        self.relay.retire();
        self.sessions.lock().unwrap().remove(self.gate.generation);
    }
}

fn chat(value: Arc<Value>) -> Result<Arc<Chat>> {
    let row: Chat =
        studio_domain::decode(Arc::unwrap_or_clone(value)).map_err(|_| Error::InvalidResponse)?;
    row.validate().map_err(|_| Error::InvalidResponse)?;
    Ok(Arc::new(row))
}

impl Session {
    fn sync_status(&mut self, finished: bool) {
        let remaining = self.replica.remaining();
        let revision = self.replica.revision();
        let complete =
            finished && self.failure.is_none() && !self.replica.pending() && revision.is_some();
        let mut synced_at = self.sync.synced_at;
        if complete
            && (revision != self.synced_revision
                || self.sync.problem.is_some()
                || synced_at.is_none())
        {
            self.synced_revision = revision;
            synced_at = Some(studio_domain::millis());
        }
        let hold = self.replica.image_hold();
        let fleet_conflict = self.replica.fleet_conflict();
        if self.sync.remaining == remaining
            && self.sync.problem == self.failure
            && self.sync.held == *hold
            && self.sync.synced_at == synced_at
            && self.sync.fleet_conflict == fleet_conflict
        {
            return;
        }
        self.sync = SyncStatus {
            synced_at,
            remaining,
            problem: self.failure,
            fleet_conflict,
            held: hold.clone(),
        };
        self.gate.emit(BridgeEvent::SyncStatus(self.sync.clone()));
    }
    async fn resolve(
        &mut self,
        _local: &Local,
        meta: Arc<studio_domain::Meta>,
        order: Vec<String>,
    ) -> Result<Recovery> {
        if !self.gate.active() || !self.relay.is_connected() {
            return Err(Error::SignedOut);
        }
        if self.waiting != 0
            || self.dirty.is_some()
            || !self.replica.fleet_conflict()
            || order.len() != self.replica.chats().count()
            || order.iter().any(|id| self.replica.chat(id).is_none())
            || order.iter().collect::<HashSet<_>>().len() != order.len()
            || !self.replica.matches_fleet(meta.shared())?
        {
            return Err(Error::Conflict);
        }
        meta.validate().map_err(|_| Error::InvalidRequest)?;
        #[cfg(not(target_family = "wasm"))]
        let (path, missing_images) = {
            let seed = _local.seed.as_ref().ok_or(Error::Storage)?;
            let rows = order
                .into_iter()
                .map(|id| {
                    Ok((
                        seed.chats.get(&id).cloned().ok_or(Error::Storage)?,
                        seed.restore.get(&id).cloned(),
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            self.platform.backup(meta, rows, self.gate.clone()).await?
        };
        #[cfg(target_family = "wasm")]
        let (path, missing_images) = {
            let value = serde_json::to_value(&meta).map_err(|_| Error::Storage)?;
            self.replica
                .backup_viewer(&self.relay, value, order)
                .await?;
            ("this browser’s local backup".to_owned(), 0)
        };
        if !self.gate.active() {
            return Err(Error::SignedOut);
        }
        let fleet = self.replica.recovery_fleet(&self.relay).await?;
        let mut reviewed = studio_domain::Meta::default();
        reviewed
            .apply_shared(&serde_json::json!({"fleet":fleet}))
            .map_err(|_| Error::InvalidResponse)?;
        #[cfg(target_family = "wasm")]
        {
            self.reviewed = Some((
                self.replica.meta()["fleet"].clone(),
                serde_json::json!(reviewed.fleet),
            ));
        }
        Ok(Recovery {
            path,
            missing_images,
            fleet: reviewed.fleet,
        })
    }
    fn problem(&mut self, err: Error) {
        for done in self.confirmations.drain(..) {
            let _ = done.try_send(Err(err.to_string()));
        }
        let repeated = self.failure.replace(err) == Some(err);
        self.sync_status(false);
        if repeated {
            return;
        }
        if err.transient() {
            self.gate.phase(Phase::Reconnecting, err.to_string());
        } else if !self.replica.fleet_conflict() {
            self.gate.emit(BridgeEvent::Error(err.to_string()));
        }
    }
    fn deliver(&mut self, delta: Changes, local: &mut Local, sequence: &mut u64) -> Result<()> {
        let Changes {
            meta,
            upsert,
            remove,
            previous,
            drafts,
            #[cfg(target_family = "wasm")]
            display,
            #[cfg(target_family = "wasm")]
            display_source,
            ..
        } = delta;
        let changed = meta.is_some() || !upsert.is_empty() || !remove.is_empty();
        if !changed && drafts.is_empty() {
            return Ok(());
        }
        if let Some(value) = &meta {
            studio_domain::Meta::default()
                .apply_shared(value)
                .map_err(|_| Error::InvalidResponse)?;
        }
        let mut kept = HashMap::new();
        let mut chats = Vec::new();
        for value in upsert {
            let row = chat(value)?;
            let held = self.replica.kept_messages(&row.id);
            if !held.is_empty() {
                kept.insert(row.id.clone(), held);
            }
            chats.push(row);
        }
        local.imported(&meta, &chats, &remove);
        let changes_id = if !cfg!(target_family = "wasm") && changed {
            *sequence = sequence.saturating_add(1);
            self.waiting = *sequence;
            *sequence
        } else {
            0
        };
        let receipt = self.pending.issue(
            self.gate.generation,
            &self.gate.send,
            previous,
            &chats,
            &remove,
        );
        self.gate.emit(BridgeEvent::Changes {
            changes_id,
            receipt,
            meta: meta.map(Arc::unwrap_or_clone),
            upsert: chats,
            remove,
            drafts,
            kept,
            // Never let a malformed optional body prevent delivery of the
            // rest of the page. The ordinary hydration path reports failures.
            #[cfg(target_family = "wasm")]
            display: display.and_then(|v| chat(v).ok()),
            #[cfg(target_family = "wasm")]
            display_source,
        });
        Ok(())
    }
    #[cfg(target_family = "wasm")]
    fn save_failed(&mut self, error: Error) {
        if self.dirty.is_some()
            && let Some((before, after)) = self.reviewed.take()
            && self.replica.meta()["fleet"] == after
        {
            // A rejected local transaction cannot silently accept the relay's
            // fleet on a later timer. Keep unrelated pending chat edits intact.
            let mut meta = self.replica.meta().clone();
            meta["fleet"] = before;
            let _ = self.replica.set_meta(meta);
        }
        if let Some(revision) = self.dirty.take() {
            self.preferences.rollback();
            self.gate.emit(BridgeEvent::SaveFailed {
                revision,
                error: error.to_string(),
            });
        }
        if let Some(revision) = self.drafts.take() {
            self.gate.emit(BridgeEvent::DraftSaveFailed {
                revision,
                error: error.to_string(),
            });
        }
    }
    async fn persist(&mut self, local: &mut Local, sequence: &mut u64) -> Result<()> {
        #[cfg(target_family = "wasm")]
        {
            let saved = async {
                self.replica.save(&self.relay).await?;
                self.preferences.persist(&self.relay).await
            }
            .await;
            if let Err(error) = saved {
                self.save_failed(error);
                return Err(error);
            }
            if let Some(rev) = self.dirty.take() {
                if self
                    .reviewed
                    .as_ref()
                    .is_some_and(|(before, _)| self.replica.meta()["fleet"] != *before)
                {
                    self.reviewed = None;
                }
                self.gate.emit(BridgeEvent::Saved(rev));
            }
            if let Some(rev) = self.drafts.take() {
                self.gate.emit(BridgeEvent::DraftsSaved(rev));
            }
            let other_tab = self.replica.drain_changes();
            self.deliver(other_tab, local, sequence)?;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let _ = (local, sequence);
            if self.waiting == 0 {
                self.platform.checkpoint(&mut self.replica).await?;
            }
        }
        Ok(())
    }
    async fn poll(&mut self, local: &mut Local, sequence: &mut u64) -> Result<bool> {
        #[cfg(target_family = "wasm")]
        self.persist(local, sequence).await?;
        let result = self.replica.poll(&self.relay).await;
        if !self.gate.active() {
            return Err(Error::SignedOut);
        }
        let (delta, error) = match result {
            Ok(delta) => (delta, None),
            Err(e) => (self.replica.drain_changes(), Some(e)),
        };
        let mut more = delta.more;
        let retry = delta.retry;
        let missing = delta.missing_images.clone();
        self.deliver(delta, local, sequence)?;
        self.persist(local, sequence).await?;
        if let Some(error) = error {
            return Err(error);
        }
        if !missing.is_empty() && !self.replica.image_hold().old_relay {
            match self.platform.missing_images(&self.relay, &missing).await {
                Ok(()) => more = true,
                Err(Error::MissingImages) => {}
                Err(error) => return Err(error),
            }
        }
        if self.failure.take().is_some() {
            self.gate.phase(Phase::Connected, "");
        }
        self.sync_status(!more);
        #[cfg(not(target_family = "wasm"))]
        if !more {
            self.ready_to_claim = true;
            self.dispatch_incoming();
        }
        if more && retry {
            sleep(75).await;
        }
        Ok(more)
    }

    async fn handle(
        &mut self,
        action: Action,
        local: &mut Local,
        sequence: &mut u64,
    ) -> Result<()> {
        let command = match action {
            Action::User(command) => *command,
            Action::Observed(report) => {
                self.pending.observed(report);
                return Ok(());
            }
            Action::RetryRestore => return Ok(()),
            Action::Failed(err) => return Err(err),
            #[cfg(target_family = "wasm")]
            Action::Handoff { review, done } => {
                if !self.gate.active() || done.is_closed() {
                    return Ok(());
                }
                let gate = self.gate.clone();
                let open = done.clone();
                let result = self
                    .replica
                    .handoff(
                        &self.relay,
                        review,
                        move || gate.active() && !open.is_closed(),
                        |delta| {
                            if let Some(meta) = &delta.meta {
                                studio_domain::Meta::default()
                                    .apply_shared(meta)
                                    .map_err(|_| Error::InvalidResponse)?;
                            }
                            for value in &delta.upsert {
                                chat(value.clone())?;
                            }
                            Ok(())
                        },
                    )
                    .await;
                let answer = match result {
                    Ok(studio_relay::Handoff::Review(review)) => Ok(Some(review)),
                    Ok(studio_relay::Handoff::Imported(delta)) => {
                        self.deliver(delta, local, sequence)?;
                        self.gate.poll();
                        Ok(None)
                    }
                    Err(error) => {
                        if error == Error::Conflict {
                            // A competing tab may have saved its own edit
                            // offline. Let the ordinary poll deliver it.
                            self.gate.poll();
                        }
                        Err(error)
                    }
                };
                let _ = done.try_send(answer);
                if !self.relay.is_connected() {
                    return Err(Error::SignedOut);
                }
                return Ok(());
            }
            Action::Resolve { meta, order, done } => {
                if done.is_closed() {
                    return Ok(());
                }
                let result = self.resolve(local, meta, order).await;
                let lost = result.as_ref().err().copied().filter(|e| e.session_ended());
                let _ = done.try_send(result);
                return lost.map_or(Ok(()), Err);
            }
            Action::Administer(request, done) => {
                let gate = self.gate.clone();
                let relay = self.relay.clone();
                spawn(async move {
                    if !gate.active() || done.is_closed() {
                        return;
                    }
                    let result = relay.administer(request).await;
                    if !relay.is_connected() {
                        gate.post(Action::Failed(Error::SignedOut));
                    } else if gate.active() {
                        let _ = done.try_send(result);
                    }
                });
                return Ok(());
            }
            Action::Confirm(done) => {
                if done.is_closed() {
                    return Ok(());
                }
                // Keep accepting normal commands between revision conflicts.
                // A pending streamed row may not be due until the next tick.
                match self.poll(local, sequence).await {
                    Err(err) => {
                        let _ = done.try_send(Err(err.to_string()));
                        return Err(err);
                    }
                    Ok(true) => self.gate.post(Action::Confirm(done)),
                    Ok(false) if self.replica.image_hold().waiting() => {
                        let _ = done.try_send(Err(Error::MissingImages.to_string()));
                    }
                    Ok(false) if self.replica.pending() => {
                        self.gate.after(75, Action::Confirm(done));
                    }
                    Ok(false) if self.waiting != 0 => {
                        self.confirmations.retain(|previous| !previous.is_closed());
                        self.confirmations.push(done);
                    }
                    Ok(false) => {
                        let _ = done.try_send(Ok(()));
                    }
                }
                return Ok(());
            }
            Action::SaveDrafts => {
                self.draft_timer = false;
                Command::Flush
            }
            Action::Poll => {
                self.gate.poll_pending.store(false, Ordering::Release);
                if self.poll(local, sequence).await? {
                    self.gate.poll();
                }
                return Ok(());
            }
            #[cfg(not(target_family = "wasm"))]
            Action::CheckJobs => {
                if !self.checking && self.ready_to_claim {
                    self.checking = true;
                    let relay = self.relay.clone();
                    let gate = self.gate.clone();
                    spawn(async move {
                        let jobs = relay.claim().await.map(|jobs| gate.leases.acquire(jobs));
                        gate.post(Action::Incoming(jobs));
                    });
                }
                return Ok(());
            }
            #[cfg(not(target_family = "wasm"))]
            Action::Incoming(jobs) => {
                self.checking = false;
                let jobs = jobs?;
                if !jobs.is_empty() {
                    self.incoming.extend(jobs);
                    // The submitting device published the chat just before submitting.
                    self.ready_to_claim = false;
                    self.gate.poll();
                }
                return Ok(());
            }
        };
        match command {
            Command::Publish(patch) => {
                // A native Publish arrives only after local storage confirmed
                // its write. Only viewers owe a local IndexedDB receipt.
                #[cfg(target_family = "wasm")]
                {
                    self.dirty = Some(patch.revision);
                }
                let base = Authored::baseline(local.authored.as_ref(), &patch);
                #[cfg(target_family = "wasm")]
                let rollback = self.reviewed.as_ref().map(|_| local.authored.clone());
                let removed = local.publish(&patch, &self.gate.out)?;
                let echo = self
                    .replica
                    .publish_meta(patch.index.shared(), || base.map(|meta| meta.shared()))?;
                #[cfg(not(target_family = "wasm"))]
                if echo {
                    // Return the corrected projection before exposing conflict
                    // recovery. This also updates the seed used after reconnect.
                    let delta = self.replica.drain_changes();
                    self.deliver(delta, local, sequence)?;
                }
                let mut urgent = echo || !removed.is_empty() || self.replica.pending_meta();
                for id in removed {
                    self.replica.remove_from_editor(id, self.pending.take(id))?;
                }
                for chat in &patch.upsert {
                    let payload = serde_json::to_value(chat).map_err(|_| Error::InvalidRequest)?;
                    #[cfg(not(target_family = "wasm"))]
                    let payload = {
                        let mut payload = payload;
                        if let Some(kept) = patch.restore.get(&chat.id) {
                            self.platform.unlight(&mut payload, kept).await?;
                        }
                        payload
                    };
                    let streaming =
                        chat.active_run().is_some() && self.replica.chat(&chat.id).is_some();
                    urgent |= !streaming;
                    self.replica
                        .publish_editor(payload, self.pending.take(&chat.id), streaming)?;
                }
                #[cfg(not(target_family = "wasm"))]
                {
                    let corrections = self.replica.drain_changes();
                    self.deliver(corrections, local, sequence)?;
                }
                #[cfg(target_family = "wasm")]
                self.preferences.stage(&patch.index.preferences)?;
                #[cfg(target_family = "wasm")]
                if let Err(error) = self.persist(local, sequence).await {
                    // save_failed rolls back an uncommitted fleet acceptance.
                    // A second explicit review must base its edit on that fleet.
                    if let Some(previous) = rollback {
                        local.authored = previous;
                    }
                    return Err(error);
                }
                self.sync_status(false);
                if urgent {
                    self.gate.poll();
                }
            }
            Command::SavedLocal(id) => {
                if self.waiting != 0 && id == self.waiting {
                    self.waiting = 0;
                    self.persist(local, sequence).await?;
                    for done in self.confirmations.drain(..) {
                        self.gate.post(Action::Confirm(done));
                    }
                    #[cfg(not(target_family = "wasm"))]
                    self.dispatch_incoming();
                }
            }
            Command::Draft {
                key,
                text,
                details,
                updated_at,
                revision,
            } => {
                self.drafts = Some(revision);
                self.replica.edit_draft(&key, &text, &details, updated_at)?;
                if !self.draft_timer {
                    self.draft_timer = true;
                    self.gate.after(800, Action::SaveDrafts);
                }
            }
            Command::Flush => {
                self.persist(local, sequence).await?;
                self.gate.poll();
            }
            #[cfg(target_family = "wasm")]
            Command::Viewing(id) => self.replica.viewing(id),
            Command::Hydrate(id) => {
                let result = self
                    .replica
                    .full_chat(&self.relay, &id)
                    .await
                    .and_then(chat);
                match result {
                    Ok(value) => self.gate.emit(BridgeEvent::Full(value)),
                    Err(err) => {
                        self.gate.emit(BridgeEvent::HydrationFailed {
                            id,
                            error: err.to_string(),
                        });
                        if err.session_ended() {
                            return Err(err);
                        }
                    }
                }
            }
            Command::Run(run) => {
                let run_id = run.run_id.clone();
                let id = run.chat.id.clone();
                let outcome = async {
                    let args = run.args()?;
                    let fleet = &self.replica.meta()["fleet"];
                    let target = studio_relay::job_target(fleet, "run", &args)
                        .map_err(|e| e.to_string())?
                        .to_owned();
                    let execution = studio_relay::execution_host(fleet, &run.environment_id)
                        .map_err(|e| e.to_string())?;
                    if target != execution {
                        return Err(Error::WrongHost.to_string());
                    }
                    if cfg!(target_family = "wasm") || target != self.relay.environment() {
                        if run.options.takeover.is_none() {
                            let payload = serde_json::to_value(&run.chat)
                                .map_err(|_| Error::InvalidRequest.to_string())?;
                            self.replica.put_chat(payload).map_err(|e| e.to_string())?;
                        }
                        loop {
                            let more = self
                                .poll(local, sequence)
                                .await
                                .map_err(|e| e.to_string())?;
                            if !self.replica.pending_chat(&id) && !self.replica.pending_meta() {
                                break;
                            }
                            if !more {
                                return Err(Error::Conflict.to_string());
                            }
                        }
                        let chat = self
                            .replica
                            .chat(&id)
                            .ok_or_else(|| Error::Conflict.to_string())?;
                        dispatch::matching(chat, &args).map_err(|e| e.to_string())?;
                    }
                    dispatch::start(
                        &self.platform,
                        &self.running,
                        &self.gate,
                        &self.relay,
                        &self.replica,
                        dispatch::Operation {
                            id: run_id.clone(),
                            method: "run".into(),
                            args,
                        },
                    )
                }
                .await;
                if let Err(message) = outcome {
                    self.gate.emit(BridgeEvent::Finished {
                        run_id,
                        result: Err(message),
                    });
                }
            }
            #[cfg(not(target_family = "wasm"))]
            Command::CheckReply(check) => dispatch::check_reply(
                self.platform.client.clone(),
                self.running.clone(),
                self.gate.clone(),
                self.relay.clone(),
                check,
            ),
            Command::Cancel(id) => dispatch::cancel(
                &self.platform,
                &self.running,
                self.gate.clone(),
                Some(self.relay.clone()),
                id,
            ),
            Command::Request { id, method, args } => {
                if method == "run" {
                    self.gate.emit(BridgeEvent::Response {
                        id,
                        result: Err(Error::InvalidRequest.to_string()),
                    });
                } else if let Err(message) = dispatch::start(
                    &self.platform,
                    &self.running,
                    &self.gate,
                    &self.relay,
                    &self.replica,
                    dispatch::Operation {
                        id: id.clone(),
                        method,
                        args,
                    },
                ) {
                    self.gate.emit(BridgeEvent::Response {
                        id,
                        result: Err(message),
                    });
                }
            }
            Command::AttachImage { id, name, bytes } => {
                let gate = self.gate.clone();
                let relay = self.relay.clone();
                spawn(async move {
                    let result = relay.attach_image(&name, bytes).await;
                    if let Err(e) = &result
                        && e.session_ended()
                    {
                        gate.post(Action::Failed(*e));
                    }
                    gate.emit(BridgeEvent::Response {
                        id,
                        result: result.map_err(|e| e.to_string()),
                    });
                })
            }
            #[cfg(not(target_family = "wasm"))]
            Command::NotificationView(body) => {
                let gate = self.gate.clone();
                let relay = self.relay.clone();
                spawn(async move {
                    if let Err(e) = relay.notification_view(&body).await
                        && e.session_ended()
                    {
                        gate.post(Action::Failed(e));
                    }
                });
            }
            Command::ReadImage { id, hash } => {
                let gate = self.gate.clone();
                let relay = self.relay.clone();
                spawn(async move {
                    let result = relay.download_image(&hash).await;
                    if let Err(e) = &result
                        && e.session_ended()
                    {
                        gate.post(Action::Failed(*e));
                    }
                    gate.emit(BridgeEvent::Image {
                        id,
                        result: result.map_err(|e| e.to_string()),
                    });
                })
            }
            _ => return Err(Error::InvalidRequest),
        }
        Ok(())
    }
    #[cfg(not(target_family = "wasm"))]
    fn dispatch_incoming(&mut self) {
        if self.waiting != 0 || !self.ready_to_claim {
            return;
        }
        for job in self.incoming.drain(..) {
            dispatch::accept(
                &self.platform,
                &self.running,
                &self.gate,
                &self.relay,
                &self.replica,
                job,
            )
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod order_tests {
    use super::{Authored, Local};
    use std::sync::Arc;
    use studio_domain::{Chat, Settings, Store};

    #[test]
    fn metadata_ancestry_tracks_applied_projections_and_consecutive_edits() {
        let mut store = Store::default();
        let mut local = Local::default();
        let seed = store.seed();
        local.track(&seed, true).unwrap();
        store
            .meta_mut()
            .extra
            .insert("claudeInstructions".into(), "One".into());
        let first = store.outgoing().unwrap();
        let base = Authored::baseline(local.authored.as_ref(), &first).unwrap();
        assert!(Arc::ptr_eq(&base, &seed.index));
        local.track(&first, false).unwrap();
        let mut imported = first.index.shared();
        imported["codexInstructions"] = "Remote".into();
        local.imported(&Some(Arc::new(imported.clone())), &[], &[]);
        store
            .meta_mut()
            .extra
            .insert("claudeInstructions".into(), "Two".into());
        let second = store.outgoing().unwrap();
        let base = Authored::baseline(local.authored.as_ref(), &second).unwrap();
        assert!(Arc::ptr_eq(&base, &first.index));
        local.track(&second, false).unwrap();
        imported["claudeInstructions"] = "Two".into();
        store
            .receive(Some(&imported), vec![], &[], Default::default(), false)
            .unwrap();
        let now = store.meta.clone();
        store
            .meta_mut()
            .extra
            .insert("claudeInstructions".into(), "Three".into());
        let third = store.outgoing().unwrap();
        let base = Authored::baseline(local.authored.as_ref(), &third).unwrap();
        assert!(Arc::ptr_eq(&base, &now));
        assert!(Arc::ptr_eq(
            &Authored::baseline(None, &third).unwrap(),
            &now
        ));
    }

    #[test]
    fn stale_order_must_not_delete_a_chat_imported_during_a_poll() {
        let mut store = Store::default();
        let mut local = Local::default();
        let held = Chat::new(Settings::default(), None, 1);
        store.load(held.clone(), vec![]).unwrap();
        local.track(&store.seed(), true).unwrap();
        // A phone dismisses a reset while the ongoing poll discovers a new
        // desktop conversation. The pending save has never seen this id.
        store.edit(&held.id).unwrap().title = "Already dismissed".into();
        let queued = store.outgoing().unwrap();
        let remote = Arc::new(Chat::new(Settings::default(), None, 2));
        local.imported(&None, std::slice::from_ref(&remote), &[]);
        assert!(local.track(&queued, false).unwrap().is_empty());
        assert!(local.seed.unwrap().chats.contains_key(&remote.id));
    }

    #[test]
    fn explicit_delete_updates_the_seed_and_does_not_swallow_recreation() {
        let mut local = Local::default();
        let mut store = Store::default();
        let chat = Chat::new(Settings::default(), None, 1);
        store.load(chat.clone(), Vec::new()).unwrap();
        local.track(&store.seed(), true).unwrap();
        store.remove(&chat.id).unwrap();
        let deletion = store.outgoing().unwrap();
        assert_eq!(
            local.track(&deletion, false).unwrap(),
            std::slice::from_ref(&chat.id)
        );
        assert!(!local.seed.as_ref().unwrap().chats.contains_key(&chat.id));
        store.insert(chat.clone()).unwrap();
        store.saved(deletion.revision);
        assert!(
            local
                .track(&store.outgoing().unwrap(), false)
                .unwrap()
                .is_empty()
        );
        assert!(local.seed.unwrap().chats.contains_key(&chat.id));
    }

    #[test]
    fn desktop_publication_receipts_follow_the_prior_poll_even_offline() {
        use super::BridgeEvent;
        let mut local = Local::default();
        let mut store = Store::default();
        let chat = Chat::new(Settings::default(), None, 1);
        store.load(chat.clone(), Vec::new()).unwrap();
        local.track(&store.seed(), true).unwrap();
        store.remove(&chat.id).unwrap();
        let deletion = store.outgoing().unwrap();
        let (events, inbox) = async_channel::unbounded();
        events
            .try_send(BridgeEvent::Changes {
                changes_id: 1,
                receipt: Default::default(),
                meta: None,
                upsert: vec![Arc::new(chat.clone())],
                remove: Vec::new(),
                drafts: Vec::new(),
                kept: Default::default(),
            })
            .unwrap();
        local.publish(&deletion, &events).unwrap();
        store.insert(chat).unwrap();
        let recreated = store.outgoing().unwrap();
        local.publish(&recreated, &events).unwrap();
        assert!(matches!(
            inbox.try_recv().unwrap(),
            BridgeEvent::Changes { changes_id: 1, .. }
        ));
        assert!(
            matches!(inbox.try_recv().unwrap(),BridgeEvent::Published(r) if r==deletion.revision)
        );
        assert!(
            matches!(inbox.try_recv().unwrap(),BridgeEvent::Published(r) if r==recreated.revision)
        );
        assert!(inbox.try_recv().is_err());
    }

    #[test]
    fn inconsistent_removals_reject_the_entire_patch() {
        let mut local = Local::default();
        let mut store = Store::default();
        let chat = Chat::new(Settings::default(), None, 1);
        store.load(chat.clone(), Vec::new()).unwrap();
        local.track(&store.seed(), true).unwrap();
        let mut patch = store.seed();
        patch.removed.push(chat.id.clone());
        assert!(local.track(&patch, false).is_err());
        patch.upsert.clear();
        patch.order.clear();
        assert!(local.track(&patch, true).is_err());
        patch.removed.push(chat.id.clone());
        assert!(local.track(&patch, false).is_err());
        patch.removed = vec!["not-an-id".into()];
        assert!(local.track(&patch, false).is_err());
        assert!(local.seed.unwrap().chats.contains_key(&chat.id));
    }
}
