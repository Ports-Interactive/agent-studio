//! The ring around a control the keyboard focused, as `:focus-visible` outlines every element: two
//! pixels of `--focus-ring`, two pixels out. It takes no room of its own.
use super::{Held, Pass, measure, name_of};
use crate::look::HasLook;
use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, FocusHandle,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels, Window,
    outline, point, px, size,
};

/// `child`, what `held` is of, with a ring while it holds the keyboard's focus.
pub fn ringed(child: impl IntoElement, held: &Held, radius: Pixels) -> Ringed {
    Ringed {
        child: child.into_any_element(),
        id: held.id.clone(),
        focus: held.focus.clone(),
        radius,
        offset: px(2.),
    }
}

pub struct Ringed {
    child: AnyElement,
    id: ElementId,
    focus: FocusHandle,
    radius: Pixels,
    offset: Pixels,
}

impl Ringed {
    /// How far out of the control the ring starts, or inside it below zero.
    pub fn offset(mut self, offset: Pixels) -> Self {
        self.offset = offset;
        self
    }
}

/// Whether what `focus` stands for shows that it has it: only after a key, as in a browser.
pub fn shows_focus(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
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
        if !shows_focus(&self.focus, window) {
            return;
        }
        let color = cx.look().focus_ring;
        ring_around(bounds, self.radius, self.offset, px(2.), color, window);
    }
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
    let snapped = Bounds::from_corners(
        bounds.origin.map(|value| window.pixel_snap(value)),
        bounds.bottom_right().map(|value| window.pixel_snap(value)),
    );
    let ring = Bounds::new(
        snapped.origin - point(around, around),
        snapped.size + size(around * 2., around * 2.),
    );
    window.paint_quad(PaintQuad {
        corner_radii: Corners::all((radius + around).max(px(0.))),
        border_widths: Edges::all(width),
        ..outline(ring, color, BorderStyle::Solid)
    });
}
