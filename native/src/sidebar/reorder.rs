//! Moving the sidebar's chats, folders and computers by hand (src/lib/reorder.ts). A press that moves
//! a few pixels along the list lifts its item: it follows the pointer, the rest of the list makes
//! room where it would land, and it lands there once let go. Positions are the list's own, measured
//! once as it is lifted, so they hold while it scrolls.
use super::{lines::Item, order::Space};
use crate::motion::eased;
use gpui_kit::{Pixels, Point, SharedString};
use std::time::{Duration, Instant};

/// How far the pointer moves along the list before a press becomes a drag.
const THRESHOLD: f32 = 5.;
/// The band at each end of the list that scrolls it while an item is dragged there, and the fastest
/// it scrolls, in pixels a second, so every display scrolls as fast however often it draws.
const EDGE: f32 = 40.;
const SPEED: f32 = 900.;

/// The pointer went down on what moves an item.
#[derive(Clone, Debug)]
pub struct Press {
    pub line: SharedString,
    at: Point<Pixels>,
}

impl Press {
    pub fn new(line: SharedString, at: Point<Pixels>) -> Self {
        Self { line, at }
    }

    /// Whether the pointer, now at `to`, went far enough along the list to lift the item. One that
    /// wanders sideways stays a press.
    pub fn lifts(&self, to: Point<Pixels>) -> bool {
        let down = (to.y - self.at.y).abs().as_f32();
        down >= THRESHOLD && down >= (to.x - self.at.x).abs().as_f32()
    }

    pub fn at(&self) -> Point<Pixels> {
        self.at
    }
}

/// How an item that was let go of settles.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Landing {
    from: f32,
    to: f32,
    began: Instant,
    /// It takes its new place, rather than going back to where it was.
    moves: bool,
}

pub struct Drag {
    pub space: Space,
    pub items: Vec<Item>,
    /// Where the lifted item stands in its list.
    pub index: usize,
    /// Where it would land.
    target: usize,
    offset: f32,
    /// Where in the list the pointer took it.
    start: f32,
    /// Where the pointer is now, in the window.
    pub pointer: Pixels,
    landing: Option<Landing>,
    /// Told apart from the drags before it, whose items may still have moved.
    pub serial: usize,
    /// It had the keyboard, which follows it to its new place.
    pub focused: bool,
    /// When the list last scrolled for it.
    scrolled: Option<Instant>,
}

/// What came of a drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// It is not over yet.
    Not,
    /// The item goes to this position of its list.
    At(usize),
    /// It is back where it was.
    Back,
}

impl Drag {
    /// Lifts the item at `index`, taken at `start` of the list: none where it has nowhere to go.
    pub fn lift(
        space: Space,
        items: Vec<Item>,
        index: usize,
        start: f32,
        pointer: Pixels,
        serial: usize,
    ) -> Option<Self> {
        (items.len() > 1 && index < items.len()).then_some(Self {
            space,
            items,
            index,
            target: index,
            offset: 0.,
            start,
            pointer,
            landing: None,
            serial,
            focused: false,
            scrolled: None,
        })
    }

    fn height(&self) -> f32 {
        let item = &self.items[self.index];
        item.bottom - item.top
    }

    /// The room the item takes in its list, the space to its neighbour included.
    fn step(&self) -> f32 {
        let (items, at) = (&self.items, self.index);
        let gap = match items.get(at + 1) {
            Some(next) => next.top - items[at].bottom,
            None => items[at].top - items[at - 1].bottom,
        };
        self.height() + gap.max(0.)
    }

    /// The pointer is at `y` of the list: the item follows it within its list, and takes the place of
    /// each item whose middle it passes.
    pub fn follow(&mut self, y: f32) {
        if self.landing.is_some() {
            return;
        }
        let (items, index) = (&self.items, self.index);
        let (own, height) = (&items[index], self.height());
        let lowest = items[0].top - own.top;
        let highest = items[items.len() - 1].bottom - height - own.top;
        self.offset = (y - self.start).clamp(lowest, highest.max(lowest));
        let (top, bottom) = (own.top + self.offset, own.top + self.offset + height);
        let middle = |item: &Item| (item.top + item.bottom) / 2.;
        let mut target = index;
        if self.offset > 0. {
            while target + 1 < items.len() && bottom > middle(&items[target + 1]) {
                target += 1;
            }
        } else if self.offset < 0. {
            while target > 0 && top < middle(&items[target - 1]) {
                target -= 1;
            }
        }
        self.target = target;
    }

    /// How far the item `at` slides to make room.
    pub fn shift(&self, at: usize) -> f32 {
        let (from, to) = (self.index, self.target);
        if to > from && at > from && at <= to {
            -self.step()
        } else if to < from && at >= to && at < from {
            self.step()
        } else {
            0.
        }
    }

    /// Where the item shows once it lands at its target, from where it was.
    fn slot(&self) -> f32 {
        let (items, own) = (&self.items, &self.items[self.index]);
        let there = &items[self.target];
        if self.target > self.index {
            there.bottom - self.height() - own.top
        } else {
            there.top - own.top
        }
    }

