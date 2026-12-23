//! A page's bare `<button>`: what it looks like is its place's to say, and how it answers the
//! pointer and the keyboard is every button's.
use crate::ui::{Held, Touchable};
use gpui_kit::{App, SharedString, Window, base, prelude::*};

/// A button for `held`, called `name` by assistive technology, that does `act` once pressed.
pub fn pressed(
    held: &Held,
    name: impl Into<SharedString>,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> base::Button {
    base::Button::new(held.id.clone())
        .track_focus(&held.focus)
        .touches(&held.touch)
        .accessibility_label(name)
        .on_click(move |_, window, cx| act(window, cx))
        .relative()
        .cursor_pointer()
}
