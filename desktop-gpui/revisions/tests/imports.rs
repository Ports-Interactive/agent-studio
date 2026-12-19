use serde_json::{Value, json};
use studio_domain::{Fleet, Meta, Properties, Provider, Status, iso, new_id};
use studio_revisions::{
    Catalog, Job, Listing, Origin, Source, imported_chat, picker_model, timestamp,
};

const MACHINE: &str = "d680df99-aa03-4562-b56b-162bbffb11c1";
const PLACE: &str = "d680df99-aa03-4562-b56b-162bbffb11c2";
const OWNER: &str = "d680df99-aa03-4562-b56b-162bbffb11c3";
const ACCOUNT: &str = "d680df99-aa03-4562-b56b-162bbffb11c4";
const OTHER: &str = "d680df99-aa03-4562-b56b-162bbffb11c5";

fn meta(provider: &str) -> Meta {
    let fleet: Fleet = serde_json::from_value(json!({
        "computers":[{"id":MACHINE,"name":"Local"}],
        "environments":[{"id":PLACE,"name":"Computer","computerId":MACHINE,"platform":"windows"}],
        "accounts":[{"id":OWNER,"name":"Avery","purpose":"test","provider":provider}],
        "connections":[
            {"id":ACCOUNT,"environmentId":PLACE,"profile":"isolated","accountId":OWNER},
            {"id":OTHER,"environmentId":PLACE,"profile":"isolated","accountId":OWNER},
        ]
    }))
    .unwrap();
    let mut meta = Meta {
        fleet,
        ..Meta::default()
    };
    meta.extra.insert(
        "autoCompactDefaults".into(),
        json!({"claude":100000,"codex":50000}),
    );
    meta
}
fn location() -> Value {
    json!({"computerId":MACHINE,"environmentId":PLACE,"path":"C:\\orchard"})
}
fn transcript() -> Value {
    json!({
        "title":"  Apple\n   tree   ","provider":"claude","model":"claude-opus-4-7","reasoning":"high",
        "connectionId":ACCOUNT,"location":location(),
        "createdAt":"2026-12-01T15:23:04+03:00","updatedAt":"2026-12-02T23:59:45.606Z",
        "messages":[
            {"role":"user","createdAt":"2026-12-01","text":"What fruit?","status":"complete",
             "images":[{"id":new_id(),"name":"apple.png","mediaType":"image/png","hash":"f".repeat(64),"bytes":22}]},
            {"role":"assistant","model":"claude-sonnet-4-5","reasoning":"medium","status":"complete",
             "durationMs":1480,"createdAt":"2026-12-02T09:04:00Z","runId":new_id(),
             "events":[
                {"kind":"reasoning","id":"block-a","revision":3,"text":"Look at the leaf.","truncated":false},
                {"kind":"reasoning","id":"block-a","revision":2,"text":"Old","truncated":false},
                {"kind":"text","text":"An apple."},
                {"kind":"text","text":"An apple from the orchard."},
                {"kind":"usage","revision":2,"input":75,"output":60},
                {"kind":"filechanges","fileChanges":{"revision":1,"edits":[{"path":"fruit.txt"}]}}
             ]},
             {"role":"assistant","createdAt":"invalid","status":"error","error":"Stopped"}
        ],
        "notes":["A record was skipped."]
    })
}
#[test]
fn import_replays_normal_event_revisions_aliases_images_and_default_auto_compaction() {
    let data = transcript();
    let id = new_id();
    let result = imported_chat(data.clone(), id.clone(), &meta("claude"), 100).unwrap();
    assert_eq!(result.notes, vec!["A record was skipped."]);
    let chat = result.chat;
    assert_eq!(chat.id, id);
    assert!(chat.archived());
    assert_eq!(chat.title, "Apple tree");
    assert_eq!(chat.created_at, "2026-12-01T12:23:04.000Z");
    assert_eq!(chat.updated_at, data["updatedAt"]);
    assert_eq!(chat.messages.len(), 3);
    assert_eq!(chat.messages[0].text(), "What fruit?");
    assert_eq!(
        chat.messages[0].get("images"),
        &data["messages"][0]["images"]
    );
    assert_eq!(chat.messages[0].created_at, "2026-12-01T00:00:00.000Z");
    assert_eq!(chat.settings.model, "opus");
    assert_eq!(chat.settings.reasoning, "high");
    assert_eq!(chat.settings.get("autoCompactTokens"), 100000);
    assert_eq!(json!(&chat.location), location());
    let reply = &chat.messages[1];
    assert_eq!(reply.text(), "An apple from the orchard.");
    assert_eq!(reply.blocks.len(), 2);
    assert_eq!(json!(reply.blocks)[0]["text"], "Look at the leaf.");
    assert_eq!(reply.get("executionLabel"), "Computer · Avery");
    assert_eq!(reply.get("usage")["output"], 60);
    assert_eq!(reply.get("fileChanges")["edits"][0]["path"], "fruit.txt");
    assert_eq!(reply.get("durationMs"), 1480);
    assert_eq!(json!(&reply.run_id), data["messages"][1]["runId"]);
    assert_eq!(reply.settings.as_ref().unwrap().model, "sonnet");
    assert_eq!(reply.settings.as_ref().unwrap().reasoning, "medium");
    assert_eq!(chat.messages[2].status, Status::Error);
    assert_eq!(chat.messages[2].created_at, iso(100));
    assert!(chat.messages[2].run_id.is_none());
    assert_eq!(chat.messages[2].get("error"), "Stopped");
}

