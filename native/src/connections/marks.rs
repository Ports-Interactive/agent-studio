//! The small parts this page is written with: its hints and warnings, and the marks of agents and
//! accounts.
use crate::{
    look::{HasLook, Tokens},
    model::Provider,
    ui::{TextStyles, glyph_font, icon, provider_color, provider_glyph},
};
use gpui_kit::{
    App, Div, ElementId, IntoElement, ParentElement, Pixels, Role, SharedString, Stateful, Styled,
    Text, div, prelude::*, px,
};

/// `.provider-icon` as a card's heading has it, smaller than elsewhere.
pub fn agent_icon(provider: Provider, cx: &App) -> impl IntoElement {
    let look = cx.look();
    let color = provider_color(provider);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(32.))
        .rounded(look.radius_md)
        .border_1()
        .border_color(color.opacity(0.22))
        .bg(color.opacity(0.11))
        .text_color(look.provider_ink(color))
        .font(glyph_font())
        .text_size(px(18.))
        .leading(1.)
        .child(provider_glyph(provider))
}

/// The words of a heading, by which assistive technology goes through the page.
pub fn titled(words: impl Into<SharedString>, level: usize) -> Stateful<Div> {
    let words = words.into();
    div()
        .id(words.clone())
        .role(Role::Heading)
        .aria_level(level)
        .aria_label(words.clone())
        .child(words)
}

/// Words that assistive technology reads too, told apart by themselves within what holds them.
pub fn read(words: impl Into<SharedString>) -> Text {
    let words = words.into();
    Text::new(words.clone().into(), words)
}

/// `.connection-hint`: a line about an account.
pub fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    let look = cx.look();
    div()
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .text_color(look.text_muted)
        .child(read(text))
}

/// A hint that asks for the user, with a sign before it.
pub fn attention(text: impl Into<SharedString>, cx: &App) -> Div {
    let look = cx.look();
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .weight(500.)
        .text_color(look.warning)
        .child(icon("circle-alert", 14.).color(look.warning))
        .child(div().min_w(px(0.)).child(read(text)))
}

/// `said`, as assistive technology tells it once it comes.
pub fn told(said: Div, id: impl Into<ElementId>, role: Role, text: &str) -> Stateful<Div> {
    said.id(id).role(role).aria_label(text.to_owned())
}

/// `.sync-error`: what went wrong, where it is about.
pub fn warning(text: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let look = cx.look();
    let text = text.into();
    let said = div()
        .text_size(look.text_sm)
        .leading(look.leading_normal)
        .text_color(look.warning)
        .child(text.clone());
    told(said, text.clone(), Role::Alert, &text)
}

/// How far down an icon beside the first line of a hint that wraps stands: its middle at the
/// line's, which grows faster than the icon as the interface's text does.
pub fn beside_first_line(look: &Tokens) -> Pixels {
    look.text_px(10.59) - look.control_px(6.75)
}

/// Text of `size` in a line of the page's own, as a `span` stands in a block: the line is as high
/// as the page's text asks for, and both stand on one baseline.
pub fn in_line(size: Pixels, text: impl IntoElement, look: &Tokens) -> Div {
    standing(look.baseline(size), look.line(size), look).child(div().sized(size, look).child(text))
}

/// What `state` and `connection_badge` draw in a line of the page's own. As an `inline-flex` it
/// stands there on the foot of its dot, `dot` wide, whose own text tells it no baseline.
pub fn dot_in_line(dot: f32, says: impl IntoElement, look: &Tokens) -> Div {
    let high = look.line(look.text_xs);
    standing(high / 2. + px(dot / 2.), high, look).child(div().flex().child(says))
}

/// A line of the page's own text around a box `high`, whose baseline lies `baseline` below its top.
fn standing(baseline: Pixels, high: Pixels, look: &Tokens) -> Div {
    let down = look.baseline(look.text_md) - baseline;
    div().h(look.line(look.text_md).max(down + high)).pt(down)
}

/// `.fleet-actions`: what can be done, side by side.
pub fn actions() -> Div {
    div().flex().flex_wrap().items_center().gap(px(10.))
}

/// A dot in a line of text with what it says beside it, which is lit where it is good
/// (`.computer-state`).
pub fn state(text: &'static str, good: bool, cx: &App) -> impl IntoElement + use<> {
    let look = cx.look();
    let (color, dot) = match good {
        true => (look.success, look.success),
        false => (look.text_muted, look.text_faint),
    };
    let halo = gpui_kit::BoxShadow {
        color: look.success_soft,
        offset: gpui_kit::point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(3.),
        inset: false,
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .sized(look.text_xs, &look)
        .weight(500.)
        .whitespace_nowrap()
        .text_color(color)
        .child(
            div()
                .flex_none()
                .size(px(6.))
                .rounded_full()
                .bg(dot)
                .when(good, |this| this.shadow(vec![halo])),
        )
        .child(read(text))
}
