//! Undo edits (the page's `DIALOGS.undo`): the files a reply edited, or every reply of the chat, as the
//! computer that ran them finds them. Its reader chooses which of them are as before again, and can bring
//! those back while the toast that says so stands.
use super::{acts, rewinds::Marked};
use crate::{
    client::Host,
    kit::{self, El, Opens, cancel, dialog, el, error, go, many, nums},
    model::{HasModel, Message},
    work::changes::{Undone, path_key},
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, FocusHandle, IntoElement, Render, SharedString, Task,
    Window,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

const NAME: &str = "undo-files";
/// How high the files have room that are not known as it shows.
const ROOM: f32 = 240.;

/// What the computer answered (`Preview` in the core's undo.rs).
#[derive(Clone, Debug, Default, Deserialize)]
struct Preview {
    files: Vec<SharedString>,
    undone: bool,
    /// Each file by itself. None from a release that undoes all of them or nothing.
    #[serde(default)]
    parts: Option<Vec<Part>>,
    #[serde(default)]
    receipt: Option<SharedString>,
    #[serde(default)]
    marks: Vec<Marked>,
}

/// A file as it can be undone, with the name it had before where a reply renamed it.
#[derive(Clone, Debug, Default, Deserialize)]
struct Part {
    name: SharedString,
    /// What the edits of the replies call it.
    #[serde(default)]
    paths: Vec<SharedString>,
    #[serde(default)]
    undone: bool,
    /// It is not as the reply left it, which nobody undoes for its user.
    #[serde(default)]
    changed: bool,
}

/// What the replies did to a file, as far as they recorded that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Did {
    added: usize,
    removed: usize,
    /// One made the file, which goes again.
    made: bool,
}

/// The replies whose edits it is about.
#[derive(Clone)]
struct Edits {
    chat: SharedString,
    /// The one they are of, or with `whole` the last of all of them.
    run: SharedString,
    whole: bool,
}

/// What is asked of the computer that ran them.
#[derive(Default)]
struct Ask {
    commit: bool,
    /// These files alone, or in a look at them that each is told of by itself.
    files: Option<Vec<SharedString>>,
    /// The Undo to bring back, by its receipt.
    back: Option<SharedString>,
}

struct UndoDialog {
    of: Edits,
    parts: Vec<Part>,
    /// They can be chosen one by one.
    each: bool,
    /// Those that stay as they are.
    off: HashSet<SharedString>,
    /// It asks which files there are, which can be left. Once files are being restored it stays.
    checking: bool,
    busy: bool,
    error: Option<SharedString>,
    first: FocusHandle,
    opens: Opens,
    _checks: Option<Task<()>>,
}

/// The last reply of the chat some recorded edits of which stand, by its run.
pub fn last_edits(chat: &str, cx: &App) -> Option<SharedString> {
    let held = cx.model().workspace.read(cx).held(chat)?;
    let messages = &held.read(cx).messages;
    let mut replies = messages.iter().rev().filter(|message| {
        let edits = message.file_changes.as_ref();
        message.is_reply()
            && !message.all_undone()
            && edits.is_some_and(|changes| !changes.edits.is_empty())
    });
    replies.next()?.run_id.clone()
}

