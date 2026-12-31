//! What a running reply does now: a last line under its work where none of its entries says it, or, where
//! the work is summed up, a card with a look inside the step.
use super::{
    glance,
    items::{Stretch, What},
    step::{Told, counts},
    tree::{Leaf, leaf},
};
use crate::{
    chat::Of,
    format,
    kit::{El, el, icon, many, nums, time},
    look::{
        HasLook,
        arranged::{Live, Thoughts, Work as Shows},
    },
    model::{Block, HasModel, Message, StepStatus, Tool},
    reservations::{self, LiveSign},
    ui::made_of,
    viewers,
    work::{
        self, action,
        lane::Lane,
        outcome::Outcome,
        plan::{self, Step},
        timeline::tool_at,
    },
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// What the reply does now, in a few words.
#[derive(Clone, Debug, Default, PartialEq)]
struct Does {
    verb: SharedString,
    what: Option<SharedString>,
    /// The icon of something that waits, where the light of one at work would say another thing.
    waits: Option<&'static str>,
    hint: Option<&'static str>,
    /// When it began, in milliseconds since 1970.
    since: Option<i64>,
    /// The call it is, by its block.
    call: Option<usize>,
}

/// The call the reply is at, by its block. Those that help it work beside it: one that goes on meanwhile
/// is at something else.
fn running(lane: &Lane, cx: &App) -> Option<usize> {
    let message = lane.message(cx)?;
    let last = message.blocks.len().saturating_sub(1);
    let work = lane.work.borrow();
    let mut calls = work.timeline.calls.iter().rev().take(64);
    let runs = |at: &&usize| {
        let tool = tool_at(message, **at);
        tool.is_some_and(|tool| {
            tool.parent_id.is_none()
                && tool.waiting != Some(true)
                && (tool.agents.is_empty() || **at == last)
                && lane.outcome(message, tool, cx) == Outcome::Running
        })
    };
    calls.find(runs).copied()
}

/// Whether something at the end of the reply says what it does.
fn says(message: &Message) -> bool {
    message.is_running() && !message.held_for_answer() && !message.is_compacting()
}

/// What the reply is thinking, by its block.
fn thinking(message: &Message) -> Option<(usize, &SharedString)> {
    match message.blocks.last()? {
        Block::Reasoning(own) => Some((message.blocks.len() - 1, &own.text)),
        _ => None,
    }
}

/// The step the end of a running reply tells, where its work is summed up: the call it is at, or what it
/// thinks.
pub fn told(lane: &Lane, cx: &App) -> Option<usize> {
    let message = lane.message(cx).filter(|message| says(message))?;
    if message.rests().is_some() || message.background_wait.is_some() {
        return None;
    }
    running(lane, cx).or_else(|| Some(thinking(message)?.0))
}

fn does(of: &Of, lane: &Lane, answers: bool, cx: &mut App) -> Option<Does> {
    let message = of.read(cx).filter(|message| says(message))?;
    let began = format::parse(&message.created_at);
    if let Some((until, _)) = message.rests() {
        return Some(Does {
            verb: action::resting(until as i64, cx.clock()).into(),
            waits: Some("moon"),
            hint: Some("A message sent now wakes it."),
            ..Does::default()
        });
    }
    if message.background_wait.is_some() {
        return Some(Does {
            verb: "Waiting for background work".into(),
            waits: Some("hourglass"),
            hint: Some("A message sent now goes at once."),
            ..Does::default()
        });
    }
    if let Some(call) = running(lane, cx) {
        let message = of.read(cx)?;
        let told = Told::of(lane, message, call, cx)?;
        let started = told.tool.start_ms.map(|at| at as i64);
        let (verb, what) = match viewers::sending(&told.tool) {
            Some(files) => ("Sending".into(), Some(files)),
            None => (told.verb(), told.what()),
        };
        return Some(Does {
            verb,
            what,
            since: began.zip(started).map(|(began, at)| began + at),
            call: Some(call),
            ..Does::default()
        });
    }
    let held = match of.within(cx) {
        Some(_) => None,
        None => reservations::live_label(of, cx),
    };
    if let Some(held) = held {
        return Some(Does {
            verb: held.says,
            waits: (held.sign != LiveSign::Runs).then_some("hourglass"),
            ..Does::default()
        });
    }
    let message = of.read(cx)?;
    let ends = message.tools().filter_map(|tool| {
        let own = |tool: &Tool| Some(tool.start_ms? + tool.elapsed_ms?);
        own(tool)
    });
    let last = ends.max().unwrap_or(0) as i64;
    Some(Does {
        verb: if answers { "Writing" } else { "Thinking" }.into(),
        since: began.map(|began| began + last),
        ..Does::default()
    })
}

/// What stands at the end of a running reply's work, unless an entry of it says as much.
pub fn head(
    of: &Of,
    lane: &Rc<Lane>,
    stretches: &[Stretch],
    answers: bool,
    cx: &mut App,
) -> Option<Leaf> {
    let mut does = does(of, lane, answers, cx)?;
    let own = cx.own();
    if own.chat.work != Shows::Read {
        // It says how long the reply takes.
        does.since = of
            .read(cx)
            .and_then(|message| format::parse(&message.created_at));
        return Some(card(of, lane, does, own.chat.live == Live::Line, cx));
    }
    let mut items = stretches
        .iter()
        .rev()
        .flat_map(|own| own.items.iter().rev());
    let shows = |call: usize| {
        let mut items = items.by_ref().take(64);
        items.any(|item| match &item.what {
            What::Looks(calls) | What::Step(calls) | What::Group(calls) => calls.contains(&call),
            _ => false,
        })
    };
    // One that has a card of what it makes tells of itself below that.
    let has_card = |call: usize| {
        let tool = lane.message(cx).and_then(|message| tool_at(message, call));
        tool.is_some_and(viewers::is_coming)
    };
    if does.call.filter(|call| !has_card(*call)).is_some_and(shows) {
        return None;
    }
    // What it thinks is told where that shows, as far as it has come.
    let last = stretches.iter().rev().find_map(|own| own.items.last());
    if let Some(What::Thought(at)) = last.map(|item| &item.what)
        && does.call.is_none()
        && does.waits.is_none()
        && of
            .read(cx)
            .and_then(thinking)
            .is_some_and(|(own, _)| own == *at)
    {
        return None;
    }
    let version = made_of((&does.verb, &does.what, does.since, does.waits));
    Some(
        leaf(
            of.key("now"),
            version,
            || el("section.en.head-en"),
            move |own, _, cx| {
                let mark = match does.waits {
                    Some(name) => el("i.sg-in").child(icon(name, 15.)),
                    None => el("i.light.work"),
                };
                let line = el("p.en-sum")
                    .child(does.verb.clone())
                    .children(does.what.clone().map(|what| el("code").child(what)))
                    .children(passed(does.since, cx));
                let line = match does.hint {
                    Some(hint) => line.title(hint),
                    None => line,
                };
                let what = does
                    .what
                    .as_ref()
                    .map(|what| format!(" {what}"))
                    .unwrap_or_default();
                let own = own.role("status").says(format!("{}{what}", does.verb));
                own.child(el("span.sg").child(mark)).child(line)
            },
        )
        .told_whole(),
    )
}

/// What it does now as a part of the window by itself.
fn apart(own: El) -> El {
    own.role("region").says("Working")
}

/// How long something goes on that began at `since`.
fn passed(since: Option<i64>, cx: &mut App) -> Option<El> {
    let passed = (cx.clock() - since?).max(0) as f64 / 1000.;
    Some(el("time").child(time(passed)))
}

fn step(does: &Does, changed: Option<(usize, usize)>, cx: &mut App) -> El {
    el("div.step")
        .child(match does.waits {
            Some(name) => icon(name, 14.),
            None => el("i.light.work"),
        })
        .child(el("span.verb").child(does.verb.clone()))
        .children(does.what.clone().map(|what| el("code").child(what)))
        .children(changed.map(|(add, del)| nums(add, del)))
        .children(passed(does.since, cx))
}

/// What goes on beside the step it is at: the agents that help it, and its work in the background.
fn beside(of: &Of, cx: &mut App) -> Option<String> {
    // The chats a sub-agent's chat started help that one.
    let alone = of.within(cx).is_some();
    let rows = cx.model().workspace.read(cx).all();
    let chats = rows.started().filter(|row| {
        let by = row.started_by.as_ref().filter(|_| !alone);
        by.is_some_and(|by| by.chat_id == of.chat_id) && row.running().is_some()
    });
    let helps = chats.count() + work::agents(of, cx).len();
    let aside = work::asides(of, cx).len();
    let helps = (helps > 0).then(|| many(helps, "agent", "agents"));
    let aside = (aside > 0).then(|| format!("{aside} in the background"));
    let all: Vec<String> = helps.into_iter().chain(aside).collect();
    (!all.is_empty()).then(|| all.join(", "))
}

/// How many of its last calls are looked through for something to see.
const BEFORE: usize = 12;

/// What there is to see of what it does: of its call, else what it thinks where that is said nowhere else,
/// else the steps of its plan around the one it is at, else what it saw last.
fn look(
    does: &Does,
    lane: &Rc<Lane>,
    steps: &[Step],
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    let frame = |own: El| el("div.look-in").child(own);
    let told = |at: usize, window: &mut Window, cx: &mut App| {
        let message = lane.message(cx)?;
        let told = Told::of(lane, message, at, cx)?;
        glance::glance(lane, &told, window, cx)
    };
    let own = match does.call {
        Some(at) => told(at, window, cx),
        None => {
            let folded = cx.own().chat.thoughts != Thoughts::Plain;
            let message = lane.message(cx).filter(|_| folded);
            let text = message.and_then(|message| Some(thinking(message)?.1.trim_start()));
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                return Some(frame(glance::thought(text)).class("ends"));
            }
            glance::plan(steps)
        }
    };
    if let Some(own) = own {
        return Some(frame(own));
    }
    let before: Vec<usize> = {
        let work = lane.work.borrow();
        let calls = work.timeline.calls.iter().rev().copied();
        calls
            .filter(|at| Some(*at) != does.call)
            .take(BEFORE)
            .collect()
    };
    let last = before.into_iter().find_map(|at| told(at, window, cx))?;
    Some(frame(last).class("past"))
}

