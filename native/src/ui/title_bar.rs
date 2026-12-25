//! What of the window's head moves the window, and the room macOS's own buttons take there. Those of other
//! systems are `frame::window_keys`.
use gpui_kit::{ClickEvent, MouseButton, WindowControlArea, prelude::*};

/// The room macOS's own buttons take at the window's top left.
pub const MACOS_BUTTONS: f32 = if cfg!(target_os = "macos") { 72. } else { 0. };

/// An area that moves the window, and makes it fill the screen or go back on a double click. A
/// control inside it must `occlude()` it, or a press on the control drags the window.
pub trait Drags: InteractiveElement + StatefulInteractiveElement + Sized {
    fn drags_window(self) -> Self {
        let area = self.window_control_area(WindowControlArea::Drag);
        // Windows does both by itself.
        if cfg!(windows) {
            return area;
        }
        area.on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 1 {
                window.start_window_move();
            }
        })
        .on_click(|event: &ClickEvent, window, _| {
            if event.click_count() == 2 {
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else {
                    window.zoom_window();
                }
            }
        })
    }
}

impl<E: InteractiveElement + StatefulInteractiveElement> Drags for E {}
