//! What a running reply does now: a last line under its work where none of its entries says it, or, where
//! the work is summed up, a card with a look inside the step.
use super::{
    came,
    items::{Sort, Stretch, What},
    step::Told,
    tree::{Leaf, leaf},
};
use crate::{
    chat::Of,
    format,
    kit::{El, el, icon, nums, time},
    look::{
        HasLook,
        arranged::{Live, Work as Shows},
    },
    model::{HasModel, StepStatus, Tool},
    reservations::{self, LiveSign},
    ui::made_of,
    work::{self, action, lane::Lane, outcome::Outcome, timeline::tool_at},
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

/// The call the reply is at, by its block.
fn running(lane: &Lane, cx: &App) -> Option<usize> {
    let message = lane.message(cx)?;
    let work = lane.work.borrow();
    let mut calls = work.timeline.calls.iter().rev().take(64);
    let runs = |at: &&usize| {
        let tool = tool_at(message, **at);
        tool.is_some_and(|tool| {
            tool.parent_id.is_none()
                && tool.waiting != Some(true)
                && lane.outcome(message, tool, cx) == Outcome::Running
        })
    };
    calls.find(runs).copied()
}

fn does(of: &Of, lane: &Lane, answers: bool, cx: &mut App) -> Option<Does> {
    let message = of.read(cx)?;
    if !message.is_running() || message.held_for_answer() || message.is_compacting() {
        return None;
    }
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
        return Some(Does {
            verb: told.verb(),
            what: told.what(),
            since: began.zip(started).map(|(began, at)| began + at),
            call: Some(call),
            ..Does::default()
        });
    }
    if let Some(held) = reservations::live_label(of, cx) {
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
    let does = does(of, lane, answers, cx)?;
    let own = cx.own();
    if own.chat.work != Shows::Read {
        return Some(match own.chat.live {
            Live::Card => card(of, lane, does, cx),
            Live::Line => as_line(of, does),
        });
    }
    let mut items = stretches.iter().rev().flat_map(|own| own.items.iter().rev());
    let shows = |call: usize| {
        let mut items = items.by_ref().take(64);
        items.any(|item| match &item.what {
            What::Looks(calls) | What::Step(calls) | What::Group(calls) => calls.contains(&call),
            _ => false,
        })
    };
    if does.call.is_some_and(shows) {
        return None;
    }
    let version = made_of((&does.verb, &does.what, does.since, does.waits));
    Some(
        leaf(of.key("now"), version, || el("section.en.head-en"), move |own, _, cx| {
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
            let what = does.what.as_ref().map(|what| format!(" {what}")).unwrap_or_default();
            let own = own.role("status").says(format!("{}{what}", does.verb));
            own.child(el("span.sg").child(mark)).child(line)
        })
        .told_whole(),
    )
}

/// How long something goes on that began at `since`.
fn passed(since: Option<i64>, cx: &mut App) -> Option<El> {
    let passed = (cx.clock() - since?).max(0) as f64 / 1000.;
    Some(el("time").child(time(passed)))
}

/// One line of it, without a look inside.
fn as_line(of: &Of, does: Does) -> Leaf {
    let version = made_of((&does.verb, &does.what, does.since));
    let draw = move |own: El, _: &mut Window, cx: &mut App| {
        own.child(el("div.live-in").child(step(&does, None, cx)))
    };
    leaf(of.key("now"), version, || el("section.live.as-line"), draw).told_whole()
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

/// Said once, and moving: the step with a look inside it, the plan, and who helps.
fn card(of: &Of, lane: &Rc<Lane>, does: Does, cx: &App) -> Leaf {
    let changes = of.read(cx).map_or(0, |message| message.changes);
    let generation = work::generation(&of.message, cx);
    let version = made_of((&does.verb, &does.what, does.since, changes, generation));
    let (of, lane) = (of.clone(), lane.clone());
    leaf(of.key("now"), version, || el("section.live"), move |own, window, cx| {
        // The step it is at, or the one before while it thinks.
        let last = does.call.or_else(|| lane.work.borrow().timeline.calls.last().copied());
        let told = last.and_then(|at| {
            let message = lane.message(cx)?;
            Told::of(&lane, message, at, cx)
        });
        let past = does.call.is_none();
        let look = told.map(|told| {
            let look = el("div.look-in").class_if(past, "past");
            match told.sort {
                Sort::Read | Sort::Other | Sort::Agents => look,
                _ => look.children(came::came(&lane, &told, false, window, cx)),
            }
        });
        let plan = of.read(cx).and_then(|message| message.plan.clone());
        let plan = plan.map(|plan| {
            let class = |status: StepStatus| match status {
                StepStatus::Complete => "done",
                StepStatus::Running => "now",
                _ => "",
            };
            let steps = plan.steps.iter();
            let parts = steps.map(|step| el("i").class_if(true, class(step.status)));
            let now = plan.steps.iter().find(|step| step.status == StepStatus::Running);
            el("button.plan")
                .key(of.key("now/plan"))
                .child(el("span.segs").children(parts.collect::<Vec<_>>()))
                .children(now.map(|now| el("span").child(now.title.clone())))
                .press(|_, _, cx| {
                    crate::frame::show_in_panel(crate::look::arranged::Tab::Work, None, cx);
                })
        });
        let inside = el("div.live-in")
            .child(step(&does, None, cx))
            .children(look)
            .children(plan);
        own.child(inside)
    })
}
