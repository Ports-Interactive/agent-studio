//! What the computer is held for: the cards of a running reply and the marks of a row, over the data
//! the page's side has (workspaces/reservations-cards.json).
use super::{Draw, NOW, at, over};
use agent_studio_native::{
    look::HasLook,
    model::{HasModel, Model, reservations::Snapshot},
    reservations::{self, Mark, MarkKind},
    ui::measured,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::Value;

const CARDS: &str = include_str!("../../workspaces/reservations-cards.json");
const WINDOW: &str = include_str!("../../workspaces/reservations-window.json");

/// A card's name, whose it is and how the computer is held.
type Card = (&'static str, String, Snapshot);

fn read(cards: &Value) -> Vec<Card> {
    let cards = cards.as_object().unwrap().iter();
    let read = |(name, card): (&String, &Value)| {
        let name: &'static str = name.clone().leak();
        let chat = card["chat"].as_str().unwrap().to_owned();
        (
            name,
            chat,
            serde_json::from_value(card["state"].clone()).unwrap(),
        )
    };
    let mut cards: Vec<Card> = cards.map(read).collect();
    // The page has them in the order they are written in, which serde_json does not keep.
    cards.sort_by_key(|(name, ..)| CARDS.find(&format!("\"{name}\": {{\n   \"chat\"")));
    cards
}

/// The cards of `part`, `across` in a row, each `wide` and `high` below the one above it.
pub fn cards(part: &str, across: usize, [wide, high]: [f32; 2], cx: &mut App) -> Draw {
    let data: Value = serde_json::from_str(CARDS).unwrap();
    let cards = read(&data[part]);
    Model::stage(data, NOW, cx);
    Box::new(move |_: &mut Window, cx: &mut App| {
        let placed = cards.iter().enumerate().map(|(nth, (name, chat, state))| {
            let left = 24. + (nth % across) as f32 * (wide + 24.);
            let cards = reservations::cards(name, state, chat, cx);
            at(left, 16. + (nth / across) as f32 * high)
                .w(px(wide))
                .children(cards.into_iter().next())
        });
        div()
            .children(placed.collect::<Vec<_>>())
            .into_any_element()
    })
}

pub fn marks(_: &mut Window, cx: &mut App) -> AnyElement {
    let mark = |kind, measuring| Mark {
        kind,
        measuring,
        title: "".into(),
    };
    let marks = [
        ("waiting", mark(MarkKind::Reserving, false)),
        ("measuring", mark(MarkKind::Reserving, true)),
        ("held", mark(MarkKind::Waiting, false)),
        ("build", mark(MarkKind::Build, false)),
        ("tests", mark(MarkKind::Tests, false)),
        ("game", mark(MarkKind::Game, false)),
        ("train", mark(MarkKind::Train, false)),
        ("turn", mark(MarkKind::Turn, false)),
    ];
    let marks = marks.map(|(name, mark)| measured(name, reservations::sign(name, &mark, cx)));
    let still = reservations::still_gauge("still", 14., cx.look().text);
    at(24., 24.)
        .flex()
        .gap(px(26.))
        .child(measured("still", still))
        .children(marks)
        .into_any_element()
}

/// The Reservations window on `day`: how the computer stands, and the history it kept.
pub fn window(day: &str, cx: &mut App) -> Draw {
    let data: Value = serde_json::from_str(WINDOW).unwrap();
    let (state, history) = (data[day]["state"].clone(), data[day]["history"].clone());
    let staged = Model::stage(data, NOW, cx);
    staged.answers("pc_history", move |_| Ok(history.clone()));
    cx.model().client.clone().tell("studio-pc", &state, cx);
    reservations::open(cx);
    Box::new(|_, cx| over(cx))
}

/// The gauge at a sidebar's foot: at rest, while chats wait and while one measures.
pub fn gauge(cx: &mut App) -> Draw {
    Model::stage(serde_json::json!({}), NOW, cx);
    Box::new(|_, cx| {
        let look = cx.look();
        let states = [None, Some("draining"), Some("open")];
        let feet = states.into_iter().enumerate().map(|(nth, phase)| {
            let now = serde_json::json!({ "reservations": phase.iter().map(|phase| {
                serde_json::json!({ "id": "pc-1", "conversationId": "bench", "phase": phase,
                    "purpose": "Frame times", "askedAt": NOW, "waitingFor": [], "held": 1 })
            }).collect::<Vec<_>>() });
            let now: Snapshot = serde_json::from_value(now).unwrap();
            at(24., 24. + nth as f32 * 60.)
                .w(px(232.))
                .flex()
                .items_center()
                .gap(px(2.))
                .pt(px(8.))
                .pb(px(10.))
                .border_t_1()
                .border_color(look.border)
                .child(reservations::gauge_of(("gauge", nth), &now, cx))
        });
        div().children(feet.collect::<Vec<_>>()).into_any_element()
    })
}
