//! Undo file edits (UndoFilesDialog.svelte): the files a reply edited, as the computer that ran it finds
//! them, and taking them back there once confirmed.
use super::acts;
use crate::{
    look::HasLook,
    model::HasModel,
    ui::{
        Button, CodeStyles, Kind, TextStyles, dialog, dialog_actions, dialog_error, dialog_text,
        measured, scroll_box, selectable,
    },
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Task, Window, div, prelude::*, px,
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

struct UndoDialog {
    chat: SharedString,
    run: SharedString,
    files: Vec<SharedString>,
    /// It asks which files there are, which can be left. Once files are being restored it stays.
    checking: bool,
    busy: bool,
    undone: bool,
    error: Option<SharedString>,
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
                    Ok(()) => cx.defer(|cx| super::close(NAME, cx)),
                    Err(error) => dialog.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for UndoDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let (busy, undone) = (self.busy, self.undone);
        let files = (!self.files.is_empty()).then(|| {
            let files = self.files.iter().enumerate().map(|(at, file)| {
                let id = SharedString::from(format!("undo-files/{at}"));
                div().child(selectable(id, file.clone()))
            });
            let files = div()
                .id("undo-files/named")
                .role(Role::List)
                .aria_label("Files to restore")
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(12.))
                .py(px(8.))
                .code(look.text_sm, &look)
                .leading(look.leading_normal)
                .children(files);
            let files = scroll_box("undo-files/list")
                .max_h(px(220.))
                .border_1()
                .border_color(look.border)
                .rounded(look.radius_md)
                .bg(look.surface_1)
                .child(files);
            measured("undo-files/files", files)
        });
        let says = |text: &'static str, cx: &App| dialog_text(cx).child(text);
        let does = match (busy, undone) {
            (true, _) => "Restoring…",
            (false, true) => "Save status",
            (false, false) => "Undo edits",
        };
        let cancel = Button::new("undo-files/cancel", if undone { "Close" } else { "Cancel" })
            .disabled(busy)
            .on_click(|_, _, cx| super::close(NAME, cx));
        let confirm = Button::new("undo-files/confirm", does)
            .kind(Kind::Primary)
            .disabled(busy || self.checking || self.files.is_empty())
            .on_click(cx.listener(|dialog, _, _, cx| dialog.confirm(cx)));
        let error = self.error.clone();
        dialog(NAME, "Undo file edits")
            .busy(busy)
            .on_close(|_, cx| super::close(NAME, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(says(
                        "Created files are removed. Shell commands and external actions are not undone.",
                        cx,
                    ))
                    .when(self.checking, |this| {
                        this.child(says("Checking files on the execution computer…", cx))
                    })
                    .children(files)
                    .when(undone, |this| {
                        this.child(says("These edits have been undone.", cx))
                    })
                    .children(error.map(|error| dialog_error(error, cx)))
                    .child(dialog_actions(cx).child(cancel).child(confirm)),
            )
    }
}
