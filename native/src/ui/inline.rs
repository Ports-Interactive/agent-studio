//! What a page has in a line of its text beside text, as an `inline-flex` button alone in a block: on
//! the line's baseline, which leaves the room beneath it that the letters of the page's own text reach
//! into, whether or not the line has any.
use super::TextStyles;
use crate::look::{HasLook, Tokens};
use gpui_kit::{App, Div, IntoElement, ParentElement, Pixels, Styled, div, px};

/// How far the baseline of a box lies above its bottom edge where the box begins with an icon of `icon`
/// pixels in a line of words `text` large: a line stands on what it begins with.
pub fn icon_baseline(icon: f32, text: Pixels, look: &Tokens) -> Pixels {
    (look.line(text) - look.control_px(icon)) / 2.
}

/// A line that holds `child` alone, whose baseline lies `below` above its bottom edge. It is never
/// lower than the page's own text needs it.
pub fn in_line(child: impl IntoElement, below: Pixels, cx: &App) -> Div {
    let look = cx.look();
    let descent = look.line(look.text_md) - look.baseline(look.text_md);
    div()
        .flex()
        .items_end()
        .min_h(look.line(look.text_md))
        .sized(look.text_md, &look)
        .pb((descent - below).max(px(0.)))
        .child(child)
}
