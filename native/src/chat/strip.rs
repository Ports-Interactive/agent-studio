//! One quiet line over the message box: how long the last reply took so far, where that time went, and
//! what it changed. A press on the line goes to that moment of the reply. What the side panel tells
//! already is not said twice.
use super::{Of, story};
use crate::{
    frame::{self, Fit},
    kit::{El, el, icon, nums, time},
    look::{HasLook, arranged::Tab},
    model::{Chat, HasModel, Message},
    work::{self, plan::progress},
};
use gpui_kit::{App, Bounds, Entity, Pixels, SharedString, Window, prelude::*, px};
use std::{cell::Cell, rc::Rc};

/// What a reply's time went to, as the line colors it: the model, commands, what it waited for, and all
/// else.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Family {
    Model,
    Tools,
    Hold,
    Rest,
}

impl Family {
    /// Of a kind of the reply's own record of its time (the core's time_spent.rs).
    fn of(kind: &str) -> Self {
        match kind {
            "waiting" | "thinking" | "writing" | "calls" => Self::Model,
            "commands" | "tools" | "agents" => Self::Tools,
            "user" | "background" | "held" | "slot" | "turn" | "resting" => Self::Hold,
            _ => Self::Rest,
        }
    }

    fn class(self) -> &'static str {
        match self {
            Self::Model => "t1",
            Self::Tools => "t2",
            Self::Hold => "t3",
            Self::Rest => "t4",
        }
    }
}

/// A stretch of a reply's time, from and to so many milliseconds into it.
type Stretch = (Family, f64, f64);

/// Where the time of `message` went, up to `took` milliseconds: what its computer recorded, and from there
/// on what its calls tell.
fn stretches(message: &Message, took: f64) -> Vec<Stretch> {
    let mut all: Vec<Stretch> = Vec::new();
    let mut add = |family: Family, from: f64, to: f64| {
        let to = to.min(took);
        if to <= from {
            return;
        }
        match all.last_mut() {
            Some((last, _, end)) if *last == family && from <= *end + 1. => *end = to,
            _ => all.push((family, from, to)),
        }
    };
    let timeline = message.time_spent.as_ref();
    let timeline = timeline.and_then(|spent| spent.timeline.as_ref());
    let mut at = 0.;
    if let Some(timeline) = timeline {
        for run in timeline.runs.chunks_exact(2) {
            let kind = timeline.kinds.get(run[0] as usize);
            let to = at + run[1] as f64;
            add(Family::of(kind.map_or("other", |kind| kind)), at, to);
            at = to;
        }
    }
    // Since then: what ran, and between that the model.
    if at < took {
        let calls = message.tools().filter(|tool| tool.parent_id.is_none());
        let mut calls: Vec<(f64, f64)> = calls
            .filter_map(|tool| {
                let from = tool.start_ms? as f64;
                let runs = tool.status == crate::model::ActivityStatus::Running;
                let to = match runs {
                    true => took,
                    false => from + tool.elapsed_ms? as f64,
                };
                (to > at).then_some((from.max(at), to))
            })
            .collect();
        calls.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (from, to) in calls {
            add(Family::Model, at, from);
            add(Family::Tools, from.max(at), to);
            at = at.max(to);
        }
        add(Family::Model, at, took);
    }
    all
}

/// How long a line is that holds so many milliseconds: it grows in steps, so that what stands on it does
/// not move with every second.
fn scale(took: f64) -> f64 {
    const STEPS: [f64; 15] = [
        60., 90., 120., 180., 300., 420., 600., 900., 1200., 1800., 2700., 3600., 5400., 7200.,
        14400.,
    ];
    let steps = STEPS.iter().map(|step| step * 1000.);
    let mut fits = steps.filter(|step| *step >= took * 1.04);
    fits.next().unwrap_or(took.max(1.))
}

/// What the reply did `at` so many milliseconds into it.
fn did(message: &Message, at: f64) -> SharedString {
    let calls = message.tools().filter(|tool| tool.parent_id.is_none());
    let mut calls = calls.filter(|tool| tool.start_ms.is_some_and(|from| from as f64 <= at));
    calls.next_back().map_or("Began".into(), work::doing)
}

