//! The Native prompt tab (NativeInstructions.svelte): the instructions the chat's own session recorded, as
//! its computer reads them from there. Their text is held only while the tab shows, and goes with a
//! failed reading, another account or another model: it never enters what is kept or saved.
use super::parts::{Piece, copies, quiet, state, trouble};
use crate::{
    format::{self, Look, Millis},
    look::HasLook,
    model::{HasModel, sources::Selection},
    ui::{Button, CodeStyles, TextStyles, aloud, disclosure, icon, measured, selectable, spoken},
};
use gpui_kit::{
    AnyElement, ClipboardItem, Context, IntoElement, ParentElement, SharedString, Styled, Task,
    div, prelude::*, px,
};
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashSet, ops::Range, rc::Rc};

/// How many lines of a prompt are one piece of the view: only those near what shows are drawn.
const LINES: usize = 40;

/// What a session recorded (`NativeInstructions`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Recorded {
    checked_at: Millis,
    #[serde(default)]
    blocks: Vec<Block>,
    #[serde(default)]
    notice: SharedString,
    #[serde(default)]
    studio_guidance: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Block {
    label: SharedString,
    text: SharedString,
    #[serde(default)]
    captured_at: Option<SharedString>,
    #[serde(default)]
    version: Option<SharedString>,
    #[serde(default)]
    model: Option<SharedString>,
}

/// A text of the view, and what is said of it.
struct Text {
    label: SharedString,
    /// None of the app's own additions, which are neither recorded nor copied from here.
    recorded: Option<SharedString>,
    text: SharedString,
    parts: Vec<Range<usize>>,
}

pub struct Prompt {
    selection: Selection,
    recorded: Option<Recorded>,
    texts: Rc<Vec<Text>>,
    loading: bool,
    error: Option<SharedString>,
    open: HashSet<usize>,
    copied: Option<usize>,
    _reading: Option<Task<()>>,
}

/// `text` in stretches of a few lines each, without the line break between two.
fn parts(text: &str) -> Vec<Range<usize>> {
    let (mut parts, mut from, mut lines) = (Vec::new(), 0, 0);
    for (at, _) in text.match_indices('\n') {
        lines += 1;
        if lines == LINES {
            parts.push(from..at);
            (from, lines) = (at + 1, 0);
        }
    }
    // A last line break ends its line, and begins none.
    let end = text.strip_suffix('\n').map_or(text.len(), str::len);
    parts.push(from..end.max(from));
    parts
}

fn moment(at: Option<Millis>) -> String {
    match at {
        Some(at) => format::time(at, Look::Moment),
        None => "Unknown capture time".into(),
    }
}

impl Block {
    fn said(&self) -> String {
        let version = match &self.version {
            Some(version) => format!("CLI {version}"),
            None => "CLI version unknown".into(),
        };
        let captured = match &self.captured_at {
            Some(at) => moment(format::parse(at)),
            None => "Capture time unknown".into(),
        };
        let model = self.model.as_ref();
        let model = model.map_or(String::new(), |model| format!(" · {model}"));
        format!("{version} · {captured}{model}")
    }
}

impl Prompt {
    pub fn new(selection: Selection, cx: &mut Context<Self>) -> Self {
        let mut prompt = Self {
            selection,
            recorded: None,
            texts: Rc::default(),
            loading: false,
            error: None,
            open: HashSet::new(),
            copied: None,
            _reading: None,
        };
        prompt.read(cx);
        prompt
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.copied = None;
        let Some(chat) = self.selection.chat.clone() else {
            return;
        };
        self.loading = true;
        let model = cx.model().clone();
        let connection = self.selection.connection.clone();
        let host = model.workspace.read(cx).host_of(connection.as_deref());
        let arguments = json!({
            "conversationId": chat, "provider": self.selection.provider.id(),
            "connectionId": connection,
        });
        let asked = model
            .client
            .at::<Recorded>(&host, "read_native_instructions", arguments);
        self._reading = Some(cx.spawn(async move |prompt, cx| {
            let read = asked.await;
            let _ = prompt.update(cx, |prompt, cx| prompt.show(read, cx));
        }));
        cx.notify();
    }

