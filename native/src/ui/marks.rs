//! The small signs of styles.css: a spinner, an account's color, a connection's state, an agent's
//! glyph, and the banners that tell something.
use super::{Button, Kind, TextStyles, icon};
use crate::look::{HasLook, mix};
use gpui_kit::{
    AnyElement, App, BoxShadow, Hsla, IntoElement, ParentElement, SharedString, Styled,
    TimedTransformation, Transformation, div, point, prelude::*, px, svg,
};
use std::time::Duration;

/// Spinner.svelte: an icon that turns once a second while something is under way. The window turns
/// it at each frame without drawing anything again.
pub fn spinner(size: f32, color: Hsla, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return icon("loader-circle", size).color(color).into_any_element();
    }
    let turn = TimedTransformation::rotation(Duration::from_secs(1), Transformation::default());
    svg()
        .path("icons/loader-circle.svg")
        .flex_none()
        .size(cx.look().control_px(size))
        .text_color(color)
        .with_timed_transformation(turn)
        .into_any_element()
}

/// `.account-dot`: the color of the account named beside it.
pub fn account_dot(color: Hsla) -> impl IntoElement {
    div().flex_none().size(px(8.)).rounded_full().bg(color)
}

/// AccountMark.svelte's tile: an agent's glyph on its account's own color.
pub fn account_mark(glyph: impl Into<SharedString>, color: Hsla, cx: &App) -> impl IntoElement {
    let look = cx.look();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded(look.radius_md)
        .bg(color)
        .text_color(look.text_inverse)
        .font_family(".SystemUIFont")
        .text_size(px(16.))
        .leading(1.)
        .child(glyph.into())
}

/// `.provider-icon`: an agent's glyph in its own color, on a tint of it.
pub fn provider_icon(glyph: impl Into<SharedString>, color: Hsla, cx: &App) -> impl IntoElement {
    let look = cx.look();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(40.))
        .rounded(look.radius_lg)
        .border_1()
        .border_color(color.opacity(0.22))
        .bg(color.opacity(0.11))
        .text_color(mix(look.text, color, look.provider_ink_mix / 100.))
        .font_family(".SystemUIFont")
        .text_size(px(24.))
        .leading(1.)
        .child(glyph.into())
}

/// `.connection-badge`: whether something is connected.
pub fn connection_badge(
    text: impl Into<SharedString>,
    connected: bool,
    cx: &App,
) -> impl IntoElement {
    let look = cx.look();
    let (color, dot) = if connected {
        (look.success, look.success)
    } else {
        (look.text_muted, look.text_faint)
    };
    let halo = BoxShadow {
        color: look.success_soft,
        offset: point(px(0.), px(0.)),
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
                .size(px(7.))
                .rounded_full()
                .bg(dot)
                .when(connected, |this| this.shadow(vec![halo])),
        )
        .child(text.into())
}

/// A banner's text, which wraps within it.
fn banner(cx: &App) -> gpui_kit::Div {
    let look = cx.look();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(20.))
        .py(px(9.))
        .text_size(look.text_sm)
        .leading(look.leading_snug)
        .border_b_1()
}

/// `.notice`: something worth knowing, across the top of what it is about.
pub fn notice(text: impl Into<SharedString>, end: Option<AnyElement>, cx: &App) -> gpui_kit::Div {
    let look = cx.look();
    banner(cx)
        .justify_between()
        .bg(look.surface_1)
        .text_color(look.text_secondary)
        .border_color(look.border)
        .child(div().min_w(px(0.)).child(text.into()))
        .children(end)
}

/// `.error-banner`: what went wrong, and what to do about it.
pub fn error_banner(
    text: impl Into<SharedString>,
    action: Option<Button>,
    cx: &App,
) -> gpui_kit::Div {
    let look = cx.look();
    banner(cx)
        .bg(look.danger_soft)
        .text_color(look.danger)
        .border_color(look.danger_border)
        .child(div().min_w(px(0.)).child(text.into()))
        .children(action.map(|action| {
            div()
                .ml_auto()
                .flex_none()
                .child(action.kind(Kind::Text).inherits(look.danger))
        }))
}
