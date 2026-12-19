//! Shared GPUI workflow editor, run browser and chat bindings.
mod binding;
mod cards;
mod catalog;
mod editor;
mod history;
mod labels;
use studio_workflow::layout;
mod registry;
mod routes;
mod surface;
mod ui;
pub use binding::{Binding, Kind};
pub use catalog::{Account, Catalog, ChatInfo, Machine};
pub use registry::ChatRole;
mod dialog;
mod fields;
mod inspector;
mod navigation;
mod page;
mod playback;
mod probe;
mod sidebar;
mod updates;
pub use navigation::{conversion, driver_button, welcome};
pub use sidebar::{Sidebar, elapsed, run_mark, sidebar};

use crate::{
    appearance::*,
    controls::{self, ButtonKind, Choice, Picked, Picker, command, glyph_button, text_button},
    device_prefs::Store,
    interview::{self, Interview},
};
use cards::{Destination, Graph};
use catalog::Preferences;
use dialog::Dialog;
use editor::Draft;
use fields::{Edit, Fields};
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use playback::Playback;
use registry::{Registry, dynamic};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};
use studio_domain::{Chat, Location, Settings, millis, new_id};
use studio_workflow::{
    GraphIssue, OpenDoc, RunDriverChoice, WorkflowAction, WorkflowDefinition, WorkflowNode,
    WorkflowRun, WorkflowSummary, WorkflowUpdate,
};
use surface::Surface;
use ui::{Item, Menu, checkbox, glyph, inert};

