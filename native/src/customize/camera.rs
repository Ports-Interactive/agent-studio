//! From where one looks at the window of a sample: how large it is drawn, and where its corner lies on the floor it
//! stands on. The part that is customized is seen as large as it is, or as it fits, with as much of the window
//! around it as has room, until its reader moves it by the wheel, a drag or the keys.
use super::samples::{HIGH, WIDE};
use gpui_kit::{Bounds, Pixels, Point, Size, point, px, size};
use std::time::{Duration, Instant};

/// Free room around what is looked at.
const PAD: f32 = 20.;
/// As much of the window stays in sight, wherever it is dragged.
const STAYS: f32 = 70.;
/// How small and how large it can be made.
const TIMES: [f32; 2] = [0.2, 4.];
/// How long it takes to another place, and how long a turn of the wheel does.
const FLIES: Duration = Duration::from_millis(420);
const GLIDES: Duration = Duration::from_millis(130);

/// How large the window is drawn, and where its corner lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub at: Point<f32>,
    pub times: f32,
}

/// A part of the window, or all of it.
pub type Place = Bounds<f32>;

pub const WHOLE: Place = Bounds {
    origin: Point { x: 0., y: 0. },
    size: Size {
        width: WIDE,
        height: HIGH,
    },
};

/// The view that shows `place` in a `room`.
pub fn seen(place: Place, room: Size<f32>) -> View {
    let fits = |room: f32, long: f32| (room - PAD * 2.) / long.max(1.);
    let times = fits(room.width, place.size.width);
    let times = times.min(fits(room.height, place.size.height));
    let times = times.clamp(0.05, 1.);
    let along = |from: f32, long: f32, room: f32, whole: f32| match whole * times <= room - PAD * 2.
    {
        true => (room - whole * times) / 2.,
        false => {
            let middle = room / 2. - (from + long / 2.) * times;
            middle.clamp(room - PAD - whole * times, PAD)
        }
    };
    View {
        at: point(
            along(place.origin.x, place.size.width, room.width, WIDE),
            along(place.origin.y, place.size.height, room.height, HIGH),
        ),
        times,
    }
}

impl View {
    /// `by` times as large, with what is at `around` staying there. In a room so small that its part fits it at a size
    /// below the least one, it goes down to that, `fits`.
    fn zoomed(self, by: f32, around: Point<f32>, fits: f32) -> Self {
        // It may be smaller still, as one that was moved in a smaller room.
        let least = TIMES[0].min(fits).min(self.times);
        let times = (self.times * by).clamp(least, TIMES[1]);
        let own = |at: f32, corner: f32| at - (at - corner) / self.times * times;
        Self {
            at: point(own(around.x, self.at.x), own(around.y, self.at.y)),
            times,
        }
    }

    fn within(self, room: Size<f32>) -> Self {
        let own = |at: f32, whole: f32, room: f32| {
            let least = STAYS - whole * self.times;
            at.clamp(least, (room - STAYS).max(least))
        };
        Self {
            at: point(
                own(self.at.x, WIDE, room.width),
                own(self.at.y, HIGH, room.height),
            ),
            ..self
        }
    }

    /// Whether what was drawn as this one shows it is as sharp as `other` does: as large, and whole pixels of the
    /// display further, of which the window has `scale`.
    pub fn is_as_sharp(self, other: Self, scale: f32) -> bool {
        let is_whole = |far: f32| (far * scale - (far * scale).round()).abs() < 0.02;
        let far = other.at - self.at;
        (self.times - other.times).abs() < 1e-4 && is_whole(far.x) && is_whole(far.y)
    }

    fn between(self, to: Self, share: f32) -> Self {
        let own = |one: f32, other: f32| one + (other - one) * share;
        Self {
            at: point(own(self.at.x, to.at.x), own(self.at.y, to.at.y)),
            times: own(self.times, to.times),
        }
    }

    /// Where `place` of the window shows.
    pub fn shows(self, place: Place) -> Place {
        Bounds {
            origin: self.at + place.origin.map(|at| at * self.times),
            size: place.size.map(|side| side * self.times),
        }
    }
}

/// How far along something is that begins fast and comes to rest slowly: the sheets' cubic-bezier(0.22, 1, 0.36, 1).
fn eased(share: f32) -> f32 {
    if share <= 0. || share >= 1. {
        return share.clamp(0., 1.);
    }
    let bezier = |own: f32, one: f32, other: f32| {
        let rest = 1. - own;
        3. * rest * rest * own * one + 3. * rest * own * own * other + own * own * own
    };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..18 {
        let middle = (low + high) / 2.;
        match bezier(middle, 0.22, 0.36) < share {
            true => low = middle,
            false => high = middle,
        }
    }
    bezier((low + high) / 2., 1., 1.)
}

