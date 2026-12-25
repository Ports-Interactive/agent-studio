//! What the computer is held for: the cards of a running reply, over the data
//! the page's side has (workspaces/reservations-cards.json).
use super::{Draw, NOW, at};
use agent_studio_native::{
    model::{Model, reservations::Snapshot},
    reservations,
};
use gpui_kit::{App, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::Value;

const CARDS: &str = include_str!("../../workspaces/reservations-cards.json");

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
