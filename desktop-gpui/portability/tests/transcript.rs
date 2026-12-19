use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use studio_portability::{Role, Status, parse, parse_text};

#[test]
fn text_partitions_messages_and_retains_partial_work_without_activating_it() {
    let source = json!({
        "conversations": [
            {"title":"A","messages":[
                {"role":"assistant","status":"running","modelName":"Local","durationMs":1223,
                 "blocks":[{"type":"markdown","text":"First"},{"type":"activity","text":"secret body","data":{"execute":true}},
                  {"type":"reasoning","text":"secret note"},{"type":"markdown","text":"Last"}],
                 "artifacts":[{"source":"<script>doSomething()</script>"}]},
                {"role":"user","blocks":[]},
                {"role":"user","blocks":[{"type":"markdown","text":"Open [bad](file:///test)"}]},
                {"role":"assistant","status":"cancelled","blocks":[{"type":"markdown","text":"Part"}]}
            ],"rewind":{"removed":[{"role":"user","blocks":[{"type":"markdown","text":"Hidden"}]}]}},
            {"title":"B","messages":[{"role":"assistant","status":"error","error":"Offline"}]},
            {"title":"Empty","messages":[]}
        ],
        "auth":{"private":"ignored"},"workflows":[{"enabled":true}]
    }).to_string();
    let docs = parse(source.as_bytes()).unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0].title, "A");
    assert_eq!(docs[0].messages.len(), 4);
    let first = &docs[0].messages[0];
    assert_eq!(first.role, Role::Assistant);
    assert_eq!(first.status, Status::Running);
    assert_eq!(first.duration_ms, Some(1223.));
    assert_eq!(first.model.as_deref(), Some("Local"));
    assert_eq!(first.text, "First\n\nLast");
    assert_eq!(
        (first.markdown, first.activities, first.reasoning),
        (2, 1, 1)
    );
    assert_eq!(docs[0].messages[2].text, "Open [bad](file:///test)");
    assert_eq!(docs[0].messages[3].status, Status::Cancelled);
    assert_eq!(docs[0].removed[0].text, "Hidden");
    assert_eq!(docs[1].messages[0].error.as_deref(), Some("Offline"));
}

#[test]
fn references_invalid_data_and_rich_images_stay_inert() {
    let png = b"\x89PNG\r\n\x1a\n\x00\x01";
    let source = json!({"messages":[{"role":"user","images":[
        {"mediaType":"image/png","name":"A","data":STANDARD.encode(png)},
        {"name":"B","hash":"abcd","path":"outside the file"},
        {"mediaType":"image/png","name":"C","data":STANDARD.encode(b"<svg><script>bad()</script></svg>")},
        {"mediaType":"image/png","data":"%%"},
        {"mediaType":"image/jpeg","data":STANDARD.encode(png)}
    ]}]}).to_string();
    let docs = parse(source.as_bytes()).unwrap();
    assert_eq!(docs[0].title, "Transcript");
    let pictures = &docs[0].messages[0].pictures;
    assert_eq!(pictures.len(), 5);
    assert_eq!(pictures[0].bytes.as_deref(), Some(&png[..]));
    assert_eq!(pictures[1].name, "B");
    assert!(pictures[1..].iter().all(|p| p.bytes.is_none()));
    assert!(
        parse_text(source.as_bytes()).unwrap()[0].messages[0]
            .pictures
            .is_empty()
    );
}

#[test]
fn rejects_unreadable_input_without_quoting_private_values() {
    for text in [
        "{}",
        "null",
        r#"{"messages":[{"role":"tool"}]}"#,
        r#"{"messages":"private"}"#,
    ] {
        let err = parse(text.as_bytes()).err().unwrap();
        assert!(!err.contains("private"));
    }
}

#[test]
fn no_transcript_length_or_message_count_bound() {
    let count = 20_001;
    let source=json!({"messages":vec![json!({"role":"assistant","blocks":[{"type":"markdown","text":"complete"}]});count]}).to_string();
    let docs = parse(source.as_bytes()).unwrap();
    assert_eq!(docs[0].messages.len(), count);
    assert_eq!(docs[0].messages.last().unwrap().text, "complete");
}
