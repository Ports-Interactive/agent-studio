//! GPUI emits axis-locked, optionally predicted scroll displacements and
//! ignores additional fingers. A drawer needs raw two-axis observations for
//! the direction lock, browser timestamps for the release velocity, and an
//! explicit second-finger cancel. Only prevent pointerup after ownership was
//! established, so the browser adapter can end the GPUI pan without inertia.
//! Every decision to navigate is made in GPUI after the child controls have
//! received their touch offer.
use super::{Context, Position, Studio};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::PointerEvent;

const EVENTS: [&str; 5] = [
    "pointerdown",
    "pointermove",
    "pointerup",
    "pointercancel",
    "lostpointercapture",
];

pub(super) struct Pointer {
    sample: Rc<Cell<Option<Position>>>,
    claimed: Rc<Cell<bool>>,
    released: Rc<Cell<bool>>,
    event: Closure<dyn FnMut(PointerEvent)>,
}

impl Pointer {
    pub(super) fn new(cx: &Context<Studio>) -> Option<Self> {
        let window = web_sys::window()?;
        let sample = Rc::new(Cell::new(None));
        let latest = sample.clone();
        let claimed = Rc::new(Cell::new(false));
        let released = Rc::new(Cell::new(false));
        let owned = claimed.clone();
        let ended = released.clone();
        let owner = cx.weak_entity();
        let mut app = cx.to_async();
        let mut finger = None;
        let mut cancelled = false;
        let event = Closure::new(move |e: PointerEvent| {
            if !e.is_primary() {
                if e.type_() == "pointerdown"
                    && e.pointer_type() == "touch"
                    && finger.is_some()
                    && !cancelled
                {
                    cancelled = true;
                    latest.set(None);
                    let _ = owner.update(&mut app, |s, cx| {
                        if s.workspace.is_some() {
                            s.cancel_swipe(cx);
                        }
                    });
                }
                return;
            }
            if finger != Some(e.pointer_id()) {
                if e.type_() != "pointerdown" || e.pointer_type() != "touch" {
                    return;
                }
                finger = Some(e.pointer_id());
                cancelled = false;
                owned.set(false);
                ended.set(false);
            }
            // A browser can lose capture without an up or pointercancel.
            // End our own claim before GPUI cancels the pan. Implicit
            // release after an ordinary up already has finger == None.
            if matches!(
                e.type_().as_str(),
                "pointercancel" | "pointerup" | "lostpointercapture"
            ) {
                finger = None;
                if owned.replace(false) && e.type_() == "pointerup" {
                    ended.set(!cancelled);
                    e.prevent_default();
                }
            }
            if cancelled {
                return;
            }
            let at = Position {
                x: e.offset_x() as f32,
                y: e.offset_y() as f32,
                time: e.time_stamp(),
            };
            latest.set(Some(at));
        });
        let result = Self {
            sample,
            claimed,
            released,
            event,
        };
        for name in EVENTS {
            window
                .add_event_listener_with_callback_and_bool(
                    name,
                    result.event.as_ref().unchecked_ref(),
                    true,
                )
                .ok()?;
        }
        Some(result)
    }

    pub(super) fn claim(&self) {
        self.claimed.set(true);
    }
    pub(super) fn released(&self) -> bool {
        self.released.get()
    }
    pub(super) fn sample(&self) -> Option<Position> {
        self.sample.get()
    }
}
impl Drop for Pointer {
    fn drop(&mut self) {
        if let Some(w) = web_sys::window() {
            for name in EVENTS {
                let _ = w.remove_event_listener_with_callback_and_bool(
                    name,
                    self.event.as_ref().unchecked_ref(),
                    true,
                );
            }
        }
    }
}
