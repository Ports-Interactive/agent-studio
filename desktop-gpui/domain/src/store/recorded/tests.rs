use crate::{Block, Chat, Message, Settings, Status, Store};
use serde_json::{Value, json};
use std::sync::Arc;

fn reply(text: &str) -> Arc<Message> {
    let mut m = Message::reply(Settings::default(), 1);
    m.status = Status::Complete;
    m.blocks.push(Arc::new(Block::Reasoning {
        id: "r".into(),
        revision: 1,
        text: format!("why {text}"),
        extra: Default::default(),
    }));
    m.blocks.push(Arc::new(Block::markdown(text.into())));
    m.extra
        .insert("fileChanges".into(), json!({"revision":3,"edits":[]}));
    m.extra.insert("artifacts".into(), json!([{"title":text}]));
    Arc::new(m)
}

fn restored() -> Chat {
    let mut chat = Chat::new(Settings::default(), None, 1);
    chat.messages.push(reply("First"));
    chat.extra
        .insert("rewind".into(), json!({"at":1,"removed":[reply("Second")]}));
    chat
}

fn swap(chat: &mut Chat) {
    let last = &mut chat.extra["rewind"]["removed"][0];
    let next = serde_json::from_value(last.take()).unwrap();
    *last = json!(std::mem::replace(&mut chat.messages[0], next));
}

#[test]
fn restore_across_rewind_in_both_directions_without_losing_local_metadata() {
    for moved in [false, true] {
        let mut whole = restored();
        let id = whole.id.clone();
        let mut store = Store::default();
        store.load(whole.clone(), Vec::new()).unwrap();
        assert!(store.release_work(&id));
        assert!(store.is_light(&id));
        let chat = store.edit(&id).unwrap();
        assert_eq!(chat.messages[0].blocks.len(), 1);
        let removed = &mut chat.extra["rewind"]["removed"][0];
        assert_eq!(removed["blocks"].as_array().unwrap().len(), 1);
        assert!(removed.get("fileChanges").is_none());
        if moved {
            swap(chat);
            swap(&mut whole);
        }
        // In a browser projection the source may also own the artifact HTML.
        let chat = store.edit(&id).unwrap();
        Arc::make_mut(&mut chat.messages[0])
            .extra
            .remove("artifacts");
        let past = &mut chat.extra["rewind"]["removed"][0];
        past.as_object_mut().unwrap().remove("artifacts");
        chat.title = "Local".into();
        past["status"] = json!("cancelled");
        let mut expected = whole.clone();
        expected.title = "Local".into();
        expected.extra["rewind"]["removed"][0]["status"] = json!("cancelled");
        if moved {
            swap(&mut whole);
        }
        let patch = store.patch().unwrap();
        assert_eq!(patch.restore[&id].len(), 2);
        store.hydrate(whole).unwrap();
        assert_eq!(json!(store.get(&id)), json!(expected));
        assert_eq!(patch.upsert[0].messages[0].blocks.len(), 1);
        assert!(!store.is_light(&id));
        assert!(store.unsaved_chat(&id));
        assert!(store.patch().unwrap().restore.is_empty());
    }
}

#[test]
fn failed_rewind_recovery_is_atomic_and_retryable() {
    let original = restored();
    let id = original.id.clone();
    let mut store = Store::default();
    store.load(original.clone(), Vec::new()).unwrap();
    assert!(store.release_work(&id));
    let before = store.snapshot(&id).unwrap();
    for variant in ["run", "role", "text", "missing", "duplicate"] {
        let mut source = original.clone();
        let past = &mut source.extra["rewind"]["removed"][0];
        match variant {
            "run" => past["runId"] = json!(crate::new_id()),
            "role" => past["role"] = json!("user"),
            "text" => past["blocks"][1]["text"] = json!("Edited"),
            "missing" => *past = Value::Null,
            "duplicate" => past["id"] = json!(source.messages[0].id),
            _ => unreachable!(),
        }
        assert!(store.hydrate(source).is_err(), "{variant}");
        assert!(Arc::ptr_eq(&store.snapshot(&id).unwrap(), &before));
        assert!(store.is_light(&id));
    }
    store.hydrate(original.clone()).unwrap();
    assert_eq!(json!(store.get(&id)), json!(original));
}

#[test]
fn only_removed_work_needs_to_be_present() {
    let mut original = restored();
    original.messages.clear();
    let id = original.id.clone();
    let mut store = Store::default();
    store.load(original.clone(), Vec::new()).unwrap();
    assert!(store.release_work(&id));
    let before = store.snapshot(&id).unwrap();
    assert!(
        before.extra["rewind"]["removed"][0]
            .get("fileChanges")
            .is_none()
    );
    store.hydrate(original.clone()).unwrap();
    assert_eq!(json!(store.get(&id)), json!(original));
}
