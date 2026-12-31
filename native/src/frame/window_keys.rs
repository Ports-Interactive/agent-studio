//! The window's own buttons, as they stand at the end of whatever is at its top: the tabs, the head of
//! the page, or that of the side panel. Windows takes a press on them as its own caption's, which
//! brings the snap layouts under the pointer; macOS keeps its own at the other end.
use crate::kit::{El, el};
use gpui_kit::{
    AccessibleAction, App, InteractiveElement as _, MouseButton, StatefulInteractiveElement as _,
    Window, WindowControlArea,
};

/// Minimize, maximize and close, or nothing where the system draws them.
pub fn window_keys(window: &Window) -> Option<El> {
    if cfg!(target_os = "macos") {
        return None;
    }
    let maximized = window.is_maximized();
    let button = |key: &'static str, says: &'static str, title: Option<&'static str>, area| {
        let act = move |window: &mut Window, cx: &mut App| match area {
            WindowControlArea::Min => window.minimize_window(),
            WindowControlArea::Max => window.zoom_window(),
            _ => crate::window::close(window, cx),
        };
        let own = el("button")
            .key(key)
            .says(says)
            .child(el("i").class_if(key == "maximize" && maximized, "small"))
            // What drags the window lies behind it, and the pointer leaves the keyboard where it is.
            .occlude()
            .window_control_area(area)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .press(move |press, window, cx| {
                // On Windows a press of the pointer here is the caption's, and never a click of ours.
                if !cfg!(windows) || press.by_keys() {
                    act(window, cx);
                }
            });
        let own = match title {
            Some(title) => own.title(title),
            None => own,
        };
        match cfg!(windows) {
            true => own.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                act(window, cx);
            }),
            false => own,
        }
    };
    let (says, title) = match maximized {
        true => ("Restore window", "Restore"),
        false => ("Maximize window", "Maximize"),
    };
    let maximize = match cfg!(windows) {
        true => button("maximize", says, None, WindowControlArea::Max).may_be_nameless(
            "Windows shows its snap layouts there, where another name would lie over them",
        ),
        false => button("maximize", says, Some(title), WindowControlArea::Max),
    };
    Some(
        el("span.winkeys.real")
            .role("group")
            .says("Window controls")
            .child(button(
                "minimize",
                "Minimize window",
                Some("Minimize"),
                WindowControlArea::Min,
            ))
            .child(maximize)
            .child(button(
                "close",
                "Close window",
                Some("Close"),
                WindowControlArea::Close,
            )),
    )
}
