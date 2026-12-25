//! The head of a page: what brings the list where none stands at the side, its name, what can be done
//! with it, and the window's own buttons where no tabs stand above. It moves the window there.
use super::{tabbed, tabs::to_list, window_keys};
use crate::{
    kit::{Child, El, el, icon},
    ui::Drags as _,
};
use gpui_kit::{App, InteractiveElement as _, SharedString, Window};

/// The head of a page with what stands in it: its `title`, an element of its own where it is more than a
/// name, and what comes after that. `ends` says whether the window's own buttons belong to it, rather
/// than to the head of a panel beside the page.
pub fn head_of(
    title: Vec<El>,
    acts: Vec<El>,
    ends: bool,
    window: &Window,
    cx: &App,
) -> El {
    let top = !tabbed(window, cx);
    let own = el("header.head").key("head");
    let own = if top { own.drags_window() } else { own };
    let reached = |own: El| own.occlude();
    own.children(top.then(|| to_list(window, cx)).flatten().map(reached))
        .children(title)
        .children(acts.into_iter().map(reached))
        .children((top && ends).then(|| window_keys(window)).flatten())
}

/// The head of a page that is called `name`, with an icon before it and what it can do after it.
pub fn page_head(
    name: impl Into<SharedString>,
    glyph: Option<&str>,
    acts: Vec<El>,
    window: &Window,
    cx: &App,
) -> El {
    let mark: Option<Child> = glyph.map(|name| icon(name, 15.).into());
    let name = name.into();
    let title = el("div.title")
        .children(mark)
        .child(el("b.named").role("heading").says(name.clone()).child(name));
    head_of(vec![title], acts, true, window, cx)
}
