use crate::{Result, history::next_revision};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{Chat, Location, Message, Properties, Provider, Role, Status, iso, uuid};

const STALE: &str = "The conversation changed. Reopen Undo.";
const INVALID: &str = "The execution computer returned an invalid Undo result.";

fn editable(message: &Message) -> bool {
    message.role == Role::Assistant
        && message.status != Status::Running
        && message.run_id.is_some()
        && message.get("fileChanges")["edits"]
            .as_array()
            .is_some_and(|edits| !edits.is_empty())
}

/// A checkpoint is identified by chat, run and the current execution account.
/// Only the host knows the paths and before/after file contents. Switching to
/// another account on the same computer before opening Undo is supported.
#[derive(Clone, Debug, PartialEq)]
pub struct FileTarget {
    pub conversation: String,
    pub run: String,
    message: String,
    connection: Option<String>,
    provider: Provider,
    location: Option<Location>,
    revision: u64,
}

impl FileTarget {
    pub fn read(chat: &Chat, requested: Option<&str>) -> Result<Self> {
        if chat.running().is_some() {
            return Err("Open an idle conversation before Undo.".into());
        }
        let message = chat
            .messages
            .iter()
            .rev()
            .find(|m| {
                editable(m)
                    && !m.flag("filesUndone")
                    && requested.is_none_or(|id| m.run_id.as_deref() == Some(id))
            })
            .ok_or("There are no recorded file edits to undo.")?;
        let run = message.run_id.as_ref().ok_or(STALE)?.clone();
        uuid(&run)?;
        uuid(&chat.id)?;
        Ok(Self {
            run,
            conversation: chat.id.clone(),
            message: message.id.clone(),
            connection: chat.settings.connection_id.clone(),
            provider: chat.settings.provider,
            location: chat.location.clone(),
            revision: next_revision(chat)? - 1,
        })
    }

    fn position(&self, chat: &Chat) -> Result<usize> {
        if self.conversation != chat.id
            || self.provider != chat.settings.provider
            || self.connection != chat.settings.connection_id
            || self.location != chat.location
            || chat.running().is_some()
        {
            return Err(STALE.into());
        }
        chat.messages
            .iter()
            .position(|m| {
                m.id == self.message && m.run_id.as_ref() == Some(&self.run) && editable(m)
            })
            .ok_or_else(|| STALE.into())
    }

    pub fn check(&self, chat: &Chat) -> Result<()> {
        let index = self.position(chat)?;
        if chat.messages[index].flag("filesUndone") || next_revision(chat)? - 1 != self.revision {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub fn args(&self, chat: &Chat, commit: bool) -> Result<Value> {
        self.check(chat)?;
        let mut args = json!({"conversationId":self.conversation,"runId":self.run,"commit":commit});
        if let Some(connection) = &self.connection {
            args["connectionId"] = json!(connection);
        }
        Ok(args)
    }

    /// A durable host receipt can arrive from sync before the local callback.
    /// Keep it idempotent even when saving the UI state failed previously.
    pub fn mark(&self, chat: &mut Chat, now: u64) -> Result<bool> {
        let index = self.position(chat)?;
        if chat.messages[index].flag("filesUndone") {
            return Ok(false);
        }
        let revision = next_revision(chat)?;
        if revision - 1 != self.revision {
            return Err(STALE.into());
        }
        Arc::make_mut(&mut chat.messages[index])
            .extra
            .insert("filesUndone".into(), json!(true));
        chat.extra.insert("historyRevision".into(), json!(revision));
        chat.updated_at = iso(now);
        Ok(true)
    }
}

#[derive(Debug, Deserialize)]
pub struct FilePreview {
    pub files: Vec<String>,
    pub undone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileAction {
    Check,
    Apply,
    Save,
}
#[derive(Debug)]
pub struct FileDialog {
    pub target: FileTarget,
    pub files: Vec<String>,
    pub undone: bool,
    pub error: Option<String>,
    pub pending: Option<FileAction>,
}

impl FileDialog {
    pub fn new(target: FileTarget) -> Self {
        Self {
            target,
            files: vec![],
            undone: false,
            error: None,
            pending: Some(FileAction::Check),
        }
    }
    pub fn can_close(&self) -> bool {
        !matches!(self.pending, Some(FileAction::Apply | FileAction::Save))
    }
    pub fn failed(&mut self, error: String) {
        self.error = Some(error);
        self.pending = None;
    }
    pub fn begin(&mut self) -> Option<FileAction> {
        if self.pending.is_some() {
            return None;
        }
        self.error = None;
        let action = if self.undone {
            FileAction::Save
        } else if self.files.is_empty() {
            FileAction::Check
        } else {
            FileAction::Apply
        };
        self.pending = Some(action);
        self.pending
    }
    /// Return true when a receipt must be persisted. A failed save can be
    /// retried, but the dialog will never send a second file mutation.
    pub fn preview(&mut self, value: Value) -> Result<bool> {
        let commit = match self.pending {
            Some(FileAction::Check) => false,
            Some(FileAction::Apply) => true,
            _ => return Err(STALE.into()),
        };
        let preview: FilePreview = serde_json::from_value(value).map_err(|_| INVALID)?;
        if preview.files.is_empty()
            || preview.files.iter().any(String::is_empty)
            || commit && !preview.undone
        {
            return Err(INVALID.into());
        }
        self.files = preview.files;
        self.undone = preview.undone;
        self.pending = self.undone.then_some(FileAction::Save);
        Ok(self.undone)
    }
    pub fn saved(&mut self) -> Result<()> {
        if self.pending != Some(FileAction::Save) || !self.undone {
            return Err(STALE.into());
        }
        self.pending = None;
        self.error = None;
        Ok(())
    }
}
