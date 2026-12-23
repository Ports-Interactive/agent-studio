//! A message sent from the chat's end glides into view (`glide` in 1.x's page): each frame covers a
//! share of the way left, so what arrives meanwhile speeds it up rather than making it jump.
use std::time::{Duration, Instant};

/// How long it takes at most: following takes over from it, however much still arrives.
const LONGEST: Duration = Duration::from_millis(700);
/// How long two thirds of a way take.
const PACE: f64 = 0.08;

/// One that begins with the first frame that has something to go to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    /// When it began, and when its last frame was.
    since: Option<(Instant, Instant)>,
}

impl Glide {
    /// How far the frame at `now` goes of the `left` that is left, or none once it is there.
    pub fn step(&self, left: f64, now: Instant) -> Option<f64> {
        if left < 1. || self.is_over(now) {
            return None;
        }
        let last = self.since.map_or(now, |(_, last)| last);
        let passed = now.saturating_duration_since(last).as_secs_f64();
        let share = 1. - (-passed / PACE).exp();
        // At least a pixel a frame, so that rounding never stalls the last few.
        Some((left * share).max(left.min(1.)))
    }

    /// The frame at `now` was drawn.
    pub fn took(&mut self, now: Instant) {
        let began = self.since.map_or(now, |(began, _)| began);
        self.since = Some((began, now));
    }

    pub fn is_over(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|(began, _)| now.saturating_duration_since(began) > LONGEST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_covers_a_share_of_what_is_left_and_comes_to_its_end() {
        let start = Instant::now();
        let mut glide = Glide::default();
        let (mut left, mut frames) = (200., 0);
        while let Some(by) = glide.step(left, start + Duration::from_millis(frames * 8)) {
            assert!(by >= left.min(1.), "it always goes on");
            left -= by;
            glide.took(start + Duration::from_millis(frames * 8));
            frames += 1;
        }
        assert!(
            left < 1. && (30..70).contains(&frames),
            "{left} after {frames}"
        );
        // What keeps arriving never holds it open.
        assert_eq!(glide.step(500., start + Duration::from_secs(1)), None);
    }
}
