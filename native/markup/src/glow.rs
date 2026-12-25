//! A gradient that goes out from a place in a box. Drawn once as a small picture, which the display
//! spreads over the box: what it goes through is too even for that to show.
use crate::{computed::places, value::Length, value::between};
use gpui_kit::{Bounds, Corners, Hsla, Pixels, Point, RenderImage, Rgba, Window, point, px, size};
use smallvec::SmallVec;
use std::{cell::RefCell, sync::Arc};

/// How many dots its picture has over the longer side of the box.
const DOTS: f32 = 128.;
/// How many are kept, the last drawn first: a box that changes its size takes others.
const KEPT: usize = 24;

/// What one looks like: its dots, where it goes out from in them, and its colors with how far each is.
#[derive(Clone, PartialEq)]
struct Looks {
    dots: [u32; 2],
    from: [f32; 2],
    stops: Vec<(Hsla, f32)>,
}

thread_local!(static DRAWN: RefCell<Vec<(Looks, Arc<RenderImage>)>> = const { RefCell::new(Vec::new()) });

/// The color `share` of the way out.
fn color_at(stops: &[(Hsla, f32)], share: f32) -> Hsla {
    let after = stops.iter().position(|(_, at)| *at >= share);
    match after {
        Some(0) => stops[0].0,
        Some(after) => {
            let ((from, a), (to, b)) = (stops[after - 1], stops[after]);
            between(from, to, (share - a) / (b - a).max(f32::EPSILON))
        }
        None => stops.last().map(|(color, _)| *color).unwrap_or_default(),
    }
}

/// Its picture, with a dot more at each side than the box has, which is what its edge is blended with.
fn drawn(looks: &Looks) -> RenderImage {
    let [wide, high] = looks.dots.map(|dots| dots as f32);
    let [left, top] = looks.from;
    // As far as the corner furthest from where it begins.
    let reach = left.max(wide - left).hypot(top.max(high - top));
    let picture = image::RgbaImage::from_fn(looks.dots[0] + 2, looks.dots[1] + 2, |x, y| {
        let (across, down) = (x as f32 - 0.5 - left, y as f32 - 0.5 - top);
        let Rgba { r, g, b, a } = color_at(&looks.stops, across.hypot(down) / reach).into();
        image::Rgba([b, g, r, a].map(|part| (part * 255.).round() as u8))
    });
    RenderImage::new(SmallVec::from_elem(image::Frame::new(picture), 1))
}

/// Fills `bounds` with the colors `stops` going out from `from`, a place in it.
pub fn glow(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    from: Point<Pixels>,
    stops: &[(Hsla, Option<Length>)],
    window: &mut Window,
) {
    let [wide, high] = [bounds.size.width, bounds.size.height].map(|side| side.as_f32());
    if wide <= 0. || high <= 0. {
        return;
    }
    let dot = wide.max(high) / DOTS;
    let dots = [wide, high].map(|side| (side / dot).ceil().max(1.) as u32);
    let of = |at: Pixels, side: f32, dots: u32| at.as_f32() / side * dots as f32;
    let from = [of(from.x, wide, dots[0]), of(from.y, high, dots[1])];
    let reach = from[0].max(dots[0] as f32 - from[0]);
    let reach = reach.hypot(from[1].max(dots[1] as f32 - from[1])) * dot;
    let looks = Looks {
        dots,
        from,
        stops: places(stops, reach),
    };
    let (picture, gone) = DRAWN.with_borrow_mut(|all| {
        let known = all.iter().position(|(own, _)| *own == looks);
        let own = match known {
            Some(at) => all.remove(at),
            None => {
                let picture = Arc::new(drawn(&looks));
                (looks, picture)
            }
        };
        let picture = own.1.clone();
        all.insert(0, own);
        let gone = (all.len() > KEPT).then(|| all.pop()).flatten();
        (picture, gone)
    });
    if let Some((_, picture)) = gone {
        let _ = window.drop_image(picture);
    }
    let beside = [wide / dots[0] as f32, high / dots[1] as f32].map(px);
    let whole = Bounds::new(
        bounds.origin - point(beside[0], beside[1]),
        bounds.size + size(beside[0] * 2., beside[1] * 2.),
    );
    let _ = window.paint_image(bounds, whole, corners, picture, 0, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::hsla;

    #[test]
    fn it_goes_out_as_far_as_the_furthest_corner() {
        let (inner, outer) = (hsla(0., 0., 1., 1.), hsla(0., 0., 0., 1.));
        let looks = Looks {
            dots: [16, 10],
            from: [8., 4.],
            stops: vec![(inner, 0.), (outer, 1.)],
        };
        let picture = drawn(&looks);
        let bytes = picture.as_bytes(0).unwrap();
        let at = |x: usize, y: usize| bytes[((y + 1) * 18 + x + 1) * 4];
        assert!(at(8, 4) > 230, "white where it begins");
        assert!(
            at(0, 9) < 20 && at(15, 9) < 20,
            "black in the corners below"
        );
        assert!(at(0, 0) > at(0, 9), "those above are nearer");
        assert_eq!(at(0, 4), at(15, 4), "the same on both sides");
    }
}
