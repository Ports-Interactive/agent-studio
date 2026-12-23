//! workflows-canvas.svelte: a workflow's graph in its editor, as it runs, once it ended, and a dynamic
//! one's.
use agent_studio_native::{
    look::HasLook,
    workflows::{self, pictured},
};
use gpui_kit::{
    AnyElement, AnyView, App, AsyncApp, IntoElement, ParentElement, Styled, Window, div, px,
};
use serde_json::Value;
use std::time::Duration;

/// Opens the workflow `id` as its row in the sidebar does, or a new one's chat for `new`, once the
/// store is read.
pub fn open(id: String, cx: &mut App) {
    let opens = async move |cx: &mut AsyncApp| {
        while cx.update(|cx| workflows::listed(cx).is_empty()) {
            let soon = cx.background_executor().timer(Duration::from_millis(20));
            soon.await;
        }
        cx.update(|cx| match id.as_str() {
            "new" => workflows::new_chat(cx),
            id => workflows::open(id, cx),
        });
    };
    cx.spawn(opens).detach();
}

const DOCS: &str = include_str!("../../workspaces/workflows-graphs.json");

pub fn canvases(window: &mut Window, cx: &mut App) -> Vec<AnyView> {
    let docs: Value = serde_json::from_str(DOCS).expect("the documents are JSON");
    ["editor", "run", "ended", "mission"]
        .into_iter()
        .map(|name| pictured::canvas(name, &docs, window, cx))
        .collect()
}

pub fn draw(canvases: &[AnyView], cx: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(px(12.))
        .p(px(12.))
        .bg(cx.look().bg_sidebar)
        .children(
            canvases
                .iter()
                .map(|canvas| div().w(px(460.)).h(px(760.)).child(canvas.clone())),
        )
        .into_any_element()
}
