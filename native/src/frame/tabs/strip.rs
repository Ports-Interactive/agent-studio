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
/// So much is between two tabs, as the sheet has it.
const GAP: Pixels = px(2.);
/// Less than so many pixels of the display is no way to go: what scrolls ends with whole ones of its content
/// and of what shows it, each to the nearest.
const HAIR: f32 = 1.5;

/// The strip as it was laid out last, with nothing scrolled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    /// What shows of it, from the left to the right.
    view: [Pixels; 2],
    /// Each tab, in their order.
    tabs: Vec<[Pixels; 2]>,
    /// So much room follows them, for those that closed under the pointer.
    after: Pixels,
    /// So much is no way to go.
    hair: Pixels,
}

/// What of where the tabs lie says how they are drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    /// Those out of sight to the left, and to the right.
    pub out: [Range<usize>; 2],
    /// How much shows beside a tab that came into sight.
    pub beside: Pixels,
    /// What counts the others has less room beside the tab that shows than it takes.
    pub tight: bool,
}

impl Strip {
    /// Of `count` tabs, which lie in `row` with `after` left at its end, on a display with `scale` pixels to one.
    pub fn new(
        view: Bounds<Pixels>,
        row: Bounds<Pixels>,
        count: usize,
        after: Pixels,
        scale: f32,
    ) -> Self {
        let each = (row.size.width - after + GAP) / count.max(1) as f32;
        let tab = |at: usize| {
            let left = row.left() + each * at as f32;
            [left, left + each - GAP]
        };
        Self {
            view: [view.left(), view.right()],
            tabs: (0..count).map(tab).collect(),
            after,
            hair: px(HAIR / scale),
        }
    }

    /// How wide each tab is.
    pub fn wide(&self) -> Pixels {
        self.tabs
            .first()
            .map_or(px(0.), |[left, right]| *right - *left)
    }

    /// How far it is scrolled as the tab `at` closes for the next to lie there then, or the one before the last.
    pub fn closes(&self, at: usize, past: Pixels) -> Pixels {
        match at + 1 == self.tabs.len() {
            true => (past - self.wide() - GAP).max(px(0.)),
            false => past,
        }
    }

    /// How much room has to follow `count` tabs, each `wide`, for the strip to stay scrolled so far.
    pub fn follows(&self, count: usize, wide: Pixels, past: Pixels) -> Pixels {
        let long = (wide + GAP) * count as f32 - GAP;
        match past > self.hair {
            true => (past + self.view[1] - self.view[0] - long).max(px(0.)),
            false => px(0.),
        }
    }

