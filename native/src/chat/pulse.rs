//! The dots of a reply nothing came of yet, each brighter in turn (`@keyframes pulse` over 1.1
//! seconds). The window lights them itself with each frame, without drawing anything again.
use crate::{
    motion::{EASE_IN_OUT, eased},
    ui::Moves,
};
use gpui_kit::{
    App, Hsla, IntoElement, ParentElement, Pixels, RenderOnce, Size, Styled, TimedTransformation,
    Transformation, Window, div, px, svg,
};
use std::time::Duration;

const PERIOD: f32 = 1.1;
/// How much later each begins than the one before.
const LATER: f32 = 0.15;
/// How bright one is at its darkest.
const DARKEST: f32 = 0.45;

/// How bright the dot `at` is `passed` seconds after the first began.
fn brightness(at: usize, passed: f32) -> f32 {
    let own = passed - at as f32 * LATER;
    if own < 0. {
        return 1.;
    }
    let share = (own / PERIOD).fract();
    // There and back, each way eased by itself, as a keyframe's halves are.
    let (from, to, along) = match share < 0.5 {
        true => (DARKEST, 1., share * 2.),
        false => (1., DARKEST, share * 2. - 1.),
    };
    from + (to - from) * eased(EASE_IN_OUT, along)
}

fn lit<const AT: usize>(passed: Duration, _: Size<Pixels>) -> Transformation {
    Transformation::default().with_alpha(brightness(AT, passed.as_secs_f32()))
}

#[derive(IntoElement)]
pub struct Dots {
    color: Hsla,
}

/// The three of them in a row.
pub fn dots(color: Hsla) -> Dots {
    Dots { color }
}

impl RenderOnce for Dots {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        const LIT: [Moves; 3] = [lit::<0>, lit::<1>, lit::<2>];
        let now = cx.background_executor().now();
        let began = *window.use_keyed_state("dots", cx, |_, _| now).read(cx);
        let moves = !cx.reduce_motion();
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .children(LIT.map(|lit| {
                let dot = svg()
                    .path("marks/dot.svg")
                    .flex_none()
                    .size(px(6.))
                    .text_color(self.color);
                match moves {
                    true => {
                        let lights = TimedTransformation::following(began, lit);
                        dot.with_timed_transformation(lights)
                    }
                    false => dot,
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_dot_lights_up_after_the_one_before() {
        assert_eq!(brightness(0, 0.), DARKEST);
        assert!((brightness(0, PERIOD / 2.) - 1.).abs() < 0.01);
        assert!(brightness(1, PERIOD / 2.) < brightness(0, PERIOD / 2.));
        assert!((brightness(1, PERIOD / 2. + LATER) - 1.).abs() < 0.01);
    }
}
