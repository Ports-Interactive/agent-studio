//! ComparisonDialog.svelte: putting a picked run's changes into the comparison's folder, or removing
//! its worktrees, on the computer that made them.
use super::list;
use crate::{
    format,
    look::HasLook,
    model::{HasModel, folder_name, settings::Comparison},
    ui::{
        Button, Kind, TextStyles, Width, dialog, dialog_actions, dialog_error, dialog_room,
        dialog_text, scroll_box,
    },
    worktrees::path_in,
};
use gpui_kit::{
    App, AppContext as _, Context, FontWeight, IntoElement, ParentElement, Render, Role,
    SharedString, Styled, Window, div, prelude::*, px,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// What the dialog is called among what lies over the window.
const DIALOG: &str = "comparison";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Doing {
    /// The picked run's changes go into the folder.
    Apply,
    /// The worktrees go, with every change in them.
    Remove,
}

/// A file a run changed since the snapshot.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Change {
    path: SharedString,
    status: SharedString,
}

pub(super) struct ComparisonDialog {
    doing: Doing,
    comparison: SharedString,
    /// The picked run's worktree, which Apply takes its changes from.
    run: u64,
    folder: SharedString,
    runs: Vec<SharedString>,
    files: Vec<Change>,
    /// What the run changed is being read.
    checking: bool,
    busy: bool,
    error: Option<SharedString>,
}

pub(super) fn open(doing: Doing, comparison: &Comparison, cx: &mut App) {
    let picked = comparison.picked.as_ref();
    let picked = comparison
        .runs
        .iter()
        .find(|run| Some(&run.conversation_id) == picked);
    let folder = comparison.location.as_ref().filter(|it| it.has_folder());
    let folder = folder.map_or("the folder", |folder| folder_name(&folder.path));
    let runs = comparison.runs.iter();
    let dialog = ComparisonDialog {
        doing,
        comparison: comparison.id.clone(),
        run: picked.and_then(|run| run.worktree).unwrap_or_default(),
        folder: folder.to_owned().into(),
        runs: runs.map(|run| run.conversation_id.clone()).collect(),
        files: Vec::new(),
        checking: doing == Doing::Apply,
        busy: false,
        error: None,
    };
    let dialog = cx.new(|cx| {
        if doing == Doing::Apply {
            dialog.check(cx);
        }
        dialog
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(DIALOG, dialog, cx));
}

fn close(cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(DIALOG, cx));
}

