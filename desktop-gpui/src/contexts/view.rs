//! GPUI modal adapter. The shell supplies the active selection and forwards
//! typed requests to the workspace's normal native/remote command dispatcher.
use super::{
    Badge, Entry, Kind, Selection, SharedContext, Snapshot, Status, Tab, Warning,
    actions::{Mcp, Plugin, Server, Stage, lines},
    badge,
    session::{Effect, Request, Session},
    warnings::format_bytes,
};
use crate::{
    Instant,
    appearance::*,
    controls::{ButtonKind, Choice, Picked, Picker, command, glyph_button, text_button},
};
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};
use studio_domain::{Provider, millis, new_id};
use studio_usage::{DateLabels, DateStyle, compact_tokens};

mod dialog;
mod fields;
mod inspection;
mod management;
mod plugins;
mod probe;
mod ui;
use fields::{Editors, Field};
use ui::{card, error, muted, strip};

/// Do not log these events. OAuth addresses and callback inputs exist only
/// while in transit to and from the selected host.
#[derive(Clone)]
pub enum Event {
    Request {
        id: u64,
        method: &'static str,
        args: Value,
        connection_id: Option<String>,
    },
    Closed,
    UseSkill(String),
    OpenUrl(String),
    SourcesChanged,
    Dismissed(Value),
    ApplyShared(SharedContext),
}

struct SharedDialog {
    state: SharedContext,
    pickers: Vec<Entity<Picker>>,
    saving: bool,
    error: String,
}

#[derive(Default)]
struct EditorState {
    confirming: String,
    evaluate: String,
    trusted: bool,
    sources: bool,
    live: bool,
}

pub struct Contexts {
    state: Session,
    shared: Option<SharedDialog>,
    editors: Editors,
    edit: EditorState,
    custom: bool,
    previous: Option<FocusHandle>,
    focus: FocusHandle,
    close_button: FocusHandle,
    end: FocusHandle,
    tabs: [FocusHandle; 7],
    scroll: ScrollHandle,
    opened: Instant,
    mark: Option<Rc<dyn Fn(String) -> AnyElement>>,
    copied: Option<CopyTarget>,
    copy_id: u64,
    copy_error: String,
    dates: DateLabels,
    note_height: f32,
    query: String,
}
impl EventEmitter<Event> for Contexts {}

#[derive(Clone, PartialEq, Eq)]
enum CopyTarget {
    Path(usize),
    Block(usize),
    Authorization,
}

