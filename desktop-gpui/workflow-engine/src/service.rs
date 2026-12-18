//! One service per GPUI root. Session changes cancel outstanding HTTP work and discard the
//! old workspace's queued commands before any request can reach a new workspace.
use crate::*;
use async_channel::{Receiver, Sender};
use futures::FutureExt;
use serde_json::{Value, json};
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
type Sessions = Receiver<Option<Relay>>;
type Envelope = (usize, WorkflowAction);
const REFRESH_MS: u64 = 10_000;

#[derive(Clone)]
pub struct WorkflowService {
    input: Sender<Envelope>,
    generation: Arc<AtomicUsize>,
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
        let task = serve(
            platform,
            sessions,
            commands,
            generation.clone(),
            out.clone(),
        );
        #[cfg(target_family = "wasm")]
        wasm_bindgen_futures::spawn_local(task);
        #[cfg(not(target_family = "wasm"))]
        {
            let errors = out.clone();
            if std::thread::Builder::new()
                .name("studio-workflows".into())
                .spawn(move || {
                    match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => {
                            runtime.block_on(task);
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
        (Self { input, generation }, events)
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
    meta: Arc<Meta>,
    chats: HashMap<String, Arc<Chat>>,
    order: Vec<String>,
    light: HashMap<String, Arc<Vec<String>>>,
    presence: Vec<Presence>,
    usage: HashMap<String, Value>,
}
impl World {
    fn sync(&mut self, patch: Patch) {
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
    world: World,
    out: Sender<WorkflowUpdate>,
    commands: Receiver<Envelope>,
    generation: usize,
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
    commands: Receiver<Envelope>,
    generation: Arc<AtomicUsize>,
    out: Sender<WorkflowUpdate>,
) {
    let mut context = Context {
        platform,
        commands,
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

async fn serve_session(context: &mut Context, selected: Option<Relay>) {
    #[cfg(target_family = "wasm")]
    {
        context.platform.environment = selected
            .as_ref()
            .map_or_else(String::new, |s| s.environment().to_owned());
    }
    let mut service = Documents::new(context, selected).await;
    let mut poll_at = millis().saturating_add(REFRESH_MS);
    if let Err(e) = service.refresh(context).await {
        context.error(e);
    }
    loop {
        let timer = sleep(poll_at.saturating_sub(millis())).fuse();
        futures::pin_mut!(timer);
        loop {
            let incoming = futures::select_biased! {
                _=timer=>break,
                message=context.commands.recv().fuse()=>message,
            };
            let Ok((generation, action)) = incoming else {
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
                WorkflowAction::Shutdown => return,
                WorkflowAction::Sync(patch) => {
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
                    context.world.usage.insert(connection_id, snapshot);
                    Ok(())
                }
                WorkflowAction::Refresh => service.refresh(context).await,
                WorkflowAction::Watch(ids) => service.watch(context, ids).await,
                change => service.change(context, change).await,
            };
            if let Err(e) = outcome {
                context.error(e)
            }
        }
        if service.index.mode == "relay"
            && let Err(e) = service.refresh(context).await
        {
            context.error(e);
        }
        poll_at = millis().saturating_add(REFRESH_MS);
    }
}

#[derive(Default)]
struct Documents {
    store: Option<WorkflowStore>,
    index: Arc<WorkflowIndex>,
    watched: BTreeSet<String>,
    opened: BTreeMap<String, Arc<OpenDoc>>,
    offset: i64,
    seen: HashSet<String>,
    ready: bool,
}
