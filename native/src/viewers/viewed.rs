//! An image opened large (ViewedImage.svelte): the whole window is its stage.
use super::{
    card::{fails, waits},
    zoomable::Zoomable,
};
use crate::kit::{El, el};
use gpui_kit::{App, ElementId, Entity};

/// The image, or why it is not there.
pub fn viewed(image: &Entity<Zoomable>, cx: &App) -> El {
    let kept = image.read(cx).kept().clone();
    let state = kept.read(cx);
    let words = match (state.picture().is_some(), state.error().cloned()) {
        (true, _) => None,
        (false, None) => Some(waits("Loading")),
        (false, Some(error)) => {
            let id: ElementId = ("retry-viewed", image.entity_id()).into();
            let again = kept.clone();
            Some(fails(error, id, move |_, cx| {
                again.update(cx, |kept, cx| kept.retry(cx));
            }))
        }
    };
    let words = words.map(|words| words.style("position:absolute;inset:0"));
    el("div.zooms").put(image.clone()).children(words)
}
