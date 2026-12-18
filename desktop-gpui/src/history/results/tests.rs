use super::super::state::Scope;
use super::{Cache, Data, Entry, Info, Key, Load, Request, connection};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{Chat, Message};

fn record() -> Value {
    json!({"version":1,"toolId":"tool","startLine":2147483647,"stdout":{"text":"one\ntwo\n","bytes":8,"complete":true},"stderr":{"text":"warning","bytes":7,"complete":true},"images":[],"imagesOmitted":0,"truncated":false})
}
fn setup() -> (Chat, Arc<Message>, Key) {
    let mut chat = Chat::new(Default::default(), None, 1);
    chat.settings.connection_id = Some("machine".into());
    let tool = json!({"id":"tool","name":"Bash","output":{"bytes":15}});
    let message:Message=serde_json::from_value(json!({"id":"message","runId":"capture","role":"assistant","status":"complete","createdAt":"2026-12-17","blocks":[{"type":"activity","text":"call","tool":tool}]})).unwrap();
    let key = Key::for_call(&chat, &message, &tool, Request::Text { full: false }).unwrap();
    let message = Arc::new(message);
    chat.messages.push(message.clone());
    (chat, message, key)
}
#[test]
fn host_reads_are_confined_to_the_selected_run_and_tool() {
    let (chat, message, mut key) = setup();
    assert_eq!(connection(&chat, &message), Some("machine"));
    assert_eq!(
        key.args(),
        (
            "read_tool_output",
            json!({"runId":"capture","toolId":"tool","full":false})
        )
    );
    let mut other = (*message).clone();
    other.run_id = Some("other".to_owned());
    assert!(!key.owner(&other));
    other.run_id = None;
    assert!(
        Key::for_call(
            &chat,
            &other,
            &json!({"id":"tool","output":{}}),
            Request::Text { full: true }
        )
        .is_none()
    );
    let mut wrong = record();
    wrong["toolId"] = json!("other");
    assert!(key.decode(wrong).is_err());
    let mut corrupted = record();
    corrupted["images"] = json!([{"index":0,"mediaType":"image/png","bytes":1},{"index":0,"mediaType":"image/png","bytes":1}]);
    assert!(key.decode(corrupted).is_err());
    let mut malformed = record();
    malformed["stdout"]["bytes"] = json!(-1);
    assert!(key.decode(malformed).is_err());
    key.request = Request::Picture {
        index: 17,
        kind: "image/png".into(),
    };
    assert_eq!(
        key.args(),
        (
            "read_tool_output_image",
            json!({"runId":"capture","toolId":"tool","index":17})
        )
    );
    let png = include_bytes!("../../../../static/icons/icon-192.png");
    let picture = json!({"bytes":png.len(),"mediaType":"image/png","data":STANDARD.encode(png)});
    assert!(matches!(key.decode(picture.clone()),Ok(Data::Picture{bytes,..})if bytes==png.len()));
    for bogus in ["image/svg+xml", "image/webp", "image/jpeg", "image/tiff"] {
        let mut wrong = picture.clone();
        wrong["mediaType"] = json!(bogus);
        assert!(key.decode(wrong.clone()).is_err());
        let mut wrong_key = key.clone();
        wrong_key.request = Request::Picture {
            index: 17,
            kind: bogus.into(),
        };
        assert!(wrong_key.decode(wrong).is_err());
    }
    for bad in ["@@@@", "Zm9v", "iVBORw0KGgo="] {
        let mut wrong = picture.clone();
        wrong["data"] = json!(bad);
        wrong["bytes"] = json!(STANDARD.decode(bad).unwrap_or_default().len());
        assert!(key.decode(wrong).is_err());
    }
}
fn waiting(owner: &Arc<Message>, lease: &Arc<()>, ticket: u64) -> Entry {
    let mut readers = super::Readers::default();
    readers.add(Arc::downgrade(lease));
    Entry {
        ticket,
        used: ticket,
        owner: Arc::downgrade(owner),
        load: Load::Loading,
        readers,
    }
}
#[test]
fn retry_connection_switch_and_session_end_invalidate_stale_completion() {
    let (mut chat, message, key) = setup();
    let mut cache = Cache::default();
    let lease = Arc::new(());
    let scope = Scope::reply(&chat.id, &message.id);
    cache
        .entries
        .insert(key.clone(), waiting(&message, &lease, 1));
    assert!(cache.owns(&key, &scope));
    assert!(!cache.owns(&key, &Scope::reply("different-chat", &message.id)));
    cache.retry(&key);
    cache
        .entries
        .insert(key.clone(), waiting(&message, &lease, 2));
    assert!(!cache.settle(&key, 1, key.decode(record())));
    assert!(cache.settle(&key, 2, key.decode(record())));
    assert!(matches!(cache.entries[&key].load, Load::Ready(_)));
    chat.settings.connection_id = Some("new".into());
    cache.observe(&chat, &message);
    assert!(cache.entries.is_empty());
    cache
        .entries
        .insert(key.clone(), waiting(&message, &lease, 3));
    cache.forget(&chat.id);
    assert!(!cache.settle(&key, 3, key.decode(record())));
}
#[test]
fn cache_pressure_only_reclaims_unmounted_content() {
    let (_, message, key) = setup();
    let mut cache = Cache::default();
    let lease = Arc::new(());
    let mut writable = key.clone();
    for i in 0..=super::CACHE_ENTRIES {
        writable.request = Request::Picture {
            kind: "image/png".into(),
            index: i as u64,
        };
        cache
            .entries
            .insert(writable.clone(), waiting(&message, &lease, i as u64));
        assert!(cache.settle(&writable, i as u64, key.decode(record())));
    }
    assert_eq!(cache.entries.len(), super::CACHE_ENTRIES + 1);
    drop(lease);
    cache.trim();
    assert_eq!(cache.entries.len(), super::CACHE_ENTRIES);
    assert!(
        !cache
            .entries
            .keys()
            .any(|k| matches!(k.request, Request::Picture { index: 0, .. }))
    );
}
#[test]
fn unshortened_copy_preserves_line_breaks_and_streams() {
    let (_, _, key) = setup();
    let Data::Text(t) = key.decode(record()).unwrap() else {
        panic!()
    };
    assert_eq!(&*t.copy, "one\ntwo\nwarning");
    assert_eq!(t.gutter.as_deref(), Some("2147483647\n2147483648"));
    let mut long = record();
    long["stdout"]["text"] = json!("train\n".repeat(50000));
    long["stdout"]["complete"] = json!(false);
    let Data::Text(t) = key.decode(long).unwrap() else {
        panic!()
    };
    assert!(t.tall && t.partial && t.gutter.is_none());
    assert_eq!(t.copy.len(), 6 * 50000 + 7);
}

