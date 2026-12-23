//! The pages a reply's work leads to: what a search found, and what its agent linked to meanwhile. One
//! that could not be opened is told under the work it is in (`linkError` in ToolActivity.svelte).
use super::{lane::Lane, marks::alerts, opened};
use crate::{chat::Piece, look::HasLook, text::links, ui::TextStyles};
use gpui_kit::{App, IntoElement, ParentElement, SharedString, Styled, Window, div, px};
use std::rc::Rc;

/// Where it is kept that one could not be opened, among what the parts of the message show.
fn place(lane: &Lane) -> SharedString {
    format!("{}/links", lane.name).into()
}

/// Opens the page at `url` in the browser.
pub fn open(lane: &Rc<Lane>, url: &str, cx: &mut App) {
    let (lane, opening) = (lane.clone(), links::open(url, cx));
    cx.spawn(async move |cx| {
        let failed = opening.await.is_err();
        cx.update(|cx| tell(&lane, failed, cx));
    })
    .detach();
}

/// Tells that one could not be opened, until another is.
fn tell(lane: &Lane, failed: bool, cx: &mut App) {
    let place = place(lane);
    if opened::shows(&lane.of.message, &place, cx).is_some() != failed {
        let told = failed.then(|| "Could not open this source.".into());
        opened::show(&lane.of, &place, told, cx);
    }
}

/// What a text does as a link of its cannot be opened.
pub fn failing(lane: &Rc<Lane>) -> impl Fn(SharedString, &mut Window, &mut App) + use<> {
    let lane = lane.clone();
    move |_, _, cx| tell(&lane, true, cx)
}

/// The line that tells of it, under the work.
pub fn failure(lane: &Rc<Lane>, cx: &App) -> Option<Piece> {
    let told = opened::shows(&lane.of.message, &place(lane), cx)?;
    let line = lane.piece("links", 0, move |_, _, cx| {
        let look = cx.look();
        let line = alerts(div(), told.clone())
            .text_size(look.text_base)
            .leading(look.leading_normal)
            .text_color(look.text_secondary)
            .child(told.clone());
        div().w_full().pt(px(6.)).child(line).into_any_element()
    });
    Some(line)
}
