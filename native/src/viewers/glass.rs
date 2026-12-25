//! What floats over a file opened large: controls on a dark glass that blurs what passes beneath them,
//! in every theme.
use crate::look::HasLook;
use gpui_kit::{
    App, Corners, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels,
    Stateful, Styled, Window, canvas, div, px,
};

/// How wide a line of a pixel is as a page draws it: a whole number of the display's.
pub fn hair(window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px(scale.floor().max(1.) / scale)
}

/// The glass itself, beneath what a box with a hairline around it holds.
fn pane(radius: Pixels, tint: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            // Its whole box, the border too, which lies over the tint.
            let bounds = bounds.dilate(hair(window));
            let radius = radius.min(bounds.size.height / 2.);
            window.paint_backdrop_blur(bounds, Corners::all(radius), px(12.), tint);
        },
    )
    .absolute()
    .inset_0()
}

/// A box of glass with a hairline around it.
pub fn glass(id: impl Into<ElementId>, radius: Pixels, cx: &App) -> Stateful<Div> {
    let look = cx.look();
    div()
        .id(id)
        .occlude()
        .relative()
        .border_1()
        .border_color(look.viewer_border)
        .rounded(radius)
        .child(pane(radius, look.viewer_control))
}
