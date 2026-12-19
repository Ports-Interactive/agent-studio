//! Small, bounded drawings for the live marks in a chat row. Each part has
//! fixed measured bounds. A stationary mark requests no animation frames.
use super::*;

// A virtual list also builds its first item for measurement. Request
// frames and arm the shared clock only from real, unclipped paints.
pub(super) fn when_painted(due: Option<u64>, cx: &Context<Studio>) -> impl IntoElement + use<> {
    let entity = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |bounds, _, w, cx| {
            if !w.is_visible() {
                return;
            }
            let visible = w
                .content_mask()
                .bounds
                .intersect(&w.fully_visible_bounds())
                .intersect(&bounds);
            if visible.size.width <= px(0.) || visible.size.height <= px(0.) {
                return;
            }
            if let Some(due) = due {
                cx.defer(move |cx| {
                    let _ = entity.update(cx, |s, cx| s.tick_navigation(due, cx));
                });
            } else {
                w.request_animation_frame();
            }
        },
    )
    .absolute()
    .inset_0()
}
pub(in crate::workspace) fn clock(period: u64, cx: &Context<Studio>) -> impl IntoElement + use<> {
    let now = millis();
    when_painted(Some(now + period - now % period), cx)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Question,
    Compact,
    Monitor,
    Spinner,
}
impl Mark {
    fn period(self, moves: bool) -> Option<u64> {
        moves.then_some(match self {
            Self::Question => 3_200,
            Self::Compact => 1_500,
            Self::Monitor => 1_900,
            Self::Spinner => 900,
        })
    }
    fn pause(self, elapsed: u64) -> Option<u64> {
        match self {
            Self::Question if elapsed < 2_240 => Some(2240 - elapsed),
            Self::Monitor if elapsed >= 1406 => Some(1900 - elapsed),
            _ => None,
        }
    }
    pub(super) fn draw(self, s: &Studio, id: &str, cx: &Context<Studio>) -> AnyElement {
        let moves = s.look.sidebar_motion() && !cx.reduce_motion();
        let d = div()
            .size(control_px(14.))
            .relative()
            .flex_none()
            .when_some(s.ws().inspect.as_ref(), |d, probe| {
                d.child(probe.bounds(format!("nav-mark/{id}/{self:?}/{}", moves as u8).into()))
            });
        let Some(ms) = self.period(moves) else {
            return self.paint(d, None).into_any_element();
        };
        let now = millis();
        let elapsed = now % ms;
        let due = self.pause(elapsed).map(|pause| now + pause);
        self.paint(d, Some((elapsed as f32) / (ms as f32)))
            .child(when_painted(due, cx))
            .into_any_element()
    }
    fn paint(self, d: Div, step: Option<f32>) -> Div {
        let p = palette();
        match self {
            Self::Question => d.child(
                icon("message-circle-question-mark", 14., p.orange).with_transformation(
                    Transformation::default()
                        .with_rotation(radians(tilt(step.unwrap_or_default()).to_radians())),
                ),
            ),
            Self::Compact => compact(d, step.unwrap_or_default(), p.muted),
            Self::Monitor => trace(d, step, p.accent_strong),
            Self::Spinner => d.child(
                icon("loader-circle", 14., p.accent_strong).with_transformation(
                    Transformation::default()
                        .with_rotation(radians(std::f32::consts::TAU * step.unwrap_or_default())),
                ),
            ),
        }
    }
}

// CSS ease-in-out, cubic-bezier(.42, 0, .58, 1), interpolated between keyframes.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    let mut t = x;
    for _ in 0..3 {
        let dx = ((0.52 * t - 0.78) * t + 1.26) * t - x;
        t -= dx / ((1.56 * t - 1.56) * t + 1.26);
    }
    (3. - 2. * t) * t * t
}

fn tilt(t: f32) -> f32 {
    const FRAMES: [(f32, f32); 6] = [
        (0.70, 0.),
        (0.76, -14.),
        (0.82, 10.),
        (0.88, -5.),
        (0.94, 2.),
        (1., 0.),
    ];
    for pair in FRAMES.windows(2) {
        let ((a, x), (b, y)) = (pair[0], pair[1]);
        if t <= b {
            return x + (y - x) * ease((t - a) / (b - a));
        }
    }
    0.
}

fn press(t: f32, peak: f32) -> f32 {
    if t < peak {
        ease(t / peak)
    } else {
        ease((1. - t) / 0.40)
    }
}