/// Opens it on the edits of the reply of `run`, or on those of the `whole` chat, whose last reply that is.
pub fn open(chat: &SharedString, run: SharedString, whole: bool, cx: &mut App) {
    let view = cx.new(|cx: &mut Context<UndoDialog>| {
        super::close_elsewhere(NAME, cx);
        let mut dialog = UndoDialog {
            of: Edits {
                chat: chat.clone(),
                run,
                whole,
            },
            parts: Vec::new(),
            each: true,
            off: HashSet::new(),
            checking: true,
            busy: false,
            error: None,
            first: cx.focus_handle().tab_stop(true),
            opens: Opens::new(cx, |dialog| &mut dialog.opens),
            _checks: None,
        };
        dialog.check(cx);
        dialog
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

impl Edits {
    fn host(&self, cx: &App) -> Host {
        let workspace = cx.model().workspace.read(cx);
        let row = workspace.row(&self.chat);
        let connection = row.and_then(|row| row.settings.connection_id.clone());
        workspace.host_of(connection.as_deref())
    }

    /// Asks the computer that ran them, which reads the chat as it is saved.
    fn ask(
        &self,
        ask: Ask,
        cx: &App,
    ) -> impl Future<Output = Result<Preview, SharedString>> + 'static + use<> {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let row = workspace.row(&self.chat);
        let idle = row.is_some_and(|row| row.running().is_none());
        // It may turn out meanwhile to be one that a workflow's run started.
        let refused = match crate::workflows::read_only(&self.chat, cx) {
            true => Some("A workflow works in this chat: its files stay as they are."),
            false => (!idle).then_some("The conversation changed. Reopen Undo."),
        };
        let connection = row.and_then(|row| row.settings.connection_id.clone());
        let host = workspace.host_of(connection.as_deref());
        let saved = workspace.saved();
        let mut asked = Map::new();
        asked.insert("conversationId".into(), json!(self.chat));
        asked.insert("runId".into(), json!(self.run));
        asked.insert("connectionId".into(), json!(connection));
        asked.insert("commit".into(), ask.commit.into());
        // A relay of an earlier release passes no call on that holds what it does not know.
        if let Some(files) = ask.files {
            asked.insert("files".into(), json!(files));
        }
        if self.whole {
            asked.insert("whole".into(), true.into());
        }
        if let Some(back) = ask.back {
            asked.insert("back".into(), json!(back));
        }
        async move {
            if let Some(refused) = refused {
                return Err(refused.into());
            }
            saved.await;
            let answer = model
                .client
                .at::<Preview>(&host, "undo_files", Value::Object(asked));
            answer.await.map_err(SharedString::from)
        }
    }

    /// Has this window's copy of the chat tell what `answer` says is undone.
    fn mark(&self, answer: &Preview, cx: &mut App) -> Task<Result<(), SharedString>> {
        let mut marks = answer.marks.clone();
        if marks.is_empty() && answer.undone {
            marks.push(Marked {
                run_id: self.run.clone(),
                files_undone: true,
                undone_edits: None,
            });
        }
        match marks.is_empty() {
            true => Task::ready(Ok(())),
            false => acts::mark_undone(&self.chat, marks, cx),
        }
    }

    /// Brings back what the Undo of `receipt` took.
    fn bring_back(&self, receipt: SharedString, cx: &mut App) {
        let ask = Ask {
            commit: true,
            back: Some(receipt),
            ..Ask::default()
        };
        let asked = self.ask(ask, cx);
        let of = self.clone();
        cx.spawn(async move |cx| {
            let done = match asked.await {
                Ok(answer) => cx.update(|cx| of.mark(&answer, cx)).await,
                Err(error) => Err(error),
            };
            if let Err(error) = done {
                cx.update(|cx| super::tell(error, cx));
            }
        })
        .detach();
    }

    /// What the replies did to the file of `part`, but for what is undone already.
    fn did(&self, part: &Part, cx: &App) -> Did {
        let held = cx.model().workspace.read(cx).held(&self.chat);
        let messages = held.map(|chat| &chat.read(cx).messages);
        let messages = messages.into_iter().flatten();
        let replies = messages.filter(|message| {
            message.is_reply() && (self.whole || message.run_id.as_ref() == Some(&self.run))
        });
        replies.fold(Did::default(), |did, reply| did.and(done_to(reply, part)))
    }
}

impl Did {
    fn and(self, other: Self) -> Self {
        Self {
            added: self.added + other.added,
            removed: self.removed + other.removed,
            made: self.made || other.made,
        }
    }
}

/// What the reply did to the file of `part`.
fn done_to(message: &Message, part: &Part) -> Did {
    let undone = Undone::of(message);
    let names: Vec<String> = part.paths.iter().map(|path| path_key(path)).collect();
    // A checkpoint of an earlier release tells a file from the folder of the chat on.
    let plain = |path: &str| path.replace('\\', "/").to_lowercase();
    let wanted = plain(&part.name);
    let is = |path: &str| match names.is_empty() {
        true => {
            let path = plain(path);
            let before = path.strip_suffix(&wanted);
            before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
        }
        false => names.contains(&path_key(path)),
    };
    let edits = message
        .file_changes
        .iter()
        .flat_map(|changes| &changes.edits);
    let patches = edits.flat_map(|edit| &edit.files);
    let patches = patches.filter(|patch| is(&patch.path) && !undone.holds(&patch.path));
    patches.fold(Did::default(), |did, patch| {
        let lines = patch.hunks.iter().flatten().flat_map(|hunk| &hunk.lines);
        let (added, removed) = lines.fold((0, 0), |(more, fewer), line| match line.as_bytes() {
            [b'+', ..] => (more + 1, fewer),
            [b'-', ..] => (more, fewer + 1),
            _ => (more, fewer),
        });
        did.and(Did {
            added,
            removed,
            made: patch.kind == "added",
        })
    })
}

impl UndoDialog {
    fn check(&mut self, cx: &mut Context<Self>) {
        let each = Ask {
            files: Some(Vec::new()),
            ..Ask::default()
        };
        let asked = self.of.ask(each, cx);
        let elsewhere = self.of.host(cx) != Host::Here;
        self._checks = Some(cx.spawn(async move |dialog, cx| {
            let mut found = asked.await;
            if found.is_err() && elsewhere {
                // A relay of an earlier release knows no more than all of one reply's files.
                let again = dialog.update(cx, |dialog, cx| {
                    dialog.of.whole = false;
                    dialog.of.ask(Ask::default(), cx)
                });
                let Ok(again) = again else { return };
                found = again.await;
            }
            let marked = dialog.update(cx, |dialog, cx| match &found {
                Ok(found) => dialog.of.mark(found, cx),
                Err(_) => Task::ready(Ok(())),
            });
            let Ok(marked) = marked else { return };
            let marked = marked.await;
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.checking = false;
                dialog.opens.came();
                dialog.error = match found {
                    Ok(found) => {
                        dialog.take(found);
                        marked.err()
                    }
                    Err(error) => Some(error),
                };
                cx.notify();
            });
        }));
    }

    fn take(&mut self, found: Preview) {
        self.each = found.parts.is_some();
        self.parts = found.parts.unwrap_or_else(|| {
            let files = found.files.into_iter();
            let parts = files.map(|name| Part {
                name,
                undone: found.undone,
                ..Part::default()
            });
            parts.collect()
        });
        self.parts.retain(|part| !part.undone);
        let changed = self.parts.iter().filter(|part| part.changed);
        self.off = changed.map(|part| part.name.clone()).collect();
    }

    fn chosen(&self) -> impl Iterator<Item = &Part> {
        self.parts
            .iter()
            .filter(|part| !self.off.contains(&part.name))
    }

    /// Undoes the chosen files. It goes on whether or not the dialog is still there to say how that went.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        let count = self.chosen().count();
        if self.busy || self.checking || count == 0 {
            return;
        }
        self.busy = true;
        self.error = None;
        let some = count < self.parts.len();
        let ask = Ask {
            commit: true,
            files: some.then(|| self.chosen().map(|part| part.name.clone()).collect()),
            back: None,
        };
        let asked = self.of.ask(ask, cx);
        let of = self.of.clone();
        cx.spawn(async move |dialog, cx: &mut AsyncApp| {
            let answer = asked.await;
            let done = match &answer {
                Ok(answer) => cx.update(|cx| of.mark(answer, cx)).await,
                Err(error) => Err(error.clone()),
            };
            let receipt = answer.ok().and_then(|answer| answer.receipt);
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.busy = false;
                dialog.error = done.clone().err();
                cx.notify();
            });
            if done.is_err() {
                return;
            }
            cx.update(|cx| {
                super::close(NAME, cx);
                let says = format!("{} as before.", many(count, "file", "files"));
                match receipt {
                    Some(receipt) => {
                        let back = move |_: &mut Window, cx: &mut App| {
                            of.bring_back(receipt.clone(), cx);
                        };
                        kit::tell_with(says, "Bring back", back, cx);
                    }
                    None => kit::tell(says, cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle(&mut self, name: &SharedString, cx: &mut Context<Self>) {
        if !self.off.remove(name) {
            self.off.insert(name.clone());
        }
        cx.notify();
    }

    /// A line for each file, with what the replies did to it.
    fn lines(&self, cx: &mut Context<Self>) -> Vec<El> {
        let lines = self.parts.iter().map(|part| {
            let did = self.of.did(part, cx);
            let note = match (part.changed, did.made) {
                (true, _) => Some("changed since"),
                (false, made) => made.then_some("is removed"),
            };
            let counts = (did.added + did.removed > 0).then(|| nums(did.added, did.removed));
            let mut says = vec![part.name.to_string()];
            says.extend(note.map(str::to_owned));
            let says = says.join(", ");
            let name = el("span.name").child(el("span").child(part.name.clone()));
            let small = note.map(|note| el("small").child(note));
            if !self.each {
                let line = el("div.line").role("listitem").says(says);
                return line.child(name).children(small).children(counts);
            }
            let (on, idle) = (!self.off.contains(&part.name), self.busy || part.changed);
            let key = |of: &str| SharedString::from(format!("undo-files/{of}{}", part.name));
            let own = cx.entity();
            let toggles = {
                let name = part.name.clone();
                move |cx: &mut App| own.update(cx, |dialog, cx| dialog.toggle(&name, cx))
            };
            let by_box = toggles.clone();
            let check = el("input")
                .attr("type", "checkbox")
                .role("checkbox")
                .key(key("check/"))
                .says(says)
                .checked(on)
                .ticked(on)
                .disabled(idle)
                .press(move |_, _, cx| {
                    cx.stop_propagation();
                    by_box(cx);
                });
            el("label.check-line")
                .key(key("line/"))
                .child(check)
                .child(name)
                .children(small)
                .children(counts)
                .pointed(
                    (!idle)
                        .then_some(move |_: &kit::Press, _: &mut Window, cx: &mut App| toggles(cx)),
                )
        });
        lines.collect()
    }
}

impl Render for UndoDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (busy, own) = (self.busy, cx.entity());
        let count = self.chosen().count();
        let does = match (busy, count) {
            (true, _) => "Undoing…".to_owned(),
            (false, 0) => "Undo".to_owned(),
            (false, count) => format!("Undo {}", many(count, "file", "files")),
        };
        let says = |text: &'static str| el("p.none").says(text).child(text);
        let state = match (self.checking, self.parts.is_empty()) {
            (true, _) => Some(says("Looking at the files…")),
            (false, true) if self.error.is_none() => Some(says("No edits to undo.")),
            _ => None,
        };
        let files = (!self.parts.is_empty()).then(|| {
            let list = el("div.undo-files");
            let list = list.key("undo-files/files").says("Files");
            let list = list.role(if self.each { "group" } else { "list" });
            list.children(self.lines(cx))
        });
        let note = "What commands did is not undone.";
        let close = |_: &mut Window, cx: &mut App| super::close(NAME, cx);
        dialog(NAME, "Undo edits")
            .opens(&self.opens)
            .with_room(ROOM)
            .busy(busy)
            .first(&self.first)
            .on_close(close)
            .children(files)
            .children(state)
            .child(el("p.d-note").says(note).child(note))
            .children(self.error.clone().map(error))
            .foot(
                cancel("Cancel", close)
                    .key("undo-files/cancel")
                    .focused_by(&self.first)
                    .disabled(busy),
            )
            .foot(
                go(does)
                    .key("undo-files/confirm")
                    .disabled(busy || self.checking || count == 0)
                    .press(move |_, _, cx| own.update(cx, |dialog, cx| dialog.confirm(cx))),
            )
            .draw(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_told_with_what_the_reply_did_to_it() {
        let patch = |path: &str, kind: &str, lines: &[&str]| {
            json!({ "path": path, "kind": kind, "hunks": [{ "oldStart": 1, "oldLines": 1,
                "newStart": 1, "newLines": 1, "lines": lines }] })
        };
        let mut message: Message = serde_json::from_value(json!({
            "id": "a", "role": "assistant", "status": "complete", "createdAt": "", "blocks": [],
            "fileChanges": { "revision": 1, "edits": [
                { "id": "1", "files": [patch(r"C:\tide\src\a.ts", "modified", &["-one", "+two", " three"])] },
                { "id": "2", "files": [patch("src/a.ts", "modified", &["+four"]),
                    patch("src/new.ts", "added", &["+all", "+of", "+it"])] },
            ] },
        }))
        .unwrap();
        // One of an earlier release tells it from its folder on.
        let did = |message: &Message, name: &str, paths: &[&str]| {
            let paths = paths.iter().map(|path| (*path).to_owned().into()).collect();
            let name = name.to_owned().into();
            done_to(
                message,
                &Part {
                    name,
                    paths,
                    ..Part::default()
                },
            )
        };
        let all = Did {
            added: 2,
            removed: 1,
            made: false,
        };
        assert_eq!(did(&message, r"src\a.ts", &[]), all);
        assert_eq!(
            did(&message, r"src\a.ts", &["src/a.ts", r"C:\tide\src\a.ts"]),
            all
        );
        assert_eq!(
            did(&message, r"src\a.ts", &["src/a.ts"]),
            Did {
                removed: 0,
                added: 1,
                ..all
            }
        );
        assert_eq!(
            did(&message, "src/new.ts", &[]),
            Did {
                added: 3,
                removed: 0,
                made: true
            }
        );
        assert_eq!(did(&message, "a.t", &[]), Did::default());
        assert_eq!(did(&message, "rc/a.ts", &[]), Did::default());
        // What is undone is not undone again.
        let edits = json!({ "revision": 1, "files": ["src/new.ts"] });
        message.undone_edits = serde_json::from_value(edits).unwrap();
        assert_eq!(did(&message, "src/new.ts", &["src/new.ts"]), Did::default());
        assert_eq!(did(&message, r"src\a.ts", &[]), all);
    }
}
