//! While something moves with the frames of a window, what news changed in the rest of it is drawn a little at a time.
//!
//! A display that shows 240 frames a second leaves four milliseconds for each, and drawing all that one piece of news
//! has out of date can take many times that: whatever scrolls meanwhile stands still for as long, and jumps. So the
//! views that are only out of date by news (`App::tell_as_news`) take turns, while something moves: each frame draws
//! as many of them as a share of it leaves room for, and the others stay as they were drawn until a later one. Where
//! nothing moves all of them are drawn with the next frame, as ever.
//!
//! Assistive technology is told what is in the window, and where, once that rests: all of it each time, for as long as
//! the window is there, though it may have been one program that asked once and is gone since. What was drawn meanwhile
//! has to be drawn again for that, and takes turns too.
use super::Window;
use crate::{App, EntityId};
use gpui_scheduler::Instant;
use gpui_util::collections::FxHashSet;
use std::{cell::Cell, mem, time::Duration};

/// For how long after something last moved it still counts as moving: one turn of the wheel follows another.
const GOES_ON: Duration = Duration::from_millis(120);
/// How long a view waits for its turn at most, unless that is fewer frames than these: those of a computer that is busy
/// with something else take longer, which all of them at once would only add to.
const PATIENCE: Duration = Duration::from_millis(250);
const FRAMES: u32 = 24;
/// For how long nothing moves before assistive technology is told, for how long at most what its user moved goes on by
/// itself, and how long it is told nothing at most, however long they move something.
const QUIET: Duration = Duration::from_millis(250);
const GLIDES: Duration = Duration::from_millis(1500);
const SILENT: Duration = Duration::from_secs(2);
/// The share of a frame that goes to the views that wait, and how long one takes where the display does not tell.
const SHARE: u32 = 4;
const FRAME: Duration = Duration::from_micros(16_667);

/// Whose turn it is among the views that news has out of date.
#[derive(Default)]
pub(crate) struct Turns {
    /// Something in this frame goes on moving with the next, and did so in the one before.
    moves: Cell<bool>,
    goes_on: bool,
    /// When something last moved, and when its user last moved something.
    moved: Option<Instant>,
    moved_by_hand: Option<Instant>,
    tells: Tells,
    /// Nobody has a turn in this drawing: what is pressed is what shows.
    held: bool,
    /// How long this frame has drawn such views by now.
    spent: Duration,
    /// Those that stayed as they were drawn, and wait for the next.
    waiting: Vec<EntityId>,
}

/// What assistive technology was told of the window, and is to be.
#[derive(Default)]
struct Tells {
    /// It was not told of the last drawing. The frames that follow look whether it can be by then.
    late: bool,
    looks: bool,
    /// It is told of the next one, all at once, though something moves.
    at_once: bool,
    /// It was told of the last drawing, and when it last was of a frame.
    sent: bool,
    last: Option<Instant>,
}

impl Window {
    /// Runs `step` with the next frame, as [`Self::on_next_frame`] does, for what moves something on by it and asks
    /// for the frame after it the same way, as a glide does. For as long as something does, each frame is shown in its
    /// turn, where one that came late would give its place to the next, and what only news changed takes turns.
    pub fn moves_on(&self, step: impl FnOnce(&mut Window, &mut App) + 'static) {
        self.turns.moves.set(true);
        self.on_next_frame(step);
    }

    /// Whether something moves by itself in the frame that is drawn now, or did until this one.
    pub fn is_in_motion(&self) -> bool {
        self.turns.moves.get() || self.turns.goes_on
    }

    fn is_moved(&mut self, cx: &App) {
        self.turns.moved = Some(cx.background_executor().now());
    }

    /// Its user has just moved something in this window, as by the wheel.
    pub(crate) fn is_moved_by_hand(&mut self, cx: &App) {
        self.is_moved(cx);
        self.turns.moved_by_hand = self.turns.moved;
    }

    /// Has assistive technology told of all that is in the window with the next drawing, though something moves in it:
    /// what shows there is something else by then, or is about to be pressed.
    pub(crate) fn tells_at_once(&mut self) {
        self.turns.tells.at_once = true;
    }

    /// Whether what its user moved goes on, or did until a moment ago, of which assistive technology is told later: it
    /// was told of the window not long before.
    pub(crate) fn is_told_later(&self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let within = |at: Option<Instant>, long| at.is_some_and(|at| now - at < long);
        let moves = within(self.turns.moved, QUIET) && within(self.turns.moved_by_hand, GLIDES);
        let tells = &self.turns.tells;
        moves && !tells.at_once && within(tells.last, SILENT)
    }

