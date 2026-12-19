use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use studio_portability::{
    archive::{Archive, FOOTER, check_source, pictures},
    parse,
};

fn metadata() -> Value {
    json!({
        "version":3,
        "fleet":{"computers":[],"accounts":[{"id":"account","name":"Alice","credentials":"private"}],
            "connections":[{"id":"terminal","profile":"existing","accessToken":"private"}],
            "environments":[],"runtime":"private"},
        "preferences":{"lastProvider":"codex","modelByProvider":{},"reasoningByProvider":{},
            "appearance":"private","recentLocations":[{"path":"project","token":"private"}]},
        "queuedMessages":[{"text":"private"}],"authentication":"private","relay":"private",
        "window":"private","workflowStore":{"private":true},"drafts":{"text":"private"},
        "comparisons":["paired"],"inputTemplates":["content"],"conversations":[{"id":"stale"}]
    })
}

fn chat(id: &str) -> Value {
    json!({"id":id,"title":"Test","createdAt":"now","location":{"environmentId":"host","path":"project","auth":"private"},
        "settings":{"provider":"codex","credentials":"private"},"runtime":"private","messages":[
            {"id":"q","role":"user","blocks":[{"type":"markdown","text":"First"}]},
            {"id":"a","role":"assistant","createdAt":"then","status":"running","runId":"run",
             "settings":{"model":"A","connectionId":"account","session":"private"},
             "blocks":[{"type":"activity","data":{"API_KEY":"user content"}},{"type":"markdown","text":"Second"}]}
        ],"rewind":{"removed":[{"id":"r","role":"user","blocks":[]}]}})
}

fn complete(order: Vec<String>, docs: Vec<Value>) -> (Value, Vec<u8>, usize) {
    let mut bytes = vec![];
    let workflow = json!({"docs":[{"id":"flow"}],"events":{"flow":[{"seq":1}]},"leases":"private"});
    let (mut archive, data) = Archive::start(metadata(), Some(workflow), order).unwrap();
    bytes.extend(data);
    for doc in docs {
        bytes.extend(archive.push(doc).unwrap());
    }
    let missing = archive.finish().unwrap();
    bytes.extend(FOOTER);
    (serde_json::from_slice(&bytes).unwrap(), bytes, missing)
}

