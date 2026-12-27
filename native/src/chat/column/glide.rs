//! How a chat moves up by what is new: it sets off softly, goes no faster than one can follow, and stops
//! softly. What comes meanwhile only moves where it goes to. And how it comes down where what folded
//! above leaves it nothing to stand under.
use std::time::{Duration, Instant};

/// How firmly it is pulled to its end, and how many pixels a second it goes at most.
const SOFT: f64 = 2.4;
const FAST: f64 = 260.;
/// How much of the way left it goes in a second at most. A way that was long from the first takes less, but
/// where it goes to can come nearer than it stops from.
const BRAKES: f64 = 8.;
/// More than a view of it at once is not ridden through: only the last piece of the way is.
const LAST: f64 = 420.;
/// A frame that took longer moves it no further than this long does.
const FRAME: f64 = 0.04;

/// On its way to the end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    /// How fast it goes, and when its last frame was, unless it is about to set off.
    speed: f64,
    last: Option<Instant>,
    /// It set off once.
    began: bool,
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
        let skips = match self.began {
            false if left > view => left - LAST.min(left),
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
        let speed = speed.min(left.max(0.) * BRAKES);
        Some(Step {
            by: skips + speed * passed,
            speed,
        })
    }

    /// The frame at `now` was drawn, which went so.
    pub fn took(&mut self, step: Step, now: Instant) {
        self.speed = step.speed;
        self.last = Some(now);
        self.began = true;
    }

    /// It is held where it is, and sets off softly again from there.
    pub fn rests(&mut self) {
        (self.speed, self.last) = (0., None);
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
            glide.took(own, now);
        }
        panic!("it never comes to its end: {left}");
    }

    /// As a long text does that begins while the chat is on its way to what came before.
    #[test]
    fn it_stops_softly_where_its_end_comes_nearer() {
        let start = Instant::now();
        for left in [2., 20., 60.] {
            let mut glide = Glide::default();
            let (mut way, mut speeds) = (900., Vec::new());
            for frame in 0..400 {
                if frame == 200 {
                    way = left;
                }
                let now = start + Duration::from_millis(frame * 8);
                let Some(own) = glide.step(way, 1000., now) else {
                    break;
                };
                (way, speeds) = (way - own.by, [speeds, vec![own.speed]].concat());
                glide.took(own, now);
            }
            assert!(speeds[199] > 250., "{}", speeds[199]);
            assert!((-0.01..0.7).contains(&way), "{way} after {left}");
            assert!(speeds[200..].is_sorted_by(|a, b| a >= b), "{speeds:?}");
        }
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
    fn one_that_was_held_sets_off_softly_from_where_it_is() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut glide = Glide::default();
        let goes = |glide: &mut Glide, ms: u64| {
            let step = glide.step(5000., 800., at(ms)).unwrap();
            glide.took(step, at(ms));
            step.by
        };
        assert!(
            goes(&mut glide, 0) > 4000.,
            "a long way is not ridden through"
        );
        (1..60).for_each(|frame| {
            goes(&mut glide, frame * 8);
        });
        assert!(goes(&mut glide, 480) > 2.);
        glide.rests();
        // However long that was, and however far it still is.
        assert_eq!(goes(&mut glide, 9000), 0.);
        assert!(goes(&mut glide, 9008) < 2.);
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
