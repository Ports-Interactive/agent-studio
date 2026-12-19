//! The same positions drive paint, keyboard navigation, touch hit testing,
//! drag targets and reservation message endpoints. A session has a margin,
//! not an extra row that can receive focus or swallow a long press.
use super::{Entry, Header, groups::Navigation};
use crate::appearance::{control_px, touch_controls, zoom_px};
use gpui_kit::{Pixels, Size, Window, px, size};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Section,
    Folder,
    Caption,
    Reminder,
    Chat,
}
impl Kind {
    fn of(row: &Entry) -> Self {
        match row {
            Entry::Group {
                kind: Header::Folder,
                ..
            } => Self::Folder,
            Entry::Group { .. } => Self::Section,
            Entry::Heading(_) => Self::Caption,
            Entry::Reminder { .. } => Self::Reminder,
            Entry::Conversation { .. } | Entry::Workflow(_) | Entry::Scratch(_) => Self::Chat,
        }
    }

    fn gap(self, previous: Option<Self>) -> f32 {
        match (previous, self) {
            (None, _) => 0.,
            (_, Self::Section | Self::Caption) => 14.,
            (Some(Self::Section), _) => 0.,
            (Some(Self::Folder), Self::Folder) => 2.,
            (_, Self::Folder | Self::Reminder) => 4.,
            _ => 1.,
        }
    }

    fn body(self, touch: bool) -> f32 {
        match self {
            Self::Caption => 28.,
            Self::Reminder if touch => 54.,
            Self::Reminder => 34.,
            _ if touch => 44.,
            Self::Section => 28.,
            Self::Folder | Self::Chat => 30.,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Metrics {
    zoom: Pixels,
    control: Pixels,
    device: f32,
    touch: bool,
}
#[derive(Clone, Copy)]
pub(super) struct Slot {
    pub top: Pixels,
    pub height: Pixels,
    pub inset: Pixels,
}
#[cfg(test)]
impl Slot {
    pub(super) fn middle(self) -> Pixels {
        self.top + self.height / 2.
    }
}
pub(super) struct Layout {
    metrics: Metrics,
    pub sizes: Rc<Vec<Size<Pixels>>>,
    pub slots: Vec<Slot>,
}
impl Layout {
    #[cfg(test)]
    pub(super) fn test(rows: &[(u16, u16)]) -> Self {
        let mut y = px(0.);
        let mut slots = Vec::new();
        let mut sizes = Vec::new();
        for &(gap, height) in rows {
            let inset = px(f32::from(gap));
            let height = px(f32::from(height));
            slots.push(Slot {
                top: y + inset,
                height,
                inset,
            });
            sizes.push(size(px(0.), height + inset));
            y += inset + height;
        }
        Self {
            metrics: Metrics {
                zoom: px(1.),
                control: px(1.),
                device: 1.,
                touch: false,
            },
            slots,
            sizes: Rc::new(sizes),
        }
    }

    fn new(
        items: impl ExactSizeIterator<Item = Kind>,
        metrics: Metrics,
        snap: impl Fn(Pixels) -> Pixels,
    ) -> Self {
        let mut slots = Vec::with_capacity(items.len());
        let mut sizes = Vec::with_capacity(items.len());
        let mut previous = None;
        let mut y = px(0.);
        let mut remainder = px(0.);
        for item in items {
            // Snap the cumulative boundary. Rounding each individual row at
            // 1.5x moves a long list by half a pixel per chat.
            let spacing = metrics.zoom * item.gap(previous) + remainder;
            let inset = snap(spacing).max(px(0.));
            let requested = spacing + metrics.control * item.body(metrics.touch);
            let height = snap(requested);
            remainder = requested - height;
            sizes.push(size(px(0.), height));
            slots.push(Slot {
                top: y + inset,
                height: height - inset,
                inset,
            });
            previous = Some(item);
            y += height;
        }
        Self {
            metrics,
            sizes: Rc::new(sizes),
            slots,
        }
    }
    pub(super) fn row_at(&self, position: Pixels) -> Option<usize> {
        let index = self
            .slots
            .partition_point(|slot| slot.top + slot.height <= position);
        (position >= self.slots.get(index)?.top).then_some(index)
    }
}

impl Navigation {
    pub(super) fn layout(&self, window: &Window) -> Rc<Layout> {
        let metrics = Metrics {
            zoom: zoom_px(1.),
            control: control_px(1.),
            device: window.scale_factor(),
            touch: touch_controls(),
        };
        if let Some(layout) = self
            .geometry
            .borrow()
            .as_ref()
            .filter(|l| l.metrics == metrics)
        {
            return layout.clone();
        }
        let layout = Rc::new(Layout::new(self.rows.iter().map(Kind::of), metrics, |p| {
            window.pixel_snap(p)
        }));
        self.geometry.replace(Some(layout.clone()));
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind::*, Layout, Metrics, px};

    #[test]
    fn headings_and_gaps_are_distinct_from_touch_targets() {
        let rows = [
            Section, Chat, Chat, Section, Folder, Chat, Folder, Chat, Section, Folder, Chat,
        ];
        let layout = Layout::new(
            rows.into_iter(),
            Metrics {
                zoom: px(1.),
                control: px(1.),
                device: 1.,
                touch: false,
            },
            |p| p,
        );
        assert_eq!(layout.slots[0].height, px(28.));
        assert_eq!(layout.slots[1].top, px(28.));
        assert_eq!(layout.slots[2].top, px(59.));
        assert_eq!(layout.slots[3].top, px(103.));
        assert_eq!(layout.slots[4].top, px(131.));
        assert_eq!(layout.slots[5].top, px(162.));
        assert_eq!(layout.slots[6].top, px(196.));
        assert_eq!(layout.row_at(px(-1.)), None);
        assert_eq!(layout.row_at(px(58.)), None);
        assert_eq!(layout.row_at(px(59.)), Some(2));
        assert_eq!(layout.row_at(px(101.)), None);
        assert_eq!(layout.row_at(px(103.)), Some(3));
        for (i, row) in layout.slots.iter().enumerate() {
            assert_eq!(layout.row_at(row.middle()), Some(i));
        }
        assert_eq!(layout.row_at(px(500.)), None);
        let touch = Layout::new(
            [Caption, Reminder, Section, Folder, Chat].into_iter(),
            Metrics {
                touch: true,
                ..layout.metrics
            },
            |p| p,
        );
        assert_eq!(touch.slots[1].height, px(54.));
        assert!(touch.slots[2..].iter().all(|s| s.height >= px(44.)));
    }

    #[test]
    fn fractional_pixel_boundaries_have_no_cumulative_rounding_loss() {
        let layout = Layout::new(
            std::iter::repeat_n(Chat, 2000),
            Metrics {
                zoom: px(1.),
                control: px(1.),
                device: 1.5,
                touch: false,
            },
            |p| px((f32::from(p) * 1.5).round() / 1.5),
        );
        let last = layout.slots.last().unwrap();
        assert!((last.top + last.height - px(61999.)).abs() < px(1.));
        assert_eq!(layout.row_at(last.middle()), Some(1999));
    }
}
