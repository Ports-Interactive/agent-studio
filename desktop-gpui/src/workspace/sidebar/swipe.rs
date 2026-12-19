//! Single-finger navigation geometry. Coordinates are CSS/GPUI pixels and times
//! are monotonic milliseconds from the same input stream as the release.
const EDGE: f32 = 28.;
const LOCK: f32 = 10.;
const COMMIT: f32 = 0.4;
const FLICK: f64 = 0.45;
const SAMPLE: f64 = 100.;

#[derive(Clone, Copy, Debug)]
pub(super) struct Position {
    pub x: f32,
    pub y: f32,
    pub time: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Swipe {
    pub width: f32,
    pub open: bool,
    start: Position,
    at: Position,
    from: Position,
    pub moving: bool,
}

impl Swipe {
    pub fn begin(open: bool, width: f32, start: Position) -> Option<Self> {
        (width > 0. && (open || start.x <= EDGE)).then_some(Self {
            width,
            open,
            start,
            at: start,
            from: start,
            moving: false,
        })
    }

    /// None while undecided, false hands ownership to the touched content.
    pub fn travel(&mut self, at: Position) -> Option<bool> {
        let previous = self.at;
        self.at = at;
        if !self.moving {
            let (dx, dy) = (at.x - self.start.x, at.y - self.start.y);
            if dx.abs() < LOCK && dy.abs() < LOCK {
                return None;
            }
            if dx.abs() <= dy.abs() || self.open != (dx < 0.) {
                return Some(false);
            }
            self.moving = true;
            self.from = previous;
        } else if at.time - self.from.time > SAMPLE {
            self.from = previous;
        }
        Some(true)
    }

    pub fn progress(&self) -> f32 {
        let dx = self.at.x - self.start.x;
        ((dx + if self.open { self.width } else { 0. }) / self.width).clamp(0., 1.)
    }

    pub fn settles_open(&self, time: f64) -> bool {
        let elapsed = time.max(self.at.time) - self.from.time;
        if elapsed > 0. {
            let speed = f64::from(self.at.x - self.from.x) / elapsed;
            if speed.abs() >= FLICK {
                return speed > 0.;
            }
        }
        self.progress() >= if self.open { 1. - COMMIT } else { COMMIT }
    }
}

/// CSS ease, cubic-bezier(.25, .1, .25, 1), applied to the remaining distance.
pub(super) fn ease(x: f32) -> f32 {
    let mut t = x.clamp(0., 1.);
    for _ in 0..5 {
        let dx = ((t - 0.75) * t + 0.75) * t - x;
        t = (t - dx / ((3. * t - 1.5) * t + 0.75)).clamp(0., 1.);
    }
    ((-1.7 * t + 2.4) * t + 0.3) * t
}

#[cfg(test)]
mod tests {
    use super::{Position, Swipe, ease};
    fn p(x: f32, dy: f32, time: f64) -> Position {
        Position {
            x,
            y: 400. + dy,
            time,
        }
    }
    fn begin(open: bool) -> Swipe {
        Swipe::begin(open, 300., p(if open { 160. } else { 8. }, 0., 0.)).unwrap()
    }
    fn moved(open: bool, x: f32, time: f64) -> Swipe {
        let mut swipe = begin(open);
        swipe.travel(p(x, 0., time));
        swipe
    }
    #[test]
    fn shares_the_reference_edge_and_direction_lock() {
        assert!(Swipe::begin(false, 320., p(28., 0., 0.)).is_some());
        assert!(Swipe::begin(false, 320., p(28.5, 0., 0.)).is_none());
        assert!(Swipe::begin(true, 0., p(8., 0., 0.)).is_none());
        let mut s = begin(false);
        assert_eq!(s.travel(p(14., 4., 1.)), None);
        assert_eq!(s.travel(p(30., 0., 2.)), Some(true));
        assert_eq!(begin(true).travel(p(100., 0., 1.)), Some(true));
        for (open, x, y) in [
            (false, -20., 0.),
            (true, 200., 0.),
            (false, 30., 40.),
            (true, 100., -80.),
            (false, 8., 30.),
            (false, 20., 12.),
        ] {
            assert_eq!(begin(open).travel(p(x, y, 1.)), Some(false));
        }
    }
    #[test]
    fn follows_the_finger_in_both_directions_clamping_the_endpoints() {
        for (open, x, amount) in [
            (false, 8., 0.),
            (false, 158., 0.5),
            (false, 500., 1.),
            (true, 160., 1.),
            (true, 100., 0.8),
            (true, -200., 0.),
        ] {
            assert_eq!(moved(open, x, 900.).progress(), amount);
        }
    }
    #[test]
    fn slow_drags_travel_forty_percent_to_change_state() {
        for (open, x, result) in [
            (false, 100., false),
            (false, 128., true),
            (false, 130., true),
            (true, 100., true),
            (true, 40., true),
            (true, 20., false),
        ] {
            assert_eq!(moved(open, x, 900.).settles_open(900.), result);
        }
    }
    #[test]
    fn recent_flick_wins_until_the_finger_stops() {
        assert!(moved(false, 40., 40.).settles_open(45.));
        assert!(!moved(true, 120., 40.).settles_open(45.));
        let mut turned = moved(false, 260., 880.);
        turned.travel(p(200., 0., 900.));
        assert!(!turned.settles_open(905.));
        assert!(turned.settles_open(1400.));
    }
    #[test]
    fn settling_matches_css_ease_and_never_overshoots() {
        assert!(ease(0.) < 0.001 && (ease(1.) - 1.).abs() < 0.001);
        assert!((ease(0.5) - 0.8024).abs() < 0.001);
        for i in 1..=100 {
            let x = i as f32 / 100.;
            assert!(ease(x - 0.01) < ease(x) && ease(x) < 1.001);
        }
    }
}
