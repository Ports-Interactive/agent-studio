//! What moves the strip of tabs beside the wheel. The one that shows comes into sight as it does, and
//! stays there as the window gets narrower and others open and close, but not for whoever scrolled it
//! away. One that is held changes places with those it passes, and has the strip go on at its ends.
use super::{
    TopTabs,
    strip::{Drawn, Strip},
};
use crate::{
    model::{HasModel, Place},
    ui::Mover,
};
use gpui_kit::{
    App, Bounds, Context, IntoElement, MouseButton, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, Styled as _, Window, canvas, px,
};
use std::time::{Duration, Instant};

/// So far from where it was taken a tab is dragged, and no longer pressed.
const DRAGS: Pixels = px(5.);
/// How far the strip goes in a second under a tab that is held at its very end, and the longest a frame
/// of that counts for.
const SPEED: f32 = 700.;
const LONGEST: Duration = Duration::from_millis(50);

/// A tab that is held.
pub struct Held {
    pub id: u64,
    /// Where that began, and where the pointer is.
    from: Pixels,
    at: Pixels,
    pub moved: bool,
}

impl Held {
    fn new(id: u64, at: Pixels) -> Self {
        Self {
            id,
            from: at,
            at,
            moved: false,
        }
    }
}

/// How the others stay once the pointer closed one, until it leaves them: the next has its × there then.
#[derive(Clone, Copy)]
pub struct Stays {
    /// How wide each is.
    pub wide: Pixels,
    /// How far the strip is scrolled, though there may be too few for that.
    pub past: Pixels,
    /// How many there are: with more, or fewer, nobody waits any longer.
    pub count: usize,
}

/// The tabs as they were laid out last.
#[derive(Default)]
pub struct Laid {
    pub strip: Strip,
    /// Their ids, in their order.
    pub ids: Vec<u64>,
    /// Which of them showed, and what in it, unless that one is to come into sight again.
    at: usize,
    shows: Option<(u64, Place)>,
    drawn: Drawn,
    /// The bar they stand in.
    pub bar: Bounds<Pixels>,
}

impl Laid {
    /// How that has `count` tabs drawn. As many lie as these did, whichever they are; of others nobody knows
    /// yet which are out of sight.
    pub fn draws(&self, count: usize) -> Drawn {
        let drawn = self.drawn.clone();
        match self.ids.len() == count {
            true => drawn,
            false => Drawn {
                out: [0..0, count..count],
                ..drawn
            },
        }
    }
}

/// How the strip comes to where the tab that shows can be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Comes {
    AtOnce(Pixels),
    Gliding(Pixels),
}

/// How it does from how the tabs were laid out `before` to how they are `now`, on its way to be scrolled as far as
/// `aims`.
fn comes(before: &Laid, now: &Laid, aims: Pixels) -> Option<Comes> {
    if now.strip.is_shown(now.at, aims) {
        return None;
    }
    let to = now.strip.shows(now.at, aims);
    // None of these was there: the window opens, or opens the tabs of the last time.
    if !before.ids.iter().any(|id| now.ids.contains(id)) {
        return Some(Comes::AtOnce(to));
    }
    if before.shows != now.shows {
        return Some(Comes::Gliding(to));
    }
    let was_shown = before.strip.is_shown(before.at, aims);
    (was_shown && before.strip != now.strip).then_some(Comes::AtOnce(to))
}

impl TopTabs {
    /// How far the strip is scrolled.
    fn past(&self) -> Pixels {
        -self.scroll.offset().x
    }

    /// The others stay as they lay before the pointer closed the tab `id`, in which the chat may be back that its
    /// page stood before.
    pub(super) fn stay(&mut self, id: u64, cx: &App) {
        let tabs = cx.model().nav.read(cx).tabs();
        let is_gone = tabs.iter().all(|tab| tab.id != id);
        let laid = self.laid.borrow();
        if let Some(at) = laid.ids.iter().position(|own| *own == id) {
            self.stays = Some(Stays {
                wide: laid.strip.wide(),
                past: match is_gone {
                    true => laid.strip.closes(at, self.past()),
                    false => self.past(),
                },
                count: tabs.len(),
            });
        }
    }

    /// The tab `id` is held from `at` on, and lies still under that whatever the wheel began.
    pub(super) fn holds(&mut self, id: u64, at: Pixels, cx: &mut Context<Self>) {
        self.held = Some(Held::new(id, at));
        self.stops(cx);
    }

    pub(super) fn stops(&mut self, cx: &mut Context<Self>) {
        if let Some(mover) = &self.mover {
            mover.stands(self.past(), cx);
        }
    }

    /// Has the tab that is gone to come into sight, though it may be the one that shows.
    pub(super) fn seeks(&mut self, cx: &mut Context<Self>) {
        self.laid.borrow_mut().shows = None;
        cx.notify();
    }

