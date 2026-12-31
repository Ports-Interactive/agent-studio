//! Where the time of the chat went and what it cost, then that of one of its replies: its time in order
//! with the steps of its plan, each call under the time it ran in, and what it used. All else that is
//! known of either, by kind and by command, is a press away.
use super::Of;
use crate::{
    format::{self, Millis},
    frame,
    kit::{self, Child, El, el, ib_of, icon, many, tabs, time},
    model::{ActivityStatus, HasModel, Message, Tool},
    usage::{
        self,
        time::{
            kinds::{Family, Kind},
            reading::note_label,
            reads::Reads,
            report::{Call, Report},
            words,
        },
    },
    work::{action, outcome, plan, visual},
};
use gpui_kit::{
    App, Bounds, ClipboardItem, ElementId, Entity, InteractiveElement as _, MouseMoveEvent, Pixels,
    SharedString, StatefulInteractiveElement as _, Window, px,
};
use std::{cell::Cell, collections::HashSet, rc::Rc};

/// How many calls of a reply show under its time until all of them are asked for, and how many rows a
/// list has.
const CALLS: usize = 40;
const ROWS: usize = 5;
/// How many rows of each list a copy has.
const COPIED_ROWS: usize = 20;

#[derive(Default)]
pub struct Shows {
    /// The reply its reader went to with the arrows, and from which it was that they were shown first.
    reply: Option<[SharedString; 2]>,
    /// What is told of besides, by the name of the list.
    open: HashSet<&'static str>,
    reads: Option<Entity<Reads>>,
}

/// The colors of the time in the sheets.
fn class(family: Family) -> &'static str {
    match family {
        Family::Model => "t1",
        Family::Reading => "t5",
        Family::Work => "t2",
        Family::Hold => "t3",
        Family::Overhead | Family::Unknown => "t4",
    }
}

/// The time of some replies by who spent it: the model, reading, commands, waiting, and the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent([f64; 5]);

impl Spent {
    const NAMES: [&'static str; 5] = ["Model", "Reading", "Commands", "Waiting", "The rest"];
    const CLASSES: [&'static str; 5] = ["t1", "t5", "t2", "t3", "t4"];

    fn add(&mut self, family: Family, ms: f64) {
        let at = match family {
            Family::Model => 0,
            Family::Reading => 1,
            Family::Work => 2,
            Family::Hold => 3,
            Family::Overhead | Family::Unknown => 4,
        };
        self.0[at] += ms;
    }

    /// What went by of `message`, a running one's up to `now`.
    fn count(&mut self, message: &Message, now: Millis) {
        let mut known = 0.;
        if let Some(spent) = message.time() {
            for (kind, ms) in &spent.spent {
                self.add(Kind::of(kind).family(), *ms as f64);
                known += *ms as f64;
            }
        }
        let all = match message.is_running() {
            true => format::parse(&message.created_at).map(|began| (now - began) as f64),
            false => message.duration_ms,
        };
        let rest = all.unwrap_or(0.) - known;
        if rest <= 0. {
            return;
        }
        // What a running reply has yet to report is what it does now.
        let family = match message.is_running() {
            true => running(message).map_or(Family::Model, family),
            false if known > 0. => return,
            false => Family::Unknown,
        };
        self.add(family, rest);
    }

    pub fn of(messages: &[Message], now: Millis) -> Self {
        let mut spent = Self::default();
        for message in messages.iter().filter(|message| message.is_reply()) {
            spent.count(message, now);
        }
        spent
    }

    /// In milliseconds.
    pub fn all(&self) -> f64 {
        self.0.iter().sum()
    }

    fn shares(&self) -> impl Iterator<Item = (&'static str, &'static str, f64, f64)> + '_ {
        let all = self.all().max(1.);
        (0..self.0.len()).map(move |at| {
            (
                Self::NAMES[at],
                Self::CLASSES[at],
                self.0[at],
                self.0[at] / all * 100.,
            )
        })
    }
}

/// The call a reply is at, by its last one.
fn running(message: &Message) -> Option<&Tool> {
    let last = message.tools().next_back();
    last.filter(|tool| tool.status == ActivityStatus::Running)
}

/// Whose time a call of a reply takes.
fn family(tool: &Tool) -> Family {
    match tool.operation.as_deref() {
        Some("pcWait" | "workflowWait") => Family::Hold,
        _ if tool.act().is_some() => Family::Reading,
        _ => Family::Work,
    }
}

/// The time by who spent it, as one bar, which is empty while none is known.
pub fn split(spent: &Spent, tall: bool) -> El {
    let says = spent
        .shares()
        .map(|(name, _, _, share)| format!("{name} {}%", share.round()));
    let says: Vec<String> = says.collect();
    let bar = el("div.split").class_if(tall, "tall");
    if spent.all() <= 0. {
        return bar;
    }
    bar.title(says.join(", "))
        .children(spent.shares().map(|(_, class, _, share)| {
            el("i")
                .class(class)
                .style(format!("flex:{}", share.max(0.5)))
        }))
}

/// The small instrument that sums it up.
pub fn tile(of: &Of, cx: &mut App) -> Vec<Child> {
    let now = if of.runs(cx) {
        cx.clock()
    } else {
        format::now()
    };
    let chat = of.chat.read(cx);
    let spent = Spent::of(&chat.messages, now);
    let cost = usage::chat_cost(chat);
    let took = time(spent.all() / 1000.);
    // The seconds say nothing beside minutes.
    let took = match took.split_once("m ") {
        Some((minutes, _)) if !minutes.contains('h') => format!("{minutes}m"),
        _ => took,
    };
    vec![
        el("small").child("Time").into(),
        el("b").child(took).into(),
        split(&spent, false).into(),
        el("small").children(cost).into(),
    ]
}

/// A reply's time in order: what each stretch went to, as its computer recorded that and from there on as
/// its calls tell, and where the steps of its plan began. In milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub parts: Vec<(Family, f64, f64)>,
    pub steps: Vec<f64>,
    pub took: f64,
}

