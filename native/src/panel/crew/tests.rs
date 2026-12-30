//! What the list of what a chat started holds, in which order, and what it says of each.
use super::*;
use crate::model::{Model, chat::Saved};
use gpui_kit::TestAppContext;
use serde_json::{Value, json};

fn clock(minute: u32) -> String {
    format!("2026-12-24T12:{minute:02}:00.000Z")
}

fn at(minute: u32) -> Millis {
    format::parse(&clock(minute)).unwrap()
}

fn reply(minute: u32, status: &str) -> Value {
    json!({ "id": format!("reply-{minute}"), "role": "assistant", "status": status,
        "createdAt": clock(minute), "runId": format!("run-{minute}"),
        "durationMs": if status == "running" { Value::Null } else { 60_000.into() } })
}

fn chat(id: &str, messages: Value, by: Option<&str>) -> Value {
    let mut chat = json!({ "id": id, "title": format!("Chat {id}"), "createdAt": clock(0),
        "settings": { "provider": "claude", "model": "opus" }, "messages": messages });
    if let Some(by) = by {
        chat["startedBy"] = json!({ "chatId": by });
    }
    chat
}

fn row(chat: Value) -> Row {
    Row::read(serde_json::from_value::<Saved>(chat).unwrap())
}

fn run(id: &str, status: &str, caller: Option<&str>, chats: &[&str], ended: u32) -> Listed {
    Listed {
        id: id.to_owned().into(),
        title: format!("Run {id}").into(),
        status: status.to_owned().into(),
        caller: caller.map(|caller| caller.to_owned().into()),
        chats: chats.iter().map(|chat| (*chat).to_owned().into()).collect(),
        began: Some(at(1)),
        ended: (status != "running").then(|| at(ended)),
        ..Listed::default()
    }
}

/// What the list of `chat` holds, a line for each: `+` for what goes on, its key, and what it says.
fn shown(chat: &str, rows: &[Row], runs: &[Listed], cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|_| {
        let began = rows.iter().filter(|row| row.started_by.is_some());
        let began: Vec<&Row> = began.collect();
        let find = |id: &str| rows.iter().find(|row| row.id == id);
        let mut all = chats_and_runs(chat, &began, runs, find);
        all.sort_by(newest);
        let line = |one: &Entry| {
            let key = one.what.key();
            let on = if one.on { "+" } else { "" };
            // Its row says what a chat does that works.
            let says = if one.says.is_empty() {
                "Working"
            } else {
                &one.says
            };
            format!("{on}{} {says}", key.trim_start_matches("crew/"))
        };
        all.iter().map(line).collect()
    })
}

fn stage(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Model::stage(json!({ "version": 3, "conversations": [] }), at(30), cx);
    });
}

#[gpui_kit::test]
fn it_lists_its_chats_and_theirs_the_last_that_ended_first(cx: &mut TestAppContext) {
    stage(cx);
    let mut away = chat("late", json!([reply(8, "error")]), Some("mine"));
    away["archived"] = true.into();
    // It stands among the user's chats, as does what its agent started.
    let mut apart = chat("apart", json!([reply(3, "complete")]), Some("mine"));
    apart["startedBy"]["apart"] = true.into();
    let rows = [
        chat("mine", json!([]), None),
        chat("early", json!([reply(2, "complete")]), Some("mine")),
        away,
        chat("works", json!([reply(1, "running")]), Some("mine")),
        chat("theirs", json!([reply(5, "cancelled")]), Some("early")),
        apart,
        chat("of-apart", json!([]), Some("apart")),
        chat("other", json!([]), Some("elsewhere")),
    ]
    .map(row);
    let mine = [
        "+chat:works Working",
        "chat:late Failed",
        "chat:theirs Stopped",
        "chat:apart Finished",
        "chat:early Finished",
    ];
    assert_eq!(shown("mine", &rows, &[], cx), mine);
    assert!(shown("other", &rows, &[], cx).is_empty());
    // Copies that name each other never loop.
    let looped = [
        chat("a", json!([]), Some("b")),
        chat("b", json!([]), Some("a")),
    ]
    .map(row);
    assert_eq!(shown("a", &looped, &[], cx).len(), 1);
}

