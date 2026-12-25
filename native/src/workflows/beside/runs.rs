//! The runs of a workflow, and one of them: what it waits for, what it did in its order with how long
//! each step took beside the others, what came of it, and where and by whom it was started.
use super::{
    Side,
    last::{gave, leads, long},
    notes::notes,
    parts::{plain, sect, sect_with},
    waiting::waiting,
};
use crate::{
    format::{self, Millis},
    kit::{Child, El, el, go, icon, sliding, soft, time},
    model::{Clock, HasModel},
    workflows::{
        flows::{made, tried},
        going,
        graph::{Status, activation_status, family, started_by, took, values},
        live::computer_name,
        page::dialogs::{self, Doomed},
        replies::{Part, said},
        timeline::{Entry, dynamic_timeline, static_timeline},
        words::run_time,
    },
};
use agent_studio_core::workflows::model::{
    Activation, Actor, CommandKind, Event, Mode, Run, RunStatus, Stage, StartConfig, Summary,
    config,
};
use gpui_kit::{App, Entity, IntoElement as _, Pixels, SharedString, Window};
use std::{collections::HashSet, rc::Rc, sync::Arc};

/// How many lines of a list are one part, which is drawn again by itself.
const PART: usize = 40;

/// How a run stands: its class in the sheets, and the word for it.
pub fn stands(run: &Summary) -> (&'static str, &'static str) {
    match run.status.unwrap_or(RunStatus::Completed) {
        RunStatus::Running | RunStatus::Paused if run.questions > 0 => ("needs", "Waits for you"),
        status => word_of(status),
    }
}

pub fn word_of(status: RunStatus) -> (&'static str, &'static str) {
    match status {
        RunStatus::Running => ("work", "Running"),
        RunStatus::Paused => ("held", "Paused"),
        RunStatus::Completed => ("done", "Completed"),
        RunStatus::Failed => ("bad", "Failed"),
        RunStatus::Stopped => ("bad", "Stopped"),
    }
}

/// The mark of how a run stands.
fn light(class: &str) -> El {
    match class {
        "work" => el("i.light.work"),
        "needs" => el("i.light.needs").child("?"),
        "held" => icon("pause", 13.),
        "bad" => el("i.light.needs.bad").child("!"),
        _ => icon("check", 15.).class("w-ok"),
    }
}

/// How long a run took, or has taken until `now`, in milliseconds.
fn long_of(run: &Summary, now: Millis) -> Millis {
    let began = format::parse(made(run)).unwrap_or(now);
    let ended = run.ended_at.as_deref().and_then(format::parse);
    (ended.unwrap_or(now) - began).max(0)
}

/// The last runs as bars: how long each took, and how it ended.
pub fn bars(
    runs: &[Arc<Summary>],
    most: usize,
    shown: Option<&str>,
    workflow: &SharedString,
    cx: &mut App,
) -> El {
    let goes = runs.iter().any(|run| run.active());
    let now = now(goes, cx);
    let list = runs.iter().filter(|run| !tried(run)).take(most);
    let list: Vec<&Arc<Summary>> = list.collect();
    // One that still goes on, or waits for its user for days, leaves the others as high as they are.
    let ended = list
        .iter()
        .filter(|run| !run.active())
        .map(|run| long_of(run, now))
        .max();
    let top = ended.or_else(|| list.iter().map(|run| long_of(run, now)).max());
    let top = top.unwrap_or(1).max(1) as f64;
    let bars = list.into_iter().rev().map(|run| {
        let took = long_of(run, now) as f64;
        let (class, word) = stands(run);
        let when = run_time(Some(made(run)), now);
        let high = (22. + 78. * (took / top).min(1.).sqrt()).round();
        let (workflow, id) = (workflow.clone(), SharedString::from(run.id.clone()));
        el("button")
            .key(id.clone())
            .class(match class {
                "work" => "r-work",
                "needs" => "r-needs",
                "held" => "r-held",
                "bad" => "r-bad",
                _ => "r-done",
            })
            .class_if(shown == Some(&*run.id), "on")
            .title(format!(
                "{when}, {}, {}",
                word.to_lowercase(),
                time(took / 1000.)
            ))
            .says(format!("Run of {when}"))
            .child(el("i").style(format!("height:{high}%")))
            .press(move |_, _, cx| going::show_run(&workflow, Some(id.clone()), cx))
    });
    el("span.w-bars").key("bars").children(bars)
}