impl Line {
    pub fn of(message: &Message, now: Millis) -> Self {
        let took = match message.is_running() {
            true => format::parse(&message.created_at).map(|began| (now - began) as f64),
            false => message.duration_ms,
        };
        let mut line = Self {
            took: took.unwrap_or(0.).max(1.),
            ..Self::default()
        };
        let took = line.took;
        let mut add = |family: Family, from: f64, to: f64| {
            let to = to.min(took);
            if to <= from {
                return;
            }
            match line.parts.last_mut() {
                Some((last, _, end)) if *last == family && from <= *end + 1. => *end = to,
                _ => line.parts.push((family, from, to)),
            }
        };
        let spent = message.time();
        let mut at = 0.;
        if let Some(timeline) = spent.and_then(|spent| spent.timeline.as_ref()) {
            for run in timeline.runs.as_chunks::<2>().0 {
                let kind = timeline.kinds.get(run[0] as usize);
                let family = kind.map_or(Family::Unknown, |kind| Kind::of(kind).family());
                let to = at + run[1] as f64;
                add(family, at, to);
                at = to;
            }
        }
        if at < took {
            let calls = message.tools().filter(|tool| tool.parent_id.is_none());
            let mut calls: Vec<(Family, f64, f64)> = calls
                .filter_map(|tool| {
                    let from = tool.start_ms? as f64;
                    let runs = tool.status == ActivityStatus::Running && message.is_running();
                    let to = if runs {
                        took
                    } else {
                        from + tool.elapsed_ms? as f64
                    };
                    (to > at).then_some((family(tool), from.max(at), to))
                })
                .collect();
            // Of one that ended without a word of its time nobody knows.
            let between = match spent.is_none() && calls.is_empty() && !message.is_running() {
                true => Family::Unknown,
                false => Family::Model,
            };
            calls.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (family, from, to) in calls {
                add(between, at, from);
                add(family, from.max(at), to);
                at = at.max(to);
            }
            add(between, at, took);
        }
        let steps = spent
            .and_then(|spent| spent.steps.as_ref())
            .into_iter()
            .flatten();
        let steps = steps.filter(|step| step.title.is_some() && step.at > 0);
        line.steps = steps.map(|step| step.at as f64).collect();
        line
    }
}

/// How long a bar is of what is still growing: it goes on to the next of these.
const SCALES: [f64; 15] = [
    60., 90., 120., 180., 300., 420., 600., 900., 1200., 1800., 2700., 3600., 5400., 7200., 14400.,
];

type Goes = Rc<dyn Fn(f64, &mut Window, &mut App)>;
type Said = Rc<dyn Fn(f64, &App) -> String>;

/// A reply's time as a bar.
pub struct Bar<'a> {
    id: SharedString,
    line: &'a Line,
    scale: Option<f64>,
    tall: bool,
    view: Option<Option<[f64; 2]>>,
    leads: Option<(Said, Goes)>,
}

/// The time `line` as a bar, as long as the next round time.
pub fn bar(id: impl Into<SharedString>, line: &Line) -> Bar<'_> {
    Bar {
        id: id.into(),
        line,
        scale: None,
        tall: false,
        view: None,
        leads: None,
    }
}

/// How long a bar is that holds so many milliseconds: it grows in steps, so that what stands on it does
/// not move with every second.
pub fn scale_of(took: f64) -> f64 {
    let mut scales = SCALES.iter().map(|own| own * 1000.);
    scales
        .find(|own| *own >= took * 1.04)
        .unwrap_or(took.max(1.))
}

