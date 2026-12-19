//! Checkpoint each changed conversation independently and publish the index after its data.
//! A clean row holds exactly one copy. A locally edited row keeps the common ancestor too.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Index {
    version: u8,
    binding: Binding,
    revision: Option<u64>,
    meta_revision: Option<u64>,
    base_meta: Arc<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_meta: Option<Arc<Value>>,
    light: bool,
    pages: bool,
    ids: Vec<String>,
    unpublished: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedRow {
    revision: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<Chat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local: Option<Chat>,
}

/// Pass the index and row bytes to an atomic storage transaction. A missing row means
/// deletion. Keep draft_file separate from the workspace, sync index and exports.
pub struct Checkpoint {
    pub index: Vec<u8>,
    rows: Vec<(String, Option<SavedRow>)>,
    pub draft_file: Option<Value>,
}

impl Checkpoint {
    pub fn rows(&self) -> impl Iterator<Item = Result<(String, Option<Vec<u8>>)>> + '_ {
        self.rows.iter().map(|(id, row)| {
            let data = row
                .as_ref()
                .map(serde_json::to_vec)
                .transpose()
                .map_err(|_| Error::Storage)?;
            Ok((id.clone(), data))
        })
    }
}

impl Replica {
    pub fn checkpoint_due(&self) -> bool {
        self.unsaved.index || !self.drafts.unsaved.is_empty()
    }

    pub(super) fn checkpoint(&self, full: bool, include_drafts: bool) -> Result<Checkpoint> {
        let index = Index {
            version: 1,
            binding: self.binding.clone(),
            revision: self.revision,
            meta_revision: self.meta_revision,
            base_meta: self.base_meta.clone(),
            local_meta: self.meta_dirty.then(|| self.meta.clone()),
            light: self.light,
            pages: self.pages,
            ids: self.rows.keys().cloned().collect(),
            unpublished: self.changed.clone(),
        };
        let mut ids = self.unsaved.rows.clone();
        if full {
            ids.extend(self.rows.keys().cloned());
        }
        let rows = ids
            .into_iter()
            .map(|id| {
                let entry = self.rows.get(&id).map(|row| SavedRow {
                    revision: row.revision,
                    base: row.base.clone(),
                    local: if self.changed.contains(&id) {
                        row.local.clone()
                    } else {
                        None
                    },
                });
                (id, entry)
            })
            .collect();
        let draft_file = (include_drafts && (full || !self.drafts.unsaved.is_empty()))
            .then(|| self.draft_file());
        Ok(Checkpoint {
            index: serde_json::to_vec(&index).map_err(|_| Error::Storage)?,
            rows,
            draft_file,
        })
    }

    /// Native persistence hook. The callback runs on the caller's worker thread and must
    /// commit before returning success. Failure leaves every changed record pending.
    #[cfg(not(target_family = "wasm"))]
    pub fn save_checkpoint(
        &mut self,
        full: bool,
        write: impl FnOnce(Checkpoint) -> Result<()>,
    ) -> Result<()> {
        if full || self.checkpoint_due() {
            write(self.checkpoint(full, true)?)?;
            self.saved();
        }
        Ok(())
    }

    pub(super) fn saved(&mut self) {
        self.unsaved = Dirty::default();
        self.drafts.unsaved.clear();
    }

    pub(super) fn read_row(&mut self, id: &str, bytes: &[u8]) -> Result<()> {
        verify_id(id).map_err(|_| Error::Storage)?;
        let row: SavedRow = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
        let validate = |chat: Chat| -> Result<Chat> {
            if wire::id(&chat).ok() != Some(id) {
                return Err(Error::Storage);
            }
            wire::chat(Arc::unwrap_or_clone(chat))
                .map(Arc::new)
                .map_err(|_| Error::Storage)
        };
        let base = row.base.map(validate).transpose()?;
        let local = row.local.map(validate).transpose()?;
        if base.is_none() && local.is_none() {
            return Err(Error::Storage);
        }
        #[cfg(target_family = "wasm")]
        if base
            .iter()
            .chain(local.iter())
            .any(|chat| inline::present(chat))
        {
            self.inline.insert(id.into());
        }
        self.rows.insert(
            id.into(),
            Row {
                revision: row.revision,
                base,
                local,
            },
        );
        Ok(())
    }

    pub(super) fn read_index(&mut self, index: Index) -> Result<()> {
        if index.binding != self.binding {
            return Err(Error::Replaced);
        }
        if index.version != 1 {
            return Err(Error::Storage);
        }
        if (index.light && !self.light) || (index.pages && !self.pages) {
            return Err(Error::Unsupported);
        }
        let changed_mode = self.light != index.light || self.pages != index.pages;
        self.base_meta = Arc::new(
            wire::meta(Arc::unwrap_or_clone(index.base_meta)).map_err(|_| Error::Storage)?,
        );
        self.meta_dirty = index.local_meta.is_some();
        self.meta = if let Some(v) = index.local_meta {
            Arc::new(wire::meta(Arc::unwrap_or_clone(v)).map_err(|_| Error::Storage)?)
        } else {
            self.base_meta.clone()
        };
        self.meta_revision = index.meta_revision;
        self.revision = index.revision;
        let expected: BTreeSet<_> = index.ids.into_iter().collect();
        if !index.unpublished.is_subset(&expected) {
            return Err(Error::Storage);
        }
        self.rows.retain(|id, _| expected.contains(id));
        self.changed = index.unpublished;
        for id in expected {
            let Some(row) = self.rows.get_mut(&id) else {
                if self.changed.contains(&id) {
                    return Err(Error::Storage);
                }
                // A stale tab can remove a clean record. Fetch it again, never publish
                // a removal on the assumption that a missing local row meant "delete".
                self.unsaved.row(&id);
                self.revision = None;
                continue;
            };
            if changed_mode {
                if let Some(base) = &mut row.base {
                    light::light(Arc::make_mut(base), None, self.pages);
                }
                if let (Some(local), Some(base)) = (&mut row.local, &row.base) {
                    light::light(Arc::make_mut(local), Some(base), self.pages);
                }
                self.unsaved.row(&id);
            }
            if !self.changed.contains(&id) {
                if row.base.is_none() || row.local.is_some() {
                    return Err(Error::Storage);
                }
                row.local = row.base.clone();
            }
            if row.base.is_some() && (row.revision.is_none() || row.revision > self.revision) {
                self.revision = None;
            }
            if row.base.is_none() && row.revision.is_some() {
                return Err(Error::Storage);
            }
        }
        if self.meta_revision.is_none() || self.meta_revision > self.revision {
            self.revision = None;
        }
        Ok(())
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn restore_checkpoint(
        relay: &Relay,
        index: &[u8],
        mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>>,
    ) -> Result<Self> {
        relay.ensure_current()?;
        let index: Index = serde_json::from_slice(index).map_err(|_| Error::Storage)?;
        if &index.binding != relay.binding() {
            return Err(Error::Replaced);
        }
        let mut next = Self::new(relay);
        for id in &index.ids {
            verify_id(id).map_err(|_| Error::Storage)?;
            if let Some(bytes) = read(id)? {
                next.read_row(id, &bytes)?;
            }
        }
        next.read_index(index)?;
        next.guard(relay)?;
        Ok(next)
    }
}
