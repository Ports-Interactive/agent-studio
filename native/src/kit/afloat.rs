//! What stands over the window where something else is, as a menu does at its button: laid out by its
//! sheet with all of the window's room, then put where that has it once its size is known.
use super::{Child, El};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Size, Style, Window, point, px, relative,
};

/// Where something `own` large goes in a window `whole` large.
pub type Placing = Box<dyn FnOnce(Size<Pixels>, Size<Pixels>) -> Point<Pixels>>;

pub struct Afloat {
    child: AnyElement,
    placing: Option<Placing>,
}

/// `child` where `placing` puts it, by its corner.
pub fn afloat(
    child: El,
    placing: impl FnOnce(Size<Pixels>, Size<Pixels>) -> Point<Pixels> + 'static,
) -> Child {
    let afloat = Afloat {
        child: child.into_any_element(),
        placing: Some(Box::new(placing)),
    };
    Child::Any(afloat.into_any_element())
}

impl Element for Afloat {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let mut style = Style {
            position: gpui_kit::Position::Absolute,
            ..Style::default()
        };
        style.inset.top = px(0.).into();
        style.inset.left = px(0.).into();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let own = window.layout_bounds(*child);
        let to = match self.placing.take() {
            Some(placing) => placing(own.size, bounds.size),
            None => point(px(0.), px(0.)),
        };
        // On whole pixels of the display, as everything beside it.
        let by = window.pixel_snap_point(bounds.origin + to - own.origin);
        window.with_element_offset(by, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut LayoutId,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}