impl Bar<'_> {
    /// So many milliseconds long.
    pub fn scale(mut self, scale: f64) -> Self {
        self.scale = Some(scale);
        self
    }

    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    /// The part of the reply that is on screen, from and to so many milliseconds into it, where one is.
    pub fn view(mut self, view: Option<[f64; 2]>) -> Self {
        self.view = Some(view);
        self
    }

    /// A press leads to that moment of the reply, and the pointer is told what it did then.
    pub fn leads(
        mut self,
        said: impl Fn(f64, &App) -> String + 'static,
        goes: impl Fn(f64, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.leads = Some((Rc::new(said), Rc::new(goes)));
        self
    }

    pub fn draw(self, window: &mut Window, cx: &mut App) -> El {
        let took = self.line.took;
        let all = self.scale.unwrap_or_else(|| scale_of(took)).max(1.);
        let share = move |ms: f64| ms / all * 100.;
        let parts = self.line.parts.iter().map(|(family, from, to)| {
            let wide = share(to.min(took) - from).max(0.15);
            (class(*family), share(*from), wide)
        });
        let parts: Vec<(&'static str, f64, f64)> = parts.collect();
        let steps = self.line.steps.iter();
        let steps = steps.map(|at| el("u").style(format!("left:{}%", share(*at))));
        // It stands there whether anything is on screen or not: the parts would be drawn again as it comes and goes,
        // as rules may ask which of the children of a bar they are.
        let view = self.view.map(|view| match view {
            Some([from, to]) => {
                let wide = share(to - from).max(0.8);
                let shows = el("b.tb-view").attr("aria-current", "true");
                shows.style(format!("left:{}%;width:{wide}%", share(from)))
            }
            None => el("b.tb-view").style("display:none"),
        });
        let whole = el("div.tb").class_if(self.tall, "tb-tall");
        // A long reply has hundreds of parts, which stay as they are while what shows of it changes, or the pointer
        // goes along it.
        let of: Vec<_> = (parts.iter())
            .map(|(class, from, wide)| (*class, from.to_bits(), wide.to_bits()))
            .collect();
        let id = ElementId::from((ElementId::from(self.id.clone()), "line"));
        let line = kit::fills("time/line", id, of, move || {
            let parts = parts.iter().map(|(class, from, wide)| {
                let style = format!("left:{from}%;width:{wide}%");
                el("i").class(class).style(style)
            });
            el("span.tb-line").children(parts)
        });
        let line = el("span")
            .style("position:absolute;inset:0;display:flex")
            .child(line);
        let Some((said, goes)) = self.leads else {
            return whole
                .key(self.id)
                .child(line)
                .children(steps)
                .children(view);
        };
        let over = window.use_keyed_state(self.id.clone(), cx, |_, _| None::<f64>);
        let tip = (*over.read(cx)).map(|at| {
            let at = at.min(took);
            let along = share(at);
            // As far over to the left as it is along the bar, and no wider than that (window.css), it never leaves it.
            el("span.tb-tip")
                .key("time/said")
                .style(format!("left:{along}%;translate:-{along}% 0"))
                .child(el("b").child(time(at / 1000.)))
                .child(format!(" {}", said(at, cx)))
        });
        let lies: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let own = lies.clone();
        let (moves, leaves) = (over.clone(), over);
        whole
            .key(self.id)
            .role("button")
            .says("Go to a moment of this reply")
            .lies(move |bounds, _, _| own.set(bounds))
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                let own = lies.get();
                let along = (event.position.x - own.left()) / own.size.width.max(px(1.));
                let to = Some((f64::from(along) * all).clamp(0., took));
                moves.update(cx, |over, cx| {
                    if *over != to {
                        *over = to;
                        cx.notify();
                    }
                });
            })
            .on_hover(move |on, _, cx| {
                if !on {
                    leaves.update(cx, |over, cx| {
                        *over = None;
                        cx.notify();
                    });
                }
            })
            .press(move |press, window, cx| {
                let at = f64::from(press.along().unwrap_or(1.)) * all;
                goes(at.min(took), window, cx);
            })
            .child(line)
            .children(steps)
            .children(view)
            .children(tip)
    }
}

/// A call of a reply as its time shows it.
struct Ran {
    id: SharedString,
    says: String,
    whole: String,
    family: Family,
    from: f64,
    took: f64,
}

/// What a path or a command is called where there is little room.
fn short(text: &str) -> &str {
    let path = !text.contains(char::is_whitespace) && text.contains(['/', '\\']);
    match path {
        true => text.rsplit(['/', '\\']).next().unwrap_or(text),
        false => text.lines().next().unwrap_or_default(),
    }
}

/// The calls of the reply itself, in their order, and those of them alone that ran when that is known.
fn calls(message: &Message, folder: Option<&str>, took: f64) -> Vec<Ran> {
    let own = message.tools().filter(|tool| tool.parent_id.is_none());
    // What another chat wrote is nothing the reply did.
    let own = own.filter(|tool| !visual::does(tool, "receivedMessage"));
    let beside = action::Beside {
        folder,
        ..action::Beside::default()
    };
    own.filter_map(|tool| {
        let from = tool.start_ms? as f64;
        let runs = tool.status == ActivityStatus::Running && message.is_running();
        let ran = match runs {
            true => took - from,
            false => tool.elapsed_ms.unwrap_or(0) as f64,
        };
        let does = action::action(tool, outcome::of_tool(tool, message.status), &beside);
        let target = does.target.unwrap_or_default();
        // What a command is for, in its agent's words, says more than how it begins.
        let why = tool.detail.as_ref().filter(|_| tool.command.is_some());
        let why = why.filter(|why| !why.is_empty()).map(ToString::to_string);
        let does_what = || {
            format!("{} {}", does.verb, short(&target))
                .trim()
                .to_owned()
        };
        Some(Ran {
            id: tool.id.clone(),
            says: why.unwrap_or_else(does_what),
            whole: format!("{} {target}, {}", does.verb, time((ran / 1000.).max(1.))),
            family: family(tool),
            from,
            took: ran.max(1000.),
        })
    })
    .collect()
}

fn keyed(class: Option<&'static str>, name: impl Into<Child>, value: impl Into<Child>) -> El {
    let key = class.map(|class| el("i").class(class));
    el("div")
        .child(el("dt").children(key).child(name))
        .child(el("dd.nums").child(value))
}

