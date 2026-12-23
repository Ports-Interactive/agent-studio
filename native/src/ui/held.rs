//! What a control keeps from frame to frame: how the pointer touches it, and its place for the
//! keyboard.
use super::{Touch, Touching, touch};
use gpui_kit::{App, ElementId, Entity, FocusHandle, SharedString, Window};
use std::sync::Arc;

/// How the pointer touches a control, and whether that can be used.
pub struct HeldTouch {
    touch: Entity<Touch>,
    usable: bool,
}

impl Touching for HeldTouch {
    fn touch(&self) -> &Entity<Touch> {
        &self.touch
    }

    fn is_usable(&self) -> bool {
        self.usable
    }
}

pub struct Held {
    pub id: ElementId,
    pub touch: HeldTouch,
    pub focus: FocusHandle,
    now: Touch,
}

impl Held {
    /// What the control `id` keeps; one that cannot be used shows neither hover nor press, and what
    /// `touches` it says so to assistive technology.
    pub fn new(
        id: impl Into<ElementId>,
        given: Option<&FocusHandle>,
        usable: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let id = id.into();
        let touched = touch(&id, window, cx);
        let focus = match given {
            Some(focus) => focus.clone(),
            None => {
                let kept =
                    window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle());
                kept.read(cx).clone()
            }
        };
        let now = if usable {
            *touched.read(cx)
        } else {
            Touch::default()
        };
        Self {
            id,
            touch: HeldTouch {
                touch: touched,
                usable,
            },
            focus,
            now,
        }
    }

    pub fn hovered(&self) -> bool {
        self.now.hovered
    }

    pub fn pressed(&self) -> bool {
        self.now.pressed && self.now.hovered
    }
}

/// The id of a part of `id`.
pub fn part(id: &ElementId, name: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), name.into())
}
