//! A native disk save can finish during a relay poll. The poll was already
//! processing the previous replica state, even if its events arrive after the
//! host's disk acknowledgement. Refuse stale upserts and removals for locally
//! changed chats until the actor reaches each publication. Its correction
//! follows the receipt. These barriers never cross the wire or go to disk.
use super::{Arc, Command, Conversation, HashMap, Link, Patch, Store};

#[derive(Clone, Copy)]
enum Intent {
    Delete(u64),
    Upsert(u64),
}

#[derive(Default)]
pub(super) struct Pending(HashMap<String, Intent>);

impl Pending {
    fn updates(&self, patch: &Patch) -> Vec<(String, Intent)> {
        let mut updates = Vec::new();
        let rev = patch.revision;
        updates.extend(
            patch
                .removed
                .iter()
                .cloned()
                .map(|id| (id, Intent::Delete(rev))),
        );
        updates.extend(
            patch
                .upsert
                .iter()
                .map(|chat| (chat.id.clone(), Intent::Upsert(rev))),
        );
        updates
    }

    pub(super) fn published(&mut self, rev: u64, store: &Store) {
        self.0.retain(|id, intent| match intent {
            // A local insertion while the delete was saving survives the
            // earlier receipt. Its own save will attach the new revision.
            Intent::Delete(r) => *r > rev || store.unsaved_chat(id),
            Intent::Upsert(r) => *r > rev,
        });
    }

    pub(super) fn current(
        &self,
        mut upsert: Vec<Arc<Conversation>>,
        mut remove: Vec<String>,
    ) -> (Vec<Arc<Conversation>>, Vec<String>) {
        if !self.0.is_empty() {
            upsert.retain(|chat| !self.0.contains_key(&chat.id));
            remove.retain(|id| !self.0.contains_key(id));
        }
        (upsert, remove)
    }
}

impl Link {
    pub(super) fn publish(&mut self, patch: Patch) -> Result<(), String> {
        let updates = self.pending.updates(&patch);
        self.send(Command::Publish(patch))?;
        self.pending.0.extend(updates);
        Ok(())
    }

    // A poll containing only stale rows no longer needs a disk write. The
    // actor must still be released, or future checkpoints and jobs can stall.
    pub(super) fn received(&mut self, store: &Store, id: u64) -> Option<Command> {
        if id == 0 {
            return None;
        }
        self.ack = store.unsaved().then(|| (store.revision(), id));
        self.ack.is_none().then_some(Command::SavedLocal(id))
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Command, Conversation, HashMap, Link, Pending, Store};
    use studio_domain::Settings;

    fn save(store: &mut Store, pending: &mut Pending) -> u64 {
        let patch = store.outgoing().unwrap();
        pending.0.extend(pending.updates(&patch));
        store.saved(patch.revision);
        patch.revision
    }

    #[test]
    fn in_flight_upsert_cannot_restore_a_deletion_after_its_disk_ack() {
        let mut link = Link::default();
        let mut store = Store::default();
        let chat = Conversation::new(Settings::default(), None, 1);
        let next = Arc::new(Conversation::new(Settings::default(), None, 2));
        store.load(chat.clone(), vec![]).unwrap();
        store.remove(&chat.id).unwrap();
        let revision = save(&mut store, &mut link.pending);
        let stale = Arc::new(chat);
        let (rows, remove) = link.pending.current(vec![stale.clone()], Vec::new());
        assert!(rows.is_empty());
        store
            .receive(None, rows, &remove, HashMap::new(), true)
            .unwrap();
        assert!(store.get(&stale.id).is_none());
        assert!(!store.unsaved());
        assert!(matches!(
            link.received(&store, 13),
            Some(Command::SavedLocal(13))
        ));
        assert!(link.ack.is_none());

        let (rows, remove) = link
            .pending
            .current(vec![stale.clone(), next.clone()], vec![stale.id.clone()]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, next.id);
        assert!(remove.is_empty());
        store
            .receive(None, rows, &remove, HashMap::new(), true)
            .unwrap();
        assert!(link.received(&store, 14).is_none());
        assert_eq!(link.ack, Some((store.revision(), 14)));
        assert!(link.received(&store, 0).is_none());
        assert_eq!(link.ack, Some((store.revision(), 14)));
        link.pending.published(revision, &store);
        let (rows, _) = link.pending.current(vec![stale], vec![]);
        assert_eq!(rows.len(), 1, "a subsequent remote recreation is valid");
    }

    #[test]
    fn delete_then_recreate_stays_protected_until_the_right_receipt() {
        for first_ack_before_save in [false, true] {
            let mut pending = Pending::default();
            let mut store = Store::default();
            let mut chat = Conversation::new(Settings::default(), None, 1);
            store.load(chat.clone(), vec![]).unwrap();
            store.remove(&chat.id).unwrap();
            let deleting = save(&mut store, &mut pending);
            chat.title = "Restored".into();
            store.insert(chat.clone()).unwrap();
            if first_ack_before_save {
                pending.published(deleting, &store);
            }
            let recreated = save(&mut store, &mut pending);
            pending.published(deleting, &store);
            let (rows, remove) = pending.current(vec![], vec![chat.id.clone()]);
            store
                .receive(None, rows, &remove, HashMap::new(), true)
                .unwrap();
            assert_eq!(store.get(&chat.id).unwrap().title, "Restored");
            pending.published(recreated, &store);
            assert!(pending.0.is_empty());
            chat.title = "Later remote edit".into();
            let (rows, remove) = pending.current(vec![Arc::new(chat.clone())], vec![]);
            store
                .receive(None, rows, &remove, HashMap::new(), true)
                .unwrap();
            assert_eq!(store.get(&chat.id).unwrap().title, "Later remote edit");
            let (rows, remove) = pending.current(vec![], vec![chat.id.clone()]);
            store
                .receive(None, rows, &remove, HashMap::new(), true)
                .unwrap();
            assert!(store.get(&chat.id).is_none());
        }
    }

    #[test]
    fn a_pre_save_poll_cannot_undo_an_edit_during_its_publication() {
        let mut pending = Pending::default();
        let mut store = Store::default();
        let chat = Conversation::new(Settings::default(), None, 1);
        store.load(chat.clone(), vec![]).unwrap();
        store.edit(&chat.id).unwrap().title = "Desk".into();
        let one = save(&mut store, &mut pending);
        store.edit(&chat.id).unwrap().title = "Desk again".into();
        let two = save(&mut store, &mut pending);
        pending.published(one, &store);
        let (rows, remove) = pending.current(vec![Arc::new(chat.clone())], vec![chat.id.clone()]);
        assert!(rows.is_empty() && remove.is_empty());
        assert_eq!(store.get(&chat.id).unwrap().title, "Desk again");
        pending.published(two, &store);
        let (rows, _) = pending.current(vec![Arc::new(chat)], vec![]);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn no_receipt_is_expected_after_a_failed_enqueue() {
        let mut link = Link::default();
        let mut store = Store::default();
        let chat = Conversation::new(Settings::default(), None, 1);
        store.load(chat.clone(), vec![]).unwrap();
        store.remove(&chat.id).unwrap();
        assert!(link.publish(store.outgoing().unwrap()).is_err());
        assert!(link.pending.0.is_empty());
    }
}