    /// What there is to do once the row of the tabs `ids`, of which `now` shows, was laid out, and before it is
    /// placed. What lies over them was `drawn` as they lay before: where that is another now, it is drawn again
    /// before it shows.
    pub(super) fn arranges(
        &self,
        ids: Vec<u64>,
        now: u64,
        (after, drawn): (Pixels, Drawn),
        mover: Mover,
        cx: &App,
    ) -> impl Fn(Bounds<Pixels>, &[Bounds<Pixels>], &mut Window, &mut App) + use<> {
        let at = ids.iter().position(|id| *id == now).unwrap_or_default();
        let place = cx.model().nav.read(cx).place().clone();
        let laid = self.laid.clone();
        move |view, row, window, cx| {
            let [row] = row else { return };
            let mut laid = laid.borrow_mut();
            let mut own = Laid {
                strip: Strip::new(view, *row, ids.len(), after, window.scale_factor()),
                ids: ids.clone(),
                at,
                shows: Some((now, place.clone())),
                bar: laid.bar,
                ..Laid::default()
            };
            match comes(&laid, &own, mover.aims(cx)) {
                Some(Comes::AtOnce(to)) => mover.stands(to, cx),
                Some(Comes::Gliding(to)) => {
                    let mover = mover.clone();
                    window.defer(cx, move |window, cx| mover.glides(to, window, cx));
                }
                None => {}
            }
            let past = mover.past().clamp(px(0.), own.strip.most());
            own.drawn = own.strip.drawn(past);
            if own.drawn != drawn {
                let view = window.current_view();
                window.defer(cx, move |_, cx| cx.notify(view));
            }
            *laid = own;
        }
    }

    /// Hears what the pointer does, and always: a press, where it goes from there and the release may all come
    /// before the next frame.
    pub(super) fn follows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let tabs = own.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        let _ = tabs.update(cx, |tabs, cx| tabs.hears(event, window, cx));
                    }
                });
                let tabs = own.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = tabs.update(cx, |tabs, cx| tabs.leaves(None, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = own.update(cx, |tabs, cx| tabs.drags(event.position.x, window, cx));
                        // The press that comes of it is heard first.
                        let tabs = own.clone();
                        window.defer(cx, move |_, cx| {
                            let _ = tabs.update(cx, |tabs, cx| tabs.lets_go(cx));
                        });
                    }
                });
            },
        )
        .absolute()
    }

    fn hears(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.leaves(Some(event.position), cx);
        match event.pressed_button {
            Some(MouseButton::Left) => self.drags(event.position.x, window, cx),
            // It was let go of where nobody told of it.
            _ => self.lets_go(cx),
        }
    }

    fn lets_go(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some_and(|held| held.moved) {
            cx.notify();
        }
    }

    /// The pointer is at `at`, or out of the window: past the bar the tabs that waited for it take all the
    /// room there is.
    fn leaves(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if self.stays.is_none() {
            return;
        }
        let bar = self.laid.borrow().bar;
        if at.is_none_or(|at| !bar.contains(&at)) {
            self.stays = None;
            cx.notify();
        }
    }

    /// The pointer is at `at` with a tab held.
    fn drags(&mut self, at: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = &mut self.held else {
            return;
        };
        if !held.moved && (at - held.from).abs() < DRAGS {
            return;
        }
        (held.at, held.moved) = (at, true);
        self.passes(cx);
        self.pulls(window, cx);
        cx.notify();
    }

    /// Has the tab that is held stand where the one under the pointer does. As many lie as they did, whichever
    /// of them stands where: several may be passed before that is laid out again.
    fn passes(&self, cx: &mut Context<Self>) {
        let Some(held) = &self.held else {
            return;
        };
        let nav = cx.model().nav.clone();
        let to = {
            let (laid, tabs) = (self.laid.borrow(), nav.read(cx).tabs());
            let own = tabs.iter().position(|tab| tab.id == held.id);
            let own = own.filter(|_| tabs.len() == laid.ids.len());
            let to = own.and_then(|own| laid.strip.passes(own, held.at, self.past()));
            to.map(|to| tabs[to].id)
        };
        if let Some(to) = to {
            let id = held.id;
            nav.update(cx, |nav, cx| nav.move_tab(id, to, cx));
        }
    }

    /// Has the strip go on with the next frame, as long as the tab that is held is at an end with more
    /// beyond it.
    fn pulls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let past = self.past();
        let Some(held) = self.held.as_ref().filter(|held| held.moved) else {
            return;
        };
        let is_pulled = self.laid.borrow().strip.pull(held.at, past) != 0.;
        let mut tabs = cx.model().nav.read(cx).tabs().iter();
        let is_there = tabs.any(|tab| tab.id == held.id);
        if !is_pulled || !is_there || std::mem::replace(&mut self.pulls, true) {
            return;
        }
        let (own, last) = (cx.weak_entity(), cx.background_executor().now());
        window.on_next_frame(move |window, cx| {
            let _ = own.update(cx, |tabs, cx| tabs.pulled(last, window, cx));
        });
    }

    fn pulled(&mut self, last: Instant, window: &mut Window, cx: &mut Context<Self>) {
        let (past, now) = (self.past(), cx.background_executor().now());
        self.pulls = false;
        let Some(held) = self.held.as_ref().filter(|held| held.moved) else {
            return;
        };
        let (by, most) = {
            let strip = &self.laid.borrow().strip;
            let passed = now.saturating_duration_since(last).min(LONGEST);
            let by = strip.pull(held.at, past) * SPEED * passed.as_secs_f32();
            (px(by), strip.most())
        };
        if let Some(mover) = self.mover.as_ref().filter(|_| by != px(0.)) {
            mover.stands((past + by).clamp(px(0.), most), cx);
            self.passes(cx);
            cx.notify();
        }
        self.pulls(window, cx);
    }
}
