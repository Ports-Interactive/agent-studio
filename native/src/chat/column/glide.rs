//! How a chat moves up by what is new: it sets off softly, goes no faster than one can follow, and stops
//! softly. What comes meanwhile only moves where it goes to. What its reader sent is gone to quickly, and
//! what comes after that as slowly as ever. And how it comes down where what folded above leaves it
//! nothing to stand under.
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
/// How firmly it is pulled to what its reader sent: it is as good as there in a quarter of a second, however
/// far that is.
const FIRM: f64 = 20.;
/// For how long after they did what comes is a part of that, as a picture in it is or the head of its reply.
pub const JOINS: Duration = Duration::from_millis(300);

/// On its way to the end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Glide {
    /// How fast it goes, and when its last frame was, unless it is about to set off.
    speed: f64,
    last: Option<Instant>,
    /// It set off once.
    began: bool,
    quick: Quick,
}

/// The part of its way it goes quickly, which is that to what its reader sent. What comes after that is followed
/// beside it, and no quicker for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Quick {
    left: f64,
    speed: f64,
}

/// Where a frame of a glide goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub by: f64,
    speed: f64,
    quick: Quick,
}

impl Quick {
    /// As it is so many seconds later: a spring that does not swing over, worked out for a frame of any length.
    fn after(&self, passed: f64) -> Self {
        let speed = self.speed.min(self.left * FIRM);
        let (pull, share) = (self.left * FIRM - speed, (-FIRM * passed).exp());
        Self {
            left: (self.left + pull * passed) * share,
            speed: (speed + pull * FIRM * passed) * share,
        }
    }
}

impl Glide {
    /// How much is gone quickly of the `left` that is left once it went `by` at once: all of it where its reader has
    /// `sent` something just before, and else what is left of that.
    fn quickly(&self, left: f64, by: f64, sent: bool) -> f64 {
        match sent {
            true => left,
            false => (self.quick.left - by.max(0.)).min(left).max(0.),
        }
    }

    /// How far the frame at `now` goes of the `left` that is left, in a view so high, or none once it is
    /// there. All of that is gone quickly where its reader has `sent` something just before.
    pub fn step(&self, left: f64, view: f64, now: Instant, sent: bool) -> Option<Step> {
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
        let part = self.quickly(left, skips, sent);
        let quick = Quick {
            left: part,
            ..self.quick
        };
        let quick = quick.after(passed);
        let (ahead, left) = (part - quick.left, left - part);
        // A spring that does not swing over; where the end is far ahead it may go faster.
        let most = FAST.max(left.abs() - view * 0.7);
        let pull = SOFT * SOFT * left - 2. * SOFT * self.speed;
        let speed = (self.speed + pull * passed).clamp(-most, most);
        let speed = speed.min(left.max(0.) * BRAKES);
        Some(Step {
            by: skips + ahead + speed * passed,
            speed,
            quick,
        })
    }

    /// The frame at `now` was drawn, which went so.
    pub fn took(&mut self, step: Step, now: Instant) {
        (self.speed, self.quick) = (step.speed, step.quick);
        self.last = Some(now);
        self.began = true;
    }

    /// As it goes on from a frame that held it where `left` is left, or in which its reader took it `by` further to
    /// there: it sets off softly again.
    pub fn held(&self, left: f64, by: f64, sent: bool) -> Self {
        let quick = Quick {
            left: self.quickly(left, by, sent),
            speed: 0.,
        };
        Self {
            speed: 0.,
            last: None,
            quick,
            ..*self
        }
    }

