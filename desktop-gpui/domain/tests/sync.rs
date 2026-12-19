use serde_json::json;
use std::{collections::HashMap, sync::Arc};
use studio_domain::*;

fn row(name: &str) -> Arc<Chat> {
    let mut c = Chat::new(Settings::default(), None, 25);
    c.title = name.into();
    Arc::new(c)
}
#[test]
fn metadata_edits_retain_their_observed_state_until_an_ordered_receipt() {
    for persist in [true, false] {
        let mut store = Store::default();
        let mut initial = store.meta.shared();
        initial["claudeInstructions"] = json!("Original");
        store
            .receive(Some(&initial), vec![], &[], HashMap::new(), persist)
            .unwrap();
        store.saved(store.revision());
        let observed = store.seed().observed.unwrap();
        assert!(Arc::ptr_eq(&observed, &store.meta));
        assert!(store.accepts_shared_meta());
        store
            .meta_mut()
            .extra
            .insert("claudeInstructions".into(), json!("First"));
        let first = store.outgoing().unwrap();
        assert!(Arc::ptr_eq(first.observed.as_ref().unwrap(), &observed));
        assert!(first.args().get("observed").is_none());
        assert!(!store.accepts_shared_meta());
        store.saved(first.revision);
        assert!(!store.accepts_shared_meta());
        store
            .meta_mut()
            .extra
            .insert("claudeInstructions".into(), json!("Second"));
        let second = store.outgoing().unwrap();
        store.mark_published(first.revision);
        store.mark_published(second.revision + 1);
        assert!(!store.accepts_shared_meta());
        assert!(Arc::ptr_eq(second.observed.as_ref().unwrap(), &observed));
        store.mark_published(second.revision);
        store.mark_published(first.revision);
        assert!(store.accepts_shared_meta());
        let mut joined = second.index.shared();
        joined["codexInstructions"] = json!("Remote");
        store
            .receive(Some(&joined), vec![], &[], HashMap::new(), persist)
            .unwrap();
        let after = store.seed().observed.unwrap();
        assert!(Arc::ptr_eq(&after, &store.meta));
        assert!(!Arc::ptr_eq(&after, &observed));
        assert_eq!(observed.shared()["claudeInstructions"], "Original");
        assert_eq!(after.shared()["claudeInstructions"], "Second");
        assert_eq!(after.shared()["codexInstructions"], "Remote");
    }
}
#[test]
fn imported_saves_do_not_echo_and_an_interleaved_edit_stays_dirty() {
    let mut desktop = Store::default();
    let a = row("a");
    let b = row("b");
    let meta = desktop.meta.shared();
    desktop
        .receive(
            Some(&meta),
            vec![a.clone(), b.clone()],
            &[],
            HashMap::new(),
            true,
        )
        .unwrap();
    let pending = desktop.patch().unwrap();
    assert!(desktop.outgoing().is_none());
    assert_eq!(pending.upsert.len(), 2);
    desktop.edit(&a.id).unwrap().title = "local".into();
    assert_eq!(desktop.outgoing().unwrap().upsert.len(), 1);
    desktop.saved(pending.revision);
    let patch = desktop.outgoing().unwrap();
    assert_eq!(patch.upsert[0].title, "local");
    desktop
        .receive(
            None,
            vec![a.clone()],
            std::slice::from_ref(&b.id),
            HashMap::new(),
            true,
        )
        .unwrap();
    assert_eq!(desktop.get(&a.id).unwrap().title, "local");
    assert_eq!(desktop.order(), std::slice::from_ref(&a.id));
    desktop.saved(patch.revision);
    assert!(desktop.outgoing().is_none());
    assert!(desktop.unsaved());
    assert!(desktop.patch().unwrap().upsert.is_empty());
}
#[test]
fn viewer_does_not_rewrite_incoming_data_on_open() {
    let mut viewer = Store::default();
    let a = row("A");
    let b = row("B");
    viewer
        .receive(
            Some(&viewer.meta.shared()),
            vec![a.clone()],
            &[],
            HashMap::new(),
            false,
        )
        .unwrap();
    assert!(!viewer.unsaved());
    assert_eq!(viewer.seed().upsert[0].title, "A");
    let broken = viewer.receive(
        None,
        vec![b.clone(), b],
        std::slice::from_ref(&a.id),
        HashMap::new(),
        false,
    );
    assert!(broken.is_err());
    assert_eq!(viewer.order(), std::slice::from_ref(&a.id));
}
#[test]
fn desktop_open_preserves_recency_and_automatic_continuations() {
    let mut desktop = Store::default();
    let env = new_id();
    let mut a = Chat::new(Settings::default(), None, 40);
    a.messages.push(Arc::new(Message::user("first".into(), 50)));
    let mut b = Chat::new(Settings::default(), None, 55);
    let mut response = Message::reply(Settings::default(), 56);
    response.finish(Status::Error, None, None);
    response
        .extra
        .insert("autoContinue".into(), json!({"at":90}));
    b.messages.push(Arc::new(response));
    desktop.insert(a.clone()).unwrap();
    desktop.insert(b.clone()).unwrap();
    let first = json!({"id":new_id(),"startedAt":100});
    desktop.desktop_session(&env, &first).unwrap();
    assert_eq!(desktop.get(&a.id).unwrap().updated_at, a.updated_at);
    assert!(desktop.get(&a.id).unwrap().archived());
    assert!(!desktop.get(&b.id).unwrap().archived());
    let rev = desktop.revision();
    desktop.desktop_session(&env, &first).unwrap();
    assert_eq!(desktop.revision(), rev);
    desktop
        .desktop_session(&env, &json!({"id":new_id(),"startedAt":200}))
        .unwrap();
    assert_eq!(desktop.meta.list("appSessions").len(), 1);
}
#[test]
fn receipt_does_not_create_another_edit_or_override_newer_text() {
    let key = format!("chat:{}", new_id());
    let mut drafts = Drafts::default();
    drafts.set(&key, "one".into(), None, 10);
    assert_eq!(drafts.edits_after(0).len(), 1);
    drafts.set(&key, "two".into(), None, 11);
    assert!(
        !drafts
            .received(json!({"key":key,"text":"one","updatedAt":10,"shared":10}))
            .unwrap()
    );
    assert_eq!(drafts.text(&key), "two");
    let merged = json!({"key":key,"text":"two","updatedAt":11,"shared":10});
    assert!(drafts.received(merged.clone()).unwrap());
    assert!(!drafts.received(merged).unwrap());
    assert_eq!(drafts.get(&key).unwrap().shared, Some(10));
    assert!(drafts.edits_after(0).is_empty());
    drafts.set(&key, String::new(), None, 12);
    assert_eq!(drafts.edits_after(0)[0].text, "");
    drafts
        .received(json!({"key":key,"cleared":true,"updatedAt":12,"shared":12}))
        .unwrap();
    assert!(drafts.edits_after(0).is_empty());
}

