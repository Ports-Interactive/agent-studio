//! Moving a screen or a group into a group by hand (src/lib/screen-drag.ts). A press that moves a few
//! pixels lifts it: it follows the pointer over the tree, the place it would land in shows, and there it
//! goes once let go. Elsewhere it goes back.
use super::{Tree, scrolled, scroller};
use crate::{
    look::{Curve, HasLook},
    motion::eased,
    screens::{
        groups::{group_of, is_inside, parent_of},
        shelves::{Shelves, Shown},
    },
};
use gpui_kit::{
    App, Bounds, Context, MouseDownEvent, Pixels, Point, SharedString, Window, point, px,
};
use std::time::{Duration, Instant};

/// How far the pointer moves before a press becomes a drag.
const THRESHOLD: f64 = 5.;
/// The band at each end of the list that scrolls it while something is dragged there, and the fastest
/// it scrolls, in pixels a second, so every display scrolls as fast however often it draws.
const EDGE: f32 = 40.;
const SPEED: f32 = 900.;

/// What can be moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Screen(SharedString),
    Group(SharedString),
}

impl Item {
    /// What it is called among the things of the tree.
    pub fn key(&self) -> SharedString {
        match self {
            Self::Screen(id) => format!("screen:{id}").into(),
            Self::Group(id) => format!("group:{id}").into(),
        }
    }
}

/// A place something can be let go over, as it was last drawn: a group, or the top of a computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub computer: SharedString,
    pub group: Option<SharedString>,
    pub bounds: Bounds<Pixels>,
}

/// The innermost of `zones`, which hold one another in the order they were drawn, at `at`, past those
/// that are `carried`.
pub fn zone_at(
    zones: &[Zone],
    at: Point<Pixels>,
    carried: impl Fn(&SharedString) -> bool,
) -> Option<&Zone> {
    let mut zones = zones.iter().rev();
    zones.find(|zone| zone.bounds.contains(&at) && !zone.group.as_ref().is_some_and(&carried))
}

/// The pointer went down on what moves an item of `computer`.
#[derive(Clone, Debug)]
pub struct Press {
    pub item: Item,
    pub computer: SharedString,
    pub at: Point<Pixels>,
    /// How far the list was scrolled.
    pub scrolled: Pixels,
}

impl Press {
    /// Whether the pointer, now at `to`, went far enough to lift the item.
    pub fn lifts(&self, to: Point<Pixels>) -> bool {
        (to - self.at).magnitude() >= THRESHOLD
    }
}

pub struct Drag {
    pub press: Press,
    pub pointer: Point<Pixels>,
    /// Where it would land: a group, or the top of its computer.
    pub over: Option<Option<SharedString>>,
    /// When the list last scrolled for it.
    last: Option<Instant>,
}

impl Drag {
    pub fn new(press: Press, pointer: Point<Pixels>) -> Self {
        Self {
            press,
            pointer,
            over: None,
            last: None,
        }
    }

    /// How far it is from its place, the list being scrolled by `scrolled` now.
    pub fn offset(&self, scrolled: Pixels) -> Point<Pixels> {
        self.pointer - self.press.at + point(px(0.), scrolled - self.press.scrolled)
    }

    /// How far down the list goes on by now, the pointer being near an edge of `view`: faster the
    /// nearer, and not at all away from both.
    pub fn scrolls(&mut self, view: Bounds<Pixels>, now: Instant) -> Pixels {
        let last = self.last.replace(now).unwrap_or(now);
        let passed = now.saturating_duration_since(last).as_secs_f32().min(0.05);
        let y = self.pointer.y;
        let near = |past: Pixels| (past.as_f32() / EDGE).min(1.) * SPEED * passed;
        let (above, below) = (view.top() + px(EDGE) - y, y - (view.bottom() - px(EDGE)));
        px(match () {
            () if above > px(0.) => -near(above),
            () if below > px(0.) => near(below),
            () => 0.,
        })
    }
}

/// Something that was let go of where nothing takes it, on its way back.
#[derive(Clone, Debug, PartialEq)]
pub struct Returning {
    pub item: Item,
    from: Point<Pixels>,
    began: Instant,
}

impl Returning {
    pub fn new(item: Item, from: Point<Pixels>, now: Instant) -> Self {
        Self {
            item,
            from,
            began: now,
        }
    }

