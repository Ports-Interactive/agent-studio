//! A publication can cross a completed poll in the UI queue. A conditional
//! HTTP write alone cannot detect that race: the actor now knows the latest
//! revision even though the editor still had the preceding version.
use super::*;

/// An opaque prior version issued to one editor by one verified replica.
pub struct EditorRow {
    owner: Arc<()>,
    row: Chat,
}

impl EditorRow {
    pub(super) fn check(&self, replica: &Replica, id: &str) -> Result<()> {
        if !Arc::ptr_eq(&self.owner, &replica.editor) {
            return Err(Error::Replaced);
        }
        if wire::id(&self.row)? != id {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

impl Notices {
    /// Multiple changes coalesced in one delivery have one common ancestor.
    pub(super) fn project(&mut self, owner: &Arc<()>, id: &str, previous: Option<Chat>) {
        if self.changed.insert(id.into())
            && let Some(row) = previous
        {
            self.previous.insert(
                id.into(),
                EditorRow {
                    owner: owner.clone(),
                    row,
                },
            );
        }
    }
}

impl Replica {
    /// A failed browser write can leave a merged row staged for delivery.
    /// A retry made before that transaction commits is still based on the
    /// editor's previous publication. Advance that base on every retry.
    pub(super) fn before_edit(
        &mut self,
        id: &str,
        prior: Option<EditorRow>,
    ) -> Result<Option<EditorRow>> {
        if let Some(before) = &prior {
            before.check(self, id)?;
        }
        let before = prior.or(self.notices.previous.remove(id));
        if before.is_some() {
            self.notices.changed.remove(id);
        }
        Ok(before)
    }

    /// Supply the first outstanding version that the editor has not yet
    /// accepted. Once a receipt is applied, normal publishing needs no base.
    pub fn publish_editor(
        &mut self,
        chat: Value,
        before: Option<EditorRow>,
        streaming: bool,
    ) -> Result<()> {
        if streaming {
            self.write_stream(chat, false, before)
        } else {
            self.write_chat(chat, true, before)
        }
    }

    /// An explicit delete still beats an automatic title or reply checkpoint.
    /// An independent deliberate edit made in the meantime remains available.
    pub fn remove_from_editor(&mut self, id: &str, before: Option<EditorRow>) -> Result<()> {
        if let Some(before) = self.before_edit(id, before)? {
            let merged = merge::choose(
                Some(before.row.clone()),
                None,
                self.chat_handle(id),
                false,
                &self.dead,
            );
            if merged.original.is_some() {
                self.notices.project(&self.editor, id, Some(before.row));
                return Ok(());
            }
        }
        self.delete_chat(id)
    }

    pub(super) fn edit_after_poll(
        &mut self,
        id: &str,
        before: EditorRow,
        edit: Chat,
    ) -> Result<()> {
        let merged = merge::choose(
            Some(before.row),
            Some(edit.clone()),
            self.chat_handle(id),
            false,
            &self.dead,
        );
        // The next local edit may also arrive before the correction. Its
        // base is this publication, not the first version from the poll.
        if merged.original.as_ref() != Some(&edit) {
            self.notices.project(&self.editor, id, Some(edit));
        } else {
            self.notices.changed.insert(id.into());
        }
        self.delayed.remove(id);
        if merged.original.is_none() {
            self.remove_draft(id)?;
        }
        self.edit(id, merged.original)?;
        // This publication used an outstanding editor receipt. If it was
        // skipped while a run owned the UI row, the next delivery can reuse
        // that work only against the same immutable downloaded base.
        if self.visible.as_deref() == Some(id) {
            self.notices.correction = Some(id.to_owned());
        }
        self.copy_conflict(merged.copy)
    }

    pub(super) fn copy_conflict(&mut self, copy: Option<Chat>) -> Result<()> {
        if let Some(copy) = copy {
            let id = wire::id(&copy)?.to_owned();
            #[cfg(target_family = "wasm")]
            if inline::present(&copy) {
                self.inline.insert(id.clone());
            }
            self.edit(&id, Some(copy))?;
            self.notices.changed.insert(id);
        }
        Ok(())
    }
}
