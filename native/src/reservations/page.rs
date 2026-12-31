//! What runs, waits and was measured on this computer, as the page Computer of Usage has it: a line for
//! each build, test and measurement under way, what waits for one of them, and those its history kept,
//! each of which opens.
use super::{
    active::{Kind, turn_note, work_kind},
    history::{History, Record, TurnRecord, totals},
    hold::slot_reason,
    record, title,
    words::{self, plain, plural, short_label},
};
use crate::{
    format::{self, Look, Millis},
    kit::{Child, El, el, icon, time},
    model::{
        HasModel,
        nav::Awaited,
        reservations::{Phase, Reservation, Reservations, Scope, Snapshot, Train, Turn},
    },
    sidebar,
};
use gpui_kit::{App, AppContext as _, Context, Entity, IntoElement, Render, SharedString, Window};
use serde_json::{json, value::RawValue};
use std::{collections::HashSet, rc::Rc};

/// A list that shows its first ones until all of it is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum List {
    Records,
    Turns,
}

impl List {
    fn first(self) -> usize {
        match self {
            Self::Records => 8,
            Self::Turns => 4,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Records => "records",
            Self::Turns => "turns",
        }
    }
}

pub struct Kept {
    history: Rc<History>,
    loaded: bool,
    failed: bool,
    /// When the history was read, which days are named from.
    read_at: Millis,
    /// The lists that show all they have.
    all: HashSet<List>,
    /// What is reserved or held now: once one of these ends, it joins the history.
    held: Vec<SharedString>,
    /// Whether its page shows, and whether something ended since the history was read while it did not.
    shown: bool,
    is_old: bool,
    /// Its page shows with the first reading.
    first: Option<Awaited>,
}

/// What of now goes into the history as it ends.
fn held(standing: &Entity<Reservations>, cx: &App) -> Vec<SharedString> {
    let now = standing.read(cx).now();
    let reservations = now.reservations.iter();
    let reservations = reservations.map(|one| format!("{}:{}", one.asked_at, one.id).into());
    let turns = now.turns.iter().map(|turn| turn.id.clone());
    reservations.chain(turns).collect()
}

/// A label with its command as code, as one line says it.
pub(super) fn label(label: &str) -> Vec<Child> {
    let short = short_label(label);
    let parts = words::parts(&short).map(|(part, code)| match code {
        true => el("code").child(part.to_owned()).into(),
        false => part.to_owned().into(),
    });
    parts.collect()
}

/// The name of a line: a command alone is the line itself, in which no other letters stand.
fn named(mut says: Vec<Child>) -> El {
    let name = el("span.name");
    match says.as_slice() {
        [Child::El(_)] => name.children(says.pop()),
        _ => name.child(el("span").children(says)),
    }
}

/// A line: what it is, a few words under that, and what stands at its end.
pub(super) struct Line {
    sign: El,
    name: Vec<Child>,
    says: String,
    under: String,
    stands: &'static str,
    since: Option<String>,
    chat: Option<SharedString>,
    /// What can be done with it, in place of its time.
    act: Option<El>,
}

impl Line {
    fn new(sign: El, says: &str, under: impl Into<String>) -> Self {
        Self {
            sign,
            name: label(says),
            says: plain(says),
            under: under.into(),
            stands: "",
            since: None,
            chat: None,
            act: None,
        }
    }

    fn stands(mut self, stands: &'static str) -> Self {
        self.stands = stands;
        self
    }

    fn of(mut self, chat: &SharedString) -> Self {
        self.chat = Some(chat.clone());
        self
    }

    /// Goes on since `at`, counted on while it shows.
    fn since(mut self, at: Option<Millis>, cx: &mut App) -> Self {
        self.since = at.map(|at| time((cx.clock() - at).max(0) as f64 / 1000.));
        self
    }

