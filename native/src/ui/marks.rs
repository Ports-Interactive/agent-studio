//! The small signs of styles.css: a spinner, an account's color, a connection's state, an agent's
//! glyph, and the banners that tell something.
use super::{TextStyles, icon};
use crate::{
    look::{HasLook, Tokens, parsed},
    model::Provider,
};
use gpui_kit::{
    AnyElement, App, Font, FontFallbacks, Hsla, IntoElement, ParentElement, SharedString, Styled,
    div, font, px,
};

/// Spinner.svelte: an icon that turns once a second while something is under way. The window turns
/// it at each frame without drawing anything again.
pub fn spinner(size: f32, color: Hsla, _: &App) -> AnyElement {
    let turns = icon("loader-circle", size).color(color).spins(true);
    turns.into_any_element()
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
        .font(glyph_font())
        .text_size(px(16.))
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
