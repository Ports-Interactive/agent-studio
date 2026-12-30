//! What fades in one color, as a light does: a mask, the same in whatever color it shows, which the window
//! pulses by itself. One without round corners is a few dots that are spread over its box; one with them is
//! drawn as large as it shows, but for its width, which goes by steps, so that a box that is made wider
//! takes no other mask with every pixel.
use crate::motion::pulsing;
use gpui_kit::{Bounds, Corners, DevicePixels, Hsla, Pixels, Rgba, Window, size};

/// How it goes on from where it begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// From the left to the right.
    Across,
    /// From the top to the foot.
    Down,
    /// Out from a place in the box, so far across and so far down: all of these as shares of it.
    Out { from: [f32; 2], reach: [f32; 2] },
}

impl Way {
    /// How far along it is at a place in the box.
    fn along(self, [across, down]: [f32; 2]) -> f32 {
        match self {
            Self::Across => across,
            Self::Down => down,
            Self::Out { from, reach } => {
                let far = |at: f32, from: f32, reach: f32| (at - from) / reach.max(1e-6);
                far(across, from[0], reach[0]).hypot(far(down, from[1], reach[1]))
            }
        }
    }
}

/// How many dots one has over the longer side of its box.
const DOTS: f32 = 128.;
/// By how many pixels of the display one with round corners gets wider.
const STEP: f32 = 64.;

/// The one color of `stops`, where they differ in how much of it shows and in nothing else.
pub fn one_color(stops: &[(Hsla, f32)]) -> Option<Hsla> {
    let mut shown = stops.iter().filter(|(color, _)| color.a > 0.);
    let first = shown.next()?.0;
    let rgb = |color: Hsla| {
        let Rgba { r, g, b, .. } = color.into();
        [r, g, b]
    };
    let own = rgb(first);
    let same = |color: Hsla| {
        let mut channels = rgb(color).into_iter().zip(own);
        channels.all(|(one, other)| (one - other).abs() < 1.5 / 255.)
    };
    shown.all(|(color, _)| same(*color)).then_some(first)
}

/// How much shows at `share` of the way, of stops that say how much does.
fn shows(stops: &[(f32, f32)], share: f32) -> f32 {
    let after = stops.iter().position(|(_, at)| *at >= share);
    match after {
        Some(0) => stops[0].0,
        Some(after) => {
            let ((from, a), (to, b)) = (stops[after - 1], stops[after]);
            from + (to - from) * (share - a) / (b - a).max(f32::EPSILON)
        }
        None => stops.last().map_or(0., |stop| stop.0),
    }
}

/// How much of the pixel around a place in a box of these sides its round corners leave.
fn within_corners(at: [f32; 2], sides: [f32; 2], radii: [f32; 4]) -> f32 {
    let (left, top) = (at[0] < sides[0] / 2., at[1] < sides[1] / 2.);
    let radius = match (left, top) {
        (true, true) => radii[0],
        (false, true) => radii[1],
        (false, false) => radii[2],
        (true, false) => radii[3],
    };
    let aside = [0, 1].map(|way| at[way].min(sides[way] - at[way]));
    if radius <= 0. || aside.iter().any(|aside| *aside >= radius) {
        return 1.;
    }
    let far = (radius - aside[0]).hypot(radius - aside[1]);
    (radius - far + 0.5).clamp(0., 1.)
}

