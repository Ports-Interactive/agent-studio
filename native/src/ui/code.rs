//! `<code>`: words in the code font, such as a path or a file's name, within the interface's.
use crate::look::Tokens;
use gpui_kit::{FontWeight, Pixels, Styled};

pub trait CodeStyles: Styled + Sized {
    /// Text of `size` in the code font, its lines as high as that asks for.
    fn code(self, size: Pixels, look: &Tokens) -> Self {
        self.font(look.code.font(FontWeight(400.)))
            .text_size(size)
            .line_height(look.code.line(size, look.scale))
    }
}

impl<E: Styled + Sized> CodeStyles for E {}
