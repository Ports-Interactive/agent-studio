//! What every field has beside its text, wherever it is drawn: it says to assistive technology that it
//! cannot be used, which Kit's text does not, and takes text another program drags over it, as a
//! browser's do.
use super::Pass;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, Entity, ExternalText, Focusable, GlobalElementId,
    InspectorElementId, InteractiveElement, IntoElement, LayoutId, Pixels, Point, Window,
    base::input::{InputBaseState, InputModeKind},
};

/// `child`, a field, told as disabled where it `is`.
pub fn told_disabled(is: bool, child: impl IntoElement) -> ToldDisabled {
    ToldDisabled {
        is,
        child: child.into_any_element(),
    }
}

pub struct ToldDisabled {
    is: bool,
    child: AnyElement,
}

impl Element for ToldDisabled {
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
        let child = &mut self.child;
        window.with_a11y_disabled(self.is, |window| {
            child.prepaint(window, cx);
        });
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
        self.child.paint(window, cx);
    }
}

/// Puts text that was dropped in `field` where it was dropped, or where its caret is, and chooses it,
/// as a browser does.
pub fn drop_text<M: InputModeKind>(
    field: &Entity<InputBaseState<M>>,
    text: &ExternalText,
    at: Option<Point<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) {
    field.focus_handle(cx).focus(window, cx);
    field.update(cx, |field, cx| {
        if let Some(at) = at {
            let (to, _) = field.index_for_mouse_position(at);
            field.set_selected_range(to..to, cx);
        }
        let from = field.cursor();
        // Each line of it is a word more in a field of one.
        let text = match M::MULTI_LINE {
            true => text.0.clone(),
            false => text.0.replace(['\r', '\n'], " ").into(),
        };
        field.insert(text, window, cx);
        field.set_selected_range(from..field.cursor(), cx);
    });
}

pub trait TakesText: InteractiveElement + Sized {
    /// Takes text that is dropped here into `field`, where that can be written in.
    fn takes_text<M: InputModeKind>(self, field: &Entity<InputBaseState<M>>) -> Self {
        let (asked, takes) = (field.clone(), field.clone());
        self.can_drop(move |_, _, cx| asked.read(cx).is_editable())
            .on_drop(move |text: &ExternalText, window, cx| {
                drop_text(&takes, text, Some(window.mouse_position()), window, cx);
            })
    }
}

impl<E: InteractiveElement> TakesText for E {}
