//! The Screens tree, actions and Jobs dialog. GPUI owns focus, placement and
//! timers. Only the workspace may route a request to a computer or open a page.
mod dialog;
mod drag;
mod editor;
mod menu;
mod output;
mod probe;
mod sidebar;
mod tree;

use crate::{
    appearance::*,
    controls::{self, ButtonKind, command, glyph_button, text_button},
};
use gpui_kit::{
    component::{
        Sizable as _, Size as ControlSize,
        input::{Input, InputEvent, InputState},
        tooltip::Tooltip,
    },
    prelude::FluentBuilder as _,
    *,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    time::Duration,
};
use studio_domain::millis;
use studio_screens::{
    Computer, Edit, Effect, Item, Job, Kind, Library as Controller, Row, Stream, Ticket,
};

use dialog::Dialog;
use editor::Editor;
use menu::Menu;
use tree::height;
use tree::{Key, Line};

pub enum LibraryEvent {
    /// The visible catalog changed, including shelves fetched on behalf of
    /// workflow steps while the Screens drawer is closed.
    Catalog,
    Request {
        ticket: Ticket,
        environment: String,
        request: Value,
    },
    Open {
        computer: String,
        environment: String,
        id: String,
        detail: Value,
        values: Value,
    },
    Deleted {
        computer: String,
        screen: String,
    },
    OpenChat(String),
    Close,
    Flash(String),
    Copied(bool),
    /// The shell must hide embedded browser content behind deferred overlays.
    Overlay(bool),
    /// Device-only group keys. Other sidebar folds belong to the workspace.
    Folded(Vec<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Shelf,
    Change,
    Open,
    Jobs,
}

pub struct Library {
    model: Controller,
    roster: Vec<Computer>,
    visible: bool,
    suspended: bool,
    compact: bool,
    embedded: bool,
    layer: bool,
    after_list: Option<(String, String, bool)>,
    current: Option<(String, String)>,
    pending: HashMap<Ticket, Purpose>,
    opening: Option<(String, String)>,
    waketime: Option<u64>,
    wake: Option<Task<()>>,
    query: Entity<InputState>,
    name: Entity<InputState>,
    search: SharedString,
    tree: Vec<Line>,
    scroll: UniformListScrollHandle,
    rows: HashMap<Key, FocusHandle>,
    focus_next: Option<Key>,
    focus_name: bool,
    editor: Option<Editor>,
    menu: Option<Menu>,
    drag: Option<drag::Filing>,
    consume_click: bool,
    edge: Option<Task<()>>,
    modal: Option<Dialog>,
    back: Option<FocusHandle>,
    modal_focus: FocusHandle,
    overlay: bool,
    job_scroll: ListState,
    output: output::View,
    clock: Option<Task<()>>,
    marks: probe::Marks,
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("Search screens"));
        Self::with_query(query, w, cx)
    }

    fn observe_query(query: &Entity<InputState>, w: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(query, w, |s, q, e: &InputEvent, _, cx| {
            // Navigation uses one editor across all three tabs. Do not process
            // another tab's Enter, an event from an earlier Reload or update
            // a hidden screen index on each keystroke.
            if s.query.entity_id() != q.entity_id() || (s.embedded && !s.visible) {
                return;
            }
            match e {
                InputEvent::Change => s.filtered(q.read(cx).value(), cx),
                InputEvent::PressEnter { .. } if !q.read(cx).is_composing() => {
                    if let Some(row) = s
                        .tree
                        .iter()
                        .filter_map(Line::row)
                        .find(|r| r.kind == Kind::Screen && r.online)
                        .cloned()
                    {
                        s.open(&row.computer, &row.id, cx);
                    }
                }
                _ => {}
            }
        })
        .detach();
    }

    pub(crate) fn with_query(
        query: Entity<InputState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::observe_query(&query, w, cx);
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("Group name"));
        cx.subscribe_in(&name, w, |s, input, e: &InputEvent, w, cx| match e {
            InputEvent::Blur => s.commit_name(true, w, cx),
            InputEvent::PressEnter { .. } if !input.read(cx).is_composing() => {
                s.commit_name(false, w, cx)
            }
            InputEvent::Change => {
                if let Some(editor) = s.editor.as_mut()
                    && !editor.busy
                    && editor.error.take().is_some()
                {
                    s.rebuild(cx);
                }
            }
            _ => {}
        })
        .detach();
        Self {
            model: Controller::default(),
            roster: vec![],
            visible: false,
            suspended: false,
            compact: false,
            embedded: false,
            layer: false,
            after_list: None,
            current: None,
            pending: HashMap::new(),
            opening: None,
            waketime: None,
            wake: None,
            query,
            name,
            search: SharedString::default(),
            tree: vec![],
            scroll: UniformListScrollHandle::new(),
            rows: HashMap::new(),
            focus_next: None,
            focus_name: false,
            editor: None,
            menu: None,
            drag: None,
            consume_click: false,
            edge: None,
            modal: None,
            back: None,
            modal_focus: cx.focus_handle(),
            overlay: false,
            job_scroll: ListState::new(0, ListAlignment::Top, px(160.)),
            output: output::View::default(),
            clock: None,
            marks: probe::Marks::default(),
        }
    }

    /// Pass the same entity to the sidebar or the main management page.
    pub fn set_compact(&mut self, compact: bool, cx: &mut Context<Self>) {
        if self.compact != compact {
            self.compact = compact;
            self.cancel_drag();
            self.menu = None;
            self.overlay_changed(cx);
            cx.notify();
        }
    }

    pub fn set_computers(&mut self, mut computers: Vec<Computer>, cx: &mut Context<Self>) {
        for host in &mut computers {
            host.places.sort();
        }
        computers.sort_by(|a, b| a.id.cmp(&b.id));
        if self.roster == computers {
            return;
        }
        let changed = computers
            .iter()
            .filter(|host| host.online && !self.roster.contains(host))
            .map(|host| host.id.clone())
            .collect::<Vec<_>>();
        if let Err(message) = self.model.set_computers(computers.clone()) {
            cx.emit(LibraryEvent::Flash(message));
            return;
        }
        self.roster = computers;
        cx.emit(LibraryEvent::Catalog);
        if self.visible && !self.suspended {
            for id in changed {
                self.model.refresh_one(&id);
            }
        }
        self.reconcile(cx);
        self.drain(true, cx);
    }

    pub fn set_current(&mut self, current: Option<(String, String)>, cx: &mut Context<Self>) {
        if self.current != current {
            self.after_list = None;
            self.current = current;
            cx.notify();
        }
    }

    pub fn set_folded(&mut self, keys: impl IntoIterator<Item = String>, cx: &mut Context<Self>) {
        self.model.set_folded(keys);
        self.rebuild(cx);
    }

    pub fn folded(&self) -> &HashSet<String> {
        self.model.folded()
    }
    /// Resolve a screen job's owner using the shelves already in memory.
    pub fn title_for(&self, id: &str) -> Option<&str> {
        self.model
            .shelves()
            .iter()
            .flat_map(|shelf| &shelf.screens)
            .find(|screen| screen.id == id)
            .map(|screen| screen.title.as_str())
    }

    /// Only public screen summaries for the environment that owns each
    /// screen. No document bodies, values or commands enter the inspector.
    pub fn workflow_choices(&self) -> std::collections::BTreeMap<String, Vec<(String, String)>> {
        let mut choices = std::collections::BTreeMap::new();
        for shelf in self.model.shelves() {
            for screen in &shelf.screens {
                if shelf.computer.owns(&screen.environment_id) {
                    choices
                        .entry(screen.environment_id.clone())
                        .or_insert_with(Vec::new)
                        .push((screen.id.clone(), screen.title.clone()));
                }
            }
        }
        choices
    }

    /// The picker can open before the first visit to Screens. Fetch just
    /// the owning computer, using the same ticket and roster validation.
    pub fn request_choices(&mut self, environment: &str, cx: &mut Context<Self>) {
        let Some(host) = self.roster.iter().find(|h| h.online && h.owns(environment)) else {
            return;
        };
        self.model.refresh_one(&host.id);
        self.drain(false, cx);
    }

    fn save_folds(&self, cx: &mut Context<Self>) {
        let mut keys = self.folded().iter().cloned().collect::<Vec<_>>();
        keys.sort_unstable();
        cx.emit(LibraryEvent::Folded(keys));
    }

    pub fn show(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        if self.visible {
            return;
        }
        self.visible = true;
        if self.embedded {
            self.filtered(self.query.read(cx).value(), cx);
        }
        self.model.suspend(self.suspended);
        self.refresh(cx);
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.visible = false;
        self.after_list = None;
        self.cancel_drag();
        self.menu = None;
        self.editor = None;
        self.focus_next = None;
        self.focus_name = false;
        self.back = None;
        self.modal = None;
        self.opening = None;
        self.model.cancel_open();
        self.model.close_jobs();
        self.model.suspend(true);
        self.pending
            .retain(|_, kind| matches!(kind, Purpose::Shelf | Purpose::Change));
        self.drain(true, cx);
    }

    pub fn suspend(&mut self, suspended: bool, cx: &mut Context<Self>) {
        if self.suspended == suspended {
            return;
        }
        self.suspended = suspended;
        self.model.suspend(suspended || !self.visible);
        if suspended {
            self.cancel_drag();
            self.menu = None;
        } else if self.visible {
            self.model.refresh();
        }
        self.drain(false, cx);
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.visible && !self.suspended {
            self.model.refresh();
        }
        self.drain(true, cx);
    }

    pub fn refresh_one(&mut self, computer: &str, cx: &mut Context<Self>) {
        if self.visible && !self.suspended {
            self.model.refresh_one(computer);
        }
        self.drain(true, cx);
    }

    pub fn focus(&self, w: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.focus(w, cx));
    }

    pub fn set_query(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        let shared = self.embedded;
        self.query.update(cx, |q, cx| {
            q.set_value(text.to_owned(), w, cx);
            // set_value deliberately suppresses Change. Keep the shared
            // chat filter in step with Clear and Escape from the screen list.
            if shared {
                cx.emit(InputEvent::Change);
            }
        });
        self.filtered(text.to_owned().into(), cx);
    }

    pub fn query(&self) -> SharedString {
        self.search.clone()
    }

    pub fn open(&mut self, computer: &str, screen: &str, cx: &mut Context<Self>) {
        if let Err(message) = self.model.open(computer, screen) {
            cx.emit(LibraryEvent::Flash(message));
            return;
        }
        self.pending.retain(|_, p| *p != Purpose::Open);
        self.opening = Some((computer.into(), screen.into()));
        self.drain(false, cx);
    }

    /// Complete calls on the UI thread after decoding each transport result.
    /// A closed dialog or replaced selection can no longer consume its reply.
    pub fn complete(
        &mut self,
        ticket: Ticket,
        answer: Result<Value, String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let purpose = self.pending.remove(&ticket);
        self.output.track_position(&mut self.model);
        if !self.model.complete(ticket, answer, millis()) {
            return false;
        }
        let refresh = matches!(purpose, Some(Purpose::Change | Purpose::Shelf));
        if matches!(purpose, Some(Purpose::Jobs)) {
            self.note_running();
        }
        if purpose == Some(Purpose::Open) {
            self.opening = None;
        }
        if purpose == Some(Purpose::Shelf) {
            self.reconcile(cx);
        }
        self.drain_after(refresh, purpose, cx);
        if refresh {
            cx.emit(LibraryEvent::Catalog);
        }
        true
    }

    fn drain(&mut self, rebuild: bool, cx: &mut Context<Self>) {
        self.drain_after(rebuild, None, cx);
    }

    fn drain_after(
        &mut self,
        mut rebuild: bool,
        finished: Option<Purpose>,
        cx: &mut Context<Self>,
    ) {
        for effect in self.model.effects() {
            match effect {
                Effect::Request {
                    ticket,
                    environment,
                    request,
                } => {
                    let purpose = match request["op"].as_str().unwrap_or_default() {
                        "list" => Purpose::Shelf,
                        "read" | "load" => Purpose::Open,
                        "jobs" | "output" | "stop" | "forget" | "start" => Purpose::Jobs,
                        _ => Purpose::Change,
                    };
                    if request["op"] == "load" {
                        self.opening = self
                            .roster
                            .iter()
                            .find(|h| h.owns(&environment))
                            .and_then(|h| Some((h.id.clone(), request["id"].as_str()?.to_owned())));
                    }
                    if request["op"] == "moveScreen"
                        && self.editor.as_ref().is_some_and(|e| {
                            e.busy
                                && self
                                    .model
                                    .shelf(&e.computer)
                                    .is_some_and(|s| s.computer.owns(&environment))
                                && e.with_screen.is_some()
                                && e.with_screen.as_deref() == request["id"].as_str()
                        })
                    {
                        // The group is already saved. A failure filing the screen
                        // must not offer to create the same group a second time.
                        self.editor = None;
                        rebuild = true;
                    }
                    self.pending.insert(ticket, purpose);
                    cx.emit(LibraryEvent::Request {
                        ticket,
                        environment,
                        request,
                    });
                }
                Effect::Open {
                    computer,
                    environment,
                    id,
                    detail,
                    values,
                } => {
                    self.current = Some((computer.clone(), id.clone()));
                    cx.emit(LibraryEvent::Open {
                        computer,
                        environment,
                        id,
                        detail,
                        values,
                    });
                }
                Effect::Deleted { computer, id } => {
                    if self
                        .current
                        .as_ref()
                        .is_some_and(|(c, s)| c == &computer && s == &id)
                    {
                        self.current = None;
                    }
                    if self
                        .opening
                        .as_ref()
                        .is_some_and(|(c, s)| c == &computer && s == &id)
                    {
                        self.opening = None;
                    }
                    // A deletion can finish while the user visits a second
                    // computer. Do not dismiss that computer's dialog.
                    if matches!(&self.modal,Some(Dialog::Delete(r)) if r.computer==computer && r.screen==id)
                    {
                        self.modal = None;
                        self.back = None;
                        self.focus_next = Some(Key::computer(&computer));
                    }
                    cx.emit(LibraryEvent::Deleted {
                        computer,
                        screen: id,
                    });
                    rebuild = true;
                }
                Effect::Focus { computer, item } => {
                    let left = self
                        .editor
                        .take_if(|e| e.busy && e.computer == computer)
                        .is_some_and(|e| e.left);
                    if !left && self.visible {
                        self.focus_next = Some(Key::item(&computer, item.as_ref()));
                    }
                    self.save_folds(cx);
                    rebuild = true;
                }
                Effect::Error { computer, message } => {
                    if finished == Some(Purpose::Change)
                        && let Some(editor) = self
                            .editor
                            .as_mut()
                            .filter(|e| e.busy && e.computer == computer)
                    {
                        editor.busy = false;
                        editor.error = Some(message);
                        self.focus_name = true;
                        rebuild = true;
                    } else if finished == Some(Purpose::Change)
                        && let Some(Dialog::Delete(remove)) = &mut self.modal
                        && remove.busy
                        && remove.computer == computer
                    {
                        remove.busy = false;
                        remove.error = Some(message);
                    } else {
                        cx.emit(LibraryEvent::Flash(message));
                    }
                }
                Effect::Wake { .. } => {}
            }
        }
        self.schedule(cx);
        self.sync_dialog(cx);
        self.overlay_changed(cx);
        if rebuild {
            self.rebuild(cx)
        } else {
            cx.notify()
        }
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        let due = self.model.next_wake();
        if due == self.waketime {
            return;
        }
        self.waketime = due;
        self.wake = due.map(|deadline| {
            cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(deadline.saturating_sub(millis())))
                    .await;
                let _ = weak.update(cx, |s, cx| {
                    if s.waketime != Some(deadline) {
                        return;
                    }
                    s.waketime = None;
                    s.model.tick(millis());
                    s.drain(false, cx);
                });
            })
        });
    }

    pub fn dialog_visible(&self) -> bool {
        self.modal.is_some()
    }
    pub fn overlay_visible(&self) -> bool {
        self.modal.is_some() || self.menu.is_some()
    }

    fn overlay_changed(&mut self, cx: &mut Context<Self>) {
        let visible = self.overlay_visible();
        if self.overlay != visible {
            self.overlay = visible;
            cx.emit(LibraryEvent::Overlay(visible));
        }
    }
}

fn inactive(button: Stateful<Div>) -> Stateful<Div> {
    button
        .tab_stop(false)
        .opacity(0.5)
        .cursor_default()
        .aria_disabled(true)
}

#[cfg(test)]
mod tests;
