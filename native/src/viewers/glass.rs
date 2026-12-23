//! What floats over a file opened large: controls on a dark glass that blurs what passes beneath them,
//! in every theme.
use crate::{
    look::HasLook,
    motion::fading,
    ui::{Held, Hinted, Touchable, faded, icon, ringed},
};
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, ContentMask, Corners, Div, ElementId, FocusHandle, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, Stateful, Styled,
    Window, base, canvas, div, point, prelude::*, px,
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

/// A round button of glass, `side` wide.
pub struct Round {
    pub name: SharedString,
    pub glyph: &'static str,
    pub side: f32,
    pub size: f32,
    /// Its name shows under the pointer.
    pub hinted: bool,
    /// It has nothing to do now, and says so.
    pub idle: bool,
}

pub fn round_button(
    id: impl Into<ElementId>,
    round: Round,
    focus: Option<FocusHandle>,
    act: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    let held = Held::new(id, focus.as_ref(), !round.idle, window, cx);
    let tint = match held.hovered() {
        true => look.viewer_control_hover,
        false => look.viewer_control,
    };
    let tint = fading(&held.id, "background", tint, window, cx);
    let radius = px(round.side / 2.);
    let idle = round.idle;
    let button = base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(round.name.clone())
        // What it floats over does not hear a press on it.
        .occlude()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(round.side))
        .border_1()
        .border_color(look.viewer_border)
        .rounded(radius)
        .when(!idle, |this| this.cursor_pointer())
        .when(round.hinted, |this| this.hint(round.name))
        .on_click(move |_, window, cx| {
            if !idle {
                act(window, cx);
            }
        })
        .child(shadow_around(look.shadow_md.clone()))
        .child(pane(radius, tint))
        .child(
            div().relative().child(
                icon(round.glyph, round.size)
                    .unscaled()
                    .color(look.viewer_text),
            ),
        );
    let opacity = if idle { 0.3 } else { 1. };
    faded(ringed(button, &held, radius), opacity).into_any_element()
}

/// The shadows of a round box, around it alone as on a page: GPUI draws them beneath it too, where they
/// would show through glass.
fn shadow_around(shadows: Vec<BoxShadow>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let bounds = bounds.dilate(hair(window));
            let (middle, radius) = (bounds.center(), bounds.size.height / 2.);
            // Far enough for any of them.
            let whole = bounds.dilate(px(64.));
            // Beside it by each row of the display's pixels, up to where its edge is there. A mask takes
            // in whole pixels, so each ends well within its own.
            let row = px(1. / window.scale_factor());
            let (top, inner) = (window.pixel_snap(bounds.top()), row / 4.);
            let rows = (bounds.size.height / row).round() as usize;
            let low = top + row * rows as f32;
            let mut within = |from: Point<Pixels>, to: Point<Pixels>| {
                let mask = ContentMask {
                    bounds: Bounds::from_corners(from, to),
                };
                window.with_content_mask(Some(mask), |window| {
                    window.paint_drop_shadows(bounds, Corners::all(radius), &shadows);
                });
            };
            within(whole.origin, point(whole.right(), top - inner));
            within(point(whole.left(), low + inner), whole.bottom_right());
            for at in 0..rows {
                let (from, to) = (top + row * at as f32, top + row * (at + 1) as f32);
                let away = (from + row / 2. - middle.y) / radius;
                let half = radius * (1. - away * away).max(0.).sqrt();
                let (from, to) = (from + inner, to - inner);
                within(point(whole.left(), from), point(middle.x - half, to));
                within(point(middle.x + half, from), point(whole.right(), to));
            }
        },
    )
    .absolute()
    .inset_0()
}
