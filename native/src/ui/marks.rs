//! The small signs of styles.css: a spinner, an account's color, a connection's state, an agent's
//! glyph, and the banners that tell something.
use super::{Button, Kind, TextStyles, icon};
use crate::{
    look::{HasLook, Tokens, mix, parsed},
    model::Provider,
};
use gpui_kit::{
    AnyElement, App, BoxShadow, Font, FontFallbacks, Hsla, IntoElement, ParentElement, Pixels,
    SharedString, Styled, div, font, point, prelude::*, px,
};

/// Spinner.svelte: an icon that turns once a second while something is under way. The window turns
/// it at each frame without drawing anything again.
pub fn spinner(size: f32, color: Hsla, _: &App) -> AnyElement {
    let turns = icon("loader-circle", size).color(color).spins(true);
    turns.into_any_element()
}

/// `.account-dot`: the color of the account named beside it.
pub fn account_dot(color: Hsla) -> impl IntoElement {
    div().flex_none().size(px(8.)).rounded_full().bg(color)
}

/// The color a palette's name for one stands for, `--account-<name>` (`accountColorValue`): one a
/// later release added shows as gray.
pub fn account_color(name: Option<&str>, look: &Tokens) -> Hsla {
    match name {
        Some("red") => look.account_red,
        Some("orange") => look.account_orange,
        Some("yellow") => look.account_yellow,
        Some("green") => look.account_green,
        Some("teal") => look.account_teal,
        Some("blue") => look.account_blue,
        Some("violet") => look.account_violet,
        Some("pink") => look.account_pink,
        Some("brown") => look.account_brown,
        _ => look.account_gray,
    }
}

/// How large an account's mark is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkSize {
    /// On the Agent picker's button.
    Chip,
    /// Before a choice's name.
    Tile,
    /// On a new chat's welcome.
    Large,
}

/// AccountMark.svelte's tile: an agent's glyph on its account's own color.
pub fn account_mark(glyph: impl Into<SharedString>, color: Hsla, cx: &App) -> impl IntoElement {
    account_mark_of(MarkSize::Tile, glyph, color, cx)
}

/// AccountMark.svelte, as large as `size`.
pub fn account_mark_of(
    size: MarkSize,
    glyph: impl Into<SharedString>,
    color: Hsla,
    cx: &App,
) -> impl IntoElement {
    let look = cx.look();
    let (side, radius, text) = match size {
        MarkSize::Chip => (20., look.radius_sm, 13.),
        MarkSize::Tile => (28., look.radius_md, 16.),
        MarkSize::Large => (52., look.radius_xl, 30.),
    };
    let halo = BoxShadow {
        color: color.opacity(0.14),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(6.),
        inset: false,
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(radius)
        .bg(color)
        .when(size == MarkSize::Large, |this| {
            // The last lies on top, as the first does in CSS.
            let mut shadows = look.shadow_md.clone();
            shadows.push(halo);
            this.shadow(shadows)
        })
        .text_color(look.text_inverse)
        .font(glyph_font())
        .text_size(px(text))
        .leading(1.)
        .child(glyph.into())
}

/// The font of the agents' glyphs, as the system draws text. What it lacks comes from the one of
/// Windows that draws signs as text, whose own choice for Claude's is an emoji.
pub fn glyph_font() -> Font {
    Font {
        fallbacks: Some(FontFallbacks::from_fonts(vec!["Segoe UI Symbol".into()])),
        ..font(".SystemUIFont")
    }
}

/// The glyph an agent is marked with (`providers` in src/lib/domain.ts).
pub fn provider_glyph(provider: Provider) -> &'static str {
    match provider {
        Provider::Codex => "O",
        // As text: some systems would draw the emoji of it otherwise.
        Provider::Claude => "✳\u{fe0e}",
        Provider::Gemini => "✦",
    }
}

/// The color it is drawn in, on a tint of it.
pub fn provider_color(provider: Provider) -> Hsla {
    let color = match provider {
        Provider::Codex => "#b9ddcc",
        Provider::Claude => "#dda987",
        Provider::Gemini => "#a9bff0",
    };
    parsed(color, gpui_kit::white())
}

/// `.provider-icon`: an agent's glyph in its own color, on a tint of it.
pub fn provider_icon(glyph: impl Into<SharedString>, color: Hsla, cx: &App) -> impl IntoElement {
    provider_tile([40., 24.], cx.look().radius_lg, glyph, color, cx)
}

/// A `.provider-icon` of another size: its side, and its glyph's.
pub fn provider_tile(
    [side, text]: [f32; 2],
    radius: Pixels,
    glyph: impl Into<SharedString>,
    color: Hsla,
    cx: &App,
) -> gpui_kit::Div {
    let look = cx.look();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(radius)
        .border_1()
        .border_color(color.opacity(0.22))
        .bg(color.opacity(0.11))
        .text_color(mix(look.text, color, look.provider_ink_mix / 100.))
        .font(glyph_font())
        .text_size(px(text))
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