    /// How far it can be scrolled.
    pub fn most(&self) -> Pixels {
        let end = self.tabs.last().map_or(self.view[1], |tab| tab[1]);
        (end + self.after - self.view[1]).max(px(0.))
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

    fn beside(&self) -> Pixels {
        (self.wide() * BESIDE).min(self.spare()).max(px(0.))
    }

    /// What is left of the strip on either side of one tab in its middle.
    fn spare(&self) -> Pixels {
        (self.view[1] - self.view[0] - self.wide()) / 2.
    }

    /// Whether the tab `at` shows whole and clear, scrolled so far.
    pub fn is_shown(&self, at: usize, past: Pixels) -> bool {
        (self.shows(at, past) - past).abs() <= self.hair
    }

    pub fn drawn(&self, past: Pixels) -> Drawn {
        Drawn {
            out: self.out(past),
            beside: self.beside(),
            tight: self.spare() + self.hair < self.wide() * BESIDE,
        }
    }

    /// Which tabs are out of sight to the left, and which to the right, scrolled so far: never the one that
    /// shows, however little room there is.
    fn out(&self, past: Pixels) -> [Range<usize>; 2] {
        let covered = (self.wide() * COVERED).min(self.spare()).max(px(0.));
        let (left, right) = (self.view[0] + covered, self.view[1] - covered);
        // So much of one is to be seen between what covers the ends.
        let enough = self.wide().min(right - left) / 2.;
        let count = self.tabs.len();
        let is_before = |tab: &&[Pixels; 2]| tab[1] - past - left < enough;
        let is_after = |tab: &&[Pixels; 2]| right - (tab[0] - past) < enough;
        // No more than a part of one shows: what counts the others would lie over all of it.
        if self.view[1] - self.view[0] < self.wide() / 2. {
            return [0..0, count..count];
        }
        let before = match past > self.hair {
            true => self.tabs.iter().take_while(is_before).count(),
            false => 0,
        };
        let rest = self.tabs[before..].iter().rev();
        let after = match past < self.most() - self.hair {
            true => rest.take_while(is_after).count(),
            false => 0,
        };
        [0..before, count - after..count]
    }

    /// Where `held` stands as the pointer that holds it is at `x`: at the place of the last one whose middle that
    /// passed. So two do not change back and forth.
    pub fn passes(&self, held: usize, x: Pixels, past: Pixels) -> Option<usize> {
        let x = x.clamp(self.view[0], self.view[1]) + past;
        let middle = |at: usize| (self.tabs[at][0] + self.tabs[at][1]) / 2.;
        let after = (held + 1..self.tabs.len()).rfind(|at| x > middle(*at));
        after.or_else(|| (0..held).find(|at| x < middle(*at)))
    }

    /// Which way, and how much of its full speed, a tab that is held at `x` has the strip go: to the left
    /// below nothing. It goes the faster the nearer that is to an end, and only the way of the nearer one.
    pub fn pull(&self, x: Pixels, past: Pixels) -> f32 {
        let [from, to] = self.view.map(Pixels::as_f32);
        let near = (self.wide() * PULLS).as_f32().min((to - from) / 2.).max(1.);
        let x = x.as_f32();
        let (left, right) = ((from + near - x) / near, (x - to + near) / near);
        match left > right {
            true if past > self.hair => -left.clamp(0., 1.),
            false if past < self.most() - self.hair => right.clamp(0., 1.),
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
        let wide = |wide: f32| Bounds::new(point(px(50.), px(7.)), size(px(wide), px(30.)));
        Strip::new(
            wide(view),
            wide(102. * count as f32 - 2.),
            count,
            px(0.),
            1.,
        )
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
        for view in [160., 120., 100., 70., 40., 20.] {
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
                // Nor is it counted among those that do not.
                let out = strip.out(past);
                assert!(out.iter().all(|out| !out.contains(&at)), "{at}: {out:?}");
            }
            assert!(strip.drawn(px(0.)).tight);
        }
        assert!(!strip(10, 223.).drawn(px(0.)).tight);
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
        assert_eq!(passes(4, 300., 0.), Some(2));
        assert_eq!(passes(2, 306., 0.), None);
        assert_eq!(passes(1, 306., 102.), Some(3));
        // One that goes several at once stands where the last of those did, also with the pointer between two or
        // short of the middle of the next.
        assert_eq!(passes(0, 306., 0.), Some(2));
        assert_eq!(passes(0, 355., 0.), Some(2));
        assert_eq!(passes(0, 400., 0.), Some(2));
        assert_eq!(passes(4, 306., 0.), Some(3));
        assert_eq!(passes(1, 300., 102.), Some(2));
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

    /// One place under the pointer closes one after another, at the end of the strip as well.
    #[test]
    fn the_next_lies_where_one_closed() {
        let (mut past, mut count) = (strip(10, 500.).most(), 10);
        let left = |at: usize, past: Pixels| px(102. * at as f32) - past;
        let there = left(7, past);
        // Those that follow, and once the last closed the one before.
        for next in [7, 7, 6] {
            let of = strip(count, 500.);
            past = of.closes(7, past);
            count -= 1;
            let after = of.follows(count, of.wide(), past);
            let long = px(102. * count as f32 - 2.) + after;
            assert!(past <= long - px(500.), "{count} left it no room");
            assert_eq!(left(next, past), there);
        }
        // Where there is room for all of them nothing has to follow, nor do fewer keep that.
        for count in 1..=4 {
            assert_eq!(strip(4, 406.).follows(count, px(100.), px(0.)), px(0.));
        }
    }

    /// Or it would go back and forth under one that is held still.
    #[test]
    fn one_place_pulls_the_strip_one_way() {
        for view in [500., 200., 70., 40., 10.] {
            let strip = strip(10, view);
            for x in 0..60 {
                let x = px(40. + x as f32 * 10.);
                let past = (0..=100).map(|share| strip.most() * (share as f32 / 100.));
                let ways: Vec<f32> = past.map(|past| strip.pull(x, past)).collect();
                let (goes, back) = (
                    ways.iter().any(|way| *way > 0.),
                    ways.iter().any(|way| *way < 0.),
                );
                assert!(!(goes && back), "{x} of {view}");
            }
        }
    }

    /// What scrolls ends with whole pixels of the display, which may be up to one short of where the tabs do.
    #[test]
    fn the_last_tab_is_not_counted_for_a_pixel() {
        for scale in [0.5, 1., 1.25, 1.5, 2.25] {
            let of = strip(10, 500.);
            let own = Strip {
                hair: px(HAIR / scale),
                ..of
            };
            let pixel = px(1. / scale);
            let ends = own.most() - pixel;
            assert_eq!(own.out(ends)[1], 10..10, "{scale}");
            assert_eq!(own.out(pixel)[0], 0..0, "{scale}");
            assert!(own.is_shown(9, ends) && own.is_shown(0, pixel));
            assert_eq!(own.pull(px(540.), ends), 0.);
            assert_eq!(own.pull(px(60.), pixel), 0.);
        }
    }
}