    /// The same where nobody knows how much is left.
    pub fn rests(&self) -> Self {
        self.held(f64::INFINITY, 0., false)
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
            let step = glide.step(left, view, now, false);
            let Some(own) = step else {
                return (steps, frame as usize);
            };
            left -= own.by;
            steps.push(own.by);
            glide.took(own, now);
        }
        panic!("it never comes to its end: {left}");
    }

    /// How far each frame of a way of `way` goes, one every so many milliseconds for `most` of them at most,
    /// while `comes` more is there by each. Its reader `sent` something as it sets off. Once it is there it goes on
    /// to what comes as a chat does that follows its end.
    fn rides(
        sent: bool,
        way: f64,
        [every, most]: [u64; 2],
        comes: impl Fn(u64) -> f64,
    ) -> Vec<f64> {
        let start = Instant::now();
        let (mut glide, mut gone, mut steps) = (Glide::default(), 0., Vec::new());
        for ms in (0..most).step_by(every as usize) {
            let now = start + Duration::from_millis(ms);
            let joins = sent && ms < JOINS.as_millis() as u64;
            let step = glide.step(way + comes(ms) - gone, 800., now, joins);
            glide = step.map_or_else(Glide::default, |step| {
                let mut on = glide;
                on.took(step, now);
                on
            });
            let by = step.map_or(0., |step| step.by);
            gone += by;
            steps.push(by);
        }
        steps
    }

    #[test]
    fn what_its_reader_sent_is_there_in_a_moment() {
        for way in [60., 300., 780.] {
            for every in [4, 8, 16, 33] {
                let steps = rides(true, way, [every, 700], |_| 0.);
                let by = |ms: u64| steps[..=(ms / every) as usize].iter().sum::<f64>();
                assert!(by(280) > way * 0.95, "{} of {way} by then", by(280));
                assert!((by(600) - way).abs() < 0.7, "{} of {way}", by(600));
                assert!(steps.iter().all(|by| *by >= 0.), "it never comes back");
                // Its first steps and its last are the smallest.
                let most = steps.iter().copied().fold(0., f64::max);
                let peak = steps.iter().position(|by| *by == most).unwrap();
                assert!(steps[..=peak].is_sorted() && by(40) < way * 0.25);
                assert!(steps[peak..].is_sorted_by(|a, b| a >= b));
            }
        }
        // Of a longer one the last piece is.
        let steps = rides(true, 5000., [8, 700], |_| 0.);
        assert!((steps[0] - 4580.).abs() < 1. && steps[1] < 10.);
        assert!(steps[..=35].iter().sum::<f64>() > 4975.);
    }

    /// As a picture in the message does, or what its reply says first.
    #[test]
    fn what_comes_right_with_it_is_there_as_soon() {
        let steps = rides(true, 150., [8, 800], |ms| if ms < 200 { 0. } else { 300. });
        let gone: f64 = steps[..=60].iter().sum();
        assert!(gone > 435., "{gone} of 450 within half a second");
    }

    /// Whatever kept it from going meanwhile, a window out of sight or a button that is held down.
    #[test]
    fn what_comes_after_a_pause_is_no_part_of_it() {
        let start = Instant::now();
        for held in [false, true] {
            let (mut glide, mut left) = (Glide::default(), 300.);
            let mut goes = |left: &mut f64, ms: u64| {
                let now = start + Duration::from_millis(ms);
                let step = glide.step(*left, 800., now, ms < 300);
                let step = step.expect("it is on its way");
                *left -= step.by;
                glide.took(step, now);
                if held && ms == 80 {
                    glide = glide.rests();
                }
            };
            (0..=80).step_by(8).for_each(|ms| goes(&mut left, ms));
            assert!((100. ..200.).contains(&left), "{left}");
            left += 300.;
            (3080..3360).step_by(8).for_each(|ms| goes(&mut left, ms));
            // What was sent is there by then, and what came since comes slowly.
            assert!((230. ..310.).contains(&left), "{left} left");
        }
    }

    /// Nor is what comes under a press, from the first frame with what was sent on, or after its reader went `by` on
    /// their own meanwhile. Where that is more than a view, what was sent is among what is passed over.
    #[test]
    fn what_comes_while_it_is_held_is_no_part_of_it() {
        let start = Instant::now();
        for (went, by, comes) in [
            (0, 0., 300.),
            (0, 150., 300.),
            (4, 150., 300.),
            (0, 0., 900.),
        ] {
            let (mut glide, mut left) = (Glide::default(), 300.);
            let now = |ms: u64| start + Duration::from_millis(ms);
            for frame in 0..went {
                let step = glide.step(left, 800., now(frame * 8), true).unwrap();
                left -= step.by;
                glide.took(step, now(frame * 8));
            }
            glide = glide.held(left, 0., true);
            left += comes - by;
            glide = glide.held(left, by, false).rests();
            for frame in 0..35 {
                let at = now(5000 + frame * 8);
                let step = glide.step(left, 800., at, false).unwrap();
                left -= step.by;
                glide.took(step, at);
            }
            let least = comes.min(LAST) - 60.;
            assert!((least..comes + 12.).contains(&left), "{left}: {went}, {by}");
        }
    }

    /// Which comes nearer as the view gets higher or something above it goes, while more joins it or later.
    #[test]
    fn it_never_goes_past_what_was_sent() {
        let start = Instant::now();
        for (nears, to) in [(6, 3.), (6, 40.), (45, 3.), (45, 40.)] {
            let (mut glide, mut way) = (Glide::default(), 500.);
            for frame in 0..160 {
                way += if frame == 36 { 500. } else { 0. };
                way = if frame == nears { to } else { way };
                let now = start + Duration::from_millis(frame * 8);
                let Some(step) = glide.step(way, 1200., now, frame < 38) else {
                    break;
                };
                let (by, frame) = (step.by, frame * 8);
                assert!((0. ..=way).contains(&by), "{by} of {way} at {frame} ms");
                way -= by;
                glide.took(step, now);
            }
            assert!(way < 0.7, "{way} left");
        }
    }

    /// As it was on its way to what the chat's reply did before.
    #[test]
    fn one_that_goes_slowly_goes_on_quickly_from_there() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let (mut glide, mut left, mut steps) = (Glide::default(), 400., Vec::new());
        let mut way = 0.;
        for frame in 0..200 {
            if frame == 100 {
                left += 150.;
                way = left;
            }
            let sent = (100..138).contains(&frame);
            let step = glide.step(left, 800., at(frame * 8), sent);
            let by = step.map_or(0., |step| step.by);
            step.into_iter()
                .for_each(|step| glide.took(step, at(frame * 8)));
            left -= by;
            steps.push(by);
        }
        assert!(steps[99] > 1.9 && steps[100] >= steps[99], "it stopped");
        let gone: f64 = steps[100..=135].iter().sum();
        assert!(gone > way * 0.95, "{gone} of {way}");
        assert!(left.abs() < 0.7, "{left} left");
    }

    /// A reply may write on without a stop from the first moment.
    #[test]
    fn what_comes_after_it_is_followed_as_slowly_as_ever() {
        let writes = |from: u64, a_second: f64| {
            move |ms: u64| ms.saturating_sub(from).min(4000) as f64 / 1000. * a_second
        };
        for (from, a_second) in [(0, 200.), (120, 60.), (250, 400.), (500, 150.)] {
            let steps = rides(true, 300., [8, 9000], writes(from, a_second));
            // No faster than one can follow: 260 pixels a second are about two a frame.
            let later = &steps[75..];
            let most = later.iter().copied().fold(0., f64::max);
            assert!(most < 2.2, "{most} a frame, from {from} on {a_second}");
            // And without a leap from one frame to the next.
            let leaps = later.windows(2).map(|two| (two[1] - two[0]).abs());
            let leap = leaps.fold(0., f64::max);
            assert!(leap < 0.5, "{leap} from one frame to the next");
            let gone: f64 = steps.iter().sum();
            let all = 300. + 4. * a_second;
            assert!((gone - all).abs() < 1., "{gone} of {all}");
            // Nobody could tell it from a chat that only followed all along.
            let ever = rides(false, 0., [8, 9000], writes(from.max(300), a_second));
            let behind = |steps: &[f64]| steps[..250].iter().sum::<f64>();
            let sooner = writes(from, a_second)(300);
            let apart = behind(&steps) - 300. - sooner - behind(&ever);
            assert!(apart.abs() < 12., "{apart} apart after two seconds");
        }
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
                let Some(own) = glide.step(way, 1000., now, false) else {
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
            let step = glide.step(5000., 800., at(ms), false).unwrap();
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
        glide = glide.rests();
        // However long that was, and however far it still is.
        assert_eq!(goes(&mut glide, 9000), 0.);
        assert!(goes(&mut glide, 9008) < 2.);
        // To what its reader sent it goes on as quickly then.
        let (mut glide, mut left) = (Glide::default(), 400.);
        let mut goes = |glide: &mut Glide, ms: u64| {
            let step = glide.step(left, 800., at(ms), ms < 300);
            let by = step.map_or(0., |step| step.by);
            step.into_iter().for_each(|step| glide.took(step, at(ms)));
            left -= by;
            by
        };
        let before: f64 = (0..10).map(|frame| goes(&mut glide, frame * 8)).sum();
        assert!((100. ..300.).contains(&before), "{before}");
        glide = glide.rests();
        assert_eq!(goes(&mut glide, 9000), 0.);
        assert!(goes(&mut glide, 9008) < 10.);
        let after: f64 = (2..40)
            .map(|frame| goes(&mut glide, 9000 + frame * 8))
            .sum();
        assert!(before + after > 380., "{before} and {after}");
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
