use super::{
    wire::{Frame, ReportEndpoint},
    *,
};
use crate::time_report_markdown;
use serde_json::json;
use studio_domain::{Provider, Settings, Status};

#[test]
fn projection_keeps_costs_without_prompt_text_credentials_or_tool_output() {
    let mut settings = Settings {
        provider: Provider::Claude,
        model: "claude-opus-5-5".into(),
        instructions: "excluded".into(),
        ..Default::default()
    };
    settings.extra.insert("fastMode".into(), json!(true));
    settings.extra.insert("unrelated".into(), json!("excluded"));
    let mut message = Message::reply(settings.clone(), 1_610_000_000_000);
    message.finish(Status::Complete, None, Some(123000));
    message.extra.insert("usage".into(),json!({"scope":"reply","input":20,"output":10,"model":"claude-opus-5-5","costUsd":0.9,"future":"excluded"}));
    message.extra.insert("timeSpent".into(),json!({"spent":{"thinking":22000,"commands":101000},"timeline":{"kinds":["commands","thinking"],"runs":[1,22000,0,101000]},"notes":[{"at":102,"id":"progress"}]}));
    message.extra.insert("accountUsage".into(),json!({"before":{"checkedAt":1610000000,"windows":[],"future":"excluded"},"after":{"checkedAt":1610000123,"windows":[]},"profile":"excluded"}));
    message.blocks=serde_json::from_value(json!([
        {"type":"activity","text":"Display\nexcluded","progress":{"id":"progress","revision":1}},
        {"type":"markdown","text":"excluded"},
        {"type":"reasoning","id":"reasoning","revision":2,"text":"excluded"},
        {"type":"activity","text":"excluded","tool":{"name":"Bash","command":"cargo test","elapsedMs":5000,"facts":[{"label":"Output","value":"excluded"}],"output":"excluded","input":"excluded","agents":[{"name":"Worker","extra":"excluded"}]}}
    ])).unwrap();
    let mut chat = Chat::new(settings, None, 0);
    let user = Message::user("Question\nexcluded".into(), 0);
    chat.messages = vec![Arc::new(user), Arc::new(message)];
    let mut endpoint = ReportEndpoint::default();
    let fleet = Fleet::default();
    let live = vec![UsageSnapshot {
        detail: "excluded".into(),
        context: Some(json!("excluded")),
        ..Default::default()
    }];
    let mut frames = vec![Frame::Chat {
        id: chat.id.clone(),
        settings: project::settings(&chat.settings),
    }];
    frames.extend(project::message(&chat.messages[1], 0, false));
    frames.push(Frame::EndChat(1));
    frames.push(Frame::Order(vec![chat.id.clone()]));
    frames.push(Frame::Sync {
        id: 1,
        fleet: Arc::new(project::fleet(&fleet)),
        live: project::readings(live),
        now_ms: 1_610_001_000_000,
    });
    let json = serde_json::to_string(&frames).unwrap();
    for text in ["excluded", "cargo test", "Display", "Question"] {
        assert!(!json.contains(text));
    }
    endpoint.exchange(&json).unwrap();
    let records = crate::chat_replies(&chat);
    let direct = crate::CostFacts::read(&records, &fleet, &[], 1_610_001_000_000);
    let expected = direct.report(
        &CostChoices::default(),
        &fleet,
        &HashMap::new(),
        1_610_001_000_000,
        700,
    );
    let request = [Frame::Cost {
        id: 2,
        choices: CostChoices::default(),
        colors: HashMap::new(),
        plot_width: 700,
    }];
    let response = endpoint
        .exchange(&serde_json::to_string(&request).unwrap())
        .unwrap();
    let (ReportEvent::Cost { report, .. }, false) =
        serde_json::from_str::<(ReportEvent, bool)>(&response).unwrap()
    else {
        panic!()
    };
    assert_eq!(report.total, expected.total);
    let reply = &chat.messages[1].id;
    let request = [Frame::Inspect {
        id: 7,
        chat_id: chat.id.clone(),
        reply_id: reply.clone(),
    }];
    let data = endpoint
        .exchange(&serde_json::to_string(&request).unwrap())
        .unwrap();
    let (
        ReportEvent::Receipt {
            receipt: actual,
            id: 7,
        },
        false,
    ) = serde_json::from_str::<(ReportEvent, bool)>(&data).unwrap()
    else {
        panic!()
    };
    let ReportEvent::Receipt {
        receipt: expected, ..
    } = receipt(7, &chat, reply, None)
    else {
        panic!()
    };
    assert_eq!(expected, actual);
    assert_eq!(actual.tokens.input, Some(20));
    assert_eq!(actual.cost_usd, Some(0.9));
    assert_eq!(actual.time.elapsed, 123000);
    assert_eq!(actual.time.parts.len(), 2);
    assert!(actual.time.detailed);

    let mut detail = chat.messages[1].clone();
    let ledger = Arc::make_mut(&mut detail)
        .extra
        .get_mut("timeSpent")
        .unwrap();
    ledger["requests"] = json!(12);
    ledger["retries"] = json!(1);
    let mut selected = vec![Frame::Time(None)];
    selected.extend(project::message(&detail, 0, true));
    selected.push(Frame::Inspect {
        id: 12,
        chat_id: chat.id.clone(),
        reply_id: reply.clone(),
    });
    let wire = serde_json::to_string(&selected).unwrap();
    assert!(!wire.contains("excluded"));
    let data = endpoint.exchange(&wire).unwrap();
    assert!(!data.contains("cargo test"));
    let (
        ReportEvent::Receipt {
            id: 12,
            receipt: detailed,
        },
        false,
    ) = serde_json::from_str::<(ReportEvent, bool)>(&data).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        detailed.time.requests.as_deref(),
        Some("12 model requests, 1 retried")
    );
    assert_eq!(detailed.time.parts, actual.time.parts);
    selected.pop();
    selected.push(Frame::Inspect {
        id: 13,
        chat_id: chat.id.clone(),
        reply_id: "another".into(),
    });
    assert!(
        endpoint
            .exchange(&serde_json::to_string(&selected).unwrap())
            .is_err()
    );
    assert!(matches!(
        receipt(8, &chat, "absent", None),
        ReportEvent::Error { id: 8, .. }
    ));
    let mut frames = vec![Frame::Time(None)];
    for (index, message) in chat.messages.iter().enumerate() {
        frames.extend(project::message(message, index, true));
    }
    frames.push(Frame::ReadTime(3));
    let json = serde_json::to_string(&frames).unwrap();
    assert!(!json.contains("excluded"));
    let response = endpoint.exchange(&json).unwrap();
    let (ReportEvent::Time { report, .. }, false) =
        serde_json::from_str::<(ReportEvent, bool)>(&response).unwrap()
    else {
        panic!()
    };
    let expected = time_report(&chat.messages, None);
    assert_eq!(report.list[0].label, "Question");
    assert_eq!(
        time_report_markdown(&report, "a", "b", None),
        time_report_markdown(&expected, "a", "b", None)
    );
}
#[test]
fn split_large_reports_reassembles_every_row_in_order() {
    let mut changes = LimitChanges::default();
    for n in 0..20_000 {
        changes.runs.push((format!("run-{n}"), None));
        if n % 7 == 0 {
            changes.chats.push((format!("chat-{n}"), None));
        }
    }
    let mut event = ReportEvent::Limits {
        id: 991,
        changes: changes.clone(),
    };
    let mut parts = Vec::new();
    while let Some(next) = event.split() {
        parts.push(next);
    }
    assert!(parts.len() > 100);
    while let Some(part) = parts.pop() {
        event.join(part).unwrap();
    }
    let ReportEvent::Limits { changes: read, .. } = event else {
        panic!()
    };
    assert_eq!(read, changes);
}
#[test]
fn reject_malformed_wire_data_without_reflecting_the_payload() {
    let mut core = ReportEndpoint::default();
    let invalid = core.exchange("[\"excluded\"]").unwrap_err();
    assert!(!invalid.contains("excluded"));
    assert!(core.exchange("[\"Next\"]").is_err());
    assert!(core.exchange("[{\"EndChat\":1}]").is_err());
    assert_eq!(core.exchange("[\"Clear\"]").unwrap(), "[null,false]");
}
