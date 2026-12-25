//! A card of the graph: what its step is, what it does or what came of it, and the ways out of it.
use super::{Canvas, Card, Status};
use crate::{
    kit::{El, el, icon, time},
    model::{Clock, HasModel},
    ui::made_of,
};
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement as _, KeyDownEvent,
    MouseButton, MouseDownEvent, Pixels, SharedString, Window,
};
use std::rc::Rc;

/// How a card stands on its canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stands {
    pub on: bool,
    pub moving: bool,
    pub fresh: bool,
    /// It can be moved and deleted.
    pub edits: bool,
}

/// How long something took, in as few letters as say it.
pub fn brief(milliseconds: i64) -> String {
    let seconds = milliseconds as f64 / 1000.;
    match seconds {
        s if (60. ..3600.).contains(&s) => format!("{}m", (s / 60.).round()),
        s => time(s),
    }
}

/// How long a card's step took, or has gone on for, told as it passes.
fn long(card: &Card, cx: &mut App) -> Option<String> {
    match card.status {
        Status::Queued | Status::Running | Status::Waiting => {
            let clock = cx.model().clock.clone();
            let now = Clock::read(&clock, cx);
            card.began
                .map(|began| time((now - began).max(0) as f64 / 1000.))
        }
        // One that went more than once tells how often.
        Status::Done | Status::Skipped if card.count.is_empty() => card.took.map(brief),
        _ => None,
    }
}

/// What stands at the end of a card's head: how its step stands in the run.
fn end(card: &Card, long: Option<&String>) -> Vec<El> {
    let light = |sign: &'static str| el(sign);
    let count = (!card.count.is_empty()).then(|| el("small").child(card.count.clone()));
    let long = long.map(|long| el("time").child(long.clone()));
    match card.status {
        Status::Queued | Status::Running | Status::Waiting => {
            let own = match card.status {
                Status::Waiting => light("i.light.wait"),
                _ => light("i.light.work"),
            };
            count.into_iter().chain(long).chain([own]).collect()
        }
        Status::Attention => vec![light("i.light.needs").child("?")],
        Status::Failed => vec![light("i.light.needs.bad").child("!")],
        Status::Held => vec![icon("pause", 13.)],
        Status::Stopped => vec![icon("circle-stop", 13.)],
        Status::Done | Status::Skipped => count
            .into_iter()
            .chain(long)
            .chain([icon("check", 14.).class("w-ok")])
            .collect(),
        Status::Idle | Status::Planned if !card.issue.is_empty() => {
            vec![
                light("i.light.needs.bad")
                    .child("!")
                    .title(card.issue.clone()),
            ]
        }
        Status::Idle | Status::Planned | Status::Ready => Vec::new(),
    }
}

/// Everything a card says, for assistive technology.
fn says(card: &Card, long: Option<&String>) -> String {
    let status = match card.status {
        Status::Idle => card.issue.as_ref(),
        status => status.text(),
    };
    // `1/3` reads as 1 of 3.
    let count = card.count.replace('/', " of ");
    let head = [&*card.title, status, &*count, long.map_or("", |long| long)];
    let does = card.says.iter().map(|part| part.draw().words(true));
    let ways = card
        .ways
        .iter()
        .filter(|_| card.ways.len() > 1)
        .map(|way| way.name.to_string());
    let head = head.into_iter().map(String::from);
    let all = head.chain(does).chain([card.why.to_string()]).chain(ways);
    let all = all.map(|part| {
        part.split(' ')
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    });
    let all = all.filter(|part| !part.is_empty());
    all.collect::<Vec<_>>().join(", ")
}

/// What a card looks like, as a number that changes with it.
pub fn made(card: u64, runs: bool, stands: Stands) -> u64 {
    made_of((card, runs, stands))
}

/// What a key does on the card `id` of `canvas`.
pub fn keys(
    canvas: &Entity<Canvas>,
    id: &SharedString,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    let (canvas, id) = (canvas.clone(), id.clone());
    move |event, window, cx| {
        if canvas.update(cx, |canvas, cx| canvas.key(&id, event, window, cx)) {
            cx.stop_propagation();
        }
    }
}

/// The card, `wide` pixels of the window wide. `runs` where it is one of a run.
pub fn draw(
    card: &Rc<Card>,
    runs: bool,
    stands: Stands,
    wide: Pixels,
    focus: &FocusHandle,
    canvas: &Entity<Canvas>,
    cx: &mut App,
) -> AnyElement {
    let id = card.id.clone();
    let state = if runs { card.status.class() } else { "" };
    let (held, asked, pressed) = (canvas.clone(), canvas.clone(), canvas.clone());
    let (own, own_menu, on) = (id.clone(), id.clone(), id.clone());
    let long = long(card, cx);
    let head = el("span.w-head")
        .child(el("span.w-ic").child(icon(card.icon, 14.)))
        .child(el("b").child(card.title.clone()))
        .children(end(card, long.as_ref()));
    let asks = card.asks.clone().map(|asks| {
        let button = |sign: &'static str, name: &SharedString, yes: bool| {
            let (canvas, question) = (canvas.clone(), asks.question.clone());
            el(sign)
                .key(SharedString::from(format!(
                    "{id}/{}",
                    if yes { "yes" } else { "no" }
                )))
                .child(name.clone())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .press(move |_, _, cx| {
                    cx.stop_propagation();
                    canvas.update(cx, |canvas, cx| canvas.answer(&question, yes, cx));
                })
        };
        el("div.acts.w-acts")
            .child(button("button.go.small", &asks.yes, true))
            .child(button("button.soft.small", &asks.no, false))
    });
    let why = (card.status == Status::Failed && !card.why.is_empty())
        .then(|| el("small.w-why").child(card.why.clone()));
    let several = card.ways.len() > 1;
    let ways = card
        .ways
        .iter()
        .enumerate()
        .filter(|_| several)
        .map(|(at, way)| {
            el("span.w-way")
                .class(if at > 0 { "to-side" } else { "to-down" })
                .class_if(way.name.is_empty(), "bare")
                .class_if(way.took == Some(true), "took")
                .class_if(way.took == Some(false), "not")
                .child(way.name.clone())
        });
    let whole = el("div.w-node")
        .class(card.family.class())
        .class_if(stands.on, "on")
        .class_if(!state.is_empty(), state)
        .class_if(stands.moving, "moving")
        .class_if(stands.fresh, "fresh")
        .key(SharedString::from(format!("card/{id}")))
        .role("button")
        .says(says(card, long.as_ref()))
        .pressed(stands.on)
        .style("position:relative;left:0;top:0")
        // Its width is one of the window, whatever the graph's size.
        .adjust(move |style| style.size.width = Some(wide.into()))
        .focused_by(&focus.clone().tab_stop(true))
        .block_mouse_except_scroll()
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                held.update(cx, |canvas, cx| canvas.take(&own, event, window, cx));
            },
        )
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            asked.update(cx, |canvas, cx| {
                canvas.ask_menu(&own_menu, event.position, cx)
            });
        })
        .on_key_down(keys(canvas, &id))
        // The pointer's press is heard as it lets go, since it may move the card.
        .press(move |press, _, cx| {
            if press.by_keys() {
                pressed.update(cx, |canvas, cx| canvas.choose(Some(on.clone()), cx));
            }
        })
        .child(head)
        .child(el("div.w-in").children(card.says.iter().map(|part| part.draw())))
        .children(asks)
        .children(why)
        .children(ways);
    whole.into_any_element()
}
