//! The width of the thinnest line a page draws.
use crate::look::Tokens;
use gpui_kit::{Pixels, px};

/// How wide a line of one pixel is drawn: in as many whole pixels of the display as fit in it.
pub fn hairline(look: &Tokens) -> Pixels {
    px(look.scale.floor().max(1.) / look.scale)
}