#[test]
fn bound_import_rejects_any_account_replacement_unsupported_provider_or_invalid_image() {
    let source = meta("claude");
    let data = transcript();
    let mut job = Job {
        key: "a".repeat(32),
        session: "b".repeat(32),
        connection: Some(ACCOUNT.into()),
        provider: Provider::Claude,
        id: new_id(),
    };
    assert!(job.convert(data.clone(), &source, 100).is_ok());
    job.connection = Some(OTHER.into());
    assert!(job.convert(data.clone(), &source, 100).is_err());
    let mut moved = data.clone();
    moved["location"]["computerId"] = json!(new_id());
    assert!(imported_chat(moved, new_id(), &source, 100).is_err());
    assert!(imported_chat(data.clone(), new_id(), &meta("codex"), 100).is_err());
    for (pointer, value) in [
        ("/provider", json!("gemini")),
        ("/connectionId", json!(new_id())),
        ("/messages/0/images/0/hash", json!("invalid")),
        ("/messages/0/images/0/bytes", json!(0)),
        ("/messages/0/images/0/mediaType", json!("text/plain")),
        ("/messages/1/status", json!("running")),
        ("/messages/1/runId", json!("not a UUID")),
        ("/messages/1/events/0/kind", json!("private source data")),
    ] {
        let mut invalid = data.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        let error = imported_chat(invalid, new_id(), &source, 100).unwrap_err();
        assert!(!error.contains("private source data"));
    }
}

#[test]
fn codex_persistent_and_claude_haiku_preserve_distinct_settings() {
    let mut data = transcript();
    data["model"] = json!("claude-haiku-4-5");
    data["title"] = json!("  ");
    let imported = imported_chat(data.clone(), new_id(), &meta("claude"), 100)
        .unwrap()
        .chat;
    assert_eq!(imported.settings.reasoning, "");
    assert_eq!(imported.title, "Imported chat");
    data["model"] = json!("gpt-5.5");
    data["provider"] = json!("codex");
    data["persistent"] = json!(true);
    data["messages"][1]["model"] = json!("gpt-5.4");
    let imported = imported_chat(data, new_id(), &meta("codex"), 100)
        .unwrap()
        .chat;
    assert!(imported.settings.flag("persistent"));
    assert_eq!(imported.settings.model, "gpt-5.5");
    assert_eq!(imported.settings.get("autoCompactTokens"), 50000);
    assert_eq!(
        imported.messages[1].settings.as_ref().unwrap().model,
        "gpt-5.4"
    );
    assert_eq!(picker_model(Provider::Claude, "claude-fable-5"), "fable");
    assert_eq!(
        picker_model(Provider::Claude, "claude-opus-latest"),
        "claude-opus-latest"
    );
    assert_eq!(
        picker_model(Provider::Codex, "claude-opus-4-7"),
        "claude-opus-4-7"
    );
    assert_eq!(
        timestamp("2026-12-01"),
        timestamp("2026-12-01T03:00:00+03:00")
    );
    assert_eq!(timestamp("bad"), None);
}

