//! The app running workflows with no window (ticket 7 of docs/RUST-MIGRATION.md): each test is the
//! app alone over a data folder of its own, the sends tests' theater, whose stage answers the agents
//! of its runs in the place of their CLIs.
use super::{
    calls::{store_request, Request},
    model::DocKind,
    store::{Store, Write},
};
use crate::{
    providers::workflow_calls::Call,
    relay_sync::tests::{Relay as TestRelay, TOKEN},
    sends::tests::{chat, said, Theater, ACCOUNT, CHAT},
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

const WORKFLOW: &str = "c0000000-0000-4000-8000-00000000000a";

fn now() -> i64 {
    crate::diagnostics::now_ms() as i64
}

/// A workflow whose agent says a line, which its run hands on as its result.
fn workflow(computer: &str, start: Value) -> Value {
    let at = super::js::iso(now() - 3_600_000);
    json!({
        "name": "A line",
        "graph": {
            "nodes": [
                {"id": "start", "key": "start", "type": "start", "title": "Start", "config": start},
                {"id": "say", "key": "say", "type": "agent", "title": "Say", "config": {
                    "provider": "claude", "connectionId": ACCOUNT, "model": "opus",
                    "reasoning": "high", "prompt": "Say a line.",
                }},
                {"id": "end", "key": "end", "type": "end", "title": "End",
                    "config": {"output": "{{say.output}}"}},
            ],
            "edges": [
                {"id": "a", "source": "start", "target": "say"},
                {"id": "b", "source": "say", "target": "end"},
            ],
        },
        "runsOn": computer,
        "createdAt": at, "updatedAt": at,
        "createdBy": {"kind": "user"}, "updatedBy": {"kind": "user"},
    })
}

/// The app with a workflow its window saved in this computer's own store before, its account found
/// signed in, and the chats given.
fn with_workflow(start: Value, chats: &[Value]) -> Theater {
    let theater = Theater::open();
    theater.save(chats, |_| {});
    let sends = theater.app.state::<crate::sends::Sends>();
    sends.accounts.seen(ACCOUNT, true, "ready");
    let root = theater
        .app
        .path()
        .app_local_data_dir()
        .unwrap()
        .join("workflows");
    let body = workflow(&theater.computer, start);
    let write = Write {
        id: WORKFLOW.into(),
        kind: DocKind::Definition,
        expected: None,
        body,
        events: Vec::new(),
    };
    Store::new(root).put(write).unwrap();
    theater
}

/// What the app's store holds, as a window asks it: on a thread that may wait, as its command does.
async fn ask(theater: &Theater, request: Request) -> Value {
    let app = theater.app.clone();
    let asked = tokio::task::spawn_blocking(move || store_request(&app, request));
    asked.await.unwrap().unwrap()
}

/// The run of the workflow, once the store lists one that `done` takes.
async fn run_when(theater: &Theater, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..800 {
        let listed = ask(theater, Request::List { since: 0 }).await;
        let runs = listed["docs"].as_array().cloned().unwrap_or_default();
        if let Some(run) = runs
            .into_iter()
            .find(|doc| doc["kind"] == "run" && done(doc))
        {
            let ids = vec![run["id"].as_str().unwrap().to_owned()];
            let read = ask(
                theater,
                Request::Read {
                    ids,
                    events: Default::default(),
                },
            )
            .await;
            return read["docs"][0].clone();
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "no run {what}: {}",
        ask(theater, Request::List { since: 0 }).await
    );
}

/// A schedule that is due now, and never again. Its times are counted from 1970, so that an interval as
/// long as the time since then has one at this minute. One of every minute ran twice where a minute turned
/// while its test ran, and one of 10,000 was due on one day of seven, as none is started a day late.
fn due_now() -> Value {
    let minutes = now() / 60_000;
    let since = super::js::iso(now() - 3_600_000);
    json!({
        "trigger": "schedule",
        "schedules": [{"id": "every", "every": "minutes", "interval": minutes, "since": since}],
    })
}

#[tokio::test]
async fn a_scheduled_workflow_runs_from_start_to_end_with_no_window() {
    let start = due_now();
    let mut theater = with_workflow(start, &[]);
    // Nothing but the app: no window starts, ever.
    super::keep_running(&theater.app);
    let played = theater.next().await;
    assert_eq!(played.texts().last(), Some(&"Say a line."));
    // Its chat is the run's, which the app started by itself.
    let chat = played.request.conversation_id.clone().unwrap();
    let running = run_when(&theater, "running", |doc| doc["status"] == "running").await;
    let agents = running["body"]["agents"].as_array().unwrap();
    assert!(agents
        .iter()
        .any(|agent| agent["conversationId"] == chat.as_str()));
    assert_eq!(running["body"]["createdBy"]["kind"], "schedule");
    played.says("A line.");
    played.completes();
    let ended = run_when(&theater, "completed", |doc| doc["status"] == "completed").await;
    assert_eq!(ended["body"]["output"], "A line.");
    assert_eq!(
        theater.messages(&chat).last().unwrap()["status"],
        "complete"
    );
    // One slot, one run.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let listed = ask(&theater, Request::List { since: 0 }).await;
    let runs = listed["docs"].as_array().unwrap();
    assert_eq!(runs.iter().filter(|doc| doc["kind"] == "run").count(), 1);
    // With no relay paired, this computer's store is the workspace's.
    let state = super::state(&theater.app);
    assert_eq!(
        (&state["mode"], &state["standIn"]),
        (&json!("local"), &json!(false))
    );
}

/// A run that failed has ended, and a computer takes up those in progress alone. The window has it go on
/// from the step that failed by writing it as one in progress with the command that tries it again.
#[tokio::test]
async fn a_failed_run_that_is_put_back_to_work_goes_on_from_its_step() {
    let theater = with_workflow(json!({"trigger": "manual"}), &[]);
    let at = super::js::iso(now() - 60_000);
    let id = "c0000000-0000-4000-8000-00000000000b";
    let first = "d0000000-0000-4000-8000-000000000001";
    let second = "d0000000-0000-4000-8000-000000000002";
    let third = "d0000000-0000-4000-8000-000000000003";
    let step = |id: &str, node: &str, status: &str, more: Value| {
        let mut step = json!({
            "id": id, "revision": 1, "nodeId": node, "scope": "", "status": status,
            "attempts": 1, "createdAt": at, "startedAt": at, "endedAt": at,
        });
        for (name, value) in more.as_object().unwrap() {
            step[name] = value.clone();
        }
        step
    };
    let keeps = json!({"values": [{"name": "line", "value": "A line", "json": false}]});
    let body = json!({
        "mode": "static", "title": "A line", "status": "failed", "detail": "It went wrong.",
        "createdAt": at, "updatedAt": at, "startedAt": at, "endedAt": at,
        "createdBy": {"kind": "user"},
        "driver": {"preferred": theater.computer, "elsewhere": false},
        "trigger": {"nodeId": "start", "kind": "manual", "text": ""},
        "graph": {
            "nodes": [
                {"id": "start", "key": "start", "type": "start", "title": "Start", "config": {}},
                {"id": "keep", "key": "keep", "type": "set", "title": "Keep", "config": keeps},
                {"id": "end", "key": "end", "type": "end", "title": "End",
                    "config": {"output": "{{keep.json.line}}"}},
            ],
            "edges": [
                {"id": "a", "source": "start", "target": "keep"},
                {"id": "b", "source": "keep", "target": "end"},
            ],
        },
        "activations": [
            step(first, "start", "done", json!({"output": {"port": "out"}})),
            step(second, "keep", "failed", json!({"error": "It went wrong."})),
        ],
    });
    let put = |expected: Option<u64>, body: &Value| Write {
        id: id.into(),
        kind: DocKind::Run,
        expected,
        body: body.clone(),
        events: Vec::new(),
    };
    // It failed before this computer started.
    let root = theater
        .app
        .path()
        .app_local_data_dir()
        .unwrap()
        .join("workflows");
    let saved = Store::new(root).put(put(None, &body)).unwrap();
    super::keep_running(&theater.app);
    while theater.app.state::<super::Workflows>().backend().is_none() {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    run_when(&theater, "failed", |run| run["status"] == "failed").await;
    let mut again = body;
    again["status"] = "running".into();
    again["detail"] = "".into();
    again.as_object_mut().unwrap().remove("endedAt");
    again["commands"] = json!([{"id": third, "kind": "retry", "activationId": second, "at": super::js::iso(now())}]);
    let revision = saved["doc"]["revision"].as_u64();
    let saved = ask(&theater, Request::Put(put(revision, &again))).await;
    assert_eq!(saved["ok"], true, "{saved}");
    let run = run_when(&theater, "goes on to its end", |run| {
        run["status"] == "completed"
    })
    .await;
    assert_eq!(run["body"]["output"], "A line");
    let steps: Vec<_> = run["body"]["activations"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(steps.len(), 3, "each step ran once: {steps:?}");
    assert_eq!(
        (&steps[1]["id"], &steps[1]["status"]),
        (&json!(second), &json!("done"))
    );
}

#[tokio::test]
async fn a_relay_s_store_takes_this_computer_s_workflows_and_their_runs() {
    let start = due_now();
    let mut theater = with_workflow(start, &[]);
    let relay = TestRelay::start().await;
    let kept = tempfile::tempdir().unwrap();
    let there = Arc::new(Store::new(kept.path().into()));
    relay.held.lock().unwrap().workflows = Some(there.clone());
    relay.keep_fleet(theater.index()["fleet"].clone());
    let pairing = theater.app.state::<crate::relay::Relay>();
    pairing
        .pair_unsaved(&relay.url, TOKEN, &theater.computer)
        .await
        .unwrap();
    crate::relay_sync::keep_synced(&theater.app);
    super::keep_running(&theater.app);
    let played = theater.next().await;
    // The workflow moved up to the relay, where its run is, and nothing stays here.
    let listed = there.list(0).unwrap();
    let docs = listed["docs"].as_array().unwrap();
    assert!(docs.iter().any(|doc| doc["id"] == WORKFLOW));
    let run = docs.iter().find(|doc| doc["kind"] == "run").unwrap()["id"].clone();
    assert_eq!(
        listed["leases"][run.as_str().unwrap()]["holder"],
        theater.computer.as_str()
    );
    let root = theater
        .app
        .path()
        .app_local_data_dir()
        .unwrap()
        .join("workflows");
    assert_eq!(Store::new(root).list(0).unwrap()["docs"], json!([]));
    played.says("A line.");
    played.completes();
    let ended = run_when(&theater, "completed", |doc| doc["status"] == "completed").await;
    assert_eq!(ended["id"], run);
    assert_eq!(ended["body"]["output"], "A line.");
    let found = there
        .read(&[run.as_str().unwrap().to_owned()], &Default::default())
        .unwrap();
    assert_eq!(found["docs"][0]["body"]["status"], "completed");
    let state = super::state(&theater.app);
    assert_eq!(
        (&state["mode"], &state["standIn"]),
        (&json!("relay"), &json!(false))
    );
}

/// What the app tells its window of workflows, once `done` takes it.
async fn state_when(theater: &Theater, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..400 {
        let state = super::state(&theater.app);
        if done(&state) {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("never {what}: {}", super::state(&theater.app));
}

#[tokio::test]
async fn this_computer_s_store_stands_in_while_the_relay_it_is_paired_with_is_silent() {
    // Reported 2026-12-21: a window that waited for the relay's store listed a run's chats as the
    // user's. The app tells its window when its own store only stands in for the relay's.
    let theater = with_workflow(json!({"trigger": "manual"}), &[]);
    let relay = TestRelay::start().await;
    let kept = tempfile::tempdir().unwrap();
    relay.held.lock().unwrap().workflows = Some(Arc::new(Store::new(kept.path().into())));
    relay.keep_fleet(theater.index()["fleet"].clone());
    let pairing = theater.app.state::<crate::relay::Relay>();
    pairing
        .pair_unsaved(&relay.url, TOKEN, &theater.computer)
        .await
        .unwrap();
    // No poll has reached the relay: after waiting for it the app reads its own store.
    super::keep_running(&theater.app);
    let state = state_when(&theater, "local", |state| state["mode"] == "local").await;
    assert_eq!(state["standIn"], true);
    // The relay answers and names its store, which the app reads from then on.
    crate::relay_sync::keep_synced(&theater.app);
    let state = state_when(&theater, "relay", |state| state["mode"] == "relay").await;
    assert_eq!(state["standIn"], false);
}

#[tokio::test]
async fn an_agent_s_workflow_run_is_answered_and_driven_by_the_app() {
    let starter = chat(CHAT, &[said("Run the workflow")]);
    let mut theater = with_workflow(json!({"trigger": "manual"}), &[starter]);
    super::keep_running(&theater.app);
    // The tool call of a reply of the chat, as the CLI makes it.
    let call = Call {
        id: uuid::Uuid::new_v4().to_string(),
        run_id: uuid::Uuid::new_v4().to_string(),
        conversation_id: CHAT.into(),
        connection_id: Some(ACCOUNT.into()),
        tool: "workflow_run".into(),
        input: json!({"id": WORKFLOW}),
        mission: None,
    };
    super::calls::answer(&theater.app, call);
    let played = theater.next().await;
    assert_eq!(played.texts().last(), Some(&"Say a line."));
    let running = run_when(&theater, "running", |doc| doc["status"] == "running").await;
    let by = &running["body"]["createdBy"];
    assert_eq!(
        (by["kind"].as_str(), by["conversationId"].as_str()),
        (Some("agent"), Some(CHAT))
    );
    played.says("Another line.");
    played.completes();
    let ended = run_when(&theater, "completed", |doc| doc["status"] == "completed").await;
    assert_eq!(ended["body"]["output"], "Another line.");
}
