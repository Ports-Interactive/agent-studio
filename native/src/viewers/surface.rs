//! What a file at full size stands on: a surface of its own over the viewer's scrim, or the whole of
//! the panel beside the chat.
use crate::look::Tokens;
use gpui_kit::{Div, Hsla, Pixels, Styled, div, prelude::*, px};

/// Where a file shows at full size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Over the window, in the viewer.
    Over,
    /// In the panel beside the chat.
    Beside,
}

/// How round it is.
pub fn radius(stands: Stands, look: &Tokens) -> Pixels {
    match stands {
        Stands::Over => look.radius_lg,
        Stands::Beside => px(0.),
    }
}

/// A surface over all the room there is, of `color`. A press on it is not one beside the file.
pub fn surface(stands: Stands, color: Hsla, look: &Tokens) -> Div {
    div()
        .occlude()
        .relative()
        .flex()
        .flex_1()
        .flex_col()
        .min_h(px(0.))
        .min_w(px(0.))
        .bg(color)
        .overflow_hidden()
        .when(stands == Stands::Over, |this| {
            this.border_1()
                .border_color(look.border_strong)
                .rounded(look.radius_lg)
                .shadow(look.shadow_xl.clone())
        })
}
