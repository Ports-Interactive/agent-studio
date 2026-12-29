//! While something moves with the frames of a window, what news changed in the rest of it is drawn a little at a time.
//!
//! A display that shows 240 frames a second leaves four milliseconds for each, and drawing all that one piece of news
//! has out of date can take many times that: whatever scrolls meanwhile stands still for as long, and jumps. So the
//! views that are only out of date by news (`App::tell_as_news`) take turns, while something moves: each frame draws
//! as many of them as a share of it leaves room for, and the others stay as they were drawn until a later one. Where
//! nothing moves all of them are drawn with the next frame, as ever.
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
/// The share of a frame that goes to the views that wait, and how long one takes where the display does not tell.
const SHARE: u32 = 4;
const FRAME: Duration = Duration::from_micros(16_667);

/// Whose turn it is among the views that news has out of date.
#[derive(Default)]
pub(crate) struct Turns {
    /// Something in this frame goes on moving with the next, and did so in the one before.
    moves: Cell<bool>,
    goes_on: bool,
    /// When something last moved.
    moved: Option<Instant>,
    /// How long this frame has drawn such views by now.
    spent: Duration,
    /// Those that stayed as they were drawn, and wait for the next.
    waiting: Vec<EntityId>,
}

impl Window {
    /// Something in this window goes on moving with the next frame.
    pub(crate) fn moves_on(&self) {
        self.turns.moves.set(true);
    }

    /// Something in this window has just moved, as its user turns the wheel.
    pub(crate) fn is_moved(&mut self, cx: &App) {
        self.turns.moved = Some(cx.background_executor().now());
    }

    /// A frame is over, and the next one has room for as much again.
    pub(crate) fn ends_turns(&mut self, cx: &App) {
        self.turns.goes_on = self.turns.moves.take();
        if self.turns.goes_on {
            self.is_moved(cx);
        }
        self.turns.spent = Duration::ZERO;
    }

    /// Whether a view that news has out of date is drawn in this frame, which has waited since then through so many.
    pub(crate) fn has_turn(&self, waited: Option<(Instant, u32)>, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let is_over = |from: Instant, long| now - from > long;
        let moved = self.turns.moved;
        if !self.turns.goes_on && moved.is_none_or(|moved| is_over(moved, GOES_ON)) {
            return true;
        }
        if waited.is_some_and(|(since, frames)| frames >= FRAMES && is_over(since, PATIENCE)) {
            return true;
        }
        let room = self.refresh_interval(cx).unwrap_or(FRAME) / SHARE;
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
