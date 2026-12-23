//! The marks of what a chat does with this computer, at the end of its row, in its running reply's
//! cards and in the Reservations window: an hourglass whose sand runs while it waits
//! (HourglassMark.svelte), the gauge of a chat that reserves the computer (GaugeMark.svelte), and
//! what it has under way (WorkMark.svelte): a hammer that strikes while it builds, a flask that
//! bubbles while it runs tests, a gamepad that rocks while it runs a game, and a train that rolls
//! while its branch lands.
use super::{active, standing::MarkKind};
use crate::{
    motion::{EASE_IN_OUT, eased},
    ui::{EASE_OUT, Key, LINEAR, LiveMark, Part, Pose, cycle, keyed, live_mark, mark_part, sway},
};
use gpui_kit::{ElementId, Hsla};
use std::time::Duration;

/// What the gauge shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Nothing is reserved.
    Still,
    /// The needle rests low and sways until the window opens.
    Waiting,
    /// It swings up and keeps reading.
    Measuring,
}

/// The gauge, `side` pixels large.
pub fn gauge(id: impl Into<ElementId>, reading: Reading, side: f32, color: Hsla) -> LiveMark {
    let needle = mark_part("gauge-needle");
    let needle = match reading {
        Reading::Still => needle,
        Reading::Waiting => needle
            .still(needle_at(LOW))
            .moves(|passed, side| waiting(passed).on(side)),
        Reading::Measuring => needle.moves(|passed, side| measuring(passed).on(side)),
    };
    // Its motion begins anew with each reading.
    let id = ElementId::from((id.into(), format!("{reading:?}")));
    live_mark(id, side, color, [mark_part("gauge-dial"), needle])
}

/// Where the needle rests while the window waits to open.
const LOW: f32 = -120.;

/// It turns about the dial's centre, where it starts.
fn needle_at(turn: f32) -> Pose {
    Pose {
        about: [0.5, 14. / 24.],
        turn,
        ..Pose::REST
    }
}

fn waiting(passed: Duration) -> Pose {
    needle_at(-128. + 20. * eased(EASE_IN_OUT, sway(passed, 2.6)))
}

fn measuring(passed: Duration) -> Pose {
    const RISE: Duration = Duration::from_millis(700);
    const READS: [Key; 7] = [
        (0., 0., EASE_IN_OUT),
        (0.14, 12., EASE_IN_OUT),
        (0.3, -10., EASE_IN_OUT),
        (0.46, 7., EASE_IN_OUT),
        (0.62, -7., EASE_IN_OUT),
        (0.8, 14., EASE_IN_OUT),
        (1., 0., EASE_IN_OUT),
    ];
    let Some(reads) = passed.checked_sub(RISE) else {
        let risen = passed.as_secs_f32() / RISE.as_secs_f32();
        return needle_at(LOW * (1. - eased([0.34, 1.45, 0.64, 1.], risen)));
    };
    needle_at(keyed(&READS, cycle(reads, 1.9)))
}

/// The hourglass, `side` pixels large.
pub fn hourglass(id: impl Into<ElementId>, side: f32, color: Hsla) -> LiveMark {
    const PARTS: [Part; 4] = [
        mark_part("hourglass-frame").moves(|passed, side| {
            let whole = glass(passed);
            Pose {
                whole,
                ..Pose::REST
            }
            .on(side)
        }),
        mark_part("hourglass-top")
            .still(sand(ABOVE, 0.7))
            .moves(|passed, side| above(passed).on(side)),
        mark_part("hourglass-stream").moves(|passed, side| stream(passed).on(side)),
        mark_part("hourglass-pile")
            .still(sand(BELOW, 0.7))
            .moves(|passed, side| below(passed).on(side)),
    ];
    live_mark(id, side, color, PARTS)
}

/// How long the sand takes to run and the glass to turn over.
const RUNS: f64 = 3.;
/// How far down the tip of the sand above is, and the middle of the foot of the pile below.
const ABOVE: f32 = 10. / 24.;
const BELOW: f32 = 20.6 / 24.;

const fn sand(down: f32, scale: f32) -> Pose {
    Pose {
        about: [0.5, down],
        scale,
        ..Pose::REST
    }
}

/// How far the glass has turned: over, once the sand has run.
fn glass(passed: Duration) -> f32 {
    const TURNS: [Key; 3] = [
        (0.72, 0., [0.65, 0., 0.35, 1.]),
        (0.92, 180., LINEAR),
        (1., 180., LINEAR),
    ];
    keyed(&TURNS, cycle(passed, RUNS))
}

/// The sand above shrinks as the square root of the time left, so that it runs evenly.
fn above(passed: Duration) -> Pose {
    const DRAINS: [Key; 7] = [
        (0., 1., LINEAR),
        (0.175, 0.866, LINEAR),
        (0.35, 0.707, LINEAR),
        (0.525, 0.5, LINEAR),
        (0.63, 0.316, LINEAR),
        (0.7, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    let scale = keyed(&DRAINS, cycle(passed, RUNS));
    Pose {
        whole: glass(passed),
        ..sand(ABOVE, scale)
    }
}

fn stream(passed: Duration) -> Pose {
    const SHOWS: [Key; 5] = [
        (0., 0., LINEAR),
        (0.03, 1., LINEAR),
        (0.64, 1., LINEAR),
        (0.7, 0., LINEAR),
        (1., 0., LINEAR),
    ];
    Pose {
        opacity: keyed(&SHOWS, cycle(passed, RUNS)),
        whole: glass(passed),
        ..Pose::REST
    }
}

/// The pile grows, and slides to the neck as the glass turns: full, it is the sand above turned
/// over, so each turn begins as the last one did.
fn below(passed: Duration) -> Pose {
    const FILLS: [Key; 6] = [
        (0., 0., LINEAR),
        (0.175, 0.5, LINEAR),
        (0.35, 0.707, LINEAR),
        (0.525, 0.866, LINEAR),
        (0.7, 1., LINEAR),
        (1., 1., LINEAR),
    ];
    const SLIDES: [Key; 3] = [
        (0.82, 0., [0.55, 0., 1., 0.45]),
        (0.92, -0.158_33, LINEAR),
        (1., -0.158_33, LINEAR),
    ];
    let share = cycle(passed, RUNS);
    Pose {
        down: keyed(&SLIDES, share),
        whole: glass(passed),
        ..sand(BELOW, keyed(&FILLS, share))
    }
}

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

    /// What stands for a row's mark, where that is of work under way.
    pub fn of_mark(kind: MarkKind) -> Option<Self> {
        Some(match kind {
            MarkKind::Build => Self::Hammer,
            MarkKind::Tests => Self::Flask,
            MarkKind::Game => Self::Gamepad,
            MarkKind::Train => Self::Train,
            MarkKind::Reserving | MarkKind::Waiting | MarkKind::Turn => return None,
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
