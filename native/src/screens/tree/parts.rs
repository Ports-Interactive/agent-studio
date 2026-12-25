//! What the rows of the list are made of: what is drawn over the others while it moves, and what notes
//! where each stands.
use super::Laid;
use crate::{
    kit::{Child, El, el},
    ui::Pass,
};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Window,
};
use std::{cell::RefCell, rc::Rc};

/// Notes where `own` stands, each time it is laid out: its bounds, and what of them is in sight.
pub fn noted(
    own: El,
    laid: &Rc<RefCell<Laid>>,
    note: impl Fn(&mut Laid, Bounds<Pixels>, Bounds<Pixels>) + 'static,
) -> El {
    let laid = laid.clone();
    own.lies(move |bounds, window, _| {
        let sight = bounds.intersect(&window.content_mask().bounds);
        note(&mut laid.borrow_mut(), bounds, sight);
    })
}

/// `own` drawn `by` from its place over the rest of the list, which stays as if it were there.
pub fn lifted(own: El, by: Point<Pixels>) -> Child {
    let child = Some(el("div").child(own).into_any_element());
    Child::Any(Lifted { child, by }.into_any_element())
}

struct Lifted {
    child: Option<AnyElement>,
    by: Point<Pixels>,
}

impl Element for Lifted {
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
        let child = self.child.as_mut().expect("it is laid out once");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        if let Some(child) = self.child.take() {
            let (at, within) = (window.element_offset() + self.by, window.content_mask());
            window.defer_draw(child, at, 0, Some(within));
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}