/// What is on its way: from where, since when, and how long that takes.
#[derive(Clone, Copy, Debug)]
struct Way {
    view: View,
    lit: Place,
    since: Instant,
    takes: Duration,
    /// A frame has shown it since it set out.
    began: bool,
}

/// What the window is looked at with.
#[derive(Debug)]
pub struct Camera {
    /// The part it was led to last, and the one that is in the light.
    of: &'static str,
    lit: Place,
    to: View,
    way: Option<Way>,
    /// Its reader moved it, and it stays where they have it until they are led elsewhere.
    own: bool,
    room: Size<f32>,
    began: bool,
    /// How many pixels of the display one of the window's is wide, on which it comes to rest. None before that is
    /// known.
    pixels: f32,
    /// Nothing is to move: it is at once where it is to be.
    calm: bool,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            of: "",
            lit: WHOLE,
            to: seen(WHOLE, size(WIDE, HIGH)),
            way: None,
            own: false,
            room: size(0., 0.),
            began: false,
            pixels: 0.,
            calm: false,
        }
    }
}

impl Camera {
    /// The view now, and the part of the window in the light.
    pub fn now(&self, now: Instant) -> (View, Place) {
        let Some(way) = self.way else {
            return (self.to, self.lit);
        };
        let passed = now.saturating_duration_since(way.since).as_secs_f32();
        let share = eased((passed / way.takes.as_secs_f32()).min(1.));
        let own = |one: f32, other: f32| one + (other - one) * share;
        let lit = Bounds {
            origin: point(
                own(way.lit.origin.x, self.lit.origin.x),
                own(way.lit.origin.y, self.lit.origin.y),
            ),
            size: size(
                own(way.lit.size.width, self.lit.size.width),
                own(way.lit.size.height, self.lit.size.height),
            ),
        };
        (way.view.between(self.to, share), lit)
    }

    /// Whether it is on its way, which ends by itself. It is asked with each frame: the time goes from the first after
    /// it set out, however long what else came with that took to draw, or it would begin with a leap.
    pub fn moves(&mut self, now: Instant) -> bool {
        if let Some(way) = self
            .way
            .as_mut()
            .filter(|way| !way.began && now > way.since)
        {
            (way.began, way.since) = (true, now);
        }
        let done = |way: &Way| now.saturating_duration_since(way.since) >= way.takes;
        if self.way.as_ref().is_some_and(done) {
            self.way = None;
        }
        self.way.is_some()
    }

    pub fn is_on_way(&self) -> bool {
        self.way.is_some()
    }

    /// It comes to rest on whole pixels of the display from now on, where letters and lines are sharp.
    pub fn rests_on(&mut self, pixels: f32) {
        self.pixels = pixels;
    }

    fn settled(&self, view: View) -> View {
        let near = |at: f32| match self.pixels > 0. {
            true => (at * self.pixels).round() / self.pixels,
            false => at,
        };
        View {
            at: view.at.map(near),
            ..view
        }
    }

    fn sets_out(&mut self, to: View, lit: Place, takes: Duration, now: Instant) {
        let takes = if self.calm { Duration::ZERO } else { takes };
        let to = self.settled(to);
        if self.to == to && self.lit == lit {
            return;
        }
        let (view, before) = self.now(now);
        self.way = (!takes.is_zero()).then_some(Way {
            view,
            lit: before,
            since: now,
            takes,
            began: false,
        });
        (self.to, self.lit) = (to, lit);
    }

    /// The window stands in a `room` with the part `of` at `place`: what is another by that is gone to, at once where
    /// it is `calm`, where the room is another, and as it first shows.
    pub fn stands(
        &mut self,
        of: &'static str,
        place: Place,
        room: Size<f32>,
        calm: bool,
        now: Instant,
    ) {
        if std::mem::replace(&mut self.of, of) != of {
            self.own = false;
        }
        let grew = std::mem::replace(&mut self.room, room) != room;
        let began = std::mem::replace(&mut self.began, true);
        let to = match self.own {
            true => self.to.within(room),
            false => seen(place, room),
        };
        self.calm = calm;
        let takes = match grew || !began {
            true => Duration::ZERO,
            false => FLIES,
        };
        self.sets_out(to, place, takes, now);
    }

