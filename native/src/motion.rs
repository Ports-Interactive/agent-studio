//! Motion as CSS gives it to 1.x (docs/DESIGN-SYSTEM.md, Motion is feedback): opacity, colors and
//! the press scale alone, so that nothing measured moves, and none at all where the system asks for
//! less motion.
use crate::look::{Curve, HasLook, crosses_since, mix};
use gpui_kit::{
    App, ElementId, Hsla, Window,
    base::motion::{Easing, Interpolate, Transition, TransitionId, transition},
};
use std::time::{Duration, Instant};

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
    if let Some(since) = crosses_since(cx) {
        return crossing(element, property, color, duration, since, window, cx);
    }
    let policy = Transition::new(duration).easing(easing(EASE));
    transition(id(element, property), Shade(color), policy, window, cx).0
}

/// `color`, which changes at once, but for the theme crossing over: it goes there with every other
/// color then.
pub fn crossing_over(
    element: &ElementId,
    property: &'static str,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    if let Some(since) = crosses_since(cx) {
        let duration = cx.look().duration_slow;
        return crossing(element, property, color, duration, since, window, cx);
    }
    let at_once = Transition::new(Duration::ZERO);
    transition(id(element, property), Shade(color), at_once, window, cx).0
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

pub use self::arriving as entering_by;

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

/// How often something that pulses is drawn again: often enough for so slow a change.
const PULSES: Duration = Duration::from_millis(50);

/// How much shows of something that pulses once each `period` while it goes on, as the sheet's
/// `pulse` has it: from 45% to all of it and back.
pub fn pulsing(element: &ElementId, period: Duration, window: &mut Window, cx: &mut App) -> f32 {
    if cx.reduce_motion() {
        return 1.;
    }
    let began = window.use_keyed_state(id(element, "pulsing"), cx, |_, cx| {
        cx.spawn(async move |began, cx| {
            loop {
                cx.background_executor().timer(PULSES).await;
                if began.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.background_executor().now()
    });
    let passed = cx.background_executor().now() - *began.read(cx);
    let half = passed.as_secs_f32() / period.as_secs_f32() % 1. * 2.;
    let share = if half < 1. {
        eased(EASE_IN_OUT, half)
    } else {
        1. - eased(EASE_IN_OUT, half - 1.)
    };
    0.45 + 0.55 * share
}
