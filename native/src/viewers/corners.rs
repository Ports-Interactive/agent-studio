//! The corners of a box, which what it holds does not keep to: GPUI cuts at straight edges alone, so
//! they are drawn over in the color around the box, as `overflow: hidden` cuts a rounded one's.
use gpui_kit::{
    App, Bounds, Corners, Global, Hsla, Pixels, RenderImage, Rgba, Window, point, px, size,
};
use smallvec::SmallVec;
use std::{collections::HashMap, sync::Arc};

/// Those drawn so far, by how many of the display's pixels they are wide, in 64ths, their color and
/// which of a box's they are.
#[derive(Default)]
struct Drawn(HashMap<(u32, [u8; 4], usize), Arc<RenderImage>>);

impl Global for Drawn {}

/// How wide a line of a pixel is as a page draws it: a whole number of the display's.
pub fn hair(window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px(scale.floor().max(1.) / scale)
}

/// The corner `which` of a box rounded by `radius` of the display's pixels, all of it that lies outside
/// the curve in `color`, blue first.
fn corner(radius: f32, color: [u8; 4], which: usize) -> RenderImage {
    let side = radius.ceil() as u32;
    let picture = image::RgbaImage::from_fn(side, side, |x, y| {
        // Counted from the box's own corner, whichever it is.
        let across = if which.is_multiple_of(2) {
            x
        } else {
            side - 1 - x
        };
        let down = if which < 2 { y } else { side - 1 - y };
        let away = |at: u32| radius - (at as f32 + 0.5);
        let beyond = away(across).max(0.).hypot(away(down).max(0.)) - radius;
        let share = (beyond + 0.5).clamp(0., 1.);
        let [b, g, r, a] = color;
        image::Rgba([b, g, r, (f32::from(a) * share).round() as u8])
    });
    RenderImage::new(SmallVec::from_elem(image::Frame::new(picture), 1))
}

/// Draws the corners of `bounds` over in the color around it.
pub fn cover_corners(
    bounds: Bounds<Pixels>,
    radius: Pixels,
    around: Hsla,
    window: &mut Window,
    cx: &mut App,
) {
    let scale = window.scale_factor();
    let wide = radius.as_f32() * scale;
    if wide <= 0. {
        return;
    }
    let Rgba { r, g, b, a } = around.into();
    let color = [b, g, r, a].map(|part| (part * 255.).round() as u8);
    let side = px(wide.ceil() / scale);
    let snap = |at: Pixels| window.pixel_snap(at);
    let (left, right) = (snap(bounds.left()), snap(bounds.right()) - side);
    let (top, bottom) = (snap(bounds.top()), snap(bounds.bottom()) - side);
    for (which, corner_at) in [
        point(left, top),
        point(right, top),
        point(left, bottom),
        point(right, bottom),
    ]
    .into_iter()
    .enumerate()
    {
        let drawn = cx.default_global::<Drawn>();
        let image = drawn.0.entry(((wide * 64.).round() as u32, color, which));
        let image = image.or_insert_with(|| Arc::new(corner(wide, color, which)));
        let (place, image) = (Bounds::new(corner_at, size(side, side)), image.clone());
        let _ = window.paint_image(place, place, Corners::default(), image, 0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_is_drawn_outside_its_curve_alone() {
        for which in 0..4 {
            let corner = corner(9., [10, 20, 30, 255], which);
            let bytes = corner.as_bytes(0).unwrap();
            let alpha = |x: usize, y: usize| bytes[(y * 9 + x) * 4 + 3];
            let (far, near) = (0, 8);
            let across = if which % 2 == 0 { far } else { near };
            let down = if which < 2 { far } else { near };
            assert_eq!(alpha(across, down), 255, "the box's own corner");
            assert_eq!(alpha(8 - across, 8 - down), 0, "within the curve");
            assert_eq!(&bytes[..3], [10, 20, 30]);
        }
    }
}
