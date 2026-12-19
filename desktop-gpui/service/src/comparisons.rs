//! A sequential comparison advances only on a live running-to-terminal
//! transition, never because a waiting row happens to exist on startup.
//! Keep weak identities until the source's terminal status is durable.
use super::*;
use application::Controller;
use std::sync::{Arc, Weak};
use studio_domain::Role;
use studio_repositories::{Comparison, ComparisonIndex, waiting};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) struct Sequences {
    pub live: bool,
    index: Option<ComparisonIndex>,
    pending: HashMap<String, Advance>,
    arriving: HashMap<String, Arriving>,
}

/// The relay downloads chats individually. A short reply can finish
/// before all its siblings arrive. Hold only this observed transition
/// through the download and reject changes to any already observed row.
struct Arriving {
    owner: String,
    run: String,
    comparison: Comparison,
    fleet: studio_domain::Fleet,
    known: HashMap<String, Weak<Chat>>,
}

struct Advance {
    revision: u64,
    comparison: Comparison,
    connection: studio_domain::Connection,
    source: Weak<Chat>,
    target: Weak<Chat>,
}

fn ended(chat: &Chat, run: &str) -> bool {
    chat.running().is_none()
        && chat
            .messages
            .last()
            .is_some_and(|last| last.role == Role::Assistant && last.run_id.as_deref() == Some(run))
}

fn waiting_for_start(chat: &Chat) -> bool {
    !chat.archived() && waiting(chat) && chat.messages.last().is_some_and(|m| m.role == Role::User)
}

impl Sequences {
    pub fn load(meta: &studio_domain::Meta) -> Self {
        Self {
            index: ComparisonIndex::read(meta).ok(),
            ..Default::default()
        }
    }

    pub fn update(&mut self, meta: &studio_domain::Meta) {
        self.index = ComparisonIndex::read(meta).ok();
        if self.index.is_none() {
            self.pending.clear();
            self.arriving.clear();
        }
    }

    pub fn sync_status(&mut self, remaining: usize, conflict: bool) {
        // An incomplete group after the last row is missing a member.
        // Restoring a deleted chat later cannot act on that old completion.
        if remaining == 0 || conflict {
            self.arriving.clear();
        }
    }

    pub fn removed(&mut self, id: &str) {
        if let Some(group) = self.index.as_ref().and_then(|index| index.of(id)) {
            self.arriving.remove(&group.id);
            self.pending.remove(&group.id);
        }
    }

    pub fn hold_partial(&mut self, store: &Store, owner: &str, run: &str) -> bool {
        let Some(group) = self.index.as_ref().and_then(|index| index.of(owner)) else {
            return false;
        };
        if !group.one_at_a_time
            || group.removed.is_some()
            || group.ids().all(|id| store.get(id).is_some())
            || !store
                .get(owner)
                .is_some_and(|c| !c.archived() && ended(c, run))
        {
            return false;
        }
        let mut partial = Arriving {
            owner: owner.into(),
            run: run.into(),
            comparison: group.clone(),
            fleet: store.meta.fleet.clone(),
            known: HashMap::new(),
        };
        partial.observe(store);
        self.arriving.insert(group.id.clone(), partial);
        true
    }

    pub fn arrived(&mut self, store: &Store) -> Vec<(String, String)> {
        let mut finished = Vec::new();
        self.arriving.retain(|id, group| {
            if self.index.as_ref().and_then(|index| index.get(id)) != Some(&group.comparison)
                || group.fleet != store.meta.fleet
                || !group.observe(store)
            {
                return false;
            }
            if group.known.len() != group.comparison.runs.len() {
                return true;
            }
            finished.push((group.owner.clone(), group.run.clone()));
            false
        });
        finished
    }

    pub fn can_idle(&self, id: &str) -> bool {
        self.index
            .as_ref()
            .is_some_and(|index| index.of(id).is_none())
    }

    pub fn transition(&self, store: &Store, after: &Chat) -> Option<(String, String)> {
        if !self.live || self.index.as_ref()?.of(&after.id).is_none() {
            return None;
        }
        let message = store
            .get(&after.id)?
            .messages
            .last()
            .filter(|m| m.running())?;
        let run = message.run_id.as_deref()?;
        (ended(after, run) && after.messages.last()?.id == message.id)
            .then(|| (after.id.clone(), run.to_owned()))
    }
}

