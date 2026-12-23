//! A document a reply shows (DocumentView.svelte): its beginning in a card, and the whole of it as a
//! page to read in the viewer. It is written as a reply's own text is, so nothing in it runs.
use super::{
    card::{Note, file_card, note, own_keys, retry},
    shelf::Kept,
    shown,
    surface::{Stands, radius, surface},
};
use crate::{
    format,
    look::{HasLook, Tokens},
    model::HasModel,
    text::markdown,
    ui::{TextStyles, measured, name_of, part, scroll_box},
};
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, FocusHandle, FontWeight, IntoElement,
    ParentElement, Role, SharedString, Styled, Window, div, linear_color_stop, linear_gradient,
    prelude::*, px,
};
use serde::Deserialize;
use serde_json::json;

/// How much of a document its card shows, in bytes: a few screens of text.
const HEAD: usize = 16 * 1024;
/// How high a card is at most, and at least while it reads.
const MOST: f32 = 280.;
const LEAST: f32 = 60.;

#[derive(Deserialize)]
struct Read {
    text: SharedString,
    complete: bool,
}

/// Which part of a document something shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Head,
    Whole,
}

pub struct Document {
    kept: Kept,
    head: Option<SharedString>,
    whole: Option<SharedString>,
    reads: [bool; 2],
    error: Option<SharedString>,
    /// Tab comes to the page of it.
    focus: FocusHandle,
}