#[test]
fn workflow_sections_are_complete_and_deep_values_round_trip_with_chat_content() {
    use serde_json::value::RawValue;
    let nested = format!("{}42{}", "[".repeat(8192), "]".repeat(8192));
    let docs = format!(r#"[{{"id":"flow","body":{{"output":{nested}}}}}]"#);
    let input =
        format!(r#"{{"docs":{docs},"events":{{"flow":[{{"seq":1}}]}},"leases":"private"}}"#);
    let (mut archive, mut bytes) =
        Archive::start_encoded(metadata(), Some(&input), vec!["ok".into()]).unwrap();
    bytes.extend(archive.push(chat("ok")).unwrap());
    assert_eq!(archive.finish().unwrap(), 0);
    bytes.extend(FOOTER);
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Read {
        workflow_store: Workflows,
        conversations: Vec<Value>,
    }
    #[derive(serde::Deserialize)]
    struct Workflows {
        docs: Box<RawValue>,
        events: Value,
    }
    let restored: Read = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.workflow_store.docs.get(), docs);
    assert_eq!(restored.workflow_store.events["flow"][0]["seq"], 1);
    assert_eq!(restored.conversations[0]["messages"][0]["id"], "q");
    let chat = parse(&bytes[..]).unwrap();
    assert_eq!(chat[0].messages[1].text, "Second");
    assert_eq!(chat[0].removed.len(), 1);
    let preview = studio_portability::parse_text(&bytes[..]).unwrap();
    assert_eq!(preview[0].messages[0].text, "First");
    assert!(!std::str::from_utf8(&bytes).unwrap().contains("private"));
    for bad in [
        r#"{"docs":[]}"#,
        r#"{"docs":[],"events":[]}"#,
        r#"{"docs":[],"docs":[],"events":{}}"#,
        r#"{"events":{}}"#,
        r#"{"events":{},"docs":[],"events":{}}"#,
        r#"{"docs":{},"events":{}}"#,
        &input.replace("42]", "42,]"),
        &input.replace("42]", "42}"),
        &format!("{input}{{}}"),
    ] {
        assert!(Archive::start_encoded(metadata(), Some(bad), vec![]).is_err());
    }
}

#[test]
fn portable_fields_only_and_recorded_user_content_is_not_redacted() {
    let ids = vec!["b".into(), "a".into()];
    let (export, bytes, missing) = complete(ids, vec![chat("b"), chat("a")]);
    assert_eq!(missing, 0);
    assert!(!std::str::from_utf8(&bytes).unwrap().contains("private"));
    assert_eq!(
        export["preferences"]["recentLocations"][0]["path"],
        "project"
    );
    assert_eq!(export["fleet"]["connections"][0]["profile"], "existing");
    assert_eq!(export["conversations"][0]["id"], "b");
    assert_eq!(export["conversations"][1]["id"], "a");
    assert_eq!(
        export["conversations"][0]["messages"][1]["blocks"][0]["data"]["API_KEY"],
        "user content"
    );
    assert_eq!(export["workflowStore"]["events"]["flow"][0]["seq"], 1);
    assert_eq!(export["comparisons"][0], "paired");
    assert_eq!(export["inputTemplates"][0], "content");
    let docs = parse(&bytes[..]).unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[1].messages[1].text, "Second");
    assert!(
        complete(vec![], vec![]).0["conversations"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn pictures_inline_by_digest_across_rewind_and_keep_missing_references() {
    let data = b"\x89PNG\r\n\x1a\n\x00\x00";
    let hash = format!("{:x}", Sha256::digest(data));
    let stored = json!({"id":"picture1","mediaType":"image/png","name":"one","hash":hash,"bytes":data.len()});
    let missing = json!({"id":"picture2","mediaType":"image/png","name":"two","hash":"1".repeat(64),"bytes":42});
    let mut source = chat("a");
    source["messages"][0]["images"] = json!([stored, missing]);
    source["messages"][1]["images"] = json!([missing]);
    source["rewind"]["removed"][0]["images"] = json!([stored]);
    let mut doc = source.clone();
    let mut lookups = 0;
    for group in pictures(&mut doc) {
        lookups += 1;
        assert_eq!(group.occurrences(), 2);
        group.inline(data);
    }
    assert_eq!(lookups, 2);
    assert_eq!(
        pictures(&mut doc).map(|g| g.occurrences()).sum::<usize>(),
        2
    );
    let (result, bytes, count) = complete(vec!["a".into()], vec![doc]);
    assert_eq!(count, 2);
    let first = &result["conversations"][0];
    assert_eq!(first["messages"][0]["images"][1], missing);
    assert_eq!(first["messages"][1]["images"][0], missing);
    assert!(first["messages"][0]["images"][0].get("hash").is_none());
    assert_eq!(source["messages"][0]["images"][0], stored);
    let docs = parse(&bytes[..]).unwrap();
    assert_eq!(
        docs[0].messages[0].pictures[0].bytes.as_deref(),
        Some(&data[..])
    );
    assert_eq!(
        docs[0].removed[0].pictures[0].bytes.as_deref(),
        Some(&data[..])
    );
    assert!(docs[0].messages[1].pictures[0].bytes.is_none());
}

#[test]
fn never_silently_drop_or_replace_a_chat() {
    assert!(Archive::start(json!({"version":2}), None, vec![]).is_err());
    assert!(Archive::start(metadata(), Some(json!({"docs":[]})), vec![]).is_err());
    assert!(Archive::start(metadata(), None, vec!["a".into(), "a".into()]).is_err());
    let (mut archive, _) = Archive::start(metadata(), None, vec!["a".into(), "b".into()]).unwrap();
    assert!(archive.push(chat("b")).is_err());
    assert!(archive.push(json!({"id":"a"})).is_err());
    assert!(archive.push(chat("a")).is_ok());
    assert!(archive.finish().is_err());
}

#[test]
fn require_the_same_chat_message_run_account_and_location_when_restoring() {
    let local = chat("a");
    let ids = vec!["a".into(), "r".into()];
    let mut updated = local.clone();
    updated["messages"][1]["blocks"][1]["text"] = json!("Updated");
    updated["title"] = json!("Renamed");
    check_source(&local, &updated, &ids).unwrap();
    for path in [
        "/id",
        "/createdAt",
        "/messages/1/id",
        "/messages/1/role",
        "/messages/1/runId",
        "/messages/1/settings/connectionId",
        "/messages/1/createdAt",
        "/rewind/removed/0/id",
        "/location/path",
        "/location/environmentId",
    ] {
        let mut other = updated.clone();
        *other.pointer_mut(path).unwrap() = json!("other");
        assert!(check_source(&local, &other, &ids).is_err(), "{path}");
    }
    updated["messages"][0]["id"] = json!("r");
    assert!(check_source(&local, &updated, &ids).is_err());
}