/// The time now, each second while something `goes` on.
pub fn now(goes: bool, cx: &mut App) -> Millis {
    let clock = cx.model().clock.clone();
    match goes {
        true => Clock::read(&clock, cx),
        false => cx.now(),
    }
}

/// The tab of a workflow's runs.
pub fn runs(side: &Entity<Side>, width: Pixels, window: &mut Window, cx: &mut App) -> Vec<Child> {
    let id = side.read(cx).id().clone();
    let runs = cx
        .model()
        .flows
        .read(cx)
        .runs_of(&id)
        .cloned()
        .unwrap_or_default();
    if runs.is_empty() {
        return vec![el("p.none").child("Never ran.").into()];
    }
    let shown = cx.model().flows.read(cx).run_shown(&id).cloned();
    let whole = runs.iter().filter(|run| !tried(run)).count();
    let mut all: Vec<Child> = Vec::new();
    if whole > 1 {
        all.push(
            plain("bars")
                .child(bars(&runs, 40, shown.as_deref(), &id, cx))
                .into(),
        );
    }
    let parts = runs.len().div_ceil(PART);
    let list = (0..parts).map(|part| {
        let (runs, id, shown) = (runs.clone(), id.clone(), shown.clone());
        let of = (Rc::as_ptr(&runs) as usize, shown.clone());
        let draw = move |_: &mut Window, cx: &mut App| {
            let own = runs.iter().skip(part * PART).take(PART);
            let lines: Vec<El> = own
                .map(|run| line(run, &id, shown.as_deref() == Some(&*run.id), cx))
                .collect();
            el("div.w-runs").children(lines).into_any_element()
        };
        sliding("flow-runs", ("runs", part), width, of, draw, window, cx)
    });
    let list: Vec<Child> = list.collect();
    all.push(
        el("div.w-list")
            .key("runs")
            .role("list")
            .children(list)
            .into(),
    );
    all
}

fn line(run: &Arc<Summary>, workflow: &SharedString, on: bool, cx: &mut App) -> El {
    let now = now(run.active(), cx);
    let (class, word) = stands(run);
    let detail = run.detail.trim();
    let says = match class {
        "bad" | "work" if !detail.is_empty() => detail.to_owned(),
        _ => word.to_owned(),
    };
    let says = if tried(run) {
        format!("Tried a step, {}", says.to_lowercase())
    } else {
        says
    };
    let (workflow, id) = (workflow.clone(), SharedString::from(run.id.clone()));
    el("button.line")
        .key(id.clone())
        .class_if(on, "on")
        .child(light(class))
        .child(
            el("span.name")
                .child(el("span").child(run_time(Some(made(run)), now)))
                .child(el("small").child(says)),
        )
        .child(el("time").child(time(long_of(run, now) as f64 / 1000.)))
        .press(move |_, _, cx| going::show_run(&workflow, Some(id.clone()), cx))
}

// ---------- one run ----------
/// The run as its log was last worked out.
pub struct Log {
    run: SharedString,
    revision: u64,
    count: usize,
    pub entries: Rc<Vec<Entry>>,
}

/// What of a run its end says already.
const ENDS: [&str; 3] = ["circle-check", "circle-x", "circle-stop"];

impl Side {
    /// Takes what the run `id` did as it is held now.
    pub fn read_log(&mut self, id: &SharedString, cx: &App) -> Option<(Arc<Run>, Rc<Vec<Entry>>)> {
        let doc = cx.model().flows.read(cx).doc(id)?;
        let run = doc.body.run()?;
        let events: &[Event] = &doc.events;
        let known = self
            .log
            .as_ref()
            .filter(|log| (&log.run, log.revision, log.count) == (id, doc.revision, events.len()));
        let entries = match known {
            Some(log) => log.entries.clone(),
            None => {
                let mut entries = match run.mode {
                    Mode::Dynamic => dynamic_timeline(run, events),
                    Mode::Static => static_timeline(run, events),
                };
                // How it ended stands in its head, and what came of it below.
                entries.retain(|entry| entry.activation.is_some() || !ENDS.contains(&entry.icon));
                Rc::new(entries)
            }
        };
        self.log = Some(Log {
            run: id.clone(),
            revision: doc.revision,
            count: events.len(),
            entries: entries.clone(),
        });
        Some((run.clone(), entries))
    }