#[test]
fn pending_local_deletion_survives_an_earlier_save_and_late_import() {
    for persist in [true, false] {
        let mut store = Store::default();
        let chat = row("Old title");
        store.load((*chat).clone(), vec![]).unwrap();
        store.edit(&chat.id).unwrap().title = "Saved title".into();
        let writing = store.patch().unwrap();
        store.remove(&chat.id).unwrap();
        store.saved(writing.revision);
        store
            .receive(None, vec![chat.clone()], &[], HashMap::new(), persist)
            .unwrap();
        assert!(store.get(&chat.id).is_none());
        let deletion = store.outgoing().unwrap();
        assert_eq!(deletion.removed, std::slice::from_ref(&chat.id));
        assert!(deletion.order.is_empty() && deletion.upsert.is_empty());
        assert!(deletion.args().get("removed").is_none());
        assert!(store.seed().removed.is_empty());
        store.saved(deletion.revision);
        assert!(store.outgoing().is_none());
        store.meta_mut();
        assert!(store.outgoing().unwrap().removed.is_empty());
    }
}

#[test]
fn remove_recreate_and_remove_again_preserve_the_latest_local_operation() {
    let mut store = Store::default();
    let chat = (*row("old")).clone();
    store.load(chat.clone(), vec![]).unwrap();
    store.remove(&chat.id).unwrap();
    let deleting = store.patch().unwrap();
    let mut replacement = chat.clone();
    replacement.title = "replacement".into();
    store.insert(replacement).unwrap();
    store.saved(deleting.revision);
    let recreated = store.outgoing().unwrap();
    assert!(recreated.removed.is_empty());
    assert_eq!(recreated.order, std::slice::from_ref(&chat.id));
    assert_eq!(recreated.upsert[0].title, "replacement");
    assert_eq!(deleting.removed, std::slice::from_ref(&chat.id));
    store.remove(&chat.id).unwrap();
    store.saved(recreated.revision);
    store.saved(deleting.revision);
    assert_eq!(
        store.outgoing().unwrap().removed,
        std::slice::from_ref(&chat.id)
    );
}

#[test]
fn remote_deletes_update_the_disk_order_without_echoing_as_local_intent() {
    let mut store = Store::default();
    let a = row("local");
    let b = row("remote");
    store.load((*a).clone(), vec![]).unwrap();
    store.load((*b).clone(), vec![]).unwrap();
    store.remove(&a.id).unwrap();
    store
        .receive(
            None,
            vec![],
            std::slice::from_ref(&b.id),
            HashMap::new(),
            true,
        )
        .unwrap();
    let disk = store.patch().unwrap();
    assert!(disk.order.is_empty());
    assert_eq!(disk.args()["order"], json!([]));
    assert_eq!(
        store.outgoing().unwrap().removed,
        std::slice::from_ref(&a.id)
    );
}