#[test]
#[cfg(not(target_family = "wasm"))]
fn transcript_metadata_matches_typescript() {
    let (_, _, key) = setup();
    let cases = [
        0,
        9,
        1023,
        1024,
        1280,
        10239,
        10240,
        1048575,
        1048576,
        28121433,
        2000000000,
        50000000000u64,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, bytes)| {
        let mut record = record();
        record["stdout"]["text"] = json!("line\r\n".repeat(2 * i));
        let image = json!({"index":1,"mediaType":"image/png","bytes":bytes,"width":42,"height":67});
        json!({"kind":"transcript","options":{"record":record,"image":image}})
    })
    .collect::<Vec<_>>();
    for (case, expected) in cases.iter().zip(super::super::reference::reference(&cases)) {
        let source = &case["options"];
        let image: Info = serde_json::from_value(source["image"].clone()).unwrap();
        let Data::Text(out) = key.decode(source["record"].clone()).unwrap() else {
            panic!()
        };
        assert_eq!(
            expected,
            json!([
                true,
                image.label(),
                out.stdout.lines().count(),
                out.stderr.lines().count()
            ])
        );
        assert_eq!(
            out.tall,
            expected[2].as_u64().unwrap() + expected[3].as_u64().unwrap() > 18
        );
    }
}
