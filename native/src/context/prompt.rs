//! The Native prompt tab (NativeInstructions.svelte): the instructions the chat's own session recorded, as
//! its computer reads them from there. Their text is held only while the tab shows, and goes with a
//! failed reading, another account or another model: it never enters what is kept or saved.
use super::parts::{named, quiet, trouble};
use crate::{
    format::{self, Look, Millis},
    kit::{self, Child, Press, cancel, dialog, el, go, ib, icon, shut_dialog},
    model::{HasModel, sources::Selection},
    ui::{Rows, rows, selectable},
};
use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, IntoElement, Render, SharedString, Styled as _,
    Task, Window, px,
};
use serde::Deserialize;
use serde_json::json;
use std::{ops::Range, rc::Rc};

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
            _reading: None,
        };
        prompt.read(cx);
        prompt
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.error = None;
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

    /// The texts it recorded, each of which opens whole.
    pub fn draw(&mut self, cx: &mut Context<Self>) -> Vec<Child> {
        let mut all: Vec<Child> = Vec::new();
        if self.selection.chat.is_none() {
            return vec![quiet("Send a message first.").into()];
        }
        all.extend(self.error.clone().map(|error| Child::from(trouble(error))));
        if self.loading && self.recorded.is_none() {
            all.push(quiet("Reading…").into());
        }
        let notice = self.recorded.as_ref().map(|recorded| recorded.notice.clone());
        let notice = notice.filter(|notice| !notice.is_empty());
        all.extend(notice.map(|notice| Child::from(quiet(notice))));
        for (at, text) in self.texts.iter().enumerate() {
            let said = text.recorded.clone().unwrap_or("Added now, by this version".into());
            let size = format::bytes(text.text.len() as u64);
            let texts = self.texts.clone();
            let row = el("button.line")
                .key(SharedString::from(format!("prompt/{at}")))
                .child(icon("scroll-text", 15.))
                .child(named(text.label.clone(), said))
                .child(el("small").child(size))
                .press(move |_, window, cx| Whole::open(&texts, at, window, cx));
            all.push(row.into());
        }
        if let Some(recorded) = &self.recorded {
            let says = match self.loading {
                true => "Reading…".to_owned(),
                false => format!("Read {}", format::time(recorded.checked_at, Look::Time)),
            };
            let again = ib("refresh-cw", "Read again")
                .key("prompt/again")
                .disabled(self.loading)
                .press(cx.listener(|prompt: &mut Self, _: &Press, _, cx| prompt.read(cx)));
            all.push(el("div.acts").child(el("small").child(says)).child(again).into());
        }
        all
    }
}

const WHOLE: &str = "recorded-prompt";

/// One of the texts whole, over the window. It goes with what recorded it.
struct Whole {
    texts: Rc<Vec<Text>>,
    at: usize,
    list: Rows,
}

impl Whole {
    fn open(texts: &Rc<Vec<Text>>, at: usize, window: &mut Window, cx: &mut App) {
        let list = Rows::new(600.);
        let parts = texts[at].parts.len();
        list.list((0..parts).map(|part| SharedString::from(part.to_string())));
        let own = Self {
            texts: texts.clone(),
            at,
            list,
        };
        let view = cx.new(|_| own);
        kit::open_dialog(WHOLE, view, window, cx);
    }
}

impl Render for Whole {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = |_: &mut Window, cx: &mut App| shut_dialog(WHOLE, cx);
        let (texts, at) = (self.texts.clone(), self.at);
        let own = texts.clone();
        let list = rows("prompt/whole", &self.list, move |part, _, _| {
            let text = &own[at];
            let lines = text.text[text.parts[part].clone()].to_owned();
            let id = SharedString::from(format!("prompt/{at}/text/{part}"));
            selectable(id, lines).into_any_element()
        });
        let high = window.viewport_size().height * 0.6;
        let text = el("div.d-text").put(list.w_full().h(high.max(px(200.))));
        let copied = texts.clone();
        dialog(WHOLE, texts[at].label.clone())
            .size("wide")
            .on_close(close)
            .child(text)
            .foot(cancel("Close", close))
            .foot(go("Copy").key("prompt/copy").press(move |_, _, cx| {
                let text = copied[at].text.to_string();
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                kit::tell("Copied.", cx);
            }))
            .draw(window, cx)
    }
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
