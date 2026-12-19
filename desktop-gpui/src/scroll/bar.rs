//! Shared stable drag range. GPUI only knows heights for the rows it has
//! measured so far. Sample those once per layout change, then use the same
//! estimated range until content changes. Never measure every transcript row.
use super::*;
use base::ScrollbarHandle;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
struct Estimate {
    width: Pixels,
    font: f32,
    count: usize,
    height: Pixels,
    running: bool,
}

#[derive(Clone)]
pub(crate) struct Bar {
    list: ListState,
    estimate: Rc<Cell<Option<Estimate>>>,
    reader: Option<Reader>,
}

impl Bar {
    pub(crate) fn preview(list: ListState) -> Self {
        Self {
            list,
            estimate: Rc::default(),
            reader: None,
        }
    }

    pub(crate) fn conversation(list: ListState, reader: Reader) -> Self {
        Self {
            list,
            estimate: Rc::default(),
            reader: Some(reader),
        }
    }

    pub(crate) fn invalidate(&self) {
        if let Some(mut value) = self.estimate.get() {
            // Invalidate the content height, not the visible sample. Folding
            // an item cannot introduce unknown rows in a measured transcript.
            value.running = true;
            self.estimate.set(Some(value));
        }
    }

    fn sample(&self, font: f32, running: bool) {
        let bounds = self.viewport_bounds();
        let width = bounds.size.width;
        let count = self.list.item_count();
        let last = self.estimate.get();
        let same_layout = last.is_some_and(|old| old.width == width && old.count == count);
        if same_layout && last.is_some_and(|old| old.font == font && !running && !old.running) {
            return;
        }
        // with_uniform_item_height walks the sum tree. It retains old
        // hints, so doing this on every chunk of a reply cannot improve the
        // estimate. Only a width change or an append can introduce holes.
        if !same_layout && count > 0 && self.list.is_scrolled_to_end().is_none() {
            let first = self.list.logical_scroll_top().item_ix;
            let mut sum = px(0.);
            let mut rows = 0;
            for ix in first..count {
                let Some(row) = self.list.bounds_for_item(ix) else {
                    break;
                };
                sum += row.size.height;
                rows += 1;
                if row.bottom() >= bounds.bottom() {
                    break;
                }
            }
            if rows == 0 {
                return;
            }
            if rows < count && sum > px(0.) {
                self.list
                    .clone()
                    .with_uniform_item_height(sum / rows as f32);
            }
        }
        let height = self.list.max_offset_for_scrollbar().y + bounds.size.height;
        self.estimate.set(Some(Estimate {
            width,
            font,
            count,
            height,
            running,
        }));
    }

    pub(crate) fn element(&self, font: f32, running: bool) -> impl IntoElement + use<> {
        let bar = self.clone();
        div()
            .absolute()
            .inset_0()
            .child(
                canvas(move |_, _, _| bar.sample(font, running), |_, _, _, _| ())
                    .absolute()
                    .inset_0(),
            )
            .child(base::Scrollbar::vertical(self))
    }

    #[cfg(target_family = "wasm")]
    pub(crate) fn snapshot(&self) -> (f32, f32, usize, bool) {
        (
            -f32::from(self.offset().y),
            self.range(),
            self.list.item_count(),
            self.list.is_following_tail(),
        )
    }

    fn range(&self) -> f32 {
        let actual = f32::from(self.list.max_offset_for_scrollbar().y);
        let Some(estimate) = self.estimate.get() else {
            return actual;
        };
        let range = f32::from(estimate.height - self.viewport_bounds().size.height);
        if actual <= 0.
            || range <= 0.
            || self.reader.as_ref().is_some_and(Reader::has_gap)
            || self.list.is_scrolled_to_end().is_some()
        {
            actual
        } else {
            range
        }
    }
}

impl ScrollbarHandle for Bar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }
    fn offset(&self) -> Point<Pixels> {
        let (pos, max) = limits(&self.list);
        let fraction = if self.list.is_following_tail() {
            1.
        } else if max > 0. {
            pos / max
        } else {
            0.
        };
        point(px(0.), px(-fraction * self.range()))
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        let range = self.range();
        if range > 0. {
            let fraction = (f32::from(-offset.y) / range).clamp(0., 1.);
            let target = f32::from(self.list.max_offset_for_scrollbar().y) * fraction;
            if let Some(reader) = &self.reader {
                let (top, max) = limits(&self.list);
                reader.intent(target >= top, max);
            }
            self.list
                .set_offset_from_scrollbar(point(px(0.), px(-target)));
        }
    }
    fn content_size(&self) -> Size<Pixels> {
        let view = self.viewport_bounds().size;
        size(view.width, view.height + px(self.range()))
    }
    fn start_drag(&self) {
        self.list.scrollbar_drag_started();
    }
    fn end_drag(&self) {
        self.list.scrollbar_drag_ended();
    }
}
