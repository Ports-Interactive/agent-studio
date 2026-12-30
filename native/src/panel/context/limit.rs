//! The line a chat is compacted at by itself, to be taken and moved on the picture of its context (4B of the
//! ways drawn on 2026-12-28). It moves as it is dragged, and the chat has it once it is let go of.
use super::super::{Of, Side};
use crate::{
    kit::{self, El, el, tokens},
    model::HasModel,
    usage::panel::{Line, compact_at},
};
use gpui_kit::{
    App, Bounds, CursorStyle, DispatchPhase, Entity, HitboxBehavior, InteractiveElement as _,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, canvas, px,
};
use std::{cell::Cell, rc::Rc};

/// Where something lies in the window as it was laid out last.
pub type Lies = Rc<Cell<Bounds<Pixels>>>;

/// The chat whose line the pointer holds.
type Held = Option<SharedString>;

/// Where the line of a chat is dragged to, and the size that is for its agent.
#[derive(Clone)]
pub struct Drag {
    of: SharedString,
    at: f64,
    size: Option<u64>,
    /// What has it held: once that is drawn no more, as with another chat in its place, nobody holds it.
    by: WeakEntity<Held>,
}

impl Drag {
    /// Whether the line of `chat` is held.
    fn holds(&self, chat: &SharedString, cx: &App) -> bool {
        let held = self.by.upgrade();
        self.of == *chat && held.is_some_and(|held| held.read(cx).as_ref() == Some(chat))
    }
}

/// Where the line stands now: where it is dragged to, or where the chat has it.
pub fn stands(of: &Of, limit: &Line, cx: &App) -> f64 {
    let dragged = of.side.read(cx).context.limit.as_ref();
    let dragged = dragged.filter(|own| own.holds(&of.id, cx));
    dragged.map_or(limit.at, |own| own.at)
}

/// What takes the line along the picture that lies at `lies`, whose height, or width where it lies `flat`, is
/// `room` tokens.
pub fn handle(
    of: &Of,
    limit: Line,
    room: f64,
    (lies, flat): (Lies, bool),
    window: &mut Window,
    cx: &mut App,
) -> El {
    let at = stands(of, &limit, cx);
    let name = if flat {
        "context/limit/flat"
    } else {
        "context/limit"
    };
    let held = window.use_keyed_state(name, cx, |_, _| Held::None);
    let share = (at / room.max(1.)).clamp(0., 1.) * 100.;
    let style = match flat {
        true => format!("left:{share}%"),
        false => format!("top:{}%", 100. - share),
    };
    let to = move |place: Point<Pixels>| {
        let own = lies.get();
        let share = match flat {
            true => (place.x - own.left()).as_f32() / own.size.width.as_f32().max(1.),
            false => 1. - (place.y - own.top()).as_f32() / own.size.height.as_f32().max(1.),
        };
        f64::from(share) * room
    };
    let (side, id, by) = (of.side.clone(), of.id.clone(), held.downgrade());
    let puts = move |to: f64, cx: &mut App| {
        let (at, size) = limit.moved(to);
        let was = side.read(cx).context.limit.as_ref();
        if was.is_none_or(|was| was.of != id || (was.at, was.size) != (at, size)) {
            let (of, by) = (id.clone(), by.clone());
            let own = Drag { of, at, size, by };
            Side::change(&side, cx, |side| side.context.limit = Some(own));
        }
    };
    let (side, id) = (of.side.clone(), of.id.clone());
    let ends = move |tells: bool, cx: &mut App| {
        let own = Side::change(&side, cx, |side| side.context.limit.take());
        // One that is let go of where it was changes nothing, nor does that of a chat its reader left, whose picture
        // may stand until the next one shows.
        let own = own.filter(|own| own.of == id && own.at != limit.at);
        let is_here = cx.model().nav.read(cx).of_chat() == Some(&id);
        let Some(own) = own.filter(|_| is_here) else {
            return;
        };
        compact_at(own.size, cx);
        if tells {
            kit::tell(says(own.at, own.size), cx);
        }
    };
    let begins = of.side.clone();
    let (put, end) = (Rc::new(puts), Rc::new(ends));
    let (keyed, done, id) = (put.clone(), end.clone(), of.id.clone());
    let drags = canvas(
        |bounds: Bounds<Pixels>, window, _| {
            window.insert_hitbox(bounds, HitboxBehavior::BlockMouse)
        },
        move |_, hitbox, window, cx| {
            let cursor = match flat {
                true => CursorStyle::ResizeLeftRight,
                false => CursorStyle::ResizeUpDown,
            };
            match held.read(cx) {
                Some(_) => window.set_window_cursor_style(cursor),
                None => window.set_cursor_style(cursor, &hitbox),
            }
            // Heard always: a press, where it goes from there and the release may all come before the next frame.
            let (own, area, chat) = (held.clone(), hitbox.clone(), id.clone());
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                let is_own = phase.bubble() && event.button == MouseButton::Left;
                if is_own && area.is_hovered(window) {
                    cx.stop_propagation();
                    window.prevent_default();
                    // Where it was taken to before nobody let go of it is no place it is let go of now.
                    if begins.read(cx).context.limit.is_some() {
                        Side::change(&begins, cx, |side| side.context.limit = None);
                    }
                    own.update(cx, |held, cx| {
                        *held = Some(chat.clone());
                        cx.notify();
                    });
                }
            });
            let own = held.clone();
            let ends = end.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                let held = own.read(cx).clone();
                let Some(held) = held.filter(|_| phase == DispatchPhase::Capture) else {
                    return;
                };
                cx.stop_propagation();
                match held == id && event.pressed_button == Some(MouseButton::Left) {
                    true => put(to(event.position), cx),
                    // It was let go of where nobody told of it, or its chat went meanwhile.
                    false => lets_go(&own, &*ends, cx),
                }
            });
            let own = held.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                let is_own = phase == DispatchPhase::Capture && event.button == MouseButton::Left;
                if is_own && own.read(cx).is_some() {
                    lets_go(&own, &*end, cx);
                }
            });
        },
    );
    el("div.ct-limit")
        .class(if flat { "x" } else { "y" })
        .key(name)
        .style(style)
        .role("slider")
        .says(format!("Compacts at {}", tokens(at)))
        .title(format!("Compacts at {}", tokens(at)))
        .may_cover("It stands on the chart at the size it is of, and is dragged there")
        .tab(true)
        .aria_numeric_value(at)
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let by = match event.keystroke.key.as_str() {
                "left" | "down" => -1.,
                "right" | "up" => 1.,
                "pagedown" => -10.,
                "pageup" => 10.,
                _ => return,
            };
            keyed(at + by * limit.step(), cx);
            done(false, cx);
            cx.stop_propagation();
        })
        .child(el("i"))
        .still(drags.absolute().inset(px(0.)))
}

fn lets_go(held: &Entity<Held>, ends: &dyn Fn(bool, &mut App), cx: &mut App) {
    held.update(cx, |held, cx| {
        *held = None;
        cx.notify();
    });
    ends(true, cx);
}

fn says(at: f64, size: Option<u64>) -> String {
    match size {
        Some(_) => format!("This chat compacts at {}.", tokens(at)),
        None => "This chat compacts by itself, as before.".into(),
    }
}
