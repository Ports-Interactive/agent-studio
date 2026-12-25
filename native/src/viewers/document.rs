//! A document a reply shows (DocumentView.svelte): a card by its name in the chat, and the whole of it as
//! a page to read in the viewer and beside the chat. It is written as a reply's own text is, so nothing
//! in it runs.
use super::{
    card::{Act, fails, own_keys, waits},
    shelf::Kept,
    shown,
    surface::Stands,
};
use crate::{
    format,
    kit::{El, el, icon},
    look::HasLook,
    model::HasModel,
    text::markdown,
    ui::{part, scroll_box},
};
use gpui_kit::{
    App, Context, Entity, FocusHandle, ParentElement as _, Role, SharedString, Styled as _, div,
    prelude::*, px,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Read {
    text: SharedString,
}

pub struct Document {
    kept: Kept,
    text: Option<SharedString>,
    reads: bool,
    error: Option<SharedString>,
    /// Tab comes to the page of it.
    focus: FocusHandle,
}

impl Document {
    pub fn new(kept: Kept, cx: &mut Context<Self>) -> Self {
        Self {
            kept,
            text: None,
            reads: false,
            error: None,
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    pub fn detail(&self) -> SharedString {
        let file = &self.kept.file;
        let format = shown::format_name(&file.media_type);
        format!("{format}, {}", format::bytes(file.bytes)).into()
    }

    /// Reads it, once.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.text.is_some() || self.reads || self.error.is_some() {
            return;
        }
        self.reads = true;
        let client = cx.model().client.clone();
        let host = self.kept.host(cx);
        let arguments = self.kept.arguments(json!({}));
        let read = client.at::<Read>(&host, "read_tool_output_document", arguments);
        cx.spawn(async move |document, cx| {
            let read = read.await;
            let _ = document.update(cx, |document, cx| {
                document.reads = false;
                match read {
                    Ok(read) => document.text = Some(read.text),
                    Err(error) => document.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.read(cx);
        cx.notify();
    }
}

/// What stands in its place until it was read.
fn waiting(document: &Entity<Document>, cx: &App) -> El {
    let state = document.read(cx);
    match state.error.clone() {
        Some(error) => {
            let again = document.clone();
            fails(error, state.kept.element("retry-document"), move |_, cx| {
                again.update(cx, |document, cx| document.retry(cx));
            })
        }
        None => waits("Loading"),
    }
}

/// The card of a document in the chat.
pub fn card(document: &Entity<Document>, open: Act, cx: &App) -> El {
    let state = document.read(cx);
    let (name, detail) = (state.name().clone(), state.detail());
    el("button.card")
        .key(state.kept.element("document"))
        .title(detail.clone())
        .says(format!("Open {name}, Document, {detail}"))
        .child(icon("file-text", 16.))
        .child(el("b").child(name))
        .child(el("small").child("Document"))
        .press(move |_, window, cx| open(window, cx))
}

/// The whole of a document, a page to read in the middle of its room, or over all of the panel.
pub fn large(document: &Entity<Document>, stands: Stands, cx: &mut App) -> El {
    let look = cx.look();
    document.update(cx, |document, cx| document.read(cx));
    let state = document.read(cx);
    let focus = state.focus.clone();
    let id = state.kept.element("document-page");
    let name = state.name().clone();
    let page = el("div.doc-page").key(id.clone()).occlude();
    let page = match stands {
        Stands::Over => page.style(format!("max-width:{}px", look.chat_px(880.).as_f32())),
        Stands::Beside => page.class("beside"),
    };
    let Some(text) = state.text.clone() else {
        return page.child(waiting(document, cx).style("flex:1"));
    };
    let around = match stands {
        Stands::Over => [44., 36., 48.],
        Stands::Beside => [18., 14., 24.],
    };
    let [side, above, below] = around.map(px);
    let whole = el("div.prose").put(markdown(part(&id, "whole"), text));
    page.on_key_down(own_keys).put(
        scroll_box(part(&id, "scroll"))
            .track_focus(&focus)
            .stop(Role::Article, name, None)
            .ring(px(-2.), px(8.))
            .flex_1()
            .min_h(px(0.))
            .child(div().px(side).pt(above).pb(below).child(whole)),
    )
}