fn sources() -> Vec<Source> {
    Source::parse(json!([
        {"id":"sourceA","provider":"codex","environmentId":PLACE,"connectionId":ACCOUNT},
        {"id":"sourceB","provider":"codex","environmentId":PLACE,"connectionId":OTHER}
    ]))
    .unwrap()
}
fn row(n: u32) -> Value {
    json!({"key":format!("{:032x}",n*2),"session":format!("{:032x}",n*2+1),
            "title":format!("Orchard {n}"),"path":"C:\\Plants","preview":"Green apples",
            "origin":"cli","location":location(),"connectionId":ACCOUNT,"updatedAt":iso(u64::from(n)*10000),"bytes":99})
}
fn deliver(catalog: &mut Catalog, source: &Source, chats: Vec<Value>) {
    let listed = Listing::parse(source.clone(), json!({"source":source.id,"chats":chats}));
    assert!(catalog.listed(source, listed, &meta("codex").fleet));
}
fn catalog() -> (Catalog, Vec<Source>) {
    let mut catalog = Catalog::default();
    assert!(catalog.begin_read());
    assert!(!catalog.begin_read());
    let sources = catalog.sources(Ok(sources()));
    assert_eq!(catalog.reading(), 2);
    (catalog, sources)
}

#[test]
fn slower_profile_transfers_selection_to_newest_copy_and_continues_after_access_error() {
    let (mut catalog, sources) = catalog();
    deliver(&mut catalog, &sources[0], vec![row(1), row(2), row(3)]);
    assert_eq!(catalog.visible(), [2, 1, 0]);
    catalog.toggle(0);
    assert_eq!(catalog.selection(), (1, 3));
    assert!(catalog.start().is_none());
    let mut longer = row(1);
    longer["bytes"] = json!(110);
    longer["key"] = json!("f".repeat(32));
    longer["connectionId"] = json!(OTHER);
    let mut older = row(2);
    older["updatedAt"] = json!(iso(5000));
    older["bytes"] = json!(200);
    deliver(&mut catalog, &sources[1], vec![longer, older]);
    assert_eq!(catalog.row(1).unwrap().chat.bytes, Some(99));
    assert!(!catalog.loading());
    let first = catalog.start().unwrap();
    assert_eq!(first.key, "f".repeat(32));
    assert_eq!(first.connection.as_deref(), Some(OTHER));
    assert_eq!(
        first.args(),
        json!({"key":first.key,"conversationId":first.id,"connectionId":OTHER})
    );
    assert!(catalog.busy());
    assert!(catalog.finished(&first, Err("disk full".into())).is_none());
    assert_eq!(catalog.selected(), 1);
    assert!(
        catalog
            .failures()
            .any(|failure| failure.contains("disk full"))
    );
    let retry = catalog.start().unwrap();
    assert_ne!(retry.id, first.id);
    assert!(catalog.finished(&first, Ok(0)).is_none());
    assert!(catalog.busy());
    assert!(catalog.finished(&retry, Ok(1)).is_none());
    assert_eq!(
        catalog.conversation(catalog.row(0).unwrap()),
        Some(retry.id.as_str())
    );
    assert_eq!(catalog.selection(), (0, 2));
    assert_eq!(
        catalog.progress().summary(),
        "Imported 1 chat into History. Some images or records could not be read."
    );
}

