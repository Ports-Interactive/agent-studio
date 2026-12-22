//! Motion as CSS gives it to 1.x (docs/DESIGN-SYSTEM.md, Motion is feedback): opacity, colors and
//! the press scale alone, so that nothing measured moves, and none at all where the system asks for
//! less motion.
use crate::look::{Curve, HasLook, mix};
use gpui_kit::{
    App, ElementId, Hsla, Window,
    base::motion::{Easing, Interpolate, Transition, TransitionId, transition},
};
use std::time::Duration;

/// CSS's `ease`.
pub const EASE: Curve = [0.25, 0.1, 0.25, 1.0];
/// CSS's `ease-in-out`.
pub const EASE_IN_OUT: Curve = [0.42, 0.0, 0.58, 1.0];

/// How far along a curve is once `share` of its time passed.
pub fn eased(curve: Curve, share: f32) -> f32 {
    easing(curve).sample(share)
}

pub fn easing([x1, y1, x2, y2]: Curve) -> Easing {
    Easing::cubic_bezier(x1, y1, x2, y2).unwrap_or(Easing::Linear)
}

/// A color on its way to another, mixed as CSS mixes the two.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shade(Hsla);

impl Interpolate for Shade {
    fn interpolate(&self, target: &Self, progress: f32) -> Self {
        Self(mix(self.0, target.0, progress))
    }
}

fn id(element: &ElementId, property: &'static str) -> TransitionId {
    ElementId::NamedChild(std::sync::Arc::new(element.clone()), property.into()).into()
}

/// `color` as a CSS transition of `property` shows it: on its way there from where it was, over
/// `--duration-fast`, as hover states are.
pub fn fading(
    element: &ElementId,
    property: &'static str,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let duration = cx.look().duration_fast;
    fading_over(element, property, color, duration, window, cx)
}

/// As `fading`, over `duration`.
pub fn fading_over(
    element: &ElementId,
    property: &'static str,
    color: Hsla,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let policy = Transition::new(duration).easing(easing(EASE));
    transition(id(element, property), Shade(color), policy, window, cx).0
}

/// `value` as a CSS transition of `property` shows it.
pub fn moving(
    element: &ElementId,
    property: &'static str,
    value: f32,
    duration: Duration,
    curve: Curve,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let policy = Transition::new(duration).easing(easing(curve));
    transition(id(element, property), value, policy, window, cx)
}

/// How far something that has just appeared has faded in, over `duration`, as an element with a
/// `fade-in` animation: it begins again once the element has been away.
pub fn entering(element: &ElementId, duration: Duration, window: &mut Window, cx: &mut App) -> f32 {
    let now = cx.background_executor().now();
    let began = window.use_keyed_state(id(element, "entering"), cx, |_, _| now);
    let passed = now.saturating_duration_since(*began.read(cx));
    if cx.reduce_motion() || passed >= duration {
        return 1.;
    }
    window.request_animation_frame();
    eased(EASE, passed.as_secs_f32() / duration.as_secs_f32())
}
