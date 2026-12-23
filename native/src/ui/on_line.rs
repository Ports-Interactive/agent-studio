//! Words that share a line with larger or smaller ones.
use super::TextStyles;
use crate::look::Tokens;
use gpui_kit::{Div, FontWeight, ParentElement, Pixels, Styled, div, px};

/// `text` in letters of `size` for a row that aligns baselines.
pub fn on_line(text: Div, size: Pixels, look: &Tokens) -> Div {
    standing(text.sized(size, look), look.baseline(size))
}

/// The same for `text` in letters of the code font.
pub fn code_on_line(text: Div, size: Pixels, look: &Tokens) -> Div {
    let text = text
        .font(look.code.font(FontWeight(400.)))
        .text_size(size)
        .line_height(look.code.line(size, look.scale));
    standing(text, look.code.baseline(size, look.scale))
}

/// `text`, whose letters stand `stands` below its top. The layout knows of no text where its letters
/// stand: a box as high as they do, whose foot is its baseline and which takes no room, tells it.
fn standing(text: Div, stands: Pixels) -> Div {
    let tells = div().w(px(0.)).h(stands).mb(-stands).overflow_hidden();
    div().child(tells).child(text)
}
