//! How a chat moves up by what is new: it sets off softly, goes no faster than one can follow, and stops
//! softly. What comes meanwhile only moves where it goes to. And how it comes down where what folded
//! above leaves it nothing to stand under.
use std::time::{Duration, Instant};

/// How firmly it is pulled to its end, and how many pixels a second it goes at most.
const SOFT: f64 = 2.4;
const FAST: f64 = 260.;
/// More than a view of it at once is not ridden through: only the last piece of the way is.
const LAST: f64 = 420.;
/// A frame that took longer moves it no further than this long does.
const FRAME: f64 = 0.04;

/// On its way to the end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    /// How fast it goes, and when its last frame was.
    speed: f64,
    last: Option<Instant>,
}

/// Where a frame of a glide goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub by: f64,
    speed: f64,
}

impl Glide {
    /// How far the frame at `now` goes of the `left` that is left, in a view so high, or none once it is
    /// there.
    pub fn step(&self, left: f64, view: f64, now: Instant) -> Option<Step> {
        if left.abs() < 0.6 && self.speed.abs() < 5. {
            return None;
        }
        // The first frame of a long way passes over all but its last piece.
        let skips = match self.last {
            None if left > view => left - LAST.min(left),
            _ => 0.,
        };
        let left = left - skips;
        let passed = self.last.map_or(0., |last| {
            now.saturating_duration_since(last).as_secs_f64().min(FRAME)
        });
        // A spring that does not swing over; where the end is far ahead it may go faster.
        let most = FAST.max(left.abs() - view * 0.7);
        let pull = SOFT * SOFT * left - 2. * SOFT * self.speed;
        let speed = (self.speed + pull * passed).clamp(-most, most);
        Some(Step {
            by: skips + speed * passed,
            speed,
        })
    }

    /// The frame at `now` was drawn, which went so.
    pub fn took(&mut self, step: Option<Step>, now: Instant) {
        self.speed = step.map_or(0., |step| step.speed);
        self.last = Some(now);
    }
}

/// On its way up into its place: what stood above went, and it stands too low by so much.
#[derive(Clone, Copy, Debug)]
pub struct Rise {
    pub from: f64,
    since: Instant,
    over: Duration,
}

impl Rise {
    pub fn new(from: f64, now: Instant) -> Self {
        let over = (from.abs() / 0.4).clamp(500., 1400.);
        Self {
            from,
            since: now,
            over: Duration::from_millis(over as u64),
        }
    }

    /// How far it still is from its place, or none once it is there.
    pub fn left(&self, now: Instant) -> Option<f64> {
        let passed = now.saturating_duration_since(self.since).as_secs_f64();
        let share = passed / self.over.as_secs_f64();
        if share >= 1. {
            return None;
        }
        // Slowly off and slowly in.
        let eased = share * share * (3. - 2. * share);
        Some(self.from * (1. - eased))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ride(way: f64, view: f64) -> (Vec<f64>, usize) {
        let start = Instant::now();
        let (mut glide, mut left, mut steps) = (Glide::default(), way, Vec::new());
        for frame in 0..4000 {
            let now = start + Duration::from_millis(frame * 8);
            let step = glide.step(left, view, now);
            let Some(own) = step else {
                return (steps, frame as usize);
            };
            left -= own.by;
            steps.push(own.by);
            glide.took(step, now);
        }
        panic!("it never comes to its end: {left}");
    }

    #[test]
    fn it_sets_off_softly_and_never_goes_past_its_end() {
        let (steps, frames) = ride(300., 800.);
        let passed: f64 = steps.iter().sum();
        assert!((passed - 300.).abs() < 1., "{passed}");
        assert!(steps.iter().all(|by| *by >= -0.01), "it never comes back");
        // No faster than one can follow: 260 pixels a second are about two a frame.
        let most = steps.iter().copied().fold(0., f64::max);
        assert!(most < 2.1, "{most}");
        assert!(steps[2] < most / 8., "it sets off softly");
        assert!((200..700).contains(&frames), "{frames}");
    }

    #[test]
    fn a_long_way_is_not_ridden_through() {
        let (steps, _) = ride(5000., 800.);
        assert!((steps[0] - 4580.).abs() < 1., "{}", steps[0]);
    }

    #[test]
    fn what_stands_too_low_comes_up_in_a_while() {
        let start = Instant::now();
        let rise = Rise::new(400., start);
        assert_eq!(rise.left(start), Some(400.));
        let half = rise.left(start + Duration::from_millis(500)).unwrap();
        assert!((half - 200.).abs() < 1., "{half}");
        assert_eq!(rise.left(start + Duration::from_millis(1001)), None);
    }
}