impl ComparisonDialog {
    fn changes(
        &self,
        apply: bool,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, Result<Vec<Change>, String>> {
        let asked = json!({ "comparisonId": self.comparison, "run": self.run, "apply": apply });
        cx.model().client.call("comparison_changes", asked)
    }

    /// Reads what the run changed.
    fn check(&self, cx: &mut Context<Self>) {
        let changes = self.changes(false, cx);
        cx.spawn(async move |dialog, cx| {
            let changes = changes.await;
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.checking = false;
                match changes {
                    Ok(files) => dialog.files = files,
                    Err(error) => dialog.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether there is something to do.
    fn is_ready(&self) -> bool {
        !self.checking && (self.doing == Doing::Remove || !self.files.is_empty())
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.is_ready() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (doing, id) = (self.doing, self.comparison.clone());
        let applied = (doing == Doing::Apply).then(|| self.changes(true, cx));
        let runs = self.runs.clone();
        cx.spawn(async move |dialog, cx| {
            let done = match applied {
                Some(applied) => applied.await.map(|_| ()),
                None => {
                    release(&runs, cx).await;
                    let removed = cx.update(|cx| remove(&id, cx));
                    removed.await
                }
            };
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.busy = false;
                match done {
                    Ok(()) => {
                        let field = match doing {
                            Doing::Apply => "applied",
                            Doing::Remove => "removed",
                        };
                        mark(&id, field, cx);
                        close(cx);
                    }
                    Err(error) => dialog.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Notes in a comparison that something was done with it just now.
fn mark(id: &str, field: &'static str, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    let now = format::now();
    workspace.update(cx, |workspace, cx| {
        let done = Some(Value::from(format::iso(now)));
        workspace.change_settings(|raw| list::change(raw, id, now, &[(field, done)]), cx);
    });
}

/// Lets go of the runs' parked CLIs, whose working folders are the worktrees (`releaseRuns`).
async fn release(runs: &[SharedString], cx: &mut gpui_kit::AsyncApp) {
    let released: Vec<_> = cx.update(|cx| {
        let model = cx.model();
        let runs = runs.iter();
        let released = runs.map(|run| {
            let asked = json!({ "conversationId": run, "closed": false });
            model.client.call::<Value>("release_conversation", asked)
        });
        released.collect()
    });
    // One that cannot be let go of is what the removal then says.
    futures::future::join_all(released).await;
}

/// Has this computer remove the worktrees of the comparison `id` and their branches.
pub(super) fn remove(
    id: &str,
    cx: &App,
) -> futures::future::BoxFuture<'static, Result<(), String>> {
    let asked = json!({ "comparisonId": id });
    cx.model().client.call("remove_comparison_worktrees", asked)
}

impl Render for ComparisonDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.look();
        let apply = self.doing == Doing::Apply;
        let (title, does, doing) = match self.doing {
            Doing::Apply => ("Apply to folder", "Apply", "Applying…"),
            Doing::Remove => ("Remove worktrees", "Remove", "Removing…"),
        };
        let said = match self.doing {
            Doing::Apply => format!(
                "The picked run's changes go into {} as uncommitted changes.",
                self.folder
            ),
            Doing::Remove => format!(
                "The worktrees of {} runs and their branches are removed, with every change in them.",
                self.runs.len()
            ),
        };
        let status = match () {
            () if !apply => None,
            () if self.checking => Some("Checking the run's worktree…"),
            () if self.files.is_empty() && self.error.is_none() => {
                Some("This run changed no files.")
            }
            () => None,
        };
        let status = status.map(|status| {
            let status = dialog_text(cx).id("status").child(status);
            status.role(Role::Status)
        });
        let files = (!self.files.is_empty()).then(|| {
            // Beside each file's status, within the list's border and padding.
            let status = look.text_px(64.);
            let room = dialog_room(Width::Form, window, cx) - status - px(10. + 24. + 2.);
            let rows = self.files.iter().map(|file| {
                let path = path_in(&file.path, room, look.text_sm, window, cx);
                let color = match &*file.status {
                    "added" => look.diff_add_text,
                    "deleted" => look.diff_remove_text,
                    _ => look.text_muted,
                };
                div()
                    .flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_none()
                            .w(status)
                            .text_color(color)
                            .child(file.status.clone()),
                    )
                    .child(div().min_w(px(0.)).child(path))
            });
            let rows: Vec<_> = rows.collect();
            let list = div()
                .id("files")
                .role(Role::List)
                .aria_label("Files to change")
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(12.))
                .py(px(8.))
                .children(rows);
            scroll_box("compare-files")
                .max_h(px(240.))
                .border_1()
                .border_color(look.border)
                .rounded(look.radius_md)
                .bg(look.surface_1)
                .text_color(look.text)
                .font(look.code.font(FontWeight(400.)))
                .text_size(look.text_sm)
                .leading(look.leading_normal)
                .child(list)
        });
        let kind = if apply { Kind::Primary } else { Kind::Danger };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(dialog_text(cx).child(said))
            .children(status)
            .children(files)
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(
                dialog_actions(cx)
                    .child(
                        Button::new("cancel", "Cancel")
                            .disabled(self.busy)
                            .on_click(|_, _, cx| close(cx)),
                    )
                    .child(
                        Button::new("confirm", if self.busy { doing } else { does })
                            .kind(kind)
                            .disabled(self.busy || !self.is_ready())
                            .on_click(cx.listener(|dialog, _, _, cx| dialog.confirm(cx))),
                    ),
            );
        dialog(DIALOG, title)
            .busy(self.busy)
            .on_close(|_, cx| close(cx))
            .child(content)
    }
}
