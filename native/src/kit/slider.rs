//! A slider: a share of its way that is dragged, pressed or moved with the arrows, and what follows the
//! pointer while something is held. A whole drag is one step of Undo (`look::begin`).
use super::{El, el};
use crate::look;
use gpui_kit::{
    App, Bounds, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, px,
};
use std::{cell::Cell, rc::Rc};

/// Hears where the pointer goes, wherever that is, and that it let go: for as long as it is drawn. It lies over all of
/// what holds it, whose own size cuts what stands beyond that, and takes nothing of the pointer from it.
pub fn follows(
    moves: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    ends: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() {
                    moves(event.position, window, cx);
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                if phase.capture() {
                    ends(window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The value a key moves to, as a page's slider does.
fn after(key: &str, value: f64, [least, most, step]: [f64; 3]) -> Option<f64> {
    let page = ((most - least) / 10.).max(step);
    let to = match key {
        "left" | "down" => value - step,
        "right" | "up" => value + step,
        "pagedown" => value - page,
        "pageup" => value + page,
        "home" => least,
        "end" => most,
        _ => return None,
    };
    Some(stepped(to, [least, most, step]))
}

fn stepped(value: f64, [least, most, step]: [f64; 3]) -> f64 {
    let steps = ((value - least) / step).round();
    // No more digits than the step has.
    let to = ((least + steps * step) * 1000.).round() / 1000.;
    to.clamp(least, most)
}

/// How wide its thumb is, whose middle stands on the value.
const THUMB: f32 = 16.;

/// The slider of `label` at `value` between the least and the most, on its steps. `put` is told each value
/// it is moved to, between `look::begin` and `look::let_go`.
pub fn slider(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: f64,
    range: [f64; 3],
    put: impl Fn(f64, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let id = id.into();
    let held = window.use_keyed_state(SharedString::from(format!("held {id}")), cx, |_, _| false);
    let [least, most, _] = range;
    let share = ((value - least) / (most - least)).clamp(0., 1.);
    let lies: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let put = Rc::new(put);
    let puts = {
        let (lies, put) = (lies.clone(), put.clone());
        move |at: Pixels, cx: &mut App| {
            let own = lies.get();
            let way = (own.size.width - px(THUMB)).as_f32().max(1.);
            let share = ((at - own.left()).as_f32() - THUMB / 2.) / way;
            let to = least + f64::from(share.clamp(0., 1.)) * (most - least);
            put(stepped(to, range), cx);
        }
    };
    let own = lies.clone();
    let (begins, presses) = (held.clone(), puts.clone());
    let whole = el("input")
        .attr("type", "range")
        .key(id)
        .role("slider")
        .says(label)
        .tab(true)
        .own("--at", format!("{}%", share * 100.))
        .thumb(share as f32)
        .aria_numeric_value(value)
        .lies(move |bounds, _, _| own.set(bounds))
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            look::begin(cx);
            begins.update(cx, |held, cx| {
                *held = true;
                cx.notify();
            });
            presses(event.position.x, cx);
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if let Some(to) = after(&event.keystroke.key, value, range) {
                look::begin(cx);
                put(to, cx);
                look::let_go(cx);
                cx.stop_propagation();
            }
        });
    if !*held.read(cx) {
        return whole;
    }
    whole.still(follows(
        move |at, _, cx| puts(at.x, cx),
        move |_, cx| {
            held.update(cx, |held, cx| {
                *held = false;
                cx.notify();
            });
            look::let_go(cx);
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_stands_on_its_steps() {
        let sizes = [11., 17., 0.5];
        assert_eq!(stepped(13.26, sizes), 13.5);
        assert_eq!(after("right", 13., sizes), Some(13.5));
        assert_eq!(after("end", 13., sizes), Some(17.));
        assert_eq!(after("pagedown", 11.5, sizes), Some(11.));
        assert_eq!(after("a", 13., sizes), None);
        assert_eq!(after("right", 1.65, [1.2, 2.4, 0.05]), Some(1.7));
    }
}