    /// Opens what the card `card` did last in the run that shows, or closes it where that was open.
    pub fn open_card(&mut self, card: &str) {
        let Some(log) = &self.log else { return };
        let mut entries = log.entries.iter().rev();
        let newest = entries.find(|entry| entry.card.as_deref() == Some(card));
        let Some(id) = newest.map(|entry| entry.id.clone()) else {
            return;
        };
        self.set_open(&format!("log/{id}"), true);
        self.wants = Some(id);
    }

    /// Has the computer that drives the run `id` do something with it.
    pub fn command(
        &mut self,
        id: &SharedString,
        kind: CommandKind,
        activation: Option<String>,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let flows = cx.model().flows.clone();
        let asked = flows.update(cx, |flows, cx| {
            flows.command(id, kind, activation, None, cx)
        });
        cx.spawn(async move |_, cx| {
            if let Err(error) = asked.await {
                cx.update(|cx| crate::kit::tell(error, cx));
            }
        })
        .detach();
    }
}

/// How long what `run` did took, of which each step shows its share. While it only waits for its user it
/// does nothing that takes any.
fn span(run: &Run, now: Millis) -> (Millis, Millis) {
    let began = format::parse(&run.started_at).unwrap_or(now);
    let waits = |step: &&Activation| activation_status(step) == Status::Attention;
    let mut open = run
        .activations
        .iter()
        .filter(|step| step.status.open())
        .peekable();
    let only_waits = open.peek().is_some() && open.all(|step| waits(&step));
    let last = if !run.status.active() {
        run.ended_at.as_deref().and_then(format::parse)
    } else if only_waits {
        let ended = run
            .activations
            .iter()
            .filter_map(|step| step.ended_at.as_deref());
        ended.filter_map(format::parse).max()
    } else {
        None
    };
    (began, (last.unwrap_or(now) - began).max(1))
}

