//! One service per GPUI root. Session changes cancel outstanding HTTP work and discard the
//! old workspace's queued commands before any request can reach a new workspace.
use crate::*;
use async_channel::{Receiver, Sender};
use futures::FutureExt;
#[cfg(not(target_family = "wasm"))]
use serde_json::Value;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use studio_domain::{Chat, Meta, Patch, millis};
#[cfg(not(target_family = "wasm"))]
use studio_host::Client;
use studio_relay::{Presence, Relay};

mod documents;
#[cfg(not(target_family = "wasm"))]
mod driver;
#[cfg(not(target_family = "wasm"))]
mod history;
#[cfg(not(target_family = "wasm"))]
mod runtime;
#[cfg(not(target_family = "wasm"))]
mod tools;
#[cfg(not(target_family = "wasm"))]
mod triggers;
type Sessions = Receiver<Option<Relay>>;
type Envelope = (usize, WorkflowAction);
const REFRESH_MS: u64 = 10_000;

#[derive(Clone)]
pub struct WorkflowService {
    input: Sender<Envelope>,
    generation: Arc<AtomicUsize>,
    driven: Arc<AtomicUsize>,
}
#[derive(Clone)]
struct Platform {
    #[cfg(not(target_family = "wasm"))]
    client: Client,
    environment: String,
}
impl WorkflowService {
    #[cfg(not(target_family = "wasm"))]
    pub fn desktop(
        client: Client,
        environment_id: String,
        sessions: Sessions,
    ) -> (Self, Receiver<WorkflowUpdate>) {
        Self::start(
            Platform {
                client,
                environment: environment_id,
            },
            sessions,
        )
    }
    #[cfg(target_family = "wasm")]
    pub fn viewer(sessions: Sessions) -> (Self, Receiver<WorkflowUpdate>) {
        Self::start(
            Platform {
                environment: String::new(),
            },
            sessions,
        )
    }
    fn start(platform: Platform, sessions: Sessions) -> (Self, Receiver<WorkflowUpdate>) {
        let (input, commands) = async_channel::unbounded();
        let (out, events) = async_channel::unbounded();
        let generation = Arc::new(AtomicUsize::new(0));
        let epoch = generation.clone();
        let sender = out.clone();
        let driven = Arc::new(AtomicUsize::new(0));
        let count = driven.clone();
        let mailbox = (input.downgrade(), commands);
        let task = move || serve(platform, sessions, mailbox, epoch, sender, count);
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(task());
        #[cfg(not(target_family = "wasm"))]
        {
            let errors = out.clone();
            if std::thread::Builder::new()
                .name("studio-workflows".into())
                .spawn(move || {
                    match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        // The native expression parser protects recursion. Give its
                        // blocking pool room for the deepest path in debug builds.
                        .thread_stack_size(16 * 1024 * 1024)
                        .build()
                    {
                        Ok(runtime) => {
                            runtime.block_on(task());
                            runtime.shutdown_background();
                        }
                        Err(_) => {
                            let _ = errors.try_send(WorkflowUpdate::Error(
                                "Cannot start the workflow service.".into(),
                            ));
                        }
                    }
                })
                .is_err()
            {
                let _ = out.try_send(WorkflowUpdate::Error(
                    "Cannot start the workflow worker.".into(),
                ));
            }
        }
        (
            Self {
                input,
                generation,
                driven,
            },
            events,
        )
    }
    /// Running workflows actually driven by this desktop, including a run
    /// awaiting an answer. Paused runs and another desktop's leases do not count.
    pub fn driven_runs(&self) -> usize {
        self.driven.load(Ordering::Acquire)
    }
    /// Enqueue immediately, preserving this generation even if the caller
    /// awaits its result only after flushing other workspace changes.
    pub fn export(
        &self,
    ) -> impl std::future::Future<Output = Result<Option<crate::WorkflowValue>, String>> + use<>
    {
        let generation = self.generation.clone();
        let original = generation.load(Ordering::Acquire);
        let (tx, rx) = async_channel::bounded(1);
        let sent = self.input.try_send((original, WorkflowAction::Export(tx)));
        async move {
            sent.map_err(|_| "The workflow service stopped.".to_string())?;
            let result = rx.recv().await;
            if generation.load(Ordering::Acquire) != original {
                return Err("The workspace changed during export.".into());
            }
            result.map_err(|_| "Workflow export was interrupted.".to_string())?
        }
    }
    /// Queue without blocking the GPUI window. Each write returns a Response event.
    pub fn send(&self, command: WorkflowAction) -> Result<(), String> {
        self.input
            .try_send((self.generation.load(Ordering::Acquire), command))
            .map_err(|_| "The workflow service stopped.".into())
    }
}

