//! Whose a turn of the wheel over a page is: the page's while it can scroll that way or keeps the
//! wheel for itself, as a map that zooms does, and otherwise the chat's that holds it, as a browser
//! has it between a page and its frame. The page tells ahead of time what it could do with a turn
//! (native/web/src/inside.js), so that the chat goes on without waiting for it.
use crate::wheel::Taker;
#[cfg(any(target_os = "macos", test))]
use crate::wheel::forget_movement;
use gpui_kit::{Pixels, Point};
use serde::Deserialize;
use std::{cell::Cell, time::Instant};

/// What a turn of the wheel would do where the pointer is.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Reach {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// Something there hears the wheel and may keep it.
    pub keeps: bool,
}

/// Which way a turn goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Up,
    Down,
    Left,
    Right,
}

/// The stroke of two fingers over a touchpad that goes on, or did last, with what follows by itself once they left:
/// all of it is the page's it began over, or that of whatever has it otherwise. A Mac gives each part of one to what is
/// under the pointer by then, and what follows to what was there as the fingers left, whoever had the rest.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, PartialEq)]
pub enum Stroke<P, E> {
    /// That of what holds the page it began over, or of whatever it began over beside all pages.
    NoPages,
    /// It began over that page and went nowhere yet, so that it is nobody's: how it began one hears once it is theirs.
    Lies(P, E),
    Page(P),
}

#[cfg(any(target_os = "macos", test))]
impl<P: PartialEq, E> Stroke<P, E> {
    /// A part of it came over `page`, which it `begins` with or which follows, and which goes a `turn` or nowhere.
    /// `takes` says whether the page takes one that begins with a turn. Answers what to hand on now, and whether to the
    /// page or to what holds that.
    pub fn comes(
        &mut self,
        page: P,
        begins: bool,
        event: E,
        turn: Option<Turn>,
        takes: impl FnOnce(Turn) -> bool,
    ) -> (bool, Vec<E>) {
        let began = match std::mem::replace(self, Self::NoPages) {
            _ if begins => None,
            Self::Lies(own, began) if own == page => Some(began),
            _ => return (false, vec![event]),
        };
        let Some(turn) = turn else {
            *self = Self::Lies(page, began.unwrap_or(event));
            return (false, Vec::new());
        };
        let is_page = takes(turn);
        if is_page {
            *self = Self::Page(page);
        }
        (is_page, began.into_iter().chain([event]).collect())
    }
}

#[derive(Default)]
pub struct Wheel {
    reach: Cell<Reach>,
    taker: Taker,
}

impl Wheel {
    /// The page told what a turn would do now.
    pub fn told(&self, reach: Reach) {
        self.reach.set(reach);
    }

    /// Whether the page takes the movement of two fingers over a touchpad that begins at `now` with a turn: all
    /// of it is its own then, what goes on by itself after the fingers left among it. Unlike the turns of a
    /// wheel it is never the rest of the movement before, however soon it comes after that.
    #[cfg(any(target_os = "macos", test))]
    pub fn takes_stroke(&self, turn: Turn, at: Point<Pixels>, now: Instant) -> bool {
        forget_movement();
        self.takes(turn, false, at, now)
    }

