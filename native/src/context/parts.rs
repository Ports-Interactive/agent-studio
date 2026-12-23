//! What the views of Model context are drawn with: small quiet lines, what went wrong, forms, and the
//! pieces its list is made of.
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{Button, Heading, Kind, TextStyles, icon, selectable, spoken_state},
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, IntoElement, Live, ParentElement,
    Pixels, Role, SharedString, Stateful, Styled, Window,
    base::input::{InputEvent, InputState},
    div,
    prelude::*,
    px,
};
use std::rc::Rc;

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// One of the pieces down a view, by a name that stays while it is the same one.
pub struct Piece {
    pub key: SharedString,
    pub draw: Draw,
}

impl Piece {
    pub fn new<E: IntoElement>(
        key: impl Into<SharedString>,
        draw: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            draw: Rc::new(move |window, cx| draw(window, cx).into_any_element()),
        }
    }
}

/// A paragraph as 1.x's `p` is: quieter than what it is about, its lines `--leading-normal` high.
pub fn quiet(text: impl IntoElement, size: Pixels, cx: &App) -> Div {
    let look = cx.look();
    div()
        .text_size(size)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(text)
}

/// Words that say how something stands, read out once they come (`role="status"`).
pub fn state(id: impl Into<SharedString>, text: impl Into<SharedString>) -> impl IntoElement {
    let text = text.into();
    spoken_state(id.into(), text.clone(), false)
        .aria_live(Live::Polite)
        .child(text)
}

/// `.error-banner` within a dialog: what went wrong, read out once it comes, to select and copy.
pub fn trouble(id: &str, error: SharedString, cx: &App) -> Stateful<Div> {
    let look = cx.look();
    div()
        .id(SharedString::from(format!("{id}/alert")))
        .role(Role::Alert)
        .flex()
        .flex_none()
        .items_center()
        .px(px(12.))
        .py(px(9.))
        .border_1()
        .border_color(look.danger_border)
        .rounded(look.radius_md)
        .bg(look.danger_soft)
        .text_color(look.danger)
        .text_size(look.text_sm)
        .leading(look.leading_snug)
        .child(
            div()
                .min_w(px(0.))
                .child(selectable(SharedString::from(id.to_owned()), error)),
        )
}

/// A button that copies: its mark is a check once it did.
pub fn copies(id: impl Into<SharedString>, name: impl Into<SharedString>, copied: bool) -> Button {
    let mark = if copied { "check" } else { "copy" };
    Button::icon(id.into(), icon(mark, 14.), name)
}

/// `.text-button`s one after another, a space of the text around them between each two.
pub fn text_button(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Button {
    Button::new(id.into(), label).kind(Kind::Text)
}

/// The heading of a disclosure as `summary` is set in these views: words in the text's own size, after
/// the mark a browser gives them.
pub fn summary(heading: &Heading, words: &'static str, cx: &App) -> Div {
    let look = cx.look();
    let color = look.text_secondary;
    div()
        .flex()
        .w_full()
        .sized(look.text_sm, &look)
        .weight(500.)
        .text_color(color)
        .child(heading.triangle(look.text_sm, color, &look))
        .child(words)
}

/// A field under its label, `apart` from what stands above and below it.
pub fn labelled(
    name: impl Into<SharedString>,
    field: impl IntoElement,
    apart: f32,
    cx: &App,
) -> Div {
    let look = cx.look();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .my(px(apart))
        .weight(500.)
        .text_color(look.text_secondary)
        .child(name.into())
        .child(field)
}

/// A field to type a line in, whose Enter does `enter` as a form's does.
pub fn entered<V: 'static>(
    example: &'static str,
    enter: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Entity<InputState> {
    let field = cx.new(|cx| InputState::new(window, cx).placeholder(example));
    cx.subscribe_in(&field, window, move |view, _, event, window, cx| {
        if matches!(event, InputEvent::PressEnter { .. }) {
            enter(view, window, cx);
        }
    })
    .detach();
    field
}

/// Opens `url` in the user's browser, or answers that it could not.
pub fn open_link(url: &str, cx: &App) -> bool {
    let core = cx.model().client.core();
    core.is_some_and(|core| core.open_url(url))
}
