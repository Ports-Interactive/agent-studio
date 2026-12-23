//! What the cards of a running reply and the Reservations window draw alike: a label with its command
//! (PcLabel.svelte), the name of a chat that opens it, and how long something goes on.
use super::{title, words};
use crate::{
    format::Millis,
    look::{HasLook, Tokens},
    model::{HasModel, Place},
    ui::{Flow, Held, Hinted, TextStyles, Touchable, part, ringed, touch},
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Hsla, IntoElement, Pixels, SharedString, Styled,
    Window, base, div, prelude::*, px,
};
use std::rc::Rc;

/// `label` as part of `flow`: its description in the flow's own words, and its command in `code`.
pub fn label(flow: Flow, label: &str, code: Hsla) -> Flow {
    words::parts(label).fold(flow, |flow, (part, is_code)| match is_code {
        true => flow.code(part, code),
        false => flow.words(part),
    })
}

/// Whether a chat can be opened: one that was deleted, or what is no chat, cannot.
pub fn opens(chat: &str, cx: &App) -> bool {
    cx.model().workspace.read(cx).row(chat).is_some()
}

pub fn go_to(chat: &SharedString, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Chat(chat.clone()), cx));
}

/// How a chat's name reads among words.
#[derive(Clone, Copy)]
pub struct Named {
    pub weight: f32,
    pub color: Hsla,
    pub underline: Hsla,
    /// The color of one that opens nothing.
    pub plain: Hsla,
}

/// The name of `chat` as part of `flow`, which opens it on a press (`.pc-chat`), or its name alone
/// where it cannot be opened. `own` is the chat that shows it, which reads as this one.
pub fn chat_name(
    flow: Flow,
    id: impl Into<ElementId>,
    chat: &SharedString,
    own: Option<&SharedString>,
    looks: Named,
    window: &mut Window,
    cx: &mut App,
) -> Flow {
    let is_own = own == Some(chat);
    let name = match is_own {
        true => "This chat".into(),
        false => title(chat, cx),
    };
    if is_own || !opens(chat, cx) {
        return flow.said(name, looks.weight, looks.plain);
    }
    let held = Rc::new(Held::new(id, None, true, window, cx));
    // What the pointer does to the lines it takes past its first.
    let rest = touch(&part(&held.id, "rest"), window, cx);
    let underline = match held.hovered() || rest.read(cx).hovered {
        true => looks.color,
        false => looks.underline,
    };
    let (chat, says) = (chat.clone(), name.clone());
    let covers = move |at: usize, room: gpui_kit::Size<Pixels>| -> AnyElement {
        let chat = chat.clone();
        let goes = move |_: &ClickEvent, _: &mut Window, cx: &mut App| go_to(&chat, cx);
        let hint = format!("Open {says}");
        if at > 0 {
            // It is one control all the same, which its first line is for the keyboard and for
            // assistive technology.
            let rest = rest.clone();
            return div()
                .id(part(&held.id, at.to_string()))
                .w(room.width)
                .h(room.height)
                .cursor_pointer()
                .hint(hint)
                .on_hover(move |hovered, _, cx| {
                    rest.update(cx, |rest, cx| {
                        rest.hovered = *hovered;
                        cx.notify();
                    });
                })
                .on_click(goes)
                .into_any_element();
        }
        let button = base::Button::new(held.id.clone())
            .track_focus(&held.focus)
            .touches(&held.touch)
            .w(room.width)
            .h(room.height)
            .cursor_pointer()
            .hint(hint)
            .accessibility_label(says.clone())
            .on_click(goes);
        ringed(button, &held, px(0.)).into_any_element()
    };
    flow.control(name, looks.weight, looks.color, underline, covers)
}

/// Figures that stay as wide while they change.
pub fn figures(text: impl Into<SharedString>, look: &Tokens) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .font_features(look.interface.with(&[("tnum", 1)]))
        .child(text.into())
}

/// How long something goes on that began at `at`, which goes on being told each second.
pub fn going_on(at: Millis, cx: &mut App) -> String {
    let now = cx.clock();
    words::since(at, now)
}

/// The left edge of something bordered by a pixel elsewhere, `wide` and in a color of its own, which
/// goes on around its corners as far as a browser has it.
pub fn edge(wide: f32, color: Hsla, radius: Pixels, look: &Tokens) -> Div {
    // Borders are as wide as whole pixels of the display.
    let whole = |wide: f32| px((wide * look.scale).floor().max(1.) / look.scale);
    let drawn = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(px(60.))
        .rounded(radius)
        .border_t_1()
        .border_b_1()
        .border_l(px(wide))
        .border_color(color);
    div()
        .absolute()
        .top(-whole(1.))
        .bottom(-whole(1.))
        .left(-whole(wide))
        .w(px(wide * 1.8))
        .overflow_hidden()
        .child(drawn)
}

/// Words an agent wrote, which may break within a word that is longer than the line.
pub fn prose(text: &str, size: Pixels, color: Hsla, cx: &App) -> Flow {
    let look = cx.look();
    crate::ui::flow(size, color, &look).words(text)
}

/// A line of text in a card, whose lines are `--leading-normal` high.
pub fn line(look: &Tokens) -> Div {
    div().text_size(look.text_sm).leading(look.leading_normal)
}