impl Arriving {
    fn observe(&mut self, store: &Store) -> bool {
        for id in self.comparison.ids() {
            let current = store.snapshot(id);
            if let Some(row) = self.known.get(id) {
                if !current.is_some_and(|c| row.ptr_eq(&Arc::downgrade(&c))) {
                    return false;
                }
            } else if let Some(chat) = current {
                self.known.insert(id.into(), Arc::downgrade(&chat));
            }
        }
        true
    }
}

impl Advance {
    fn prepare(
        store: &Store,
        index: &ComparisonIndex,
        owner: &str,
        run: &str,
        local: impl FnOnce(&Chat) -> bool,
    ) -> Option<Self> {
        let comparison = index.of(owner)?;
        let source = store.snapshot(owner)?;
        if !ended(&source, run) || source.archived() {
            return None;
        }

        // Do not skip an earlier slot when a large workspace is still loading.
        if comparison.ids().any(|id| store.get(id).is_none()) {
            return None;
        }
        let next = comparison.next(|id| store.get(id), local)?;
        if !waiting_for_start(next) {
            return None;
        }
        Some(Self {
            revision: store.revision(),
            comparison: comparison.clone(),
            connection: store
                .meta
                .fleet
                .connection(next.settings.connection_id.as_deref()?)?
                .clone(),
            source: Arc::downgrade(&source),
            target: Arc::downgrade(&store.snapshot(&next.id)?),
        })
    }

    fn target(&self, store: &Store, index: &ComparisonIndex) -> Option<String> {
        let source = self.source.upgrade()?;
        let target = self.target.upgrade()?;
        let comparison = index.get(&self.comparison.id)?;
        if comparison != &self.comparison
            || store.meta.fleet.connection(&self.connection.id) != Some(&self.connection)
            || !Arc::ptr_eq(&source, &store.snapshot(&source.id)?)
            || !Arc::ptr_eq(&target, &store.snapshot(&target.id)?)
            || comparison.ids().any(|id| store.get(id).is_none())
            || comparison
                .next(|id| store.get(id), |c| c.id == target.id)
                .is_none()
        {
            return None;
        }
        Some(target.id.clone())
    }
}

impl Controller {
    pub fn comparison_done(&mut self, owner: &str, run: &str) {
        if self.ready
            && let Some(index) = self.sequences.index.as_ref()
            && let Some(advance) = Advance::prepare(&self.store, index, owner, run, |c| {
                c.settings
                    .connection_id
                    .as_deref()
                    .is_some_and(|id| self.local(id))
            })
        {
            self.sequences
                .pending
                .insert(advance.comparison.id.clone(), advance);
        }
    }

    pub fn advance_comparisons(&mut self) -> ResultOf<()> {
        if self.sequences.pending.is_empty()
            || !self.ready
            || self.persistence.failed
            || !self.maintenance.synced
        {
            return Ok(());
        }
        // Consume each transition before dispatch. A duplicate save receipt
        // or a later status update cannot submit an already consumed prompt.
        for (group, advance) in std::mem::take(&mut self.sequences.pending) {
            if advance.revision > self.persistence.saved {
                self.sequences.pending.insert(group, advance);
                continue;
            }
            let Some(id) = self
                .sequences
                .index
                .as_ref()
                .and_then(|index| advance.target(&self.store, index))
            else {
                continue;
            };
            if self.store.is_light(&id) {
                self.hydrate(&id)?;
            }
            let Some(chat) = self.store.get(&id).filter(|c| waiting_for_start(c)) else {
                continue;
            };
            if self.turns.offering(&id)
                || self.store.queue(&id).next().is_some()
                || !self
                    .store
                    .meta
                    .fleet
                    .validate_selection(&chat.settings, chat.location.as_ref())
                    .is_ok_and(|c| self.local(&c.id) && self.authenticated(&c.id))
            {
                continue;
            }
            if let Ok(run) = self.store.start(&id, None, RunOptions::default(), millis()) {
                self.enqueue(run)?;
            }
        }
        Ok(())
    }
}
