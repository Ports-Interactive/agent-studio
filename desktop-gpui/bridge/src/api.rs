//! Commands move through unbounded channels. The GPUI thread never waits on a host,
//! storage or network operation.
use async_channel::{Receiver, Sender};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use studio_domain::{Chat, Patch, Run};
use studio_relay::administration as admin;
pub use studio_relay::{Binding, ConnectionStatus, Presence, Relay};
#[cfg(target_family = "wasm")]
pub use studio_relay::{ImportKind, ViewerReview};

/// UI notifications are coalesced across idle revision polls. Titles and
/// backup destinations belong in the user's window, never in diagnostics.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SyncStatus {
    pub synced_at: Option<u64>,
    pub remaining: usize,
    pub problem: Option<studio_relay::Error>,
    pub fleet_conflict: bool,
    pub held: studio_relay::ImageHold,
}
pub struct Recovery {
    pub path: String,
    pub missing_images: usize,
    pub fleet: studio_domain::Fleet,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Disconnected,
    Restoring,
    Pairing,
    Connected,
    Reconnecting,
    SigningOut,
}

/// Never log commands. Pair contains a transient key and a Request may contain a sign-in code.
pub enum Command {
    Restore,
    Pair {
        origin: String,
        key: String,
    },
    Disconnect,
    /// The desktop's initial order, metadata and all current conversations.
    Seed(Patch),
    /// Subsequent local changes. Order always contains all currently loaded conversation ids.
    Publish(Patch),
    /// Desktop only. Acknowledge a nonzero Changes::changes_id, and every preceding one,
    /// once the local workspace has persisted the imported conversations and metadata.
    SavedLocal(u64),
    Draft {
        key: String,
        text: String,
        details: Value,
        updated_at: u64,
        revision: u64,
    },
    Flush,
    /// Desktop only. v1 heartbeat connection statuses, running ids and supported host features.
    Presence(Value),
    /// Native leases carry a monotonic, per-window revision. Never wait
    /// for that request on the actor that persists conversations.
    #[cfg(not(target_family = "wasm"))]
    NotificationView(Value),
    /// In-memory selection hint to include the open chat's work on its
    /// next remote change. A selection alone never triggers a network read.
    #[cfg(target_family = "wasm")]
    Viewing(String),
    Hydrate(String),
    AttachImage {
        id: String,
        name: String,
        bytes: Vec<u8>,
    },
    ReadImage {
        id: String,
        hash: String,
    },
    Run(Run),
    Cancel(String),
    /// Query an observed reply on its execution host. No submission or replay.
    #[cfg(not(target_family = "wasm"))]
    CheckReply(studio_domain::ReplyCheck),
    /// A UUID unique to this operation, v1 RelayJob method (camelCase), and the fields of
    /// src/lib/transport.ts routed(...). Never pass a native command name as a relay method.
    Request {
        id: String,
        method: String,
        args: Value,
    },
    Shutdown,
}

pub enum BridgeEvent {
    SyncStatus(SyncStatus),
    Connection {
        phase: Phase,
        detail: String,
    },
    Ready {
        binding: Binding,
        environment_id: String,
    },
    /// Once per verified viewer session, before its first Changes event.
    /// Hydrate this device's defaults without marking a shared edit.
    #[cfg(target_family = "wasm")]
    ViewerPreferences(Value),
    Changes {
        changes_id: u64,
        receipt: crate::Receipt,
        meta: Option<Value>,
        upsert: Vec<Arc<Chat>>,
        remove: Vec<String>,
        drafts: Vec<Value>,
        kept: HashMap<String, Vec<String>>,
        #[cfg(target_family = "wasm")]
        display: Option<Arc<Chat>>,
        #[cfg(target_family = "wasm")]
        display_source: Option<studio_relay::DisplaySource>,
    },
    /// Native only. The actor consumed this publication after emitting all
    /// earlier Changes. This receipt doesn't confirm upload to the server.
    #[cfg(not(target_family = "wasm"))]
    Published(u64),
    /// Viewer only, after local IndexedDB commit.
    Saved(u64),
    DraftsSaved(u64),
    /// Viewer cache commit failed. Preserve the dirty edit in the controller
    /// and release the matching save waiters before offering an explicit retry.
    #[cfg(target_family = "wasm")]
    SaveFailed {
        revision: u64,
        error: String,
    },
    #[cfg(target_family = "wasm")]
    DraftSaveFailed {
        revision: u64,
        error: String,
    },
    Presence(Vec<Presence>),
    Full(Arc<Chat>),
    HydrationFailed {
        id: String,
        error: String,
    },
    #[cfg(not(target_family = "wasm"))]
    Offer {
        chat_id: String,
        run_id: String,
        turn: Box<studio_domain::Takeover>,
    },
    Follow {
        chat_id: String,
        run_id: String,
    },
    RunEvent {
        run_id: String,
        event: Value,
    },
    Finished {
        run_id: String,
        result: Result<Value, String>,
    },
    #[cfg(not(target_family = "wasm"))]
    ReplyChecked {
        check: studio_domain::ReplyCheck,
        absent: bool,
    },
    /// The stop request failed and the original operation is still active.
    /// Retain the same run and allow another explicit cancellation.
    CancelFailed {
        id: String,
        error: String,
    },
    RequestEvent {
        id: String,
        event: Value,
    },
    Image {
        id: String,
        result: Result<Vec<u8>, String>,
    },
    /// Desktop only. The local host has a model without current rendered views.
    /// Render using local command ids and reply with the 1.x {views} object.
    #[cfg(not(target_family = "wasm"))]
    ModelViews {
        args: Value,
        respond: Sender<Result<Value, String>>,
    },
    Response {
        id: String,
        result: Result<Value, String>,
    },
    Error(String),
}

