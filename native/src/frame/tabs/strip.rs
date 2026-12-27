//! Where the tabs above lie, how far they are scrolled for one of them to show, and which of them are out
//! of sight. The sheet says how wide they are, which is alike.
use gpui_kit::{Bounds, Pixels, px};
use std::ops::Range;

/// So much of a tab on either side of the one that shows does too, over which lies what counts the others.
const BESIDE: f32 = 0.6;
/// What counts the others lies over so much of a tab: one of which less than half shows beside that is
/// counted as well.
const COVERED: f32 = 0.5;
/// So near its end, as a part of a tab, one that is held has the strip go on.
const PULLS: f32 = 0.4;
/// Less than this is no way to go: layout is a hair off.
const HAIR: Pixels = px(0.5);

/// The strip as it was laid out last, with nothing scrolled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    /// What shows of it, from the left to the right.
    view: [Pixels; 2],
    /// Each tab, in their order.
    tabs: Vec<[Pixels; 2]>,
}

impl Strip {
    pub fn new(view: Bounds<Pixels>, tabs: &[Bounds<Pixels>]) -> Self {
        let sides = |bounds: &Bounds<Pixels>| [bounds.left(), bounds.right()];
        Self {
            view: sides(&view),
            tabs: tabs.iter().map(sides).collect(),
        }
    }

    /// How wide each tab is.
    pub fn wide(&self) -> Pixels {
        self.tabs
            .first()
            .map_or(px(0.), |[left, right]| *right - *left)
    }

    /// How far it can be scrolled.
    pub fn most(&self) -> Pixels {
        let end = self.tabs.last().map_or(self.view[1], |tab| tab[1]);
        (end - self.view[1]).max(px(0.))
    }

    /// How far it is scrolled for the tab `at` to show, clear of what counts the others: no further from
    /// `past` than that takes.
    pub fn shows(&self, at: usize, past: Pixels) -> Pixels {
        let Some([left, right]) = self.tabs.get(at) else {
            return past.clamp(px(0.), self.most());
        };
        let ([from, to], beside) = (self.view, self.beside());
        let (least, most) = (*right + beside - to, *left - beside - from);
        // One wider than the strip begins with it.
        past.max(least).min(most).clamp(px(0.), self.most())
    }

    /// How much shows beside a tab that came into sight.
    pub fn beside(&self) -> Pixels {
        (self.wide() * BESIDE).min(self.spare()).max(px(0.))
    }

    /// What is left of the strip on either side of one tab in its middle.
    fn spare(&self) -> Pixels {
        (self.view[1] - self.view[0] - self.wide()) / 2.
    }

    /// Whether what counts the others has less room beside the tab that shows than it takes.
    pub fn is_tight(&self) -> bool {
        self.spare() + HAIR < self.wide() * BESIDE
    }

    /// Whether the tab `at` shows whole and clear, scrolled so far.
    pub fn is_shown(&self, at: usize, past: Pixels) -> bool {
        (self.shows(at, past) - past).abs() < HAIR
    }

    /// Which tabs are out of sight to the left, and which to the right, scrolled so far.
    pub fn out(&self, past: Pixels) -> [Range<usize>; 2] {
        let covered = self.wide() * COVERED;
        let middle = |tab: &[Pixels; 2]| (tab[0] + tab[1]) / 2. - past;
        let (left, right) = (self.view[0] + covered, self.view[1] - covered);
        let count = self.tabs.len();
        let before = match past > HAIR {
            true => self
                .tabs
                .iter()
                .take_while(|tab| middle(tab) < left)
                .count(),
            false => 0,
        };
        let rest = &self.tabs[before..];
        let after = match past < self.most() - HAIR {
            true => rest
                .iter()
                .rev()
                .take_while(|tab| middle(tab) > right)
                .count(),
            false => 0,
        };
        [0..before, count - after..count]
    }

    /// The tab beside `held` that lies at `x`, which that changes places with once it is past its middle:
    /// so the two do not change back and forth.
    pub fn passes(&self, held: usize, x: Pixels, past: Pixels) -> Option<usize> {
        let x = x.clamp(self.view[0], self.view[1]) + past;
        let over = self
            .tabs
            .iter()
            .position(|tab| x >= tab[0] && x <= tab[1])?;
        let middle = (self.tabs[over][0] + self.tabs[over][1]) / 2.;
        match over.cmp(&held) {
            std::cmp::Ordering::Less => (x < middle).then_some(over),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => (x > middle).then_some(over),
        }
    }

