//! The marks of what a chat has under way on this computer, in its running reply's cards
//! (WorkMark.svelte): a hammer that strikes while it builds, a flask that
//! bubbles while it runs tests, a gamepad that rocks while it runs a game, and a train that rolls
//! while its branch lands.
use super::active;
use crate::{
    motion::{EASE_IN_OUT, eased},
    ui::{EASE_OUT, Key, LINEAR, LiveMark, Pose, cycle, keyed, live_mark, mark_part, sway},
};
use gpui_kit::{ElementId, Hsla};
use std::time::Duration;

/// What stands for work under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Hammer,
    Flask,
    Gamepad,
    Train,
}

impl Tool {
    /// What stands for `kind`; a measurement and a turn have marks of their own.
    pub fn of(kind: active::Kind) -> Option<Self> {
        Some(match kind {
            active::Kind::Build => Self::Hammer,
            active::Kind::Tests => Self::Flask,
            active::Kind::Game => Self::Gamepad,
            active::Kind::Train => Self::Train,
            active::Kind::Measuring | active::Kind::Turn => return None,
        })
    }
}

/// The mark of work under way, `side` pixels large.
pub fn work(id: impl Into<ElementId>, tool: Tool, side: f32, color: Hsla) -> LiveMark {
    let parts = match tool {
        Tool::Hammer => {
            vec![mark_part("work-hammer").moves(|passed, side| hammer(passed).on(side))]
        }
        Tool::Flask => vec![
            mark_part("work-flask"),
            mark_part("work-surface").moves(|passed, side| surface(passed).on(side)),
            mark_part("work-bubble").moves(|passed, side| bubble(passed).on(side)),
        ],
        Tool::Gamepad => {
            vec![mark_part("work-pad").moves(|passed, side| pad(passed).on(side))]
        }
        Tool::Train => vec![
            mark_part("work-rails"),
            mark_part("work-train").moves(|passed, side| train(passed).on(side)),
        ],
    };
    live_mark(id, side, color, parts)
}

/// Two strokes and a rest, about the end of its handle.
fn hammer(passed: Duration) -> Pose {
    const FALLS: [f32; 4] = [0.6, 0., 1., 0.6];
    const STRIKES: [Key; 7] = [
        (0., 0., EASE_OUT),
        (0.14, -24., FALLS),
        (0.22, 9., EASE_OUT),
        (0.36, -20., FALLS),
        (0.44, 9., EASE_OUT),
        (0.56, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    Pose {
        about: [0.16, 0.84],
        turn: keyed(&STRIKES, cycle(passed, 2.4)),
        ..Pose::REST
    }
}

/// The liquid sways while a bubble leaves it, again and again.
fn surface(passed: Duration) -> Pose {
    Pose {
        about: [0.5, 0.625],
        turn: -7. + 14. * eased(EASE_IN_OUT, sway(passed, 1.5)),
        ..Pose::REST
    }
}

fn bubble(passed: Duration) -> Pose {
    const SHOWS: [Key; 5] = [
        (0., 0., LINEAR),
        (0.18, 1., LINEAR),
        (0.62, 1., LINEAR),
        (0.88, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    const RISES: [Key; 3] = [
        (0., 0.26, LINEAR),
        (0.88, -0.18, LINEAR),
        (1., -0.18, LINEAR),
    ];
    let share = cycle(passed, 1.7);
    Pose {
        down: keyed(&RISES, share),
        opacity: keyed(&SHOWS, share),
        ..Pose::REST
    }
}

fn pad(passed: Duration) -> Pose {
    const ROCKS: [Key; 6] = [
        (0., 0., EASE_IN_OUT),
        (0.12, -9., EASE_IN_OUT),
        (0.28, 8., EASE_IN_OUT),
        (0.44, -5., EASE_IN_OUT),
        (0.64, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    Pose {
        about: [0.5, 0.58],
        turn: keyed(&ROCKS, cycle(passed, 2.6)),
        ..Pose::REST
    }
}

/// The carriage rides over the joints of its rails, which stay.
fn train(passed: Duration) -> Pose {
    const ROLLS: [Key; 6] = [
        (0., 0., EASE_IN_OUT),
        (0.12, -0.05, EASE_IN_OUT),
        (0.24, 0.01, EASE_IN_OUT),
        (0.34, -0.03, EASE_IN_OUT),
        (0.46, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    Pose {
        down: keyed(&ROLLS, cycle(passed, 1.1)),
        ..Pose::REST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: f64) -> Duration {
        Duration::from_secs_f64(seconds)
    }

    fn near(got: f32, wanted: f32) {
        assert!((got - wanted).abs() < 2e-2, "{got} for {wanted}");
    }

    #[test]
    fn an_hourglass_runs_turns_over_and_begins_as_it_did() {
        // Of three seconds the sand runs for 2.1, and the glass turns from 2.16 to 2.76.
        near(above(at(0.)).scale, 1.);
        near(below(at(0.)).scale, 0.);
        near(above(at(1.05)).scale, 0.707);
        near(below(at(1.05)).scale, 0.707);
        near(stream(at(1.05)).opacity, 1.);
        near(above(at(2.1)).scale, 0.);
        near(stream(at(2.1)).opacity, 0.);
        near(glass(at(2.16)), 0.);
        near(glass(at(2.46)), 90.);
        near(glass(at(2.76)), 180.);
        // The pile, full, has come to the neck, where the sand above starts.
        let last = below(at(2.999));
        near(last.scale, 1.);
        near(1. - (last.about[1] + last.down), 0.3);
    }

    #[test]
    fn a_gauge_waits_low_then_swings_up_and_reads() {
        near(waiting(at(0.)).turn, -128.);
        near(waiting(at(2.6)).turn, -108.);
        near(waiting(at(5.2)).turn, -128.);
        near(measuring(at(0.)).turn, -120.);
        assert!(measuring(at(0.4)).turn > 0., "it swings past");
        near(measuring(at(0.7)).turn, 0.);
        near(measuring(at(0.7 + 0.14 * 1.9)).turn, 12.);
        near(measuring(at(0.7 + 1.9 + 0.3 * 1.9)).turn, -10.);
    }

    #[test]
    fn what_is_under_way_moves_as_it_is() {
        near(hammer(at(0.22 * 2.4)).turn, 9.);
        near(hammer(at(0.8 * 2.4)).turn, 0.);
        near(surface(at(0.)).turn, -7.);
        near(surface(at(1.5)).turn, 7.);
        near(bubble(at(0.4 * 1.7)).opacity, 1.);
        near(bubble(at(0.44 * 1.7)).down, 0.04);
        near(pad(at(0.12 * 2.6)).turn, -9.);
        near(train(at(0.12 * 1.1)).down, -0.05);
    }
}