pub fn run(
    side: &Entity<Side>,
    id: &SharedString,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Child> {
    let Some((run, entries)) = side.update(cx, |side, cx| side.read_log(id, cx)) else {
        return vec![el("p.none").child("Opening…").into()];
    };
    let mut all: Vec<Child> = Vec::new();
    all.extend(waiting(side, id, &run, window, cx).map(Into::into));
    all.extend(failed(side, id, &run, cx).map(Into::into));
    let goes = run.status.active();
    let at = now(goes, cx);
    let (_, whole) = span(&run, at);
    let whole = el("small").child(time(whole as f64 / 1000.));
    all.push(
        sect_with("What it did", Some(whole.into()))
            .child(log(side, id, &run, &entries, width, window, cx))
            .into(),
    );
    all.extend(result(side, &run, cx).map(Into::into));
    all.extend(given(side, &run, cx).map(Into::into));
    all.extend(notes(side, id, &run, cx).map(Into::into));
    all.push(facts(side, id, &run, cx).into());
    all
}

/// What came of a run, once it ended.
pub fn result(side: &Entity<Side>, run: &Run, cx: &App) -> Option<El> {
    let output = run.output.as_deref().filter(|_| !run.status.active())?;
    (!output.trim().is_empty()).then(|| {
        let own = el("dd").children(long(side, "result", output, false, cx));
        sect("What came of it").child(el("dl.w-gave").child(el("div").child(own)))
    })
}

/// What a run was given, in the order it asks for it.
fn given(side: &Entity<Side>, run: &Run, cx: &App) -> Option<El> {
    let starts = run.graph.nodes.iter().filter(|node| node.kind == "start");
    let asked = starts.flat_map(|node| config::<StartConfig>(node, "start").inputs);
    let asked: Vec<String> = asked.map(|input| input.name).collect();
    let names = values::inputs(&run.graph);
    let mut given: Vec<_> = run
        .inputs
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .collect();
    given.sort_by_key(|(name, _)| {
        asked
            .iter()
            .position(|own| own == *name)
            .unwrap_or(asked.len())
    });
    let rows: Vec<El> = given
        .into_iter()
        .map(|(name, value)| {
            let label = names.iter().find(|(own, _)| own == name);
            let label = label.map_or_else(|| values::spoken(name), |(_, label)| label.clone());
            let own = el("dd").children(long(side, &format!("given/{name}"), value, false, cx));
            el("div")
                .key(SharedString::from(name.clone()))
                .child(el("dt").child(label))
                .child(own)
        })
        .collect();
    (!rows.is_empty()).then(|| sect("What it was given").child(el("dl.w-gave").children(rows)))
}

/// Why it failed, and what can be done about it.
fn failed(side: &Entity<Side>, id: &SharedString, run: &Run, cx: &App) -> Option<El> {
    if run.status != RunStatus::Failed {
        return None;
    }
    let step = run
        .activations
        .iter()
        .rfind(|step| step.status == Stage::Failed);
    let node = step.and_then(|step| run.graph.node(&step.node_id));
    let why = match run.detail.trim() {
        "" => match node {
            Some(node) => format!("“{}” has failed.", node.name()),
            None => "It has failed.".to_owned(),
        },
        detail => detail.to_owned(),
    };
    let again = step.map(|step| {
        let (run, step) = (id.clone(), step.id.clone());
        go("Try the step again")
            .key("again")
            .press(move |_, _, cx| {
                let flows = cx.model().flows.clone();
                let asked = flows.update(cx, |flows, cx| flows.try_again(&run, &step, cx));
                cx.spawn(async move |cx| {
                    if let Err(error) = asked.await {
                        cx.update(|cx| crate::kit::tell(error, cx));
                    }
                })
                .detach();
            })
    });
    // The step as the workflow has it now, where it still does.
    let editor = side.read(cx).editor().cloned();
    let there = node.filter(|node| {
        editor
            .as_ref()
            .is_some_and(|editor| editor.read(cx).node(&node.id).is_some())
    });
    let change = there.map(|node| {
        let (node, editor) = (SharedString::from(node.id.clone()), editor.clone());
        let workflow = side.read(cx).id().clone();
        soft("Change the step")
            .key("change")
            .press(move |_, _, cx| {
                going::show_run(&workflow, None, cx);
                if let Some(editor) = &editor {
                    editor.update(cx, |editor, cx| editor.select(Some(node.clone()), cx));
                }
            })
    });
    let acts = el("div.acts").children(again).children(change);
    Some(plain("failed").child(el("div.ask.bad").child(el("p").child(why)).child(acts)))
}

// ---------- its log ----------
#[allow(clippy::too_many_arguments)]
pub fn log(
    side: &Entity<Side>,
    id: &SharedString,
    run: &Arc<Run>,
    entries: &Rc<Vec<Entry>>,
    width: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> El {
    if entries.is_empty() {
        return el("p.none").child("Nothing yet.");
    }
    let parts = entries.len().div_ceil(PART);
    let list = (0..parts).map(|part| {
        let (side, id, run, entries) = (side.clone(), id.clone(), run.clone(), entries.clone());
        let of = (Arc::as_ptr(&run) as usize, Rc::as_ptr(&entries) as usize);
        let draw = move |_: &mut Window, cx: &mut App| {
            let own = entries.iter().skip(part * PART).take(PART);
            let lines: Vec<El> = own
                .map(|entry| entry_of(&side, &id, &run, entry, cx))
                .collect();
            el("div.w-log").children(lines).into_any_element()
        };
        sliding("flow-log", ("log", part), width, of, draw, window, cx)
    });
    let list: Vec<Child> = list.collect();
    el("div.w-list").key("log").role("list").children(list)
}

/// Its family, for its color.
fn colors(run: &Run, entry: &Entry) -> &'static str {
    let kind = match entry.activation.and_then(|at| run.activations.get(at)) {
        Some(step) => run.graph.node(&step.node_id).map(|node| node.kind.as_str()),
        None => Some(match entry.icon {
            "bot" => "agent",
            "message-circle-question-mark" => "ask",
            "bell" => "notify",
            "workflow" => "workflow",
            _ => "merge",
        }),
    };
    family(kind.unwrap_or("merge")).class()
}

fn entry_of(
    side: &Entity<Side>,
    id: &SharedString,
    run: &Arc<Run>,
    entry: &Entry,
    cx: &mut App,
) -> El {
    let step = entry.activation.and_then(|at| run.activations.get(at));
    let goes = entry.status.goes_on() && run.status.active();
    let at = now(goes, cx);
    let key = SharedString::from(format!("log/{}", entry.id));
    let open = side.read(cx).is_open(&key);
    let took = match step {
        Some(step) if goes => format::parse(step.started_at.as_deref().unwrap_or(&step.created_at))
            .map(|began| at - began),
        Some(step) => took(step),
        None => None,
    };
    // One that waits for its user says so by its mark, and by what it asks above.
    let asks = goes && entry.status == Status::Attention;
    let share = step.zip(took).filter(|_| !asks).map(|(step, took)| {
        let (began, whole) = span(run, at);
        let from = format::parse(step.started_at.as_deref().unwrap_or(&step.created_at));
        let left = (from.unwrap_or(began) - began).max(0) as f64 / whole as f64 * 100.;
        let wide = (took as f64 / whole as f64 * 100.).max(0.6);
        let left = left.min(100. - 0.6);
        el("i.w-took")
            .child(el("b").style(format!("left:{left}%;width:{}%", wide.min(100. - left))))
    });
    let time_ = match (step, took) {
        _ if asks => String::new(),
        (Some(_), Some(took)) if goes || took >= 2000 => time(took as f64 / 1000.),
        (Some(_), _) => String::new(),
        (None, _) => run_time(Some(&entry.at), at),
    };
    let mut small: Vec<String> = Vec::new();
    small.extend(entry.item.map(|item| format!("{item}.")));
    if step.is_some() && !entry.detail.is_empty() && !asks && entry.status != Status::Failed {
        small.push(entry.detail.to_string());
    }
    let mark = match entry.status {
        _ if asks => Some(el("i.light.needs").child("?")),
        _ if goes => Some(el("i.light.work")),
        Status::Failed => Some(el("i.light.needs.bad").child("!")),
        Status::Stopped if step.is_some() => Some(icon("circle-stop", 13.)),
        _ => None,
    };
    let (toggles, own, opened) = (side.clone(), key.clone(), entry.card.clone());
    let head = el("button")
        .expanded(open)
        .child(el("span.w-ic").child(icon(entry.icon, 13.)))
        .child(el("span.name").child(el("span").child(entry.title.clone())))
        .children((!small.is_empty()).then(|| el("small").child(small.join(" "))))
        .child(el("time").child(time_).children(mark))
        .children(share)
        .press(move |_, _, cx| {
            toggles.update(cx, |side, cx| {
                side.open_entry(&own, !open, opened.clone(), cx)
            });
        });
    let body = open.then(|| el("div.w-open").children(opened_of(side, id, run, entry, step, cx)));
    let wanted = side.read(cx).wants.as_ref() == Some(&entry.id);
    let line = el("li")
        .key(entry.id.clone())
        .class(colors(run, entry))
        .class_if(open, "open")
        .class_if(goes, "is-now")
        .child(head)
        .children(body);
    if !wanted {
        return line;
    }
    let side = side.clone();
    line.lies(move |bounds, window, cx| {
        side.update(cx, |side, cx| side.bring(bounds, window, cx));
    })
}

/// What an entry shows once it is opened.
fn opened_of(
    side: &Entity<Side>,
    id: &SharedString,
    run: &Arc<Run>,
    entry: &Entry,
    step: Option<&Activation>,
    cx: &App,
) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    let Some(step) = step else {
        return of_event(side, run, entry, cx);
    };
    if let Some(error) = step.error.as_ref().filter(|error| !error.trim().is_empty()) {
        all.extend(
            long(side, &format!("why/{}", step.id), error, true, cx)
                .into_iter()
                .map(|own| Child::from(el("div.bad").child(own))),
        );
    }
    let waits = step.status == Stage::Waiting || entry.status == Status::Waiting;
    if let Some(wait) = step.wait.clone().filter(|wait| waits && !wait.is_empty()) {
        all.push(el("p.none").child(wait).into());
    }
    if step.attempts > 1 {
        all.push(el("small").child(format!("Try {}", step.attempts)).into());
    }
    let node = run.graph.node(&step.node_id);
    if let Some(node) = node.filter(|_| step.status == Stage::Done) {
        all.extend(gave(side, run, node, step, cx).map(Into::into));
    }
    let mut acts = leads(step, cx);
    let commands = |name: &'static str, glyph: &str, kind: CommandKind| {
        let (side, run, step) = (side.clone(), id.clone(), step.id.clone());
        el("button.quiet.w-chat")
            .key(name)
            .child(icon(glyph, 13.))
            .child(name)
            .press(move |_, _, cx| {
                side.update(cx, |side, cx| {
                    side.command(&run, kind, Some(step.clone()), cx)
                });
            })
    };
    if run.status.active() && matches!(step.status, Stage::Failed | Stage::Stopped) {
        acts.push(commands("Try again", "rotate-ccw", CommandKind::Retry));
    }
    if run.status.active() && matches!(step.status, Stage::Failed | Stage::Waiting) {
        acts.push(commands("Skip", "skip-forward", CommandKind::Skip));
    }
    if !acts.is_empty() {
        all.push(el("div.w-leads").children(acts).into());
    }
    if all.is_empty() {
        let says = match entry.status {
            Status::Skipped => "Skipped.",
            _ if step.status.open() => "Not done yet.",
            _ => "Done.",
        };
        all.push(el("p.none").child(says).into());
    }
    all
}