/// Fills `bounds` with `color`, of which as much shows as `stops` have it along the way.
pub fn fade(
    way: Way,
    stops: &[(Hsla, f32)],
    color: Hsla,
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    window: &mut Window,
) {
    let most = stops.iter().map(|(color, _)| color.a).fold(0., f32::max);
    let scale = window.scale_factor();
    let [wide, high] = [bounds.size.width, bounds.size.height].map(|side| side.as_f32() * scale);
    if most <= 0. || wide <= 0. || high <= 0. {
        return;
    }
    let stops: Vec<(f32, f32)> = stops.iter().map(|(own, at)| (own.a / most, *at)).collect();
    let radii = [
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    ]
    .map(|radius| radius.as_f32() * scale);
    let round = radii.iter().any(|radius| *radius > 0.);
    let dots = match way {
        _ if round => [(wide / STEP).ceil() * STEP, high.round()],
        Way::Across => [DOTS, 1.],
        Way::Down => [1., DOTS],
        Way::Out { .. } => {
            let longer = wide.max(high);
            [wide, high].map(|side| (side / longer * DOTS).ceil().max(16.))
        }
    };
    let dots = dots.map(|side| side.max(1.) as i32);
    // Told apart to a thousandth, by which nobody sees a difference.
    let near = |value: f32| (value * 1000.).round() as i32;
    let way_key = match way {
        Way::Out { from, reach } => Some((from.map(near), reach.map(near))),
        _ => None,
    };
    let stop_key: Vec<_> = stops
        .iter()
        .map(|(own, at)| (near(*own), near(*at)))
        .collect();
    let down = way == Way::Down;
    let key = format!("fade {way_key:?} {down} {stop_key:?} {:?}", radii.map(near));
    let sides = dots.map(|side| side as f32);
    let drawn = &mut || {
        let mut mask = Vec::with_capacity((dots[0] * dots[1]) as usize);
        for down in 0..dots[1] {
            for across in 0..dots[0] {
                let at = [across as f32 + 0.5, down as f32 + 0.5];
                let share = way.along([at[0] / sides[0], at[1] / sides[1]]);
                let own = shows(&stops, share) * within_corners(at, sides, radii);
                mask.push((own * 255.).round() as u8);
            }
        }
        mask
    };
    let dots = size(DevicePixels(dots[0]), DevicePixels(dots[1]));
    let color = Hsla { a: most, ..color };
    // One that cannot be drawn leaves its place as it is.
    let _ = window.paint_spread_mask(bounds, key.into(), dots, pulsing(), color, drawn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{hsla, red, transparent_black};

    #[test]
    fn colors_that_differ_in_how_much_shows_are_one() {
        let red_at = |a: f32| Hsla { a, ..red() };
        assert_eq!(
            one_color(&[(red_at(0.7), 0.), (red_at(0.1), 1.)]),
            Some(red_at(0.7))
        );
        // What is clear has no color to it.
        assert_eq!(
            one_color(&[(transparent_black(), 0.), (red_at(0.2), 1.)]),
            Some(red_at(0.2))
        );
        assert_eq!(
            one_color(&[(red(), 0.), (hsla(0.5, 1., 0.5, 1.), 1.)]),
            None
        );
        assert_eq!(one_color(&[(transparent_black(), 0.)]), None);
    }

    #[test]
    fn a_light_goes_out_by_the_way_it_has() {
        let edge = Way::Out {
            from: [1., 0.5],
            reach: [1., 0.5],
        };
        assert_eq!(edge.along([1., 0.5]), 0.);
        assert_eq!(edge.along([0., 0.5]), 1.);
        assert_eq!(edge.along([1., 0.]), 1.);
        assert_eq!(Way::Across.along([0.25, 0.9]), 0.25);
        let stops = [(1., 0.), (0.5, 0.5), (0., 1.)];
        assert_eq!(
            [0., 0.25, 0.5, 1., 2.].map(|at| shows(&stops, at)),
            [1., 0.75, 0.5, 0., 0.]
        );
    }

    #[test]
    fn round_corners_cut_it() {
        let of = |x: f32, y: f32| within_corners([x, y], [40., 20.], [8., 0., 8., 0.]);
        assert_eq!(of(0.5, 0.5), 0.);
        assert_eq!(of(20., 0.5), 1.);
        assert_eq!(of(39.5, 0.5), 1., "that one is square");
        assert_eq!(of(39.5, 19.5), 0.);
        assert!((0.2..0.9).contains(&of(2.5, 2.5)));
    }
}
