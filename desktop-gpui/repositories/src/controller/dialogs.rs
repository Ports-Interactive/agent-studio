use super::{Controller, Event, Pending, Ticket};
use crate::{ChatWorktree, Comparison, Held, Result, execution_host, response};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::{Chat, Fleet};

#[derive(Debug, Clone, Deserialize)]
pub struct Changes {
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone)]
pub struct Switch {
    pub draft: String,
    pub branch: String,
    pub current: String,
    pub working: usize,
    pub changes: Option<Changes>,
    pub discarding: bool,
}

#[derive(Debug, Clone)]
pub struct Worktree {
    pub chat: String,
    pub environment: String,
    pub id: String,
    pub branch: String,
    pub path: String,
    pub delete: bool,
    pub chats: Vec<String>,
    pub held: Option<Held>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FileChange {
    pub path: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct Trees {
    pub id: String,
    pub chats: Vec<String>,
    pub folder: String,
    pub apply: Option<(String, usize)>,
    pub files: Vec<FileChange>,
}

#[derive(Debug, Clone)]
pub enum DialogKind {
    Switch(Switch),
    Worktree(Worktree),
    Comparison(Trees),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Switch,
    Commit,
    Stash,
    Discard,
    Back,
    Check,
    Confirm,
}

#[derive(Debug, Clone)]
pub struct Dialog {
    serial: Ticket,
    pub kind: DialogKind,
    pub busy: Option<Action>,
    pub error: Option<String>,
}

impl Dialog {
    pub fn can_close(&self) -> bool {
        matches!(self.busy, None | Some(Action::Check))
    }
    pub fn enabled(&self, action: Action) -> bool {
        if self.busy.is_some() {
            return false;
        }
        match &self.kind {
            DialogKind::Switch(switch) if switch.discarding => {
                matches!(action, Action::Back | Action::Discard)
            }
            DialogKind::Switch(switch) if switch.changes.is_some() => {
                matches!(action, Action::Commit | Action::Discard | Action::Stash)
            }
            DialogKind::Switch(_) => action == Action::Switch,
            DialogKind::Worktree(tree) => match action {
                Action::Confirm => tree.held.is_some(),
                Action::Check => tree.held.is_none(),
                _ => false,
            },
            DialogKind::Comparison(trees) => match action {
                Action::Confirm => trees.apply.is_none() || !trees.files.is_empty(),
                Action::Check => trees.apply.is_some(),
                _ => false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Held,
    Preview,
    Release,
    Remove,
    Apply,
}

impl Controller {
    pub(super) fn push_dialog(&mut self, kind: DialogKind) -> Ticket {
        let serial = self.token();
        self.dialogs.push_back(Dialog {
            serial,
            kind,
            busy: None,
            error: None,
        });
        serial
    }

    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialogs.front()
    }

    pub(super) fn active_dialog(&mut self, serial: Ticket) -> Option<&mut Dialog> {
        self.dialogs
            .iter_mut()
            .find(|dialog| dialog.serial == serial)
    }

    pub(super) fn dialog_error(&mut self, serial: Ticket, reason: String) {
        if let Some(dialog) = self.active_dialog(serial) {
            dialog.busy = None;
            dialog.error = Some(reason);
        }
    }

    fn pop_dialog(&mut self, serial: Ticket) {
        self.dialogs.retain(|dialog| dialog.serial != serial);
    }

    pub fn dismiss(&mut self) -> bool {
        if self.dialogs.front().is_none_or(|d| !d.can_close()) {
            return false;
        }
        if let Some(Dialog {
            kind: DialogKind::Switch(switch),
            ..
        }) = self.dialogs.pop_front()
        {
            self.cancel(&switch.draft);
        }
        true
    }

    /// Return false when ordinary deletion should handle the chat. A fork
    /// sharing the worktree never causes that worktree to be forgotten.
    pub fn inspect<'a>(
        &mut self,
        chat: &Chat,
        all: impl IntoIterator<Item = &'a Chat>,
        delete: bool,
    ) -> Result<bool> {
        let Some(tree) = ChatWorktree::read(chat) else {
            return Ok(false);
        };
        let (Some(id), Some(location)) = (&tree.id, &chat.location) else {
            return Ok(false);
        };
        let mut chats: Vec<&Chat> = all
            .into_iter()
            .filter(|other| tree.shared_by(other))
            .collect();
        if delete && chats.iter().any(|other| other.id != chat.id) {
            return Ok(false);
        }
        if !chats.iter().any(|other| other.id == chat.id) {
            chats.push(chat);
        }
        if chats.iter().any(|other| other.running().is_some()) {
            return Err("A reply is running in it.".into());
        }
        if self
            .dialogs
            .iter()
            .any(|dialog| matches!(&dialog.kind,DialogKind::Worktree(t) if t.id == *id))
        {
            return Ok(true);
        }
        let serial = self.push_dialog(DialogKind::Worktree(Worktree {
            chat: chat.id.clone(),
            environment: location.environment_id.clone(),
            id: id.clone(),
            path: location.path.clone(),
            branch: tree.branch,
            delete,
            chats: chats.into_iter().map(|chat| chat.id.clone()).collect(),
            held: None,
        }));
        self.check_dialog(serial);
        Ok(true)
    }

    /// Cleanup of a chat removed on another device is always non-destructive
    /// on dirty worktrees, and runs only on the computer that owns the folder.
    pub fn drop_deleted<'a>(
        &mut self,
        chat: &Chat,
        remaining: impl IntoIterator<Item = &'a Chat>,
        fleet: &Fleet,
        installation: Option<&str>,
    ) {
        if let (Some(tree), Some(loc)) = (ChatWorktree::read(chat), chat.location.as_ref())
            && let Some(id) = &tree.id
            && fleet
                .environment(&loc.environment_id)
                .is_some_and(|env| env.computer_id == loc.computer_id)
            && Some(execution_host(fleet, &loc.environment_id)) == installation
            && !remaining.into_iter().any(|other| tree.shared_by(other))
        {
            self.repository(
                Pending::Cleanup,
                &loc.environment_id,
                json!({
                    "op":"remove","id":id,"discard":false,"forget":true
                }),
            );
        }
    }

    pub fn comparison(
        &mut self,
        comparison: &Comparison,
        fleet: &Fleet,
        installation: Option<&str>,
        apply: bool,
    ) -> Result<()> {
        comparison.validate()?;
        if !comparison.managed_here(fleet, installation) {
            return Err("Open this comparison on the computer that made its worktrees.".into());
        }
        if self
            .dialogs
            .iter()
            .any(|dialog| matches!(&dialog.kind,DialogKind::Comparison(t) if t.id == comparison.id))
        {
            return Ok(());
        }
        let selected = if apply {
            let (Some(id), Some(run)) = (&comparison.picked, comparison.picked_tree()) else {
                return Err("Pick a run first.".into());
            };
            Some((id.clone(), run))
        } else {
            None
        };
        let serial = self.push_dialog(DialogKind::Comparison(Trees {
            id: comparison.id.clone(),
            chats: comparison.ids().map(String::from).collect(),
            folder: comparison
                .location
                .as_ref()
                .map(|loc| loc.path.clone())
                .unwrap_or_default(),
            apply: selected,
            files: vec![],
        }));
        if apply {
            self.check_dialog(serial)
        }
        Ok(())
    }

    fn check_dialog(&mut self, serial: Ticket) {
        let Some(dialog) = self.active_dialog(serial) else {
            return;
        };
        match &mut dialog.kind {
            DialogKind::Worktree(tree) => {
                dialog.busy = Some(Action::Check);
                tree.held = None;
                let environment = tree.environment.clone();
                let args = json!({"op":"inspect","id":tree.id});
                self.repository(
                    Pending::Dialog {
                        serial,
                        step: Step::Held,
                    },
                    &environment,
                    args,
                );
            }
            DialogKind::Comparison(trees) => {
                let Some((_, run)) = trees.apply else { return };
                dialog.busy = Some(Action::Check);
                let args = json!({"comparisonId":trees.id,"run":run,"apply":false});
                self.request(
                    Pending::Dialog {
                        serial,
                        step: Step::Preview,
                    },
                    "comparison_changes",
                    args,
                );
            }
            _ => {}
        }
    }

    pub fn act(&mut self, action: Action) -> bool {
        let Some(dialog) = self.dialogs.front_mut().filter(|d| d.enabled(action)) else {
            return false;
        };
        let serial = dialog.serial;
        dialog.error = None;
        if action == Action::Check {
            self.check_dialog(serial);
            return true;
        }
        match &mut dialog.kind {
            DialogKind::Switch(switch) => {
                let handling = match action {
                    Action::Discard if !switch.discarding => {
                        switch.discarding = true;
                        return true;
                    }
                    Action::Back => {
                        switch.discarding = false;
                        return true;
                    }
                    Action::Discard => Some("discard"),
                    Action::Stash => Some("stash"),
                    Action::Commit => Some("commit"),
                    Action::Switch => None,
                    _ => return false,
                };
                let draft = switch.draft.clone();
                dialog.busy = Some(action);
                self.switch(&draft, handling, Some(serial));
            }
            DialogKind::Comparison(Trees {
                apply: Some((_, run)),
                id,
                ..
            }) => {
                dialog.busy = Some(action);
                let args = json!({"comparisonId":id,"run":run,"apply":true});
                self.request(
                    Pending::Dialog {
                        serial,
                        step: Step::Apply,
                    },
                    "comparison_changes",
                    args,
                );
            }
            DialogKind::Comparison(Trees { chats, .. })
            | DialogKind::Worktree(Worktree { chats, .. }) => {
                dialog.busy = Some(action);
                let chats = chats.clone();
                let ticket = self.reserve(Pending::Dialog {
                    serial,
                    step: Step::Release,
                });
                self.events.push_back(Event::Release { ticket, chats });
            }
        }
        true
    }

    fn released(&mut self, serial: Ticket) {
        let Some(dialog) = self.active_dialog(serial) else {
            return;
        };
        let pending = Pending::Dialog {
            serial,
            step: Step::Remove,
        };
        match &dialog.kind {
            DialogKind::Worktree(tree) => {
                let Some(held) = &tree.held else { return };
                let args =
                    json!({"op":"remove","id":tree.id,"discard":held.dirty(),"forget":tree.delete});
                let environment = tree.environment.clone();
                self.repository(pending, &environment, args);
            }
            DialogKind::Comparison(trees) if trees.apply.is_none() => {
                let args = json!({"comparisonId":trees.id});
                self.request(pending, "remove_comparison_worktrees", args);
            }
            _ => {}
        }
    }

    pub(super) fn dialog_answer(&mut self, serial: Ticket, step: Step, reply: Result<Value>) {
        let Some(dialog) = self.active_dialog(serial) else {
            return;
        };
        let value = match reply {
            Err(reason) => {
                let recheck =
                    step == Step::Remove && matches!(dialog.kind, DialogKind::Worktree(_));
                self.dialog_error(serial, reason);
                if recheck {
                    self.check_dialog(serial)
                }
                return;
            }
            Ok(value) => value,
        };
        dialog.busy = None;
        let event = match (&mut dialog.kind, step) {
            (DialogKind::Worktree(tree), Step::Held) => {
                match response(value) {
                    Ok(held) => tree.held = Some(held),
                    Err(e) => self.dialog_error(serial, e),
                }
                return;
            }
            (DialogKind::Comparison(trees), Step::Preview) => {
                match response(value) {
                    Ok(files) => trees.files = files,
                    Err(e) => self.dialog_error(serial, e),
                }
                return;
            }
            (_, Step::Release) => {
                dialog.busy = Some(Action::Confirm);
                self.released(serial);
                return;
            }
            (DialogKind::Worktree(tree), Step::Remove) if tree.delete => Event::Delete {
                chat: tree.chat.clone(),
            },
            (DialogKind::Worktree(tree), Step::Remove) => Event::WorktreeRemoved {
                chat: tree.chat.clone(),
            },
            (DialogKind::Comparison(trees), Step::Remove) => Event::Removed {
                comparison: trees.id.clone(),
            },
            (
                DialogKind::Comparison(Trees {
                    id,
                    apply: Some((chat, _)),
                    ..
                }),
                Step::Apply,
            ) => Event::Applied {
                comparison: id.clone(),
                chat: chat.clone(),
            },
            _ => return,
        };
        self.pop_dialog(serial);
        self.events.push_back(event);
    }
}
