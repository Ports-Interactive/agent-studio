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
    hint: Option<Pixels>,
    sample_height: Pixels,
}

impl Estimate {
    fn needs_taller_sample(&self, viewport: Pixels, tail: bool) -> bool {
        tail && self.hint.is_some() && self.sample_height < viewport
    }
}

// During rotation the browser can publish intermediate widths and heights.
// Reusing the first estimate keeps the same thumb range when a viewport
// returns. Only measurements live in this cache, never messages or pixels.
#[derive(Default)]
struct Estimates {
    current: Cell<Option<Estimate>>,
    recent: Cell<[Option<Estimate>; 4]>,
}

impl Estimates {
    fn forget(&self) {
        self.recent.set([None; 4]);
    }

    fn revisiting(&self, width: Pixels, font: f32, count: usize, busy: bool) -> Option<Estimate> {
        let last = self.current.get()?;
        if busy || last.running || last.font != font || last.count != count {
            self.forget();
            return None;
        }
        if last.width == width {
            return None;
        }
        let mut recent = self.recent.get();
        let found = recent
            .iter()
            .position(|sample| sample.is_some_and(|item| item.width == width));
        let slot = found.unwrap_or(recent.len() - 1);
        let previous = recent[slot];
        recent[..=slot].rotate_right(1);
        recent[0] = Some(last);
        self.recent.set(recent);
        previous.filter(|item| item.width == width)
    }
}

