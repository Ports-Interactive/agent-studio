//! What the cards of files and the viewer share: what stands in the place of a file until it was read, or
//! says why it is not there, and who has the keyboard and the wheel (docs/REVAMP.md, Chat).
use crate::{
    kit::{self, El, el},
    look::{HasLook, arranged::Corners},
    ui::part,
};
use gpui_kit::{
    App, ElementId, FocusHandle, InteractiveElement as _, KeyDownEvent, Pixels, SharedString,
    Window, px,
};
use std::{cell::Cell, rc::Rc};

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// How round the boxes of the sheets are (`--r2`), for what the window draws in one by itself.
pub fn round(cx: &App) -> Pixels {
    let own = cx.own();
    px(match own.corners {
        _ if own.is_pixels() => 0.,
        Corners::Square => 0.,
        Corners::Subtle => 4.,
        Corners::Round => 8.,
        Corners::Soft => 13.6,
    })
}

/// What stands in the place of something until it was read.
pub fn waits(says: impl Into<SharedString>) -> El {
    let says = says.into();
    el("div.waits")
        .role("status")
        .says(says.clone())
        .child(el("i.light.work"))
        .child(el("span").child(says))
}

/// Why something is not there, with what reads or plays it again.
pub fn fails(
    says: impl Into<SharedString>,
    key: impl Into<ElementId>,
    again: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    el("div.waits").child(kit::error(says)).child(
        el("button.quiet")
            .key(key)
            .child("Retry")
            .press(move |_, window, cx| again(window, cx)),
    )
}

/// `card` holding the keyboard in `focus` from a press within it until one elsewhere, as a page's
/// focus goes: the wheel zooms what it shows for as long, and scrolls the chat otherwise
/// (wheel-focus.ts).
pub fn worked_with(card: El, focus: &FocusHandle) -> El {
    let held = focus.clone();
    card.track_focus(focus)
        .on_mouse_down_out(move |_, window, cx| {
            let held = held.clone();
            // Once what was pressed has had the press. It may have taken the keyboard, or left it where
            // it is, as the menu does that a control in the card opened.
            window.defer(cx, move |window, cx| {
                if held.contains_focused(window, cx) && !window.default_prevented() {
                    window.blur(cx);
                }
            });
        })
}

/// Whether its reader works with the card `id`, whose keyboard is held in `focus`: they still do while a
/// menu that one of its controls opened has it.
pub fn works(id: &ElementId, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> bool {
    let was = window.use_keyed_state(part(id, "works"), cx, |_, _| Cell::new(false));
    let was = was.read(cx);
    let menu = was.get() && kit::open_menu(cx).is_some();
    let works = menu || focus.contains_focused(window, cx);
    was.set(works);
    works
}

/// Keeps the arrow keys for what scrolls or plays with them while it has the keyboard, rather than have
/// the viewer step to the next file.
pub fn own_keys(event: &KeyDownEvent, _: &mut Window, cx: &mut App) {
    if matches!(event.keystroke.key.as_str(), "left" | "right") {
        cx.stop_propagation();
    }
}