    /// Its reader makes the window `by` times as large around a point of the room, or its middle.
    pub fn zoom(&mut self, by: f32, around: Option<Point<f32>>, quickly: bool, now: Instant) {
        let middle = self.room.map(|side| side / 2.);
        let around = around.unwrap_or(point(middle.width, middle.height));
        let fits = seen(self.lit, self.room).times;
        let to = self.to.zoomed(by, around, fits).within(self.room);
        self.own = true;
        let takes = if quickly { GLIDES } else { FLIES };
        self.sets_out(to, self.lit, takes, now);
    }

    /// The view as it stands now is held, to be dragged from there.
    pub fn hold(&mut self, now: Instant) -> View {
        let (view, lit) = self.now(now);
        self.way = None;
        (self.to, self.lit) = (view, lit);
        view
    }

    /// What was held at `from` is `by` further.
    pub fn drag(&mut self, from: View, by: Point<f32>) {
        self.own = true;
        let to = View {
            at: from.at + by,
            ..from
        };
        self.to = self.settled(to.within(self.room));
    }

    pub fn step(&mut self, by: Point<f32>, now: Instant) {
        self.own = true;
        let to = View {
            at: self.to.at + by,
            ..self.to
        };
        self.sets_out(to.within(self.room), self.lit, FLIES, now);
    }

    /// It is led back to its part.
    pub fn center(&mut self, now: Instant) {
        self.own = false;
        self.sets_out(seen(self.lit, self.room), self.lit, FLIES, now);
    }

    /// How large the window is, or is to be, in hundredths.
    pub fn percent(&self) -> u32 {
        (self.to.times * 100.).round() as u32
    }
}

/// `bounds` in numbers, from `corner` on.
pub fn place_in(bounds: Bounds<Pixels>, corner: Point<Pixels>) -> Place {
    Bounds {
        origin: (bounds.origin - corner).map(|at| at.as_f32()),
        size: bounds.size.map(|side| side.as_f32()),
    }
}

