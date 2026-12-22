//! What a control shows of being pointed at, pressed and focused, as CSS's `:hover`, `:active` and
//! `:focus-visible` have it.
use super::Pass;
use crate::{look::HasLook, motion::moving};
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, Element, ElementId, Entity, GlobalElementId,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseMoveEvent,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, Window, canvas,
};

/// What the pointer does to a control.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hovered: bool,
    pub pressed: bool,
}

/// The state of the control `id`, kept from frame to frame while it is drawn.
pub fn touch(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<Touch> {
    window.use_keyed_state((id.clone(), "touch"), cx, |_, _| Touch::default())
}

fn set(touch: &Entity<Touch>, cx: &mut App, change: impl FnOnce(&mut Touch)) {
    let mut next = *touch.read(cx);
    change(&mut next);
    if next != *touch.read(cx) {
        touch.update(cx, |touch, cx| {
            *touch = next;
            cx.notify();
        });
    }
}

pub trait Touchable: StatefulInteractiveElement + ParentElement + Sized {
    /// Keeps `touch` as the pointer comes, goes and presses here. Whether it is here is asked of
    /// each frame, so that what a dialog covers or a list scrolls away under a still pointer lets
    /// go of it.
    fn touches(self, touch: &Entity<Touch>) -> Self {
        let (hover, press, release, out) =
            (touch.clone(), touch.clone(), touch.clone(), touch.clone());
        let hovering = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                let follow = move |window: &mut Window, cx: &mut App| {
                    let hovered = hitbox.is_hovered(window);
                    if hover.read(cx).hovered != hovered {
                        let hover = hover.clone();
                        window.defer(cx, move |_, cx| {
                            set(&hover, cx, |touch| touch.hovered = hovered)
                        });
                    }
                };
                follow(window, cx);
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        follow(window, cx);
                    }
                });
            },
        );
        self.on_mouse_down(MouseButton::Left, move |_, _, cx| {
            set(&press, cx, |touch| touch.pressed = true)
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            set(&release, cx, |touch| touch.pressed = false)
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            set(&out, cx, |touch| touch.pressed = false)
        })
        .child(hovering.absolute().inset_0())
    }
}

impl<E: StatefulInteractiveElement + ParentElement> Touchable for E {}

/// `child` drawn `scale` times its size about its middle, in the same place and as large to the
/// pointer: how a compact button gives while it is pressed, over `--duration-fast`.
pub fn scaled(
    id: &ElementId,
    scale: f32,
    child: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> Scaled {
    let look = cx.look();
    let still = cx.reduce_motion();
    let scale = if still { 1.0 } else { scale };
    Scaled {
        scale: moving(
            id,
            "scale",
            scale,
            look.duration_fast,
            look.ease_out,
            window,
            cx,
        ),
        child: child.into_any_element(),
    }
}

pub struct Scaled {
    scale: f32,
    child: AnyElement,
}

impl Element for Scaled {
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
        if (self.scale - 1.0).abs() < 1e-4 {
            return self.child.paint(window, cx);
        }
        let child = &mut self.child;
        window.with_scale(bounds.center(), self.scale, |window| {
            child.paint(window, cx)
        });
    }
}