/// The line of the last reply of `chat`, whether it still runs or not, so that nothing moves as it ends.
pub fn strip(chat: &Entity<Chat>, window: &mut Window, cx: &mut App) -> Option<El> {
    if !cx.own().chat.strip {
        return None;
    }
    let (of, runs) = {
        let own = chat.read(cx);
        let reply = own.messages.iter().rev().find(|message| message.is_reply())?;
        let last = own.messages.last().is_some_and(|last| last.id == reply.id);
        let of = Of {
            chat: chat.clone(),
            chat_id: own.id.clone(),
            message: reply.id.clone(),
            last,
            read_only: false,
        };
        (of, reply.is_running())
    };
    let now = if runs { cx.clock() } else { 0 };
    let hovered = window.use_keyed_state("strip/hovered", cx, |_, _| None::<f64>);
    let took = story::took(of.read(cx)?, now) * 1000.;
    let all = scale(took);
    let message = of.read(cx)?;
    let share = |ms: f64| ms / all * 100.;
    let parts = stretches(message, took).into_iter().map(|(family, from, to)| {
        let wide = share(to - from).max(0.15);
        let own = el("i").class(family.class());
        own.style(format!("left:{}%;width:{wide}%", share(from)))
    });
    let line = el("span.tb-line").children(parts.collect::<Vec<_>>());
    let chapters = story::items::chapters(message).into_iter();
    let marks = chapters.filter(|chapter| chapter.from > 0).map(|chapter| {
        el("u").style(format!("left:{}%", share(chapter.from as f64)))
    });
    let marks: Vec<El> = marks.collect();
    let over = hovered.read(cx).map(|at| (at * all).min(took));
    let tip = over.map(|at| {
        let left = if at > all * 0.6 { "left" } else { "right" };
        el("span.tb-tip")
            .class(left)
            .style(format!("left:{}%", share(at)))
            .child(el("b").child(time(at / 1000.)))
            .child(did(message, at))
    });
    let lies: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let told = lies.clone();
    let (moves, goes, leaves) = (hovered.clone(), of.clone(), hovered);
    let bar = el("div.tb")
        .key("strip/line")
        .role("button")
        .says("Go to a moment of this reply")
        .lies(move |bounds, _, _| told.set(bounds))
        .child(line)
        .children(marks)
        .children(tip)
        .on_mouse_move(move |event, _, cx| {
            let own = lies.get();
            let wide = own.size.width.max(px(1.));
            let at = ((event.position.x - own.left()) / wide).clamp(0., 1.);
            moves.update(cx, |own, cx| {
                *own = Some(f64::from(at));
                cx.notify();
            });
        })
        .on_hover(move |over, _, cx| {
            if !over {
                leaves.update(cx, |own, cx| {
                    *own = None;
                    cx.notify();
                });
            }
        })
        .press(move |press, _, cx| {
            let at = f64::from(press.along().unwrap_or(1.)) * all;
            super::go_to_moment(&goes, at.min(took) as u64, cx);
        });
    let total = el("button.st-total")
        .key("strip/total")
        .title("Time and cost")
        .child(time((took / 1000.).max(0.)))
        .press(|_, _, cx| {
            frame::show_in_panel(Tab::Work, Some(frame::At::new("time")), cx);
        });
    let fit = Fit::of(window);
    let beside = {
        let frame = cx.model().frame.read(cx);
        let panel = frame.panel(&of.chat_id, cx);
        !fit.slim()
            && frame.shows_panel(&of.chat_id, fit, cx)
            && panel.tab == Tab::Work
            && panel.at.is_none()
    };
    let facts = (!beside).then(|| facts(&of, cx));
    Some(
        el("div.strip-time")
            .key("strip")
            .child(total)
            .child(bar)
            .children(facts),
    )
}

/// What the reply changed, and how far its plan is.
fn facts(of: &Of, cx: &mut App) -> El {
    let edited = work::edited_by(of, cx);
    let files = &edited.files.files;
    let counts = files.iter().filter_map(|file| file.counts);
    let (add, del) = counts.fold((0, 0), |(add, del), own| (add + own.0, del + own.1));
    let message = of.message.clone();
    let changed = (!files.is_empty()).then(|| {
        el("button")
            .key("strip/files")
            .title("Its changes")
            .child(icon("file-pen", 14.))
            .child(files.len().to_string())
            .child(nums(add as usize, del as usize))
            .press(move |_, _, cx| {
                let at = frame::At::of("reply", message.clone());
                frame::show_in_panel(Tab::Changes, Some(at), cx);
            })
    });
    let plan = of.read(cx).and_then(progress).map(|plan| {
        el("button")
            .key("strip/plan")
            .title(plan.current.clone().unwrap_or("Its plan".into()))
            .child(icon("flag", 14.))
            .child(format!("{}/{}", plan.count, plan.total))
            .press(|_, _, cx| frame::show_in_panel(Tab::Work, None, cx))
    });
    el("span.st-facts").children(changed).children(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_line_grows_in_steps() {
        assert_eq!(scale(0.), 60_000.);
        assert_eq!(scale(59_000.), 90_000.);
        assert_eq!(scale(20_000_000.), 20_000_000.);
    }

    #[test]
    fn its_calls_tell_what_was_not_recorded_yet() {
        let call = |id: &str, from: u64, took: Option<u64>| {
            json!({ "type": "activity", "text": "", "tool": { "id": id, "name": "Bash",
                "category": "tool", "status": if took.is_some() { "complete" } else { "running" },
                "startMs": from, "elapsedMs": took } })
        };
        let reply: Message = serde_json::from_value(json!({
            "id": "r", "role": "assistant", "status": "running",
            "blocks": [call("a", 1_000, Some(2_000)), call("b", 6_000, Some(1_000)), call("c", 9_000, None)],
            "timeSpent": { "version": 1, "revision": 1, "runId": "r", "spent": {},
                "timeline": { "kinds": ["waiting", "commands"], "runs": [0, 1_000, 1, 2_000, 0, 1_000] } },
        }))
        .unwrap();
        assert_eq!(
            stretches(&reply, 10_000.),
            [
                (Family::Model, 0., 1_000.),
                (Family::Tools, 1_000., 3_000.),
                (Family::Model, 3_000., 6_000.),
                (Family::Tools, 6_000., 7_000.),
                (Family::Model, 7_000., 9_000.),
                (Family::Tools, 9_000., 10_000.),
            ]
        );
    }
}