#[derive(Clone)]
pub struct Bridge(Arc<Handle>);
#[derive(Default)]
pub(crate) struct Sessions {
    active: Option<(usize, Relay)>,
    listeners: Vec<Sender<Option<Relay>>>,
}
impl Sessions {
    fn listen(&mut self) -> Receiver<Option<Relay>> {
        let (send, receive) = async_channel::unbounded();
        let _ = send.try_send(self.active.as_ref().map(|(_, relay)| relay.clone()));
        self.listeners.retain(|s| !s.is_closed());
        self.listeners.push(send);
        receive
    }
    pub fn clear(&mut self) {
        if let Some((_, relay)) = self.active.take() {
            relay.retire();
            self.listeners.retain(|s| s.try_send(None).is_ok());
        }
    }
    pub fn install(&mut self, generation: usize, relay: &Relay) {
        self.clear();
        self.active = Some((generation, relay.clone()));
        self.listeners
            .retain(|s| s.try_send(Some(relay.clone())).is_ok());
    }
    pub fn remove(&mut self, generation: usize) {
        if self
            .active
            .as_ref()
            .is_some_and(|(id, _)| *id == generation)
        {
            self.clear();
        }
    }
}
struct Handle {
    send: Sender<crate::Envelope>,
    generation: Arc<AtomicUsize>,
    sessions: Arc<Mutex<Sessions>>,
}
impl Handle {
    fn send(&self, command: Command) -> Result<(), String> {
        let enqueue = |generation, command| {
            self.send
                .try_send(crate::Envelope {
                    generation,
                    action: crate::Action::User(Box::new(command)),
                })
                .map_err(|_| "The workspace service has stopped.".to_owned())
        };
        if matches!(
            command,
            Command::Restore | Command::Pair { .. } | Command::Disconnect | Command::Shutdown
        ) {
            let mut listeners = self.sessions.lock().unwrap();
            let next = self
                .generation
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1);
            listeners.clear();
            // Serialize generation changes with enqueueing them. A subsequent
            // restore must not overtake a pending explicit disconnect.
            enqueue(next, command)
        } else {
            enqueue(self.generation.load(Ordering::Acquire), command)
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.send(Command::Shutdown);
    }
}
impl Bridge {
    #[cfg(not(target_family = "wasm"))]
    pub fn desktop(
        client: studio_host::Client,
        environment_id: String,
        profile: std::path::PathBuf,
    ) -> (Self, Receiver<BridgeEvent>) {
        Self::start(crate::Platform {
            client,
            environment_id,
            profile,
            isolated: false,
            fixture: Default::default(),
        })
    }
    /// QA only, for a host started with start_with_cli_dir. Pairing is in memory, restricted
    /// to loopback, and bypasses the machine's protected credential service entirely.
    #[cfg(not(target_family = "wasm"))]
    pub fn isolated(
        client: studio_host::Client,
        environment_id: String,
        profile: std::path::PathBuf,
    ) -> (Self, Receiver<BridgeEvent>) {
        Self::start(crate::Platform {
            client,
            environment_id,
            profile,
            isolated: true,
            fixture: Default::default(),
        })
    }
    #[cfg(target_family = "wasm")]
    pub fn viewer() -> (Self, Receiver<BridgeEvent>) {
        Self::start(crate::Platform)
    }
    fn start(platform: crate::Platform) -> (Self, Receiver<BridgeEvent>) {
        let (send, receive) = async_channel::unbounded();
        let (events, stream) = async_channel::unbounded();
        let generation = Arc::new(AtomicUsize::new(0));
        let sessions = Arc::default();
        crate::start(
            platform,
            generation.clone(),
            send.clone(),
            receive,
            events,
            Arc::clone(&sessions),
        );
        (
            Self(Arc::new(Handle {
                send,
                generation,
                sessions,
            })),
            stream,
        )
    }
    /// Subscribe a workspace-scoped service. Each subscriber receives the current verified
    /// session (or None), then every replacement. A transition retires the previous session
    /// immediately, before the sign-out request can wait on the network.
    pub fn sessions(&self) -> Receiver<Option<Relay>> {
        self.0.sessions.lock().unwrap().listen()
    }
    pub fn send(&self, command: Command) -> Result<(), String> {
        self.0.send(command)
    }

