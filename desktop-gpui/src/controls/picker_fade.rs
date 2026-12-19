//! The 120 ms picker-in transition from ChoicePicker and ColorPicker.
//! Paint opacity alone changes. The real hit boxes and focus tree are
//! available on the first frame, including under reduced motion.
use super::*;
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Still,
    Opening,
    Fading(Instant, f32),
}

#[derive(Default)]
pub(crate) struct PickerFade(Cell<Phase>);

impl PickerFade {
    pub(crate) fn begin(&self, motion: bool) {
        self.0
            .set(if motion { Phase::Opening } else { Phase::Still });
    }

    pub(crate) fn alpha(&self) -> f32 {
        match self.0.get() {
            Phase::Still => 1.,
            Phase::Opening => 0.,
            Phase::Fading(_, alpha) => alpha,
        }
    }

    fn advance(&self, motion: bool, clock: impl FnOnce() -> Instant) -> f32 {
        let next = match self.0.get() {
            Phase::Still => return 1.,
            _ if !motion => Phase::Still,
            Phase::Opening => Phase::Fading(clock(), 0.),
            Phase::Fading(start, _) => {
                let elapsed = clock().saturating_duration_since(start);
                if elapsed >= Duration::from_millis(120) {
                    Phase::Still
                } else {
                    Phase::Fading(start, css_ease(elapsed.as_secs_f32() / 0.12))
                }
            }
        };
        self.0.set(next);
        self.alpha()
    }

    pub(crate) fn paint(&self, menu: Stateful<Div>, cx: &App) -> Stateful<Div> {
        let alpha = self.advance(!cx.reduce_motion(), Instant::now);
        if alpha >= 1. {
            return menu;
        }
        menu.opacity(alpha).child(
            canvas(|_, w, _| w.request_animation_frame(), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, PickerFade};

    #[test]
    fn opening_fades_once_and_stops_without_polling_the_clock() {
        let fade = PickerFade::default();
        let start = Instant::now();
        fade.begin(true);
        assert_eq!(fade.advance(true, || start), 0.);
        let mid = fade.advance(true, || start + Duration::from_millis(60));
        assert!(mid > 0.75 && mid < 0.85);
        assert_eq!(
            fade.advance(true, || start + Duration::from_millis(120)),
            1.
        );
        assert_eq!(
            fade.advance(true, || panic!("idle picker read the clock")),
            1.
        );
        fade.begin(true);
        assert_eq!(fade.advance(true, || start), 0.);
        assert_eq!(fade.advance(false, || unreachable!()), 1.);
        assert_eq!(fade.advance(true, || unreachable!()), 1.);
        fade.begin(false);
        assert_eq!(fade.advance(false, || unreachable!()), 1.);
    }
}
