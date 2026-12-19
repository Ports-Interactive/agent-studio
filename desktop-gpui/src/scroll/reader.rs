//! Window-local reading state. ListState remains the source of measured
//! geometry and the only mechanism that actually moves the viewport.
use super::{
    place::{Landmarks, Page, Place},
    seen::{SeenEnd, Sending, Step},
    *,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
pub(crate) struct Reader {
    pub(crate) marks: Landmarks,
    pub(crate) selection: base::VirtualListSelection,
    list: ListState,
    provisional: Rc<Cell<bool>>,
    focus: Rc<std::cell::OnceCell<FocusHandle>>,
    reading: Rc<RefCell<Reading>>,
}

#[derive(Clone, Copy)]
struct Frame {
    at: ListOffset,
    size: Size<Pixels>,
    top: f32,
    range: f32,
    count: usize,
    following: bool,
    running: bool,
}

#[derive(Default)]
struct Reading {
    last: Option<Frame>,
    page: Page,
    place: Option<Place>,
    parked: Option<ListOffset>,
    seen: SeenEnd,
    gap: f32,
    fill_first: bool,
    live_gap: bool,
    hand: Option<bool>,
    interrupted: bool,
    jump: bool,
    sending: Option<Sending>,
    append: bool,
    held: Option<Place>,
}

impl Reading {
    fn follows(&self, list: &ListState) -> bool {
        self.append
            || self.sending.is_some()
            || list.is_following_tail()
            || self.gap > 0. && self.fill_first
    }
    /// Only padding created for an actively shrinking reply expires when
    /// the provider stops. A user action turns it into an ordinary hold.
    fn release_live_gap(&mut self, running: bool, moved: bool, held: bool) -> bool {
        if moved || held || self.gap <= 0. {
            self.live_gap = false;
        }
        self.live_gap && self.fill_first && !running
    }
    fn stop(&mut self) {
        self.sending = None;
        self.append = false;
        self.place = None;
        self.parked = None;
    }
    // A taller viewport can temporarily fit the entire remaining transcript.
    // The list clamps its own position in that layout. Save the old logical
    // anchor until it fits again, without extending the scrollable surface.
    fn hold_through_resize(
        &mut self,
        size: Size<Pixels>,
        at: ListOffset,
        top: f32,
        range: f32,
    ) -> Option<ListOffset> {
        let last = self.last?;
        let resized = size != last.size;
        if let Some(parked) = self.parked {
            if resized && at != parked {
                return Some(parked);
            }
            if range - top >= 2. {
                self.parked = None;
            }
        } else if resized && !last.following && last.range - last.top >= 2. && range - top < 2. {
            self.parked = Some(last.at);
            self.seen.up();
        }
        None
    }
    fn follow(&mut self, list: &ListState) {
        self.stop();
        self.gap = 0.;
        self.live_gap = false;
        self.hand = None;
        self.held = None;
        self.jump = false;
        self.seen = SeenEnd::default();
        list.set_follow_mode(FollowMode::Tail);
    }
}

fn space(top: f32, bottom: Option<f32>, height: f32) -> f32 {
    if top <= 0. {
        return 0.;
    }
    let gap = height - bottom.unwrap_or(height);
    if gap < 1. {
        0.
    } else {
        gap.min((height - 1.).max(0.))
    }
}

impl Reader {
    pub(crate) fn new(list: ListState) -> Self {
        let provisional = Rc::new(Cell::new(false));
        let measuring = provisional.clone();
        // In the first layout of a folding item, don't let GPUI clamp to the
        // shorter end. The next frame can reserve the exact missing space.
        list.set_item_measurement_readiness(move |_, _| !measuring.get());
        Self {
            marks: Landmarks::default(),
            selection: base::VirtualListSelection::default(),
            list,
            provisional,
            reading: Rc::default(),
            focus: Rc::default(),
        }
    }
    pub(crate) fn focus(&self, cx: &App) -> FocusHandle {
        self.focus
            .get_or_init(|| cx.focus_handle().tab_stop(true))
            .clone()
    }
    // A Markdown row can hold keyboard focus when the reader starts dragging.
    // If the drag continues past its lifetime, GPUI dispatches the next key
    // above the Root key context. Route Copy via the visible list instead.
    // A live editor or any other rendered focus owns its ordinary shortcuts.
    pub(crate) fn copy_detached(&self, window: &Window, cx: &mut App) -> bool {
        if window.focused(cx).is_some_and(|f| f.is_rendered(window))
            || !self.selection.has_selection(window, cx)
        {
            return false;
        }
        let target = self.focus(cx);
        if !target.is_rendered(window) {
            return false;
        }
        let selection = self.selection.clone();
        window.defer(cx, move |w, cx| {
            if selection.has_selection(w, cx) && target.is_rendered(w) {
                target.dispatch_action(&base::input::Copy, w, cx);
            }
        });
        true
    }
    pub(crate) fn latest(&self) {
        self.provisional.set(false);
        self.reading.borrow_mut().follow(&self.list);
    }
    pub(crate) fn showing_jump(&self) -> bool {
        self.reading.borrow().jump
    }
    pub(crate) fn has_gap(&self) -> bool {
        self.reading.borrow().gap > 0.
    }
    pub(crate) fn sending(&self) {
        let mut r = self.reading.borrow_mut();
        if !r.follows(&self.list) || r.last.is_none() || self.list.item_count() == 0 || r.gap > 0. {
            return;
        }
        // Only a send from the end animates. Appends from another computer
        // and automatic compactions are ordinary list changes.
        self.list.set_follow_mode(FollowMode::Normal);
        r.stop();
        r.append = true;
        r.hand = None;
        r.jump = false;
    }
    // When a keyboard command moves a child scroller, expose that edge
    // in the chat as well. Treat it as a deliberate reading gesture so
    // the next landmark correction cannot undo the scroll.
    pub(crate) fn expose_child(&self, bounds: Bounds<Pixels>, end: bool) -> bool {
        let view = self.list.viewport_bounds();
        if view.size.height <= px(0.) || bounds.size.height <= px(0.) {
            return false;
        }
        let delta = if end {
            (bounds.bottom() - view.bottom()).max(px(0.))
        } else {
            (bounds.top() - view.top()).min(px(0.))
        };
        if delta.abs() < px(0.5) {
            return false;
        }
        self.intent(end, f32::from(self.list.max_offset_for_scrollbar().y));
        self.list.scroll_by(delta);
        true
    }
    pub(crate) fn interrupt(&self) {
        let mut r = self.reading.borrow_mut();
        r.interrupted = true;
        r.stop();
    }
    pub(crate) fn intent(&self, down: bool, range: f32) {
        let mut r = self.reading.borrow_mut();
        r.stop();
        r.hand = Some(down);
        if down {
            r.seen.down(range, Instant::now());
        } else {
            r.seen.up();
        }
        if range > 0. {
            self.list.set_follow_mode(FollowMode::Normal);
        }
    }
    pub(super) fn continues(&self, down: bool) {
        let mut r = self.reading.borrow_mut();
        r.stop();
        r.hand = Some(down);
    }

    pub(crate) fn hold(&self) {
        self.hold_from(None);
    }
    pub(crate) fn hold_from(&self, source: Option<(&str, Option<&str>)>) {
        let mut r = self.reading.borrow_mut();
        if r.held.is_some() {
            return;
        }
        r.live_gap = false;
        r.fill_first = r.follows(&self.list);
        r.stop();
        r.hand = None;
        r.held = Some(match source {
            Some((button, summary)) => r.page.clicked(button, summary),
            None => r.page.read(),
        });
        r.seen.toggled(Instant::now());
        self.provisional.set(true);
        self.list.set_follow_mode(FollowMode::Normal);
    }
    pub(crate) fn reopen(&self) {
        let mut r = self.reading.borrow_mut();
        r.seen = SeenEnd::default();
        if r.follows(&self.list)
            || (r.parked.is_none() && r.last.is_some_and(|f| f.range - f.top < 2.))
        {
            self.provisional.set(false);
            r.follow(&self.list);
        }
    }

    pub(crate) fn begin(&self, chat: &studio_domain::Chat) -> Pixels {
        self.marks.begin();
        let mut r = self.reading.borrow_mut();
        if let Some(frame) = r.last
            && let Some(id) = r.place.as_ref().and_then(Place::message)
            && chat
                .messages
                .get(r.parked.unwrap_or(frame.at).item_ix)
                .is_none_or(|m| m.id != id)
        {
            // Splices received while another chat was open can move a row.
            // Resolve by message identity only when its old index no longer fits.
            if let Some(ix) = chat.messages.iter().position(|m| m.id == id) {
                if let Some(parked) = &mut r.parked {
                    parked.item_ix = ix;
                } else {
                    self.list.scroll_to(ListOffset {
                        item_ix: ix,
                        ..frame.at
                    });
                }
            } else {
                r.place = None;
                r.parked = None;
            }
        }
        px(r.gap)
    }

    pub(crate) fn settle(
        &self,
        last: String,
        running: bool,
        motion: bool,
        restoring: bool,
    ) -> impl IntoElement + use<> {
        let reader = self.clone();
        canvas(
            move |_, _, _| reader.measure(&last, running, motion, restoring),
            |_, refresh, w, _| {
                if refresh {
                    w.request_animation_frame()
                }
            },
        )
        .absolute()
        .inset_0()
    }

    fn measure(&self, last: &str, running: bool, motion: bool, restoring: bool) -> bool {
        let list = &self.list;
        let bounds = list.viewport_bounds();
        let height = f32::from(bounds.size.height);
        if height <= 0. {
            return false;
        }
        let mut r = self.reading.borrow_mut();
        let page = self.marks.read(f32::from(bounds.top()));
        let bottom = page.bottom(last);
        let now = Instant::now();
        let top = -f32::from(list.scroll_px_offset_for_scrollbar().y);
        let range = f32::from(list.max_offset_for_scrollbar().y).max(0.);
        let old = r.last;
        // Landmarks describe the layout before any correction made below.
        // A correction can cross into a preceding message. Keeping the new
        // index here would make begin() undo that move as a false splice.
        let at = list.logical_scroll_top();
        let count = list.item_count();
        let hand = r.hand.take();
        let interrupted = std::mem::take(&mut r.interrupted);
        let held = r.held.take();
        self.provisional.set(false);
        let mut repaint = held.is_some();
        let was_jump = r.jump;
        let was_gap = r.gap;
        let mut wanted = top;

        if list.is_scrollbar_dragging() {
            r.parked = None;
        } else if hand.is_none()
            && !interrupted
            && held.is_none()
            && was_gap == 0.
            && !r.follows(list)
            && let Some(target) = r.hold_through_resize(bounds.size, at, top, range)
        {
            list.scroll_to(target);
            repaint = true;
        }

        // A relay projection still has the answer but its work history is
        // replaced by a loading line. An identical part ID now occupies a
        // different position. Preserve the full page's landmark until the
        // real layout returns. A user gesture still owns the new location.
        let pending = restoring
            && r.place.is_some()
            && held.is_none()
            && hand.is_none()
            && !interrupted
            && !list.is_scrollbar_dragging()
            && !r.follows(list);
        let anchor =
            if !pending && r.parked.is_none() && hand.is_none() && !list.is_scrollbar_dragging() {
                held.as_ref().or(r.place.as_ref())
            } else {
                None
            };
        let correction = anchor.and_then(|place| place.correction(&page, height));
        if let Some((delta, _)) = correction
            && delta.abs() >= 0.5
        {
            let ceiling = if held.is_some() {
                range + (height - 1.).max(0.)
            } else {
                range.max(top)
            };
            wanted = (top + delta).clamp(0., ceiling.max(0.));
            if (wanted - top).abs() >= 0.5 {
                list.scroll_by(px(wanted - top));
                r.seen.moved(wanted - top);
                repaint = true;
            }
        }
        // A live tool can fold before the final history and file layout. Its
        // spacer expires at completion when still following. A disclosure,
        // drag or a reader who scrolled away owns the position independently.
        let moved = interrupted || hand == Some(false) || list.is_scrollbar_dragging();
        if r.release_live_gap(running, moved, held.is_some()) {
            r.follow(list);
            repaint = true;
        } else if held.is_some() || was_gap > 0. {
            let needed = space(wanted, bottom.map(|y| y - (wanted - top)), height);
            r.gap = if held.is_some() {
                needed
            } else {
                needed.min(was_gap)
            };
            if let Some(down) = hand {
                r.fill_first = down && range - top < 2.;
            }
            if r.gap == 0.
                && hand != Some(false)
                && r.fill_first
                && (was_gap > 0. && held.is_none()
                    || bottom.is_some_and(|y| y - (wanted - top) <= height + 1.))
            {
                r.follow(list);
                repaint = true;
            }
        } else if let Some(previous) = old
            && previous.following
            && previous.running
            && running
            && list.is_following_tail()
            && previous.size == bounds.size
            && count == previous.count
            && hand.is_none()
            && !interrupted
            && previous.top > top + 1.
            && top > 0.
            && bottom.is_some()
        {
            // A running tool row folded. Keep the visible space until the
            // next text fills it rather than dragging the whole reply down.
            r.live_gap = true;
            r.gap = (previous.top - top).min((height - 1.).max(0.));
            r.fill_first = true;
            list.set_follow_mode(FollowMode::Normal);
            list.scroll_by(px(r.gap));
            repaint = true;
        }
        let adjusted = (range + r.gap - was_gap).max(0.);
        if !pending
            && hand != Some(false)
            && r.gap == 0.
            && held.is_none()
            && !r.follows(list)
            && r.parked.is_none()
            && ((hand == Some(true) && range - top < 2.)
                || (old.is_some_and(|p| top > p.top) && r.seen.reached(top, now))
                || (!interrupted
                    && old
                        .is_some_and(|p| p.size == bounds.size && p.range > range && range <= top)))
        {
            r.follow(list);
            repaint = true;
        }
        r.seen.note(adjusted, now);

        if std::mem::take(&mut r.append) {
            r.sending = Some(Sending::at(top, range, now));
            repaint = true;
        } else if let Some(send) = &mut r.sending {
            match if motion {
                send.advance(top, range, now)
            } else {
                Step::Follow
            } {
                Step::Move(target) => list.set_offset_from_scrollbar(point(px(0.), px(-target))),
                Step::Stop => r.sending = None,
                Step::Follow => r.follow(list),
            }
            repaint = true;
        }

        let following = r.follows(list);
        if following {
            r.place = None;
        } else if correction.is_some_and(|(delta, complete)| complete && delta.abs() >= 0.5) {
            // Wait for the corrected page before taking a fresh anchor.
            r.place = None;
        } else if let Some(place) = held {
            r.place = Some(place);
        } else if (r.parked.is_none() && r.place.is_none())
            || hand.is_some()
            || list.is_scrollbar_dragging()
            || correction.is_some_and(|(distance, complete)| complete && distance.abs() < 0.5)
        {
            r.place = Some(page.read());
        }
        r.jump = !following && r.gap == 0. && adjusted - wanted > 64.;
        r.last = Some(Frame {
            at,
            size: bounds.size,
            top,
            range: adjusted,
            following,
            running,
            count,
        });
        r.page = page;
        repaint || was_jump != r.jump || was_gap != r.gap
    }

    pub(crate) fn report(&self, window: &Window, cx: &App) -> serde_json::Value {
        let r = self.reading.borrow();
        let b = self.list.viewport_bounds();
        serde_json::json!({
            "motion":!cx.reduce_motion(),
            "keyboard":window.focused(cx).map(|f|f.is_rendered(window)),
            "selected":self.selection.has_selection(window,cx),
            "runs":self.selection.visible_runs(window,cx).into_iter().map(|(ix,b)|(ix,f32::from(b.left()),f32::from(b.top()),f32::from(b.size.width),f32::from(b.size.height))).collect::<Vec<_>>(),
            "gap":r.gap, "jump":r.jump, "glide":r.append||r.sending.is_some(),
            "following":r.follows(&self.list), "height":f32::from(b.size.height),
            "bounds":[f32::from(b.left()),f32::from(b.top()),f32::from(b.size.width),f32::from(b.size.height)]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame, ListOffset, Reading, px, size, space};

    #[test]
    fn temporarily_fitting_the_viewport_does_not_discard_a_paused_anchor() {
        let normal = size(px(330.), px(460.));
        let tall = size(px(710.), px(1060.));
        let at = ListOffset {
            item_ix: 3,
            offset_in_item: px(51.),
        };
        let first = ListOffset::default();
        let frame = Frame {
            at,
            top: 480.,
            range: 518.,
            count: 8,
            following: false,
            running: false,
            size: normal,
        };
        let mut r = Reading {
            last: Some(frame),
            ..Reading::default()
        };
        assert_eq!(r.hold_through_resize(tall, first, 0., 0.), None);
        r.last = Some(Frame {
            at: first,
            size: tall,
            top: 0.,
            range: 0.,
            ..frame
        });
        assert_eq!(r.hold_through_resize(tall, first, 0., 0.), None);
        assert_eq!(r.hold_through_resize(normal, first, 0., 518.), Some(at));
        r.last = Some(frame);
        assert_eq!(r.hold_through_resize(normal, at, 480., 518.), None);
        assert!(r.parked.is_none());
        r.hold_through_resize(tall, first, 0., 0.);
        r.stop();
        assert!(r.parked.is_none());
        r.last = Some(Frame {
            following: true,
            ..frame
        });
        r.hold_through_resize(tall, first, 0., 0.);
        assert!(r.parked.is_none());
    }

    #[test]
    fn finishing_a_reply_releases_only_uninterrupted_live_padding() {
        let pending = || Reading {
            gap: 34.,
            live_gap: true,
            fill_first: true,
            ..Reading::default()
        };
        let mut following = pending();
        assert!(!following.release_live_gap(true, false, false));
        assert!(following.release_live_gap(false, false, false));
        for (moved, held) in [(true, false), (false, true)] {
            let mut paused = pending();
            assert!(!paused.release_live_gap(true, moved, held));
            assert!(!paused.release_live_gap(false, false, false));
        }
        let mut manual = Reading {
            live_gap: false,
            ..pending()
        };
        assert!(!manual.release_live_gap(false, false, false));
    }

    #[test]
    fn blank_space_fills_only_below_a_real_held_position() {
        assert_eq!(space(32., Some(211.), 400.), 189.);
        assert_eq!(space(0., Some(211.), 400.), 0.);
        assert_eq!(space(32., Some(399.5), 400.), 0.);
        assert_eq!(space(32., None, 400.), 0.);
        assert_eq!(space(32., Some(-20.), 400.), 399.);
    }
}
