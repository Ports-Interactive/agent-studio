//! The pointer, the wheel and a touchpad's pinch over the stage of a picture.
use super::{Place, Zoomable};
use crate::viewers::picture_menu;
use gpui_kit::{
    App, DispatchPhase, Entity, Hitbox, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, ScrollEvent, Window,
};

/// Follows them over `hitbox`.
pub(super) fn hears(own: &Entity<Zoomable>, hitbox: Hitbox, window: &mut Window, cx: &App) {
    let (pressed, over) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !over.is_hovered(window) {
            return;
        }
        if event.button == MouseButton::Left {
            pressed.update(cx, |this, cx| {
                if this.place != Place::Alone {
                    this.focus.focus(window, cx);
                }
                let at = this.local(event.position);
                this.press(at, cx);
            });
        }
        if event.button == MouseButton::Right && pressed.read(cx).is_on(event) {
            let (kept, name) = {
                let this = pressed.read(cx);
                (this.kept.clone(), this.name.clone())
            };
            picture_menu::open(&kept, &name, event.position, window, cx);
        }
    });
    if own.read(cx).gesture.is_some() {
        let moved = own.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                moved.update(cx, |this, cx| {
                    let at = this.local(event.position);
                    this.drag(at, cx);
                });
                cx.stop_propagation();
            }
        });
        let released = own.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                released.update(cx, |this, cx| {
                    let at = this.local(event.position);
                    this.release(at, cx);
                });
            }
        });
    }
    let (turned, over) = (own.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble
            && over.should_handle_scroll(window)
            && turned.update(cx, |this, cx| this.turn(event, cx))
        {
            cx.stop_propagation();
        }
    });
    let pinched = own.clone();
    window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && hitbox.should_handle_scroll(window) {
            pinched.update(cx, |this, cx| this.pinch(event, cx));
            cx.stop_propagation();
        }
    });
}
