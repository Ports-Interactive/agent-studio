//! GPUI controller for authenticated workspaces. The offline catalog is a
//! separate launch mode and never handles input from this controller.
use super::*;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use studio_domain::{
    self as domain, Chat as Conversation, Drafts, Event as RunEvent, Input as Submission,
    Properties, Provider, Run as Dispatch, RunOptions, Scratch, Settings, Status, Store, Update,
    decode, millis, new_id,
};
mod accounting;
mod accounts;
mod administration;
mod app_updates;
mod balancing;
mod capacity;
mod commands;
mod compaction;
#[cfg(not(target_family = "wasm"))]
mod composer;
#[path = "composition/mod.rs"]
mod composition;
mod content;
mod conversations;
mod dates;
mod entrance;
mod flows;
mod instructions;
mod interviews;
mod layout;
mod logins;
mod media;
mod messages;
mod naming;
#[cfg(not(target_family = "wasm"))]
mod native;
mod notifications;
mod panels;
mod persistence;
mod portability;
mod probe;
mod prose;
mod providers;
mod queue;
#[cfg(not(target_family = "wasm"))]
mod recovery;
mod relay;
mod repositories;
mod revisions;
mod settings;
mod sidebar;
mod sources;
mod storage;
mod usage;
#[cfg(not(target_family = "wasm"))]
mod window;
mod work;

pub(super) fn demo() -> bool {
    #[cfg(target_family = "wasm")]
    {
        crate::browser::demo()
    }
    #[cfg(not(target_family = "wasm"))]
    {
        std::env::var_os("STUDIO_GPUI_DEMO").is_some_and(|v| v == "1")
            || std::env::args_os()
                .nth(1)
                .is_some_and(|v| v == "--demo" || !v.to_string_lossy().starts_with('-'))
    }
}

type Reply = Result<Value, String>;
type Callback = Box<dyn FnOnce(&mut Studio, Reply, &mut Window, &mut Context<Studio>)>;

#[cfg(not(target_family = "wasm"))]
struct Opened {
    store: Store,
    environment_id: String,
    drafts: Drafts,
    native: native::Native,
    follow: Vec<String>,
    warning: Option<String>,
}

