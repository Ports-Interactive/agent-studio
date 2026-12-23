//! The marks beside the work: each call's icon (ToolIcon.svelte), how it stands, and the words that say
//! so.
use super::{outcome::Outcome, visual::Mark};
use crate::{
    look::{HasLook, Tokens},
    ui::{Hinted, TextStyles, icon, spinner},
    worktrees::git_icon,
};
use gpui_kit::{
    AnyElement, App, Div, Font, FontFeatures, HighlightStyle, Hsla, IntoElement, ParentElement,
    Pixels, Role, SharedString, Stateful, Styled, StyledText, TextRun, Window, div, prelude::*, px,
};

/// What a call is, by its icon.
pub fn drawing(mark: Mark, size: f32, color: Hsla, cx: &App) -> AnyElement {
    if mark == Mark::Git {
        return git_icon(size, color, cx).into_any_element();
    }
    icon(mark.icon(), size).color(color).into_any_element()
}

fn standing_icon(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Complete => "check",
        Outcome::Background | Outcome::Left => "layers",
        _ => "circle-alert",
    }
}

/// How a call, a group or a sub-agent stands, in its row (`.tool-status`): completed is a mark alone.
pub fn status(outcome: Outcome, label: Option<SharedString>, cx: &App) -> Stateful<Div> {
    let look = cx.look();
    let color = match outcome {
        Outcome::Error | Outcome::Blocked => look.danger,
        Outcome::Running => look.accent_text,
        Outcome::Complete => look.text_faint,
        _ => look.text_muted,
    };
    let mark = match outcome {
        Outcome::Running => spinner(13., color, cx),
        outcome => icon(standing_icon(outcome), 13.)
            .color(color)
            .into_any_element(),
    };
    let label = label.unwrap_or_else(|| outcome.label().into());
    let line = words(look.text_xs, color, &look).id("stands").child(mark);
    match outcome {
        Outcome::Complete => line.hint(label),
        _ => line.child(label),
    }
}

/// How a call of a running reply ended, at the end of its row (`.live-status`): one that runs says it
/// by its verb alone.
pub fn live_status(outcome: Outcome, cx: &App) -> Div {
    let look = cx.look();
    let (color, said) = match outcome {
        Outcome::Error | Outcome::Blocked => (look.danger, true),
        Outcome::Cancelled | Outcome::Unknown => (look.text_muted, true),
        _ => (look.text_faint, false),
    };
    words(look.text_xs, color, &look)
        .when(outcome != Outcome::Running, |this| {
            this.child(icon(standing_icon(outcome), 13.).color(color))
        })
        .when(said, |this| this.child(outcome.label()))
}

/// How far beneath the top of a line of interface text of `size` a line of code of `small` begins, for
/// the letters of both to stand on one line.
pub fn code_drop(size: Pixels, small: Pixels, look: &Tokens) -> Pixels {
    look.baseline(size) - look.code.baseline(small, look.scale)
}

/// Has assistive technology read `line` as `says`: text that is only drawn is told to nobody.
pub fn told(line: Div, says: impl Into<SharedString>) -> Stateful<Div> {
    let says = says.into();
    line.id(says.clone()).role(Role::Label).aria_value(says)
}

/// As `told`, of something that went wrong, which is read as it comes.
pub fn alerts(line: Div, says: impl Into<SharedString>) -> Stateful<Div> {
    let says = says.into();
    line.id(says.clone()).role(Role::Alert).aria_label(says)
}

/// How wide `text` is in one line.
pub fn text_width(
    text: impl Into<SharedString>,
    size: Pixels,
    font: Font,
    window: &Window,
) -> Pixels {
    let text = text.into();
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = window.text_system();
    system.shape_line(text, size, &[run], None).width()
}

/// A box for `text` as wide as it is in one line, which wraps it only where there is less room. It is a
/// hair wider: layout cuts a width to a part of a pixel, in which the last word would have no room.
pub fn room_for(text: impl Into<SharedString>, size: Pixels, font: Font, window: &Window) -> Div {
    let wide = text_width(text, size, font, window) + px(0.1);
    div().w(wide).flex_shrink(1.).min_w(px(0.))
}

/// Covers the corners of what fills a box to its edges, which stay square where the box, whose insides
/// have the `radius`, is round: what lies around them shows there, the `ground`.
pub fn corners(radius: Pixels, ground: Hsla) -> Div {
    let around = px(-8.);
    div()
        .absolute()
        .top(around)
        .right(around)
        .bottom(around)
        .left(around)
        .border_8()
        .border_color(ground)
        .rounded(radius - around)
}

/// Figures of one width, for numbers that change where they stand.
pub fn figures(look: &Tokens) -> FontFeatures {
    look.interface.with(&[("tnum", 1)])
}

/// A mark and the words beside it.
pub fn words(size: Pixels, color: Hsla, look: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .sized(size, look)
        .whitespace_nowrap()
        .text_color(color)
}

/// `parts` as one text, those with a color of their own in it.
pub fn colored(parts: impl IntoIterator<Item = (SharedString, Option<Hsla>)>) -> StyledText {
    let (mut text, mut colors) = (String::new(), Vec::new());
    for (part, color) in parts {
        let from = text.len();
        text.push_str(&part);
        if let Some(color) = color {
            let style = HighlightStyle {
                color: Some(color),
                ..HighlightStyle::default()
            };
            colors.push((from..text.len(), style));
        }
    }
    StyledText::new(text).with_highlights(colors)
}
