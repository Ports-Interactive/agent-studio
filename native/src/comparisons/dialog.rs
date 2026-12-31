//! Putting a picked run's changes into the comparison's folder, or removing
//! its worktrees, on the computer that made them.
use super::list;
use crate::{
    format,
    kit::{El, Opens, cancel, dialog, el, go},
    model::{HasModel, folder_name, settings::Comparison},
};
use gpui_kit::{App, AppContext as _, Context, IntoElement, Render, SharedString, Window};
use serde::Deserialize;
use serde_json::{Value, json};

/// What the dialog is called among what lies over the window.
const DIALOG: &str = "comparison-dialog";
/// How high the files of a run have room that are not read as it shows.
const ROOM: f32 = 240.;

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
    opens: Opens,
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
    let dialog = cx.new(|cx| {
        let mut dialog = ComparisonDialog {
            doing,
            comparison: comparison.id.clone(),
            run: picked.and_then(|run| run.worktree).unwrap_or_default(),
            folder: folder.to_owned().into(),
            runs: runs.map(|run| run.conversation_id.clone()).collect(),
            files: Vec::new(),
            checking: doing == Doing::Apply,
            busy: false,
            error: None,
            opens: Opens::new(cx, |dialog: &mut ComparisonDialog| &mut dialog.opens),
        };
        match doing {
            Doing::Apply => dialog.check(cx),
            Doing::Remove => dialog.opens.came(),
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
                dialog.opens.came();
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
        let apply = self.doing == Doing::Apply;
        let (title, does) = match self.doing {
            Doing::Apply => (format!("Apply to {}", self.folder), "Apply"),
            Doing::Remove => ("Remove the worktrees?".to_owned(), "Remove"),
        };
        let says = match () {
            () if !apply => Some(format!(
                "The worktrees of {} runs go, with their branches and every change in them.",
                self.runs.len()
            )),
            () if self.checking => Some("Looks at what the run changed…".into()),
            () if self.files.is_empty() && self.error.is_none() => {
                Some("This run changed no files.".into())
            }
            () => None,
        };
        let says = says.map(|says| {
            el(if apply { "p.none" } else { "p" })
                .key("says")
                .child(says)
        });
        let files = self.files.iter().map(|file| {
            let path = el("span").title(file.path.clone()).child(file.path.clone());
            el("div.line")
                .child(el("span.name").child(path))
                .child(el("small").child(file.status.clone()))
        });
        let files: Vec<El> = files.collect();
        let error = self.error.clone();
        let error = error.map(|error| el("p.error").key("error").role("alert").child(error));
        let own = cx.weak_entity();
        let confirms = go(if self.busy { "On its way…" } else { does })
            .class_if(!apply, "danger")
            .key("confirm")
            .disabled(self.busy || !self.is_ready())
            .press(move |_, _, cx| {
                let _ = own.update(cx, |dialog, cx| dialog.confirm(cx));
            });
        let whole = dialog(DIALOG, title)
            .opens(&self.opens)
            .with_room(ROOM)
            .busy(self.busy)
            .on_close(|_, cx| close(cx));
        let whole = if apply { whole } else { whole.size("small") };
        whole
            .children(says)
            .children(files)
            .children(error)
            .foot(cancel("Cancel", |_, cx| close(cx)).disabled(self.busy))
            .foot(confirms)
            .draw(window, cx)
    }
}
