//! What a 3D model stands on (`.model-stage`): the color of code, lighter towards the middle of its
//! top.
use crate::look::HasLook;
use gpui_kit::{
    App, Corners, Global, Hsla, IntoElement, Pixels, RenderImage, Rgba, Styled, Window, canvas,
    fill,
};
use smallvec::SmallVec;
use std::sync::Arc;

/// How finely the light is drawn, which grows smoothly to any stage's size.
const SIDE: u32 = 128;

/// `radial-gradient(120% 90% at 50% 0%, color, transparent 70%)` over a whole box.
fn light(color: Hsla) -> RenderImage {
    let Rgba { r, g, b, a } = color.into();
    let part = |value: f32| (value * 255.).round() as u8;
    let share = |at: u32| (at as f32 + 0.5) / SIDE as f32;
    let picture = image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let (across, down) = ((share(x) - 0.5) / 1.2, share(y) / 0.9);
        let away = across.hypot(down) / 0.7;
        // As the graphics take a picture: blue first.
        image::Rgba([b, g, r, a * (1. - away).max(0.)].map(part))
    });
    RenderImage::new(SmallVec::from_elem(image::Frame::new(picture), 1))
}

/// The light of the look shown last.
struct Light(Hsla, Arc<RenderImage>);

impl Global for Light {}

pub fn ground(corners: impl Into<Corners<Pixels>>) -> impl IntoElement {
    let corners = corners.into();
    canvas(
        |_, _, _| {},
        move |bounds, _, window: &mut Window, cx: &mut App| {
            let look = cx.look();
            window.paint_quad(fill(bounds, look.code_bg).corner_radii(corners));
            let color = look.hover;
            if cx
                .try_global::<Light>()
                .is_none_or(|light| light.0 != color)
            {
                cx.set_global(Light(color, Arc::new(light(color))));
            }
            let light = cx.global::<Light>().1.clone();
            let _ = window.paint_image(bounds, bounds, corners, light, 0, false);
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_falls_from_the_middle_of_the_top() {
        let light = light(gpui_kit::hsla(0., 0., 1., 0.1));
        let bytes = light.as_bytes(0).unwrap();
        let alpha = |x: u32, y: u32| bytes[((y * SIDE + x) * 4 + 3) as usize];
        assert_eq!(alpha(SIDE / 2, 0), 25);
        assert!(alpha(SIDE / 2, SIDE / 2) < alpha(SIDE / 2, SIDE / 4));
        assert!(alpha(0, 0) < alpha(SIDE / 4, 0));
        assert_eq!(alpha(0, SIDE - 1), 0);
    }
}
