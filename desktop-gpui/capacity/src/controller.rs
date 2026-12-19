//! A single host owner per authenticated desktop. The adapter drains effects
//! after each input. It need not keep timers on an inactive or hidden viewer.
use crate::{
    History, Snapshot,
    resources::{Style, Tracker},
    shutdown::{Effect, Operation, Ticket, Waiting, Watch},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub type Reply = Result<Value, String>;
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub lull_minutes: f64,
}
impl Settings {
    pub fn from_value(value: Value) -> Result<Self, String> {
        serde_json::from_value::<Self>(value)
            .ok()
            .filter(|s| s.lull_minutes.is_finite() && s.lull_minutes >= 0.)
            .ok_or_else(|| "The computer returned an invalid wait time.".into())
    }
    pub fn label(minutes: f64) -> String {
        if minutes == 0. {
            "At once".into()
        } else if minutes == 1. {
            "1 minute".into()
        } else {
            format!("{minutes} minutes")
        }
    }
    pub fn choices(self) -> Vec<f64> {
        let mut list = vec![0., 1., 2., 3., 5., 10., 15., 30., self.lull_minutes];
        list.sort_by(f64::total_cmp);
        list.dedup();
        list
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Reservations,
    Resources,
    Settings,
}

#[derive(Debug, PartialEq)]
pub enum Output {
    Request {
        id: u64,
        method: &'static str,
        args: Value,
    },
    CheckWork {
        id: u64,
        running: Vec<String>,
    },
    PrepareShutdown {
        id: u64,
    },
    Notify,
    Warning(String),
}
#[derive(Clone, Copy, Debug)]
enum Pending {
    Initial,
    Settings,
    History,
    Sample,
    Shutdown(Ticket),
}

pub struct Controller {
    local: bool,
    server: bool,
    shown: bool,
    focused: bool,
    style: Style,
    page: Option<Page>,
    sequence: u64,
    pending: HashMap<u64, Pending>,
    events: Vec<Output>,
    snapshot: Snapshot,
    visible: Snapshot,
    reveal: Option<u64>,
    history: Option<History>,
    history_failed: bool,
    settings: Option<Settings>,
    settings_error: Option<String>,
    watch: Watch,
    tracker: Tracker,
}
impl Default for Controller {
    fn default() -> Self {
        Self {
            local: false,
            server: false,
            shown: true,
            focused: true,
            style: Style::default(),
            page: None,
            sequence: 0,
            pending: HashMap::new(),
            events: vec![],
            snapshot: Snapshot::default(),
            visible: Snapshot::default(),
            reveal: None,
            history: None,
            history_failed: false,
            settings: None,
            settings_error: None,
            watch: Watch::default(),
            tracker: Tracker::default(),
        }
    }
}

impl Controller {
    pub fn is_local(&self) -> bool {
        self.local
    }
    pub fn is_desktop(&self) -> bool {
        self.local && !self.server
    }
    pub fn page(&self) -> Option<Page> {
        self.page
    }
    pub fn visible(&self) -> &Snapshot {
        &self.visible
    }
    pub fn history(&self) -> Option<&History> {
        self.history.as_ref()
    }
    pub fn history_failed(&self) -> bool {
        self.history_failed
    }
    pub fn settings(&self) -> Option<Settings> {
        self.settings
    }
    pub fn settings_error(&self) -> Option<&str> {
        self.settings_error.as_deref()
    }
    pub fn settings_busy(&self) -> bool {
        self.pending
            .values()
            .any(|p| matches!(p, Pending::Settings))
    }
    pub fn style(&self) -> Style {
        self.style
    }
    pub fn watch(&self) -> &Watch {
        &self.watch
    }
    pub fn tracker(&self) -> &Tracker {
        &self.tracker
    }
    pub fn take(&mut self) -> Vec<Output> {
        // A cancellation can occur while a save is pending or before a
        // queued submit reaches the host. Retire both the previous ticket
        // and its unsent effect, including when the save task is dropped.
        self.pending
            .retain(|_, p| !matches!(p, Pending::Shutdown(ticket) if !self.watch.valid(*ticket)));
        self.events.retain(|event| match event {
            Output::Request { id, .. }
            | Output::CheckWork { id, .. }
            | Output::PrepareShutdown { id } => self.pending.contains_key(id),
            Output::Notify => self.watch.state.countdown(),
            Output::Warning(_) => true,
        });
        std::mem::take(&mut self.events)
    }