impl Contexts {
    pub fn new(_w: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            state: Session::default(),
            shared: None,
            editors: Editors::default(),
            edit: EditorState::default(),
            custom: false,
            previous: None,
            focus: cx.focus_handle(),
            close_button: cx.focus_handle(),
            end: cx.focus_handle(),
            tabs: Tab::ALL.map(|_| cx.focus_handle()),
            scroll: ScrollHandle::new(),
            opened: Instant::now(),
            mark: None,
            copied: None,
            copy_id: 0,
            copy_error: String::new(),
            dates: DateLabels::default(),
            note_height: 0.,
            query: String::new(),
        }
    }
    pub fn open(&self) -> bool {
        self.state.visible || self.shared.is_some()
    }
    pub fn tab(&self) -> Option<Tab> {
        self.state.visible.then_some(self.state.tab)
    }
    pub fn warnings(&self) -> &[Warning] {
        &self.state.warnings
    }
    pub fn badge(&self) -> Option<Badge> {
        badge(self.warnings())
    }
    pub(crate) fn selection(&self) -> &Selection {
        &self.state.selection
    }
    pub fn peek(&self) -> Option<&Arc<Snapshot>> {
        self.state.peek()
    }
    pub fn loading(&self) -> bool {
        self.state.busy()
    }
    pub fn error(&self) -> &str {
        &self.state.error
    }
    pub fn dismissals(&mut self, stored: Value, cx: &mut Context<Self>) {
        self.state.dismissals(stored);
        cx.notify()
    }
    /// Open or refresh slash/mention sources without opening a modal.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state.refresh(millis());
        self.requests(cx);
        cx.notify();
    }
    fn requests(&mut self, cx: &mut Context<Self>) {
        for e in std::mem::take(&mut self.state.effects) {
            match e {
                Effect::Send(Request {
                    id,
                    method,
                    args,
                    connection_id,
                }) => cx.emit(Event::Request {
                    id,
                    method,
                    args,
                    connection_id,
                }),
                Effect::SourcesChanged => cx.emit(Event::SourcesChanged),
                Effect::Dismissed(value) => cx.emit(Event::Dismissed(value)),
                Effect::Poll { token, ms } => {
                    let timer = cx.background_executor().timer(Duration::from_millis(ms));
                    cx.spawn(async move |weak, cx| {
                        timer.await;
                        let _ = weak.update(cx, |s, cx| {
                            if s.state.poll(token) {
                                s.requests(cx);
                                cx.notify()
                            }
                        });
                    })
                    .detach();
                }
                Effect::PluginFields | Effect::ClearInstall | Effect::ForgetCallback => {
                    unreachable!("edit effects are applied before dispatch")
                }
            }
        }
    }
    fn flush(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let effects = std::mem::take(&mut self.state.effects);
        for e in effects {
            match e {
                Effect::PluginFields => {
                    if let Some(info) = &self.state.plugins.result {
                        self.editors.replace(
                            Field::Directories,
                            info.plugin_dirs.join("\n"),
                            w,
                            cx,
                        );
                        self.editors
                            .replace(Field::Urls, info.plugin_urls.join("\n"), w, cx);
                        self.editors
                            .replace(Field::Roots, info.skill_roots.join("\n"), w, cx);
                    }
                }
                Effect::ClearInstall => {
                    self.edit.confirming.clear();
                    self.edit.trusted = false;
                    self.edit.evaluate.clear();
                    self.editors.replace(Field::Install, String::new(), w, cx);
                }
                Effect::ForgetCallback => {
                    self.editors.replace(Field::Callback, String::new(), w, cx);
                    if matches!(self.copied, Some(CopyTarget::Authorization)) {
                        self.clear_copy()
                    }
                }
                _ => self.state.effects.push(e),
            }
        }
        self.requests(cx);
        cx.notify();
    }
    fn start(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.open() {
            self.previous = w.focused(cx);
        }
        self.opened = Instant::now();
        self.note_height = 0.;
        self.close_button.focus(w, cx)
    }
    pub fn show(&mut self, selection: Selection, w: &mut Window, cx: &mut Context<Self>) {
        self.start(w, cx);
        self.shared = None;
        if self.state.set(selection, true, millis()) {
            self.custom = false;
            self.reset_fields(w, cx);
        }
        self.flush(w, cx)
    }
    /// Call on selection, displayed name, running or context-window changes.
    /// Repeating the same selection issues no request and schedules no draw.
    pub fn select(&mut self, selection: Selection, w: &mut Window, cx: &mut Context<Self>) {
        if self.state.selection == selection {
            return;
        }
        if self.state.set(selection, false, millis()) && self.state.visible {
            self.custom = false;
            self.reset_fields(w, cx);
            self.close_button.focus(w, cx);
        }
        self.flush(w, cx)
    }
    pub fn invalidate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.state.invalidate(millis());
        self.flush(w, cx)
    }
    /// In addition to source metadata, drop private fields tied to a
    /// connection's previous sharing configuration.
    pub fn sharing_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.state.visible {
            self.state.close();
            self.state.invalidate(millis());
            self.state.set(self.state.selection.clone(), true, millis());
            self.reset_fields(w, cx);
            self.close_button.focus(w, cx);
        } else {
            self.state.invalidate(millis());
        }
        self.flush(w, cx)
    }
    pub fn accept(
        &mut self,
        id: u64,
        response: Result<Value, String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.state.source_key();
        let reading_prompt = self.state.native.busy;
        if self.state.accept(id, response, millis()) {
            if reading_prompt && !self.state.native.busy {
                base::TextSelection::clear(w, cx);
                self.clear_copy();
            } else if previous != self.state.source_key()
                && matches!(self.copied, Some(CopyTarget::Path(_)))
            {
                self.clear_copy()
            }
            self.flush(w, cx)
        }
    }
    pub fn failure(&mut self, reason: String, cx: &mut Context<Self>) {
        self.copy_error = reason;
        cx.notify();
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.open() {
            return;
        }
        self.shared = None;
        self.state.close();
        self.reset_fields(w, cx);
        self.custom = false;
        if let Some(previous) = self.previous.take() {
            previous.focus(w, cx)
        }
        self.flush(w, cx);
        cx.emit(Event::Closed);
    }
    fn clear_copy(&mut self) {
        self.copy_id = self.copy_id.wrapping_add(1);
        self.copied = None;
        self.copy_error.clear();
    }
    fn reset_fields(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        base::TextSelection::clear(w, cx);
        self.clear_copy();
        self.scroll = ScrollHandle::new();
        self.edit = EditorState::default();
        self.editors = Editors::for_tab(self.tab(), self.state.selection.settings.provider, w, cx);
        self.query.clear();
    }
    fn switch(&mut self, tab: Tab, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab() == Some(tab) || !self.state.visible {
            return;
        }
        self.state.goto(tab);
        self.reset_fields(w, cx);
        self.tabs[tab as usize].focus(w, cx);
        self.flush(w, cx)
    }
    fn use_skill(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.tab() != Some(Tab::Skills) {
            return;
        }
        if let Some(text) = self
            .peek()
            .and_then(|s| s.entries.get(index))
            .and_then(|e| e.use_skill(self.state.selection.settings.provider))
        {
            self.close(w, cx);
            cx.emit(Event::UseSkill(text))
        }
    }
    pub fn show_shared(&mut self, state: SharedContext, w: &mut Window, cx: &mut Context<Self>) {
        self.start(w, cx);
        self.state.close();
        self.reset_fields(w, cx);
        let mut pickers = vec![];
        for row in state.rows() {
            let options = row
                .options
                .iter()
                .map(|(id, name)| Choice::new(id.clone(), name.clone()))
                .collect::<Vec<_>>();
            let picker = cx.new(|cx| {
                let mut p = Picker::new("Shared context source", w, cx)
                    .field(true)
                    .searchable(options.len() > 7)
                    .fallback_to_first(false)
                    .placeholder("Unavailable account");
                p.set_options(options, row.selected(), cx);
                p
            });
            let key = row.connection_id.clone();
            let i = pickers.len();
            cx.subscribe_in(&picker, w, move |s, p, ev: &Picked, _, cx| {
                if let Some(shared) = &mut s.shared
                    && shared.pickers.get(i) == Some(p)
                    && !shared.saving
                {
                    shared.error = shared.state.set(&key, &ev.id).err().unwrap_or_default();
                    cx.notify();
                }
            })
            .detach();
            pickers.push(picker)
        }
        self.shared = Some(SharedDialog {
            state,
            pickers,
            saving: false,
            error: String::new(),
        });
        self.flush(w, cx)
    }
    fn save_shared(&mut self, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.shared
            && !dialog.saving
        {
            dialog.saving = true;
            dialog.error.clear();
            for picker in &dialog.pickers {
                picker.update(cx, |p, cx| p.set_disabled(true, cx));
            }
            cx.emit(Event::ApplyShared(dialog.state.clone()));
            cx.notify()
        }
    }
    pub fn saving_shared(&self, candidate: &SharedContext) -> bool {
        self.shared
            .as_ref()
            .is_some_and(|s| s.saving && &s.state == candidate)
    }
    pub fn shared_saved(
        &mut self,
        result: Result<(), String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &mut self.shared else {
            return;
        };
        if !dialog.saving {
            return;
        }
        if let Err(error) = result {
            dialog.saving = false;
            dialog.error = error;
            for picker in &dialog.pickers {
                picker.update(cx, |p, cx| p.set_disabled(false, cx));
            }
            cx.notify()
        } else {
            self.close(w, cx);
            self.sharing_changed(w, cx);
        }
    }
}
