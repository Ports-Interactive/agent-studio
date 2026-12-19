//! GPUI view of a desktop broker. Mirrors studio-pc events. No browser polls,
//! reservation acquisition, process inspection or shutdown calls in the view.
use crate::{
    Instant,
    appearance::*,
    controls::{ButtonKind, Choice, Picked, Picker, command, glyph_button, text_button},
};
use gpui_kit::{component::tooltip::Tooltip, prelude::FluentBuilder as _, *};
use pc::{Controller, Output, Settings, resources::Column, shutdown::State};
pub use pc::{Names, Page, resources::Style, shutdown::Waiting};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};
use studio_capacity as pc;
use studio_domain::{millis, new_id};
use studio_usage::{DateLabels, DateStyle, format_reply_time};

mod cards;
mod dialog;
mod flight;
mod marks;
mod meters;
mod records;
mod reservations;
mod resources;
mod ui;
pub use cards::{reservation_card, reservation_tail};
pub use flight::{MailLane, mail_overlay};
pub use meters::{Standing, footer, meters, row_standing, settings, shutdown};
use ui::*;

#[derive(Clone, Debug)]
pub enum Event {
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
    Warning(String),
    OpenChat(String),
    Labels,
    Closed,
}

#[derive(Default)]
struct Detail {
    selected: Option<String>,
    shown: HashSet<String>,
    column: Column,
    expanded: HashSet<String>,
    before: Point<Pixels>,
}

pub struct Capacity {
    state: Controller,
    mail: flight::Transit,
    names: Names,
    cards: pc::Projection,
    sections: Vec<pc::Section>,
    detail: Detail,
    dates: DateLabels,
    zone: jiff::tz::TimeZone,
    scroll: ScrollHandle,
    previous: Option<FocusHandle>,
    focus: FocusHandle,
    close: FocusHandle,
    end: FocusHandle,
    opened: Instant,
    countdown: bool,
    picker: Entity<Picker>,
    timer: Option<(u64, Task<()>)>,
    requests: HashMap<u64, &'static str>,
    shown: bool,
    motion: bool,
    mark: Option<Rc<dyn Fn(String) -> AnyElement>>,
    previous_meters: Vec<pc::resources::Meter>,
    meters_at: Instant,
}

impl EventEmitter<Event> for Capacity {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WaitLabel<'a> {
    Holding { heading: &'a str, ready: bool },
    Arriving(&'a str),
}

impl Capacity {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| Picker::new("Hold other chats after", w, cx).field(true));
        cx.subscribe_in(&picker, w, |s, _, picked: &Picked, w, cx| {
            if let Ok(minutes) = picked.id.parse::<f64>() {
                s.state.save_settings(minutes);
                s.sync_picker(cx);
                s.flush(w, cx, true)
            }
        })
        .detach();
        Self {
            state: Controller::default(),
            mail: flight::Transit::new(cx),
            names: Names::default(),
            cards: Default::default(),
            sections: vec![],
            detail: Default::default(),
            dates: Default::default(),
            zone: jiff::tz::TimeZone::UTC,
            scroll: ScrollHandle::new(),
            previous: None,
            focus: cx.focus_handle(),
            close: cx.focus_handle(),
            end: cx.focus_handle(),
            opened: Instant::now(),
            countdown: false,
            picker,
            timer: None,
            requests: HashMap::new(),
            shown: true,
            motion: true,
            mark: None,
            previous_meters: vec![],
            meters_at: Instant::now(),
        }
    }
    pub fn inspect(mut self, mark: impl Fn(String) -> AnyElement + 'static) -> Self {
        self.mark = Some(Rc::new(mark));
        self
    }
    fn at(&self, key: &str) -> Option<AnyElement> {
        self.mark.as_ref().map(|f| f(format!("pc-{key}")))
    }
    pub fn report(&self) -> Value {
        if self.mark.is_none() {
            return Value::Null;
        }
        json!({"local":self.available(),"power":self.state.is_desktop(),"modal":self.state.page().map(|p|format!("{p:?}")),
            "countdown":self.countdown,"watch":self.state.watch().state,"waiting":self.state.watch().waiting,
            "armed":self.state.watch().state.on(),"settings":self.state.settings(),"settingsBusy":self.state.settings_busy(),"settingsError":self.state.settings_error().is_some(),
            "selected":self.detail.selected.is_some(),"column":self.detail.column,"expanded":self.detail.expanded.len(),"more":self.detail.shown.len(),
            "history":self.state.history().map(|h|h.totals.count),"historyError":self.state.history_failed(),
            "live":self.sections.len(),"marks":self.cards.chats.len(),"waits":self.cards.chats.values().filter(|c|c.hold.is_some()).count(),
            "mail":self.state.visible().messages.len(),"arriving":self.mail.pending(),
            "running":self.state.visible().works.len(),"revision":self.state.visible().revision,
            "meters":self.state.tracker().meters.len(),"style":self.state.style(),"tiles":self.state.tracker().tiles.len(),
            "owners":self.state.tracker().current.as_ref().and_then(|u|u.details.as_ref()).map(|d|d.owners.len()),
            "scroll":f32::from(self.scroll.offset().y)})
    }
    pub fn available(&self) -> bool {
        self.state.is_local()
    }
    pub fn desktop(&self) -> bool {
        self.state.is_desktop()
    }
    pub fn open(&self) -> bool {
        self.state.page().is_some() || self.countdown
    }
    pub fn watching(&self) -> bool {
        self.state.watch().state.on()
    }
    pub fn waiting(&self, id: &str) -> bool {
        self.cards
            .chats
            .get(id)
            .is_some_and(|c| c.hold.is_some() || c.active.iter().any(|a| a.kind == pc::Kind::Train))
    }

