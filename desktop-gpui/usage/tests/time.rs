pub mod common;
use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::{Message, Settings, Status};
use studio_usage::*;

#[test]
fn time_labels_and_thresholds_match_v1() {
    let kinds = TimeKind::ALL.map(|k| json!([k, k.name(), k.hint(), k.family()]));
    let families = TimeFamily::ALL.map(|f| json!([f, f.name()]));
    let mut cases = vec![(json!({"kind":"timeKinds"}), json!([kinds, families]))];
    for ms in [
        0,
        1,
        49,
        50,
        145,
        192,
        499,
        500,
        940,
        998,
        999,
        1000,
        1111,
        22_500,
        59_499,
        59_949,
        59_950,
        60_000,
        60_555,
        3_599_990,
        3_600_000,
        4_217_111,
        10_000_000,
        86_400_000,
        5_400_009_442_100,
    ] {
        for most in [1, 3, 6, 9, 16] {
            cases.push((
                json!({"kind":"timeLabel","ms":ms,"most":most}),
                json!([
                    format_reply_time(ms),
                    time_mark(ms),
                    time_ticks(ms, most),
                    time_share(ms as f64 / 100000.)
                ]),
            ));
        }
    }
    common::compare(cases)
}

fn compare(messages: &[Arc<Message>], rows: usize) -> (Value, Value) {
    let title = "Build | check\nrelease";
    let scope = "Conversation";
    let folder = "/source";
    let actual = time_report(messages, Some(folder));
    let bytes = serde_json::to_vec(&actual).unwrap();
    let restored: TimeReport = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(restored.ms, actual.ms);
    let agents = actual.agents.iter().map(agent_outcome).collect::<Vec<_>>();
    let counts = actual.ran.iter().map(timed_call_count).collect::<Vec<_>>();
    let md = time_report_markdown(&actual, title, scope, Some(rows));
    (
        json!({"kind":"time","messages":messages,"title":title,"scope":scope,"folder":folder,"rows":rows}),
        json!([
            actual,
            actual.has_details(),
            measurements_text(&actual.measurements),
            requests_text(&actual),
            makeup_text(&actual.families),
            agents,
            counts,
            md
        ]),
    )
}
fn tool(value: Value) -> Value {
    json!({"type":"activity","text":"Tool","tool":value})
}
fn usage() -> Arc<Message> {
    let mut message = Message::reply(Settings::default(), 0);
    message.finish(Status::Complete, None, Some(45_000));
    message.extra.insert("timeSpent".into(),json!({
        "version":1,"revision":2,"runId":message.run_id,
        "requests":10123,"retries":20,
        "spent":{"thinking":13100,"waiting":2900,"commands":4000,"held":5000,"turn":1100,"slot":1900,"startup":100,"compaction":900,"writing":10000,"future":2000},
        "timeline":{"kinds":["thinking","waiting","commands","held","turn","slot","startup","compaction","writing","future"],"runs":[6,100,1,2900,0,6000,2,4000,3,5000,4,1100,5,1900,0,7100,7,900,8,10000,9,2000]},
        "steps":[{"at":1200,"title":"Read | files"},{"at":8000,"title":"Test"},{"at":15000},{"at":23500,"title":"Read | files"},{"at":31000,"title":"Finish"},{"at":57000,"title":"Later"}],
        "notes":[{"at":3000,"id":"one"},{"at":9000,"id":"two"},{"at":34000,"id":"unknown"}]
    }));
    message.blocks=serde_json::from_value(json!([
        {"type":"activity","progress":{"id":"one","revision":1},"text":"\r\n  # **Read** `files`\nMore"},
        {"type":"activity","progress":{"id":"two","revision":1},"text":"3) __Review__ results "},
        tool(json!({"name":"Release the computer","facts":[{"label":"Measurement","value":"Clean"}],"elapsedMs":50})),
        tool(json!({"name":"Release the computer","facts":[{"label":"Measurement","value":"Ran beside other heavy work"},{"label":"Ran beside","value":"A | b\nnew heavy work"}]})),
        tool(json!({"name":"Wait for the computer","elapsedMs":4000,"writeMs":1700,"parentId":"one"})),
        tool(json!({"name":"AskUserQuestion","command":"time","elapsedMs":9000})),
        tool(json!({"name":"EnterPlanMode","elapsedMs":5000,"writeMs":1200})),
        tool(json!({"name":"Bash","elapsedMs":5000,"writeMs":1400,"startMs":1000,"command":"cargo test | tee out","parentId":"one"})),
        tool(json!({"name":"Bash","elapsedMs":1600,"writeMs":300,"startMs":3000,"command":"cargo test | tee out","parentId":"one","status":"error"})),
        tool(json!({"name":"Bash","elapsedMs":3900,"command":"cargo fmt","parentId":"one","startMs":5500,"status":"blocked"})),
        tool(json!({"name":"Bash","command":"echo ``hello` | file","elapsedMs":3000,"parentId":"two","status":"blocked"})),
        tool(json!({"name":"Run command","command":"ls","elapsedMs":1700,"parentId":"one","status":"complete"})),
        tool(json!({"name":"Read","path":"/source/x.md","elapsedMs":3000,"writeMs":9000})),
        tool(json!({"name":"Edit","path":"/source/y.py","elapsedMs":2000})),
        tool(json!({"name":"Bash","elapsedMs":1800,"command":"echo 12\nnpm test","detail":"Review   result"})),
        tool(json!({"name":"Hook","category":"hook","elapsedMs":7000})),
        tool(json!({"name":"Bash","command":"cargo build","elapsedMs":9999,"status":"running"})),
        tool(json!({"name":"Bash","command":"npm run start","elapsedMs":4999,"background":true})),
        tool(json!({"name":"Sub-agents","category":"agent","agents":[
          {"id":"one","name":"Find | code","elapsedMs":11000,"startMs":1000,"task":"Read","status":"complete"},
          {"id":"secondary","parentId":"one","elapsedMs":2000,"status":"error"},
          {"id":"two","name":"Small","elapsedMs":2000,"startMs":12000,"status":"cancelled"},
          {"id":"three","name":"No clock","status":"running","background":true},
          {"id":"four","elapsedMs":7000,"status":"blocked"},
          {"id":"five","status":"error"},
          {"id":"six","status":"running"},
          {"id":"unknown"}
        ]}))
    ])).unwrap();
    Arc::new(message)
}

