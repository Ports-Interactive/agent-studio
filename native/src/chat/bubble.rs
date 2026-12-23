//! What the user wrote: their message in its bubble at the right edge of the conversation, with its
//! images over it and Rewind beneath, and what they told a running reply, which stands between two
//! parts of it.
use super::{Of, Piece, days::clock, message::Room, parts::Part, quiet::quiet, readable::readable};
use crate::{
    history,
    look::{HasLook, Tokens},
    model::Image,
    motion::{EASE, moving},
    text::Said,
    ui::{TextStyles, Touchable, faded, icon, measured, touch},
    viewers,
};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString,
    Stateful, StatefulInteractiveElement, Styled, div, prelude::*, px, relative,
};

/// How much of the conversation's width a bubble takes at most, and how wide it gets.
const SHARE: f32 = 0.86;
const WIDEST: f32 = 680.;

/// Words in a bubble (`.user-text`), the only ones of their piece.
pub fn bubble(text: impl Into<SharedString>, look: &Tokens) -> Stateful<Div> {
    let corners = look.bubble_radius;
    readable("bubble", text)
        .max_w_full()
        .px(px(15.))
        .py(px(10.))
        .bg(look.bubble_bg)
        .border_1()
        .border_color(look.bubble_border)
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .rounded_bl(corners.bottom_left)
        .font(look.chat.font(gpui_kit::FontWeight(400.)))
        .text_size(look.chat_size)
        .leading(look.leading_prose - 0.1)
        .text_color(look.bubble_text)
}

/// The images `ids` names among those of the message, or all of them.
fn images(of: &Of, ids: Option<&[SharedString]>, cx: &App) -> Vec<Image> {
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let of_these = |image: &&Image| ids.is_none_or(|ids| ids.contains(&image.id));
    message.images.iter().filter(of_these).cloned().collect()
}

/// A message of the user's own.
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    let Some(message) = of.read(cx) else {
        return Vec::new();
    };
    let (text, changes) = (SharedString::from(message.text()), message.changes);
    let sent = clock(&message.created_at);
    let of = of.clone();
    let said = text.clone();
    let mine = Piece::new(of.key("mine"), changes, move |window, cx| {
        let look = cx.look();
        let id = ElementId::from(of.key("mine"));
        let touched = touch(&id, window, cx);
        let hovered = touched.read(cx).hovered;
        let attached = images(&of, None, cx);
        let attached = (!attached.is_empty())
            .then(|| viewers::attached(&of, &attached, cx))
            .flatten();
        let name = match &sent {
            Some(sent) => format!("You, {sent}"),
            None => "You".into(),
        };
        let widest = look.chat_px(WIDEST);
        let content = div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(8.))
            .max_w(widest)
            .children(attached)
            .when(!text.is_empty(), |this| {
                this.child(measured("bubble", bubble(text.clone(), &look)))
            });
        let rewinds = (!of.read_only).then(|| rewind(&of, hovered, window, cx));
        div()
            .id(id)
            .touches(&touched)
            .role(gpui_kit::Role::Article)
            .aria_label(name)
            .relative()
            .flex()
            .flex_col()
            .items_end()
            // Its own, so that the pointer is at the message there too.
            .pt(px(14.))
            .pb(px(6.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .max_w(relative(SHARE))
                    .child(content),
            )
            .children(rewinds)
            .into_any_element()
    });
    vec![mine.says(move |_| Said::one(said.clone()))]
}

/// Rewind here, quiet below the bubble until that is hovered or it has the keyboard.
fn rewind(of: &Of, hovered: bool, window: &mut gpui_kit::Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let id = ElementId::from(of.key("rewind"));
    let focused = window
        .use_keyed_state((id.clone(), "within"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let within = focused.contains_focused(window, cx) && window.last_press_was_keyboard();
    let shown = if hovered || within { 1. } else { 0. };
    let over = look.duration_fast;
    let shown = moving(&id, "shown", shown, over, EASE, window, cx);
    let held = history::is_held(&of.chat_id, cx);
    let (chat, message) = (of.chat_id.clone(), of.message.clone());
    let action = quiet(id, "Rewind here", move |_, cx| {
        history::rewind(&chat, Some(&message), cx)
    });
    let row = div()
        .track_focus(&focused)
        .mt(px(4.))
        .sized(look.text_xs, &look)
        .child(action.icon("rewind").disabled(held));
    faded(measured("rewind", row), shown).into_any_element()
}

/// A steer, between two parts of the reply that took it (`.steer-message`): the user's bubble, marked
/// as one above it. `above` and `below` are the room it has.
pub fn steer(of: &Of, part: &Part, above: f32, below: f32, cx: &App) -> Option<Piece> {
    let message = of.read(cx)?;
    let steer = message.steering.get(part.steer?)?;
    let place = message.steering_places.iter();
    let place = place.clone().find(|place| place.id == steer.id);
    let (text, carried) = (
        steer.text.clone(),
        place.and_then(|place| place.images.clone()),
    );
    let confirmed = part.since.as_ref().and_then(|at| clock(at));
    let changes = message.changes;
    let (of, said) = (of.clone(), text.clone());
    let steer = Piece::new(
        of.key(format!("steer/{}", steer.id)),
        changes,
        move |_, cx| {
            let look = cx.look();
            let attached = carried.as_deref().map(|ids| images(&of, Some(ids), cx));
            let attached = attached
                .filter(|images| !images.is_empty())
                .and_then(|images| viewers::attached(&of, &images, cx));
            let name = match &confirmed {
                Some(at) => format!("Steering message, you, {at}"),
                None => "Steering message, you".into(),
            };
            let mark = div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_color(look.text_muted)
                .text_size(look.text_xs)
                .leading(1.)
                .weight(500.)
                .child(icon("ship-wheel", 13.).color(look.accent_strong))
                .child("Steer");
            let content = div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(6.))
                .max_w(look.chat_px(WIDEST))
                .child(mark)
                .children(attached)
                .child(bubble(text.clone(), &look).border_color(look.accent_border));
            div()
                .id("steer")
                .role(gpui_kit::Role::Group)
                .aria_label(name)
                .flex()
                .flex_col()
                .items_end()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .max_w(relative(SHARE))
                        .child(measured("steer", content)),
                )
                .into_any_element()
        },
    );
    let steer = steer.says(move |_| Said::one(said.clone()));
    Some(steer.within(Room {
        above,
        below,
        ..Room::default()
    }))
}
