//! The wheel, as Chromium has it in 1.x: a notch glides what it scrolls 100 pixels on, and turns
//! close together are one movement, which stays with what it began in.
use gpui_kit::{Pixels, Point, px};
use std::{
    cell::Cell,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

/// How far one of the lines goes that the system has a notch turn, three of them unless told.
pub const LINE: f32 = 100. / 3.;
/// Turns this close together are one movement of the hand,
const TOGETHER: Duration = Duration::from_millis(500);
/// unless the pointer went further than this from where the movement began.
const SLOP: Pixels = px(10.);

/// Something that can take the wheel: a box that scrolls, or a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taker(u64);

impl Default for Taker {
    fn default() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        Self(MADE.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Copy)]
struct Movement {
    of: Taker,
    began: Point<Pixels>,
    last: Instant,
}

thread_local! {
    /// The window's thread alone hears the wheel.
    static MOVEMENT: Cell<Option<Movement>> = const { Cell::new(None) };
}

impl Taker {
    /// Whether it takes a turn with the pointer at `at`: all of a movement that is its own, none of
    /// another's, and the first of a new one if it `can` do something with it.
    pub fn takes(self, at: Point<Pixels>, now: Instant, can: impl FnOnce() -> bool) -> bool {
        let goes_on = MOVEMENT.get().filter(|movement| {
            let away = at - movement.began;
            now.saturating_duration_since(movement.last) < TOGETHER
                && away.x.abs() <= SLOP
                && away.y.abs() <= SLOP
        });
        let takes = goes_on.map_or_else(can, |movement| movement.of == self);
        if takes {
            MOVEMENT.set(Some(Movement {
                of: self,
                began: goes_on.map_or(at, |movement| movement.began),
                last: now,
            }));
        }
        takes
    }
}

/// Lets the next turn begin a movement of its own, as two fingers that were put down on a touchpad anew do, or
/// another test.
pub fn forget_movement() {
    MOVEMENT.set(None);
}

/// CSS's `cubic-bezier(x1, y1, x2, y2)`, with how steep it is.
#[derive(Clone, Copy, Debug)]
struct Curve {
    x: [f64; 3],
    y: [f64; 3],
}

impl Curve {
    fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        let parts = |one: f64, two: f64| {
            let c = 3. * one;
            let b = 3. * (two - one) - c;
            [1. - c - b, b, c]
        };
        Self {
            x: parts(x1, x2),
            y: parts(y1, y2),
        }
    }

    /// `ease-in-out`, beginning as steep as `slope` instead of at rest.
    fn ease_in_out(slope: f64) -> Self {
        Self::new(0.42, 0.42 * slope.clamp(-1000., 1000.), 0.58, 1.)
    }

    fn on([a, b, c]: [f64; 3], t: f64) -> f64 {
        ((a * t + b) * t + c) * t
    }

    fn slope_on([a, b, c]: [f64; 3], t: f64) -> f64 {
        (3. * a * t + 2. * b) * t + c
    }

    /// Where along itself the curve is `x` far across, by halves: it only ever goes across.
    fn at(&self, x: f64) -> f64 {
        let (mut from, mut to) = (0., 1.);
        for _ in 0..40 {
            let middle = (from + to) / 2.;
            if Self::on(self.x, middle) < x {
                from = middle;
            } else {
                to = middle;
            }
        }
        (from + to) / 2.
    }

    fn value(&self, x: f64) -> f64 {
        match x {
            x if x <= 0. => 0.,
            x if x >= 1. => 1.,
            x => Self::on(self.y, self.at(x)),
        }
    }

    fn slope(&self, x: f64) -> f64 {
        let t = self.at(x.clamp(0., 1.));
        let across = Self::slope_on(self.x, t);
        if across == 0. {
            return 0.;
        }
        Self::slope_on(self.y, t) / across
    }
}

/// A scroll on its way, as Chromium's `ScrollOffsetAnimationCurve` has it: a fifth of a second for a
/// notch, less for a longer way, and when more comes on the way, it goes on from its speed.
#[derive(Clone, Debug)]
pub struct Glide {
    from: f64,
    to: f64,
    began: Instant,
    /// In seconds.
    lasts: f64,
    curve: Curve,
}

/// How long a way takes, in seconds.
fn lasts(way: f64) -> f64 {
    let sixtieths = 12. - (way.abs() - 120.) / 60.;
    sixtieths.clamp(6., 12.) / 60.
}

impl Glide {
    pub fn new(from: f64, to: f64, now: Instant) -> Self {
        Self {
            from,
            to,
            began: now,
            lasts: lasts(to - from),
            curve: Curve::ease_in_out(0.),
        }
    }

    /// Where it ends.
    pub fn end(&self) -> f64 {
        self.to
    }

    fn share(&self, now: Instant) -> f64 {
        let passed = now.saturating_duration_since(self.began).as_secs_f64();
        if self.lasts > 0. {
            passed / self.lasts
        } else {
            1.
        }
    }

    pub fn is_over(&self, now: Instant) -> bool {
        self.share(now) >= 1.
    }

