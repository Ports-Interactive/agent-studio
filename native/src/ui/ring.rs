//! The ring around a control the keyboard focused, as `:focus-visible` outlines every element: two
//! pixels of `--focus-ring`, two pixels out. It takes no room of its own.
use super::{Held, Pass, measure, name_of, scroll::bring_into_view};
use crate::look::HasLook;
use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, FocusHandle, Global,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels, Window,
    fill, outline, point, px, size,
};

/// `child`, what `held` is of, with a ring while it holds the keyboard's focus.
pub fn ringed(child: impl IntoElement, held: &Held, radius: Pixels) -> Ringed {
    Ringed {
        child: child.into_any_element(),
        id: held.id.clone(),
        focus: held.focus.clone(),
        radius,
        corners: None,
        offset: px(2.),
        lines: Vec::new(),
    }
}

pub struct Ringed {
    child: AnyElement,
    id: ElementId,
    focus: FocusHandle,
    radius: Pixels,
    corners: Option<Corners<Pixels>>,
    offset: Pixels,
    lines: Vec<Bounds<Pixels>>,
}

impl Ringed {
    /// For a control whose corners are not all alike: the ring is as sharp where it is.
    pub fn corners(mut self, corners: Corners<Pixels>) -> Self {
        self.corners = Some(corners);
        self
    }

    /// How far out of the control the ring starts, or inside it below zero.
    pub fn offset(mut self, offset: Pixels) -> Self {
        self.offset = offset;
        self
    }

    /// Where the control is if it stands in several lines, as a link in a text may: one ring goes
    /// around what they cover together.
    pub fn lines(mut self, lines: Vec<Bounds<Pixels>>) -> Self {
        self.lines = lines;
        self
    }
}

/// Whether what `focus` stands for shows that it has it: only after a key, as in a browser.
pub fn shows_focus(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_press_was_keyboard()
}

/// The control that last came into view by itself, until it lets the keyboard go.
#[derive(Default)]
struct Came(Option<FocusHandle>);

impl Global for Came {}

/// `focus` takes the keyboard next without coming into view for it: its reader has the pointer on what
/// shows, which stays under it.
pub fn stays_out_of_view(focus: &FocusHandle, cx: &mut App) {
    cx.set_global(Came(Some(focus.clone())));
}

impl Ringed {
    /// What takes the keyboard out of sight comes into view, once, as in a browser: whatever a press
    /// of assistive technology finds afterwards is there. GPUI Kit does so for its own buttons alone,
    /// and only as Tab comes to them.
    fn comes_into_view(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let came = cx.default_global::<Came>().0.as_ref() == Some(&self.focus);
        if !self.focus.is_focused(window) {
            if came {
                cx.set_global(Came(None));
            }
            return;
        }
        if came || !(window.last_input_was_keyboard() || window.is_a11y_active()) {
            return;
        }
        cx.set_global(Came(Some(self.focus.clone())));
        let seen = window.sight();
        if seen.contains(&bounds.origin) && seen.contains(&bounds.bottom_right()) {
            return;
        }
        window.defer(cx, move |_, cx| bring_into_view(bounds, seen, cx));
    }
}

impl Element for Ringed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        measure(|| name_of(&self.id), bounds, cx);
        if shows_focus(&self.focus, window) {
            measure(|| format!("focus on {}", name_of(&self.id)), bounds, cx);
        }
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        self.comes_into_view(bounds, window, cx);
        if !shows_focus(&self.focus, window) {
            return;
        }
        let color = cx.look().focus_ring;
        let length = |length| outline_length(length, window);
        let (offset, wide) = (length(self.offset), length(px(2.)));
        if self.lines.len() > 1 {
            let lines = self.lines.iter().map(|line| snapped(line, window));
            for side in around_all(&lines.collect::<Vec<_>>(), offset, wide) {
                window.paint_quad(fill(side, color));
            }
            return;
        }
        match self.corners {
            None => ring_around(bounds, self.radius, offset, wide, color, window),
            Some(corners) => {
                let around = offset + wide;
                let corners = corners.map(|radius| match *radius > px(0.) {
                    true => *radius + around,
                    false => px(0.),
                });
                ring_with(bounds, corners, around, wide, color, window);
            }
        }
    }
}

/// A length of an outline as a browser has it: in whole pixels of the display, cut towards none.
pub(crate) fn outline_length(length: Pixels, window: &Window) -> Pixels {
    let scale = window.scale_factor();
    px((length.as_f32() * scale).trunc() / scale)
}

