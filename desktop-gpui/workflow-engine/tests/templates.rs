#![cfg(not(target_family = "wasm"))]
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    process::{Command, Stdio},
};
use studio_domain::decode;
use studio_workflow::*;

mod conditions;

#[test]
fn browser_and_desktop_template_semantics() {
    let output = Command::new("node")
        .args(["--experimental-strip-types", "tests/conditions.mjs"])
        .output()
        .unwrap();
    assert!(output.status.success());
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || conditions::verify(std::str::from_utf8(&output.stdout).unwrap()))
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn schedule_calendar_matches_existing_implementation() {
    let times = [
        "2026-12-03T11:00:00Z",
        "2026-12-05T01:00:00Z",
        "2026-11-01T06:30:00Z",
        "2026-03-08T07:00:00Z",
        "2026-11-21T11:55:13Z",
    ]
    .map(|s| parse_time(s).unwrap());
    let inputs:Vec<Schedule>=json!([
        {"id":"a","every":"weeks","interval":2,"days":[4,2,6],"at":"08:05","timezone":"America/Sao_Paulo"},
        {"id":"b","every":"days","at":"01:15","timezone":"America/New_York"},
        {"id":"c","every":"hours","interval":3},
        {"id":"d","every":"days","interval":30,"at":"11:00","timezone":"Etc/UTC"},
        {"id":"e","every":"minutes","since":"2026-12-04T22:47:59.000Z"},
        {"id":"f","every":"weeks","days":[]},
        {"id":"g","every":"weeks","days":[0,6],"timezone":"Bad/Zone"}
    ]).as_array().unwrap().iter().map(|v|decode(v.clone()).unwrap()).collect();
    let mut child = Command::new("node")
        .args(["--experimental-strip-types", "tests/clock.mjs"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(
        child.stdin.take().unwrap(),
        &json!({"times":times,"inputs":inputs}),
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    for (i, s) in inputs.iter().enumerate() {
        assert_eq!(schedule_label(s), result["rows"][i]["label"]);
        assert_eq!(
            json!(times.map(|t| latest_slot(s, t))),
            result["rows"][i]["latest"],
            "latest {i}"
        );
        assert_eq!(
            json!(times.map(|t| next_slot(s, t))),
            result["rows"][i]["next"],
            "next {i}"
        );
    }
    assert_eq!(slot_run_id("a", "b", times[0]), result["id"]);
    assert_eq!(until_time("2026-12-03T11:00:00Z", 0), Some(times[0]));
    assert!(until_time("9:15", times[0]).is_some_and(|at| at > times[0] && clock(at) == "09:15"));
    assert!(until_time("24:00", times[0]).is_none());
}

#[test]
fn templates_use_current_loop_scope_raw_json_and_a_single_substitution() {
    let controller = Activation {
        id: "loop".into(),
        iteration: Some(LoopProgress {
            items: vec![json!({"name":"Item"}).into()],
            ..Default::default()
        }),
        ..Default::default()
    };
    let trigger = RunTrigger {
        kind: "watch".into(),
        node_id: "start".into(),
        key: Some("trigger id".into()),
        previous: Some("past".into()),
        headers: Some([("x-event".into(), "delivery".into())].into()),
        ..Default::default()
    };
    let node = WorkflowNode {
        key: "task".into(),
        id: "node".into(),
        kind: "agent".into(),
        ..Default::default()
    };
    let a = Activation {
        scope: "loop#0".into(),
        node_id: "node".into(),
        status: "done".into(),
        output: Some(StepOutput {
            text: Some("{{nested}}".into()),
            json: Some(json!([1, 2, 3]).into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    let b = Activation {
        scope: "loop#1".into(),
        output: Some(StepOutput {
            text: Some("Wrong item".into()),
            ..Default::default()
        }),
        ..a.clone()
    };
    let run = WorkflowRun {
        graph: WorkflowGraph {
            nodes: vec![node],
            edges: vec![],
        },
        trigger: Some(trigger),
        activations: vec![controller, a.clone(), b],
        ..Default::default()
    };
    let chats = HashMap::new();
    let c = TemplateContext {
        id: "run",
        run: &run,
        chats: &chats,
        now: 0,
    };
    assert_eq!(
        c.render(
            "{{task.output}} {{item.name}} {{index}} {{task.json.-1}} {{missing}}",
            &a
        ),
        "{{nested}} Item 0 3 "
    );
    assert_eq!(
        c.render(
            "{{trigger.kind}} {{trigger.id}} {{trigger.previous}} {{trigger.headers.x-event}}",
            &a
        ),
        "watch trigger id past delivery"
    );
    assert_eq!(c.raw("   {{ task.json }}  ", &a), json!([1, 2, 3]));
    assert_eq!(template_paths("{{a.b}} {{ a.b }} {{c}}"), ["a.b", "c"]);
    assert_eq!(value_at(&json!({}), &["constructor"]), None);
    assert_eq!(
        reply_json("Answer\n```json\n[1,2]\n```\nDone."),
        Some(json!([1, 2]))
    );
    assert_eq!(
        reply_json("Text {\"x\":true} more"),
        Some(json!({"x":true}))
    );
    assert_eq!(
        loop_items(json!({"items":[1,2,3]})),
        vec![json!(1), json!(2), json!(3)]
    );
    assert_eq!(
        loop_items(json!("- A\n* B\n3. C\n• D")),
        ["A", "B", "C", "D"]
    );
    assert_eq!(
        decode::<StepOutput>(json!({"json":null})).unwrap().json,
        Some(Value::Null.into())
    );
    assert!(condition_holds("greater", "1,200", "1000", true));
    assert!(!condition_holds("matches", "invalid", "(", true));
    assert!(condition_holds("matches", "score 9/10", r"\d+/10", true));
    assert!(!condition_holds("true", "off", "", true));
}