/// What the run recorded, and the answer of the chat it is about, or until there is one what that was
/// asked to do.
fn of_event(side: &Entity<Side>, run: &Run, entry: &Entry, cx: &App) -> Vec<Child> {
    let mut all: Vec<Child> = Vec::new();
    let mut rows: Vec<El> = Vec::new();
    let mut row = |name: &'static str, text: &str| {
        let id = format!("{name}/{}", entry.id);
        let own = el("dd").children(long(side, &id, text, false, cx));
        rows.push(el("div").key(name).child(el("dt").child(name)).child(own));
    };
    if let Some(text) = &entry.text {
        row("What it says", text);
    }
    let there = |chat: &&SharedString| cx.model().workspace.read(cx).row(chat).is_some();
    let chat = entry.chat.as_ref().filter(there);
    if let Some(chat) = chat {
        let answer = entry
            .message
            .clone()
            .and_then(|own| said(chat, Part::Reply(own), cx));
        let answer = answer.filter(|text| !text.trim().is_empty());
        match (answer, said(chat, Part::Task, cx)) {
            (Some(answer), _) => row("Its answer", &answer),
            (None, Some(task)) if !task.trim().is_empty() => row("What it was asked", &task),
            _ => {}
        }
    }
    let child = entry.run.as_ref();
    let child = child.and_then(|id| run.children.iter().find(|child| *id == child.run_id));
    if let Some(output) = child.and_then(|child| child.output.as_deref()) {
        row("What came of it", output);
    }
    if !rows.is_empty() {
        all.push(el("dl.w-gave").children(rows).into());
    }
    let button = |glyph: &str, name: &'static str| {
        el("button.quiet.w-chat")
            .key(name)
            .child(icon(glyph, 13.))
            .child(name)
    };
    let chat = chat.cloned().map(|chat| {
        button("message-circle", "Its chat").press(move |_, _, cx| going::open_chat(&chat, cx))
    });
    let run = entry
        .run
        .clone()
        .map(|run| button("workflow", "Its run").press(move |_, _, cx| going::open(&run, cx)));
    let acts: Vec<El> = chat.into_iter().chain(run).collect();
    if !acts.is_empty() {
        all.push(el("div.w-leads").children(acts).into());
    }
    if all.is_empty() {
        all.push(el("p.none").child(entry.title.clone()).into());
    }
    all
}