impl Document {
    pub fn new(kept: Kept, cx: &mut Context<Self>) -> Self {
        Self {
            kept,
            head: None,
            whole: None,
            reads: [false; 2],
            error: None,
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub fn name(&self) -> &SharedString {
        &self.kept.file.name
    }

    /// What of it changes how high its card is.
    pub fn standing(&self) -> u64 {
        let head = self.text(Part::Head).map_or(0, |text| text.len() + 1);
        head as u64 * 2 + u64::from(self.error.is_some())
    }

    pub fn detail(&self) -> SharedString {
        let file = &self.kept.file;
        let format = shown::format_name(&file.media_type);
        format!("{format} · {}", format::bytes(file.bytes)).into()
    }

    /// The text there is of `part`: of its beginning also the whole, once that was read.
    pub fn text(&self, part: Part) -> Option<&SharedString> {
        match part {
            Part::Head => self.whole.as_ref().or(self.head.as_ref()),
            Part::Whole => self.whole.as_ref(),
        }
    }

    /// Reads `part`, once.
    pub fn read(&mut self, part: Part, cx: &mut Context<Self>) {
        let at = part as usize;
        if self.text(part).is_some() || self.reads[at] || self.error.is_some() {
            return;
        }
        self.reads[at] = true;
        let more = match part {
            Part::Head => json!({ "head": HEAD }),
            Part::Whole => json!({}),
        };
        let client = cx.model().client.clone();
        let host = self.kept.host(cx);
        let arguments = self.kept.arguments(more);
        let read = client.at::<Read>(&host, "read_tool_output_document", arguments);
        cx.spawn(async move |document, cx| {
            let read = read.await;
            let _ = document.update(cx, |document, cx| {
                document.reads[at] = false;
                match read {
                    // One that fits in its beginning was read whole.
                    Ok(read) if read.complete || part == Part::Whole => {
                        document.whole = Some(read.text);
                    }
                    Ok(read) => document.head = Some(read.text),
                    Err(error) => document.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn retry(&mut self, part: Part, cx: &mut Context<Self>) {
        self.error = None;
        self.read(part, cx);
        cx.notify();
    }
}

/// A document's text as an answer's is written.
fn prose(id: ElementId, text: SharedString, look: &Tokens) -> AnyElement {
    div()
        .font(look.chat.font(FontWeight(400.)))
        .text_size(look.chat_size)
        .leading(look.leading_prose)
        .text_color(look.text_prose)
        .child(markdown(id, text))
        .into_any_element()
}

/// What stands in the place of `part` until it was read.
fn waiting(document: &Entity<Document>, part: Part, cx: &App) -> Note {
    let note_id = document.read(cx).kept.element("document-note");
    match document.read(cx).error.clone() {
        Some(error) => {
            let id = document.read(cx).kept.element("retry");
            let document = document.clone();
            note(note_id, error).failed(retry(id, move |_, cx| {
                document.update(cx, |document, cx| document.retry(part, cx));
            }))
        }
        None => note(note_id, "Loading document…"),
    }
}

/// The card of a document in the chat, whose beginning fades out where it stops.
pub fn card(
    document: &Entity<Document>,
    open: impl Fn(&mut Window, &mut App) + Clone + 'static,
    cx: &mut App,
) -> AnyElement {
    let look = cx.look();
    // Asked for as the card is drawn, which is as it nears the screen.
    document.update(cx, |document, cx| document.read(Part::Head, cx));
    let state = document.read(cx);
    let (name, detail) = (state.name().clone(), state.detail());
    let text = state.text(Part::Head).cloned();
    let id = state.kept.element("document");
    let there = text.is_some();
    let content = match text {
        Some(text) => prose(part(&id, "head"), text, &look),
        None => waiting(document, Part::Head, cx).into_any_element(),
    };
    // `mask-image`: what the card lies on comes through towards the end.
    let shade = {
        let clear = look.surface_1.opacity(0.);
        let shade = linear_gradient(
            180.,
            linear_color_stop(clear, 0.),
            linear_color_stop(look.surface_1, 1.),
        );
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(64.))
            .bg(shade)
    };
    // Beneath words that say why there is no text, which do not fade.
    let (under, above) = match there {
        true => (None, Some(shade)),
        false => (Some(shade), None),
    };
    let (expand, over) = (open.clone(), open.clone());
    let covers = part(&id, "covers");
    let preview = div()
        .id(part(&id, "preview"))
        .relative()
        .min_h(px(LEAST))
        .max_h(px(MOST))
        .px(px(16.))
        .pt(px(12.))
        .rounded(look.radius_xs)
        .bg(look.bg)
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |_, window, cx| open(window, cx))
        .children(under)
        .child(div().relative().child(content))
        .children(above)
        .when(there, |this| {
            // Nothing in it answers the pointer but by opening all of it.
            this.child(
                div()
                    .id(covers)
                    .absolute()
                    .inset_0()
                    .block_mouse_except_scroll()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| over(window, cx)),
            )
        });
    let place = name_of(&part(&id, "preview"));
    file_card(id, "file-text", name, detail, move |window, cx| {
        expand(window, cx)
    })
    .child(measured(place, preview))
    .into_any_element()
}

/// The whole of a document, a page to read in the middle of its room, or over all of the panel.
pub fn large(document: &Entity<Document>, stands: Stands, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let round = radius(stands, &look);
    document.update(cx, |document, cx| document.read(Part::Whole, cx));
    let state = document.read(cx);
    let focus = state.focus.clone();
    let (id, name) = (
        state.kept.element("document-page"),
        state.kept.file.name.clone(),
    );
    let content = match state.text(Part::Whole).cloned() {
        Some(text) => prose(part(&id, "whole"), text, &look),
        None => waiting(document, Part::Whole, cx).into_any_element(),
    };
    div()
        .flex()
        .flex_1()
        .justify_center()
        .min_h(px(0.))
        .min_w(px(0.))
        .child(
            surface(stands, look.bg, &look)
                .on_key_down(own_keys)
                .when(stands == Stands::Over, |this| {
                    this.max_w(look.chat_px(880.))
                })
                .text_color(look.text)
                .text_size(look.text_md)
                .child(
                    scroll_box(part(&id, "scroll"))
                        .track_focus(&focus)
                        .stop(Role::Article, name, None)
                        .ring(px(-2.), (round - px(1.)).max(px(0.)))
                        .flex_1()
                        .min_h(px(0.))
                        .child(div().px(px(44.)).pt(px(36.)).pb(px(48.)).child(content)),
                ),
        )
        .into_any_element()
}
