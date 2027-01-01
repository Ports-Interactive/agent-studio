//! The head of a page: what brings the list where none stands at the side and what goes back, its name, what can
//! be done with it, and the window's own buttons where no tabs stand above. It moves the window there.
use super::{mac_buttons, tabbed, tabs::leading, window_keys};
use crate::{
    kit::{Child, El, el, icon},
    ui::Drags as _,
};
use gpui_kit::{App, InteractiveElement as _, SharedString, Window};

/// The head of a page with what stands in it: its `title`, an element of its own where it is more than a
/// name, and what comes after that. `ends` says whether the window's own buttons belong to it, rather
/// than to the head of a panel beside the page.
pub fn head_of(title: Vec<El>, acts: Vec<El>, ends: bool, window: &Window, cx: &App) -> El {
    let top = !tabbed(window, cx);
    let own = el("header.head").key("head");
    let own = if top {
        clear(own, window, cx).drags_window()
    } else {
        own
    };
    let reached = |own: El| own.occlude();
    let begins = top.then(|| leading(window, cx));
    let begins = begins.into_iter().flatten().flatten();
    own.children(begins.map(reached))
        .children(title)
        .children(acts.into_iter().map(reached))
        .children((top && ends).then(|| window_keys(window)).flatten())
}

/// The head of what stands atop the window, whose content begins beside macOS's own buttons where they lie over it.
pub fn clear(head: El, window: &Window, cx: &App) -> El {
    // Where it begins otherwise (`.head`).
    begins_at(head, mac_buttons::beside_page(window, cx), 16.)
}

/// The same for the head of what lies over the end of the page, `wide` of it.
pub fn clear_over(head: El, wide: f32, window: &Window, cx: &App) -> El {
    // As `.panel > .head` and `.w-side > .head`.
    begins_at(head, mac_buttons::beside_over(wide, window, cx), 8.)
}

/// Has a head that begins at `first` begin at `beside`, where that is further.
fn begins_at(head: El, beside: f32, first: f32) -> El {
    match beside > first {
        true => head.style(format!("padding-left:{beside}px")),
        false => head,
    }
}

/// The head of a page that is called `name`, with an icon before it and what it can do after it.
pub fn page_head(
    name: impl Into<SharedString>,
    glyph: Option<&str>,
    acts: Vec<El>,
    window: &Window,
    cx: &App,
) -> El {
    head_of(vec![titled(name.into(), glyph)], acts, true, window, cx)
}

/// The same where something beside the page lies over its end, and ends with the window's own buttons.
pub fn page_head_beneath(
    name: impl Into<SharedString>,
    glyph: Option<&str>,
    acts: Vec<El>,
    window: &Window,
    cx: &App,
) -> El {
    head_of(vec![titled(name.into(), glyph)], acts, false, window, cx)
}

/// What a page is called, as its head has it.
pub fn titled(name: SharedString, glyph: Option<&str>) -> El {
    let mark: Option<Child> = glyph.map(|name| icon(name, 15.).into());
    el("div.title")
        .key("head/title")
        .children(mark)
        .child(el("b.named").role("heading").says(name.clone()).child(name))
}