    fn show(&mut self, read: Result<Recorded, String>, cx: &mut Context<Self>) {
        self.loading = false;
        match read {
            Ok(recorded) => {
                let own = (!recorded.studio_guidance.is_empty()).then(|| Text {
                    label: "Agent Studio additions · current app version".into(),
                    recorded: None,
                    text: recorded.studio_guidance.clone(),
                    parts: parts(&recorded.studio_guidance),
                });
                let blocks = recorded.blocks.iter().map(|block| Text {
                    label: block.label.clone(),
                    recorded: Some(block.said().into()),
                    text: block.text.clone(),
                    parts: parts(&block.text),
                });
                self.texts = Rc::new(blocks.chain(own).collect());
                self.recorded = Some(recorded);
            }
            Err(error) => {
                // None is shown after a permission, a scope or a record was lost.
                self.recorded = None;
                self.texts = Rc::default();
                let error = format!("Native instructions could not be read. {error}");
                self.error = Some(error.into());
            }
        }
        cx.notify();
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let again = Button::icon(
            "prompt/again",
            icon("refresh-cw", 15.).spins(self.loading),
            "Refresh native instructions",
        )
        .disabled(self.loading || self.selection.chat.is_none())
        .on_click(cx.listener(|prompt, _, _, cx| prompt.read(cx)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .pt(px(14.))
            .child(
                div()
                    .text_size(look.text_sm)
                    .leading(look.leading_normal)
                    .weight(600.)
                    .child(aloud("Recorded native instructions")),
            )
            .child(again)
    }

    /// What stands between the heading and the texts.
    fn said(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let line = |text: AnyElement| quiet(text, look.text_sm, cx).my(px(10.));
        let reads = |text: &'static str| line(state("prompt/reads", text).into_any_element());
        let recorded = self.recorded.as_ref();
        let reading = self.loading.then(|| match recorded {
            Some(_) => reads("Updating recorded instructions…"),
            None => reads("Reading the conversation’s native record…"),
        });
        let empty = self.selection.chat.is_none();
        let error = self.error.clone().filter(|_| !empty);
        let notice = recorded.map(|recorded| recorded.notice.clone());
        let notice = notice.filter(|notice| !notice.is_empty());
        let checked = recorded.map(|recorded| {
            let checked = moment(Some(recorded.checked_at));
            let has = match recorded.blocks.is_empty() {
                true => "Not available",
                false => "Recorded text",
            };
            let checked = aloud(format!("Checked {checked} · {has}"));
            quiet(checked, look.text_xs, cx).my(px(10.))
        });
        div()
            .when(empty, |this| {
                let send = aloud("Send a message first.").into_any_element();
                this.child(line(send).py(px(10.)))
            })
            .children(error.map(|error| trouble("prompt/error", error, cx).my(px(10.))))
            .children(reading)
            .children(notice.map(|notice| line(aloud(notice).into_any_element()).py(px(10.))))
            .children(checked)
    }

    /// The heading of a text, and while it is open what is said of it.
    fn heading(&self, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = cx.look();
        let text = &self.texts[at];
        let open = self.open.contains(&at);
        let label = text.label.clone();
        let own = text.recorded.is_none();
        let toggle = cx.processor(move |prompt: &mut Self, open, _, cx| {
            match open {
                true => prompt.open.insert(at),
                false => prompt.open.remove(&at),
            };
            cx.notify();
        });
        let copied = self.copied == Some(at);
        let said = text.recorded.clone().map(|said| {
            let copy = copies(format!("prompt/copy/{at}"), "Copy instructions", copied)
                .says(format!("Copy {label} {}", at + 1))
                .on_click(cx.listener(move |prompt, _, _, cx| {
                    let text = prompt.texts[at].text.to_string();
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    prompt.copied = Some(at);
                    cx.notify();
                }));
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .text_size(look.text_xs)
                .leading(look.leading_normal)
                .text_color(look.text_muted)
                .child(
                    spoken(
                        SharedString::from(format!("prompt/said/{at}")),
                        said.clone(),
                    )
                    .min_w(px(0.))
                    .child(said),
                )
                .child(copy)
        });
        let name = label.clone();
        div()
            .when(own, |this| this.mt(px(10.)))
            .pt(px(12.))
            .when(!open, |this| {
                this.pb(px(12.)).border_b_1().border_color(look.border)
            })
            .child(
                disclosure(SharedString::from(format!("prompt/{at}")), label, open)
                    .heading(move |heading, cx| {
                        let look = cx.look();
                        let line = look.text_sm * look.leading_normal;
                        // Its mark stands on the line of its words, whose height is not their own.
                        let lower = look.half_leading(line, look.text_sm);
                        let mark = heading.triangle(look.text_sm, look.text, &look);
                        div()
                            .flex()
                            .w_full()
                            .text_size(look.text_sm)
                            .leading(look.leading_normal)
                            .weight(500.)
                            .child(div().pt(lower).child(mark))
                            .child(div().min_w(px(0.)).child(name))
                    })
                    .on_change(toggle),
            )
            .children(said.filter(|_| open))
    }

    pub fn pieces(&mut self, cx: &mut Context<Self>) -> Vec<Piece> {
        let prompt = cx.entity();
        let (head, said) = (prompt.clone(), prompt.clone());
        let mut pieces = vec![
            Piece::new("prompt", move |_, cx| {
                head.update(cx, |prompt, cx| prompt.head(cx))
            }),
            Piece::new("prompt/said", move |_, cx| {
                said.update(cx, |prompt, cx| prompt.said(cx))
            }),
        ];
        for (at, text) in self.texts.iter().enumerate() {
            let heading = prompt.clone();
            pieces.push(Piece::new(format!("prompt/{at}"), move |_, cx| {
                heading.update(cx, |prompt, cx| prompt.heading(at, cx))
            }));
            if !self.open.contains(&at) {
                continue;
            }
            for part in 0..text.parts.len() {
                let texts = self.texts.clone();
                pieces.push(Piece::new(format!("prompt/{at}/{part}"), move |_, cx| {
                    let text = &texts[at];
                    stretch(at, part, text, cx)
                }));
            }
        }
        pieces
    }
}

/// A stretch of a text's lines within the box around all of them (\`<pre>\`).
fn stretch(at: usize, part: usize, text: &Text, cx: &gpui_kit::App) -> impl IntoElement + use<> {
    let look = cx.look();
    let (first, last) = (part == 0, part + 1 == text.parts.len());
    let lines = SharedString::from(text.text[text.parts[part].clone()].to_owned());
    let size = look.code_px(11.5);
    let id = SharedString::from(format!("prompt/{at}/text/{part}"));
    let shown = div()
        .px(px(12.))
        .when(first, |this| this.pt(px(12.)))
        .when(last, |this| this.pb(px(12.)))
        .border_l_1()
        .border_r_1()
        .when(first, |this| {
            this.border_t_1()
                .rounded_tl(look.radius_md)
                .rounded_tr(look.radius_md)
        })
        .when(last, |this| {
            this.border_b_1()
                .rounded_bl(look.radius_md)
                .rounded_br(look.radius_md)
        })
        .border_color(look.border)
        .bg(look.code_bg)
        .code(size, &look)
        .leading(1.7)
        .text_color(look.code_text)
        .child(selectable(id, lines));
    div()
        .when(first, |this| this.pt(px(8.)))
        .when(last, |this| {
            this.pb(px(12.)).border_b_1().border_color(look.border)
        })
        .child(measured(format!("prompt/{at}/text/{part}"), shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_comes_in_stretches_that_hold_all_of_it() {
        let whole = |text: &str| {
            parts(text)
                .iter()
                .map(|part| &text[part.clone()])
                .eq(["one\ntwo"])
        };
        assert!(whole("one\ntwo") && whole("one\ntwo\n"));
        assert_eq!(parts("").len(), 1, "an empty one is a line of its own");
        let text = "line\n".repeat(LINES * 2 + 3) + "end";
        let parts = parts(&text);
        assert_eq!(parts.len(), 3);
        let whole: Vec<&str> = parts.iter().map(|part| &text[part.clone()]).collect();
        assert_eq!(whole.join("\n"), text);
    }
}
