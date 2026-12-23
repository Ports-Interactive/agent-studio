//! A column of many things within something that scrolls, of which only those in view are made: a
//! list of thousands costs what is on screen of it. How high the others are is found out a few at a
//! time, and guessed until then.
use super::Pass;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Style, Styled, Window, div,
    point, px, relative, size,
};

/// So few are all made, in view or not, for the keyboard and for assistive technology.
const FEW: usize = 64;
/// How many of more are made above and below those in view, which the keyboard goes on to.
const BESIDE: usize = 2;
/// How many of those out of view are measured with each frame.
const AT_ONCE: usize = 32;
/// How high one is taken to be before any was measured.
const GUESS: Pixels = px(28.);

/// How high each is at a width.
#[derive(Default)]
pub struct Heights {
    width: Pixels,
    version: u64,
    known: Vec<Option<Pixels>>,
    sum: Pixels,
    measured: usize,
}

impl Heights {
    fn guess(&self) -> Pixels {
        match self.measured {
            0 => GUESS,
            measured => self.sum / measured as f32,
        }
    }

    fn of(&self, at: usize) -> Pixels {
        let known = self.known.get(at).copied().flatten();
        known.unwrap_or_else(|| self.guess())
    }

    fn total(&self, count: usize, gap: Pixels) -> Pixels {
        let left = count.saturating_sub(self.measured);
        self.sum + self.guess() * left as f32 + gap * count.saturating_sub(1) as f32
    }

    /// Notes a height, and answers whether it is news.
    fn note(&mut self, at: usize, height: Pixels) -> bool {
        let known = self.known[at].replace(height);
        self.sum += height - known.unwrap_or(px(0.));
        self.measured += usize::from(known.is_none());
        known.is_none_or(|known| (known - height).abs() > px(0.01))
    }

    /// Forgets what was measured for another width or of other things.
    fn fit(&mut self, count: usize, width: Pixels, version: u64) {
        let same = self.known.len() == count && self.version == version;
        if (self.width - width).abs() > px(0.5) || !same {
            *self = Self {
                width,
                version,
                known: vec![None; count],
                ..Self::default()
            };
        }
    }
}

type Draws = Box<dyn Fn(usize, &mut Window, &mut App) -> AnyElement>;

pub struct LongColumn {
    id: ElementId,
    count: usize,
    gap: Pixels,
    version: u64,
    draws: Draws,
}

/// `count` things under one another, `gap` apart, each drawn by its number.
pub fn long_column(
    id: impl Into<ElementId>,
    count: usize,
    gap: Pixels,
    draws: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> LongColumn {
    LongColumn {
        id: id.into(),
        count,
        gap,
        version: 0,
        draws: Box::new(draws),
    }
}

impl LongColumn {
    /// A number that changes as things in it come to be as high as others were.
    pub fn version(mut self, version: u64) -> Self {
        self.version = version;
        self
    }
}

impl Element for LongColumn {
    type RequestLayoutState = gpui_kit::Entity<Heights>;
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Pass {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let heights = window.use_keyed_state("heights", cx, |_, _| Heights::default());
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = heights.read(cx).total(self.count, self.gap).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), heights)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        heights: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let (count, width, version) = (self.count, bounds.size.width, self.version);
        heights.update(cx, |heights, _| heights.fit(count, width, version));
        let shown = window.content_mask().bounds;
        let beside = match count > FEW {
            true => (heights.read(cx).guess() + self.gap) * BESIDE as f32,
            false => px(f32::MAX),
        };
        let scale = window.scale_factor();
        // What is news of those in view, and of the others.
        let (mut drawn, mut news, mut left) = (Vec::new(), [false; 2], AT_ONCE);
        let mut top = bounds.top();
        for at in 0..count {
            let height = heights.read(cx).of(at);
            let made = top + height >= shown.top() - beside && top <= shown.bottom() + beside;
            let unknown = heights.read(cx).known[at].is_none();
            if made || (unknown && left > 0) {
                // What is laid out by itself begins at a whole pixel of the display: it begins as
                // far into it as its place is.
                let place = point(bounds.left(), top);
                let whole = place.map(|at| (at * scale + px(1. / 256.)).floor() / scale);
                let room = place - whole;
                // As wide as the column, whatever it is.
                let one = div().w_full().pl(room.x).pt(room.y);
                let mut one = one.child((self.draws)(at, window, cx)).into_any_element();
                let space = size(
                    AvailableSpace::Definite(width + room.x),
                    AvailableSpace::MinContent,
                );
                let height = one.layout_as_root(space, window, cx).height - room.y;
                news[usize::from(!made)] |=
                    heights.update(cx, |heights, _| heights.note(at, height));
                if made {
                    one.prepaint_at(whole, window, cx);
                    drawn.push(one);
                } else {
                    left -= 1;
                }
            }
            top += heights.read(cx).of(at) + self.gap;
        }
        // Those in view have the room they take before this frame shows. The next one has that of the
        // others, and measures more of them.
        let heights = heights.clone();
        let tells = move |_: &mut Window, cx: &mut App| heights.update(cx, |_, cx| cx.notify());
        match news {
            [true, _] => window.defer(cx, tells),
            [false, true] => window.on_next_frame(tells),
            _ => {}
        }
        drawn
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        drawn: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        for one in drawn {
            one.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        testing::{settle, stage},
        ui::scroll_box,
    };
    use gpui_kit::{ScrollHandle, TestAppContext};
    use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

    #[gpui_kit::test]
    fn only_what_is_in_view_is_made(cx: &mut TestAppContext) {
        let made = Rc::new(RefCell::new(BTreeSet::new()));
        let scroll = ScrollHandle::new();
        let (notes, handle) = (made.clone(), scroll.clone());
        let (_, cx) = stage(cx, move |_, _| {
            let notes = notes.clone();
            let column = long_column("rows", 5000, px(2.), move |at, _, _| {
                notes.borrow_mut().insert(at);
                // One in ten takes two lines.
                let high = if at % 10 == 0 { 40. } else { 20. };
                div().h(px(high)).into_any_element()
            });
            scroll_box("list")
                .track(&handle)
                .h(px(200.))
                .child(column)
                .into_any_element()
        });
        for _ in 0..(5000 / AT_ONCE / 12 + 2) {
            settle(cx);
        }
        // Once each was measured it is as long as all of them are.
        let long = 5000. * 22. - 2. + 500. * 20. - 200.;
        assert_eq!(scroll.max_offset().y, px(long));
        made.borrow_mut().clear();
        settle(cx);
        assert!(made.borrow().len() < 18, "{:?}", made.borrow());
        // Far down, those there are made, at their places.
        scroll.set_offset(point(px(0.), px(-24. * 1000.)));
        settle(cx);
        let made = made.borrow();
        assert!(made.contains(&1000) && made.contains(&1005) && !made.contains(&900));
    }
}
