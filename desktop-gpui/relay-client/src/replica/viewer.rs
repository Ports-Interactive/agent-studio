use super::*;
use crate::cache;
use std::{cell::RefCell, rc::Rc};

/// A tab can continue editing a row it already saved offline. The common
/// ancestor between two tabs is that saved edit, not the older relay row.
/// Retain only pointers to unpublished values. None records a deletion.
#[derive(Default)]
pub(super) struct Pending {
    rows: BTreeMap<String, Option<Chat>>,
    meta: Option<Arc<Value>>,
}

impl Replica {
    pub(super) fn remember_cache(&mut self, full: bool) {
        if !full && !self.unsaved.index {
            return;
        }
        self.cache_origin.meta = self.meta_dirty.then(|| self.meta.clone());
        let touched = if full {
            self.cache_origin.rows.clear();
            &self.changed
        } else {
            &self.unsaved.rows
        };
        for id in touched {
            if self.changed.contains(id) {
                self.cache_origin
                    .rows
                    .insert(id.clone(), self.chat_handle(id));
            } else {
                self.cache_origin.rows.remove(id);
            }
        }
    }

    /// Isolated rollback point for the explicit "use relay settings" action.
    /// Like a v1 browser workspace this preserves the viewer's light chats.
    /// The snapshot is cleared with the binding on sign-out.
    pub async fn backup_viewer(
        &self,
        relay: &Relay,
        mut meta: Value,
        order: Vec<String>,
    ) -> Result<()> {
        self.guard(relay)?;
        if !self.fleet_conflict || meta["version"] != 3 || self.checkpoint_due() {
            return Err(Error::Conflict);
        }
        let mut unique = HashSet::new();
        let mut rows = Vec::with_capacity(order.len());
        for id in &order {
            if !unique.insert(id) {
                return Err(Error::InvalidRequest);
            }
            rows.push((id.clone(), self.chat_handle(id).ok_or(Error::Conflict)?));
        }
        if rows.len() != self.chats().count() {
            return Err(Error::Conflict);
        }
        meta["conversations"] = Value::Array(order.into_iter().map(Value::String).collect());
        let bytes = serde_json::to_vec(&meta).map_err(|_| Error::Storage)?;
        cache::backup(relay, bytes, rows).await?;
        self.guard(relay)
    }
    /// Restore the device copy only after the relay has verified the browser session.
    pub async fn load(relay: &Relay) -> Result<Self> {
        loop {
            let (mut replica, pending) = Self::read_cache(relay).await?;
            if pending.is_empty() {
                return Ok(replica);
            }
            match pending
                .recover(relay, replica.cache_stamp.clone(), &mut replica.drafts)
                .await
            {
                Ok(stamp) => {
                    replica.cache_stamp = Some(stamp);
                    return Ok(replica);
                }
                Err(Error::Conflict) => continue,
                Err(error) => return Err(error),
            }
        }
    }

    async fn read_cache(relay: &Relay) -> Result<(Self, cache::Departures)> {
        let next = Rc::new(RefCell::new((
            Self::new(relay),
            None,
            cache::Departures::default(),
        )));
        let receive = next.clone();
        let stamp = cache::read(relay, move |key, bytes| {
            let mut data = receive.borrow_mut();
            if key == ":index" {
                data.1 = Some(serde_json::from_slice(bytes).map_err(|_| Error::Storage)?);
            } else if let Some(id) = key.strip_prefix(":chat:") {
                data.0.read_row(id, bytes)?;
            } else if let Some(id) = key.strip_prefix(":draft:") {
                let item: Value = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
                if item["key"] != id {
                    return Err(Error::Storage);
                }
                data.0.drafts.restore_entry(&item, item["cleared"] == true);
            } else {
                data.2.read(key, bytes)?;
            }
            Ok(())
        })
        .await?;
        let (mut replica, index, pending) = Rc::try_unwrap(next)
            .map_err(|_| Error::Storage)?
            .into_inner();
        replica.cache_stamp = stamp;
        if let Some(index) = index {
            replica.read_index(index)?;
        } else if !replica.rows.is_empty() {
            return Err(Error::Storage);
        }
        replica.guard(relay)?;
        replica.remember_cache(true);
        Ok((replica, pending))
    }

