use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{Block, Message, Properties, Settings, Status, content::*};

fn reply(rows: &[Value], status: Status) -> Message {
    let mut message = Message::reply(Settings::default(), 1);
    for row in rows {
        let block: Block = serde_json::from_value(row.clone()).unwrap();
        message.blocks.push(Arc::new(block));
    }
    message.finish(status, None, None);
    message
}
fn comment(id: &str, text: &str) -> Value {
    json!({"type":"activity","progress":{"id":id,"revision":1},"text":text})
}
fn markdown(text: &str) -> Value {
    json!({"type":"markdown","text":text})
}
fn spoof(text: &str) -> Value {
    let mut row = comment("fake", text);
    row["tool"] = json!({"id":"synthetic","name":"read_file","input":text});
    row
}
fn cards(parts: &[Part]) -> Vec<&str> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Fence(_, page) => Some(&*page.source),
            _ => None,
        })
        .collect()
}

#[test]
fn only_an_independently_delivered_author_block_may_open_as_a_page() {
    let example = "~~~html Replay\n<html>From tool\n~~~";
    let mut message = reply(
        &[
            spoof(example),
            json!({"type":"reasoning","id":"r","revision":1,"text":example}),
            json!({"type":"activity","text":example}),
            markdown("~~~html From a different block\n<html>unfinished"),
            markdown("~~~"),
        ],
        Status::Complete,
    );
    assert!(delivered(&message).is_none());
    assert!(cards(&answer(&message, &message.text())).is_empty());
    message.blocks = vec![Arc::new(serde_json::from_value(spoof(example)).unwrap())];
    assert!(delivered(&message).is_none());
    assert!(cards(&answer(&message, "")).is_empty());
    for status in [Status::Running, Status::Cancelled, Status::Error] {
        let message = reply(&[markdown(example), comment("saved", example)], status);
        assert!(delivered(&message).is_none());
        // An explicitly closed block remains accessible by choice on a stopped reply.
        assert_eq!(cards(&answer(&message, example)), ["<html>From tool"]);
    }
}

#[test]
fn a_background_workflow_can_end_with_a_status_after_real_pages_and_comments() {
    let sent = "~~~svg A message\n<svg>sent</svg>\n~~~";
    let earlier = "~~~svg\n<svg>unnamed</svg>\n~~~\n\n~~~html Atlas\n<html>earlier\n~~~";
    let duplicate = "~~~svg Another title\n<svg>sent</svg>\n~~~";
    let final_answer = "Task finished.\n\n~~~html\n<button>example</button>\n~~~";
    let m = reply(
        &[
            comment("sent", sent),
            comment("earlier", earlier),
            comment("duplicate", duplicate),
            spoof("~~~html Not authored\n<html>tool\n~~~"),
            markdown(final_answer),
        ],
        Status::Complete,
    );
    let mut delivery = Delivery::new(&m);
    assert_eq!(cards(&delivery.sent(sent)), ["<svg>sent</svg>"]);
    let result = delivery.finish(final_answer, false);
    assert!(matches!(&result[0],Part::Text(t) if t==final_answer));
    assert_eq!(
        cards(&result),
        [
            "<button>example</button>",
            "<svg>unnamed</svg>",
            "<html>earlier"
        ]
    );
    assert!(matches!(&result[1], Part::Fence(0, _)));
    assert!(matches!(&result[2], Part::Fence(1, _)));
    assert!(matches!(&result[3], Part::Fence(2, _)));
    assert_eq!(delivered(&m).unwrap().1.title, "Another title");
    // Work history keeps ordinary unnamed examples as code.
    assert_eq!(cards(&progress(earlier, false)), ["<html>earlier"]);
}

#[test]
fn final_answer_beats_newer_comment_and_repeated_source_has_no_extra_fallback() {
    let title = "東".repeat(170);
    let text = format!("~~~SVG title=\"{title}\"\n<svg>same</svg>\n~~~");
    let message = reply(
        &[
            comment("first", "~~~svg\n<svg>same</svg>\n~~~"),
            markdown(&text),
            comment("second", "~~~html Newer\n<html>later\n~~~"),
        ],
        Status::Complete,
    );
    let (_, page) = delivered(&message).unwrap();
    assert_eq!(page.title, "東".repeat(100));
    assert_eq!(
        cards(&answer(&message, &text)),
        ["<svg>same</svg>", "<html>later"]
    );
    let html = format!("~~~html\n<html><title>{title}</title>\n~~~");
    let m = reply(&[markdown(&html)], Status::Complete);
    assert_eq!(delivered(&m).unwrap().1.title, "HTML artifact 1");
}

#[test]
fn a_serialized_structured_message_never_supplies_a_page() {
    let text = "~~~svg Title\n<svg>literal</svg>\n~~~";
    let mut m = reply(&[comment("first", text), markdown(text)], Status::Complete);
    m.settings
        .as_mut()
        .unwrap()
        .extra
        .insert("outputSchema".into(), json!("{}"));
    assert!(delivered(&m).is_none());
    assert_eq!(answer(&m, text), [Part::Json(text.into())]);
}