    /// Whether assistive technology was told `all` of what was drawn just now.
    pub(crate) fn was_told(&mut self, all: bool) {
        self.turns.tells.sent = all;
        self.turns.tells.late &= !all;
    }

    /// Has a frame drawn once that rests, for assistive technology, which is not told of this one.
    pub(crate) fn tell_at_rest(&mut self) {
        self.turns.tells.late = true;
        if !mem::replace(&mut self.turns.tells.looks, true) {
            self.wait_to_tell();
        }
    }

    /// Whether assistive technology has yet to be told what the last frame shows, as it is with the frames that follow.
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_yet_to_tell(&self) -> bool {
        self.turns.tells.late || self.a11y.lacking > 0
    }

    fn wait_to_tell(&mut self) {
        self.on_next_frame(|window, cx| {
            let is_late = window.turns.tells.late;
            if is_late && window.is_told_later(cx) {
                return window.wait_to_tell();
            }
            window.turns.tells.looks = false;
            if is_late {
                window.invalidator.set_dirty(true);
            }
        });
    }

    /// A frame is over, and the next one has room for as much again.
    pub(crate) fn ends_turns(&mut self, cx: &App) {
        self.turns.goes_on = self.turns.moves.take();
        if self.turns.goes_on {
            self.is_moved(cx);
        }
        if mem::take(&mut self.turns.tells.sent) {
            // And not as it was sent: a frame may be drawn once more before it shows, of which it is told as well.
            self.turns.tells.last = Some(cx.background_executor().now());
            self.turns.tells.at_once = false;
        }
        self.turns.spent = Duration::ZERO;
    }

    /// Has nobody have a turn, or everybody again.
    pub(crate) fn holds_turns(&mut self, held: bool) {
        self.turns.held = held;
    }

    /// Whether a view that news has out of date is drawn in this frame, which has waited since then through so many. Or
    /// one of which assistive technology was not `told` as it was drawn, which nobody sees wait.
    pub(crate) fn has_turn(&self, waited: Option<(Instant, u32)>, told: bool, cx: &App) -> bool {
        if self.turns.held {
            return false;
        }
        let now = cx.background_executor().now();
        let is_over = |from: Instant, long| now - from > long;
        let moved = self.turns.moved;
        let rests = !self.turns.goes_on && moved.is_none_or(|moved| is_over(moved, GOES_ON));
        let waits_for_none = if told { rests } else { self.turns.tells.at_once };
        if waits_for_none {
            return true;
        }
        if waited.is_some_and(|(since, frames)| frames >= FRAMES && is_over(since, PATIENCE)) {
            return true;
        }
        let room = self.refresh_interval(cx).unwrap_or(FRAME) / if rests { 1 } else { SHARE };
        // One at least has its turn in each frame, however long that takes.
        self.turns.spent.is_zero() || self.turns.spent < room
    }

    /// Notes that such a view was drawn for `long`.
    pub(crate) fn took_turn(&mut self, long: Duration) {
        self.turns.spent += long.max(Duration::from_nanos(1));
    }

    /// Has the views that `draw` comes to know that `changed` did too, while one around them waited.
    pub(crate) fn with_changes<R>(
        &mut self,
        changed: Option<FxHashSet<EntityId>>,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let own = changed.into_iter().flatten();
        let own: Vec<_> = own.filter(|id| self.changed_entities.insert(*id)).collect();
        let drawn = draw(self);
        for id in own {
            self.changed_entities.remove(&id);
        }
        drawn
    }

    /// Has the next frame come to `view` again, which stays as it was drawn in this one.
    pub(crate) fn wait_for_turn(&mut self, view: EntityId) {
        self.turns.waiting.push(view);
        if self.turns.waiting.len() > 1 {
            return;
        }
        self.on_next_frame(|window, _| {
            for view in mem::take(&mut window.turns.waiting) {
                // What it stands in is gone through again for it, and it is not itself told of anything.
                let path = window.rendered_frame.dispatch_tree.view_path_reversed(view);
                for around in path.skip(1) {
                    if !window.dirty_views.insert(around) {
                        break;
                    }
                }
            }
            window.invalidator.set_dirty(true);
        });
    }
}
