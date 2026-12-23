//! SwitchBranchDialog.svelte: puts a new chat's folder on another branch when that is the user's to
//! decide, since uncommitted changes are in the way or other chats work in the folder.
use super::repository::{self, Changes, Handling, Switched};
use crate::{
    look::HasLook,
    model::{HasModel, Location},
    ui::{Button, Kind, TextStyles, dialog, dialog_actions, dialog_error, dialog_text},
};
use futures::channel::oneshot;
use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, FontWeight, HighlightStyle, IntoElement,
    ParentElement, Render, SharedString, Styled, StyledText, Window, div, px,
};

/// What the dialog is called among what lies over the window.
pub(super) const DIALOG: &str = "switch-branch";

/// What it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Busy {
    Switching,
    With(Handling),
}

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
    discarding: bool,
    busy: Option<Busy>,
    error: Option<SharedString>,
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
    ) -> Self {
        Self {
            environment: folder.environment_id.clone(),
            path: folder.path.clone(),
            branch: branch.clone(),
            current,
            working,
            changes,
            discarding: false,
            busy: None,
            error: None,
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
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.close(DIALOG, cx));
    }

    fn go(&mut self, handling: Option<Handling>, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(handling.map_or(Busy::Switching, Busy::With));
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

    /// What a button does that switches, the changes handled as `handling` says.
    fn does(
        handling: Option<Handling>,
        cx: &Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let dialog = cx.weak_entity();
        move |_, _, cx| {
            let _ = dialog.update(cx, |dialog, cx| dialog.go(handling, cx));
        }
    }

    /// What one does that asks whether to lose the changes, or goes back from it.
    fn discards(
        on: bool,
        cx: &Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let dialog = cx.weak_entity();
        move |_, _, cx| {
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.discarding = on;
                cx.notify();
            });
        }
    }

    /// What is in the way, with the current branch in bold.
    fn said(&self, cx: &App) -> Vec<gpui_kit::Div> {
        let look = cx.look();
        let bold = HighlightStyle {
            color: Some(look.text),
            font_weight: Some(FontWeight(600.)),
            ..HighlightStyle::default()
        };
        let named = |before: &str, after: String| {
            let from = before.len();
            let at = from..from + self.current.len();
            let text = format!("{before}{}{after}", self.current);
            StyledText::new(text).with_highlights([(at, bold)])
        };
        if self.discarding {
            let lost = " will be lost. This cannot be undone.".to_owned();
            return vec![dialog_text(cx).child(named("The uncommitted changes on ", lost))];
        }
        let mut said = Vec::new();
        if let Some(changes) = self.changes {
            let files = if changes.files == 1 { "file" } else { "files" };
            let text = format!(" has uncommitted changes in {} {files}", changes.files);
            let count = |sign: char, lines: u64| format!("{sign}{lines}");
            let lines = (changes.additions > 0 || changes.deletions > 0).then(|| {
                // Smaller, its letters stand on the line of those before it.
                let leading = look.leading_normal;
                let stands = |face: &crate::look::fonts::Face, size: gpui_kit::Pixels| {
                    let room = size * leading - face.line(size, look.scale);
                    room / 2. + face.baseline(size, look.scale)
                };
                let down =
                    stands(&look.interface, look.text_base) - stands(&look.code, look.text_sm);
                let more = count('+', changes.additions);
                let fewer = count('−', changes.deletions);
                let colored = |color| HighlightStyle {
                    color: Some(color),
                    ..HighlightStyle::default()
                };
                let (from, to) = (more.len() + 1, more.len() + 1 + fewer.len());
                let marks = [
                    (0..more.len(), colored(look.diff_add_text)),
                    (from..to, colored(look.diff_remove_text)),
                ];
                div()
                    .flex_none()
                    .mt(down)
                    .ml(px(6.))
                    .font(look.code.font(FontWeight(400.)))
                    .text_size(look.text_sm)
                    .leading(leading)
                    .whitespace_nowrap()
                    .child(StyledText::new(format!("{more} {fewer}")).with_highlights(marks))
            });
            let text = dialog_text(cx)
                .flex()
                .flex_wrap()
                .items_start()
                .child(div().min_w(px(0.)).child(named("", text)))
                .children(lines);
            said.push(text);
        }
        if self.working > 0 {
            let chats = match self.working {
                1 => "Another chat is".to_owned(),
                several => format!("{several} other chats are"),
            };
            said.push(dialog_text(cx).child(format!("{chats} working in this folder.")));
        }
        said
    }
}

impl Render for SwitchBranch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (busy, is_busy) = (self.busy, self.busy.is_some());
        let while_busy = |of: Handling, does: &'static str, name: &'static str| {
            if busy == Some(Busy::With(of)) {
                does
            } else {
                name
            }
        };
        let buttons = if self.discarding {
            let name = if is_busy {
                "Discarding…"
            } else {
                "Discard changes"
            };
            vec![
                Button::new("back", "Back").on_click(Self::discards(false, cx)),
                Button::new("discard", name)
                    .kind(Kind::Danger)
                    .on_click(Self::does(Some(Handling::Discard), cx)),
            ]
        } else {
            let give_up = cx.listener(|dialog, _, _, cx| dialog.finish(None, cx));
            let mut buttons = vec![Button::new("cancel", "Cancel").on_click(give_up)];
            if self.changes.is_some() {
                let commit = while_busy(Handling::Commit, "Committing…", "Commit as WIP");
                let stash = while_busy(Handling::Stash, "Stashing…", "Stash changes");
                buttons.extend([
                    Button::new("discards", "Discard changes").on_click(Self::discards(true, cx)),
                    Button::new("commit", commit).on_click(Self::does(Some(Handling::Commit), cx)),
                    Button::new("stash", stash)
                        .kind(Kind::Primary)
                        .on_click(Self::does(Some(Handling::Stash), cx)),
                ]);
            } else {
                let name = if is_busy { "Switching…" } else { "Switch" };
                buttons.push(
                    Button::new("switch", name)
                        .kind(Kind::Primary)
                        .on_click(Self::does(None, cx)),
                );
            }
            buttons
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .children(self.said(cx))
            .children(self.error.clone().map(|error| dialog_error(error, cx)))
            .child(
                dialog_actions(cx)
                    .children(buttons.into_iter().map(|button| button.disabled(is_busy))),
            );
        let dialog_ = cx.weak_entity();
        dialog(DIALOG, format!("Switch to {}", self.branch))
            .busy(is_busy)
            .on_close(move |_, cx| {
                let _ = dialog_.update(cx, |dialog, cx| dialog.finish(None, cx));
            })
            .child(content)
    }
}