/// Said once, and moving: the step with a look inside it unless that is to be one `line`, the plan, and who
/// helps.
fn card(of: &Of, lane: &Rc<Lane>, does: Does, line: bool, cx: &mut App) -> Leaf {
    let changes = of.read(cx).map_or(0, |message| message.changes);
    let generation = work::generation(&of.message, cx);
    let more = beside(of, cx);
    // Its plan leads to Work, which may show already.
    let is_there = crate::frame::is_in_panel(crate::look::arranged::Tab::Work, cx);
    let version = made_of((
        &does.verb, &does.what, does.since, changes, generation, &more, is_there,
    ));
    let (of, lane) = (of.clone(), lane.clone());
    let sign: fn() -> El = match line {
        true => || apart(el("section.live.as-line")),
        false => || apart(el("section.live")),
    };
    leaf(of.key("now"), version, sign, move |own, window, cx| {
        let planned = of.chat.read(cx).planned(&of.message);
        let steps = planned.and_then(plan::steps).unwrap_or_default();
        let look = if line {
            None
        } else {
            look(&does, &lane, &steps, window, cx)
        };
        let plan = (!steps.is_empty() || more.is_some()).then(|| {
            let class = |status: StepStatus| match status {
                StepStatus::Complete => "done",
                StepStatus::Running => "now",
                _ => "",
            };
            let parts = steps.iter().map(|step| match class(step.status) {
                "" => el("i"),
                class => el("i").class_if(true, class),
            });
            let now = steps.iter().find(|step| step.status == StepStatus::Running);
            let segs =
                (!steps.is_empty()).then(|| el("span.segs").children(parts.collect::<Vec<_>>()));
            let button = el("button.plan").key(of.key("now/plan"));
            let button = match is_there {
                true => button.attr("aria-current", "true"),
                false => button,
            };
            button
                .children(segs)
                .children(now.map(|now| el("span").child(now.title.clone())))
                .children(more.clone().map(|more| el("span.more").child(more)))
                .press(|_, _, cx| {
                    crate::frame::show_in_panel(crate::look::arranged::Tab::Work, None, cx);
                })
        });
        let changed = does.call.and_then(|at| {
            let work = lane.work.borrow();
            let message = lane.message(cx)?;
            let edit = work.edit(message, &tool_at(message, at)?.id)?;
            Some(counts(edit.files.iter()))
        });
        let inside = el("div.live-in")
            .child(step(&does, changed, cx))
            .children(look)
            .children(plan);
        own.child(inside)
    })
}
