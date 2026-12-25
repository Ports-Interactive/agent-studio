//! The pages a reply's work leads to: what a search found, and what its agent linked to meanwhile. One
//! that could not be opened is told in a word at the window's foot.
use crate::{kit, text::links};
use gpui_kit::{App, SharedString, Window};

/// Opens the page at `url` in the browser.
pub fn open(url: &str, cx: &mut App) {
    let opening = links::open(url, cx);
    cx.spawn(async move |cx| {
        if opening.await.is_err() {
            cx.update(|cx| kit::tell(FAILED, cx));
        }
    })
    .detach();
}

const FAILED: &str = "Could not open this page.";

/// What a text does as a link of its cannot be opened.
pub fn failing(_: SharedString, _: &mut Window, cx: &mut App) {
    kit::tell(FAILED, cx);
}