#[gpui_kit::test]
fn it_lists_the_workflows_it_started_with_their_chats(cx: &mut TestAppContext) {
    stage(cx);
    let rows = [
        chat("mine", json!([]), None),
        chat("review", json!([reply(2, "complete")]), Some("mine")),
        chat("sword", json!([reply(3, "complete")]), None),
        chat("shield", json!([reply(4, "running")]), None),
        chat("inner", json!([reply(5, "complete")]), None),
    ]
    .map(row);
    let child = Listed {
        parent: Some("art".into()),
        dynamic: true,
        ..run("child", "completed", None, &["inner"], 9)
    };
    let asks = Listed {
        asks: true,
        ..run("asks", "running", Some("elsewhere"), &[], 0)
    };
    let runs = [
        run("art", "completed", Some("mine"), &["sword", "gone"], 20),
        // A chat a step keeps for every run about its subject is listed once.
        run("again", "running", Some("mine"), &["shield", "sword"], 0),
        child,
        run("reviewed", "failed", Some("review"), &[], 10),
        run("yours", "completed", None, &[], 11),
        asks,
    ];
    let mine = [
        "+chat:shield Working",
        "+run:again Running",
        "run:art Completed",
        "run:reviewed Failed",
        "run:child Completed",
        "chat:inner Finished",
        "chat:sword Finished",
        "chat:review Finished",
    ];
    assert_eq!(shown("mine", &rows, &runs, cx), mine);
    assert_eq!(
        shown("elsewhere", &rows, &runs, cx),
        ["+run:asks Waits for you"]
    );
}

/// `reply` with these sub-agents.
fn with(mut reply: Value, provider: &str, agents: Value) -> Value {
    reply["blocks"] = json!([{ "type": "activity", "text": "Agents", "tool": {
        "id": format!("{provider}:agents"), "revision": 1, "category": "agent",
        "name": "Agents", "status": "complete", "agents": agents } }]);
    reply
}

/// The chat these replies are of.
fn of(messages: Value) -> Chat {
    let saved: Saved = serde_json::from_value(chat("mine", messages, None)).unwrap();
    let mut chat = Chat::default();
    chat.take(saved.into(), |_| false);
    chat
}

/// The page of a sub-agent stands beside its row, and says Thinking once its call ended: the row does
/// not have that call run on.
#[test]
fn a_call_of_a_sub_agent_that_ended_is_told_as_done() {
    let chat = |reply_is: &str, call_is: &str| {
        let agents = json!([{ "id": "tests", "name": "Test", "status": "running" }]);
        let mut reply = with(reply(10, reply_is), "claude", agents);
        let calls = reply["blocks"].as_array_mut().unwrap();
        calls.push(json!({ "type": "activity", "text": "Command", "tool": {
            "id": "claude:call", "parentId": "tests", "revision": 1, "category": "tool",
            "name": "Bash", "operation": "command", "commandRun": true,
            "command": "cargo test", "status": call_is } }));
        of(json!([reply]))
    };
    let row = |call_is: &str| sub_agents(&chat("running", call_is))[0].says.to_string();
    assert_eq!(row("running"), "Running cargo test");
    assert_eq!(row("complete"), "Ran cargo test");
    assert_eq!(row("error"), "Command cargo test");
    // One of a reply that ended works on where a reply that runs took that one over.
    let does = |call_is: &str| {
        let chat = chat("complete", call_is);
        let (_, agent) = agents_of(&chat.messages[0]).next().unwrap();
        work::agent_does(&chat.messages[0], agent).unwrap()
    };
    assert_eq!(does("running"), "Running cargo test");
    assert_eq!(does("complete"), "Ran cargo test");
}

#[test]
fn it_lists_the_sub_agents_of_all_its_replies() {
    let mut first = with(
        reply(1, "complete"),
        "claude",
        json!([{ "id": "reads", "name": "Read", "status": "complete", "startMs": 60_000,
            "elapsedMs": 120_000, "model": "claude-haiku-4-5",
            "result": "\n## **Two** harbours\nand more" }]),
    );
    first["settings"] = json!({ "provider": "claude", "model": "", "connectionId": "account" });
    let later = with(
        reply(10, "running"),
        "codex",
        json!([
            { "id": "runs", "name": "Run", "status": "running" },
            { "id": "stopped", "name": "Stopped", "status": "cancelled" },
        ]),
    );
    let mut agents = sub_agents(&of(json!([first, later])));
    agents.sort_by(newest);
    let stands: Vec<(bool, String, String)> = agents
        .iter()
        .map(|one| (one.on, one.what.key().to_string(), one.says.to_string()))
        .collect();
    let own = |on: bool, key: &str, says: &str| (on, format!("crew/agent:{key}"), says.to_owned());
    assert_eq!(stands[0], own(true, "runs", "Working"));
    // The first line of what it found, without its marks.
    assert_eq!(stands[2], own(false, "reads", "Two harbours"));
    assert_eq!(agents[2].at, Some(at(4)));
    let (mark, model, account) = agents[2].uses.clone().unwrap();
    assert_eq!(
        (mark.provider, model.as_ref()),
        (Provider::Claude, "Haiku 4.5")
    );
    assert_eq!(account.as_deref(), Some("account"));
    assert!(agents[0].uses.is_none(), "its CLI named no model");
    // One left running by a reply that ended is told as nobody knows.
    let left = json!([{ "id": "left", "name": "Left", "status": "running" }]);
    let left = of(json!([with(reply(1, "error"), "claude", left)]));
    assert!(!sub_agents(&left)[0].on);
}