/// `place` as it lies on the window, from `corner` on.
pub fn bounds_of(place: Place, corner: Point<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: corner + place.origin.map(px),
        size: place.size.map(px),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: f32, y: f32, wide: f32, high: f32) -> Place {
        Bounds {
            origin: point(x, y),
            size: size(wide, high),
        }
    }

    #[test]
    fn a_part_is_seen_as_it_is_and_the_whole_window_as_it_fits() {
        let room = size(700., 600.);
        let whole = seen(WHOLE, room);
        assert_eq!(whole.times, 660. / 1280.);
        assert_eq!(whole.at.x, 20.);
        // The sidebar at the left: it does not grow, and nothing but a margin is beside it there.
        let side = seen(place(0., 0., 284., 800.), room);
        assert_eq!(side.times, 0.7);
        assert_eq!((side.at.x, side.at.y), (20., 20.));
        // What lies at the end shows with the end of the window.
        let panel = seen(place(880., 50., 400., 300.), room);
        assert_eq!((panel.times, panel.at.x), (1., 700. - 20. - 1280.));
    }

    #[test]
    fn what_the_pointer_is_on_stays_there_as_it_grows() {
        let (now, room) = (Instant::now(), size(700., 600.));
        let mut camera = Camera::default();
        camera.stands("panel", place(880., 50., 400., 300.), room, false, now);
        assert!(!camera.moves(now), "it stands there from the start");
        let around = point(200., 300.);
        let under = |view: View| (around - view.at).map(|far| far / view.times);
        let before = under(camera.now(now).0);
        camera.zoom(1.3, Some(around), true, now);
        for passed in [0, 40, 90, 400] {
            let (view, _) = camera.now(now + Duration::from_millis(passed));
            let off = under(view) - before;
            assert!(
                off.x.abs() < 0.01 && off.y.abs() < 0.01,
                "{off:?} after {passed}"
            );
        }
        assert_eq!(camera.percent(), 130);
    }

    /// In a room so small that the window fits it smaller than one could make it, smaller is no larger.
    #[test]
    fn smaller_is_never_larger() {
        let now = Instant::now();
        let mut camera = Camera::default();
        camera.stands("window", WHOLE, size(500., 120.), false, now);
        assert_eq!(camera.percent(), 10);
        camera.zoom(0.8, None, false, now);
        assert_eq!(camera.percent(), 10);
        camera.zoom(1.25, None, false, now);
        assert_eq!(camera.percent(), 13);
        // And back to where it fitted.
        (0..3).for_each(|_| camera.zoom(0.8, None, false, now));
        assert_eq!(camera.percent(), 10);
        // Moved by its reader it stays as it is in a larger room, and no smaller makes it larger there.
        camera.stands("window", WHOLE, size(900., 600.), false, now);
        camera.zoom(0.8, None, false, now);
        assert_eq!(camera.percent(), 10);
        // Elsewhere it goes down to a fifth, and up to four times.
        let mut camera = Camera::default();
        camera.stands("window", WHOLE, size(900., 600.), false, now);
        (0..30).for_each(|_| camera.zoom(0.8, None, false, now));
        assert_eq!(camera.percent(), 20);
        (0..30).for_each(|_| camera.zoom(1.25, None, false, now));
        assert_eq!(camera.percent(), 400);
    }

    #[test]
    fn a_way_begins_with_the_frame_that_shows_it() {
        let (now, room) = (Instant::now(), size(700., 600.));
        let later = |passed: u64| now + Duration::from_millis(passed);
        let mut camera = Camera::default();
        camera.stands("sidebar", place(0., 0., 284., 800.), room, false, now);
        let from = camera.now(now).0;
        camera.stands(
            "panel",
            place(880., 50., 400., 300.),
            room,
            false,
            later(10),
        );
        assert!(camera.moves(later(10)));
        // The frame after it took long.
        assert!(camera.moves(later(200)));
        assert_eq!(camera.now(later(200)).0, from);
        assert!(camera.moves(later(619)) && !camera.moves(later(620)));
    }

    #[test]
    fn it_stays_where_it_was_dragged_until_another_part_is_chosen() {
        let (now, room) = (Instant::now(), size(700., 600.));
        let later = |passed: u64| now + Duration::from_millis(passed);
        let mut camera = Camera::default();
        let (side, foot) = (place(0., 0., 284., 800.), place(0., 740., 284., 60.));
        camera.stands("sidebar", side, room, false, now);
        let from = camera.hold(now);
        camera.drag(from, point(100., 5000.));
        let dragged = camera.now(now).0;
        assert_eq!(dragged.at.x, from.at.x + 100.);
        assert_eq!(dragged.at.y, 600. - STAYS, "some of it stays in sight");
        camera.stands("sidebar", side, room, false, later(10));
        assert_eq!(camera.now(later(10)).0, dragged);
        // A part that is laid out anew by another choice takes the light along, and nothing else.
        camera.stands("sidebar", place(0., 0., 320., 800.), room, false, later(20));
        assert_eq!(camera.now(later(900)), (dragged, place(0., 0., 320., 800.)));
        camera.stands("footer", foot, room, false, later(1000));
        assert_eq!(camera.now(later(1000)).0, dragged, "it sets out from there");
        assert!(camera.moves(later(1001)));
        assert_eq!(camera.now(later(2000)), (seen(foot, room), foot));
        // Back to the middle of it.
        camera.moves(later(2000));
        camera.zoom(4., None, false, later(2000));
        camera.center(later(3000));
        assert_eq!(camera.now(later(4000)).0, seen(foot, room));
    }

    #[test]
    fn it_comes_to_rest_where_letters_are_sharp() {
        let (now, room) = (Instant::now(), size(701., 603.));
        let mut camera = Camera::default();
        camera.rests_on(1.5);
        camera.stands("sidebar", place(0., 0., 284., 800.), room, false, now);
        camera.zoom(1.17, Some(point(33., 71.)), true, now);
        let later = now + Duration::from_secs(1);
        let (view, _) = camera.now(later);
        for at in [view.at.x, view.at.y] {
            assert!((at * 1.5 - (at * 1.5).round()).abs() < 1e-3, "{view:?}");
        }
        // Dragged by whole pixels it is as sharp as it was drawn, and not between them or at another size.
        let moved = |by: f32| View {
            at: view.at + point(by, 0.),
            ..view
        };
        assert!(view.is_as_sharp(moved(-40. / 1.5), 1.5));
        assert!(!view.is_as_sharp(moved(0.3), 1.5));
        assert!(!view.is_as_sharp(View { times: 1., ..view }, 1.5));
    }

    #[test]
    fn a_way_begins_fast_and_ends_slowly() {
        assert!(eased(0.) < 0.001 && eased(1.) > 0.999);
        assert!(eased(0.25) > 0.6 && eased(0.5) > 0.9);
    }
}