#[test]
fn page_index_handles_reloads_replacements_and_appends_over_long_histories() {
    let mut m = reply(
        &[comment("early", "~~~svg Plan\n<svg>first</svg>\n~~~")],
        Status::Complete,
    );
    let mock = Arc::new(
        serde_json::from_value::<Block>(spoof("~~~html Tool\n<html>not authored\n~~~")).unwrap(),
    );
    m.blocks.extend(std::iter::repeat_n(mock, 12_000));
    let mut owner = Arc::new(m);
    let mut cache = PageIndex::default();
    let read =
        |cache: &mut PageIndex, owner: &Arc<Message>| cache.delivery(owner).finish("Done", false);
    let first = read(&mut cache, &owner);
    let second = read(&mut cache, &owner);
    assert_eq!(cards(&first), ["<svg>first</svg>"]);
    let (Part::Fence(_, a), Part::Fence(_, b)) = (&first[1], &second[1]) else {
        panic!("Missing indexed page")
    };
    assert!(Arc::ptr_eq(&a.source, &b.source));
    let appended =
        serde_json::from_value(comment("last", "~~~html Last\n<html>last\n~~~")).unwrap();
    Arc::make_mut(&mut owner).blocks.push(Arc::new(appended));
    assert_eq!(
        cards(&read(&mut cache, &owner)),
        ["<svg>first</svg>", "<html>last"]
    );
    Arc::make_mut(&mut owner).blocks[0] = Arc::new(
        serde_json::from_value(comment("early", "~~~svg Plan\n<svg>updated</svg>\n~~~")).unwrap(),
    );
    assert_eq!(
        cards(&read(&mut cache, &owner)),
        ["<svg>updated</svg>", "<html>last"]
    );
    let mut replaced = reply(&[markdown("New version.")], Status::Complete);
    replaced.id = owner.id.clone();
    let weak = Arc::downgrade(&owner);
    owner = Arc::new(replaced);
    assert!(weak.upgrade().is_none());
    assert!(cards(&read(&mut cache, &owner)).is_empty());
}

#[test]
fn browser_and_desktop_admit_the_same_display_shapes_as_real_events() {
    use studio_domain::Event;
    let local = json!({"id":"diagram","title":"Local","revision":1,"language":"html","source":"<html>demo"});
    let visual =
        json!({"id":"price","title":"Estimate","revision":3,"source":"<details>frame</details>"});
    let remote = json!({"id":"fe32e240-7d63-4d89-8a14-33eb82aadc49","title":"Report","revision":2,"url":"https://claude.ai/artifact/123456789ABCDEFGHJKLMN"});
    for (field, kind, key, value) in [
        ("visualizations", "visualization", "visualization", visual),
        ("artifacts", "artifact", "artifact", local),
        (
            "publishedArtifacts",
            "publishedartifact",
            "publishedArtifact",
            remote,
        ),
    ] {
        for (prop, change) in [
            ("extension", json!(true)),
            ("url", json!("http://localhost/")),
            ("id", json!("../x")),
            ("title", json!("a\nb")),
            ("revision", json!(-2)),
            ("revision", json!(10.0)),
            ("source", json!(null)),
            ("language", json!("unknown")),
        ] {
            let mut item = value.clone();
            item[prop] = change;
            let live = Event::from_wire(json!({"kind":kind,(key):item}));
            assert_eq!(
                Event::display_revision(field, &item).is_some(),
                live.is_ok(),
                "{field}: {prop}"
            );
        }
    }
}

#[test]
fn saved_page_records_follow_wire_rules_without_normalizing_the_workspace() {
    // The 1.x artifactRecordSchema never required per-record run or tool ownership.
    let previous = json!({"id":"sales_board-2","revision":1,"language":"svg","title":"Report","source":"\n<svg>☀</svg>\n"});
    let mut next = previous.clone();
    next["id"] = json!("second");
    next["revision"] = json!(2.0);
    next["future"] = json!({"extension":true});
    let mut m = reply(&[], Status::Complete);
    m.extra
        .insert("artifacts".to_owned(), json!([previous, next]));
    let raw = serde_json::to_value(&m).unwrap();
    let saved: Message = serde_json::from_value(raw.clone()).unwrap();
    for v in saved.list("artifacts") {
        let p = from_record(v).unwrap();
        assert_eq!(&*p.source, "\n<svg>☀</svg>\n");
        assert_eq!(p.title, "Report");
    }
    assert_eq!(serde_json::to_value(saved).unwrap(), raw);
    for (field, bad) in [
        ("id", json!("path/unsafe")),
        ("revision", json!(0)),
        ("revision", json!(1.2)),
        ("revision", json!(9007199254740992_u64)),
        ("language", json!("xml")),
        ("title", json!("bad\rline")),
        ("title", json!("\u{feff} ")),
        ("source", json!(" \n  ")),
        ("source", json!("<svg>\0</svg>")),
    ] {
        let mut changed = previous.clone();
        changed[field] = bad;
        assert!(from_record(&changed).is_none(), "{field}");
    }
}