enum Signal {
    #[cfg(not(target_family = "wasm"))]
    Opened(Result<Box<Opened>, String>),
    #[cfg(not(target_family = "wasm"))]
    Platform(studio_platform::Event),
    Run(String, Result<RunEvent, String>),
    Finished(String, Reply),
    #[cfg(not(target_family = "wasm"))]
    Estimate(String, u64),
    Result(String, Reply),
    Full(String, Result<Box<Conversation>, String>),
    Saved(u64, Result<(), String>),
    DraftsSaved(u64, Result<(), String>),
    App(String, Value),
    #[cfg(not(target_family = "wasm"))]
    Transfer(Box<studio_host::TransferNotice>),
    #[cfg(not(target_family = "wasm"))]
    Closed,
    #[cfg(not(target_family = "wasm"))]
    Disconnected,
    #[cfg(not(target_family = "wasm"))]
    Reconnected(Result<(), String>),
    #[cfg(not(target_family = "wasm"))]
    Answered,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Chats,
    Cost,
    Connections,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Panel {
    Effort,
    Chat(String),
    Order(String),
    Add(Provider, String),
    Rename(String),
    Remove(String, Vec<(String, String)>),
    Discard(String, u64),
    Configure,
    Administration,
    Folder,
    Account(String),
    Detached(String),
    Computer,
    SignIn(String),
    Templates,
    Usage,
    ResetCredit {
        id: String,
        token: String,
        usage: bool,
    },
    Relay,
    Question(String),
    #[cfg(not(target_family = "wasm"))]
    Transfer,
}

struct Task {
    started: Instant,
    stopping: bool,
    connection: String,
    remote: bool,
}

#[derive(Default)]
struct SyncState {
    saving: Option<u64>,
    #[cfg(not(target_family = "wasm"))]
    profiles: relay::PendingProfiles,
    committed: Option<domain::Patch>,
    drafted: u64,
    drafting: Option<u64>,
    timer: bool,
    fault: Option<String>,
    draft_fault: Option<String>,
    closing: bool,
    #[cfg(not(target_family = "wasm"))]
    closed: bool,
    wait: Vec<(u64, Callback)>,
}

pub(super) struct Workspace {
    instance: String,
    calendar: dates::Calendar,
    store: Store,
    drafts: Drafts,
    #[cfg(not(target_family = "wasm"))]
    native: Option<native::Native>,
    #[cfg(not(target_family = "wasm"))]
    recovery: recovery::Recovery,
    environment: String,
    link: relay::Link,
    prefs: settings::Preferences,
    updates: app_updates::Updates,
    sidebar_focus: FocusHandle,
    entrances: entrance::Entrances,
    dialog_focus: panels::DialogFocus,
    image_focus: panels::DialogFocus,
    #[cfg(target_family = "wasm")]
    installer_focus: panels::DialogFocus,
    ready: bool,
    error: Option<String>,
    warning: Option<String>,
    sync: SyncState,
    calls: HashMap<String, Callback>,
    requests: HashMap<String, String>,
    running: HashMap<String, Task>,
    handoffs: queue::Handoffs,
    loading: HashSet<String>,
    pending_submit: Option<conversations::PendingSubmit>,
    hydrated: storage::Hydrated,
    statuses: HashMap<String, Value>,
    reports: Option<accounting::Accounting>,
    usage: usage::Usage,
    balance: balancing::Balance,
    instructions: instructions::Editors,
    compaction: compaction::Controls,
    administration: administration::AdministrationUi,
    portability: portability::WorkspaceData,
    alerts: notifications::Alerts,
    clis: providers::Inventories,
    signing: HashMap<String, Value>,
    logins: logins::Logins,
    names: naming::Names,
    capacity: capacity::Binding,
    accounts: accounts::Accounts,
    connection_focus: String,
    page: Page,
    panel: Option<Panel>,
    field: Entity<InputState>,
    key_field: Entity<InputState>,
    forms: interviews::Book,
    content: content::Viewers,
    flows: Option<flows::Flows>,
    workflow_notice: Option<(String, String, String)>,
    active: String,
    fresh: Scratch,
    views: HashMap<String, (u64, Chat)>,
    expanded: HashSet<String>,
    attachments: HashMap<String, Vec<Value>>,
    media: media::Media,
    work: work::Work,
    repos: repositories::Bridge,
    revisions: revisions::Bridge,
    sources: Option<sources::Sources>,
    uploads: HashMap<String, usize>,
    nav_index: sidebar::Index,
    nav: sidebar::Navigator,
    closed_groups: HashSet<String>,
    writing: composition::Session,
    resting: bool,
    query: String,
    inspect: Option<probe::Probe>,
}

impl Workspace {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        #[cfg(not(target_family = "wasm"))]
        w.scope_accessibility_to_visible_surface();
        let field = cx.new(|cx| InputState::new(w, cx));
        let key_field = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("Enter your private workspace key")
        });
        for entity in [&field, &key_field] {
            cx.subscribe_in(entity, w, |s, _, event: &InputEvent, w, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    s.accept_panel(w, cx);
                }
                cx.notify();
            })
            .detach();
        }
        let inspect = probe::Probe::start();
        Self {
            instance: new_id(),
            calendar: dates::Calendar::default(),
            store: Store::default(),
            drafts: Drafts::default(),
            #[cfg(not(target_family = "wasm"))]
            native: None,
            #[cfg(not(target_family = "wasm"))]
            recovery: Default::default(),
            environment: String::new(),
            link: Default::default(),
            prefs: Default::default(),
            updates: Default::default(),
            sidebar_focus: cx.focus_handle(),
            entrances: entrance::Entrances::default(),
            dialog_focus: panels::DialogFocus::new(cx),
            image_focus: panels::DialogFocus::new(cx),
            #[cfg(target_family = "wasm")]
            installer_focus: panels::DialogFocus::new(cx),
            ready: false,
            error: None,
            warning: None,
            sync: SyncState::default(),
            calls: HashMap::new(),
            requests: HashMap::new(),
            running: HashMap::new(),
            handoffs: Default::default(),
            loading: HashSet::new(),
            pending_submit: None,
            hydrated: Default::default(),
            statuses: HashMap::new(),
            reports: None,
            usage: usage::Usage::default(),
            balance: Default::default(),
            instructions: Default::default(),
            compaction: Default::default(),
            administration: Default::default(),
            portability: Default::default(),
            alerts: notifications::Alerts::default(),
            clis: Default::default(),
            signing: HashMap::new(),
            logins: Default::default(),
            names: Default::default(),
            capacity: capacity::Binding::new(inspect.clone(), w, cx),
            revisions: revisions::Bridge::new(w, cx, inspect.clone()),
            accounts: Default::default(),
            connection_focus: String::new(),
            page: Page::Chats,
            panel: None,
            field,
            key_field,
            active: String::new(),
            fresh: Scratch::default(),
            forms: Default::default(),
            content: Default::default(),
            flows: None,
            workflow_notice: None,
            views: HashMap::new(),
            expanded: HashSet::new(),
            attachments: HashMap::new(),
            media: Default::default(),
            sources: None,
            repos: repositories::Bridge::new(w, cx, inspect.clone()),
            work: work::Work::new(w, cx, inspect.clone()),
            uploads: HashMap::new(),
            nav_index: Default::default(),
            nav: sidebar::Navigator::new(cx),
            closed_groups: HashSet::new(),
            writing: Default::default(),
            resting: false,
            query: String::new(),
            inspect,
        }
    }
    fn selected(&self) -> Option<&Conversation> {
        self.store.get(&self.active)
    }
    fn key(&self) -> String {
        if self.selected().is_some() {
            format!("chat:{}", self.active)
        } else {
            format!("scratch:{}", self.active)
        }
    }
    fn settings(&self) -> &Settings {
        self.selected()
            .map(|c| &c.settings)
            .or(self.fresh.settings.as_ref())
            .expect("selection initialized after open")
    }
    fn location(&self) -> Option<&domain::Location> {
        if let Some(chat) = self.selected() {
            chat.location.as_ref()
        } else {
            self.fresh.location.as_ref()
        }
    }
    fn connection(&self) -> &str {
        self.settings().connection_id.as_deref().unwrap_or_default()
    }
    #[cfg(not(target_family = "wasm"))]
    fn profile_saved(&self, id: &str) -> bool {
        !self.sync.profiles.waiting(id)
    }
    #[cfg(target_family = "wasm")]
    fn profile_saved(&self, _: &str) -> bool {
        // A viewer receives status from the operating computer.
        true
    }
    fn status(&self, connection: &str) -> &Value {
        self.statuses.get(connection).unwrap_or(&Value::Null)
    }
    fn authenticated(&self, id: &str) -> bool {
        let state = self.status(id);
        self.profile_saved(id)
            && state["installed"] == true
            && state["auth"] == "ready"
            && state["checkFailed"] != true
    }
    fn local(&self, id: &str) -> bool {
        !cfg!(target_family = "wasm")
            && self.store.meta.fleet.connection(id).is_some_and(|c| {
                self.store.meta.fleet.host_of(&c.environment_id) == self.environment
            })
    }
    fn relay_ready(&self) -> bool {
        self.link.connected() && self.link.status() == Some(studio_bridge::Phase::Connected)
    }

    // A retained status can outlive a heartbeat or a browser's connection.
    // Validate the owner of this exact account before starting a new run.
    fn send_route_ready(&self, id: &str) -> bool {
        self.local(id)
            || (self.relay_ready()
                && self
                    .store
                    .meta
                    .fleet
                    .connection(id)
                    .is_some_and(|connection| self.environment_online(&connection.environment_id)))
    }

    fn provider(&self, id: &str) -> Option<Provider> {
        self.store.meta.fleet.owner(id).map(|a| a.provider)
    }
    fn model_list(&self) -> &[Value] {
        self.store.model_list(self.settings())
    }
    fn model(&self) -> Option<&Value> {
        let name = &self.settings().model;
        self.model_list().iter().find(|m| m["id"] == *name)
    }
    fn model_label(&self) -> String {
        domain::replies::selected_model_name(&self.settings().model, self.model_list())
    }
    fn effort_list(&self) -> Vec<String> {
        self.model()
            .and_then(|m| m["reasoningLevels"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    }
    fn active_run(&self) -> Option<&str> {
        self.selected().and_then(Conversation::active_run)
    }
    fn saving(&self) -> bool {
        self.sync.saving.is_some() || self.sync.drafting.is_some()
    }
    fn reason(&self, id: &str) -> Option<String> {
        let Some(provider) = self.provider(id) else {
            return Some("Choose an account.".into());
        };
        let label = self
            .store
            .meta
            .fleet
            .owner(id)
            .map_or(provider.name(), |a| a.name.as_str());
        let status = self.status(id);
        if status.is_null() {
            Some(format!("Checking {label}…"))
        } else if status["checkFailed"] == true {
            Some(format!("{label} is unverified."))
        } else if status["installed"] != true {
            Some(format!("{} is unavailable.", provider.name()))
        } else if status["auth"] == "login" {
            Some(format!("Sign in to {label}."))
        } else if status["auth"] != "ready" {
            Some(format!("{label} is unverified."))
        } else {
            None
        }
    }
}

impl Studio {
    fn ws(&self) -> &Workspace {
        self.workspace.as_deref().expect("workspace controller")
    }
    fn ws_mut(&mut self) -> &mut Workspace {
        self.workspace.as_deref_mut().expect("workspace controller")
    }
    fn warn(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        self.ws_mut().warning = Some(error.into());
        cx.notify();
    }
    pub(super) fn begin_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_activation(w, |s, w, cx| {
            #[cfg(not(target_family = "wasm"))]
            if s.ws().ready {
                s.capacity_visibility(w, cx);
            }
            if w.is_window_active() {
                s.ws_mut().calendar = dates::Calendar::default();
                if s.ws().ready {
                    s.ws().repos.view.update(cx, |r, cx| r.refresh(cx));
                    s.refresh_balance(w, cx);
                }
                s.ws().nav_index.clear();
            }
            s.read_alerts(true, w, cx);
            if !w.is_window_active() {
                s.flush_on_leave(w, cx);
                s.cancel_nav_press(cx);
                s.end_split(true, cx);
                s.end_document_resize(true, cx);
                s.finish_sidebar(true, cx);
            }
        })
        .detach();
        #[cfg(target_family = "wasm")]
        self.load_preferences(cx);
        #[cfg(not(target_family = "wasm"))]
        let (send, receive) = async_channel::unbounded();
        #[cfg(not(target_family = "wasm"))]
        {
            self.ws_mut().recovery.startup = Some(send.clone());
            if let Err(e) = native::Native::start(send) {
                self.ws_mut().error = Some(e);
            }
            let weak = cx.weak_entity();
            w.on_window_should_close(cx, move |w, cx| {
                weak.update(cx, |s, cx| s.close_workspace(w, cx))
                    .unwrap_or(true)
            });
        }
        #[cfg(target_family = "wasm")]
        {
            self.setup_bridge(w, cx);
            self.browser_files(w, cx);
            self.viewer_events(w, cx);
        }
        #[cfg(not(target_family = "wasm"))]
        cx.spawn_in(w, async move |view, app| {
            while let Ok(event) = receive.recv().await {
                if view
                    .update_in(app, |s, w, cx| s.signal(event, w, cx))
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }
    fn signal(&mut self, signal: Signal, w: &mut Window, cx: &mut Context<Self>) {
        // The final save completed before this point. Late cancellation and
        // disconnection notices cannot enqueue another write to a stopped host.
        #[cfg(not(target_family = "wasm"))]
        if self.ws().sync.closed && !matches!(signal, Signal::Closed) {
            return;
        }
        match signal {
            #[cfg(not(target_family = "wasm"))]
            Signal::Opened(result) => match result {
                Ok(opened) => {
                    let Opened {
                        store,
                        drafts,
                        native,
                        environment_id,
                        follow,
                        warning,
                    } = *opened;
                    let ws = self.ws_mut();
                    ws.recovery.startup = None;
                    ws.native = Some(native);
                    ws.store = store;
                    ws.assign_colors();
                    ws.drafts = drafts;
                    ws.environment = environment_id;
                    ws.warning = warning;
                    ws.ready = true;
                    self.attach_window(w, cx);
                    self.install_prose(w, cx);
                    self.start_viewers(w, cx);
                    self.load_preferences(cx);
                    self.setup_bridge(w, cx);
                    self.start_usage(w, cx);
                    self.start_reports(w, cx);
                    self.start_screens(w, cx);
                    self.resume_selection(w, cx);
                    self.start_alerts(w, cx);
                    self.restore_work(w, cx);
                    self.restore_limits(w, cx);
                    self.start_capacity(w, cx);
                    for id in follow {
                        self.dispatch(id, None, w, cx);
                    }
                    self.flush(w, cx);
                    self.after_save(
                        w,
                        cx,
                        Box::new(|s, r, w, cx| {
                            if r.is_ok() {
                                s.refresh_accounts(w, cx);
                            }
                        }),
                    );
                }
                Err(e) => self.ws_mut().error = Some(e),
            },
            #[cfg(not(target_family = "wasm"))]
            Signal::Platform(event) => self.window_event(event, w, cx),
            Signal::Result(ticket, result) => {
                if let Some(callback) = self.ws_mut().calls.remove(&ticket) {
                    callback(self, result, w, cx);
                }
            }
            Signal::App(name, data) => self.host_event(&name, data, w, cx),
            Signal::Run(id, event) => match event {
                Ok(event) => self.apply_event(&id, event, w, cx),
                Err(e) => self.warn(format!("Unreadable reply event. {e}"), cx),
            },
            #[cfg(not(target_family = "wasm"))]
            Signal::Estimate(id, estimate) => {
                let ws = self.ws_mut();
                if ws.handoffs.estimate(&id, estimate) {
                    return;
                }
                if let Some(chat_id) = ws.store.owner(&id).map(str::to_owned)
                    && let Some(chat) = ws.store.edit(&chat_id)
                    && let Some(m) = chat
                        .messages
                        .iter_mut()
                        .rev()
                        .find(|m| m.run_id.as_ref() == Some(&id))
                {
                    Arc::make_mut(m)
                        .extra
                        .insert("promptTokensEstimate".into(), json!(estimate));
                }
            }
            Signal::Finished(id, result) => self.finished(&id, result, w, cx),
            Signal::Saved(revision, result) => self.saved(revision, result, w, cx),
            Signal::DraftsSaved(rev, result) => {
                #[cfg(not(target_family = "wasm"))]
                {
                    if self.ws().sync.drafting != Some(rev) {
                        return;
                    }
                    self.ws_mut().recovery.draft_done();
                }
                #[cfg(not(target_family = "wasm"))]
                if result.is_ok()
                    && let Err(e) = self
                        .ws_mut()
                        .saved_drafts(!w.is_window_active() || !w.is_visible())
                {
                    self.warn(e, cx);
                }
                let state = &mut self.ws_mut().sync;
                state.drafting = None;
                match result {
                    Ok(()) => {
                        state.drafted = rev;
                        state.draft_fault = None;
                    }
                    Err(e) => {
                        state.draft_fault = Some(e);
                        self.ws_mut().close_failed();
                    }
                }
                self.flush(w, cx);
                self.ws_mut().settle_work(cx);
            }
            Signal::Full(id, result) => {
                if !self.ws_mut().loading.remove(&id) {
                    return;
                }
                let hydrated = result.and_then(|chat| self.ws_mut().restore_recorded(&id, *chat));
                self.flow_loaded(&id, &hydrated, w, cx);
                self.time_ready(&id, hydrated.is_ok(), w, cx);
                self.work_loaded(&id, hydrated.is_ok(), w, cx);
                self.ws().work.history.update(cx, |h, _| h.invalidate(&id));
                if hydrated.is_ok() {
                    self.reconcile_queues(w, cx);
                    self.ws_mut().track_limit(&id);
                    self.check_limits(w, cx);
                }
                self.finish_pending_submit(&id, hydrated.is_ok(), w, cx);
                match hydrated {
                    Err(e) => self.warn(e, cx),
                    Ok(()) => {
                        if self.ws().active == id {
                            self.refresh_rows(false);
                        }
                        self.ws_mut().settle_work(cx);
                    }
                }
            }
            #[cfg(not(target_family = "wasm"))]
            Signal::Closed => {
                self.ws_mut().sync.closed = true;
                if self.release_window(w, cx) {
                    w.remove_window();
                }
            }
            #[cfg(not(target_family = "wasm"))]
            Signal::Disconnected => {
                self.clear_transfers();
                self.host_lost(w, cx)
            }
            #[cfg(not(target_family = "wasm"))]
            Signal::Transfer(event) => self.transfer_notice(*event, w, cx),
            #[cfg(not(target_family = "wasm"))]
            Signal::Reconnected(result) => self.host_restored(result, w, cx),
            #[cfg(not(target_family = "wasm"))]
            Signal::Answered => self.ws_mut().recovery.answered(),
        }
        cx.notify();
    }
}
