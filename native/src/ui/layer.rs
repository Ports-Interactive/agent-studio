//! Text on a layer of its own, as a browser draws it. Chromium gives one to what lies over the page,
//! and on a display of 150% or more to what scrolls, with everything the rounded corners around that
//! cut off: such a layer is not opaque, and text on it has gray edges where any other text has
//! ClearType's colored ones.
use super::Pass;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, TextRenderingMode, Window,
};

/// The scale of a display from which on Chromium gives what scrolls a layer.
const LAYERS: f32 = 1.5;

/// `child`, a card with something in it that scrolls, or something that lies over the page.
pub fn layered(child: impl IntoElement) -> Layered {
    Layered {
        child: child.into_any_element(),
        opaque: false,
    }
}

/// `child`, a bar that stays where it is over what scrolls beneath it: its layer is opaque, and text
/// on it has colored edges again.
pub fn opaque(child: impl IntoElement) -> Layered {
    Layered {
        opaque: true,
        ..layered(child)
    }
}

pub struct Layered {
    child: AnyElement,
    opaque: bool,
}

impl Element for Layered {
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
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mode = cx.text_rendering_mode();
        if self.opaque {
            cx.set_text_rendering_mode(TextRenderingMode::PlatformDefault);
        } else if window.scale_factor() >= LAYERS {
            cx.set_text_rendering_mode(TextRenderingMode::Grayscale);
        }
        self.child.paint(window, cx);
        cx.set_text_rendering_mode(mode);
    }
}
