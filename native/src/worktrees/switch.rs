//! Puts a new chat's folder on another branch when that is the user's to decide, since uncommitted
//! changes are in the way or other chats work in the folder.
use super::repository::{self, Changes, Handling, Switched};
use crate::{
    kit::{El, cancel, dialog, el, go, nums, shut_dialog, sure},
    model::{HasModel, Location},
};
use futures::channel::oneshot;
use gpui_kit::{
    App, AppContext as _, Context, FocusHandle, IntoElement, Render, SharedString, Window,
};

/// What the dialog is called among what lies over the window.
pub(super) const DIALOG: &str = "switch-branch";

pub(super) struct SwitchBranch {
    environment: SharedString,
    path: SharedString,
    branch: SharedString,
    /// The branch, or the commit, the folder is on.
    current: SharedString,
    /// How many other chats are replying in the folder.
    working: usize,
    /// What the folder has uncommitted, once that is in the way.
    changes: Option<Changes>,
    /// It switches, with the changes handled so.
    busy: Option<Option<Handling>>,
    error: Option<SharedString>,
    first: FocusHandle,
    /// Told what became of the switch, or none once it was given up.
    close: Option<oneshot::Sender<Option<Switched>>>,
}

impl SwitchBranch {
    pub fn new(
        folder: &Location,
        branch: &SharedString,
        current: SharedString,
        working: usize,
        changes: Option<Changes>,
        close: oneshot::Sender<Option<Switched>>,
        cx: &App,
    ) -> Self {
        Self {
            environment: folder.environment_id.clone(),
            path: folder.path.clone(),
            branch: branch.clone(),
            current,
            working,
            changes,
            busy: None,
            error: None,
            first: cx.focus_handle().tab_stop(true),
            close: Some(close),
        }
    }

    pub fn open(self, cx: &mut App) {
        let dialog = cx.new(|_| self);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.open(DIALOG, dialog, cx));
    }

    fn finish(&mut self, switched: Option<Switched>, cx: &mut Context<Self>) {
        if let Some(close) = self.close.take() {
            let _ = close.send(switched);
        }
        shut_dialog(DIALOG, cx);
    }

    fn go(&mut self, handling: Option<Handling>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(handling);
        self.error = None;
        cx.notify();
        let asked = repository::switch(&self.environment, &self.path, &self.branch, handling, cx);
        cx.spawn(async move |dialog, cx| {
            let switched = asked.await;
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.busy = None;
                match switched {
                    Ok(Switched::Changes(changes)) => dialog.changes = Some(changes),
                    Ok(switched) => dialog.finish(Some(switched), cx),
                    Err(error) => dialog.error = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Does `act` as a button is pressed.
    fn does(
        cx: &Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
        let (dialog, act) = (cx.weak_entity(), std::rc::Rc::new(act));
        move |window, cx| {
            let _ = dialog.update(cx, |dialog, cx| act(dialog, window, cx));
        }
    }

    /// One way to handle what is not committed: its name, and what becomes of it.
    fn way(&self, handling: Handling, name: &'static str, note: String, cx: &Context<Self>) -> El {
        let busy = self.busy == Some(Some(handling));
        let does = Self::does(cx, move |dialog, window, cx| match handling {
            Handling::Discard => {
                let own = cx.entity();
                let runs = move |_: &mut Window, cx: &mut App| {
                    own.update(cx, |dialog, cx| dialog.go(Some(Handling::Discard), cx));
                };
                let asks = sure("Discard the changes?", "Discard").danger();
                asks.text("They cannot be brought back.")
                    .ask(runs, window, cx);
            }
            _ => dialog.go(Some(handling), cx),
        });
        let key = match handling {
            Handling::Stash => "stash",
            Handling::Commit => "commit",
            Handling::Discard => "discard",
        };
        el("button")
            .key(key)
            .class_if(handling == Handling::Discard, "danger")
            .disabled(self.busy.is_some())
            .child(el("span").child(name))
            .child(el("small").child(if busy {
                "On its way…".to_owned()
            } else {
                note
            }))
            .press(move |_, window, cx| does(window, cx))
    }
}

impl Render for SwitchBranch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy.is_some();
        let code = |name: &SharedString| el("code").child(name.clone());
        let working = (self.working > 0).then(|| {
            let chats = match self.working {
                1 => "Another chat works in this folder.".to_owned(),
                several => format!("{several} other chats work in this folder."),
            };
            el("p").child(chats)
        });
        let shuts = Self::does(cx, |dialog, _, cx| dialog.finish(None, cx));
        let mut dialog = dialog(DIALOG, format!("Switch to {}", self.branch))
            .size("small")
            .busy(busy)
            .on_close(shuts.clone());
        match self.changes {
            Some(changes) => {
                let files = if changes.files == 1 { "file" } else { "files" };
                let text = format!(
                    " has changes in {} {files} that are not committed. ",
                    changes.files
                );
                let lines = nums(changes.additions as usize, changes.deletions as usize);
                let says = el("p").child(code(&self.current)).child(text).child(lines);
                let ways = el("div.choices")
                    .child(self.way(
                        Handling::Stash,
                        "Stash them",
                        "To take out again later".into(),
                        cx,
                    ))
                    .child(self.way(
                        Handling::Commit,
                        "Commit them as WIP",
                        format!("On {}", self.current),
                        cx,
                    ))
                    .child(self.way(Handling::Discard, "Discard them", "For good".into(), cx));
                dialog = dialog.child(says).children(working).child(ways);
            }
            None => {
                let says = el("p")
                    .child("Every chat in this folder then works on ")
                    .child(code(&self.branch))
                    .child(".");
                let goes = Self::does(cx, |dialog, _, cx| dialog.go(None, cx));
                let acts = el("div.acts")
                    .child(
                        go(if busy { "Switches…" } else { "Switch" })
                            .key("switch")
                            .focused_by(&self.first)
                            .disabled(busy)
                            .press(move |_, window, cx| goes(window, cx)),
                    )
                    .child(cancel("Cancel", shuts).disabled(busy));
                dialog = dialog
                    .first(&self.first)
                    .children(working)
                    .child(says)
                    .child(acts);
            }
        }
        let error = self.error.clone();
        let error = error.map(|error| el("p.error").key("switch-error").role("alert").child(error));
        dialog.children(error).draw(window, cx)
    }
}