    /// An agent can prepare its benchmark before its own window opens. It
    /// becomes a waiter only when it actually issues a pc_wait call.
    pub(crate) fn wait_label(&self, id: &str, wait_call: bool) -> Option<WaitLabel<'_>> {
        let cards = self.cards.chats.get(id)?;
        if let Some(hold) = cards
            .hold
            .as_ref()
            .filter(|h| h.kind != pc::HoldKind::Window || wait_call)
        {
            return Some(WaitLabel::Holding {
                heading: &hold.heading,
                ready: hold.ready == Some(true),
            });
        }
        if !wait_call {
            return None;
        }
        cards
            .active
            .iter()
            .find(|a| a.kind == pc::Kind::Train)
            .map(|a| WaitLabel::Arriving(&a.heading))
    }
    pub fn marks(&self, id: &str) -> &[pc::Mark] {
        self.cards.chats.get(id).map_or(&[], |c| &c.marks)
    }
    pub fn comparison(&self, ids: &[&str]) -> Vec<pc::Mark> {
        self.state.visible().marks(ids, &self.names)
    }
    pub fn participants(&self) -> HashSet<&str> {
        let mut ids = self.state.visible().participants();
        if let Some(history) = self.state.history() {
            ids.extend(history.participants())
        }
        if let Some(details) = self
            .state
            .tracker()
            .current
            .as_ref()
            .and_then(|u| u.details.as_ref())
        {
            for o in &details.owners {
                if let pc::Owner::Chat { chat } = &o.owner {
                    ids.insert(chat);
                }
            }
        }
        ids
    }
    pub fn labels(&mut self, names: Names, cx: &mut Context<Self>) {
        if self.names != names {
            self.names = names;
            self.cards = pc::Projection::new(self.state.visible(), &self.names);
            cx.notify()
        }
    }
    fn project(&mut self, cx: &mut Context<Self>) {
        let live = self.state.visible();
        self.cards = pc::Projection::new(live, &self.names);
        if self.state.page() == Some(Page::Reservations) {
            self.sections = live.sections(|instant| self.time(instant));
        }
        cx.emit(Event::Labels);
    }
    fn sync_picker(&self, cx: &mut Context<Self>) {
        self.picker.update(cx, |p, cx| {
            if let Some(settings) = self.state.settings() {
                let options = settings
                    .choices()
                    .into_iter()
                    .map(|m| Choice::new(m.to_string(), Settings::label(m)))
                    .collect();
                p.set_options(options, &settings.lull_minutes.to_string(), cx)
            }
            p.set_disabled(self.state.settings_busy(), cx)
        })
    }

    pub fn start(&mut self, server: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.available() || cfg!(target_family = "wasm") {
            return;
        }
        self.zone = studio_usage::device_zone();
        if server {
            self.state.start_server()
        } else {
            self.state.start(millis())
        }
        self.state.read_settings();
        self.project(cx);
        self.flush(w, cx, true)
    }
    pub fn stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.mail.clear(cx);
        self.timer = None;
        self.requests.clear();
        self.state.stop();
        self.names = Names::default();
        self.detail = Default::default();
        self.previous_meters.clear();
        self.project(cx);
        self.restore(w, cx);
        self.flush(w, cx, true)
    }
    pub fn visibility(
        &mut self,
        shown: bool,
        focused: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shown = shown;
        self.state.visibility(millis(), shown, focused);
        self.flush(w, cx, false)
    }
    pub fn meters(&mut self, style: Style, motion: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.state.style() == style && self.motion == motion {
            return;
        }
        self.motion = motion;
        self.state.meters(millis(), style);
        self.flush(w, cx, true)
    }
    pub fn snapshot(&mut self, value: Value, w: &mut Window, cx: &mut Context<Self>) {
        if self.state.snapshot(millis(), value) {
            self.project(cx);
            self.flush(w, cx, true)
        }
    }
    pub fn accept(&mut self, id: u64, reply: pc::Reply, w: &mut Window, cx: &mut Context<Self>) {
        let Some(method) = self.requests.remove(&id) else {
            return;
        };
        if method == "pc_history" {
            let task = cx
                .background_executor()
                .spawn(async move { reply.map(pc::History::parse) });
            cx.spawn_in(w, async move |weak, app| {
                let result = task.await;
                let _ = weak.update_in(app, |s, w, cx| {
                    if s.state.accept_history(id, result) {
                        if s.detail.selected.is_some() && s.selected().is_none() {
                            s.back(w, cx)
                        }
                        cx.emit(Event::Labels);
                        s.flush(w, cx, true)
                    }
                });
            })
            .detach();
            return;
        }
        let before = (method == "resource_usage").then(|| self.state.tracker().meters.clone());
        let mut redraw = self.state.accept(millis(), id, reply);
        if redraw {
            match method {
                "pc_state" => self.project(cx),
                "pc_settings" | "set_pc_settings" => self.sync_picker(cx),
                "resource_usage" => {
                    let old = before.unwrap_or_default();
                    let changed = old != self.state.tracker().meters;
                    if changed {
                        self.previous_meters = old;
                        self.meters_at = Instant::now()
                    }
                    let details = self.state.page() == Some(Page::Resources);
                    if details {
                        cx.emit(Event::Labels)
                    }
                    redraw = details || changed;
                }
                _ => {}
            }
        }
        self.flush(w, cx, redraw)
    }
    pub fn work(&mut self, id: u64, waiting: Waiting, w: &mut Window, cx: &mut Context<Self>) {
        let changed = self.state.work(millis(), id, waiting);
        self.flush(w, cx, changed)
    }
    pub fn prepared(
        &mut self,
        id: u64,
        result: Result<(), String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.state.prepared(millis(), id, result);
        self.flush(w, cx, changed)
    }
    fn flush(&mut self, w: &mut Window, cx: &mut Context<Self>, redraw: bool) {
        let counting = self.state.watch().state.countdown();
        if counting != self.countdown {
            self.countdown = counting;
            if counting {
                self.focus_modal(w, cx)
            } else if self.state.page().is_some() {
                self.close.focus(w, cx);
            } else {
                self.restore(w, cx);
                cx.emit(Event::Closed)
            }
        }
        for output in self.state.take() {
            let event = match output {
                Output::Request { id, method, args } => {
                    self.requests.insert(id, method);
                    Event::Request { id, method, args }
                }
                Output::Warning(e) => Event::Warning(e),
                Output::PrepareShutdown { id } => Event::PrepareShutdown { id },
                Output::CheckWork { id, running } => Event::CheckWork { id, running },
                Output::Notify => Event::Request {
                    id: 0,
                    method: "desktop_notification",
                    args: json!({"notice":{"kind":"shutdown","tag":format!("shutdown:{}",new_id())}}),
                },
            };
            cx.emit(event)
        }
        self.wake(w, cx);
        if redraw {
            cx.notify()
        }
    }
    fn wake(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let now = millis();
        let refresh = self.shown
            && !self.countdown
            && self.state.page() == Some(Page::Reservations)
            && self.detail.selected.is_none()
            && !self.sections.is_empty();
        let clock = refresh.then_some(now + 1000 - now % 1000);
        let Some(at) = self.state.due().into_iter().chain(clock).min() else {
            self.timer = None;
            return;
        };
        if self.timer.as_ref().is_some_and(|(active, _)| *active == at) {
            return;
        }
        let timer = cx
            .background_executor()
            .timer(Duration::from_millis(at.saturating_sub(now)));
        let task = cx.spawn_in(w, async move |weak, app| {
            timer.await;
            let _ = weak.update_in(app, |s, w, cx| {
                if s.timer.as_ref().is_none_or(|(due, _)| *due != at) {
                    return;
                }
                if let Some((_, task)) = s.timer.take() {
                    task.detach()
                }
                let now = millis();
                let changed = s.state.tick(now);
                if changed {
                    s.project(cx)
                }
                s.flush(w, cx, changed || clock.is_some_and(|t| now >= t))
            });
        });
        self.timer = Some((at, task))
    }
    fn focus_modal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.previous.is_none() {
            self.previous = w.focused(cx)
        }
        self.close.focus(w, cx);
        self.opened = Instant::now();
    }
    fn restore(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.previous.take() {
            previous.focus(w, cx)
        }
    }
    pub fn show(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if !self.available() || self.countdown || page == Page::Resources && !self.desktop() {
            return;
        }
        self.detail = Default::default();
        self.scroll.set_offset(Point::default());
        self.focus_modal(w, cx);
        self.state.show(millis(), Some(page));
        if page == Page::Reservations {
            self.zone = studio_usage::device_zone();
            self.sections = self.state.visible().sections(|instant| self.time(instant));
        }
        self.flush(w, cx, true);
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.countdown {
            self.state.cancel();
            self.flush(w, cx, true);
            return;
        }
        if !self.open() {
            return;
        }
        self.picker.update(cx, |p, cx| p.dismiss(cx));
        self.detail = Detail::default();
        self.sections.clear();
        self.state.show(millis(), None);
        self.restore(w, cx);
        cx.emit(Event::Closed);
        cx.emit(Event::Labels);
        self.flush(w, cx, true)
    }
    fn chat(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.countdown || !self.names.opens(id) {
            return;
        }
        self.close(w, cx);
        cx.emit(Event::OpenChat(id.into()))
    }
    pub fn toggle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.state.toggle();
        self.flush(w, cx, true)
    }
    fn toggle_detail(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.detail.shown.remove(key) {
            self.detail.shown.insert(key.into());
        }
        cx.notify()
    }
    fn selected(&self) -> Option<(usize, &pc::Record)> {
        let key = self.detail.selected.as_deref()?;
        self.state
            .history()?
            .reservations
            .iter()
            .enumerate()
            .find(|(_, r)| r.key() == key)
    }
    fn select(&mut self, key: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.detail.selected.is_none() {
            self.detail.before = self.scroll.offset()
        }
        self.detail.selected = Some(key);
        self.scroll.set_offset(Point::default());
        self.close.focus(w, cx);
        self.flush(w, cx, true)
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.detail.selected = None;
        self.scroll.set_offset(self.detail.before);
        self.close.focus(w, cx);
        self.flush(w, cx, true)
    }
    fn time(&self, ms: u64) -> String {
        self.local(ms)
            .map(|ts| self.dates.zoned(&ts, DateStyle::PaddedTime))
            .unwrap_or_default()
    }

    fn local(&self, ms: u64) -> Option<jiff::Zoned> {
        jiff::Timestamp::from_millisecond(ms.try_into().ok()?)
            .ok()
            .map(|ts| ts.to_zoned(self.zone.clone()))
    }
}