    /// Whether the page takes a turn at `now`, with the pointer at `at` in the window. One with Ctrl
    /// held zooms what is under it.
    pub fn takes(&self, turn: Turn, zooms: bool, at: Point<Pixels>, now: Instant) -> bool {
        zooms
            || self.taker.takes(at, now, || {
                let reach = self.reach.get();
                let scrolls = match turn {
                    Turn::Up => reach.up,
                    Turn::Down => reach.down,
                    Turn::Left => reach.left,
                    Turn::Right => reach.right,
                };
                scrolls || reach.keeps
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, px};
    use std::time::Duration;

    const DOWN: Reach = Reach {
        up: false,
        down: true,
        left: false,
        right: false,
        keeps: false,
    };

    fn takes(wheel: &Wheel, turn: Turn, now: Instant) -> bool {
        wheel.takes(turn, false, point(px(9.), px(9.)), now)
    }

    #[test]
    fn a_turn_the_page_cannot_scroll_with_is_the_chats() {
        forget_movement();
        let (wheel, now) = (Wheel::default(), Instant::now());
        // A page that has said nothing yet does not hold the chat up.
        assert!(!takes(&wheel, Turn::Down, now));
        wheel.told(DOWN);
        assert!(!takes(&wheel, Turn::Up, now));
        assert!(takes(&wheel, Turn::Down, now));
        // What it began in, it goes on with, and the chat has the next movement.
        wheel.told(Reach::default());
        let at = |ms| now + Duration::from_millis(ms);
        assert!(takes(&wheel, Turn::Down, at(400)));
        assert!(!takes(&wheel, Turn::Down, at(1000)));
    }

    #[test]
    fn a_stroke_is_no_part_of_the_one_before() {
        forget_movement();
        let (wheel, now) = (Wheel::default(), Instant::now());
        let (at, soon) = (point(px(9.), px(9.)), Duration::from_millis(40));
        wheel.told(DOWN);
        assert!(wheel.takes_stroke(Turn::Down, at, now));
        // At its end the page leaves the next one, which the wheel's turns would wait half a second for.
        wheel.told(Reach::default());
        assert!(wheel.takes(Turn::Down, false, at, now + soon));
        assert!(!wheel.takes_stroke(Turn::Down, at, now + soon));
        assert!(!wheel.takes(Turn::Down, false, at, now + soon));
    }

    /// What comes of a part over the page `page`: the first of a stroke for a large letter, one that goes somewhere for
    /// any but b and n.
    fn comes(stroke: &mut Stroke<u8, char>, page: u8, part: char, takes: bool) -> (bool, String) {
        let turn = !['b', 'n'].contains(&part.to_ascii_lowercase());
        let turn = turn.then_some(Turn::Down);
        let (is_page, parts) = stroke.comes(page, part.is_uppercase(), part, turn, |_| takes);
        (is_page, parts.into_iter().collect())
    }

    #[test]
    fn a_stroke_is_whose_it_begins_as() {
        // One goes somewhere as it begins.
        let mut stroke = Stroke::NoPages;
        assert_eq!(comes(&mut stroke, 1, 'G', true), (true, "G".into()));
        assert_eq!(stroke, Stroke::Page(1));
        assert_eq!(comes(&mut stroke, 1, 'G', false), (false, "G".into()));
        assert_eq!(stroke, Stroke::NoPages);
        // Another lies there first, and whoever it is hears of its beginning too.
        for (takes, then) in [(true, Stroke::Page(1)), (false, Stroke::NoPages)] {
            assert_eq!(comes(&mut stroke, 1, 'B', takes), (false, "".into()));
            assert_eq!(comes(&mut stroke, 1, 'n', takes), (false, "".into()));
            assert_eq!(comes(&mut stroke, 1, 'g', takes), (takes, "Bg".into()));
            assert_eq!(stroke, then);
        }
    }

    #[test]
    fn a_page_that_comes_under_a_stroke_has_none_of_it() {
        for mut stroke in [Stroke::NoPages, Stroke::Lies(1, 'B')] {
            assert_eq!(comes(&mut stroke, 2, 'g', true), (false, "g".into()));
            assert_eq!(stroke, Stroke::NoPages);
        }
        // It is that of what holds the first page from there on, as over that again.
        let mut stroke = Stroke::NoPages;
        comes(&mut stroke, 1, 'G', false);
        assert_eq!(comes(&mut stroke, 1, 'g', true), (false, "g".into()));
    }

    #[test]
    fn what_keeps_the_wheel_and_a_zoom_are_the_pages() {
        forget_movement();
        let (wheel, now) = (Wheel::default(), Instant::now());
        assert!(wheel.takes(Turn::Up, true, point(px(9.), px(9.)), now));
        wheel.told(Reach {
            keeps: true,
            ..Reach::default()
        });
        assert!(takes(&wheel, Turn::Left, now));
        assert!(takes(&wheel, Turn::Right, now));
    }
}