    fn ticket(&mut self, pending: Pending) -> u64 {
        self.sequence += 1;
        self.pending.insert(self.sequence, pending);
        self.sequence
    }
    fn request(&mut self, pending: Pending, method: &'static str, args: Value) {
        let id = self.ticket(pending);
        self.events.push(Output::Request { id, method, args });
    }
    fn effects(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Call(ticket, method, args) => {
                    self.request(Pending::Shutdown(ticket), method, args)
                }
                Effect::CheckWork(ticket, running) => {
                    let id = self.ticket(Pending::Shutdown(ticket));
                    self.events.push(Output::CheckWork { id, running });
                }
                Effect::Prepare(ticket) => {
                    let id = self.ticket(Pending::Shutdown(ticket));
                    self.events.push(Output::PrepareShutdown { id });
                }
                Effect::Notify => self.events.push(Output::Notify),
                Effect::Warning(e) => self.events.push(Output::Warning(e)),
            }
        }
    }

    /// The server still has a broker, but never requests power controls or
    /// resource samples for a desktop. A viewer has no local broker.
    pub fn start_server(&mut self) {
        if self.local {
            return;
        }
        self.local = true;
        self.server = true;
        self.request(Pending::Initial, "pc_state", json!({}));
    }
    /// Start after a local, non-server host is ready.
    pub fn start(&mut self, now: u64) {
        if self.local {
            return;
        }
        self.local = true;
        self.request(Pending::Initial, "pc_state", json!({}));
        let restore = self.watch.start();
        self.effects(vec![restore]);
        self.observe(now)
    }
    /// Cancels UI work and stale callbacks without changing a host watch on reload.
    pub fn stop(&mut self) {
        *self = Self {
            sequence: self.sequence,
            ..Self::default()
        }
    }
    pub fn visibility(&mut self, now: u64, shown: bool, focused: bool) {
        self.shown = shown;
        self.focused = focused;
        self.observe(now);
    }
    pub fn meters(&mut self, now: u64, style: Style) {
        self.style = style;
        self.observe(now)
    }
    fn observe(&mut self, now: u64) {
        self.tracker.observe(
            now,
            self.is_desktop() && self.style != Style::Off,
            self.shown,
            self.page == Some(Page::Resources),
        );
        self.sample(now)
    }
    fn sample(&mut self, now: u64) {
        if let Some(read) = self.tracker.poll(now) {
            self.request(Pending::Sample, "resource_usage", json!(read))
        }
    }
    pub fn show(&mut self, now: u64, page: Option<Page>) {
        if !self.local || page == self.page || self.server && page == Some(Page::Resources) {
            return;
        }
        self.page = page;
        if page == Some(Page::Reservations) {
            self.history = None;
            self.history_failed = false;
            self.read_history();
        } else {
            self.pending.retain(|_, p| !matches!(p, Pending::History));
            self.history = None;
            self.history_failed = false;
        }
        if page == Some(Page::Settings) {
            self.read_settings()
        }
        self.observe(now)
    }
    pub fn read_settings(&mut self) {
        if self.local && !self.settings_busy() {
            self.settings_error = None;
            self.request(Pending::Settings, "pc_settings", json!({}));
        }
    }
    pub fn save_settings(&mut self, minutes: f64) {
        if !self.local
            || self.settings_busy()
            || self.settings.is_none()
            || !minutes.is_finite()
            || minutes < 0.
        {
            return;
        }
        self.settings_error = None;
        self.request(
            Pending::Settings,
            "set_pc_settings",
            json!({"settings":Settings{lull_minutes:minutes}}),
        );
    }
    pub fn read_history(&mut self) {
        if self.local && self.page == Some(Page::Reservations) {
            self.pending.retain(|_, p| !matches!(p, Pending::History));
            self.request(Pending::History, "pc_history", json!({}));
        }
    }
    fn live(s: &Snapshot) -> impl Iterator<Item = (&str, Option<u64>)> {
        s.reservations
            .iter()
            .map(|r| (r.id.as_str(), Some(r.asked_at)))
            .chain(s.turns.iter().map(|t| (t.id.as_str(), None)))
    }
    pub fn snapshot(&mut self, now: u64, value: Value) -> bool {
        if !self.local {
            return false;
        }
        let Ok(candidate) = Snapshot::parse(value) else {
            return false;
        };
        if candidate.revision < self.snapshot.revision || candidate == self.snapshot {
            return false;
        }
        let closed = self.page == Some(Page::Reservations)
            && (!self.snapshot.reservations.is_empty() || !self.snapshot.turns.is_empty())
            && Self::live(&self.snapshot).ne(Self::live(&candidate));
        self.snapshot = candidate;
        self.refresh(now);
        if closed {
            self.read_history()
        }
        true
    }
    fn refresh(&mut self, now: u64) {
        self.reveal = self.snapshot.next_reveal(now);
        self.visible = self.snapshot.visible_at(now).into_owned();
    }
    pub fn due(&self) -> Option<u64> {
        [self.reveal, self.tracker.due(), self.watch.due()]
            .into_iter()
            .flatten()
            .min()
    }
    pub fn tick(&mut self, now: u64) -> bool {
        if !self.local {
            return false;
        }
        let reveal = self.reveal.is_some_and(|t| now >= t);
        if reveal {
            self.refresh(now)
        }
        self.sample(now);
        let old = self.watch.state;
        let effects = self.watch.poll(now);
        self.effects(effects);
        reveal || self.watch.state != old
    }

    pub fn toggle(&mut self) {
        if self.is_desktop() {
            let effects = self.watch.toggle();
            self.effects(effects)
        }
    }
    pub fn cancel(&mut self) {
        if self.is_desktop() {
            let effects = self.watch.cancel();
            self.effects(effects)
        }
    }
    pub fn finish_now(&mut self) {
        if self.is_desktop() {
            let effects = self.watch.finish_now();
            self.effects(effects)
        }
    }
    pub fn work(&mut self, now: u64, id: u64, waiting: Waiting) -> bool {
        let Some(Pending::Shutdown(ticket)) = self.pending.get(&id).copied() else {
            return false;
        };
        if !matches!(ticket.op, Operation::Work | Operation::Confirm) {
            return false;
        }
        self.pending.remove(&id);
        let effects = self
            .watch
            .work(now, ticket, waiting, self.shown && self.focused);
        self.effects(effects);
        true
    }
    pub fn prepared(&mut self, now: u64, id: u64, result: Result<(), String>) -> bool {
        let Some(Pending::Shutdown(ticket)) = self.pending.get(&id).copied() else {
            return false;
        };
        if ticket.op != Operation::Prepare {
            return false;
        }
        self.pending.remove(&id);
        let effects = self.watch.answer(now, ticket, result.map(|_| Value::Null));
        self.effects(effects);
        true
    }

    pub fn accept_history(&mut self, id: u64, result: Result<History, String>) -> bool {
        if !matches!(self.pending.get(&id), Some(Pending::History)) {
            return false;
        }
        self.pending.remove(&id);
        self.history_failed = result.is_err();
        if let Ok(history) = result {
            self.history = Some(history)
        }
        true
    }
    pub fn accept(&mut self, now: u64, id: u64, result: Reply) -> bool {
        let Some(pending) = self.pending.get(&id).copied() else {
            return false;
        };
        if matches!(pending, Pending::History) {
            return self.accept_history(id, result.map(History::parse));
        }
        if let Pending::Shutdown(t) = pending
            && matches!(
                t.op,
                Operation::Work | Operation::Confirm | Operation::Prepare
            )
        {
            return false;
        }
        self.pending.remove(&id);
        match pending {
            Pending::Initial => return result.is_ok_and(|value| self.snapshot(now, value)),
            Pending::History => return false,
            Pending::Settings => match result.and_then(Settings::from_value) {
                Ok(value) => {
                    self.settings = Some(value);
                    self.settings_error = None;
                }
                Err(error) => self.settings_error = Some(error),
            },
            Pending::Sample => {
                let changed = self.tracker.receive(now, result.unwrap_or(Value::Null));
                self.sample(now);
                return changed;
            }
            Pending::Shutdown(ticket) => {
                let effects = self.watch.answer(now, ticket, result);
                self.effects(effects);
            }
        }
        true
    }
}