    pub fn at(&self, now: Instant) -> f64 {
        self.from + (self.to - self.from) * self.curve.value(self.share(now))
    }

    /// What it scrolls came to be `by` further from its beginning without having moved: so does the
    /// way it goes, but one to the beginning, which is at none, still ends there.
    pub fn shift(&mut self, by: f64, now: Instant) {
        let to_beginning = self.to == 0.;
        self.from += by;
        self.to += by;
        if to_beginning {
            self.go_on(0., now);
        }
    }

    /// Goes on to another end from where it is, as fast as it goes now.
    pub fn go_on(&mut self, to: f64, now: Instant) {
        if (to - self.to).abs() < 0.01 {
            return;
        }
        let (here, share) = (self.at(now), self.share(now));
        let way = to - here;
        if share >= 1. || way.abs() < 0.01 {
            *self = Self::new(here, to, now);
            return;
        }
        // In pixels a second.
        let speed = self.curve.slope(share) * (self.to - self.from) / self.lasts;
        // A short way at speed takes no longer than it needs, or it would swing past its end.
        let needs = match way / speed * 2.5 {
            needs if needs.is_finite() && needs >= 0. => needs,
            _ => f64::INFINITY,
        };
        let lasts = lasts(way).min(needs);
        *self = Self {
            from: here,
            to,
            began: now,
            lasts,
            curve: Curve::ease_in_out(speed * lasts / way),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::point;

    /// Where a page of 1.x's web view was after a notch, in milliseconds and pixels, as it told
    /// (WebView2, December 2026).
    const MEASURED: [(f64, f64); 12] = [
        (20.1, 2.7),
        (33.1, 6.),
        (50.1, 14.7),
        (66.1, 26.),
        (83.1, 40.),
        (99.6, 54.7),
        (116.1, 69.3),
        (133.2, 82.),
        (149.6, 91.3),
        (166.1, 97.3),
        (178.6, 99.3),
        (200., 100.),
    ];

    #[test]
    fn a_notch_moves_as_it_does_in_a_browser() {
        let start = Instant::now();
        let glide = Glide::new(0., 100., start);
        for (after, place) in MEASURED {
            // The page hears of a notch a moment after it begins to move.
            let now = start + Duration::from_secs_f64((after + 6.) / 1000.);
            let off = glide.at(now) - place;
            assert!(off.abs() < 2., "after {after} ms it is {off:.2} px off");
        }
        assert!(glide.is_over(start + Duration::from_millis(200)));
        assert!(!glide.is_over(start + Duration::from_millis(199)));
    }

    #[test]
    fn a_longer_way_takes_less_time_and_more_turns_go_on_at_speed() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert!(Glide::new(0., 600., start).is_over(at(100)));
        let mut glide = Glide::new(0., 100., start);
        let before = glide.at(at(100)) - glide.at(at(98));
        glide.go_on(200., at(100));
        let after = glide.at(at(102)) - glide.at(at(100));
        assert!((after / before - 1.).abs() < 0.2, "{before} then {after}");
        assert_eq!(glide.end(), 200.);
        assert_eq!(glide.at(at(400)), 200.);
        // Turned back, it never leaves the way between where it was and its end.
        let mut glide = Glide::new(0., 100., start);
        glide.go_on(-100., at(100));
        assert!(glide.at(at(120)) < 100. && glide.at(at(400)) == -100.);
    }

    #[test]
    fn a_way_goes_on_as_the_numbers_it_goes_by_shift() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut glide = Glide::new(500., 400., start);
        let before = glide.at(at(80));
        glide.shift(35., at(80));
        assert!((glide.at(at(80)) - before - 35.).abs() < 1e-9);
        assert_eq!(glide.end(), 435.);
        // The beginning is the beginning, however far it turned out to be.
        let mut glide = Glide::new(100., 0., start);
        let before = glide.at(at(80));
        glide.shift(35., at(80));
        assert!((glide.at(at(80)) - before - 35.).abs() < 1e-6);
        assert_eq!((glide.end(), glide.at(at(600))), (0., 0.));
        // One that goes further up than was known of goes on as far as it was to.
        let mut glide = Glide::new(100., -200., start);
        glide.shift(500., at(80));
        assert_eq!((glide.end(), glide.at(at(600))), (300., 300.));
    }

    #[test]
    fn a_movement_stays_with_what_it_began_in() {
        forget_movement();
        let (inner, outer) = (Taker::default(), Taker::default());
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let here = point(px(50.), px(50.));
        assert!(inner.takes(here, at(0), || true));
        // It came to its end, and still nothing else goes on.
        assert!(!outer.takes(here, at(100), || true));
        assert!(inner.takes(here, at(100), || false));
        // With the next movement the outer one has its turn, over the inner one too.
        assert!(!inner.takes(here, at(700), || false));
        assert!(outer.takes(here, at(700), || true));
        assert!(!inner.takes(here, at(800), || true));
        // A pointer that went elsewhere begins another.
        let there = point(px(90.), px(50.));
        assert!(inner.takes(there, at(900), || true));
    }
}