    /// Passing no review checks the 1.x browser cache on request. Pass that
    /// exact review to import the selected changes. Dropping the returned
    /// future cancels a pending import before its cache transaction.
    #[cfg(target_family = "wasm")]
    pub fn viewer_changes(
        &self,
        review: Option<Box<ViewerReview>>,
    ) -> impl Future<Output = studio_relay::Result<Option<Box<ViewerReview>>>> + 'static {
        use studio_relay::Error;
        let active = self.0.sessions.lock().unwrap().active.clone();
        let current = self.0.generation.clone();
        let (done, reply) = async_channel::bounded(1);
        if let Some((generation, _)) = &active {
            let _ = self.0.send.try_send(crate::Envelope {
                generation: *generation,
                action: crate::Action::Handoff { review, done },
            });
        } else {
            drop(done)
        }
        async move {
            let (generation, session) = active.ok_or(Error::SignedOut)?;
            let response = reply.recv().await.map_err(|_| Error::SignedOut)?;
            if current.load(Ordering::Acquire) != generation || !session.is_connected() {
                return Err(Error::SignedOut);
            }
            response
        }
    }

    /// The user explicitly chose to keep a local backup and use the relay's
    /// fleet. Call only after the store has acknowledged pending writes. Apply
    /// just the returned fleet through the normal local save/publish path.
    pub fn resolve_settings(
        &self,
        meta: Arc<studio_domain::Meta>,
        order: Vec<String>,
    ) -> impl Future<Output = studio_relay::Result<Recovery>> + 'static {
        use studio_relay::Error;
        let active = self.0.sessions.lock().unwrap().active.clone();
        let current = self.0.generation.clone();
        let (done, reply) = async_channel::bounded(1);
        if let Some((generation, _)) = &active {
            let _ = self.0.send.try_send(crate::Envelope {
                generation: *generation,
                action: crate::Action::Resolve { meta, order, done },
            });
        } else {
            drop(done)
        }
        async move {
            let (generation, session) = active.ok_or(Error::SignedOut)?;
            let result = reply.recv().await.map_err(|_| Error::SignedOut)?;
            if current.load(Ordering::Acquire) != generation || !session.is_connected() {
                return Err(Error::SignedOut);
            }
            result
        }
    }
    /// Submit on this verified session, even if the returned future will be
    /// awaited later. A disconnect or session replacement invalidates a
    /// queued request and a reply already in transit, including one-time keys.
    pub fn administer(
        &self,
        request: admin::Request,
    ) -> impl Future<Output = admin::Result<admin::Answer>> + 'static {
        let active = self.0.sessions.lock().unwrap().active.clone();
        let current = self.0.generation.clone();
        let (done, reply) = async_channel::bounded(1);
        if let Some((generation, _)) = &active {
            let _ = self.0.send.try_send(crate::Envelope {
                generation: *generation,
                action: crate::Action::Administer(request, done),
            });
        } else {
            drop(done);
        }
        async move {
            let (generation, session) = active.ok_or(admin::Failure::AccessLost)?;
            let answer = reply.recv().await.map_err(|_| admin::Failure::AccessLost)?;
            if current.load(Ordering::Acquire) != generation || !session.is_connected() {
                return Err(admin::Failure::AccessLost);
            }
            answer
        }
    }

    /// Complete a relay exchange after all previously queued edits, including
    /// deferred streaming changes. The desktop must keep processing Changes
    /// and SavedLocal while awaiting this. Cancelling the future stops retries.
    pub async fn flush_confirmed(&self) -> Result<(), String> {
        let generation = self.0.generation.load(Ordering::Acquire);
        let (done, reply) = async_channel::bounded(1);
        self.0
            .send
            .try_send(crate::Envelope {
                generation,
                action: crate::Action::Confirm(done),
            })
            .map_err(|_| "The workspace service has stopped.".to_owned())?;
        let answer = reply.recv().await;
        if self.0.generation.load(Ordering::Acquire) != generation {
            return Err("The workspace changed while syncing.".to_owned());
        }
        answer.map_err(|_| "The workspace is disconnected.".to_owned())?
    }
}
