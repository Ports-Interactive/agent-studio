//! Whose a turn of the wheel over a page is: the page's while it can scroll that way or keeps the
//! wheel for itself, as a map that zooms does, and otherwise the chat's that holds it, as a browser
//! has it between a page and its frame. The page tells ahead of time what it could do with a turn
//! (native/web/src/inside.js), so that the chat goes on without waiting for it.
use crate::wheel::Taker;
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
    use crate::wheel::forget_movement;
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