    /// Lets go of the item, which settles into its place, or back where it was.
    pub fn let_go(&mut self, moves: bool, now: Instant) {
        if self.landing.is_some() {
            return;
        }
        if !moves {
            self.target = self.index;
        }
        self.landing = Some(Landing {
            from: self.offset,
            to: self.slot(),
            began: now,
            moves,
        });
    }

    /// How far the item is from where it was, and what came of the drag, `within` being how long it
    /// takes to settle.
    pub fn place(
        &self,
        now: Instant,
        within: Duration,
        curve: crate::look::Curve,
    ) -> (f32, Settled) {
        let Some(landing) = &self.landing else {
            return (self.offset, Settled::Not);
        };
        let passed = now.saturating_duration_since(landing.began);
        if passed >= within || (landing.to - landing.from).abs() < 1. {
            let settled = if landing.moves && self.target != self.index {
                Settled::At(self.target)
            } else {
                Settled::Back
            };
            return (landing.to, settled);
        }
        let share = eased(curve, passed.as_secs_f32() / within.as_secs_f32());
        let offset = landing.from + (landing.to - landing.from) * share;
        (offset, Settled::Not)
    }

    /// How far the list scrolls now, with the pointer `above` its top edge and `below` its bottom one:
    /// faster the nearer, and none away from both.
    pub fn scrolls(&mut self, above: f32, below: f32, now: Instant) -> f32 {
        let last = self.scrolled.replace(now).unwrap_or(now);
        let passed = now.saturating_duration_since(last).as_secs_f32().min(0.05);
        if self.landing.is_some() {
            return 0.;
        }
        let speed = |distance: f32| (EDGE - distance.max(0.)) / EDGE * SPEED * passed;
        if above < EDGE {
            -speed(above)
        } else if below < EDGE {
            speed(below)
        } else {
            0.
        }
    }

    /// The item a line belongs to.
    pub fn item_of(&self, line: usize) -> Option<usize> {
        self.items
            .iter()
            .position(|item| item.lines.contains(&line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, px};

    /// Items 30 high and 1 apart, but for a tall one.
    fn drag(index: usize) -> Drag {
        let heights = [30., 30., 90., 30.];
        let mut top = 100.;
        let items = heights.iter().enumerate().map(|(at, height)| {
            let item = Item {
                id: at.to_string().into(),
                lines: at..at + 1,
                top,
                bottom: top + height,
            };
            top += height + 1.;
            item
        });
        let items = items.collect();
        Drag::lift(Space::Chats, items, index, 110., px(0.), 0).unwrap()
    }

    #[test]
    fn a_press_lifts_once_it_moved_along_the_list() {
        let press = Press::new("a".into(), point(px(50.), px(100.)));
        assert!(!press.lifts(point(px(50.), px(104.))));
        assert!(press.lifts(point(px(53.), px(105.))));
        assert!(press.lifts(point(px(50.), px(94.))));
        assert!(!press.lifts(point(px(70.), px(110.))));
    }

    #[test]
    fn it_takes_the_place_of_each_item_whose_middle_it_passes() {
        let mut first = drag(0);
        // Its bottom, at 130 as it stood, passes the middle of the next at 146.
        first.follow(110. + 15.);
        assert_eq!(first.shift(1), 0.);
        first.follow(110. + 17.);
        assert_eq!(first.shift(1), -31.);
        assert_eq!(first.shift(2), 0.);
        first.follow(110. + 1000.);
        assert_eq!([1, 2, 3].map(|at| first.shift(at)), [-31., -31., -31.]);
        // It never leaves its list.
        let now = Instant::now();
        let fast = Duration::from_millis(100);
        let line = [0., 0., 1., 1.];
        assert_eq!(first.place(now, fast, line).0, 183. - 30. + 0.);
        let mut last = drag(3);
        last.follow(110. - 1000.);
        assert_eq!([0, 1, 2].map(|at| last.shift(at)), [31., 31., 31.]);
    }

    #[test]
    fn it_lands_where_the_list_made_room() {
        let now = Instant::now();
        let fast = Duration::from_millis(100);
        let line = [0., 0., 1., 1.];
        let mut first = drag(0);
        first.follow(110. + 20.);
        first.let_go(true, now);
        let (offset, settled) = first.place(now, fast, line);
        assert_eq!((offset, settled), (20., Settled::Not));
        let (offset, settled) = first.place(now + fast, fast, line);
        assert_eq!((offset, settled), (31., Settled::At(1)));
        // Put back, it goes where it was, and the others with it.
        let mut back = drag(0);
        back.follow(110. + 20.);
        back.let_go(false, now);
        assert_eq!(back.shift(1), 0.);
        assert_eq!(back.place(now + fast, fast, line), (0., Settled::Back));
    }

    #[test]
    fn the_list_scrolls_near_its_ends() {
        let now = Instant::now();
        let later = now + Duration::from_millis(10);
        let mut held = drag(0);
        assert_eq!(held.scrolls(0., 400., now), 0.);
        assert!((held.scrolls(0., 400., later) + 9.).abs() < 0.01);
        assert!((held.scrolls(300., 20., later + Duration::from_millis(10)) - 4.5).abs() < 0.01);
        assert_eq!(held.scrolls(200., 200., later), 0.);
    }
}