macro_rules! path {
    ($d:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="white" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
            $d,
            r#""/></svg>"#,
        ).as_bytes()
    };
}
fn compact(d: Div, t: f32, tint: u32) -> Div {
    let y = control_px(press(t, 0.36));
    let squash = press(t, 0.40);
    let part = |path: &'static [u8], transform: Transformation| {
        div().absolute().inset_0().child(
            svg()
                .size_full()
                .data(path)
                .text_color(rgb(tint))
                .with_transformation(transform),
        )
    };
    d.child(part(
        path!("m8 2.5 4 4 4-4"),
        Transformation::translate(point(px(0.), y)),
    ))
    .child(part(
        path!("M5 12h14"),
        Transformation::default().with_scaling(size(1. + 0.30 * squash, 1. - 0.28 * squash)),
    ))
    .child(part(
        path!("m8 21.5 4-4 4 4"),
        Transformation::translate(point(px(0.), -y)),
    ))
}

// A 50% window crosses the trace in 74% of the cycle. Clip copies of the
// fixed path to overlapping bands for feathered edges. The lit part rests
// outside the trace while the next cycle waits.
fn pulse(t: f32) -> f32 {
    (t / 0.74).clamp(0., 1.) * 1.5 - 0.5
}
fn trace(d: Div, step: Option<f32>, tint: u32) -> Div {
    let stroke = || icon("activity", 14., tint);
    let Some(t) = step else {
        return d.child(stroke());
    };
    let mut d = d.child(div().absolute().inset_0().opacity(0.4).child(stroke()));
    let start = pulse(t);
    if start >= 1. || start <= -0.5 {
        return d;
    }
    for (a, b, alpha) in [
        (0., 1., 0.22),
        (0.13, 0.88, 0.30),
        (0.27, 0.77, 0.48),
        (0.40, 0.65, 1.),
    ] {
        let left = (start + a * 0.5).max(0.);
        let right = (start + b * 0.5).min(1.);
        if left >= right {
            continue;
        }
        let x = control_px(left * 14.);
        d = d.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(x)
                .w(control_px((right - left) * 14.))
                .overflow_hidden()
                .opacity(alpha)
                .child(div().absolute().top_0().left(-x).child(stroke())),
        );
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn motion_and_rests_alternate_without_spending_frames_on_still_time() {
        assert_eq!(Mark::Question.pause(0), Some(2240));
        assert_eq!(Mark::Question.pause(2239), Some(1));
        assert_eq!(Mark::Question.pause(2240), None);
        assert_eq!(Mark::Monitor.pause(1405), None);
        assert_eq!(Mark::Monitor.pause(1406), Some(494));
        assert_eq!(Mark::Compact.pause(500), None);
        assert_eq!(Mark::Spinner.pause(500), None);
    }
    #[test]
    fn still_marks_never_schedule_an_animation() {
        for mark in [Mark::Question, Mark::Compact, Mark::Monitor, Mark::Spinner] {
            assert_eq!(mark.period(false), None);
        }
        assert_eq!(Mark::Question.period(true), Some(3200));
        assert_eq!(Mark::Compact.period(true), Some(1500));
        assert_eq!(Mark::Monitor.period(true), Some(1900));
    }
    #[test]
    fn question_waits_then_rocks_returning_to_rest() {
        for (at, angle) in [
            (0., 0.),
            (0.7, 0.),
            (0.76, -14.),
            (0.82, 10.),
            (0.88, -5.),
            (0.94, 2.),
            (1., 0.),
        ] {
            assert!((tilt(at) - angle).abs() < 0.001);
        }
        assert!((ease(0.25) - 0.12916).abs() < 0.0001);
        assert!((ease(0.75) - 0.87084).abs() < 0.0001);
    }
    #[test]
    fn compression_holds_clear_of_the_center_and_pulse_waits_outside() {
        assert_eq!(press(0., 0.36), 0.);
        assert!(press(0.36, 0.36) > press(0.36, 0.4));
        for step in [0.40, 0.51, 0.60] {
            assert!((press(step, 0.4) - 1.).abs() < 0.0001);
        }
        assert_eq!(press(1., 0.36), 0.);
        assert_eq!(pulse(0.), -0.5);
        assert_eq!(pulse(0.37), 0.25);
        assert_eq!(pulse(0.74), 1.);
        assert_eq!(pulse(1.), 1.);
    }
}
