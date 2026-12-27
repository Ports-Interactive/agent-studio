//! What moves the strip of tabs beside the wheel. The one that shows comes into sight as it does, and
//! stays there as the window gets narrower and others open and close, but not for whoever scrolled it
//! away. One that is held changes places with those it passes, and has the strip go on at its ends.
use super::{TopTabs, strip::Strip};
use crate::{
    model::{HasModel, Place},
    ui::Mover,
};
use gpui_kit::{
    App, Bounds, Context, IntoElement, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Styled as _, Window, canvas, px,
};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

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
    /// The strip goes on under it with the next frame.
    pulls: bool,
}

impl Held {
    pub fn new(id: u64, at: Pixels) -> Self {
        Self {
            id,
            from: at,
            at,
            moved: false,
            pulls: false,
        }
    }
}

/// The tabs as they were laid out last.
#[derive(Default)]
pub struct Laid {
    pub strip: Strip,
    /// Their ids, in their order.
    pub ids: Vec<u64>,
    /// Which of them showed, and what in it.
    at: usize,
    shows: Option<(u64, Place)>,
    /// Those out of sight at either end.
    out: [Range<usize>; 2],
    /// The bar they stand in.
    pub bar: Bounds<Pixels>,
}

impl Laid {
    /// Those out of sight, where it was these that were laid out.
    pub fn out_of(&self, ids: &[u64]) -> [Range<usize>; 2] {
        match self.ids == ids {
            true => self.out.clone(),
            false => [0..0, ids.len()..ids.len()],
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

    /// What there is to do once the tabs `ids`, of which `now` shows, were laid out, and before they are
    /// placed. `drawn` are those that are drawn as out of sight: where others are, that is drawn again before
    /// it shows.
    pub(super) fn arranges(
        &self,
        ids: Vec<u64>,
        now: u64,
        drawn: [Range<usize>; 2],
        mover: Mover,
        cx: &App,
    ) -> impl Fn(Bounds<Pixels>, &[Bounds<Pixels>], &mut Window, &mut App) + use<> {
        let at = ids.iter().position(|id| *id == now).unwrap_or_default();
        let place = cx.model().nav.read(cx).place().clone();
        let laid = self.laid.clone();
        move |view, tabs, window, cx| {
            let mut laid = laid.borrow_mut();
            let mut own = Laid {
                strip: Strip::new(view, tabs),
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
            own.out = own.strip.out(past);
            if own.out != drawn {
                let view = window.current_view();
                window.defer(cx, move |_, cx| cx.notify(view));
            }
            *laid = own;
        }
    }

    /// Hears where the pointer goes while a tab is held, and as it leaves those that wait for that.
    pub(super) fn follows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        let (held, stays) = (self.held.is_some(), self.stays.is_some());
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if held || stays {
                    let tabs = own.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase.capture() {
                            let at = event.position;
                            let _ = tabs.update(cx, |tabs, cx| {
                                tabs.leaves(Some(at), cx);
                                tabs.drags(at.x, window, cx);
                            });
                        }
                    });
                    let tabs = own.clone();
                    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                        if phase.capture() {
                            let _ = tabs.update(cx, |tabs, cx| tabs.leaves(None, cx));
                        }
                    });
                }
                if !held {
                    return;
                }
                let tabs = own.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    // The press that comes of it is heard first.
                    let tabs = tabs.clone();
                    window.defer(cx, move |_, cx| {
                        let _ = tabs.update(cx, |tabs, cx| {
                            if tabs.held.take().is_some() {
                                cx.notify();
                            }
                        });
                    });
                });
            },
        )
        .absolute()
    }

    /// The pointer is at `at`, or out of the window: past the bar the tabs that waited for it take all the
    /// room there is.
    fn leaves(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let bar = self.laid.borrow().bar;
        if at.is_none_or(|at| !bar.contains(&at)) && self.stays.take().is_some() {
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

    /// Has the tab that is held stand where the one under the pointer does.
    fn passes(&self, cx: &mut Context<Self>) {
        let Some(held) = &self.held else {
            return;
        };
        let nav = cx.model().nav.clone();
        let to = {
            let laid = self.laid.borrow();
            // One that has just moved lies elsewhere only once that is laid out.
            let ids = nav.read(cx).tabs().iter().map(|tab| tab.id);
            let is_laid = ids.eq(laid.ids.iter().copied());
            let own = laid.ids.iter().position(|id| *id == held.id);
            let own = own.filter(|_| is_laid);
            let to = own.and_then(|own| laid.strip.passes(own, held.at, self.past()));
            to.map(|to| laid.ids[to])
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
        let Some(held) = &mut self.held else {
            return;
        };
        let is_pulled = self.laid.borrow().strip.pull(held.at, past) != 0.;
        if !is_pulled || std::mem::replace(&mut held.pulls, true) {
            return;
        }
        let (own, last) = (cx.weak_entity(), cx.background_executor().now());
        window.on_next_frame(move |window, cx| {
            let _ = own.update(cx, |tabs, cx| tabs.pulled(last, window, cx));
        });
    }

    fn pulled(&mut self, last: Instant, window: &mut Window, cx: &mut Context<Self>) {
        let (past, now) = (self.past(), cx.background_executor().now());
        let Some(held) = &mut self.held else {
            return;
        };
        held.pulls = false;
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