    /// Draws it, known by `key`: a press opens its chat, where that is there.
    fn draw(self, key: impl Into<SharedString>, cx: &App) -> El {
        let row = |chat: &SharedString| cx.model().workspace.read(cx).row(chat).is_some();
        let chat = self.chat.filter(row);
        let says = [&self.says, &self.under, self.stands].map(ToString::to_string);
        let says = says.into_iter().chain(self.since.clone());
        let says = says
            .filter(|part: &String| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let name = named(self.name).child(el("small").child(self.under));
        // One that can be done something with is no button itself.
        let chat = chat.filter(|_| self.act.is_none());
        let line = match &chat {
            Some(_) => el("button.line"),
            None => el("div.line").role("listitem"),
        };
        let since = self.since.filter(|_| self.act.is_none());
        let line = line
            .key(key.into())
            .says(says)
            .child(self.sign)
            .child(name)
            .children((!self.stands.is_empty()).then(|| el("span.nums").child(self.stands)))
            .children(since.map(|since| el("time").child(since)))
            .children(self.act);
        match chat {
            Some(chat) => line.press(move |_, _, cx| sidebar::open(&chat, cx)),
            None => line,
        }
    }
}

fn sign(name: &str) -> El {
    icon(name, 16.)
}

/// A named reservation as a line has it.
pub(super) fn turn_name(name: &str, landing: bool) -> String {
    match name.strip_prefix("the landing of ").filter(|_| landing) {
        Some(repository) => format!("Landing of {repository}"),
        None => name.to_owned(),
    }
}

/// What the measurement of `reservation` waits for or means for other chats.
fn state(reservation: &Reservation) -> String {
    let held = match reservation.scope {
        Scope::Gpu => "other chats’ games, editors and browser tests wait",
        Scope::Computer => "other chats’ new commands wait",
    };
    match (reservation.phase, reservation.holds_at) {
        (Phase::Open, _) => {
            let about = reservation.minutes.filter(|minutes| *minutes > 0.);
            let about = about.map(|minutes| format!(", about {} minutes", minutes.round()));
            format!("{held}{}", about.unwrap_or_default())
        }
        (Phase::Draining, _) => format!("{held} until what they run ends"),
        (Phase::Queued, _) => "after the one before it".into(),
        (Phase::Lull, Some(at)) => {
            format!(
                "waits until nothing heavy runs, or until {}",
                words::clock(at)
            )
        }
        (Phase::Lull, None) => "waits until nothing heavy runs".into(),
    }
}

fn computer(now: &Snapshot, cx: &mut App) -> Vec<El> {
    let mut lines = Vec::new();
    for reservation in &now.reservations {
        let whose = title(&reservation.conversation_id, cx);
        let measures = reservation.phase == Phase::Open;
        let under = format!("{whose}, {}", state(reservation));
        let line = Line::new(sign("gauge"), &reservation.purpose, under)
            .stands(if measures { "Measures" } else { "Waits" })
            .of(&reservation.conversation_id)
            .since(
                Some(reservation.opened_at.unwrap_or(reservation.asked_at)),
                cx,
            );
        lines.push(line.draw(format!("pc/{}", reservation.id), cx));
        let blockers = reservation
            .waiting_for
            .iter()
            .enumerate()
            .filter(|_| !measures);
        for (at, blocker) in blockers {
            let whose = title(&blocker.conversation_id, cx);
            let (says, under) = match blocker.hand_over {
                true => (
                    whose.to_string(),
                    "asked to hand over what it holds".to_owned(),
                ),
                false => (
                    blocker.label.to_string(),
                    format!("{whose}, the measurement waits for it"),
                ),
            };
            let line = Line::new(sign("activity"), &says, under)
                .stands("Runs")
                .of(&blocker.conversation_id)
                .since(blocker.since, cx);
            lines.push(line.draw(format!("pc/{}/blocker/{at}", reservation.id), cx));
        }
    }
    // Earliest first, each with what it asked to run where that is told.
    let told: Vec<(SharedString, Option<SharedString>, Option<Millis>)> = match now.waits.is_empty()
    {
        true => now
            .waiting
            .iter()
            .map(|chat| (chat.clone(), None, None))
            .collect(),
        false => {
            let waits = now.waits.iter();
            let waits = waits.map(|own| {
                (
                    own.conversation_id.clone(),
                    own.label.clone(),
                    Some(own.since),
                )
            });
            waits.collect()
        }
    };
    for (at, (chat, label, since)) in told.into_iter().enumerate() {
        let whose = title(&chat, cx);
        let (says, under) = match label {
            Some(label) => (label, format!("{whose}, waits for the measurement")),
            None => (whose, "waits for the measurement".to_owned()),
        };
        let line = Line::new(sidebar::waiting(), &says, under)
            .of(&chat)
            .since(since, cx);
        lines.push(line.draw(format!("pc/wait/{at}"), cx));
    }
    lines
}

fn builds(now: &Snapshot, cx: &mut App) -> Vec<El> {
    let mut lines = Vec::new();
    for (at, work) in now.works.iter().enumerate() {
        let glyph = match work_kind(work) {
            Kind::Tests => "flask-conical",
            Kind::Game => "gamepad-2",
            _ => "hammer",
        };
        let whose = title(&work.conversation_id, cx);
        // A merge train's name says what it runs.
        let (says, whose) = match words::is_train(&work.conversation_id) {
            true => (whose, SharedString::default()),
            false => (work.label.clone(), whose),
        };
        let size = work.bytes.filter(|size| *size > 0);
        let size = size.map(|size| format!("{} set aside", format::bytes(size)));
        let under = [Some(whose.to_string()), size].into_iter().flatten();
        let under: Vec<String> = under.filter(|part| !part.is_empty()).collect();
        let line = Line::new(sign(glyph), &says, under.join(", "))
            .stands("Runs")
            .of(&work.conversation_id)
            .since(Some(work.since), cx);
        lines.push(line.draw(format!("pc/work/{at}"), cx));
    }
    // Then the builds none of them stands for, such as one outside Agent Studio.
    for (at, build) in now
        .builds
        .iter()
        .flat_map(|builds| &builds.running)
        .enumerate()
    {
        let chat = build.conversation_id.as_ref();
        let told = |chat: &SharedString| now.works.iter().any(|work| work.conversation_id == *chat);
        if build.in_heavy || chat.is_some_and(told) {
            continue;
        }
        let whose = chat.map(|chat| title(chat, cx)).unwrap_or_default();
        let mut line = Line::new(sign("hammer"), &build.label, whose).stands("Runs");
        line.chat = chat.cloned();
        lines.push(line.draw(format!("pc/build/{at}"), cx));
    }
    // And what else has a place among the heavy work: tests, checks and what hides in scripts.
    for (at, one) in now
        .heavy
        .iter()
        .flat_map(|heavy| &heavy.running)
        .enumerate()
    {
        let chat = one.conversation_id.as_ref();
        let told = |chat: &SharedString| {
            let mut works = now.works.iter();
            works.any(|work| work.conversation_id == *chat && work.label == one.label)
        };
        if chat.is_some_and(told) {
            continue;
        }
        let whose = chat.map(|chat| title(chat, cx)).unwrap_or_default();
        let mut line = Line::new(sign("cpu"), &one.label, whose)
            .stands("Runs")
            .since(one.since, cx);
        line.chat = chat.cloned();
        lines.push(line.draw(format!("pc/heavy/{at}"), cx));
    }
    for (at, slot) in now.slots.iter().enumerate() {
        let whose = title(&slot.conversation_id, cx);
        let why = match slot.granted {
            true => Some("room is kept for it".to_owned()),
            false => slot_reason(slot, now),
        };
        let why = why.unwrap_or_else(|| "waits for a build slot".into());
        let mut line = Line::new(
            sidebar::waiting(),
            &slot.label,
            format!("{whose}, {}", begins_small(&why)),
        )
        .of(&slot.conversation_id)
        .since(Some(slot.since), cx);
        let act = super::run_slot_now(slot, format!("pc/slot/{at}/run"), cx);
        line.act = act.map(|act| act.class("small"));
        lines.push(line.draw(format!("pc/slot/{at}"), cx));
    }
    lines
}

/// What memory another build may take beside those that run, while any waits.
pub(super) fn free_for_builds(now: &Snapshot) -> Option<String> {
    let free = match now.builds.as_ref()?.available? {
        0 => "No memory".into(),
        free => format::bytes(free),
    };
    Some(format!("{free} free for more builds"))
}

/// `text` as it goes on after a comma.
fn begins_small(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_lowercase);
    first.chain(letters).collect()
}

