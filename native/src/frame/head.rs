//! The head of a page: its icon and its name, what can be done there, and, where no tabs stand above it,
//! the way to the list and the window's own buttons. Its free room moves the window.
use super::{Fit, tabbed, tabs::to_list, window_keys};
use crate::{
    kit::{Child, El, el, icon},
    ui::Drags as _,
};
use gpui_kit::{App, SharedString, Window};

/// The head of the page `name`. What can be done there stands on the window's own ground: give each
/// control of it `.occlude()`, so that a press on it is its own.
pub fn page_head(
    name: impl Into<SharedString>,
    glyph: Option<&str>,
    does: Vec<Child>,
    window: &Window,
    cx: &App,
) -> El {
    let topmost = !tabbed(window, cx);
    let to_list = topmost.then(|| to_list(window, cx)).flatten();
    let keys = topmost && !Fit::of(window).phone();
    let title = el("div.title")
        .children(glyph.map(|glyph| icon(glyph, 15.)))
        .child(el("b.named").child(name.into()));
    el("header.head")
        .key("page-head")
        .drags_window()
        .children(to_list)
        .child(title)
        .children(does)
        .children(keys.then(|| window_keys(window)).flatten())
}
