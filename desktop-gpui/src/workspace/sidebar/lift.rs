//! The list retains its measured coordinates throughout a gesture.
//! Move a chat or the contiguous range belonging to a folder/computer.
//! Siblings with the same transform form one span, even in a long list.
use super::{
    Instant, Pixels,
    geometry::{Layout, Slot},
    px,
};
use std::{ops::Range, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
struct Slide {
    start: Instant,
    from: Pixels,
    to: Pixels,
    duration: f32,
}

impl Slide {
    fn still(y: Pixels, now: Instant) -> Self {
        Self {
            start: now,
            from: y,
            to: y,
            duration: 0.,
        }
    }
    fn then(self, now: Instant, to: Pixels, duration: f32) -> Self {
        let from = self.position(now);
        if (to - from).abs() < px(1.) || duration <= 0. {
            return Self::still(to, now);
        }
        Self {
            start: now,
            from,
            to,
            duration,
        }
    }
    fn playing(self, now: Instant) -> bool {
        now.saturating_duration_since(self.start).as_secs_f32() < self.duration
    }
    fn position(self, now: Instant) -> Pixels {
        if !self.playing(now) {
            return self.to;
        }
        let p = now.saturating_duration_since(self.start).as_secs_f32() / self.duration;
        self.from + (self.to - self.from) * ease(p)
    }
}
/// --ease-out, cubic-bezier(.22, 1, .36, 1).
fn ease(x: f32) -> f32 {
    let mut t = x;
    for _ in 0..4 {
        let dx = ((0.58 * t - 0.24) * t + 0.66) * t - x;
        t = (t - dx / ((1.74 * t - 0.48) * t + 0.66)).clamp(0., 1.);
    }
    1. - (1. - t).powi(3)
}

#[derive(Clone)]
struct Span {
    rows: Range<usize>,
    shift: Slide,
}

/// A pose contains one lifted block on top of the sibling spans. The
/// regular virtual list handles all layout, clipping and scrolling.
pub(super) struct Pose {
    lifted: Span,
    siblings: Vec<Span>,
}
impl Pose {
    fn new(rows: Range<usize>, count: usize, now: Instant) -> Self {
        let shift = Slide::still(px(0.), now);
        let siblings = [0..rows.start, rows.end..count]
            .into_iter()
            .filter(|r| !r.is_empty())
            .map(|rows| Span { rows, shift })
            .collect();
        Self {
            lifted: Span { rows, shift },
            siblings,
        }
    }
    pub(super) fn moving(&self, now: Instant) -> bool {
        self.lifted.shift.playing(now) || self.siblings.iter().any(|span| span.shift.playing(now))
    }
    pub(super) fn blocks(
        &self,
        now: Instant,
    ) -> impl Iterator<Item = (Range<usize>, Pixels, bool)> + '_ {
        self.siblings
            .iter()
            .map(move |s| (s.rows.clone(), s.shift.position(now), false))
            .chain(std::iter::once((
                self.lifted.rows.clone(),
                self.lifted.shift.position(now),
                true,
            )))
    }
    pub(super) fn offset(&self, index: usize, now: Instant) -> Pixels {
        self.blocks(now)
            .find(|(r, _, _)| r.contains(&index))
            .map_or(px(0.), |(_, p, _)| p)
    }
    fn make_room(&mut self, displaced: Range<usize>, by: Pixels, now: Instant, motion: bool) {
        // Split only at landing boundaries. A quick reversal samples each
        // running span at the same time before changing its destination.
        for at in [displaced.start, displaced.end] {
            let split = self.siblings.partition_point(|s| s.rows.end <= at);
            if let Some(prior) = self.siblings.get_mut(split)
                && prior.rows.start < at
            {
                let next = Span {
                    rows: at..prior.rows.end,
                    shift: prior.shift,
                };
                prior.rows.end = at;
                self.siblings.insert(split + 1, next);
            }
        }
        for span in &mut self.siblings {
            let target = if displaced.contains(&span.rows.start) {
                by
            } else {
                px(0.)
            };
            if !motion || span.shift.to == target && !span.shift.playing(now) {
                span.shift = Slide::still(target, now);
            } else if span.shift.to != target {
                span.shift = span.shift.then(now, target, 0.180);
            }
        }
        self.siblings.dedup_by(|next, prior| {
            if prior.rows.end == next.rows.start && prior.shift == next.shift {
                prior.rows.end = next.rows.end;
                true
            } else {
                false
            }
        });
    }
    /// Commit immediately. Start each block in the same screen position
    /// it occupied just before the reorder, despite its new layout index.
    fn settle(
        mut self,
        prior: &Layout,
        next: &Layout,
        moved: Range<usize>,
        now: Instant,
    ) -> Option<Self> {
        let source = self.lifted.rows.clone();
        let count = source.len();
        let forward = source.start < moved.start;
        let backward = source.start > moved.start;
        let settle = |span: &mut Span, index: usize| {
            let delta = prior.slots[span.rows.start].top - next.slots[index].top;
            span.shift =
                Slide::still(span.shift.position(now) + delta, now).then(now, px(0.), 0.120);
            span.rows = index..index + span.rows.len();
        };
        settle(&mut self.lifted, moved.start);
        for span in &mut self.siblings {
            let i = span.rows.start;
            let index = if forward && (source.end..moved.end).contains(&i) {
                i - count
            } else if backward && (moved.start..source.start).contains(&i) {
                i + count
            } else {
                i
            };
            settle(span, index);
        }
        self.moving(now).then_some(self)
    }
}