fn turns(turns: &[Turn], cx: &mut App) -> Vec<El> {
    let mut lines = Vec::new();
    for turn in turns {
        let whose = title(&turn.conversation_id, cx);
        let name = turn_name(&turn.name, turn.landing);
        let note = turn_note(turn, cx.clock()).map(|note| format!(", {}", begins_small(&note)));
        let under = format!("{whose}, {}{}", turn.purpose, note.unwrap_or_default());
        let line = match turn.granted_at {
            Some(_) => Line::new(sign("git-merge"), &name, under).stands("Holds it"),
            None => Line::new(sidebar::waiting(), &name, under),
        };
        let line = line
            .of(&turn.conversation_id)
            .since(Some(turn.granted_at.unwrap_or(turn.asked_at)), cx);
        lines.push(line.draw(format!("pc/turn/{}", turn.id), cx));
    }
    lines
}

fn train(train: &Train, cx: &mut App) -> Vec<El> {
    let mut lines = Vec::new();
    for car in &train.cars {
        let whose = title(&car.conversation_id, cx);
        let says = format!("`{}` {}", car.branch, car.purpose);
        let under = match car.riding {
            true => format!("{whose}, on the merge train of {}", train.repository),
            false => format!(
                "{whose}, waits for the next merge train of {}",
                train.repository
            ),
        };
        let line = match car.riding {
            true => Line::new(sign("git-merge"), &says, under).stands("Lands"),
            false => Line::new(sidebar::waiting(), &says, under),
        };
        let since = if car.riding {
            train.started_at
        } else {
            Some(car.queued_at)
        };
        let line = line.of(&car.conversation_id).since(since, cx);
        lines.push(line.draw(format!("pc/car/{}", car.id), cx));
    }
    lines
}