#[cfg(not(target_family = "wasm"))]
async fn sleep(ms: u64) {
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await
}
#[cfg(target_family = "wasm")]
async fn sleep(ms: u64) {
    let timer = js_sys::Promise::new(&mut |done, fail| {
        if web_sys::window().is_none_or(|w| {
            w.set_timeout_with_callback_and_timeout_and_arguments_0(&done, ms as i32)
                .is_err()
        }) {
            let _ = fail.call0(&wasm_bindgen::JsValue::NULL);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(timer).await;
}

#[derive(Default)]
struct World {
    loaded: bool,
    meta: Arc<Meta>,
    chats: HashMap<String, Arc<Chat>>,
    order: Vec<String>,
    light: HashMap<String, Arc<Vec<String>>>,
    presence: Vec<Presence>,
    usage: studio_usage::UsageReadings,
}
impl World {
    fn forget_usage(&mut self, id: &str) {
        self.usage.forget_connection(id);
        for host in &mut self.presence {
            host.connections.retain(|c| c.connection_id != id);
            host.account_updates.retain(|v| v["connectionId"] != id);
        }
    }

    fn retired_logins(&self, incoming: &Arc<Meta>) -> Vec<String> {
        if Arc::ptr_eq(&self.meta, incoming) {
            return Vec::new();
        }
        self.meta.fleet.retired_logins(&incoming.fleet)
    }

    fn record_usage(&mut self, id: String, snapshot: studio_usage::UsageSnapshot) {
        if !self.loaded
            || self
                .meta
                .fleet
                .owner(&id)
                .is_some_and(|a| a.provider == snapshot.provider)
        {
            let settings = studio_domain::Settings {
                provider: snapshot.provider,
                connection_id: Some(id),
                ..Default::default()
            };
            self.usage.insert(&settings, snapshot);
        }
    }

    fn sync(&mut self, patch: Patch) {
        // The first account update can arrive just before the workspace.
        // Verify provisional readings once the account list is available.
        if !self.loaded && !self.usage.raw().is_empty() {
            let fleet = &patch.index.fleet;
            let known = fleet
                .connections
                .iter()
                .filter_map(|c| {
                    fleet
                        .account(&c.account_id)
                        .map(|a| (c.id.clone(), a.provider))
                })
                .collect();
            self.usage.retain_connections(&known);
        }
        self.loaded = true;
        self.meta = patch.index;
        if patch.order != self.order {
            self.order = patch.order;
            let known: HashSet<_> = self.order.iter().collect();
            self.chats.retain(|id, _| known.contains(id));
            self.light.retain(|id, _| known.contains(id));
        }
        for c in patch.upsert {
            self.light.remove(&c.id);
            self.chats.insert(c.id.clone(), c);
        }
        self.light.extend(patch.restore);
    }
}

struct Context {
    platform: Platform,
    driven: Arc<AtomicUsize>,
    world: World,
    out: Sender<WorkflowUpdate>,
    commands: Receiver<Envelope>,
    #[cfg(not(target_family = "wasm"))]
    replies: async_channel::WeakSender<Envelope>,
    #[cfg(not(target_family = "wasm"))]
    match_slots: Arc<tokio::sync::Semaphore>,
    generation: usize,
}
impl Drop for Context {
    fn drop(&mut self) {
        self.driven.store(0, Ordering::Release)
    }
}
impl Context {
    fn emit(&self, event: WorkflowUpdate) {
        let _ = self.out.try_send(event);
    }
    fn error(&self, message: String) {
        self.emit(WorkflowUpdate::Error(message));
    }
    fn environment(&self) -> &str {
        &self.platform.environment
    }
}
async fn serve(
    platform: Platform,
    sessions: Sessions,
    mailbox: (async_channel::WeakSender<Envelope>, Receiver<Envelope>),
    generation: Arc<AtomicUsize>,
    out: Sender<WorkflowUpdate>,
    driven: Arc<AtomicUsize>,
) {
    let mut context = Context {
        platform,
        driven,
        commands: mailbox.1,
        #[cfg(not(target_family = "wasm"))]
        replies: mailbox.0,
        // A parallel graph may start many independent conditions in one
        // tick. Queue them rather than reserving a native stack per item.
        #[cfg(not(target_family = "wasm"))]
        match_slots: Arc::new(tokio::sync::Semaphore::new(
            std::thread::available_parallelism().map_or(1, usize::from),
        )),
        out,
        generation: 0,
        world: World::default(),
    };
    let mut selected = sessions.try_recv().ok().flatten();
    let mut watching = true;
    loop {
        let next = if watching {
            futures::select_biased! {
                change=sessions.recv().fuse()=>change,
                _=serve_session(&mut context,selected).fuse()=>return,
            }
        } else {
            serve_session(&mut context, None).await;
            return;
        };
        selected = match next {
            Ok(binding) => binding,
            Err(_) => {
                watching = false;
                None
            }
        };
        context.driven.store(0, Ordering::Release);
        context.generation = generation.fetch_add(1, Ordering::AcqRel) + 1;
        #[cfg(target_family = "wasm")]
        {
            context.world = World::default();
        }
        #[cfg(not(target_family = "wasm"))]
        {
            context.world.presence.clear();
            context.world.usage.clear();
        }
        context.emit(WorkflowUpdate::Clear);
    }
}

async fn revision_hint(changes: &Option<Receiver<u64>>) -> u64 {
    if let Some(changes) = changes
        && let Ok(revision) = changes.recv().await
    {
        return revision;
    }
    futures::future::pending().await
}

async fn serve_session(context: &mut Context, selected: Option<Relay>) {
    #[cfg(target_family = "wasm")]
    {
        context.platform.environment = selected
            .as_ref()
            .map_or_else(String::new, |s| s.environment().to_owned());
    }
    let revisions = selected.as_ref().map(Relay::workflow_changes);
    let mut service = Documents::new(context, selected).await;
    #[cfg(not(target_family = "wasm"))]
    let mut runtime = runtime::Runtime::default();
    let mut poll_at = millis().saturating_add(REFRESH_MS);
    if let Err(e) = service.refresh(context).await {
        context.error(e);
    }
    loop {
        #[cfg(not(target_family = "wasm"))]
        let next = poll_at.min(runtime.wake);
        #[cfg(target_family = "wasm")]
        let next = poll_at;
        let timer = sleep(next.saturating_sub(millis())).fuse();
        futures::pin_mut!(timer);
        loop {
            let incoming = futures::select_biased! {
                _=timer=>break,
                hint=revision_hint(&revisions).fuse()=>{
                    if service.index.mode!="relay" || hint==service.index.revision {continue;}
                    Ok((context.generation,WorkflowAction::Refresh))
                },
                message=context.commands.recv().fuse()=>message,
            };
            let Ok((generation, action)) = incoming else {
                #[cfg(not(target_family = "wasm"))]
                runtime.close(&mut service).await;
                return;
            };
            if generation != context.generation {
                if let Some(id) = action.document_id() {
                    context.emit(WorkflowUpdate::Response {
                        id: id.into(),
                        result: Err("The workspace changed.".into()),
                    });
                }
                continue;
            }
            let outcome = match action {
                WorkflowAction::Shutdown => {
                    #[cfg(not(target_family = "wasm"))]
                    runtime.close(&mut service).await;
                    return;
                }
                #[cfg(not(target_family = "wasm"))]
                WorkflowAction::HostResult { id, result } => {
                    runtime.answer(&id, result, context, &service);
                    Ok(())
                }
                #[cfg(not(target_family = "wasm"))]
                WorkflowAction::Tool(signal) => {
                    runtime.tools.poke(&signal);
                    Ok(())
                }
                WorkflowAction::ForgetUsage(id) => {
                    context.world.forget_usage(&id);
                    #[cfg(not(target_family = "wasm"))]
                    runtime.forget_usage(&id);
                    Ok(())
                }
                WorkflowAction::Sync(patch) => {
                    for id in context.world.retired_logins(&patch.index) {
                        context.world.forget_usage(&id);
                        #[cfg(not(target_family = "wasm"))]
                        runtime.forget_usage(&id);
                    }
                    #[cfg(not(target_family = "wasm"))]
                    runtime.mark(&patch);
                    context.world.sync(patch);
                    Ok(())
                }
                WorkflowAction::Presence(p) => {
                    context.world.presence = p;
                    Ok(())
                }
                WorkflowAction::Usage {
                    connection_id,
                    snapshot,
                } => {
                    if let Ok(snapshot) =
                        studio_domain::decode::<studio_usage::UsageSnapshot>(snapshot)
                    {
                        context.world.record_usage(connection_id, snapshot);
                    }
                    Ok(())
                }
                WorkflowAction::Refresh => service.refresh(context).await,
                WorkflowAction::Export(tx) => {
                    if let Some(store) = service.store.as_ref() {
                        let read = store.export_task();
                        let job = async move {
                            if !tx.is_closed() {
                                let _ = tx.try_send(read.await.map(Some));
                            }
                        };
                        #[cfg(target_family = "wasm")]
                        wasm_bindgen_futures::spawn_local(job);
                        #[cfg(not(target_family = "wasm"))]
                        tokio::spawn(job);
                    } else {
                        let _ = tx.try_send(Ok(None));
                    }
                    Ok(())
                }
                WorkflowAction::Watch(ids) => service.watch(context, ids).await,
                change => service.change(context, change).await,
            };
            if let Err(e) = outcome {
                context.error(e)
            }
            #[cfg(not(target_family = "wasm"))]
            {
                runtime.nudge();
                if runtime.wake < next {
                    break;
                }
            }
        }
        if millis() >= poll_at {
            if service.index.mode == "relay"
                && let Err(e) = service.refresh(context).await
            {
                context.error(e);
            }
            poll_at = millis().saturating_add(REFRESH_MS);
        }
        #[cfg(not(target_family = "wasm"))]
        if millis() >= runtime.wake {
            runtime.tick(context, &mut service).await;
        }
    }
}

#[derive(Default)]
struct Documents {
    #[cfg(not(target_family = "wasm"))]
    history: Option<history::History>,
    store: Option<WorkflowStore>,
    index: Arc<WorkflowIndex>,
    watched: BTreeSet<String>,
    opened: BTreeMap<String, Arc<OpenDoc>>,
    offset: i64,
    seen: HashSet<String>,
    ready: bool,
}

#[cfg(test)]
mod login_tests {
    use super::{Arc, Meta, Patch, World};
    use serde_json::json;
    use studio_domain::{Provider, Settings};
    use studio_usage::UsageSnapshot;

    fn patch() -> Patch {
        let fleet = serde_json::from_value(json!({
            "computers":[{"id":"host","name":"Host"}],
            "environments":[{"id":"here","computerId":"host","name":"Desk","platform":"windows"}],
            "accounts":[
                {"id":"a","name":"Account","purpose":"work","provider":"codex"},
                {"id":"b","name":"Peer","purpose":"work","provider":"codex"}
            ],
            "connections":[
                {"id":"first","accountId":"a","environmentId":"here","profile":"existing"},
                {"id":"peer","accountId":"b","environmentId":"here","profile":"isolated"}
            ]
        }))
        .unwrap();
        Patch {
            revision: 1,
            index: Arc::new(Meta {
                fleet,
                ..Default::default()
            }),
            observed: None,
            order: vec![],
            removed: vec![],
            upsert: vec![],
            restore: Default::default(),
        }
    }

    #[test]
    fn changes_retain_peers_but_discard_live_limits_and_presence_for_a_replaced_login() {
        let mut world = World::default();
        let settings = |id: &str| Settings {
            connection_id: Some(id.into()),
            provider: Provider::Codex,
            ..Default::default()
        };
        let snapshot = || UsageSnapshot {
            provider: Provider::Codex,
            checked_at: 111,
            ..Default::default()
        };
        for id in ["first", "peer", "absent"] {
            world.record_usage(id.into(), snapshot());
        }
        let mut change = patch();
        world.sync(change.clone());
        assert!(world.usage.get(&settings("absent")).is_none());
        assert!(world.usage.get(&settings("first")).is_some());
        assert!(world.usage.get(&settings("peer")).is_some());
        world.presence = serde_json::from_value(json!([{
            "environmentId":"here","online":true,"seenAt":111000,"running":[],
            "connections":[
                {"connectionId":"first","installed":true,"auth":"ready","detail":""},
                {"connectionId":"peer","installed":true,"auth":"ready","detail":""}
            ],
            "accountUpdates":[{"connectionId":"first"},{"connectionId":"peer"}]
        }]))
        .unwrap();
        assert!(world.retired_logins(&change.index).is_empty());
        let fleet = &mut Arc::make_mut(&mut change.index).fleet;
        fleet.accounts[0].name = "New name".into();
        fleet.connections[0]
            .extra
            .insert("sharedContext".into(), json!("none"));
        assert!(world.retired_logins(&change.index).is_empty());
        Arc::make_mut(&mut change.index).fleet.connections[0].profile = "isolated".into();
        assert_eq!(world.retired_logins(&change.index), ["first"]);
        world.forget_usage("first");
        world.sync(change);
        assert!(world.usage.get(&settings("first")).is_none());
        assert!(world.usage.get(&settings("peer")).is_some());
        assert!(!world.presence[0].available("first"));
        assert!(world.presence[0].available("peer"));
        assert_eq!(
            world.presence[0].account_updates,
            [json!({"connectionId":"peer"})]
        );
        world.record_usage("absent".into(), snapshot());
        world.record_usage(
            "first".into(),
            UsageSnapshot {
                provider: Provider::Claude,
                ..snapshot()
            },
        );
        assert_eq!(world.usage.raw().len(), 1);
        world.record_usage("first".into(), snapshot());
        assert_eq!(world.usage.raw().len(), 2);
    }
}
