#![cfg(not(target_family = "wasm"))]
use serde_json::{Value, json};
use std::process::{Command, Stdio};
use studio_domain::{decode, iso, new_id};
use studio_workflow::*;

fn reference(input: &Value) -> Value {
    let mut child = Command::new("node")
        .args(["--experimental-strip-types", "tests/v1.mjs"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn compare_original_typescript_model() {
    let uid = new_id();
    let configs = json!([
        {"type":"agent","config":{"prompt":"hello","future":true}},
        {"type":"agent","config":{"connectionId":"bad id","model":"example"}},
        {"type":"agent","config":{"persistent":true,"connectionId":"workflow","provider":"codex","reasoning":"xhigh"}},
        {"type":"command","config":{"script":"echo $PARAM_ID","params":{"id":"{{item}}"}}},
        {"type":"start","config":{"trigger":"schedule","schedules":[{"id":"a","every":"hours"}]}},
        {"type":"start","config":{"trigger":"chat","hours":{"from":"24:00"}}},
        {"type":"start","config":{"trigger":"watch","watch":{"initial":true,"shell":"powershell","script":"write-output []"},"hours":{"days":[1,2]}}},
        {"type":"start","config":{"trigger":"manual","inputs":[{"name":"Message","default":"world"}]}},
        {"type":"start","config":{"trigger":"webhook","webhook":{"secret":"synthetic only","signing":"synthetic only"}}},
        {"type":"set","config":{"values":[{"name":"A"},{"name":"B","value":"2","json":true}]}},
        {"type":"set","config":{"values":[{"name":"$"}]}},
        {"type":"read","config":{"what":"reply","count":0}},
        {"type":"wait","config":{"amount":"soon"}}
    ]);
    let documents = json!([
        {"id":new_id(),"kind":"definition","revision":1,"updatedAt":"now","body":{
            "name":"Daily","automatic":false,"runsOn":uid,"continueOn":[uid],"assistant":{"conversationId":uid},
            "graph":{"nodes":[
                {"type":"start","id":"a","config":{"schedules":[{"id":"s","every":"hours"},{"id":"x","enabled":false}]}},
                {"type":"start","id":"b","config":{"trigger":"webhook","webhook":{"secret":"must not leak"}}},
                {"type":"start","id":"c","config":{"trigger":"chat","chat":{"title":"new"}}},
                {"type":"start","id":"d","config":{"trigger":"watch","watch":{"initial":true}}}
            ]}
        }},
        {"id":new_id(),"kind":"run","revision":8,"updatedAt":"now","body":{
            "title":"Busy","mode":"dynamic","status":"running","driver":{"preferred":uid,"elsewhere":false},
            "sessions":[{"conversationId":uid},{"conversationId":"past","endedAt":"now"}],
            "agents":[{"conversationId":"primary","status":"running"},{"conversationId":"other","external":true,"asking":"ready?"}],
            "detail":"Waiting","questions":[{"status":"pending"},{"status":"answered"}],
            "alerts":[{"id":"a","kind":"question","title":"ask","text":"Interested?","at":"now"},{"kind":"unknown"}],
            "trigger":{"kind":"manual"},"parent":{"runId":uid},"createdAt":"now","pending":true
        }},
        {"id":new_id(),"kind":"run","revision":11,"updatedAt":"now","body":{"createdBy":{"kind":"agent"},"agents":[{"external":true,"conversationId":"v1"}]}},
        {"id":new_id(),"kind":"definition","revision":12,"updatedAt":"now","body":{"graph":{"nodes":[null,{}]}}}
    ]);
    let mut graph = WorkflowGraph::default();
    for spec in node_catalog() {
        let n = new_node(spec.kind, Point::default(), &graph).unwrap();
        graph.nodes.push(n);
    }
    graph.edges.push(WorkflowEdge {
        id: "first".into(),
        source: graph.nodes[1].id.clone(),
        target: graph.nodes[0].id.clone(),
        source_port: "true".into(),
    });
    graph.edges.push(graph.edges[0].clone());
    graph.nodes.push(graph.nodes[2].clone());
    let mut q = json!({"id":new_id(),"revision":1,"status":"answered","source":"step","createdAt":"now",
        "questions":[{"id":"style","header":"Style","question":"Style?","options":[{"label":"Flat","description":"A"}],"multiSelect":false},
        {"id":"size","header":"","question":"Size?","options":[],"multiSelect":true}],
        "answers":[{"id":"style","values":["Flat"]},{"id":"size","values":["S","M"]}]});
    let mut questions = vec![q.clone()];
    q["skipped"] = true.into();
    questions.push(q.clone());
    q["status"] = "cancelled".into();
    questions.push(q);
    let hours: Vec<_> = [
        vec![1, 2, 3, 4, 5],
        vec![1, 5, 6, 0],
        vec![],
        vec![1, 2, 3, 4, 5, 6, 0],
    ]
    .into_iter()
    .map(|days| TriggerHours {
        days,
        ..Default::default()
    })
    .collect();
    let titles = [
        "Review",
        "Review the sword",
        "3D model",
        "!!!",
        "São Paulo e México",
    ];
    let data = json!({"configs":configs,"documents":documents,"graphs":[graph],"questions":questions,"hours":hours,"titles":titles});
    let expected = reference(&data);
    let catalog:Vec<_>=node_catalog().iter().map(|n|json!({
        "kind":n.kind,"label":n.label,"input":n.input,"description":n.description,"ports":n.ports,
        "defaults":node_config(n.kind,&json!({})).unwrap()
    })).collect();
    assert_eq!(json!(catalog), expected["catalog"]);
    for (i, item) in configs.as_array().unwrap().iter().enumerate() {
        assert_eq!(
            node_config(item["type"].as_str().unwrap(), &item["config"]).unwrap(),
            expected["configs"][i],
            "config {i}"
        );
    }
    for (i, doc) in documents.as_array().unwrap().iter().enumerate() {
        let summary = summarize(&decode(doc.clone()).unwrap());
        assert!(!json!(summary).to_string().contains("must not leak"));
        assert_eq!(json!(summary), expected["summaries"][i], "summary {i}");
    }
    for (i, item) in questions.into_iter().enumerate() {
        let question: RunQuestion = decode(item).unwrap();
        assert!(question.valid());
        assert_eq!(
            json!({"request":question_request(&question),"text":answer_text(&question)}),
            expected["questions"][i]
        );
    }
    assert_eq!(json!(graph_issues(&graph)), expected["graphs"][0]);
    assert_eq!(
        json!([
            keyed_chat_id("workflow", "step", "item"),
            delivery_run_id("workflow", "step", "message"),
            derived_id("αβ 🪐")
        ]),
        expected["ids"]
    );
    assert_eq!(
        json!(hours.iter().map(hours_label).collect::<Vec<_>>()),
        expected["labels"]
    );
    assert_eq!(
        json!(titles.map(|t| key_from(t, ["review", "step"]))),
        expected["keys"]
    );
}

#[test]
fn schedule_windows_follow_local_weekdays() {
    let ms = |s: &str| s.parse::<jiff::Timestamp>().unwrap().as_millisecond() as u64;
    let mut d = new_definition("Watch", json!({"kind":"user"}), 0).unwrap();
    let id = d.graph.nodes[0].id.clone();
    d.graph.nodes[0].config = json!({"trigger":"schedule","hours":{"timezone":"America/Sao_Paulo","days":[1,2,3,4,5]},"schedules":[{"id":"slot"}]});
    for (at, in_hours) in [
        ("2026-12-03T10:59:00Z", false),
        ("2026-12-03T11:00:00Z", true),
        ("2026-12-03T22:59:00Z", true),
        ("2026-12-03T23:00:00Z", false),
        ("2026-12-05T11:00:00Z", false),
        ("2026-12-07T11:00:00Z", true),
    ] {
        assert_eq!(starts_by_itself(&d, Some(&id), ms(at)), in_hours);
    }
    let mut h = TriggerHours {
        days: vec![5],
        from: "22:00".into(),
        to: "06:00".into(),
        ..Default::default()
    };
    assert!(within_hours(Some(&h), ms("2026-12-05T05:59:00Z")));
    assert!(!within_hours(Some(&h), ms("2026-12-05T06:00:00Z")));
    h.to = "22:00".into();
    h.timezone = "Nowhere/City".into();
    assert!(within_hours(Some(&h), ms("2026-12-04T04:00:00Z")));
    assert_eq!(hours_label(&h), "Fri");
    d.automatic = Some(false);
    assert_eq!(held_back(&d, None, 0), "Automatic runs off");
    restart_schedules(&mut d, &iso(42));
    assert_eq!(d.graph.nodes[0].config["schedules"][0]["since"], iso(42));
}

#[test]
fn preserves_flexible_settings_and_validates_wire_identifiers() {
    let mut d = new_definition(" Daily  ", json!({"kind":"user"}), 123).unwrap();
    d.graph.nodes[0].config["future"] = json!({"x":[1,2]});
    let mut body = json!(d);
    body["automatic"] = "off".into();
    let doc = WorkflowDoc {
        id: new_id(),
        kind: "definition".into(),
        revision: 2,
        updated_at: iso(123),
        body,
    };
    assert!(doc.valid());
    assert_eq!(doc.definition().unwrap(), d);
    assert!(graph_issues(&d.graph).is_empty());
    d.graph.nodes[0].id = "../outside".into();
    assert!(d.validate().is_err());
    assert_ne!(webhook_secret().unwrap(), webhook_secret().unwrap());
    assert_eq!(webhook_secret().unwrap().len(), 43);
    assert!(!node_key_valid("123"));
    assert!(node_key_valid("test_123"));
    assert!(param_name(&"v".repeat(512)));
    assert!(new_definition("", json!({"kind":"user"}), 0).is_err());
    let mut run = WorkflowRun {
        mode: "static".into(),
        status: "running".into(),
        created_at: "now".into(),
        updated_at: "now".into(),
        started_at: "now".into(),
        created_by: json!({"kind":"user"}),
        driver: RunDriverChoice {
            preferred: new_id(),
            ..Default::default()
        },
        ..Default::default()
    };
    run.validate().unwrap();
    run.commands.push(RunCommand {
        id: new_id(),
        kind: "delete".into(),
        at: "now".into(),
        ..Default::default()
    });
    assert!(run.validate().is_err());
}