/// Opens and closes the rest of what is known of the chat's time, or of a reply's.
fn more_line(of: &Of, name: &'static str, cx: &App) -> (bool, El) {
    let open = of.side.read(cx).time.open.contains(name);
    let side = of.side.clone();
    let line = el("button.quiet.turn-line")
        .key(SharedString::from(format!("time/more/{name}")))
        .expanded(open)
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .child("More of it")
        .press(move |_, _, cx| {
            super::Side::change(&side, cx, |side| {
                if !side.time.open.remove(name) {
                    side.time.open.insert(name);
                }
            });
        });
    (open, line)
}

/// A list of `rows`, a few of them until all are asked for.
fn listed(
    of: &Of,
    name: &'static str,
    title: impl Into<Child>,
    rows: Vec<El>,
    cx: &App,
) -> Vec<Child> {
    if rows.is_empty() {
        return Vec::new();
    }
    let count = rows.len();
    let few = shown(of, name, count, cx);
    let list = el("dl").children(rows.into_iter().take(few));
    let all: Vec<Child> = vec![el("h4").child(title).into(), list.into()];
    all.into_iter()
        .chain(rest_of(of, name, count, cx).map(Child::from))
        .collect()
}

/// How many of the `count` in the list `name` show.
fn shown(of: &Of, name: &'static str, count: usize, cx: &App) -> usize {
    match of.side.read(cx).time.open.contains(name) {
        true => count,
        false => count.min(ROWS),
    }
}

/// What shows the rest of the list `name`, or a few of it again.
fn rest_of(of: &Of, name: &'static str, count: usize, cx: &App) -> Option<El> {
    let whole = of.side.read(cx).time.open.contains(name);
    let says = match whole {
        true => "Show less".into(),
        false => format!("Show {} more", count.saturating_sub(ROWS)),
    };
    let more = el("button.quiet.crew-more")
        .key(SharedString::from(format!("time/all/{name}")))
        .expanded(whole)
        .child(says)
        .press(turns(of, name));
    (count > ROWS).then_some(more)
}

/// Opens and closes what is called `name`.
fn turn(side: &Entity<super::Side>, name: &'static str, cx: &mut App) {
    super::Side::change(side, cx, |side| {
        if !side.time.open.remove(name) {
            side.time.open.insert(name);
        }
    });
}