#[test]
fn filter_search_multiselect_and_stop_respect_hidden_selections_and_completed_jobs() {
    let (mut catalog, sources) = catalog();
    let mut studio = row(4);
    studio["origin"] = json!("studio");
    studio["connectionId"] = json!(OTHER);
    let mut already = row(3);
    already["conversationId"] = json!(new_id());
    let mut unavailable = row(2);
    unavailable["location"] = Value::Null;
    unavailable["unavailable"] = json!("Folder missing");
    deliver(
        &mut catalog,
        &sources[0],
        vec![row(1), unavailable, already, studio, row(5)],
    );
    assert!(catalog.listed(&sources[1], Err("Unavailable".into()), &meta("codex").fleet));
    assert_eq!(catalog.failures().count(), 1);
    assert_eq!(catalog.selection(), (0, 2));
    assert_eq!(catalog.visible().len(), 4);
    catalog.search("GREEN  1\nplAnts".into());
    assert_eq!(catalog.visible(), [0]);
    catalog.choose_visible();
    catalog.search(String::new());
    catalog.toggle_studio();
    assert_eq!(catalog.filters(&meta("codex").fleet).len(), 3);
    catalog.filter(OTHER);
    assert_eq!(catalog.visible(), [3]);
    catalog.choose_visible();
    assert_eq!(catalog.selected(), 2);
    catalog.filter("all");
    catalog.choose_visible();
    assert_eq!(catalog.selection(), (3, 3));
    catalog.toggle_studio();
    assert_eq!(catalog.selection(), (2, 2));
    let first = catalog.start().unwrap();
    assert_eq!(first.key, row(5)["key"]);
    assert!(!catalog.begin_read());
    catalog.choose_visible();
    assert_eq!(catalog.selected(), 3);
    let second = catalog.finished(&first, Ok(0)).unwrap();
    assert_eq!(second.key, row(4)["key"]);
    catalog.stop_after_current();
    assert!(catalog.finished(&second, Ok(0)).is_none());
    assert!(catalog.imported(catalog.row(3).unwrap()));
    assert_eq!(catalog.visible(), [4, 3, 2, 1, 0]);
    assert_eq!(catalog.selection(), (1, 1));
    assert_eq!(catalog.progress().done, 2);
    assert_eq!(catalog.progress().total, 3);
    assert_eq!(catalog.selected(), 1);
    catalog.choose_visible();
    assert_eq!(catalog.selection(), (0, 1));
}

#[test]
fn malformed_or_unsolicited_sources_do_not_pollute_an_import_batch() {
    let (mut catalog, sources) = catalog();
    let mut wrong = sources[0].clone();
    wrong.provider = Provider::Claude;
    assert!(!catalog.listed(&wrong, Err("unsolicited".into()), &Fleet::default()));
    assert_eq!(catalog.reading(), 2);
    let source = sources[0].clone();
    let mut malformed = row(1);
    malformed["key"] = json!("bad");
    assert!(
        Listing::parse(
            source.clone(),
            json!({"source":source.id,"chats":[malformed]})
        )
        .is_err()
    );
    assert!(Listing::parse(source.clone(), json!({"source":"different","chats":[]})).is_err());
    assert!(Source::parse(json!([{"id":"a","provider":"gemini","environmentId":PLACE}])).is_err());
    let source = json!({"id":"a","provider":"claude","environmentId":PLACE});
    assert!(Source::parse(json!([source, source])).is_err());
    assert_eq!(Origin::Desktop.label(Provider::Claude), "Claude app");
    assert_eq!(Origin::Exec.label(Provider::Codex), "codex exec");
}

#[test]
fn large_catalog_keeps_last_result_and_all_selected_chats_across_search_changes() {
    let (mut catalog, sources) = catalog();
    deliver(&mut catalog, &sources[1], (1..=10_001).map(row).collect());
    deliver(&mut catalog, &sources[0], vec![]);
    catalog.choose_visible();
    assert_eq!(catalog.selected(), 10_001);
    catalog.search("10001".into());
    assert_eq!(catalog.selection(), (1, 1));
    let first = catalog.start().unwrap();
    assert_eq!(first.key, row(10_001)["key"]);
    assert_eq!(catalog.progress().total, 10_001);
    catalog.search("missing".into());
    catalog.finished(&first, Ok(0));
    assert_eq!(catalog.selection(), (0, 0));
    assert_eq!(catalog.selected(), 10_000);
}
