use crate::{Block, Chat, Message, Settings, Status, Store, StoredProjection};
use serde_json::json;
use std::{collections::HashMap, sync::Arc};

fn message(text: &str) -> Arc<Message> {
    let mut answer = Message::reply(Settings::default(), 1);
    answer.status = Status::Complete;
    answer.blocks.push(Arc::new(Block::Reasoning {
        id: "trace".into(),
        revision: 1,
        text: "private reasoning".into(),
        extra: Default::default(),
    }));
    answer.blocks.push(Arc::new(Block::markdown(text.into())));
    answer
        .extra
        .insert("fileChanges".into(), json!({"revision": 3, "edits":[]}));
    answer.extra.insert(
        "artifacts".into(),
        json!([{"title":text, "html":"<main>memo</main>"}]),
    );
    answer.extra.insert("usage".into(), json!({"output":124}));
    Arc::new(answer)
}

fn loaded() -> (Store, Chat) {
    let mut whole = Chat::new(Settings::default(), None, 1);
    whole.messages.push(message("two"));
    let mut store = Store::default();
    store.load(whole.clone(), Vec::new()).unwrap();
    (store, whole)
}

#[test]
fn viewer_returns_the_exact_negotiated_rows_and_keeps_its_own_messages() {
    let (mut store, whole) = loaded();
    let id = &whole.id;
    assert!(store.release_work(id));
    let light = store.edit(id).unwrap();
    let row = Arc::make_mut(&mut light.messages[0]);
    row.extra.remove("artifacts");
    let local = message("local only");
    light.messages.push(local.clone());
    store.saved(store.revision());
    let revision = store.revision();
    let omitted = store.snapshot(id).unwrap();
    let cache = store.hydrate_tracked(whole.clone()).unwrap().unwrap();
    let now = store.get(id).unwrap();
    assert_eq!(json!(now.messages[0]), json!(whole.messages[0]));
    assert!(Arc::ptr_eq(&local, &now.messages[1]));
    let old = store.return_to_projection(cache).unwrap();
    assert!(store.is_light(id));
    assert_eq!(old.messages[0].blocks.len(), 2);
    assert!(Arc::ptr_eq(&omitted, &store.snapshot(id).unwrap()));
    assert!(Arc::ptr_eq(&local, &store.get(id).unwrap().messages[1]));
    assert_eq!(store.revision(), revision);
    assert!(store.patch().is_none());
    store.hydrate(whole.clone()).unwrap();
    assert_eq!(json!(store.get(id).unwrap()), json!(old));
}

#[test]
fn no_release_before_save_or_after_replacement_even_if_the_revision_matches() {
    let (mut store, whole) = loaded();
    let id = &whole.id;
    store.edit(id).unwrap().title = "writing".into();
    let staged = store.patch().unwrap();
    let during = StoredProjection::from_desktop(&staged.upsert[0]).unwrap();
    assert!(store.return_to_projection(during).is_none());
    let stale = StoredProjection::from_desktop(&staged.upsert[0]).unwrap();
    store.edit(id).unwrap().title = "last edit".into();
    store.saved(staged.revision);
    assert!(store.unsaved_chat(id));
    store.saved(store.revision());
    assert!(store.return_to_projection(stale).is_none());
    let stale = StoredProjection::from_desktop(&store.snapshot(id).unwrap()).unwrap();
    let rev = store.revision();
    let mut remote = whole.clone();
    remote.title = "remote".into();
    store
        .receive(
            None,
            vec![Arc::new(remote.clone())],
            &[],
            HashMap::new(),
            false,
        )
        .unwrap();
    assert_eq!(store.revision(), rev);
    assert!(store.return_to_projection(stale).is_none());
    assert_eq!(json!(store.get(id)), json!(remote));
    let stale = StoredProjection::from_desktop(&store.snapshot(id).unwrap()).unwrap();
    store.remove(id).unwrap();
    store.saved(store.revision());
    store.insert(whole.clone()).unwrap();
    store.saved(store.revision());
    assert!(store.return_to_projection(stale).is_none());
    assert_eq!(json!(store.get(id)), json!(whole));
}

#[test]
fn a_committed_edit_reopens_with_the_new_history_including_diffs_and_usage() {
    let (mut store, whole) = loaded();
    let id = &whole.id;
    assert!(store.release_work(id));
    let stale = store.hydrate_tracked(whole.clone()).unwrap().unwrap();
    let edited = store.edit(id).unwrap();
    edited.messages.push(message("third"));
    edited.title = "New title".into();
    let written = store.patch().unwrap();
    store.saved(written.revision);
    assert!(store.return_to_projection(stale).is_none());
    let file = &written.upsert[0];
    let projection = StoredProjection::from_desktop(file).unwrap();
    let old = store.return_to_projection(projection).unwrap();
    assert!(Arc::ptr_eq(&old, file));
    let light = store.get(id).unwrap();
    assert_eq!(light.messages[1].extra["usage"]["output"], 124);
    assert_eq!(light.messages[1].extra["artifacts"][0]["title"], "third");
    assert!(!light.messages[1].extra.contains_key("fileChanges"));
    assert_eq!(light.messages[0].blocks.len(), 1);
    store.hydrate((**file).clone()).unwrap();
    assert_eq!(json!(store.get(id)), json!(old));
}

#[test]
fn running_queued_waiting_and_rewound_work_stays_whole() {
    for field in ["running", "queue", "rewind", "background", "auto"] {
        let (mut store, original) = loaded();
        let id = &original.id;
        let chat = store.edit(id).unwrap();
        let last = Arc::make_mut(&mut chat.messages[0]);
        match field {
            "queue" => {
                store
                    .enqueue(id, "Again".into(), &crate::new_id(), 2)
                    .unwrap();
            }
            "running" => last.status = Status::Running,
            "rewind" => {
                chat.extra
                    .insert("rewind".into(), json!({"removed":[{"status":"running"}]}));
            }
            "background" => {
                last.extra.insert("backgroundWait".into(), json!(1));
            }
            "auto" => {
                last.extra
                    .insert("autoContinue".into(), json!({"at":"later"}));
            }
            _ => unreachable!(),
        }
        store.saved(store.revision());
        assert!(!store.release_work(id), "{field}");
        assert!(!store.is_light(id));
    }
}
