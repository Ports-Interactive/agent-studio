use super::{Event, View, agents, background, files, live, panel, results};
use gpui_kit::{Context, SharedString, Window};
use serde_json::Value;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Weak},
};
use studio_domain::{Chat, Message, Role, millis};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Scope {
    pub chat: String,
    pub message: String,
    pub agent: Option<String>,
    pub part: String,
    pub live: bool,
}
impl Scope {
    pub fn reply(chat: &str, message: &str) -> Self {
        Self {
            chat: chat.into(),
            message: message.into(),
            agent: None,
            part: String::new(),
            live: false,
        }
    }
    pub fn id(&self, key: &str) -> String {
        // Structured string keys keep imported ids containing separators distinct.
        format!(
            "history/{:?}/{:?}/{:?}/{:?}/{}/{key}",
            self.chat, self.message, self.agent, self.part, self.live
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Flag {
    History,
    Group(String),
    Tool(String),
    Current(String),
    More(String),
    File(bool, String),
    List(bool, bool),
    Chat(bool),
    Updates(String),
    Tall(String),
    Full(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Usage,
    Files,
    Memory,
    Plan,
    Workflow(String),
    Agents,
    Background,
}
#[derive(Default)]
struct Fold {
    open: HashSet<Flag>,
    memory: live::Memory,
}
#[derive(Default)]
struct Controls {
    waiting: bool,
    writing: HashSet<String>,
}
#[derive(Default)]
struct ChatState {
    handovers: Rc<agents::Handovers>,
    active: Option<Scope>,
    tabs: HashMap<String, Section>,
    controls: HashMap<String, Controls>,
    background: background::Snapshot,
    scopes: HashMap<Scope, Fold>,
    panels: HashMap<Scope, panel::Position>,
}

/// A recorded output or combined diff can be mounted in multiple views at
/// once. Never evict an open view to meet a reuse budget.
#[derive(Default)]
pub(super) struct Readers(Vec<Weak<()>>);
impl Readers {
    pub fn add(&mut self, reader: Weak<()>) {
        self.0.retain(|w| w.strong_count() > 0);
        if !self.0.iter().any(|other| other.ptr_eq(&reader)) {
            self.0.push(reader);
        }
    }
    pub fn open(&self) -> bool {
        self.0.iter().any(|w| w.strong_count() > 0)
    }
}

type ResizeHandler = Rc<dyn Fn(&str)>;

#[derive(Default)]
pub struct History {
    anchor: Option<ResizeHandler>,
    reading: Option<(String, crate::scroll::Reader)>,
    probe: Option<Rc<dyn Fn(String) -> gpui_kit::AnyElement>>,
    chats: HashMap<String, ChatState>,
    pub(super) cache: results::Cache,
    pub(super) diffs: files::Diffs,
    serial: u64,
    pub(super) clock: bool,
    pruning: Rc<Cell<bool>>,
}
impl History {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self::default()
    }
    pub fn with_probe(mut self, probe: impl Fn(String) -> gpui_kit::AnyElement + 'static) -> Self {
        self.probe = Some(Rc::new(probe));
        self
    }
    pub(super) fn mark(
        &self,
        scope: &Scope,
        name: impl std::fmt::Debug,
    ) -> Option<gpui_kit::AnyElement> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let probe = self.probe.as_ref()?;
        let event = format!("{name:?}");
        let mut h = DefaultHasher::new();
        scope.hash(&mut h);
        event.hash(&mut h);
        let key = event
            .trim_matches('"')
            .split('(')
            .next()
            .unwrap_or_default();
        Some(probe(format!("work-{key}-{:x}", h.finish())))
    }
    pub(super) fn ticket(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }
    pub(super) fn reader(
        &self,
        id: SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Weak<()> {
        let owner = cx.weak_entity();
        let pruning = self.pruning.clone();
        let state = w.use_keyed_state(id, cx, move |_, cx| {
            cx.on_release(move |_, cx| {
                // Multiple thumbnails often leave the viewport together.
                // Drop their shared data once, after all leases are gone.
                if !pruning.replace(true) {
                    cx.defer(move |cx| {
                        pruning.set(false);
                        let _ = owner.update(cx, |state, _| {
                            state.cache.trim();
                            state.diffs.trim();
                        });
                    });
                }
            })
            .detach();
            Arc::new(())
        });
        Arc::downgrade(state.read(cx))
    }
    fn state(&mut self, chat: &str) -> &mut ChatState {
        self.chats.entry(chat.into()).or_default()
    }
    pub fn is_open(&self, chat_id: &str) -> bool {
        self.active(chat_id).is_some()
    }
    pub(super) fn expanded(&self, scope: &Scope) -> bool {
        self.chats
            .get(&scope.chat)
            .and_then(|s| s.scopes.get(scope))
            .is_some_and(|fold| fold.open.contains(&Flag::History))
    }
    pub(super) fn active(&self, chat: &str) -> Option<&Scope> {
        self.chats.get(chat)?.active.as_ref()
    }
    pub(super) fn position(&mut self, scope: &Scope) -> &mut panel::Position {
        self.state(&scope.chat)
            .panels
            .entry(scope.clone())
            .or_default()
    }
    pub fn close_panel(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if let Some(scope) = self.chats.get_mut(chat_id).and_then(|s| s.active.take()) {
            self.changed(&scope, cx);
        }
    }
    pub(super) fn open(&mut self, scope: Scope, cx: &mut Context<Self>) {
        let chat_id = scope.chat.clone();
        // A nested handoff replaces the panel, so its predecessor's close
        // button is going away. Return to the original trigger in the chat.
        let previous = self
            .chats
            .get(&chat_id)
            .and_then(|s| s.active.as_ref().and_then(|id| s.panels.get(id)).cloned());
        self.position(&scope).request(previous.as_ref());
        self.state(&chat_id).active = Some(scope.clone());
        cx.emit(Event::Opened { chat_id });
        self.changed(&scope, cx);
    }
    /// A disk or relay snapshot can replace the middle of a chat
    /// with no change in length, first or last message ID.
    pub fn invalidate(&mut self, chat_id: &str) {
        if let Some(chat) = self.chats.get_mut(chat_id) {
            chat.handovers = Default::default();
        }
    }
    pub fn forget(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.chats.remove(chat_id);
        self.cache.forget(chat_id);
        self.diffs.forget(chat_id);
        cx.notify();
    }
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        // Keep allocation tickets monotonic across a new session. A late read
        // for the same ids must never replace a new session's result.
        let serial = self.ticket();
        *self = Self {
            probe: self.probe.take(),
            serial,
            ..Default::default()
        };
        cx.notify();
    }
    pub fn reservation(&mut self, chat_id: &str, message_id: &str, waiting: bool) {
        self.state(chat_id)
            .controls
            .entry(message_id.into())
            .or_default()
            .waiting = waiting;
    }
    pub fn writing(
        &mut self,
        chat_id: &str,
        message_id: &str,
        tools: impl IntoIterator<Item = String>,
    ) {
        self.state(chat_id)
            .controls
            .entry(message_id.into())
            .or_default()
            .writing = tools.into_iter().collect();
    }
    pub fn usage_open(&self, chat: &str, message: &str) -> bool {
        self.chats.get(chat).and_then(|v| v.tabs.get(message)) == Some(&Section::Usage)
    }
    pub fn toggle_usage(&mut self, chat_id: &str, message_id: &str, cx: &mut Context<Self>) {
        self.tab(&Scope::reply(chat_id, message_id), Section::Usage, cx)
    }
    // The list may see this child change before the application controller
    // receives Event::Resize. Capture the active chat's position synchronously.
    pub(crate) fn watch_reading(&mut self, chat: String, reader: crate::scroll::Reader) {
        self.reading = Some((chat, reader));
    }
    pub(super) fn reading(&self, scope: &Scope) -> Option<&crate::scroll::Reader> {
        self.reading
            .as_ref()
            .filter(|(chat, _)| chat == &scope.chat && scope.agent.is_none())
            .map(|(_, reader)| reader)
    }
    pub fn before_resize(&mut self, on_resize: impl Fn(&str) + 'static) {
        self.anchor = Some(Rc::new(on_resize));
    }
    pub(super) fn resize(&self, scope: &Scope, cx: &mut Context<Self>) {
        if scope.agent.is_none() {
            if let Some(reader) = self.reading(scope) {
                reader.hold();
            }
            if let Some(hold) = &self.anchor {
                hold(&scope.chat);
            }
            cx.emit(Event::Resize {
                chat_id: scope.chat.clone(),
            });
        }
    }
    pub(super) fn changed(&self, scope: &Scope, cx: &mut Context<Self>) {
        cx.emit(Event::Changed {
            chat_id: scope.chat.clone(),
            message_id: scope.message.clone(),
        });
        cx.notify();
    }
    pub(super) fn tab(&mut self, scope: &Scope, section: Section, cx: &mut Context<Self>) {
        let state = self.state(&scope.chat);
        if state.tabs.get(&scope.message) == Some(&section) {
            state.tabs.remove(&scope.message);
        } else {
            state.tabs.insert(scope.message.clone(), section);
        }
        self.resize(scope, cx);
        self.changed(scope, cx);
    }
    pub(super) fn toggle(&mut self, scope: &Scope, key: Flag, cx: &mut Context<Self>) {
        let state = self.state(&scope.chat);
        if scope.agent.is_some() {
            let mut id = scope.clone();
            id.live = false;
            id.part.clear();
            if let Some(position) = state.panels.get_mut(&id) {
                position.toggled();
            }
        }
        let flags = &mut state.scopes.entry(scope.clone()).or_default().open;
        if !flags.remove(&key) {
            flags.insert(key);
        }
        self.resize(scope, cx);
        self.changed(scope, cx);
    }
    pub fn background(&mut self, value: &Value, cx: &mut Context<Self>) {
        // Tool and workflow events update the owner's persisted reply upstream.
        // A snapshot alone describes work that outlives that reply.
        if let Some((id, snapshot)) = background::Snapshot::read(value, millis()) {
            self.state(id).background = snapshot;
            cx.emit(Event::Changed {
                chat_id: id.into(),
                message_id: String::new(),
            });
            cx.notify();
        }
    }
    pub fn is_monitored(&self, chat_id: &str) -> bool {
        self.chats
            .get(chat_id)
            .is_some_and(|s| s.background.monitored)
    }
    pub(super) fn observe(&mut self, chat: &Chat, index: usize) -> Rc<agents::Handovers> {
        let message = &chat.messages[index];
        let state = self.state(&chat.id);
        if !state.handovers.current(&chat.messages, index) {
            state.handovers = Rc::new(agents::Handovers::read(&chat.messages));
            if let Some(active) = &state.active
                && !chat.messages.iter().any(|m| m.id == active.message)
            {
                state.active = None;
            }
        }
        if message.role == Role::Assistant && !message.running() {
            state.controls.remove(&message.id);
        }
        let handovers = state.handovers.clone();
        self.cache.observe(chat, message);
        handovers
    }
}

impl<'a, 'app> View<'a, 'app> {
    pub(super) fn active(&self) -> Option<&Scope> {
        self.history.active(&self.scope.chat)
    }
    pub(super) fn selected(&self) -> Option<&Section> {
        self.history
            .chats
            .get(&self.scope.chat)?
            .tabs
            .get(&self.scope.message)
    }
    pub(super) fn expire_tab(&mut self) {
        self.history
            .state(&self.scope.chat)
            .tabs
            .remove(&self.scope.message);
    }
    pub(super) fn writing(&self, id: &str) -> bool {
        self.history
            .chats
            .get(&self.scope.chat)
            .and_then(|c| c.controls.get(&self.scope.message))
            .is_some_and(|state| state.writing.contains(id))
    }
    pub(super) fn waiting(&self) -> Option<&str> {
        if self.scope.agent.is_some() || !self.message.running() {
            return None;
        }
        if !self
            .history
            .chats
            .get(&self.scope.chat)
            .and_then(|c| c.controls.get(&self.scope.message))
            .is_some_and(|state| state.waiting)
        {
            return None;
        }
        self.tools
            .iter()
            .rev()
            .find(|t| {
                t["status"] == "running"
                    && super::field(t, "parentId").is_empty()
                    && (t["operation"] == "pcWait" || t["name"] == "Wait for the computer")
            })
            .map(|t| super::field(t, "id"))
    }
    pub(super) fn opened(&self, key: &Flag) -> bool {
        self.history
            .chats
            .get(&self.scope.chat)
            .and_then(|s| s.scopes.get(&self.scope))
            .is_some_and(|scope| scope.open.contains(key))
    }
    pub(super) fn live_rows<'t>(
        &mut self,
        key: &str,
        calls: &[&'t serde_json::Value],
        last: bool,
    ) -> Vec<live::Row<'t>> {
        let fold = self
            .history
            .state(&self.scope.chat)
            .scopes
            .entry(self.scope.clone())
            .or_default();
        fold.memory.rows(
            key,
            calls,
            last,
            fold.open.contains(&Flag::More(key.into())),
            |id| fold.open.contains(&Flag::Current(id.into())),
        )
    }
    pub(super) fn background(&self, earlier: &[&'a Message]) -> Vec<background::Background<'_>> {
        let Some(state) = self.history.chats.get(&self.scope.chat) else {
            return Vec::new();
        };
        state.background.rows(
            self.message,
            earlier,
            self.handovers.latest == Some(self.index),
            self.carried,
            millis(),
        )
    }
}