struct Item {
    rows: Range<usize>,
    top: Pixels,
    bottom: Pixels,
}
impl Item {
    fn height(&self) -> Pixels {
        self.bottom - self.top
    }
    fn center(&self) -> Pixels {
        self.top + self.height() / 2.
    }
}
pub(super) struct Lift {
    pub(super) pose: Pose,
    pub(super) layout: Rc<Layout>,
    list: Vec<Item>,
    index: usize,
    target: usize,
    origin: Pixels,
    step: Pixels,
}

impl Lift {
    pub(super) fn new(
        layout: Rc<Layout>,
        groups: impl Iterator<Item = Range<usize>>,
        row: usize,
        origin: Pixels,
        now: Instant,
    ) -> Option<Self> {
        let list = groups
            .map(|rows| {
                let top = layout.slots[rows.start].top;
                let slot = layout.slots[rows.end - 1];
                Item {
                    top,
                    bottom: slot.top + slot.height,
                    rows,
                }
            })
            .collect::<Vec<_>>();
        if list.len() < 2 {
            return None;
        }
        let index = list.iter().position(|i| i.rows.start == row)?;
        let item = &list[index];
        let gap = if let Some(next) = list.get(index + 1) {
            next.top - item.bottom
        } else {
            item.top - list[index - 1].bottom
        };
        let step = item.height() + gap.max(px(0.));
        let pose = Pose::new(item.rows.clone(), layout.slots.len(), now);
        Some(Self {
            pose,
            layout,
            list,
            index,
            target: index,
            origin,
            step,
        })
    }
    pub(super) fn follow(&mut self, pointer: Pixels, now: Instant, motion: bool) {
        let item = &self.list[self.index];
        let highest = self.list[self.list.len() - 1].bottom - item.bottom;
        let offset = (pointer - self.origin).clamp(self.list[0].top - item.top, highest);
        self.pose.lifted.shift = Slide::still(offset, now);
        // A large section takes its neighbor's place when its leading
        // edge crosses the neighbor's center, independent of grab offset.
        let target = if offset > px(0.) {
            self.list
                .partition_point(|i| i.center() < item.bottom + offset)
                .saturating_sub(1)
                .max(self.index)
        } else {
            self.list
                .partition_point(|i| i.center() <= item.top + offset)
                .min(self.index)
        };
        if target == self.target {
            return;
        }
        self.target = target;
        let destination = &self.list[target];
        let (displaced, by) = if target < self.index {
            (destination.rows.start..item.rows.start, self.step)
        } else {
            (item.rows.end..destination.rows.end, -self.step)
        };
        self.pose.make_room(displaced, by, now, motion);
    }
    pub(super) fn step(&self) -> isize {
        self.target as isize - self.index as isize
    }
    pub(super) fn source(&self) -> usize {
        self.list[self.index].rows.start
    }
    pub(super) fn destination(&self) -> usize {
        let to = &self.list[self.target];
        if self.target > self.index {
            to.rows.end - self.list[self.index].rows.len()
        } else {
            to.rows.start
        }
    }
    pub(super) fn release(self, next: &Layout, commit: bool, now: Instant) -> Option<Pose> {
        if next.slots.len() != self.layout.slots.len() {
            return None;
        }
        let index = if commit {
            self.destination()
        } else {
            self.source()
        };
        let moved = index..index + self.list[self.index].rows.len();
        self.pose.settle(&self.layout, next, moved, now)
    }
}
/// Binary-search within a transform span. A whole computer can be lifted
/// without constructing offscreen rows, even over a long jump.
pub(super) fn clipped(slots: &[Slot], rows: Range<usize>, view: Range<Pixels>) -> Range<usize> {
    let items = &slots[rows.clone()];
    let start = items.partition_point(|s| s.top + s.height <= view.start);
    let end = items.partition_point(|s| s.top < view.end);
    rows.start + start..rows.start + end
}