/// The workspace remains the authority for chat mutations, service sessions
/// and run ownership. A view can never launch an agent directly.
#[derive(Clone)]
pub enum Event {
    Action(WorkflowAction),
    Show {
        document_id: String,
        run_id: Option<String>,
        conversation_id: Option<String>,
        open_chat: bool,
    },
    NewChat {
        settings: Settings,
        workflow: Value,
    },
    DraftChanged(Value),
    Convert {
        kind: Kind,
        chat: Arc<Chat>,
    },
    Bound(Binding),
    BindFailed {
        document_id: String,
        message: String,
    },
    OpenChat(String),
    NeedChat(String),
    NeedScreens(String),
    DeleteChats(Vec<String>),
    Interview {
        form: WeakEntity<Interview>,
        response: interview::Response,
    },
    Flash(String),
    Copied(bool),
    Closed,
}
enum Pending {
    Save,
    Bind(Binding),
    Start,
    Preset,
    Remove(Vec<String>),
    Command,
    Decision(String),
    Note,
    Answer(WeakEntity<Interview>, interview::Ticket),
}
#[derive(Default, PartialEq, Eq, Clone)]
enum Pane {
    #[default]
    Closed,
    Definition,
    Step(String),
    History(Option<String>),
}
impl Pane {
    fn selected(&self) -> Option<&str> {
        match self {
            Self::Step(id) | Self::History(Some(id)) => Some(id),
            _ => None,
        }
    }
}
#[derive(Default)]
struct Page {
    visible: bool,
    root: String,
    id: String,
    scratch: Option<Kind>,
    chat: Option<String>,
    chat_open: bool,
    driver: Option<RunDriverChoice>,
    account: Option<String>,
    pane: Pane,
}
struct PageSize {
    width: f32,
    side: Option<f32>,
    touched: bool,
    grip: FocusHandle,
    drag: Option<PanelDrag>,
}
#[derive(Clone, Copy)]
struct PanelDrag {
    origin: Point<Pixels>,
    touch: bool,
    width: f32,
    previous: Option<f32>,
}
impl PageSize {
    fn cancel(&mut self) -> bool {
        if let Some(drag) = self.drag.take() {
            self.side = drag.previous;
            return true;
        }
        false
    }
}
#[derive(Clone, Copy, Default)]
struct RunPicker {
    count: usize,
    active: bool,
    motion: bool,
}
pub struct Workflows {
    marks: probe::Marks,
    prefs: Preferences,
    remembered: bool,
    catalog: Arc<Catalog>,
    registry: Arc<Registry>,
    sidebar: Entity<Sidebar>,
    surface: Entity<Surface>,
    conversion: Entity<navigation::Convert>,
    page: Page,
    size: PageSize,
    drafts: HashMap<String, Draft>,
    saves: HashMap<String, Task<()>>,
    pending: HashMap<String, VecDeque<Pending>>,
    waiting_assistant: HashMap<String, Binding>,
    data: Option<Arc<playback::Data>>,
    playback: Playback,
    chats: HashMap<String, Arc<Chat>>,
    needed: HashSet<String>,
    legacy: HashMap<String, bool>,
    watches: Vec<String>,
    decoding: HashMap<String, Task<()>>,
    opened: HashMap<String, Arc<OpenDoc>>,
    revisions: HashMap<String, (u64, u64)>,
    issues: Vec<GraphIssue>,
    modal: Option<Dialog>,
    modal_busy: Option<String>,
    modal_focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    modal_scroll: ScrollHandle,
    fields: Fields,
    modal_fields: Fields,
    scroll: ScrollHandle,
    list: Entity<Picker>,
    run_picker: std::rc::Rc<std::cell::Cell<RunPicker>>,
    welcome_focus: [FocusHandle; 2],
    error: String,
    service_error: String,
    run_after_save: Option<String>,
}
impl EventEmitter<Event> for Workflows {}
impl Workflows {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let sidebar = cx.new(|cx| Sidebar::new(w, cx));
        let surface = cx.new(Surface::new);
        let conversion = cx.new(navigation::Convert::new);
        let run_picker = std::rc::Rc::new(std::cell::Cell::new(RunPicker::default()));
        let face = run_picker.clone();
        let mark = run_picker.clone();
        let list = cx.new(|cx| {
            Picker::new("Runs", w, cx)
                .width(320.)
                .align_end(true)
                .placeholder("Runs")
                .fallback_to_first(false)
                .heading("Search runs")
                .searchable(true)
                .render_leading(move |choice| {
                    let p = palette();
                    let glyph = choice.icon.unwrap_or("circle-stop");
                    let tint = match glyph {
                        "circle-play" => {
                            return spinning(mark.get().motion, p.accent_text).into_any_element();
                        }
                        "message-circle-question-mark" | "circle-pause" => p.orange,
                        "circle-check" => p.green,
                        "circle-x" => p.alert,
                        _ => p.muted,
                    };
                    icon(glyph, 15., tint).into_any_element()
                })
                .render_trigger(move |selected, open| {
                    let p = palette();
                    let state = face.get();
                    let caption = selected
                        .map_or_else(|| format!("Runs · {}", state.count), |c| c.name.to_string());
                    row()
                        .gap(zoom_px(6.))
                        .max_w(ui_px(184.))
                        .min_w_0()
                        .map(|d| {
                            if state.active {
                                d.child(spinning(state.motion, p.accent_text).size(control_px(15.)))
                            } else {
                                d.child(icon("rotate-ccw-clock", 15., p.sub))
                            }
                        })
                        .child(label(caption, 13., p.txt).min_w_0().truncate())
                        .child(icon(
                            if open { "chevron-up" } else { "chevron-down" },
                            13.,
                            p.muted,
                        ))
                        .into_any_element()
                })
        });
        cx.subscribe_in(&sidebar, w, |s, _, selected: &sidebar::Selected, w, cx| {
            s.open(&selected.0, w, cx)
        })
        .detach();
        cx.subscribe_in(&surface, w, |s, _, action: &surface::Action, w, cx| {
            s.canvas_action(action.clone(), w, cx)
        })
        .detach();
        cx.subscribe_in(
            &conversion,
            w,
            |_, _, choice: &navigation::ConvertTo, _, cx| {
                cx.emit(Event::Convert {
                    kind: choice.kind,
                    chat: choice.chat.clone(),
                })
            },
        )
        .detach();
        cx.subscribe(&list, |s, _, _: &controls::Opened, cx| {
            // Refresh elapsed times on demand, even after a long period
            // with no change to the run or the workspace index.
            s.update_runs(cx);
        })
        .detach();
        cx.subscribe_in(&list, w, |s, _, event: &Picked, w, cx| {
            s.navigate(&event.id, true, w, cx);
            s.show(cx)
        })
        .detach();
        let store = Store::device();
        let prefs = store.read("workflow-agent");
        let width = store.read("workflow-side-width");
        cx.spawn(async move |weak, cx| {
            let prefs = prefs.await;
            let width = width.await;
            let _ = weak.update(cx, |s, cx| {
                if !s.remembered
                    && let Ok(Some(value)) = prefs
                    && value.is_object()
                {
                    s.prefs = Preferences(value);
                }
                if !s.size.touched
                    && s.size.drag.is_none()
                    && let Ok(Some(value)) = width
                {
                    s.size.side = value
                        .as_f64()
                        .filter(|n| n.is_finite() && *n >= 300.)
                        .map(|n| n as f32);
                }
                cx.notify();
            });
        })
        .detach();
        Self {
            marks: probe::Marks::default(),
            prefs: Preferences::default(),
            remembered: false,
            catalog: Arc::default(),
            registry: Arc::default(),
            sidebar,
            surface,
            conversion,
            page: Page::default(),
            size: PageSize {
                width: 0.,
                side: None,
                touched: false,
                grip: cx.focus_handle(),
                drag: None,
            },
            drafts: HashMap::new(),
            saves: HashMap::new(),
            pending: HashMap::new(),
            waiting_assistant: HashMap::new(),
            data: None,
            playback: Playback::default(),
            chats: HashMap::new(),
            needed: HashSet::new(),
            legacy: HashMap::new(),
            watches: Vec::new(),
            decoding: HashMap::new(),
            opened: HashMap::new(),
            revisions: HashMap::new(),
            issues: Vec::new(),
            modal: None,
            modal_busy: None,
            modal_focus: cx.focus_handle(),
            return_focus: None,
            modal_scroll: ScrollHandle::new(),
            fields: Fields::default(),
            modal_fields: Fields::default(),
            scroll: ScrollHandle::new(),
            list,
            run_picker,
            welcome_focus: [cx.focus_handle(), cx.focus_handle()],
            error: String::new(),
            service_error: String::new(),
            run_after_save: None,
        }
    }
    pub fn badge(&self) -> (usize, bool) {
        (self.registry.active.len(), self.registry.waiting)
    }
    pub fn active_runs(&self) -> impl Iterator<Item = &WorkflowSummary> {
        self.registry.active_runs()
    }
    pub fn hidden_chats(&self) -> impl Iterator<Item = &str> {
        self.registry
            .roles
            .iter()
            .filter(|(_, role)| role.owned || role.isolated)
            .map(|(id, _)| id.as_str())
    }
    pub fn chat_role(&self, id: &str) -> Option<&ChatRole> {
        self.registry.roles.get(id)
    }
    pub fn summary(&self, id: &str) -> Option<&WorkflowSummary> {
        self.registry.index.summaries.get(id)
    }
    pub fn current(&self) -> Option<&WorkflowSummary> {
        self.summary(&self.page.id)
    }
    pub fn page_title<'a>(&'a self, active: Option<&'a Chat>) -> &'a str {
        if self.chat_open()
            && let Some(chat) = active
            && self.page.chat.as_ref() == Some(&chat.id)
            && self.chat_role(&chat.id).is_some_and(|r| r.read_only)
        {
            return &chat.title;
        }
        if let Some(summary) = self.current() {
            return &summary.title;
        }
        if !self.page.root.is_empty() {
            return "Workflow";
        }
        match self.page.scratch {
            Some(Kind::Dynamic) => "New dynamic workflow",
            _ => "New workflow",
        }
    }
    pub fn document_id(&self) -> Option<&str> {
        (!self.page.root.is_empty()).then_some(&self.page.root)
    }
    pub fn run_id(&self) -> Option<&str> {
        self.current()
            .filter(|s| s.kind == "run")
            .map(|s| s.id.as_str())
    }
    pub fn chat_open(&self) -> bool {
        self.page.chat_open
    }
    pub fn is_draft(&self) -> bool {
        self.page.scratch.is_some() && self.page.root.is_empty()
    }
    pub fn is_visible(&self) -> bool {
        self.page.visible
    }
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || self.drafts.values().any(|d| d.dirty)
    }
    pub fn save_error(&self) -> Option<&str> {
        self.drafts
            .values()
            .filter(|d| d.dirty && !d.saving())
            .find_map(|d| d.error.as_deref())
    }
    pub fn available(&self) -> bool {
        self.registry.index.mode != "unavailable"
    }
    pub fn query(&self, cx: &App) -> SharedString {
        self.sidebar.read(cx).query(cx)
    }
    pub fn focus_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.sidebar.update(cx, |v, cx| v.focus(w, cx));
    }
    pub fn preferred_kind(&self) -> Kind {
        Kind::of(self.prefs.mode())
    }
    pub fn preferred_settings(&self) -> Settings {
        self.prefs.settings(&self.catalog)
    }
    pub fn set_catalog(&mut self, catalog: Arc<Catalog>, cx: &mut Context<Self>) {
        if Arc::ptr_eq(&self.catalog, &catalog) {
            return;
        }
        self.catalog = catalog;
        if self.page.visible {
            self.redraw(false, cx);
        }
        self.update_runs(cx);
        cx.notify()
    }
    pub fn set_folders(&mut self, recent: &[Location], cx: &mut Context<Self>) {
        Arc::make_mut(&mut self.catalog).set_folders(recent);
        if self.page.visible && matches!(self.page.pane, Pane::Step(_)) {
            cx.notify();
        }
    }
    pub fn set_screen_choices(
        &mut self,
        screens: std::collections::BTreeMap<String, Vec<(String, String)>>,
        cx: &mut Context<Self>,
    ) {
        if self.catalog.screens != screens {
            Arc::make_mut(&mut self.catalog).screens = screens;
            if self.page.visible && matches!(self.page.pane, Pane::Step(_)) {
                cx.notify();
            }
        }
    }
    fn need_screens(&self, cx: &mut Context<Self>) {
        if let Pane::Step(key) = &self.page.pane
            && let Some(node) = self.drafts.get(&self.page.id).and_then(|d| d.node(key))
            && matches!(node.kind.as_str(), "screenData" | "screenAction")
            && let Some(env) = node.config["environmentId"]
                .as_str()
                .filter(|id| !id.is_empty())
        {
            cx.emit(Event::NeedScreens(env.to_owned()));
        }
    }
    pub fn set_chat(&mut self, chat: Arc<Chat>, hidden: bool, cx: &mut Context<Self>) {
        if !self.page.visible {
            return;
        }
        let id = &chat.id;
        let relevant = self.needed.remove(id)
            || self.chats.contains_key(id)
            || self.page.chat.as_ref() == Some(id)
            || self
                .data
                .as_ref()
                .is_some_and(|d| d.run.agents.iter().any(|a| a.conversation_id == *id));
        if !relevant {
            return;
        }
        if self
            .chats
            .get(id)
            .is_some_and(|previous| Arc::ptr_eq(previous, &chat))
            && self
                .catalog
                .chats
                .get(id)
                .is_some_and(|c| c.hidden == hidden)
        {
            return;
        }
        self.playback.unavailable.remove(id);
        let status = ChatInfo::of(&chat, hidden);
        let streaming = chat.running().is_some()
            && self.data.as_ref().is_some_and(|data| data.run.active())
            && self.chats.contains_key(id)
            && !status.asking
            && self
                .catalog
                .chats
                .get(id)
                .is_some_and(|previous| !previous.asking);
        Arc::make_mut(&mut self.catalog)
            .chats
            .insert(id.clone(), status);
        self.chats.insert(id.clone(), chat);
        // Coalesce a worker's streamed text to the graph's one-second clock.
        // Questions, forms, completion and the first snapshot remain immediate.
        if streaming {
            self.playback.redraw_pending = true;
            return;
        }
        self.playback.sync = true;
        self.playback.scroll.remeasure();
        self.redraw(false, cx);
        cx.notify();
    }
    pub fn chat_unavailable(&mut self, id: &str, cx: &mut Context<Self>) {
        self.needed.remove(id);
        self.playback.unavailable.insert(id.to_owned());
        cx.notify()
    }
    fn need_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.chats.contains_key(id)
            && !self.playback.unavailable.contains(id)
            && self.needed.insert(id.to_owned())
        {
            cx.emit(Event::NeedChat(id.into()));
        }
    }
    fn preference(&self, key: &str, value: Value, cx: &mut Context<Self>) {
        let answer = Store::device().write(key, value);
        cx.spawn(async move |weak, cx| {
            if let Err(error) = answer.await {
                let _ = weak.update(cx, |_, cx| cx.emit(Event::Flash(error)));
            }
        })
        .detach();
    }
    pub fn remember(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        if self.is_draft() {
            self.page.account = settings.connection_id.clone();
        }
        self.prefs.remember(
            settings.provider.id(),
            settings.connection_id.as_deref(),
            &settings.model,
            &settings.reasoning,
        );
        self.save_preferences(cx);
        if self.is_draft() {
            self.redraw(false, cx);
        }
    }
    fn save_preferences(&mut self, cx: &mut Context<Self>) {
        self.remembered = true;
        self.preference("workflow-agent", self.prefs.0.clone(), cx);
    }
    fn panel(&mut self, pane: Pane, cx: &mut Context<Self>) {
        if self.page.pane != pane {
            self.fields.dismiss(cx);
            self.fields = Fields::default();
            self.scroll = ScrollHandle::new();
            self.page.pane = pane;
            self.need_screens(cx);
            self.surface.update(cx, |s, cx| {
                s.highlight(self.page.pane.selected(), false, cx)
            });
            cx.notify()
        }
    }
}
