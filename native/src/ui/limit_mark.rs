//! LimitMark.svelte: the wait of a chat its usage limit holds back, in the sidebar and on the card of
//! the reply that stopped: a slice of a disc as large as the share of the wait that is left, gone as
//! the chat goes on or its limit resets. The disc stays whole where nothing says when that is.
use crate::look::HasLook;
use gpui_kit::{
    App, Bounds, Hsla, IntoElement, PathBuilder, Pixels, Point, Styled, Window, canvas, fill,
    point, px, size,
};
use std::f32::consts::TAU;

/// How much of the mark's side its disc fills.
const RADIUS: f32 = 6.2 / 14.;

/// The mark with `left` percent of the wait to go.
pub fn limit_mark(left: u32, side: f32, color: Hsla, cx: &App) -> impl IntoElement + use<> {
    let side = cx.look().control_px(side);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| paint(left, bounds, color, window),
    )
    .flex_none()
    .size(side)
}

fn paint(left: u32, bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let radius = bounds.size.width * RADIUS;
    let centre = bounds.center();
    let disc = Bounds::new(
        centre - point(radius, radius),
        size(radius * 2., radius * 2.),
    );
    let whole = left >= 100;
    let ground = if whole { color } else { color.opacity(0.3) };
    window.paint_quad(fill(disc, ground).corner_radii(radius));
    if whole || left == 0 {
        return;
    }
    let share = left as f32 / 100.;
    let mut slice = PathBuilder::fill();
    slice.move_to(centre);
    // Straight up, then round to where the slice ends, in steps no eye tells from the arc.
    let steps = (share * 96.).ceil().max(1.) as usize;
    for step in 0..=steps {
        slice.line_to(on_disc(centre, radius, share * step as f32 / steps as f32));
    }
    slice.close();
    if let Ok(slice) = slice.build() {
        window.paint_path(slice, color);
    }
}

/// The point of a disc's edge at `share` of a whole turn, clockwise from its top.
fn on_disc(centre: Point<Pixels>, radius: Pixels, share: f32) -> Point<Pixels> {
    let angle = share * TAU;
    centre + point(radius * angle.sin(), px(0.) - radius * angle.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_begins_at_the_top_and_goes_round_as_a_clock_does() {
        let centre = point(px(7.), px(7.));
        let near = |share: f32, x: f32, y: f32| {
            let at = on_disc(centre, px(6.), share);
            (at.x.as_f32() - x).abs() < 0.01 && (at.y.as_f32() - y).abs() < 0.01
        };
        assert!(near(0., 7., 1.));
        assert!(near(0.25, 13., 7.));
        assert!(near(0.5, 7., 13.));
        assert!(near(0.75, 1., 7.));
    }
}