impl Kept {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let standing = cx.model().reservations.clone();
        cx.observe(&standing, |this, standing, cx| {
            let held = held(&standing, cx);
            if held != this.held && !std::mem::replace(&mut this.held, held).is_empty() {
                match this.shown {
                    true => this.load(cx),
                    false => this.is_old = true,
                }
            }
            cx.notify();
        })
        .detach();
        let mut this = Self {
            history: Rc::default(),
            loaded: false,
            failed: false,
            read_at: 0,
            all: HashSet::new(),
            held: held(&standing, cx),
            shown: true,
            is_old: false,
            first: Some(
                cx.model()
                    .nav
                    .clone()
                    .update(cx, |nav, _| nav.awaits_first()),
            ),
        };
        this.load(cx);
        this
    }

    /// Its page shows, or shows no more. What ended meanwhile is read as it shows again.
    pub fn shows(&mut self, shows: bool, cx: &mut Context<Self>) {
        self.shown = shows;
        if shows && self.is_old {
            self.load(cx);
        }
    }

    /// Reads the history this computer kept.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.read_at = cx.now();
        self.is_old = false;
        let client = cx.model().client.clone();
        let lines = client.call::<Vec<Box<RawValue>>>("pc_history", json!({}));
        let (nav, first) = (cx.model().nav.clone(), self.first.take());
        cx.spawn(async move |this, cx| {
            let read = match lines.await {
                Ok(lines) => {
                    let read = cx.background_spawn(async move { History::read(&lines) });
                    Some(read.await)
                }
                Err(_) => None,
            };
            let _ = this.update(cx, |this, cx| {
                this.loaded = true;
                this.failed = read.is_none();
                if let Some(history) = read {
                    this.history = Rc::new(history);
                }
                cx.notify();
            });
            if let Some(first) = first {
                nav.update(cx, |nav, cx| nav.arrived(first, cx));
            }
        })
        .detach();
    }

    /// Everything held, run or waited for now.
    fn live(now: &Snapshot, cx: &mut App) -> Vec<El> {
        let mut lines = computer(now, cx);
        lines.extend(builds(now, cx));
        lines.extend(turns(&now.turns, cx));
        for own in &now.trains {
            lines.extend(train(own, cx));
        }
        lines
    }

    /// Shows all of a list, or its first ones again.
    fn more(&self, list: List, count: usize, cx: &Context<Self>) -> Option<El> {
        let all = self.all.contains(&list);
        let label = if all {
            "Show fewer".into()
        } else {
            format!("Show all {count}")
        };
        let own = cx.weak_entity();
        (count > list.first()).then(|| {
            let more = el("button.soft.small")
                .key(SharedString::from(format!("pc/{}/more", list.id())))
                .expanded(all)
                .child(label)
                .press(move |_, _, cx| {
                    let _ = own.update(cx, |own, cx| {
                        if !own.all.remove(&list) {
                            own.all.insert(list);
                        }
                        cx.notify();
                    });
                });
            el("div.acts").child(more)
        })
    }

    fn shown(&self, list: List, count: usize) -> usize {
        match self.all.contains(&list) {
            true => count,
            false => count.min(list.first()),
        }
    }

    fn record(&self, at: usize, record: &Record, cx: &App) -> El {
        let beside = match record.contaminated {
            Some(true) => ", other work ran beside it",
            Some(false) => ", nothing ran beside it",
            None => ", never opened",
        };
        let when = when(record.asked_at, self.read_at);
        let whose = title(&record.conversation_id, cx);
        let does = if record.window_ms.is_some() {
            "Measured"
        } else {
            "Waited"
        };
        let took = time(record.window_ms.unwrap_or(record.waited()) as f64 / 1000.);
        let says = format!(
            "{}, {whose}, {when}{beside}, {does}, {took}",
            record.purpose
        );
        let history = self.history.clone();
        let read_at = self.read_at;
        el("button.line")
            .key(SharedString::from(format!("record/{at}")))
            .says(says)
            .title(whose)
            .child(sign("gauge"))
            .child(
                named(label(&record.purpose)).child(el("small").child(format!("{when}{beside}"))),
            )
            .child(el("span.nums").child(does))
            .child(el("time").child(took))
            .press(move |_, window, cx| record::open(history.clone(), at, read_at, window, cx))
    }

    fn turn(&self, at: usize, turn: &TurnRecord, cx: &App) -> El {
        let whose = title(&turn.conversation_id, cx);
        let waited = Some(turn.waited_ms).filter(|ms| *ms >= 1000);
        let waited = waited.map(|ms| format!("waited {}", time(ms as f64 / 1000.)));
        let when = Some(when(turn.asked_at, self.read_at));
        let end = turn.end().map(ToOwned::to_owned);
        let said = [
            Some(whose.to_string()),
            Some(turn.purpose.to_string()),
            when,
            waited,
            end,
        ];
        let under = said.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let mut line = Line::new(
            sign("git-merge"),
            &turn_name(&turn.name, turn.landing),
            under,
        );
        if let Some(held) = turn.held_ms {
            line = line.stands("Held");
            line.since = Some(time(held as f64 / 1000.));
        }
        line.of(&turn.conversation_id)
            .draw(format!("turn/{at}"), cx)
    }

    /// What its reservations took together.
    fn together(&self) -> Option<String> {
        let totals = totals(&self.history.records);
        if totals.count < 2 {
            return None;
        }
        let took = |ms: Millis| time(ms as f64 / 1000.);
        let mut says = vec![
            format!(
                "{}, {} in all",
                plural(totals.count, "measurement", "measurements"),
                took(totals.measured)
            ),
            format!("{} beside other work", totals.contaminated),
            format!("waited {}", took(totals.waited)),
        ];
        if totals.held > 0 {
            says.push(format!(
                "other chats waited {} with {}",
                took(totals.held),
                plural(totals.refused, "command", "commands")
            ));
        }
        Some(says.join(", "))
    }
}

