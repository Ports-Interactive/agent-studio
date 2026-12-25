//! The head of a page that is not a chat: its name, what can be done with it, and at its ends the way
//! to the list and the window's own buttons where no tabs stand above that have them.
use super::{tabbed, tabs::to_list, window_keys};
use crate::{
    kit::{Child, El, el, icon},
    ui::Drags as _,
};
use gpui_kit::{App, SharedString, Window};

/// The head of the page `name`, with what stands after that.
pub fn head(
    name: impl Into<SharedString>,
    glyph: Option<&'static str>,
    after: Vec<Child>,
    window: &Window,
    cx: &App,
) -> El {
    let tabbed = tabbed(window, cx);
    let title = el("div.title")
        .children(glyph.map(|glyph| icon(glyph, 15.)))
        .child(el("b.named").child(name.into()));
    el("header.head")
        .key("head")
        .drags_window()
        .children((!tabbed).then(|| to_list(window, cx)).flatten())
        .child(title)
        .children(after)
        .children((!tabbed).then(|| window_keys(window)).flatten())
}