    /// How far it still is from its place, or none once it is there.
    pub fn offset(&self, now: Instant, within: Duration, curve: Curve) -> Option<Point<Pixels>> {
        let passed = now.saturating_duration_since(self.began);
        if passed >= within {
            return None;
        }
        let share = eased(curve, passed.as_secs_f32() / within.as_secs_f32());
        Some(self.from.map(|length| length * (1. - share)))
    }
}

impl Tree {
    /// The pointer went down on what moves `item`.
    pub(super) fn pressed(&mut self, item: Item, shown: &Shown, event: &MouseDownEvent, cx: &App) {
        self.dragged = false;
        let held = event.modifiers;
        let plain = !(held.control || held.platform || held.shift || held.alt);
        if plain && shown.is_usable() && self.drag.is_none() {
            self.press = Some(Press {
                item,
                computer: shown.section.computer.id.clone(),
                at: event.position,
                scrolled: scrolled(cx),
            });
        }
    }

    /// The pointer moved while something is pressed or dragged.
    pub(super) fn pointer(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(press) = self.press.take_if(|press| press.lifts(to)) {
            self.dragged = true;
            self.drag = Some(Drag::new(press, to));
            let tree = cx.weak_entity();
            self.escapes = Some(cx.intercept_keystrokes(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    let _ = tree.update(cx, |tree, cx| tree.let_go(false, cx));
                    cx.stop_propagation();
                }
            }));
        }
        if let Some(drag) = &mut self.drag {
            drag.pointer = to;
            cx.notify();
        }
    }

    /// Whether `zone` takes `item`: another group than the one it is in, of its own environment and
    /// not inside it.
    fn accepts(item: &Item, zone: &Zone, shelves: &Shelves) -> bool {
        let groups = shelves.groups();
        let into = zone.group.as_ref();
        let named = |id: &SharedString| groups.iter().find(|group| group.id == *id);
        // The top of a computer holds the screens of each of its environments.
        let holds = |environment: &str| match into {
            Some(into) => named(into).is_some_and(|into| into.environment_id == environment),
            None => true,
        };
        match item {
            Item::Screen(id) => shelves.listed(id).is_some_and(|screen| {
                holds(&screen.environment_id) && group_of(&groups, screen).as_ref() != into
            }),
            Item::Group(id) => named(id).is_some_and(|group| {
                holds(&group.environment_id)
                    && into.is_none_or(|into| !is_inside(&groups, into, id))
                    && parent_of(&groups, group).as_ref() != into
            }),
        }
    }

    /// Lets go of what is dragged: it lands where it shows it would, or goes back.
    pub fn let_go(&mut self, lands: bool, cx: &mut Context<Self>) {
        (self.press, self.escapes) = (None, None);
        let Some(drag) = self.drag.take() else { return };
        // The click that ends it comes with this same event.
        let tree = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = tree.update(cx, |tree, _| tree.dragged = false);
        });
        let (item, computer) = (drag.press.item.clone(), drag.press.computer.clone());
        match drag.over.clone().filter(|_| lands) {
            Some(into) => self.move_into(&computer, &item, into, false, cx),
            None => {
                let now = cx.background_executor().now();
                let from = drag.offset(scrolled(cx));
                self.returning = Some(Returning::new(item, from, now));
            }
        }
        cx.notify();
    }

    /// Moves a drag on by a frame: the list scrolls near its ends, and the place beneath the pointer
    /// is found anew.
    pub(super) fn drag_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let look = cx.look();
        if let Some(returning) = &self.returning {
            let within = match cx.reduce_motion() {
                true => Default::default(),
                false => look.duration_fast,
            };
            match returning.offset(now, within, look.ease_out) {
                Some(_) => window.request_animation_frame(),
                None => self.returning = None,
            }
        }
        let Some(drag) = &mut self.drag else { return };
        if let Some(scroll) = scroller(cx) {
            let by = drag.scrolls(scroll.bounds(), now);
            let offset = scroll.offset();
            let most = scroll.max_offset().y;
            let to = (offset.y - by).clamp(-most, px(0.));
            scroll.set_offset(point(offset.x, to));
        }
        let laid = self.laid.borrow();
        let shelves = Shelves::of(cx);
        let shelves = shelves.read(cx);
        let groups = shelves.groups();
        // A group lies over the others with all it holds, and is no place for itself.
        let carried = |group: &SharedString| match &drag.press.item {
            Item::Group(id) => is_inside(&groups, group, id),
            Item::Screen(_) => false,
        };
        let zone = zone_at(&laid.zones, drag.pointer, carried);
        let zone = zone.filter(|zone| zone.computer == drag.press.computer);
        let taken = zone.filter(|zone| Self::accepts(&drag.press.item, zone, shelves));
        drag.over = taken.map(|zone| zone.group.clone());
        window.request_animation_frame();
    }

    /// How far from its place what is dragged, or goes back, is now.
    pub(super) fn moved(&self, item: &Item, cx: &App) -> Option<Point<Pixels>> {
        if let Some(drag) = self.drag.as_ref().filter(|drag| drag.press.item == *item) {
            return Some(drag.offset(scrolled(cx)));
        }
        let returning = self.returning.as_ref().filter(|own| own.item == *item)?;
        let look = cx.look();
        let now = cx.background_executor().now();
        returning.offset(now, look.duration_fast, look.ease_out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    fn press() -> Press {
        Press {
            item: Item::Screen("a".into()),
            computer: "pc".into(),
            at: point(px(50.), px(100.)),
            scrolled: px(20.),
        }
    }

    #[test]
    fn a_press_lifts_once_it_moved_a_few_pixels() {
        let press = press();
        assert!(!press.lifts(point(px(53.), px(103.))));
        assert!(press.lifts(point(px(54.), px(104.))));
        assert!(press.lifts(point(px(45.), px(100.))));
    }

    #[test]
    fn it_follows_the_pointer_and_the_list_that_scrolls_beneath() {
        let drag = Drag::new(press(), point(px(60.), px(130.)));
        assert_eq!(drag.offset(px(20.)), point(px(10.), px(30.)));
        assert_eq!(drag.offset(px(65.)), point(px(10.), px(75.)));
    }

    #[test]
    fn the_list_scrolls_while_something_is_held_near_its_ends() {
        let view = Bounds::new(point(px(0.), px(100.)), size(px(200.), px(400.)));
        let now = Instant::now();
        let at = |frame: u64| now + Duration::from_millis(frame * 10);
        let mut drag = Drag::new(press(), point(px(50.), px(100.)));
        assert_eq!(drag.scrolls(view, at(0)), px(0.));
        // As fast as it goes at the edge itself, and past it.
        assert!((drag.scrolls(view, at(1)) + px(9.)).abs() < px(0.01));
        drag.pointer.y = px(40.);
        assert!((drag.scrolls(view, at(2)) + px(9.)).abs() < px(0.01));
        drag.pointer.y = px(480.);
        assert!((drag.scrolls(view, at(3)) - px(4.5)).abs() < px(0.01));
        drag.pointer.y = px(300.);
        assert_eq!(drag.scrolls(view, at(4)), px(0.));
    }

    #[test]
    fn it_lands_in_the_innermost_place_under_the_pointer() {
        let zone = |group: Option<&'static str>, top: f32, height: f32| Zone {
            computer: "pc".into(),
            group: group.map(Into::into),
            bounds: Bounds::new(point(px(0.), px(top)), size(px(200.), px(height))),
        };
        let zones = [
            zone(None, 0., 300.),
            zone(Some("a"), 30., 100.),
            zone(Some("b"), 60., 40.),
        ];
        let past = |y: f32, carried: &str| {
            let at = point(px(20.), px(y));
            let zone = zone_at(&zones, at, |group| group == carried);
            zone.map(|zone| zone.group.clone())
        };
        assert_eq!(past(10., ""), Some(None));
        assert_eq!(past(40., ""), Some(Some("a".into())));
        assert_eq!(past(70., ""), Some(Some("b".into())));
        assert_eq!(past(70., "b"), Some(Some("a".into())));
        assert_eq!(past(400., ""), None);
    }

    #[test]
    fn what_nothing_takes_goes_back() {
        let now = Instant::now();
        let took = Duration::from_millis(100);
        let line = [0., 0., 1., 1.];
        let returning = Returning::new(Item::Group("g".into()), point(px(10.), px(-40.)), now);
        let at = |ms: u64| returning.offset(now + Duration::from_millis(ms), took, line);
        assert_eq!(at(0), Some(point(px(10.), px(-40.))));
        let half = at(50).unwrap();
        assert!((half.x - px(5.)).abs() < px(0.1) && (half.y + px(20.)).abs() < px(0.1));
        assert_eq!(at(100), None);
    }
}
