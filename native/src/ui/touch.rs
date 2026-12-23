//! What a control shows of being pointed at, pressed and focused, as CSS's `:hover`, `:active` and
//! `:focus-visible` have it.
use super::Pass;
use crate::{look::HasLook, motion::moving};
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, Element, ElementId, Entity, GlobalElementId,
    HitboxBehavior, InspectorElementId, IntoElement, LayoutId, MouseButton, MouseMoveEvent,
    ParentElement, Pixels, Point, StatefulInteractiveElement, Styled, Window, canvas,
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

/// What keeps how the pointer touches something.
pub trait Touching {
    fn touch(&self) -> &Entity<Touch>;

    /// Whether what it is of can be used now.
    fn is_usable(&self) -> bool {
        true
    }
}

impl Touching for Entity<Touch> {
    fn touch(&self) -> &Entity<Touch> {
        self
    }
}

pub trait Touchable: StatefulInteractiveElement + ParentElement + Sized {
    /// Keeps `of` as the pointer comes, goes and presses here. Whether it is here is asked of
    /// each frame, so that what a dialog covers or a list scrolls away under a still pointer lets
    /// go of it. A control that cannot be used now is told to be disabled.
    fn touches(self, of: &impl Touching) -> Self {
        let touch = of.touch();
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
        self.aria_disabled(!of.is_usable())
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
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

/// `child` drawn `scale` times its size now, for what works its scale out by itself.
pub fn at_scale(scale: f32, child: impl IntoElement) -> Scaled {
    Scaled {
        scale,
        child: child.into_any_element(),
    }
}

pub struct Scaled {
    scale: f32,
    child: AnyElement,
}

impl Scaled {
    /// How far it is moved while it is scaled: to the device pixel nearest to its corner, from which
    /// a browser draws all of an element it transforms.
    fn nudge(&self, bounds: Bounds<Pixels>, window: &Window) -> Point<Pixels> {
        match (self.scale - 1.0).abs() < 1e-4 {
            true => Point::default(),
            false => window.pixel_snap_point(bounds.origin) - bounds.origin,
        }
    }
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
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let nudge = self.nudge(bounds, window);
        window.with_element_offset(nudge, |window| self.child.prepaint(window, cx));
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
        let middle = bounds.center() + self.nudge(bounds, window);
        let child = &mut self.child;
        window.with_scale(middle, self.scale, |window| child.paint(window, cx));
    }
}