    /// Which way, and how much of its full speed, a tab that is held at `x` has the strip go: to the left
    /// below nothing. It goes the faster the nearer that is to the end.
    pub fn pull(&self, x: Pixels, past: Pixels) -> f32 {
        let near = (self.wide() * PULLS).as_f32().max(1.);
        let [from, to] = self.view.map(Pixels::as_f32);
        let x = x.as_f32();
        let (left, right) = ((from + near - x) / near, (x - to + near) / near);
        match () {
            _ if left > 0. && past > HAIR => -left.min(1.),
            _ if right > 0. && past < self.most() - HAIR => right.min(1.),
            _ => 0.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, size};

    /// `count` tabs of 100 pixels, 2 apart, of which the strip shows `view` pixels from 50 on.
    fn strip(count: usize, view: f32) -> Strip {
        let at =
            |left: f32, wide: f32| Bounds::new(point(px(left), px(7.)), size(px(wide), px(30.)));
        let tabs: Vec<_> = (0..count)
            .map(|tab| at(50. + 102. * tab as f32, 100.))
            .collect();
        Strip::new(at(50., view), &tabs)
    }

    #[test]
    fn a_strip_with_room_for_all_stands_still() {
        let strip = strip(4, 406.);
        assert_eq!(strip.most(), px(0.));
        assert_eq!(strip.out(px(0.)), [0..0, 4..4]);
        for at in 0..4 {
            assert_eq!(strip.shows(at, px(0.)), px(0.));
        }
        for x in [40., 51., 455., 900.] {
            assert_eq!(strip.pull(px(x), px(0.)), 0.);
        }
    }

    #[test]
    fn a_tab_comes_into_sight_clear_of_what_counts_the_others() {
        // Ten are 1018 long, of which 500 show.
        let strip = strip(10, 500.);
        assert_eq!(strip.most(), px(518.));
        // One that shows moves nothing, nor does what is past the ends.
        assert_eq!(strip.shows(1, px(0.)), px(0.));
        assert!(strip.is_shown(1, px(0.)));
        assert_eq!(strip.shows(0, px(0.)), px(0.));
        // The fifth ends at 508, and has 60 of the sixth beside it.
        assert!(!strip.is_shown(4, px(0.)));
        assert_eq!(strip.shows(4, px(0.)), px(68.));
        assert!(strip.is_shown(4, px(68.)));
        // The last ends with the strip, and the first begins it.
        assert_eq!(strip.shows(9, px(68.)), px(518.));
        assert_eq!(strip.shows(0, px(518.)), px(0.));
        // Back to the fourth, with as much of the third.
        assert_eq!(strip.shows(3, px(518.)), px(246.));
        // One that is gone leaves it where it can be.
        assert_eq!(strip.shows(10, px(900.)), px(518.));
    }

    #[test]
    fn a_strip_too_narrow_for_two_shows_the_one() {
        for view in [160., 120., 100., 70.] {
            let strip = strip(10, view);
            for (at, from) in [(4, 0.), (4, 900.), (0, 300.), (9, 0.)] {
                let past = strip.shows(at, px(from));
                let left = px(102. * at as f32) - past;
                assert!(left >= px(-0.01), "{at} begins at {left} of {view}");
                assert!(
                    left <= px((view - 100.).max(0.) + 0.01),
                    "{at} at {left} of {view}"
                );
                assert!(strip.is_shown(at, past));
            }
            assert!(strip.is_tight());
        }
        assert!(!strip(10, 220.).is_tight());
    }

    #[test]
    fn those_out_of_sight_are_counted_at_either_end() {
        let strip = strip(10, 500.);
        let out = |past: f32| strip.out(px(past)).map(|out| (out.start, out.end));
        // Of the fifth 92 show, and 50 of those are covered.
        assert_eq!(out(0.), [(0, 0), (4, 10)]);
        assert_eq!(out(7.), [(0, 1), (4, 10)]);
        assert_eq!(out(9.), [(0, 1), (5, 10)]);
        // The next goes as less than half of it shows beside what covers it, and the last ends the strip.
        assert_eq!(out(101.), [(0, 1), (5, 10)]);
        assert_eq!(out(103.), [(0, 2), (5, 10)]);
        assert_eq!(out(518.), [(0, 6), (10, 10)]);
        // Whichever shows is never among them.
        for at in 0..10 {
            for from in 0..52 {
                let past = strip.shows(at, px(from as f32 * 10.));
                assert!(
                    strip.out(past).iter().all(|out| !out.contains(&at)),
                    "{at}, {past}"
                );
            }
        }
        // Nor is any of them counted twice, however little room there is.
        for view in [30., 90., 150., 250.] {
            let strip = super::tests::strip(10, view);
            for past in 0..100 {
                let [before, after] = strip.out(px(past as f32 * 10.));
                assert!(before.end <= after.start, "{before:?} {after:?}");
            }
        }
    }

    #[test]
    fn a_tab_that_is_held_changes_places_past_the_middle_of_another() {
        let strip = strip(10, 500.);
        // The third lies from 254 to 354.
        let passes = |held: usize, x: f32, past: f32| strip.passes(held, px(x), px(past));
        assert_eq!(passes(1, 300., 0.), None);
        assert_eq!(passes(1, 306., 0.), Some(2));
        assert_eq!(passes(4, 306., 0.), None);
        assert_eq!(passes(4, 300., 0.), Some(2));
        assert_eq!(passes(2, 306., 0.), None);
        assert_eq!(passes(1, 300., 102.), None);
        assert_eq!(passes(1, 306., 102.), Some(3));
        // Past the end of the strip it is at the one there, and not at those out of sight beyond that.
        assert_eq!(passes(1, 900., 0.), Some(4));
        assert_eq!(passes(4, 0., 204.), Some(2));
    }

    #[test]
    fn a_tab_that_is_held_at_an_end_has_the_strip_go_on() {
        let strip = strip(10, 500.);
        let pull = |x: f32, past: f32| strip.pull(px(x), px(past));
        assert_eq!(pull(300., 100.), 0.);
        assert_eq!(pull(70., 100.), -0.5);
        assert_eq!(pull(20., 100.), -1.);
        assert_eq!(pull(20., 0.), 0.);
        assert_eq!(pull(530., 100.), 0.5);
        assert_eq!(pull(700., 100.), 1.);
        assert_eq!(pull(700., 518.), 0.);
    }
}