// ---------- when, by whom and where ----------
/// Who started it: a chat or a run that one can go to, else a word.
fn by(run: &Run, cx: &App) -> Child {
    let link = |name: SharedString, go: Rc<dyn Fn(&mut App)>| {
        el("button.link")
            .child(name)
            .press(move |_, _, cx| go(cx))
            .into()
    };
    if let Some(chat) = run.caller().map(|chat| SharedString::from(chat.to_owned())) {
        let row = cx.model().workspace.read(cx).row(&chat);
        return match row.map(|row| row.title.clone()) {
            Some(title) => link(title, Rc::new(move |cx| going::open_chat(&chat, cx))),
            None => "A chat".into(),
        };
    }
    if let Some(parent) = &run.parent {
        let id = SharedString::from(parent.run_id.clone());
        let title = cx
            .model()
            .flows
            .read(cx)
            .summary(&id)
            .map(|own| own.title.clone());
        return match title {
            Some(title) => link(title.into(), Rc::new(move |cx| going::open(&id, cx))),
            None => "A workflow".into(),
        };
    }
    let kind = run.trigger.as_ref().map(|own| own.kind.as_str());
    match (kind, &run.created_by) {
        (_, Actor::User { .. }) => "You".into(),
        (Some(kind), _) => started_by(kind).into(),
        _ => "By itself".into(),
    }
}

