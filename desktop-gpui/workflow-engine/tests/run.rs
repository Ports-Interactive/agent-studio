#![cfg(not(target_family = "wasm"))]
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    process::{Command, Stdio},
};
use studio_domain::{decode, new_id};
use studio_workflow::*;

fn user() -> Value {
    json!({"kind":"user"})
}
fn driver() -> RunDriverChoice {
    RunDriverChoice {
        preferred: new_id(),
        ..Default::default()
    }
}
fn mission() -> Mission {
    Mission {
        text: "Deliver the work\nToday".into(),
        ..Default::default()
    }
}

#[test]
fn closures_match_v1_merge_of_two_writers() {
    let preset = preset_definition("reviews", user(), 1, "America/Sao_Paulo").unwrap();
    assert!(graph_issues(&preset.graph).is_empty());
    assert!(
        preset.graph.nodes[0].config["watch"]["script"]
            .as_str()
            .unwrap()
            .contains("gh api graphql")
    );
    assert_eq!(preset.graph.edges[3].source_port, "approved");
    let mut mine = preset.clone();
    let mut theirs = preset.clone();
    mine.automatic = Some(false);
    mine.graph.nodes[1].retries = 2;
    mine.graph.nodes[1].config["title"] = "Different".into();
    mine.graph
        .nodes
        .push(new_node("set", Point::default(), &mine.graph).unwrap());
    theirs.name = "A new name".into();
    theirs.graph.nodes[1].config["prompt"] = "An improved prompt".into();
    theirs.graph.nodes.remove(4);
    theirs
        .graph
        .nodes
        .push(new_node("set", Point::default(), &theirs.graph).unwrap());
    let merged = merge_definition(&preset, &mine, &theirs);
    assert_eq!(merged.graph.nodes[1].config["title"], "Different");
    assert_eq!(merged.graph.nodes[1].config["prompt"], "An improved prompt");
    assert_eq!(merged.graph.nodes[1].retries, 2);
    assert_eq!(merged.graph.nodes.last().unwrap().key, "set_2");
    assert_eq!(merged.graph.edges.len(), 3);

    let mut run = new_mission("", mission(), driver(), user(), 42, None).unwrap();
    run.notes.push(RunNote {
        id: "shared".into(),
        text: "initial".into(),
        updated_at: "now".into(),
        revision: 1,
        ..Default::default()
    });
    run.inbox.push(InboxItem {
        id: "delivered".into(),
        at: "now".into(),
        kind: "user".into(),
        ..Default::default()
    });
    let mut own = run.clone();
    let mut other = run.clone();
    own.notes[0].text = "fresh".into();
    own.notes[0].revision = 3;
    own.status = "stopped".into();
    own.ended_at = Some("now".into());
    own.inbox.clear();
    other.notes[0].text = "outdated".into();
    other.notes[0].revision = 2;
    other.status = "paused".into();
    other.inbox.push(InboxItem {
        id: "added".into(),
        at: "now".into(),
        kind: "note".into(),
        ..Default::default()
    });
    for (r, kind) in [(&mut own, "stop"), (&mut other, "pause")] {
        r.commands.push(RunCommand {
            id: new_id(),
            kind: kind.into(),
            at: "now".into(),
            ..Default::default()
        });
        r.validate().unwrap();
    }
    let output = merge_run(&run, &own, &other);
    assert_eq!(output.status, "stopped");
    assert_eq!(output.notes[0].text, "fresh");
    assert_eq!(output.inbox.len(), 1);
    assert_eq!(output.inbox[0].id, "added");
    assert_eq!(output.commands.len(), 2);
    let mut child = Command::new("node")
        .args(["--experimental-strip-types", "tests/merge.mjs"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(
        child.stdin.take().unwrap(),
        &json!({"definitions":[preset,mine,theirs],"runs":[run,own,other],"preset":preset}),
    )
    .unwrap();
    let expected = child.wait_with_output().unwrap();
    assert!(expected.status.success());
    let v: Value = serde_json::from_slice(&expected.stdout).unwrap();
    assert_eq!(merged, decode(v["definition"].clone()).unwrap());
    assert_eq!(output, decode(v["run"].clone()).unwrap());
    assert_eq!(preset, decode(v["body"].clone()).unwrap());
    assert_eq!(preset, decode(v["original"].clone()).unwrap());
}

#[test]
fn immutable_snapshots_input_precedence_and_chat_adoption() {
    let mut d = new_definition("Run", user(), 0).unwrap();
    d.graph.nodes[0].config = json!({"trigger":"schedule","inputs":[{"name":"text","default":"schedule"},{"name":"age","default":"42"}]});
    let mut second = new_node("start", Point::default(), &d.graph).unwrap();
    second.config = json!({"inputs":[{"name":"text","default":"manual"}]});
    let start = second.id.clone();
    d.graph.nodes.push(second);
    let doc = WorkflowDoc {
        id: new_id(),
        kind: "definition".into(),
        revision: 3,
        updated_at: "now".into(),
        body: json!(d),
    };
    let run = static_run(
        &doc,
        BTreeMap::from([("age".into(), "13".into())]),
        driver(),
        user(),
        42,
        None,
    )
    .unwrap();
    d.graph.nodes.clear();
    assert_eq!(run.graph.nodes.len(), 2);
    assert_eq!(run.activations[0].node_id, start);
    assert_eq!(run.inputs["text"], "manual");
    assert_eq!(run.inputs["age"], "13");
    let driver = driver();
    let chat = new_id();
    let adopted = WorkflowChat {
        conversation_id: chat.clone(),
        environment_id: driver.preferred.clone(),
        connection_id: Some(new_id()),
    };
    let run = new_mission("", mission(), driver, user(), 42, Some(adopted)).unwrap();
    assert_eq!(run.title, "Deliver the work");
    assert_eq!(run.sessions[0].conversation_id, chat);
    assert_eq!(run.agents[0].conversation_id, chat);
    assert_eq!(run.sessions[0].turns, 1);
    assert!(worker_task(&run, "Check", true).contains("Deliver the work"));
    assert_eq!(worker_task(&run, "Check", false), "Check");
    assert!(mission_brief(&run, 2, "Done").contains("session 2"));
    assert!(assistant_instructions("test-id").contains("test-id"));
}