fn turns(of: &Of, name: &'static str) -> impl Fn(&kit::Press, &mut Window, &mut App) + 'static {
    let side = of.side.clone();
    move |_, _, cx| turn(&side, name, cx)
}

/// What a call is called among others: with what it was about, where its title is no more than what its
/// tool does.
fn called(call: &Call) -> SharedString {
    const DOES: [&str; 16] = [
        "Read",
        "Search",
        "List",
        "Check Git",
        "Read file",
        "Read skill file",
        "View image",
        "Write",
        "Edit",
        "MultiEdit",
        "NotebookEdit",
        "Edit files",
        "Find files",
        "Search file contents",
        "Web search",
        "Open web page",
    ];
    match &call.detail {
        Some(detail) if DOES.contains(&call.title.as_ref()) => {
            format!("{} {detail}", call.title).into()
        }
        _ => call.title.clone(),
    }
}

fn call_row(call: &Call) -> El {
    let times = words::times(call);
    let name = el("span").child(called(call));
    let name = match call.hint.clone().or(call.detail.clone()) {
        Some(hint) => name.title(hint),
        None => name,
    };
    let small = (!times.is_empty()).then(|| el("small").child(format!(" {times}")));
    let name = el("span.name").child(name).children(small);
    keyed(None, name, time(call.ms / 1000.))
}

/// The names of a report's lists, of the whole chat and of a reply.
const OF_CHAT: [&str; 8] = [
    "c-kinds",
    "c-steps",
    "c-notes",
    "c-agents",
    "c-reading",
    "c-commands",
    "c-ran",
    "c-written",
];
const OF_REPLY: [&str; 8] = [
    "r-kinds",
    "r-steps",
    "r-notes",
    "r-agents",
    "r-reading",
    "r-commands",
    "r-ran",
    "r-written",
];

/// All a report tells beyond who spent the time.
fn rest(of: &Of, report: &Report, names: [&'static str; 8], cx: &App) -> Vec<Child> {
    let secs = |ms: f64| time(ms / 1000.);
    let [
        kinds,
        steps,
        by_notes,
        agents,
        reading,
        commands,
        ran,
        written,
    ] = names;
    let mut all = Vec::new();
    let parts = report.parts.iter().map(|part| {
        let class = class(part.kind.family());
        let value = format!("{}, {}", secs(part.ms), words::share(part.share));
        let row = keyed(Some(class), part.kind.name(), value);
        match part.kind.hint() {
            Some(hint) => row.title(hint),
            None => row,
        }
    });
    all.extend(listed(of, kinds, "What it waited on", parts.collect(), cx));
    if report.requests > 0 {
        all.push(el("small").child(words::requests(report)).into());
    }
    if report.missing > 0 {
        let says = many(
            report.missing,
            "reply without its time",
            "replies without their time",
        );
        all.push(el("small").child(says).into());
    }
    let step = |step: &crate::usage::time::report::Step| {
        let title = el("span")
            .title(step.title.clone())
            .child(step.title.clone());
        let times = (step.stretches > 1)
            .then(|| el("small").child(format!(" in {} stretches", step.stretches)));
        let name = el("span.name").child(title).children(times);
        keyed(None, name, secs(step.ms))
    };
    let mut notes: Vec<_> = report.notes.iter().collect();
    notes.sort_by(|one, other| other.ms.total_cmp(&one.ms));
    let notes: Vec<El> = notes.into_iter().map(step).collect();
    let planned: Vec<El> = report.steps.iter().map(step).collect();
    let (title, own): (Child, _) = match (planned.is_empty(), notes.is_empty()) {
        (true, _) => ("Between its notes".into(), notes),
        (false, true) => ("Steps".into(), planned),
        // By the plan, or by what it said on the way.
        (false, false) => {
            let now = of.side.read(cx).time.open.contains(by_notes);
            let list = vec![(false, "Plan".into(), None), (true, "Notes".into(), None)];
            let side = of.side.clone();
            let choice = tabs("Steps by", &now, list, move |notes, _, cx| {
                if side.read(cx).time.open.contains(by_notes) != notes {
                    turn(&side, by_notes, cx);
                }
            });
            let title = el("span.steps-by")
                .key(SharedString::from(format!("time/{by_notes}")))
                .child("Steps")
                .child(choice.class("small"));
            (title.into(), if now { notes } else { planned })
        }
    };
    all.extend(listed(of, steps, title, own, cx));
    let own = report.agents.iter().map(|agent| {
        let small = [
            Some(many(agent.calls, "call", "calls")),
            agent.outcome().map(ToOwned::to_owned),
        ];
        let small: Vec<String> = small.into_iter().flatten().collect();
        let name = el("span.name")
            .child(el("span").child(agent.name.clone()))
            .child(el("small").child(format!(" {}", small.join(", "))));
        keyed(None, name, agent.ms.map_or("Not recorded".into(), secs))
    });
    all.extend(listed(of, agents, "Sub-agents", own.collect(), cx));
    for (name, title, groups) in [
        (reading, "Reading", &report.reading),
        (commands, "Commands", &report.commands),
    ] {
        let own = groups.iter().map(|group| {
            let name = format!("{}, {}", group.name(), many(group.count, "time", "times"));
            keyed(None, name, secs(group.ms))
        });
        all.extend(listed(of, name, title, own.collect(), cx));
    }
    all.extend(listed(
        of,
        ran,
        "Longest calls",
        report.ran.iter().map(call_row).collect(),
        cx,
    ));
    let own = report.written.iter().map(call_row).collect();
    all.extend(listed(of, written, "Longest to write", own, cx));
    if !report.measurements.is_empty() {
        let says = words::measurements(&report.measurements);
        all.push(el("small").child(says).into());
    }
    all
}

/// What the chat, or a reply, used beside its time and its cost.
fn used(rows: Vec<(String, String)>) -> Option<Child> {
    let rows = rows
        .into_iter()
        .map(|(name, value)| keyed(None, name, value));
    let rows: Vec<El> = rows.collect();
    (!rows.is_empty()).then(|| el("dl").children(rows).into())
}

/// The reports of the chat that shows.
fn reads(of: &Of, cx: &mut App) -> Entity<Reads> {
    let known = of.side.read(cx).time.reads.clone();
    if let Some(known) = known.filter(|known| known.read(cx).chat == of.chat) {
        return known;
    }
    let own = Reads::new(of.chat.clone(), cx);
    let kept = own.clone();
    of.side.update(cx, |side, _| side.time.reads = Some(kept));
    own
}

/// The heading of a reply with the arrows to those beside it, which opens the list of them all.
fn heading(
    of: &Of,
    first: &SharedString,
    at: usize,
    all: &[SharedString],
    reads: &Entity<Reads>,
    cx: &App,
) -> El {
    let step = |name: &'static str, title: &'static str, to: Option<usize>| {
        let to = to.and_then(|to| all.get(to)).cloned();
        let (side, first) = (of.side.clone(), first.clone());
        ib_of(name, 14., title)
            .key(SharedString::from(format!("time/{title}")))
            .class_if(to.is_none(), "dim")
            .disabled(to.is_none())
            .press(move |_, _, cx| {
                let to = to.clone().map(|to| [first.clone(), to]);
                super::Side::change(&side, cx, |side| side.time.reply = to);
            })
    };
    let open = of.side.read(cx).time.open.contains(REPLIES);
    let name = format!("Reply {} of {}", at + 1, all.len());
    let name = match all.len() {
        1 => Child::from(name),
        _ => el("button.quiet.turn-line")
            .key("time/replies")
            .expanded(open)
            .child(
                icon("chevron-right", 13.)
                    .class("turn")
                    .class_if(open, "down"),
            )
            .child(name)
            .press(turns(of, REPLIES))
            .into(),
    };
    let copies = {
        let (chat, id) = (of.chat.clone(), all[at].clone());
        let reads = reads.clone();
        ib_of("copy", 14., "Copy")
            .key("time/copy-reply")
            .says("Copy the time of this reply")
            .press(move |_, _, cx| {
                let report = reads.read(cx).read_now(&id, cx);
                let title = chat.read(cx).title.clone();
                let text = words::markdown(&report, &title, "This reply", COPIED_ROWS);
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                kit::tell("Copied.", cx);
            })
    };
    let ran = !of
        .chat
        .read(cx)
        .message(&all[at])
        .is_some_and(Message::is_running);
    el("h4")
        .child(name)
        .child(el("span.gap"))
        .children(ran.then_some(copies))
        .child(step("chevron-left", "Before", at.checked_sub(1)))
        .child(step("chevron-right", "Next", Some(at + 1)))
}

/// What the replies of the chat are listed as.
const REPLIES: &str = "replies";
const ALL_REPLIES: &str = "all-replies";

/// What was asked before the message at `at`, in its first words.
pub fn asked(messages: &[Message], at: usize) -> Option<SharedString> {
    let mut before = messages[..at].iter().rev();
    let asked = before.find(|message| !message.is_reply())?;
    let said = note_label(&asked.text());
    (!said.is_empty()).then(|| said.into())
}

/// The replies of the chat to choose from, the newest first: what each was asked, how long it took and
/// what that was made of.
fn replies(of: &Of, first: &SharedString, chosen: &SharedString, now: Millis, cx: &App) -> Vec<El> {
    let messages = &of.chat.read(cx).messages;
    let own = messages.iter().enumerate();
    let own = own.filter(|(_, message)| message.is_reply()).rev();
    let count = own.clone().count();
    let few = shown(of, ALL_REPLIES, count, cx);
    let rows = own.take(few).enumerate().map(|(nth, (at, message))| {
        let spent = Spent::of(std::slice::from_ref(message), now);
        let took = time((spent.all() / 1000.).max(1.));
        let asked = asked(messages, at).unwrap_or_else(|| format!("Reply {}", count - nth).into());
        let (side, to) = (of.side.clone(), [first.clone(), message.id.clone()]);
        el("button.line")
            .key(SharedString::from(format!("time/reply/{}", message.id)))
            .class_if(message.id == *chosen, "on")
            .says(format!("{asked}, {took}"))
            .child(
                el("span.name")
                    .child(el("span").child(asked))
                    .child(split(&spent, false)),
            )
            .child(el("time").child(took))
            .press(move |_, _, cx| {
                let to = to.clone();
                super::Side::change(&side, cx, |side| {
                    side.time.reply = Some(to);
                    side.time.open.remove(REPLIES);
                });
            })
    });
    let rows = el("div.replies").children(rows.collect::<Vec<_>>());
    [rows]
        .into_iter()
        .chain(rest_of(of, ALL_REPLIES, count, cx))
        .collect()
}

/// Where the time of the chat went and what it cost, then that of the reply `first`, of its last one
/// where that is none. A compaction is the last one only where there is no other.
pub fn draw(of: &Of, first: &SharedString, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let runs = of.runs(cx);
    let now = if runs { cx.clock() } else { format::now() };
    let reads = reads(of, cx);
    let (spent, total, cost, shares, title, ids, last) = {
        let chat = of.chat.read(cx);
        let replies = chat.messages.iter().filter(|message| message.is_reply());
        let last = chat.latest_work().or_else(|| chat.latest_reply());
        (
            Spent::of(&chat.messages, now),
            usage::chat_total(chat.settings.provider, &chat.messages),
            usage::chat_cost(chat),
            usage::chat_shares(&of.id, cx),
            chat.title.clone(),
            replies
                .map(|message| message.id.clone())
                .collect::<Vec<_>>(),
            last.map(|message| message.id.clone()),
        )
    };
    let figure = |name: &'static str, value: String| {
        el("div")
            .child(el("small").child(name))
            .child(el("b").child(value))
    };
    let figures = el("div.figures.small")
        .child(figure("This chat", time(spent.all() / 1000.)))
        .children(cost.clone().map(|cost| figure("Cost", cost)));
    let families = spent
        .shares()
        .map(|(name, class, ms, _)| keyed(Some(class), name, time(ms / 1000.)));
    let mut all: Vec<Child> = vec![
        figures.into(),
        split(&spent, true).into(),
        el("dl.keyed").children(families).into(),
    ];
    let tokens = |name: &str, count: Option<f64>| {
        Some((name.to_owned(), format!("{} tokens", kit::tokens(count?))))
    };
    let mut rows: Vec<(String, String)> =
        [tokens("Read", total.input), tokens("Written", total.output)]
            .into_iter()
            .flatten()
            .collect();
    rows.extend(shares);
    let whole = reads.update(cx, |reads, cx| reads.report(None, cx));
    let (open, line) = more_line(of, "chat", cx);
    all.push(line.into());
    if open {
        all.extend(used(rows));
        match &whole {
            Some(report) => all.extend(rest(of, report, OF_CHAT, cx)),
            None => all.push(el("p.none").child("Reading…").into()),
        }
    }
    let chosen = of.side.read(cx).time.reply.clone();
    let chosen = chosen.filter(|[from, _]| from == first).map(|[_, to]| to);
    let chosen = chosen.unwrap_or_else(|| first.clone());
    let place = |wanted: &SharedString| ids.iter().position(|id| id == wanted);
    let at = place(&chosen).or_else(|| place(last.as_ref()?));
    if let Some(at) = at {
        all.push(heading(of, first, at, &ids, &reads, cx).into());
        if ids.len() > 1 && of.side.read(cx).time.open.contains(REPLIES) {
            all.extend(
                replies(of, first, &ids[at], now, cx)
                    .into_iter()
                    .map(Child::from),
            );
        }
        all.extend(reply(of, &ids[at], &reads, now, window, cx));
    }
    let copies = {
        let (whole, title) = (whole, title.clone());
        let took = time(spent.all() / 1000.);
        let says: Vec<String> = [Some(took), cost].into_iter().flatten().collect();
        let says = format!("{title}: {}", says.join(", "));
        let lines = spent
            .shares()
            .map(|(name, _, ms, _)| format!("{name} {}", time(ms / 1000.)));
        let short: Vec<String> = std::iter::once(says).chain(lines).collect();
        move |_: &kit::Press, _: &mut Window, cx: &mut App| {
            let text = match &whole {
                Some(report) if report.has_details() => {
                    words::markdown(report, &title, "Whole chat", COPIED_ROWS)
                }
                _ => short.join("\n"),
            };
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            kit::tell("Copied.", cx);
        }
    };
    let acts = el("div.acts")
        .child(
            el("button.soft")
                .key("time/copy")
                .child(icon("copy", 14.))
                .child("Copy")
                .press(copies),
        )
        .child(
            el("button.soft")
                .key("time/all-chats")
                .child("All chats")
                .press(|_, _, cx| frame::go_usage("time", cx)),
        );
    all.push(acts.into());
    all
}

/// The time of one reply: in order, by the steps of its plan, by its calls, and what it used.
fn reply(
    of: &Of,
    id: &SharedString,
    reads: &Entity<Reads>,
    now: Millis,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let chat = of.chat.read(cx);
    let Some(message) = chat.message(id) else {
        return Vec::new();
    };
    let folder = chat.location.as_ref().map(|location| location.path.clone());
    let line = Line::of(message, now);
    let took = line.took;
    let mut calls = calls(message, folder.as_deref(), took);
    let count = calls.len();
    let steps = message
        .time_spent
        .as_ref()
        .and_then(|spent| spent.steps.clone());
    let marks = steps.unwrap_or_default();
    let known = plan::steps(message).is_some();
    let spend = usage::spend(chat, message, cx);
    let said = {
        let calls: Vec<(f64, String)> = calls
            .iter()
            .map(|own| (own.from, own.says.clone()))
            .collect();
        move |at: f64, _: &App| {
            let last = calls.iter().rev().find(|(from, _)| *from <= at);
            last.map_or("Began".into(), |(_, says)| says.clone())
        }
    };
    let mut all: Vec<Child> = Vec::new();
    let key = format!("time/line/{id}");
    let own = of.message(id);
    let goes = move |at: f64, _: &mut Window, cx: &mut App| {
        crate::chat::go_to_moment(&own, at as u64, cx);
    };
    all.push(
        bar(key, &line)
            .scale(took)
            .tall()
            .leads(said, goes)
            .draw(window, cx)
            .into(),
    );
    let steps = marks.iter().enumerate().filter_map(|(at, step)| {
        let to = marks.get(at + 1).map_or(took, |next| next.at as f64);
        let title = step.title.clone()?;
        let row = el("div")
            .child(
                el("dt")
                    .child(icon("flag", 13.))
                    .child(el("span").child(title)),
            )
            .child(el("dd.nums").child(time(((to - step.at as f64) / 1000.).max(1.))));
        Some(row)
    });
    let steps: Vec<El> = steps.collect();
    if known && !steps.is_empty() {
        all.push(el("dl.chaps").children(steps).into());
    }
    let whole = of.side.read(cx).time.open.contains("calls");
    if count > CALLS && !whole {
        // Those that took longest, in their order.
        let mut lengths: Vec<f64> = calls.iter().map(|own| own.took).collect();
        lengths.sort_by(|one, other| other.total_cmp(one));
        let least = lengths[CALLS - 1];
        let mut left = CALLS;
        calls.retain(|own| {
            let stays = own.took >= least && left > 0;
            left -= usize::from(stays);
            stays
        });
    }
    let rows = calls.iter().map(|own| {
        let left = (own.from / took * 100.).min(98.);
        let wide = (own.took / took * 100.).clamp(1.5, 100. - left);
        let style = format!("left:{left}%;width:{wide}%");
        el("li")
            .key(SharedString::from(format!("time/call/{}", own.id)))
            .title(own.whole.clone())
            .child(el("span").child(own.says.clone()))
            .child(el("i").child(el("b").class(class(own.family)).style(style)))
    });
    let rows: Vec<El> = rows.collect();
    if !rows.is_empty() {
        all.push(el("ul.gantt").children(rows).into());
    }
    if count > CALLS {
        let side = of.side.clone();
        let says = match whole {
            true => "Show the longest".into(),
            false => format!("Show all {count} calls"),
        };
        let more = el("button.quiet.crew-more")
            .key("time/calls")
            .expanded(whole)
            .child(says);
        let more = more.press(move |_, _, cx| {
            super::Side::change(&side, cx, |side| {
                if !side.time.open.remove("calls") {
                    side.time.open.insert("calls");
                }
            });
        });
        all.push(more.into());
    }
    let says = match spend.cost() {
        Some(cost) => format!("{} in all, {cost}", time(took / 1000.)),
        None => format!("{} in all", time(took / 1000.)),
    };
    all.push(el("small").child(says).into());
    // What the chat took by then: of its first reply that is the reply's own time, and of its last one
    // the whole of the chat's, which stands above.
    let messages = &of.chat.read(cx).messages;
    let at = messages.iter().position(|message| message.id == *id);
    let (until, after) = messages.split_at(at.map_or(0, |at| at + 1));
    let replies = |some: &[Message]| some.iter().filter(|message| message.is_reply()).count();
    if replies(until) > 1 && replies(after) > 0 {
        let so_far = time(Spent::of(until, now).all() / 1000.);
        all.push(
            el("small")
                .child(format!("The chat up to here: {so_far}"))
                .into(),
        );
    }
    let tokens = |name: &str, count: Option<f64>| {
        Some((name.to_owned(), format!("{} tokens", kit::tokens(count?))))
    };
    let own = [
        tokens("Read", spend.input),
        tokens("Read again from the cache", spend.cached_input),
        tokens("Written", spend.output),
        tokens("Of that, thought", spend.reasoning),
        spend
            .credits
            .map(|own| ("Credits of the chat so far".into(), format::number(own, 2))),
    ];
    let mut own: Vec<(String, String)> = own.into_iter().flatten().collect();
    own.extend(spend.limits.iter().map(|own| {
        let name = match &own.account {
            Some(account) => format!("{} limit of {account}", own.label),
            None => format!("{} limit", own.label),
        };
        (name, own.share.to_string())
    }));
    own.extend(
        spend
            .changes
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string())),
    );
    let (open, line) = more_line(of, "reply", cx);
    all.push(line.into());
    if open {
        all.extend(used(own));
        let report = reads.update(cx, |reads, cx| reads.report(Some(id), cx));
        match report {
            Some(report) => all.extend(rest(of, &report, OF_REPLY, cx)),
            None => all.push(el("p.none").child("Reading…").into()),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_bar_grows_in_steps() {
        assert_eq!(scale_of(0.), 60_000.);
        assert_eq!(scale_of(59_000.), 90_000.);
        assert_eq!(scale_of(20_000_000.), 20_000_000.);
    }

    #[test]
    fn its_calls_tell_what_was_not_recorded_yet() {
        let call = |id: &str, from: u64, took: Option<u64>| {
            // The last one only reads.
            let command = if took.is_some() {
                "npm test"
            } else {
                "cat a.rs | head"
            };
            json!({ "type": "activity", "text": "", "tool": { "id": id, "name": "Bash",
                "category": "tool", "status": if took.is_some() { "complete" } else { "running" },
                "command": command, "commandRun": true, "startMs": from, "elapsedMs": took } })
        };
        let reply: Message = serde_json::from_value(json!({
            "id": "r", "role": "assistant", "status": "running", "createdAt": "2026-12-22T15:00:00.000Z",
            "blocks": [call("a", 1_000, Some(2_000)), call("b", 6_000, Some(1_000)), call("c", 9_000, None)],
            "timeSpent": { "version": 1, "revision": 1, "runId": "r", "spent": {},
                "timeline": { "kinds": ["waiting", "commands"], "runs": [0, 1_000, 1, 2_000, 0, 1_000] } },
        }))
        .unwrap();
        let began = format::parse(&reply.created_at).unwrap();
        assert_eq!(
            Line::of(&reply, began + 10_000).parts,
            [
                (Family::Model, 0., 1_000.),
                (Family::Work, 1_000., 3_000.),
                (Family::Model, 3_000., 6_000.),
                (Family::Work, 6_000., 7_000.),
                (Family::Model, 7_000., 9_000.),
                (Family::Reading, 9_000., 10_000.),
            ]
        );
        // What it does now counts as that too, for as long as its computer has not told it.
        let spent = Spent::of(&[reply], began + 10_000);
        assert_eq!(spent.0, [0., 10_000., 0., 0., 0.]);
    }

    #[test]
    fn what_another_chat_wrote_is_none_of_its_calls() {
        let about = |id: &str, operation: &str| {
            json!({ "type": "activity", "text": "", "tool": { "id": id, "name": "Message",
                "category": "tool", "status": "complete", "operation": operation,
                "detail": "Fix the build", "startMs": 1_000 } })
        };
        let reply: Message = serde_json::from_value(json!({
            "id": "r", "role": "assistant", "status": "complete", "durationMs": 5_000,
            "createdAt": "2026-12-22T15:00:00.000Z",
            "blocks": [about("came", "receivedMessage"), about("sent", "sendMessage")],
        }))
        .unwrap();
        let ran = calls(&reply, None, 5_000.).into_iter().map(|own| own.id);
        assert_eq!(ran.collect::<Vec<_>>(), ["sent"]);
    }

    #[test]
    fn nobody_knows_where_the_time_of_an_old_reply_went() {
        let reply: Message = serde_json::from_value(json!({
            "id": "r", "role": "assistant", "status": "complete", "blocks": [],
            "createdAt": "2026-12-22T15:00:00.000Z", "durationMs": 5_000,
        }))
        .unwrap();
        assert_eq!(Line::of(&reply, 0).parts, [(Family::Unknown, 0., 5_000.)]);
    }
}