#[cfg(test)]
mod tests {
    use super::{Instant, Lift, Rc, clipped, px};
    use crate::workspace::sidebar::geometry::Layout;
    use std::time::Duration;

    #[test]
    fn center_crossing_preserves_pointer_grab_and_whole_group() {
        // 3 peer folders. Top contains two chats, middle one, lower
        // collapsed. A pointer down 9px from the top must stay there.
        let layout = Rc::new(Layout::test(&[
            (0, 30),
            (1, 30),
            (1, 30),
            (4, 30),
            (1, 30),
            (4, 30),
        ]));
        let now = Instant::now();
        let mut lift = Lift::new(
            layout.clone(),
            [0..3, 3..5, 5..6].into_iter(),
            0,
            px(9.),
            now,
        )
        .unwrap();
        lift.follow(px(43.), now, true);
        assert_eq!(lift.step(), 0);
        lift.follow(px(44.), now, true);
        assert_eq!(lift.step(), 1);
        assert_eq!(lift.pose.offset(2, now), px(35.));
        assert_eq!(lift.pose.offset(3, now), px(0.));
        let later = now + Duration::from_millis(200);
        assert_eq!(lift.pose.offset(3, later), px(-96.));
        assert_eq!(lift.pose.offset(4, later), px(-96.));
        assert_eq!(lift.pose.offset(5, later), px(0.));
        assert_eq!(lift.destination(), 2);
        let next = Layout::test(&[(0, 30), (1, 30), (4, 30), (1, 30), (1, 30), (4, 30)]);
        let pose = lift.release(&next, true, later).unwrap();
        assert_eq!(next.slots[2].top + pose.offset(2, later), px(35.));
        assert_eq!(pose.offset(0, later), px(0.));
        assert!(!pose.moving(later + Duration::from_millis(120)));
        for i in 0..6 {
            assert_eq!(pose.offset(i, later + Duration::from_millis(120)), px(0.))
        }
    }

    #[test]
    fn reversing_fast_or_cancelling_keeps_displaced_rows_continuous() {
        let layout = Rc::new(Layout::test(&[(0, 30), (1, 30), (1, 30), (1, 30), (1, 30)]));
        let now = Instant::now();
        let mut lift =
            Lift::new(layout.clone(), (0..5).map(|i| i..i + 1), 2, px(68.), now).unwrap();
        lift.follow(px(900.), now, true);
        assert_eq!(lift.destination(), 4);
        assert_eq!(lift.pose.offset(2, now), px(62.));
        let next = now + Duration::from_millis(45);
        let partial = lift.pose.offset(3, next);
        assert!(partial < px(0.) && partial > px(-31.));
        lift.follow(px(-900.), next, true);
        assert_eq!(lift.pose.offset(3, next), partial);
        assert_eq!(lift.pose.offset(2, next), px(-62.));
        assert_eq!(lift.step(), -2);
        let cancel = next + Duration::from_millis(25);
        let positions = (0..5)
            .map(|i| lift.pose.offset(i, cancel))
            .collect::<Vec<_>>();
        let animation = lift.release(&layout, false, cancel).unwrap();
        for (i, position) in positions.into_iter().enumerate() {
            assert!((animation.offset(i, cancel) - position).abs() <= px(1.));
        }
        assert!(!animation.moving(cancel + Duration::from_millis(121)));
    }

    #[test]
    fn reduced_motion_displaces_the_neighbor_without_animation_frames() {
        let layout = Rc::new(Layout::test(&[(0, 30), (1, 30), (1, 30)]));
        let now = Instant::now();
        let mut lift =
            Lift::new(layout.clone(), (0..3).map(|i| i..i + 1), 2, px(69.), now).unwrap();
        lift.follow(px(-10.), now, false);
        assert_eq!(lift.destination(), 0);
        assert_eq!(lift.pose.offset(0, now), px(31.));
        assert_eq!(lift.pose.offset(1, now), px(31.));
        assert!(!lift.pose.moving(now));
        assert!(lift.release(&layout, true, now).is_none());
    }

    #[test]
    fn clipping_a_lifted_group_uses_the_transformed_viewport() {
        let layout = Layout::test(&vec![(1, 30); 5000]);
        let rows = 100..4500;
        let start = layout.slots[3010].top;
        let end = layout.slots[3020].top;
        assert_eq!(clipped(&layout.slots, rows.clone(), start..end), 3010..3020);
        assert!(clipped(&layout.slots, rows.clone(), px(10.)..px(55.)).is_empty());
        assert_eq!(
            clipped(&layout.slots, rows, px(31. * 4499.)..px(31. * 4600.)),
            4499..4500
        );
    }
}