#[test]
fn compare_agent_overlap_calls_notes_plans_reservation_waits_and_copy() {
    let message = usage();
    let one = time_report(std::slice::from_ref(&message), None);
    // 2.4..6 and 3.3..4.6 and 5.5..9.4 overlap. The unclocked 1.7s is counted separately.
    assert_eq!(
        one.agents[0]
            .makeup
            .iter()
            .find(|m| m.family == TimeFamily::Work)
            .unwrap()
            .ms,
        8700
    );
    assert_eq!(one.agents[0].calls, 4);
    assert_eq!(one.steps[0].stretches, 2);
    assert_eq!(one.measurements.len(), 2);
    assert!(one.timeline.is_some());
    let question = Arc::new(Message::user(
        "\n## **Read** __and__ fix | output\nSecond line".into(),
        0,
    ));
    let messages = vec![question.clone(), message.clone(), question, message];
    let mut cases = Vec::new();
    for rows in [0, 1, 3, 20, 100] {
        cases.push(compare(&messages[..2], rows));
        cases.push(compare(&messages, rows));
    }
    common::compare(cases);
}
#[test]
fn compare_legacy_clocks_unknown_kinds_and_partial_ledgers() {
    let mut cases = Vec::new();
    let mut messages = Vec::new();
    for (duration, spent) in [
        (None, Value::Null),
        (Some(780), json!({})),
        (Some(9000), Value::Null),
        (Some(31000), json!({"spent":{"commands":40000,"user":1000}})),
        (Some(10500), json!({"spent":{"waiting":10000}})),
        (
            None,
            json!({"spent":{"resting":700,"other":200,"novel":5000},"requests":4}),
        ),
        (
            Some(2500),
            json!({"requests":1,"retries":2,"spent":{"agents":1500},"timeline":{"kinds":["agents"],"runs":[0,1500,1,0,3,200,0]}}),
        ),
        (
            Some(5000),
            json!({"spent":{"other":900,"background":4100},"steps":[{"at":0,"title":"Check"}]}),
        ),
        (
            Some(12000),
            json!({"spent":{"waiting":5000,"written":3000,"commands":4000},"notes":[{"id":"x","at":0}],"timeline":{"kinds":["unknown","commands"],"runs":[0,6000,1,9000]}}),
        ),
    ] {
        let mut msg = Message::reply(Settings::default(), 0);
        msg.finish(Status::Complete, None, duration);
        if !spent.is_null() {
            msg.extra.insert("timeSpent".into(), spent);
        }
        messages.push(Arc::new(msg));
        cases.push(compare(&messages[messages.len() - 1..], 20));
        cases.push(compare(&messages, 20));
    }
    messages.push(Arc::new(Message::reply(Settings::default(), 0)));
    cases.push(compare(&messages, 20));
    common::compare(cases)
}
