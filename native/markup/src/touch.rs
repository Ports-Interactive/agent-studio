//! What the pointer and the keyboard do to elements whose look goes by that (`:hover`, `:active`,
//! `:focus`), kept from frame to frame for as long as an element is there.
use crate::{css::Asks, select::States};
use gpui_kit::{
    App, Bounds, DispatchPhase, ElementId, FocusHandle, Hitbox, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Window,
};
use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};

#[derive(Default)]
pub struct Touched {
    hovered: Cell<bool>,
    pressed: Cell<bool>,
    /// It answers no pointer now, by its `pointer-events`.
    pub passed: Cell<bool>,
    /// And it did as that went down on it, which is what a press goes by.
    pub answers: Cell<bool>,
    /// Where it lay last.
    pub lies: Cell<Bounds<Pixels>>,
    focus: OnceCell<FocusHandle>,
}

impl Touched {
    /// Its place for the keyboard, where the app gave it none.
    pub fn focus(&self, cx: &App) -> FocusHandle {
        self.focus.get_or_init(|| cx.focus_handle()).clone()
    }
}

pub type Touch = Rc<Touched>;

/// What of it the pointer decides.
pub const BY_POINTER: u16 = States::HOVER.0 | States::ACTIVE.0;

/// What the pointer does to the element `path`. Asked for once in a frame, always from what it stands
/// in: what is kept goes by that too.
pub fn touch(path: u64, window: &mut Window) -> Touch {
    let own = ElementId::NamedInteger("touched".into(), path);
    window.with_global_id(own, |id, window| {
        window.with_element_state(id, |state: Option<Touch>, _| {
            let touch = state.unwrap_or_default();
            (touch.clone(), touch)
        })
    })
}

/// How an element is touched now, as far as the sheet asks. One that cannot be used gives to no press.
pub fn touches(
    touch: Option<&Touch>,
    asks: Asks,
    focus: Option<&FocusHandle>,
    usable: bool,
    window: &mut Window,
    cx: &mut App,
) -> States {
    let mut states = States::default();
    if let Some(touch) = touch {
        let (hovered, pressed) = (touch.hovered.get(), touch.pressed.get());
        states = states
            .with(States::HOVER, hovered)
            .with(States::ACTIVE, pressed && hovered && usable);
    }
    if let Some(focus) = focus {
        // What nothing is typed in has it only so that what is in it is known.
        if asks.states & States::FOCUS_WITHIN.0 != 0 {
            let within = focus.contains_focused(window, cx) && !focus.is_focused(window);
            states = states.with(States::FOCUS_WITHIN, within);
        }
        if focus.is_focused(window) {
            states = states
                .with(States::FOCUS, true)
                .with(States::FOCUS_VISIBLE, window.last_press_was_keyboard());
        }
    }
    states
}

/// The pointer is on the element `touch` tells of no more, which answers none by now.
pub fn leaves(touch: &Touch, window: &mut Window, cx: &mut App) {
    if touch.hovered.get() || touch.pressed.get() {
        let (own, view) = (touch.clone(), window.current_view());
        window.defer(cx, move |_, cx| {
            own.hovered.set(false);
            own.pressed.set(false);
            cx.notify(view);
        });
    }
}

/// Follows the pointer over `hitbox`, where the element `touch` tells of is.
pub fn follow(touch: &Touch, hitbox: &Hitbox, window: &mut Window, cx: &mut App) {
    let view = window.current_view();
    let set = move |cell: &Cell<bool>, value: bool, cx: &mut App| {
        if cell.replace(value) != value {
            cx.notify(view);
        }
    };
    let (own, over) = (touch.clone(), hitbox.clone());
    // Whether it is there is asked of each frame, so that what a dialog covers or a list scrolls away
    // under a still pointer lets go of it.
    if own.hovered.get() != over.is_hovered(window) {
        let (own, hovered) = (own.clone(), over.is_hovered(window));
        window.defer(cx, move |_, cx| set(&own.hovered, hovered, cx));
    }
    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture {
            set(&own.hovered, over.is_hovered(window), cx);
        }
    });
    let (own, over) = (touch.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        let left = phase == DispatchPhase::Capture && event.button == MouseButton::Left;
        if left && over.is_hovered(window) {
            set(&own.pressed, true, cx);
        }
    });
    let own = touch.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            set(&own.pressed, false, cx);
        }
    });
}
