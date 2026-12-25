//! Undo edits: the files a reply edited, as the computer that ran it finds them, and taking them back
//! there once that is agreed to.
use super::acts;
use crate::{
    kit::{self, El, cancel, dialog, el, error, go, many, nums},
    model::{HasModel, Message},
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, FocusHandle, IntoElement, Render, SharedString, Task,
    Window,
};
use serde::Deserialize;
use serde_json::json;

const NAME: &str = "undo-files";

/// What the computer answered (`Preview`).
#[derive(Clone, Debug, Default, Deserialize)]
struct Preview {
    files: Vec<SharedString>,
    undone: bool,
}

/// What a reply did to a file, as far as it recorded that.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Did {
    added: usize,
    removed: usize,
    /// It made the file, which goes again.
    made: bool,
}

struct UndoDialog {
    chat: SharedString,
    run: SharedString,
    files: Vec<SharedString>,
    /// It asks which files there are, which can be left. Once files are being restored it stays.
    checking: bool,
    busy: bool,
    undone: bool,
    error: Option<SharedString>,
    first: FocusHandle,
    _checks: Option<Task<()>>,
}

/// The last reply of the chat whose edits were recorded and not taken back, by its run.
pub fn last_edits(chat: &str, cx: &App) -> Option<SharedString> {
    let held = cx.model().workspace.read(cx).held(chat)?;
    let messages = &held.read(cx).messages;
    let mut replies = messages.iter().rev().filter(|message| {
        let edits = message.file_changes.as_ref();
        message.is_reply()
            && !message.files_undone
            && edits.is_some_and(|changes| !changes.edits.is_empty())
    });
    replies.next()?.run_id.clone()
}