#[derive(Clone)]
pub(crate) struct Bar {
    list: ListState,
    estimate: Rc<Estimates>,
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
        self.estimate.forget();
        if let Some(mut value) = self.estimate.current.get() {
            // Invalidate the content height, not the visible sample. Folding
            // an item cannot introduce unknown rows in a measured transcript.
            value.running = true;
            self.estimate.current.set(Some(value));
        }
    }

    fn sample(&self, font: f32, running: bool) {
        let running = running || self.reader.as_ref().is_some_and(Reader::has_gap);
        let bounds = self.viewport_bounds();
        let width = bounds.size.width;
        let count = self.list.item_count();
        if width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let last = self.estimate.current.get();
        let same_layout = last.is_some_and(|old| old.width == width && old.count == count);
        // WebKit can deliver portrait width one frame before portrait height.
        // In that frame a single clipped item may fill the entire viewport.
        // At the tail refine the thumb once the larger viewport is available.
        // Do not change the drag range as the reader scrolls through a chat.
        let stable =
            same_layout && last.is_some_and(|old| old.font == font && !running && !old.running);
        let refine = stable
            && last.is_some_and(|old| {
                old.needs_taller_sample(bounds.size.height, self.list.is_following_tail())
            });
        if stable && !refine {
            return;
        }
        let mut sampled = None;
        let mut hint = last.filter(|_| same_layout).and_then(|item| item.hint);
        // with_uniform_item_height walks the sum tree. It retains old
        // hints, so doing this on every chunk of a reply cannot improve the
        // estimate. Only a width change or an append can introduce holes.
        if refine || (!same_layout && count > 0 && self.list.is_scrolled_to_end().is_none()) {
            let first = self.list.logical_scroll_top().item_ix;
            let mut sum = px(0.);
            let mut rows = 0;
            let mut full = px(0.);
            let mut complete = 0;
            for ix in first..count {
                let Some(row) = self.list.bounds_for_item(ix) else {
                    break;
                };
                sum += row.size.height;
                rows += 1;
                if row.top() >= bounds.top() - px(0.5) && row.bottom() <= bounds.bottom() + px(0.5)
                {
                    full += row.size.height;
                    complete += 1;
                }
                if row.bottom() >= bounds.bottom() {
                    break;
                }
            }
            if rows == 0 {
                return;
            }
            if rows < count && sum > px(0.) {
                // A clipped leading row can be rewrapping during rotation.
                // Its height must not be multiplied across the entire chat.
                sampled = Some(if complete >= 2 && full > px(0.) {
                    full / complete as f32
                } else {
                    sum / rows as f32
                });
            }
        }
        let memo = self.estimate.revisiting(width, font, count, running);
        if let Some(height) = sampled {
            let cached = memo.filter(|item| {
                item.hint.is_some()
                    && !item.needs_taller_sample(bounds.size.height, self.list.is_following_tail())
            });
            let average = cached.and_then(|item| item.hint).unwrap_or(height);
            hint = Some(average);
            if !refine {
                self.list.clone().with_uniform_item_height(average);
            }
            if let Some(cached) = cached {
                self.estimate.current.set(Some(cached));
                return;
            }
        }
        // Overdraw depends on the layout we arrived from. Keep those
        // measurements for precise scrolling, outside the stable thumb range.
        let height = if let Some(average) = sampled {
            average * count as f32
        } else {
            self.list.max_offset_for_scrollbar().y + bounds.size.height
        };
        self.estimate.current.set(Some(Estimate {
            hint,
            sample_height: bounds.size.height,
            width,
            font,
            count,
            height,
            running,
        }));
    }

    pub(crate) fn element(&self, font: f32, running: bool) -> impl IntoElement + use<> {
        let bar = self.clone();
        let scroll = base::Scrollbar::vertical(self);
        // Keep the rail on the outer edge of the transcript, including
        // the space reserved to the right of the virtual list.
        let scroll = if cfg!(windows) && self.reader.is_some() {
            scroll
                .viewport_from_layout()
                .mode(base::ScrollbarMode::Always)
        } else {
            scroll
        };
        div()
            .absolute()
            .inset_0()
            .child(
                canvas(move |_, _, _| bar.sample(font, running), |_, _, _, _| ())
                    .absolute()
                    .inset_0(),
            )
            .child(scroll)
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
        let Some(estimate) = self.estimate.current.get() else {
            return actual;
        };
        let range = f32::from(estimate.height - self.viewport_bounds().size.height);
        if actual <= 0. || range <= 0. || self.reader.as_ref().is_some_and(Reader::has_gap) {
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

#[cfg(test)]
mod tests {
    use super::{Estimate, Estimates, px};
    fn memo(width: f32) -> Estimate {
        Estimate {
            width: px(width),
            count: 997,
            font: 14.,
            height: px(200000.),
            hint: Some(px(201.)),
            sample_height: px(214.),
            running: false,
        }
    }
    #[test]
    fn a_short_rotation_frame_gives_way_to_the_taller_tail_only() {
        let mut item = memo(364.);
        assert!(item.needs_taller_sample(px(668.), true));
        assert!(!item.needs_taller_sample(px(668.), false));
        item.sample_height = px(668.);
        assert!(!item.needs_taller_sample(px(668.), true));
        assert!(!item.needs_taller_sample(px(214.), true));
        item.hint = None;
        assert!(!item.needs_taller_sample(px(844.), true));
    }
    #[test]
    fn restoring_a_width_retains_its_estimate_through_intermediate_frames() {
        let state = Estimates::default();
        for width in [390., 844., 760., 600.] {
            assert!(state.revisiting(px(width), 14., 997, false).is_none());
            state.current.set(Some(memo(width)));
        }
        let initial = state.revisiting(px(390.), 14., 997, false).unwrap();
        assert_eq!(initial.height, px(200000.));
        assert_eq!(initial.hint, Some(px(201.)));
        state.current.set(Some(initial));
        assert!(state.revisiting(px(844.), 14., 997, false).is_some());
    }
    #[test]
    fn stream_font_count_and_expansion_forget_replaced_heights() {
        for (font, count, busy) in [
            (14., 997, true),
            (15., 997, false),
            (14., 998, false),
            (14., 997, false),
        ] {
            let state = Estimates::default();
            state.current.set(Some(memo(390.)));
            state.revisiting(px(844.), 14., 997, false);
            state.current.set(Some(memo(844.)));
            if !busy && count == 997 && font == 14. {
                state.forget();
            }
            assert!(state.revisiting(px(390.), font, count, busy).is_none());
        }
    }
}