    /// Persist local changes without waiting for a network request. Useful on blur and
    /// backgrounding. Competing signed-in tabs reconcile instead of replacing a newer index.
    pub async fn save(&mut self, relay: &Relay) -> Result<()> {
        self.guard(relay)?;
        while self.checkpoint_due() {
            let checkpoint = self
                .unsaved
                .index
                .then(|| self.checkpoint(false, false))
                .transpose()?;
            let drafts = self
                .drafts
                .unsaved
                .iter()
                .filter_map(|k| self.drafts.save(k).map(|v| (k.clone(), v)))
                .collect();
            match cache::write(relay, self.cache_stamp.clone(), checkpoint, drafts).await {
                Ok(stamp) => {
                    self.cache_stamp = Some(stamp);
                    self.remember_cache(false);
                    self.saved();
                }
                Err(Error::Conflict) => self.reconcile(Self::load(relay).await?)?,
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    pub(super) fn reconcile(&mut self, other: Self) -> Result<()> {
        self.inline.extend(other.inline);
        if !self.unsaved.index {
            if !metadata::equal(&self.meta, &other.meta) {
                self.notices.meta = true;
                if self.meta["fleet"] != other.meta["fleet"] {
                    self.fleet_conflict = false;
                }
            }
            self.meta = other.meta;
            self.base_meta = other.base_meta;
            self.meta_revision = other.meta_revision;
            self.meta_dirty = other.meta_dirty;
        } else if self.meta_dirty || other.meta_dirty {
            let (baseline, local, remote) = if self.meta_dirty {
                (&self.base_meta, &self.meta, &other.meta)
            } else {
                (&other.base_meta, &other.meta, &self.meta)
            };
            let before = self.cache_origin.meta.as_ref().unwrap_or(baseline);
            let merged = metadata::merge(before, local, remote)?;
            if !metadata::equal(&self.meta, &merged) {
                self.notices.meta = true;
            }
            if other.meta_revision >= self.meta_revision {
                self.meta_revision = other.meta_revision;
                self.base_meta = other.base_meta;
            }
            self.meta_dirty = !metadata::equal(&self.base_meta, &merged);
            self.meta = if self.meta_dirty {
                Arc::new(merged)
            } else {
                self.base_meta.clone()
            };
            self.unsaved.index = true;
        } else if other.meta_revision > self.meta_revision {
            self.meta = other.meta;
            self.base_meta = other.base_meta;
            self.meta_revision = other.meta_revision;
            self.notices.meta = true;
        }
        let ids: BTreeSet<_> = self.rows.keys().chain(other.rows.keys()).cloned().collect();
        for id in ids {
            let a = self.rows.get(&id);
            let b = other.rows.get(&id);
            let mine = a.and_then(|v| v.local.clone());
            let theirs = b.and_then(|v| v.local.clone());
            let a_dirty = self.changed.contains(&id);
            let b_dirty = other.changed.contains(&id);
            // An incomplete download has no workspace revision. Absence
            // from a partial checkpoint cannot erase a newly fetched page.
            // Keep a removal this tab learned from the manifest.
            let touched = self.unsaved.rows.contains(&id);
            let ours_newer = touched
                && match (a, b) {
                    (Some(a), Some(b)) => a.revision > b.revision,
                    (Some(a), None) => a.revision > other.revision,
                    (None, Some(b)) => self.revision.is_none() || self.revision >= b.revision,
                    (None, None) => unreachable!(),
                };
            // An unchanged row follows the newest cache transaction exactly.
            // In particular, a tab saving only a draft has no competing edit
            // and must honor other tabs’ unpublished changes and removals.
            if !touched || (!a_dirty && !b_dirty) {
                if !ours_newer {
                    if mine != theirs {
                        self.notices.project(&self.editor, &id, mine);
                        self.delayed.remove(&id);
                    }
                    if b_dirty {
                        self.changed.insert(id.clone());
                    } else {
                        self.changed.remove(&id);
                    }
                    if let Some(row) = b {
                        self.rows.insert(id, row.clone());
                    } else {
                        self.pace.remove(&id);
                        self.rows.remove(&id);
                    }
                }
                continue;
            }
            let mut row = if ours_newer { a } else { b }.cloned().unwrap_or_default();
            let ancestor = self
                .cache_origin
                .rows
                .get(&id)
                .cloned()
                .unwrap_or_else(|| (if a_dirty { a } else { b }).and_then(|r| r.base.clone()));
            let mut choice = if a_dirty {
                merge::choose(ancestor, mine.clone(), theirs, false, &self.dead)
            } else {
                merge::choose(ancestor, theirs, mine.clone(), false, &self.dead)
            };
            if mine != choice.original {
                self.notices.project(&self.editor, &id, mine);
            }
            row.local = choice.original.take();
            if row.base == row.local {
                self.changed.remove(&id);
            } else {
                self.changed.insert(id.clone());
            }
            self.unsaved.row(&id);
            if row.base.is_none() && row.local.is_none() {
                self.rows.remove(&id);
            } else {
                self.rows.insert(id, row);
            }
            self.copy_conflict(choice.copy)?;
        }
        if self.revision != other.revision {
            self.note_revision(None);
        }
        self.drafts.other_tab(other.drafts)?;
        self.cache_origin = other.cache_origin;
        self.cache_stamp = other.cache_stamp;
        Ok(())
    }
}