pub fn open(chat: &SharedString, run: SharedString, cx: &mut App) {
    let view = cx.new(|cx: &mut Context<UndoDialog>| {
        super::close_elsewhere(NAME, cx);
        let mut dialog = UndoDialog {
            chat: chat.clone(),
            run,
            files: Vec::new(),
            checking: true,
            busy: false,
            undone: false,
            error: None,
            first: cx.focus_handle().tab_stop(true),
            _checks: None,
        };
        dialog.check(cx);
        dialog
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

/// Asks the computer that ran the reply of `run` for its files, or to restore them. It reads the chat
/// as it is saved.
fn ask(
    chat: &SharedString,
    run: &SharedString,
    commit: bool,
    cx: &App,
) -> impl Future<Output = Result<Preview, SharedString>> + 'static + use<> {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let row = workspace.row(chat);
    let idle = row.is_some_and(|row| row.running().is_none());
    let connection = row.and_then(|row| row.settings.connection_id.clone());
    let host = workspace.host_of(connection.as_deref());
    let saved = workspace.saved();
    let asked = json!({
        "conversationId": chat, "runId": run, "connectionId": connection, "commit": commit,
    });
    async move {
        if !idle {
            return Err("The conversation changed. Reopen Undo.".into());
        }
        saved.await;
        let answer = model.client.at::<Preview>(&host, "undo_files", asked);
        answer.await.map_err(SharedString::from)
    }
}

/// What the reply did to `file`, whose path its computer tells from the folder of the chat on.
fn did(message: &Message, file: &str) -> Did {
    let plain = |path: &str| path.replace('\\', "/").to_lowercase();
    let wanted = plain(file);
    let is = |path: &str| {
        let path = plain(path);
        let before = path.strip_suffix(&wanted);
        before.is_some_and(|before| before.is_empty() || before.ends_with('/'))
    };
    let edits = message.file_changes.iter().flat_map(|changes| &changes.edits);
    let patches = edits.flat_map(|edit| &edit.files).filter(|patch| is(&patch.path));
    patches.fold(Did::default(), |did, patch| {
        let lines = patch.hunks.iter().flatten().flat_map(|hunk| &hunk.lines);
        let (added, removed) = lines.fold((0, 0), |(more, fewer), line| match line.as_bytes() {
            [b'+', ..] => (more + 1, fewer),
            [b'-', ..] => (more, fewer + 1),
            _ => (more, fewer),
        });
        Did {
            added: did.added + added,
            removed: did.removed + removed,
            made: did.made || patch.kind == "added",
        }
    })
}

impl UndoDialog {
    fn check(&mut self, cx: &mut Context<Self>) {
        let asked = ask(&self.chat, &self.run, false, cx);
        let (chat, run) = (self.chat.clone(), self.run.clone());
        self._checks = Some(cx.spawn(async move |dialog, cx| {
            let found = asked.await;
            let marked = match &found {
                Ok(found) if found.undone => {
                    cx.update(|cx| acts::mark_undone(&chat, &run, cx)).await
                }
                _ => Ok(()),
            };
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.checking = false;
                let failed = match found {
                    Ok(found) => {
                        (dialog.files, dialog.undone) = (found.files, found.undone);
                        marked.err()
                    }
                    Err(error) => Some(error),
                };
                dialog.error = failed;
                cx.notify();
            });
        }));
    }

    /// Restores the files, or only saves that they were restored. It goes on whether or not the
    /// dialog is still there to say how that went.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.checking || self.files.is_empty() {
            return;
        }
        self.busy = true;
        self.error = None;
        let (chat, run) = (self.chat.clone(), self.run.clone());
        let restored = (!self.undone).then(|| ask(&chat, &run, true, cx));
        let done_to = many(self.files.len(), "file", "files");
        cx.spawn(async move |dialog, cx: &mut AsyncApp| {
            let restored = match restored {
                Some(restored) => restored.await.map(|restored| restored.undone),
                None => Ok(true),
            };
            let done = match &restored {
                Ok(_) => cx.update(|cx| acts::mark_undone(&chat, &run, cx)).await,
                Err(error) => Err(error.clone()),
            };
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.busy = false;
                dialog.undone |= restored == Ok(true);
                match done {
                    Ok(()) => cx.defer(move |cx| {
                        super::close(NAME, cx);
                        kit::tell(format!("{done_to} as before."), cx);
                    }),
                    Err(error) => dialog.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A line for each file, with what the reply did to it.
    fn lines(&self, cx: &App) -> Vec<El> {
        let held = cx.model().workspace.read(cx).held(&self.chat);
        let messages = held.map(|chat| &chat.read(cx).messages);
        let mut messages = messages.into_iter().flatten();
        let reply = messages.find(|message| message.run_id.as_ref() == Some(&self.run));
        let lines = self.files.iter().map(|file| {
            let did = reply.map(|reply| did(reply, file)).unwrap_or_default();
            let gone = did.made.then(|| el("small").child("is removed"));
            let counts = (did.added + did.removed > 0).then(|| nums(did.added, did.removed));
            let mut says = vec![file.to_string()];
            says.extend(did.made.then(|| "is removed".to_owned()));
            el("div.line")
                .role("listitem")
                .says(says.join(", "))
                .child(el("span.name").child(el("span").child(file.clone())))
                .children(gone)
                .children(counts)
        });
        lines.collect()
    }
}

impl Render for UndoDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (busy, undone, own) = (self.busy, self.undone, cx.entity());
        let count = self.files.len();
        let does = match (busy, undone) {
            (true, _) => "Undoing…".to_owned(),
            (false, true) => "Save that".to_owned(),
            (false, false) if count == 0 => "Undo".to_owned(),
            (false, false) => format!("Undo {}", many(count, "file", "files")),
        };
        let says = |text: &'static str| el("p.none").says(text).child(text);
        let state = match (self.checking, count) {
            (true, _) => Some(says("Looking at the files…")),
            (false, 0) if self.error.is_none() => Some(says("No edits to undo.")),
            (false, _) if undone => Some(says("These edits are undone already.")),
            _ => None,
        };
        let files = (count > 0).then(|| {
            let list = el("div").key("undo-files/files").role("list").says("Files");
            list.children(self.lines(cx))
        });
        let note = "What commands did is not undone.";
        let close = |_: &mut Window, cx: &mut App| super::close(NAME, cx);
        dialog(NAME, "Undo edits")
            .busy(busy)
            .first(&self.first)
            .on_close(close)
            .children(files)
            .children(state)
            .child(el("p.d-note").says(note).child(note))
            .children(self.error.clone().map(error))
            .foot(
                cancel(if undone { "Close" } else { "Cancel" }, close)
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
    use serde_json::json;

    #[test]
    fn a_file_is_told_with_what_the_reply_did_to_it() {
        let patch = |path: &str, kind: &str, lines: &[&str]| {
            json!({ "path": path, "kind": kind, "hunks": [{ "oldStart": 1, "oldLines": 1,
                "newStart": 1, "newLines": 1, "lines": lines }] })
        };
        let message: Message = serde_json::from_value(json!({
            "id": "a", "role": "assistant", "status": "complete", "createdAt": "", "blocks": [],
            "fileChanges": { "revision": 1, "edits": [
                { "id": "1", "files": [patch(r"C:\tide\src\a.ts", "modified", &["-one", "+two", " three"])] },
                { "id": "2", "files": [patch("src/a.ts", "modified", &["+four"]),
                    patch("src/new.ts", "added", &["+all", "+of", "+it"])] },
            ] },
        }))
        .unwrap();
        let did = |file: &str| did(&message, file);
        assert_eq!(did(r"src\a.ts"), Did { added: 2, removed: 1, made: false });
        assert_eq!(did("src/new.ts"), Did { added: 3, removed: 0, made: true });
        assert_eq!(did("a.t"), Did::default());
        assert_eq!(did("rc/a.ts"), Did::default());
    }
}