/// `bounds` as they are painted, from one whole pixel of the display to another.
fn snapped(bounds: &Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
    Bounds::from_corners(
        bounds.origin.map(|value| window.pixel_snap(value)),
        bounds.bottom_right().map(|value| window.pixel_snap(value)),
    )
}

/// The pieces of a ring `width` wide around all of `boxes`, `offset` out of them.
fn around_all(boxes: &[Bounds<Pixels>], offset: Pixels, width: Pixels) -> Vec<Bounds<Pixels>> {
    let out = |by: Pixels| boxes.iter().map(move |own| own.dilate(by));
    let sides = out(offset).chain(out(offset + width));
    let mut heights: Vec<Pixels> = sides.flat_map(|own| [own.top(), own.bottom()]).collect();
    heights.sort();
    heights.dedup();
    let mut ring = Vec::new();
    for (top, bottom) in heights.iter().copied().zip(heights.iter().copied().skip(1)) {
        // What the boxes cover between two heights, from where to where each stretch of it goes.
        let across = |by: Pixels| {
            let own = out(by).filter(|own| own.top() <= top && own.bottom() >= bottom);
            joined(own.map(|own| (own.left(), own.right())).collect())
        };
        let within = across(offset);
        for (begins, ends) in across(offset + width) {
            let mut add = |from: Pixels, to: Pixels| {
                if to > from {
                    ring.push(Bounds::from_corners(point(from, top), point(to, bottom)));
                }
            };
            let mut left = begins;
            for (from, to) in within.iter().filter(|own| own.0 < ends && own.1 > begins) {
                add(left, *from);
                left = *to;
            }
            add(left, ends);
        }
    }
    ring
}

/// Stretches in order, those that meet as one.
fn joined(mut stretches: Vec<(Pixels, Pixels)>) -> Vec<(Pixels, Pixels)> {
    stretches.sort();
    stretches.dedup_by(|next, last| {
        let meet = next.0 <= last.1;
        if meet {
            last.1 = last.1.max(next.1);
        }
        meet
    });
    stretches
}

/// Paints a ring `width` wide around `bounds`, whose corners are rounded by `radius`, `offset` out
/// of it. It is measured from the edges as they are painted.
pub(super) fn ring_around(
    bounds: Bounds<Pixels>,
    radius: Pixels,
    offset: Pixels,
    width: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let around = offset + width;
    // Square corners stay so.
    let round = if radius > px(0.) {
        (radius + around).max(px(0.))
    } else {
        px(0.)
    };
    let corners = Corners::all(round);
    ring_with(bounds, corners, around, width, color, window);
}

/// Paints a ring that reaches `around` out of `bounds`, with `corners` of its own.
fn ring_with(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    around: Pixels,
    width: Pixels,
    color: Hsla,
    window: &mut Window,
) {
    let snapped = snapped(&bounds, window);
    let ring = Bounds::new(
        snapped.origin - point(around, around),
        snapped.size + size(around * 2., around * 2.),
    );
    window.paint_quad(PaintQuad {
        corner_radii: corners,
        border_widths: Edges::all(width),
        ..outline(ring, color, BorderStyle::Solid)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_ring_goes_around_lines_that_meet() {
        let line = |left: f32, top: f32, right: f32, bottom: f32| {
            Bounds::from_corners(point(px(left), px(top)), point(px(right), px(bottom)))
        };
        let ring = |lines: &[Bounds<Pixels>]| -> f32 {
            let pieces = around_all(lines, px(2.), px(2.));
            let area = |own: &Bounds<Pixels>| own.size.width.as_f32() * own.size.height.as_f32();
            pieces.iter().map(area).sum()
        };
        let alone = |wide: f32, high: f32| (wide + 8.) * (high + 8.) - (wide + 4.) * (high + 4.);
        let [first, second] = [line(600., 0., 700., 20.), line(0., 22., 60., 42.)];
        assert_eq!(ring(&[first]), alone(100., 20.));
        assert_eq!(ring(&[first, second]), alone(100., 20.) + alone(60., 20.));
        // Of two that meet, none goes between them.
        let [first, second] = [line(100., 0., 700., 20.), line(0., 22., 600., 42.)];
        let (around, within) = (2. * 608. * 28. - 508. * 6., 2. * 604. * 24. - 504. * 2.);
        assert_eq!(ring(&[first, second]), around - within);
    }
}
