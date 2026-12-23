//! The marks of what a chat does, at the end of its row, beside those of its standing with this
//! computer (reservations/signs.rs): two chevrons that press a line flat while it compacts its context
//! (CompactingMark.svelte), a pulse of light along a trace while a Monitor of its watches this
//! computer (MonitorMark.svelte), and a question that tilts while it waits for an answer.
use crate::{
    motion::EASE_IN_OUT,
    ui::{Key, LINEAR, LiveMark, Part, Pose, cycle, icon_part, keyed, live_mark, mark_part},
};
use gpui_kit::{ElementId, Hsla, Transformation, size};
use std::time::Duration;

const SIDE: f32 = 14.;

/// The chevrons close in, hold a beat while the line squashes wider and thinner under them, and let
/// go. They stop short of the line, so the mark never reads as a star.
pub fn compacting(id: impl Into<ElementId>, color: Hsla) -> LiveMark {
    const PARTS: [Part; 3] = [
        mark_part("compacting-top").moves(|passed, side| pressed(passed, 1.).on(side)),
        mark_part("compacting-line").moves(|passed, _| {
            let [wide, high] = squashed(passed);
            Transformation::scale(size(wide, high))
        }),
        mark_part("compacting-bottom").moves(|passed, side| pressed(passed, -1.).on(side)),
    ];
    live_mark((id.into(), "compacting"), SIDE, color, PARTS)
}

/// How long a press takes, in seconds.
const PRESS: f64 = 1.5;

/// Where a chevron is, at most a pixel `down` from where it was drawn.
fn pressed(passed: Duration, down: f32) -> Pose {
    const CLOSES: [Key; 4] = [
        (0., 0., EASE_IN_OUT),
        (0.36, 1. / SIDE, LINEAR),
        (0.6, 1. / SIDE, EASE_IN_OUT),
        (1., 0., LINEAR),
    ];
    Pose {
        down: down * keyed(&CLOSES, cycle(passed, PRESS)),
        ..Pose::REST
    }
}

/// How wide and how high the line is, beside as it was drawn.
fn squashed(passed: Duration) -> [f32; 2] {
    const FLATTENS: [Key; 4] = [
        (0., 0., EASE_IN_OUT),
        (0.4, 1., LINEAR),
        (0.6, 1., EASE_IN_OUT),
        (1., 0., LINEAR),
    ];
    let flat = keyed(&FLATTENS, cycle(passed, PRESS));
    [1. + 0.3 * flat, 1. - 0.28 * flat]
}

/// The light, half the mark wide and soft at both edges, crosses the trace from left to right and
/// rests a moment out of sight. Where nothing moves the trace stands lit.
pub fn monitor(id: impl Into<ElementId>, color: Hsla) -> LiveMark {
    const TRACE: Part = mark_part("monitor-trace");
    const UNLIT: Pose = Pose {
        opacity: 0.,
        ..Pose::REST
    };
    const PARTS: [Part; 2] = [
        TRACE.moves(|_, _| Transformation::alpha(0.4)),
        TRACE
            .still(UNLIT)
            .moves(|passed, _| Transformation::alpha(lit(passed)))
            .across(Duration::from_micros(937_333)),
    ];
    live_mark((id.into(), "monitor"), SIDE, color, PARTS)
}

/// How bright a point of the trace is since the light came to it. The light goes one and a half times
/// the mark's width in 74% of 1.9 seconds, and is past a point in a third of that.
fn lit(passed: Duration) -> f32 {
    const PASSES: f32 = 0.74 / 3.;
    const SHINES: [Key; 5] = [
        (0., 0., LINEAR),
        (0.35 * PASSES, 1., LINEAR),
        (0.6 * PASSES, 1., LINEAR),
        (PASSES, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    keyed(&SHINES, cycle(passed, 1.9))
}

/// The question tilts now and then, as if asking.
pub fn question(id: impl Into<ElementId>, color: Hsla) -> LiveMark {
    const PARTS: [Part; 1] =
        [icon_part("message-circle-question-mark").moves(|passed, side| asks(passed).on(side))];
    live_mark((id.into(), "question"), SIDE, color, PARTS)
}

fn asks(passed: Duration) -> Pose {
    const TILTS: [Key; 7] = [
        (0., 0., LINEAR),
        (0.7, 0., EASE_IN_OUT),
        (0.76, -14., EASE_IN_OUT),
        (0.82, 10., EASE_IN_OUT),
        (0.88, -5., EASE_IN_OUT),
        (0.94, 2., EASE_IN_OUT),
        (1., 0., LINEAR),
    ];
    Pose {
        turn: keyed(&TILTS, cycle(passed, 3.2)),
        ..Pose::REST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(share: f64, seconds: f64) -> Duration {
        Duration::from_secs_f64(share * seconds)
    }

    fn near(got: f32, wanted: f32) {
        assert!((got - wanted).abs() < 1e-2, "{got} for {wanted}");
    }

    #[test]
    fn a_line_is_pressed_flat_and_let_go() {
        near(pressed(at(0., PRESS), 1.).down, 0.);
        near(pressed(at(0.5, PRESS), 1.).down * SIDE, 1.);
        near(pressed(at(0.5, PRESS), -1.).down * SIDE, -1.);
        for (share, wanted) in [(0., [1., 1.]), (0.5, [1.3, 0.72]), (1., [1., 1.])] {
            let [wide, high] = squashed(at(share, PRESS));
            near(wide, wanted[0]);
            near(high, wanted[1]);
        }
    }

    #[test]
    fn light_passes_each_point_of_the_trace_and_rests() {
        // As 1.x has it, whose light is a window half the mark wide that slides over the trace, clear
        // at its edges and whole from 40% to 65% of it.
        let wanted = |share: f64, x: f64| {
            let left = -0.5 + 1.5 * (share / 0.74).min(1.);
            let within = (x - left) / 0.5;
            let shines = (within / 0.4).min((1. - within) / 0.35).min(1.);
            shines.max(0.) as f32
        };
        let crosses = 0.937_333 / 1.9;
        for x in [0.1, 0.5, 0.9] {
            for step in 0..200 {
                let share = f64::from(step) / 200.;
                let since = (share - x * crosses).max(0.);
                near(lit(at(since, 1.9)), wanted(share, x));
            }
        }
    }

    #[test]
    fn a_question_tilts_now_and_then() {
        near(asks(at(0.5, 3.2)).turn, 0.);
        near(asks(at(0.76, 3.2)).turn, -14.);
        near(asks(at(0.82, 3.2)).turn, 10.);
        near(asks(at(1.7, 3.2)).turn, 0.);
    }
}