pub fn facts(side: &Entity<Side>, id: &SharedString, run: &Run, cx: &mut App) -> El {
    let goes = run.status.active();
    let at = now(goes, cx);
    let fact = |name: &'static str, value: Child| {
        el("div")
            .key(name)
            .child(el("dt").child(name))
            .child(el("dd").child(value))
    };
    let flows = cx.model().flows.read(cx);
    let lease = flows
        .lease(id)
        .filter(|lease| goes && lease.expires_at > flows.now(cx));
    let on = lease.map_or(run.driver.preferred.clone(), |lease| lease.holder.clone());
    let place =
        (!on.is_empty()).then(|| computer_name(&on, cx).unwrap_or_else(|| "A computer".into()));
    let mut all = vec![
        fact("Began", run_time(Some(&run.started_at), at).into()),
        fact("By", by(run, cx)),
    ];
    all.extend(place.map(|place| fact("On", place.into())));
    let mut whole = plain("facts").child(el("dl.w-facts").children(all));
    if goes {
        let opened = side.read(cx).is_open("driver");
        let toggles = side.clone();
        whole = whole.child(
            el("button.link.w-link")
                .key("move")
                .child("Run it elsewhere")
                .press(move |_, _, cx| {
                    toggles.update(cx, |side, cx| side.open("driver", !opened, cx))
                }),
        );
        if opened {
            let own = id.clone();
            let fields = super::whole::driver(&run.driver, cx, {
                move |driver, cx| {
                    let flows = cx.model().flows.clone();
                    let asked = flows.update(cx, |flows, cx| {
                        flows.command(&own, CommandKind::Driver, None, Some(driver), cx)
                    });
                    cx.spawn(async move |cx| {
                        if let Err(error) = asked.await {
                            cx.update(|cx| crate::kit::tell(error, cx));
                        }
                    })
                    .detach();
                }
            });
            whole = whole.children(fields);
        }
        return whole;
    }
    let (own, title) = (id.clone(), run.title.clone());
    let chats: HashSet<&str> = run
        .agents
        .iter()
        .filter(|agent| run.owns_chat(agent))
        .map(|agent| agent.conversation_id.as_str())
        .collect();
    let chats: Vec<SharedString> = chats.into_iter().map(|own| own.to_owned().into()).collect();
    let back = (run.mode == Mode::Static).then(|| side.read(cx).id().clone());
    let back = back.filter(|back| back != id);
    let gone = if run.mode == Mode::Dynamic {
        "Delete the workflow"
    } else {
        "Delete this run"
    };
    whole.child(
        el("button.soft.danger.w-gone")
            .key("delete")
            .child(icon("trash", 14.))
            .child(gone)
            .press(move |_, window, cx| {
                let doomed = Doomed::Run {
                    chats: chats.clone(),
                };
                dialogs::ask(
                    own.clone(),
                    title.clone().into(),
                    doomed,
                    back.clone(),
                    window,
                    cx,
                );
            }),
    )
}
