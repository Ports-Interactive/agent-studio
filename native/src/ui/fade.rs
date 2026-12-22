//! Opacity as CSS has it: an element fades as one picture, and not each of its parts by itself.
use super::Pass;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window, px,
};

/// `child` at `opacity`.
pub fn faded(child: impl IntoElement, opacity: f32) -> Faded {
    Faded {
        child: child.into_any_element(),
        opacity,
        around: px(8.),
    }
}

pub struct Faded {
    child: AnyElement,
    opacity: f32,
    around: Pixels,
}

impl Faded {
    /// How far what it draws reaches out of its box, as a large shadow does: 8px unless told.
    pub fn reaching(mut self, around: Pixels) -> Self {
        self.around = around;
        self
    }
}

impl Element for Faded {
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
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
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
        let child = &mut self.child;
        let reach = bounds.dilate(self.around);
        window.with_group_opacity(self.opacity, reach, |window| child.paint(window, cx));
    }
}
