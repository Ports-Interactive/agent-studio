//! An edge between two parts: drag it, press it twice to go back, or move it with the arrows. A whole
//! drag is one step of Undo (`look::begin`).
use super::{El, el};
use crate::look;
use gpui_kit::{
    App, Bounds, CursorStyle, DispatchPhase, Entity, HitboxBehavior, InteractiveElement as _,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas,
};
use std::rc::Rc;

/// How far it is dragged before it moves.
const FIRM: f32 = 3.;

type Put = Rc<dyn Fn(f32, &mut App)>;
type Shut = Rc<dyn Fn(f32, &mut App) -> bool>;

pub struct Grip {
    of: SharedString,
    at: f32,
    low: f32,
    high: f32,
    first: f32,
    flip: bool,
    flat: bool,
    put: Put,
    shut: Option<Shut>,
}

/// The edge of what is called `of`, `at` long now and between `low` and `high` at most, `first` by
/// itself. `put` makes it as long as it is told.
pub fn grip(
    of: impl Into<SharedString>,
    at: f32,
    [low, high]: [f32; 2],
    first: f32,
    put: impl Fn(f32, &mut App) + 'static,
) -> Grip {
    Grip {
        of: of.into(),
        at,
        low,
        high,
        first,
        flip: false,
        flat: false,
        put: Rc::new(put),
        shut: None,
    }
}

/// An edge that is held.
#[derive(Clone, Copy, Default)]
struct Held {
    /// Where the pointer took it, and how long what it is of was.
    from: Option<(Pixels, f32)>,
    moved: bool,
    /// It was pressed last, and let go of where it was.
    pressed: bool,
}

/// Its button came up, which `pressed` it or dragged it.
fn lets_go(held: &Entity<Held>, pressed: bool, cx: &mut App) {
    held.update(cx, |own, cx| {
        *own = Held {
            pressed,
            ..Held::default()
        };
        cx.notify();
    });
    look::let_go(cx);
}

/// Whether the one of `of` is held now, which may lie where nothing of it shows for that long.
pub fn grip_held(of: &str, window: &mut Window, cx: &mut App) -> bool {
    let name = SharedString::from(format!("grip/{of}"));
    let held = window.use_keyed_state(name, cx, |_, _| Held::default());
    held.read(cx).from.is_some()
}

impl Grip {
    /// What it is of gets longer to the left, or upwards.
    pub fn flip(mut self, flip: bool) -> Self {
        self.flip = flip;
        self
    }

    /// It lies across, between two parts one above the other.
    pub fn flat(mut self, flat: bool) -> Self {
        self.flat = flat;
        self
    }

    /// Asked how long it would be before it is made so: answers whether that did something else, as
    /// folding it away.
    pub fn shut(mut self, shut: impl Fn(f32, &mut App) -> bool + 'static) -> Self {
        self.shut = Some(Rc::new(shut));
        self
    }

    pub fn draw(self, window: &mut Window, cx: &mut App) -> El {
        let name = SharedString::from(format!("grip/{}", self.of));
        let held = window.use_keyed_state(name.clone(), cx, |_, _| Held::default());
        let flat = self.flat;
        let along = move |at: gpui_kit::Point<Pixels>| if flat { at.y } else { at.x };
        let sign = if self.flip { -1. } else { 1. };
        let (at, low, high, first) = (self.at, self.low, self.high.max(self.low), self.first);
        let (put, shut, back) = (self.put.clone(), self.shut.clone(), self.put.clone());
        let state = held.clone();
        let drags = canvas(
            |bounds: Bounds<Pixels>, window, _| {
                window.insert_hitbox(bounds, HitboxBehavior::BlockMouse)
            },
            move |_, hitbox, window, cx| {
                let holds = state.read(cx).from.is_some();
                let cursor = match flat {
                    true => CursorStyle::ResizeUpDown,
                    false => CursorStyle::ResizeLeftRight,
                };
                match holds {
                    true => window.set_window_cursor_style(cursor),
                    false => window.set_cursor_style(cursor, &hitbox),
                }
                // Heard always, and not as it is held alone: a press, where it goes from there and the release
                // may all come before the next frame.
                let (own, area) = (state.clone(), hitbox.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if !area.is_hovered(window) {
                        // A press elsewhere lies between two of its own.
                        if phase.capture() && own.read(cx).pressed {
                            own.update(cx, |own, _| own.pressed = false);
                        }
                        return;
                    }
                    if !phase.bubble() || event.button != MouseButton::Left {
                        return;
                    }
                    cx.stop_propagation();
                    window.prevent_default();
                    look::begin(cx);
                    own.update(cx, |own, cx| {
                        own.from = Some((along(event.position), at));
                        own.moved = false;
                        cx.notify();
                    });
                });
                let own = state.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    let Held { from, moved, .. } = *own.read(cx);
                    let Some((from, was)) = from.filter(|_| phase == DispatchPhase::Capture) else {
                        return;
                    };
                    if event.pressed_button != Some(MouseButton::Left) {
                        // It was let go of where nobody told of it.
                        return lets_go(&own, false, cx);
                    }
                    cx.stop_propagation();
                    let by = (along(event.position) - from).as_f32() * sign;
                    if !moved && by.abs() < FIRM {
                        return;
                    }
                    own.update(cx, |own, _| own.moved = true);
                    let want = was + by;
                    if shut.as_ref().is_some_and(|shut| shut(want, cx)) {
                        return;
                    }
                    put(want.clamp(low, high).round(), cx);
                });
                let own = state.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    let Held {
                        from,
                        moved,
                        pressed,
                    } = *own.read(cx);
                    let is_own = phase == DispatchPhase::Capture && from.is_some();
                    if !is_own || event.button != MouseButton::Left {
                        return;
                    }
                    let is_press = !moved && hitbox.is_hovered(window);
                    let twice = is_press && pressed && event.click_count >= 2;
                    if twice {
                        back(first, cx);
                    }
                    lets_go(&own, is_press && !twice, cx);
                });
            },
        )
        .absolute()
        .inset_0();
        let keyed = self.put;
        el("div.grip")
            .class_if(flat, "flat")
            .class_if(held.read(cx).from.is_some(), "held")
            .key(name)
            .role("separator")
            .tab(true)
            .says(format!("Width of the {}", self.of))
            .title("Drag, or double click to go back")
            .aria_numeric_value(f64::from(at))
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                let way = match key.key.as_str() {
                    "left" | "up" => -1.,
                    "right" | "down" => 1.,
                    "enter" => {
                        look::begin(cx);
                        keyed(first, cx);
                        look::let_go(cx);
                        return cx.stop_propagation();
                    }
                    _ => return,
                };
                let far = if key.modifiers.shift { 50. } else { 10. };
                look::begin(cx);
                keyed((at + way * sign * far).clamp(low, high), cx);
                look::let_go(cx);
                cx.stop_propagation();
            })
            .still(drags)
    }
}