/// The day and time of `at`, told `now`.
pub(super) fn when(at: Millis, now: Millis) -> String {
    format!(
        "{} {}",
        format::day(at, now),
        format::time(at, Look::Time24)
    )
}

impl Render for Kept {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.model().reservations.read(cx).now().clone();
        let live = Self::live(&now, cx);
        let history = self.history.clone();
        let records = &history.records[..self.shown(List::Records, history.records.len())];
        let records: Vec<El> = records
            .iter()
            .enumerate()
            .map(|(at, own)| self.record(at, own, cx))
            .collect();
        let turns = &history.turns[..self.shown(List::Turns, history.turns.len())];
        let turns: Vec<El> = turns
            .iter()
            .enumerate()
            .map(|(at, own)| self.turn(at, own, cx))
            .collect();
        let none = live.is_empty() && records.is_empty() && turns.is_empty() && self.loaded;
        let none = match self.failed {
            true => Some("The history could not be read."),
            false => none.then_some("Nothing runs now."),
        };
        let head = el("h4").child("Builds, tests and measurements");
        let free = free_for_builds(&now);
        let says: Vec<String> = free.into_iter().chain(self.together()).collect();
        let head = match says.is_empty() {
            true => head,
            false => head.key("pc/all").title(says.join("\n")),
        };
        el("div.sections")
            .key("reservations")
            .child(head)
            .children(live)
            .children(records)
            .children(self.more(List::Records, history.records.len(), cx))
            .children(turns)
            .children(self.more(List::Turns, history.turns.len(), cx))
            .children(none.map(|says| el("p.none").child(says)))
    }
}
