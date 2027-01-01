//! Motion as CSS gives it to 1.x (docs/standards/design-system.md): opacity, colors and
//! the press scale alone, so that nothing measured moves, and none at all where the system asks for
//! less motion.
use crate::look::{Curve, HasLook, crosses_since, mix};
use gpui_kit::{
    App, ElementId, Hsla, Window,
    base::motion::{Easing, Interpolate, Transition, TransitionId, transition},
};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// CSS's `ease`.
pub const EASE: Curve = [0.25, 0.1, 0.25, 1.0];

/// How far along a curve is once `share` of its time passed.
pub fn eased(curve: Curve, share: f32) -> f32 {
    easing(curve).sample(share)
}

pub fn easing([x1, y1, x2, y2]: Curve) -> Easing {
    Easing::cubic_bezier(x1, y1, x2, y2).unwrap_or(Easing::Linear)
}

/// What turns from one state to another in a picture that paints itself, as its lights do.
pub struct Turns<T> {
    before: Cell<Option<T>>,
    now: Cell<Option<T>>,
    /// Since when it is on its way there.
    turned: Cell<Option<Instant>>,
}

impl<T> Default for Turns<T> {
    fn default() -> Self {
        Self {
            before: Cell::new(None),
            now: Cell::new(None),
            turned: Cell::new(None),
        }
    }
}

impl<T: Copy + PartialEq> Turns<T> {
    /// How far it is on its way to `now`, which takes so `long`, and from what. The window is drawn again until it is there.
    pub fn to(&self, now: T, long: Duration, window: &mut Window, cx: &App) -> (f32, T) {
        let clock = cx.background_executor().now();
        if self.now.get() != Some(now) {
            self.before.set(self.now.get());
            self.now.set(Some(now));
            self.turned.set(Some(clock));
        }
        let from = self.before.get().unwrap_or(now);
        let turned = self.turned.get();
        let since = turned.map_or(long, |turned| clock.saturating_duration_since(turned));
        if cx.reduce_motion() || since >= long || from == now {
            return (1., now);
        }
        window.request_animation_frame();
        let along = since.as_secs_f32() / long.as_secs_f32();
        // As `ease` has it, near enough.
        (1. - (1. - along).powi(3), from)
    }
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
    if let Some(since) = crosses_since(cx) {
        return crossing(element, property, color, duration, since, window, cx);
    }
    let policy = Transition::new(duration).easing(easing(EASE));
    transition(id(element, property), Shade(color), policy, window, cx).0
}

/// The same while the theme crosses over, which moves every color with each frame. It goes one way, on
/// from what it was as that began, where a new one with each frame would never get there.
fn crossing(
    element: &ElementId,
    property: &'static str,
    color: Hsla,
    duration: Duration,
    since: Instant,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let own = id(element, property);
    let key = ElementId::NamedChild(
        std::sync::Arc::new(element.clone()),
        format!("{property} crossing").into(),
    );
    let share = cx.background_executor().now() - since;
    let share = share.as_secs_f32() / duration.as_secs_f32().max(f32::EPSILON);
    let began = window.use_keyed_state(key, cx, |_, _| None::<(Instant, Hsla)>);
    let known = began.read(cx).filter(|(at, _)| *at == since);
    let from = known.map(|(_, from)| from).unwrap_or_else(|| {
        let policy = Transition::new(duration).easing(easing(EASE));
        let from = transition(own.clone(), Shade(color), policy, window, cx).0;
        began.update(cx, |began, _| *began = Some((since, from)));
        from
    });
    // What it goes on from once the theme is there.
    transition(
        own,
        Shade(color),
        Transition::new(Duration::ZERO),
        window,
        cx,
    );
    mix(from, color, eased(EASE, share.min(1.)))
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
    arriving(element, duration, EASE, window, cx)
}

/// As `entering`, along `curve`.
pub fn arriving(
    element: &ElementId,
    duration: Duration,
    curve: Curve,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let now = cx.background_executor().now();
    let began = window.use_keyed_state(id(element, "entering"), cx, |_, _| now);
    let passed = now.saturating_duration_since(*began.read(cx));
    if cx.reduce_motion() || passed >= duration {
        return 1.;
    }
    window.request_animation_frame();
    eased(curve, passed.as_secs_f32() / duration.as_secs_f32())
}
