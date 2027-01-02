//! A reply recorded in its chat by the app, with no window following it.
use super::apply::{apply, end, Applied, Places};
use super::*;
use crate::{
    chat_files::{Found, WORKSPACE},
    chats::Asked,
    protocol::RunEvent,
    providers::RunRequest,
    reply_feed::{Feeds, Window},
    workspace_file,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A disk that takes nothing more, while it is so.
#[derive(Default)]
pub(crate) struct Full(pub std::sync::atomic::AtomicBool);

impl Full {
    pub(super) fn is(app: &App) -> bool {
        let full = app.try_state::<Self>();
        full.is_some_and(|full| full.0.load(std::sync::atomic::Ordering::SeqCst))
    }
}

/// What happens once, as a save has written and yet to take in what it wrote.
pub(super) struct Meanwhile(Mutex<Option<Box<dyn FnOnce() + Send>>>);

impl Meanwhile {
    pub(super) fn passes(app: &App) {
        let own = app.try_state::<Self>();
        let happens = own.and_then(|own| own.0.lock().unwrap().take());
        happens.into_iter().for_each(|happens| happens());
    }
}

const CHAT: &str = "a0000000-0000-4000-8000-0000000000a1";
const OTHER: &str = "a0000000-0000-4000-8000-0000000000a2";
const USER: &str = "b0000000-0000-4000-8000-0000000000b1";
const REPLY: &str = "c0000000-0000-4000-8000-0000000000c1";
const RUN: &str = "d0000000-0000-4000-8000-0000000000d1";

fn app() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let app = App::headless(dir.path());
    crate::manage_states(&app);
    (dir, app)
}

fn settings() -> Value {
    json!({"provider": "claude", "model": "sonnet", "reasoning": "", "instructions": ""})
}

fn placeholder() -> Value {
    json!({
        "id": REPLY,
        "role": "assistant",
        "runId": RUN,
        "settings": settings(),
        "modelName": "Sonnet",
        "blocks": [],
        "status": "running",
        "createdAt": "2026-12-20T10:00:00.000Z"
    })
}

fn user() -> Value {
    json!({
        "id": USER,
        "role": "user",
        "blocks": [{"type": "markdown", "text": "Hello"}],
        "status": "complete",
        "createdAt": "2026-12-20T10:00:00.000Z"
    })
}

fn chat(id: &str, messages: Vec<Value>) -> Value {
    json!({
        "id": id,
        "title": "A chat",
        "settings": settings(),
        "messages": messages,
        "createdAt": "2026-12-20T10:00:00.000Z",
        "updatedAt": "2026-12-20T10:00:00.000Z"
    })
}

fn save(app: &App, chats: Vec<Value>) {
    crate::with_workspace(app, |root, held| {
        workspace_file::save_whole(
            root,
            held,
            json!({"version": 3, "preferences": {}, "conversations": chats}),
        )
    })
    .unwrap();
}

fn saved_chat(app: &App, id: &str) -> Value {
    let root = app.path().app_local_data_dir().unwrap();
    let Found::Listed(listed) = WORKSPACE.read(&root).unwrap() else {
        panic!("the workspace is a list");
    };
    let entry = listed.chats.iter().find(|chat| chat.id == id).unwrap();
    serde_json::from_str(&WORKSPACE.text(&root, entry).unwrap()).unwrap()
}

fn saved_reply(app: &App) -> Value {
    saved_chat(app, CHAT)["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["runId"] == RUN)
        .cloned()
        .expect("the chat holds the reply")
}

fn request() -> RunRequest {
    serde_json::from_value(json!({
        "runId": RUN,
        "conversationId": CHAT,
        "agent": {"provider": "claude", "model": "sonnet", "instructions": ""},
        "messages": [{"role": "user", "text": "Hello"}]
    }))
    .unwrap()
}

/// A window that is gone: the feed lets it go at its first event.
fn no_window() -> Window {
    Arc::new(|_| Err("No window follows this reply".into()))
}

fn tool(id: &str, revision: u64, status: &str, elapsed: u64) -> Value {
    json!({
        "id": id,
        "revision": revision,
        "category": "tool",
        "name": "Run command",
        "status": status,
        "elapsedMs": elapsed,
        "commandRun": true,
        "command": "cargo test",
        "facts": [],
        "sources": [],
        "agents": []
    })
}

fn message(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => panic!("a message is an object"),
    }
}

fn applied(message: &mut Map<String, Value>, places: &mut Places, event: Value) -> Applied {
    apply(message, places, &event)
}

#[test]
fn the_answer_streams_in_place_and_an_empty_one_starts_it_again() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    let text = |value: &str| json!({"kind": "text", "text": value});
    assert_eq!(applied(&mut reply, &mut places, text("")), Applied::Nothing);
    assert_eq!(
        applied(&mut reply, &mut places, text("He")),
        Applied::Streamed
    );
    applied(&mut reply, &mut places, text("Hello"));
    assert_eq!(
        applied(&mut reply, &mut places, text("Hello")),
        Applied::Nothing
    );
    assert_eq!(
        reply["blocks"],
        json!([{"type": "markdown", "text": "Hello"}])
    );
    // Notes are kept once by their text, comments by their id at their latest revision.
    let note = json!({"kind": "activity", "text": "Starting the provider CLI"});
    applied(&mut reply, &mut places, note.clone());
    assert_eq!(applied(&mut reply, &mut places, note), Applied::Nothing);
    let comment = |revision: u64, said: &str| json!({"kind": "progress", "id": "turn-1", "revision": revision, "text": said});
    applied(&mut reply, &mut places, comment(1, "Reading"));
    applied(&mut reply, &mut places, comment(2, "Read the files"));
    assert_eq!(
        applied(&mut reply, &mut places, comment(1, "Reading")),
        Applied::Nothing
    );
    applied(&mut reply, &mut places, text(""));
    assert_eq!(
        reply["blocks"],
        json!([
            {"type": "markdown", "text": ""},
            {"type": "activity", "text": "Starting the provider CLI", "order": 1},
            {"type": "activity", "text": "Read the files", "progress": {"id": "turn-1", "revision": 2}, "order": 2}
        ])
    );
}

#[test]
fn a_running_call_that_only_ran_on_is_a_clock_and_its_outcome_streams() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    let call = |revision, status, elapsed| json!({"kind": "tool", "tool": tool("t1", revision, status, elapsed)});
    assert_eq!(
        applied(&mut reply, &mut places, call(1, "running", 0)),
        Applied::Streamed
    );
    assert_eq!(
        applied(&mut reply, &mut places, call(2, "running", 1000)),
        Applied::Clock
    );
    assert_eq!(
        applied(&mut reply, &mut places, call(2, "running", 2000)),
        Applied::Nothing,
        "an earlier or equal revision changes nothing"
    );
    assert_eq!(
        applied(&mut reply, &mut places, call(3, "complete", 2500)),
        Applied::Streamed
    );
    let blocks = reply["blocks"].as_array().unwrap();
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["tool"]["status"], "complete");
    assert_eq!(blocks[0]["text"], "Run command");
    assert_eq!(blocks[0]["order"], 0);
    // A call the window's schema refuses is left out, as the window leaves it out.
    let mut broken = tool("t2", 1, "running", 0);
    broken["category"] = json!("unknown");
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "tool", "tool": broken})
        ),
        Applied::Nothing
    );
    assert_eq!(reply["blocks"].as_array().unwrap().len(), 1);
}

#[test]
fn questions_and_messages_for_the_reader_are_told_at_once() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    let mut asking = tool("ask", 1, "running", 0);
    asking["name"] = json!("AskUserQuestion");
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "tool", "tool": asking.clone()})
        ),
        Applied::Told
    );
    asking["revision"] = json!(2);
    asking["elapsedMs"] = json!(500);
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "tool", "tool": asking})
        ),
        Applied::Clock,
        "a question tool asks once"
    );
    let interim = json!({"kind": "progress", "id": "said", "revision": 1, "text": "Found it", "interim": "2026-12-20T10:00:05.000Z"});
    assert_eq!(applied(&mut reply, &mut places, interim), Applied::Told);
    assert_eq!(
        reply["interim"],
        json!([{"id": "said", "at": "2026-12-20T10:00:05.000Z"}])
    );
}

#[test]
fn reasoning_usage_and_waits_follow_their_revisions() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    let reasoning = |revision: u64, said: &str| json!({"kind": "reasoning", "id": "r1", "revision": revision, "text": said, "truncated": false});
    applied(&mut reply, &mut places, reasoning(1, "Think"));
    applied(&mut reply, &mut places, reasoning(2, "Thinking"));
    assert_eq!(
        applied(&mut reply, &mut places, reasoning(1, "Think")),
        Applied::Nothing
    );
    // The window's schema refuses reasoning without text.
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "reasoning", "id": "r2", "revision": 1, "text": "", "truncated": false})
        ),
        Applied::Nothing
    );
    assert_eq!(
        reply["blocks"],
        json!([{"type": "reasoning", "id": "r1", "revision": 2, "text": "Thinking", "truncated": false}])
    );
    let usage = |revision: u64, input: u64| json!({"kind": "usage", "input": input, "output": 3, "cachedInput": null, "reasoningOutput": null, "contextInput": input, "contextWindow": 200000, "costUsd": 0.01, "model": "claude-sonnet-5-5", "revision": revision});
    applied(&mut reply, &mut places, usage(2, 100));
    assert_eq!(
        applied(&mut reply, &mut places, usage(1, 50)),
        Applied::Nothing
    );
    assert_eq!(reply["usage"]["input"], 100);
    assert_eq!(reply["usage"]["revision"], 2);
    assert!(reply["usage"].get("kind").is_none());
    applied(
        &mut reply,
        &mut places,
        json!({"kind": "backgroundwait", "wait": 2}),
    );
    assert_eq!(reply["backgroundWait"], 2);
    applied(
        &mut reply,
        &mut places,
        json!({"kind": "backgroundwait", "wait": null}),
    );
    assert!(reply.get("backgroundWait").is_none());
}

#[test]
fn a_compaction_and_a_steer_take_their_place_in_the_work() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    applied(
        &mut reply,
        &mut places,
        json!({"kind": "activity", "text": "Working"}),
    );
    applied(
        &mut reply,
        &mut places,
        json!({"kind": "usage", "input": 9, "output": 1, "cachedInput": null, "reasoningOutput": null, "contextInput": 9000, "contextWindow": null, "costUsd": null, "model": null, "revision": 1}),
    );
    let compaction = json!({"id": "k1", "revision": 1, "status": "complete", "trigger": "auto", "usageRevision": 1});
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "compaction", "compaction": compaction})
        ),
        Applied::AtOnce
    );
    assert_eq!(reply["compactions"][0]["after"], 1);
    assert_eq!(reply["usage"]["contextInput"], Value::Null);
    const STEER: &str = "f0000000-0000-4000-8000-0000000000f1";
    let steer = json!({"id": STEER, "runId": RUN, "sequence": 1, "text": "Also this"});
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "steering", "steering": steer.clone(), "at": "2026-12-20T10:00:09.000Z"})
        ),
        Applied::AtOnce
    );
    assert_eq!(
        reply["steeringPlaces"],
        json!([{"id": STEER, "after": 1, "at": "2026-12-20T10:00:09.000Z"}])
    );
    // One its user wrote on the page of a sub-agent keeps which that is.
    const OF_ONE: &str = "f0000000-0000-4000-8000-0000000000f3";
    let about = json!({"id": "claude:launch", "name": "Read the tides", "agentId": "a1"});
    let of_one = json!({"id": OF_ONE, "runId": RUN, "sequence": 2, "text": "The ebb too"});
    let event = json!({"kind": "steering", "steering": of_one, "about": about});
    assert_eq!(applied(&mut reply, &mut places, event), Applied::AtOnce);
    assert_eq!(reply["steeringPlaces"][1]["about"], about);
    // Another run's receipt is not this reply's, nor one the window's schema refuses.
    let mut stray = steer.clone();
    stray["id"] = json!("f0000000-0000-4000-8000-0000000000f2");
    stray["runId"] = json!("e0000000-0000-4000-8000-000000000000");
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "steering", "steering": stray})
        ),
        Applied::Nothing
    );
    let mut extra = steer;
    extra["status"] = json!("accepted");
    assert_eq!(
        applied(
            &mut reply,
            &mut places,
            json!({"kind": "steering", "steering": extra})
        ),
        Applied::Nothing
    );
    assert_eq!(reply["steering"].as_array().unwrap().len(), 2);
}

#[test]
fn the_end_records_its_status_its_time_and_no_wait() {
    let mut reply = message(placeholder());
    reply.insert("backgroundWait".into(), json!(3));
    reply.insert("resting".into(), json!({"revision": 2}));
    end(&mut reply, &Ok("complete".into()), 4200);
    assert_eq!(reply["status"], "complete");
    assert_eq!(reply["durationMs"], 4200);
    assert!(reply.get("backgroundWait").is_none() && reply.get("resting").is_none());
    // A reading of the account tells how long the reply ran.
    let mut timed = message(placeholder());
    timed.insert(
        "accountUsage".into(),
        json!({"runId": RUN, "runDurationMs": 3900}),
    );
    end(&mut timed, &Err("The provider failed".into()), 4200);
    assert_eq!(timed["status"], "error");
    assert_eq!(timed["error"], "The provider failed");
    assert_eq!(timed["durationMs"], 3900);
}

#[tokio::test]
async fn a_reply_is_saved_in_full_without_a_window() {
    let (_dir, app) = app();
    save(
        &app,
        vec![chat(CHAT, vec![user(), placeholder()]), chat(OTHER, vec![])],
    );
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).expect("the app records the reply");
    for event in [
        RunEvent::Activity {
            text: "Starting the provider CLI".into(),
        },
        RunEvent::Reasoning {
            id: "r1".into(),
            revision: 1,
            text: "Looking at the files".into(),
            truncated: false,
        },
        RunEvent::Progress {
            id: "p1".into(),
            revision: 1,
            text: "Reading".into(),
        },
        RunEvent::Text {
            text: "The answer".into(),
        },
        RunEvent::Text {
            text: "The answer, whole.".into(),
        },
        RunEvent::BackgroundWait { wait: Some(1) },
    ] {
        feed.send(event).unwrap();
    }
    record.take(
        json!({"kind": "tool", "tool": tool("t1", 1, "running", 0)}),
        false,
    );
    record.take(
        json!({"kind": "tool", "tool": tool("t1", 2, "complete", 800)}),
        false,
    );
    record.end(&Ok("complete".into())).await;
    let reply = saved_reply(&app);
    assert_eq!(reply["status"], "complete");
    assert_eq!(
        reply["modelName"], "Sonnet",
        "the window's placeholder stays"
    );
    assert!(reply["durationMs"].as_u64().is_some());
    assert!(reply.get("backgroundWait").is_none());
    let kinds: Vec<_> = reply["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| {
            block["tool"]["status"]
                .as_str()
                .or(block["text"].as_str())
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "Starting the provider CLI",
            "Looking at the files",
            "Reading",
            "The answer, whole.",
            "complete"
        ]
    );
    let saved = saved_chat(&app, CHAT);
    assert_ne!(saved["updatedAt"], "2026-12-20T10:00:00.000Z");
    assert_eq!(saved["messages"][0]["id"], USER);
    assert_eq!(saved_chat(&app, OTHER)["messages"], json!([]));
    // What it saved is what the window reads.
    assert_eq!(
        crate::relay_sync::schema::message_problem(&reply),
        None,
        "{reply}"
    );
}

fn asked(order: &[&str], changes: Vec<Value>) -> Asked {
    Asked {
        index: json!({"version": 3, "preferences": {}}),
        order: order.iter().map(|id| id.to_string()).collect(),
        changes: changes
            .iter()
            .map(|change| serde_json::value::to_raw_value(change).unwrap())
            .collect(),
        staged: None,
        adopted: Vec::new(),
        adopted_meta: None,
    }
}

fn change(app: &App, order: &[&str], changes: Vec<Value>) {
    let records = app.state::<Records>();
    crate::with_workspace(app, |root, held| {
        crate::chats::change(root, held, asked(order, changes), None, Some(&records))
    })
    .unwrap();
}

#[tokio::test]
async fn a_reply_whose_message_comes_later_is_recorded_once_the_chat_holds_it() {
    let (_dir, app) = app();
    // A message that takes over a reply joins its chat once the reply has begun.
    save(&app, vec![chat(CHAT, vec![user()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    feed.send(RunEvent::Text {
        text: "Early".into(),
    })
    .unwrap();
    // The window adds the message as it holds it.
    change(
        &app,
        &[CHAT],
        vec![json!({"id": CHAT, "messages": [USER, REPLY], "put": [placeholder()]})],
    );
    assert_eq!(
        saved_reply(&app)["blocks"],
        json!([{"type": "markdown", "text": "Early"}]),
        "what came before it is applied to it"
    );
    feed.send(RunEvent::Text {
        text: "Early and late".into(),
    })
    .unwrap();
    record.end(&Ok("complete".into())).await;
    let reply = saved_reply(&app);
    assert_eq!(reply["blocks"][0]["text"], "Early and late");
    assert_eq!(reply["status"], "complete");
}

#[tokio::test]
async fn a_window_s_copy_of_a_reply_takes_nothing_from_the_record() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    feed.send(RunEvent::Text {
        text: "Recorded".into(),
    })
    .unwrap();
    record.take(
        json!({"kind": "tool", "tool": tool("t1", 1, "complete", 10)}),
        false,
    );
    // A window renames the chat and sends it whole, with the reply as it last held it.
    let mut stale = chat(CHAT, vec![user(), placeholder()]);
    stale["title"] = json!("Renamed");
    change(&app, &[CHAT], vec![json!({"id": CHAT, "whole": stale})]);
    let saved = saved_chat(&app, CHAT);
    assert_eq!(saved["title"], "Renamed");
    let reply = &saved["messages"][1];
    assert_eq!(reply["blocks"].as_array().unwrap().len(), 2);
    record.end(&Ok("complete".into())).await;
    // After its end, a window's copy with a choice of its own, and missing a call, is merged with
    // what the app saved.
    let mut copy = saved_reply(&app);
    copy["blocks"] = json!([{"type": "markdown", "text": "Recorded"}]);
    copy["autoContinue"] = json!({"off": true, "changedAt": "2026-12-20T10:01:00.000Z"});
    copy["durationMs"] = json!(1);
    change(&app, &[CHAT], vec![json!({"id": CHAT, "put": [copy]})]);
    let reply = saved_reply(&app);
    assert_eq!(reply["autoContinue"]["off"], true);
    assert_eq!(reply["blocks"].as_array().unwrap().len(), 2, "{reply}");
    assert!(reply["durationMs"].as_u64().unwrap() >= 1);
}

#[tokio::test]
async fn a_window_reading_the_chats_goes_on_past_a_reply_s_save() {
    let (_dir, app) = app();
    save(
        &app,
        vec![chat(CHAT, vec![user(), placeholder()]), chat(OTHER, vec![])],
    );
    let read = crate::with_workspace(&app, |root, held| {
        Ok(match workspace_file::open(root, held)? {
            Some(crate::parts::Opened::Parts { read, .. }) => read,
            _ => panic!("the workspace opens in parts"),
        })
    })
    .unwrap();
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    feed.send(RunEvent::Text {
        text: "Saved meanwhile".into(),
    })
    .unwrap();
    record.end(&Ok("complete".into())).await;
    let bytes = crate::with_workspace(&app, |root, held| {
        workspace_file::read_chats(root, held, read, &[CHAT.into(), OTHER.into()])
    })
    .expect("the read goes on");
    let chats: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        chats[0]["messages"][1]["blocks"][0]["text"],
        "Saved meanwhile"
    );
    assert_eq!(chats[1]["id"], OTHER);
}

#[tokio::test]
async fn background_work_that_reports_after_the_end_goes_into_its_reply() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    record.take(
        json!({"kind": "tool", "tool": tool("bg", 1, "running", 0)}),
        false,
    );
    record.end(&Ok("complete".into())).await;
    outcome(
        &app,
        CHAT,
        RUN,
        json!({"kind": "tool", "tool": tool("bg", 2, "complete", 60_000)}),
    );
    // Saved at once, on the app's own time.
    for _ in 0..200 {
        if saved_reply(&app)["blocks"][0]["tool"]["status"] == "complete" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(saved_reply(&app)["blocks"][0]["tool"]["status"], "complete");
    assert_eq!(saved_reply(&app)["status"], "complete");
}

/// The record of a reply's sub-agents, whose first was written to: `told` is what of that it has.
fn agents(revision: u64, told: Value) -> Value {
    let mut group = tool("claude:agents", revision, "complete", 0);
    group["category"] = "agent".into();
    group["agents"] = json!([
        {"id": "call", "agentId": "task", "name": "Reader", "status": "cancelled", "told": told},
        {"id": "other", "name": "Writer", "status": "complete"}
    ]);
    json!({"kind": "tool", "tool": group})
}

fn image(id: &str) -> Value {
    json!({
        "id": format!("{}-{}-4{}-8{}-{}", id.repeat(8), id.repeat(4), id.repeat(3), id.repeat(3), id.repeat(12)),
        "name": "shot.png", "mediaType": "image/png", "hash": id.repeat(64), "bytes": 3
    })
}

#[test]
fn the_images_shown_to_a_sub_agent_are_the_replys_own() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    let told = |more: bool| {
        let mut told = vec![json!({"id": "one", "text": "Look", "images": [image("a")]})];
        if more {
            told.push(json!({"id": "two", "text": "And", "images": [image("b"), image("a")]}));
        }
        Value::Array(told)
    };
    applied(&mut reply, &mut places, agents(1, told(false)));
    assert_eq!(reply["images"], json!([image("a")]));
    applied(&mut reply, &mut places, agents(2, told(true)));
    assert_eq!(reply["images"], json!([image("a"), image("b")]));
    assert_eq!(reply["blocks"][0]["tool"]["agents"][0]["told"], told(true));
}

#[tokio::test]
async fn what_a_sub_agent_never_read_is_taken_out_of_the_reply_that_ended() {
    let (_dir, app) = app();
    let mut reply = placeholder();
    let unread = json!({"id": "one", "text": "Too late"});
    let read = json!({"id": "two", "text": "Read", "after": 2, "said": 1});
    let mut event = agents(7, json!([read, unread]));
    let mut group = message(event["tool"].take());
    group.insert("name".into(), "Sub-agents".into());
    reply["blocks"] =
        json!([{"type": "activity", "text": "Sub-agents", "tool": group, "order": 0}]);
    reply["status"] = "complete".into();
    save(&app, vec![chat(CHAT, vec![user(), reply])]);
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = heard.clone();
    let _listens = app.listen(Arc::new(move |name: &str, payload: &RawValue| {
        if name == crate::background_work::EVENT {
            lock(&sink).push(serde_json::from_str(payload.get()).unwrap());
        }
        Ok(())
    }));
    let told = |app: &App| saved_reply(app)["blocks"][0]["tool"]["agents"][0]["told"].clone();
    // Only what it has not read, and where it is.
    let refused = takes_back(&app, CHAT, RUN, "two").await;
    assert_eq!(refused.unwrap_err(), "It has read this already.");
    let refused = takes_back(&app, CHAT, OTHER, "one").await;
    assert_eq!(refused.unwrap_err(), "This sub-agent no longer runs.");
    let refused = takes_back(&app, CHAT, RUN, "three").await;
    assert_eq!(refused.unwrap_err(), "This was taken back already.");
    assert_eq!(told(&app).as_array().unwrap().len(), 2);
    // As its window asks, which knows no reply that runs, and the sub-agent by what a later reply says of it.
    let back = crate::background_work::tells::take_back(&app, CHAT, RUN, "later", "one");
    back.await.unwrap();
    for _ in 0..200 {
        if told(&app).as_array().is_some_and(|told| told.len() == 1) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(told(&app), json!([read]));
    // Whoever had it back before is told apart from whoever comes too late: the words are elsewhere already.
    let refused = takes_back(&app, CHAT, RUN, "one").await;
    assert_eq!(refused.unwrap_err(), "This was taken back already.");
    let heard = lock(&heard);
    assert_eq!((heard.len(), &heard[0]["runId"]), (1, &json!(RUN)));
    assert_eq!(heard[0]["tool"]["revision"], 8);
}

/// What was written to a sub-agent, and that it read it, is saved at once, for nothing else holds it. The rest of
/// what sub-agents do streams.
#[test]
fn what_becomes_of_what_a_user_wrote_to_a_sub_agent_is_saved_at_once() {
    let mut reply = message(placeholder());
    let mut places = Places::default();
    let words = json!({"id": "one", "text": "Look"});
    let read = json!({"id": "one", "text": "Look", "after": 2, "said": 1});
    let mut revision = 0;
    let mut told = |told: Value, status: &str| {
        revision += 1;
        let mut event = agents(revision, told);
        event["tool"]["agents"][1]["status"] = status.into();
        applied(&mut reply, &mut places, event)
    };
    assert_eq!(told(json!([]), "running"), Applied::Streamed);
    assert_eq!(told(json!([words]), "running"), Applied::AtOnce);
    assert_eq!(told(json!([words]), "complete"), Applied::Streamed);
    assert_eq!(told(json!([read]), "complete"), Applied::AtOnce);
    assert_eq!(told(json!([read, words]), "complete"), Applied::AtOnce);
    assert_eq!(told(json!([read]), "complete"), Applied::AtOnce);
    assert_eq!(told(json!([read]), "running"), Applied::Streamed);
}

#[tokio::test]
async fn two_taken_back_at_once_are_both_gone() {
    let (_dir, app) = app();
    let mut reply = placeholder();
    let ids = ["one", "two", "three", "four"];
    let told = ids.map(|id| json!({"id": id, "text": "Too late"}));
    let mut group = message(agents(7, json!(told))["tool"].take());
    group.insert("name".into(), "Sub-agents".into());
    reply["blocks"] =
        json!([{"type": "activity", "text": "Sub-agents", "tool": group, "order": 0}]);
    reply["status"] = "complete".into();
    save(&app, vec![chat(CHAT, vec![user(), reply])]);
    let back = |id: &'static str| takes_back(&app, CHAT, RUN, id);
    let (one, two, three) = tokio::join!(back("one"), back("two"), back("four"));
    assert_eq!((one, two, three), (Ok(()), Ok(()), Ok(())));
    let agent = &saved_reply(&app)["blocks"][0]["tool"]["agents"][0];
    assert_eq!(agent["told"], json!([{"id": "three", "text": "Too late"}]));
}

/// What the reply recorded last may still wait to be saved as one takes something back.
#[tokio::test]
async fn what_is_taken_back_need_not_be_saved_yet() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let record = app.state::<Records>().open(&app, CHAT, RUN);
    let agents = |revision: u64, told: Value| {
        let mut event = agents(revision, told);
        event["tool"]["name"] = "Sub-agents".into();
        event
    };
    record.take(agents(1, json!([])), false);
    record.save().await;
    record.take(agents(2, json!([{"id": "one", "text": "Too late"}])), false);
    takes_back(&app, CHAT, RUN, "one").await.unwrap();
    record.save().await;
    let agent = &saved_reply(&app)["blocks"][0]["tool"]["agents"][0];
    assert!(agent.get("told").is_none(), "{agent}");
}

/// A running reply whose agent started the sub-agent `reader`, as its runner has it.
struct Runs {
    app: App,
    record: Arc<Record>,
    watch: Arc<crate::background_work::Watch>,
    own: crate::protocol::activity::ToolDecoder,
}

impl Runs {
    async fn begun(app: &App) -> Self {
        use crate::background_work::{Registry, Watch};
        let watch = Watch::new(CHAT, Box::new(|_| {}));
        app.state::<Registry>().register(&watch);
        watch.follow(RUN);
        let mut runs = Self {
            app: app.clone(),
            record: app.state::<Records>().open(app, CHAT, RUN),
            watch,
            own: Default::default(),
        };
        for line in [
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
                {"type":"tool_use","id":"read","name":"Agent","input":{"description":"Reader","prompt":"Read it"}}]}}),
            json!({"type":"system","subtype":"task_started","task_id":"reader","tool_use_id":"read",
                "task_type":"local_agent","description":"Reader","is_backgrounded":false}),
        ] {
            runs.watch.observe(&line.to_string());
            let tools = runs.own.decode("claude", &line);
            runs.records(tools);
        }
        runs.record.save().await;
        runs
    }

    fn records(&self, tools: Vec<crate::protocol::activity::ToolActivity>) {
        for tool in tools {
            self.record.event(&RunEvent::Tool {
                tool: Box::new(tool),
            });
        }
    }

    /// Writes `text` to the sub-agent, which its runner takes, records and answers.
    async fn tells(&mut self, text: &str) -> Result<(), String> {
        use crate::background_work::tells;
        let words = json!({"id": uuid::Uuid::new_v4(), "text": text});
        let words = serde_json::from_value::<tells::Words>(words).unwrap();
        let app = self.app.clone();
        let (told, ()) = tokio::join!(tells::tell(&app, CHAT, "reader", words), async {
            let ask = self.watch.told().await;
            let mut done = self.watch.does(ask, &mut self.own);
            self.records(std::mem::take(&mut done.records));
            done.answers();
        });
        told
    }
}

/// The box lets go of what was written to a sub-agent as its writer hears that it arrived: it is saved by then,
/// however long that takes.
#[tokio::test]
async fn what_is_written_to_a_sub_agent_is_saved_before_its_writer_hears() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let mut runs = Runs::begun(&app).await;
    // Something else holds the workspace for a while.
    let (holds, held) = std::sync::mpsc::channel();
    let other = app.clone();
    let busy = std::thread::spawn(move || {
        crate::with_workspace(&other, |_, _| {
            holds.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            Ok(())
        })
    });
    held.recv().unwrap();
    runs.tells("Skip the tests").await.unwrap();
    let reply = saved_reply(&app);
    let told = &reply["blocks"][0]["tool"]["agents"][0]["told"];
    assert_eq!(told[0]["text"], "Skip the tests");
    busy.join().unwrap().unwrap();
}

/// Between two replies nobody is there to ask, and what waits with the CLI alone is taken back all the same.
#[tokio::test]
async fn what_is_taken_back_between_two_replies_reaches_nobody() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let mut runs = Runs::begun(&app).await;
    runs.tells("Skip the tests").await.unwrap();
    let agent = || saved_reply(&app)["blocks"][0]["tool"]["agents"][0].clone();
    let id = agent()["told"][0]["id"].clone();
    let hook = json!({"type":"control_request","request_id":"hook","request":{"subtype":"hook_callback",
        "callback_id":"studio-pc-messages","input":{"hook_event_name":"PostToolUse","agent_id":"reader"}}});
    let reads = |runs: &Runs| {
        let adds = runs.watch.hears(&hook, false, &Default::default());
        adds.alone(&hook).is_some()
    };
    assert!(reads(&runs));
    runs.watch.detach(RUN);
    let back = crate::background_work::tells::take_back;
    back(&app, CHAT, RUN, "reader", id.as_str().unwrap())
        .await
        .unwrap();
    runs.watch.follow("next");
    assert!(!reads(&runs));
    assert!(agent().get("told").is_none(), "{}", agent());
}

/// What another program has open can be read and not written.
#[cfg(windows)]
#[tokio::test]
async fn what_was_never_saved_is_not_said_to_be_taken_back() {
    use std::os::windows::fs::OpenOptionsExt;
    let (dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let record = app.state::<Records>().open(&app, CHAT, RUN);
    let agents = |revision: u64, told: Value| {
        let mut event = agents(revision, told);
        event["tool"]["name"] = "Sub-agents".into();
        event
    };
    record.take(agents(1, json!([])), false);
    assert!(record.save().await);
    let mut reads = std::fs::OpenOptions::new();
    let reads = reads.read(true).share_mode(1);
    // Neither what is added beside the chat nor the list that a chat written whole takes.
    let (file, _) = file_of(&app, CHAT);
    let added = dir.path().join("chat-additions").join(format!("{file}l"));
    let held = [dir.path().join("workspace.json"), added].map(|file| reads.open(file).unwrap());
    record.take(agents(2, json!([{"id": "one", "text": "Too late"}])), false);
    // Whoever has it in a box by then would lose it there.
    let refused = takes_back(&app, CHAT, RUN, "one").await;
    assert_eq!(refused.unwrap_err(), "This sub-agent no longer runs.");
    drop(held);
    assert_eq!(takes_back(&app, CHAT, RUN, "one").await, Ok(()));
}

#[tokio::test]
async fn a_save_says_whether_the_chat_has_all_of_the_reply() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let record = app.state::<Records>().open(&app, CHAT, RUN);
    assert!(record.is_kept().await, "nothing is new");
    let says = |text: &str| record.take(json!({"kind": "text", "text": text}), false);
    says("Done");
    assert!(record.save().await);
    says("Done, and more");
    says("Done");
    assert!(record.is_kept().await, "it has the same already");
    save(&app, vec![chat(CHAT, vec![user()])]);
    says("Done now");
    assert!(!record.is_kept().await, "it is gone from its chat");
}

/// What no chat has is not let go of: its writer hears so, though the sub-agent has the words.
#[tokio::test]
async fn whoever_writes_to_a_sub_agent_hears_where_that_was_not_saved() {
    let (dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let mut runs = Runs::begun(&app).await;
    let unsaved = Err("The sub-agent has this, but it could not be saved.".to_owned());
    // Its reply was taken out of the chat meanwhile.
    save(&app, vec![chat(CHAT, vec![user()])]);
    assert_eq!(runs.tells("Skip the tests").await, unsaved);
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    assert_eq!(runs.tells("And the docs").await, Ok(()));
    let told = |app: &App| {
        let told = &saved_reply(app)["blocks"][0]["tool"]["agents"][0]["told"];
        told.as_array().map_or(0, Vec::len)
    };
    // Once it is there again it has all of it.
    assert_eq!(told(&app), 2);
    // Nothing can be read or written.
    let list = dir.path().join("workspace.json");
    let whole = std::fs::read(&list).unwrap();
    std::fs::write(&list, "{").unwrap();
    assert_eq!(runs.tells("And be brief").await, unsaved);
    // What cannot be looked for is not said to be taken back, or whoever has it in a box would lose it there.
    let sent = serde_json::to_value(runs.own.records().last()).unwrap();
    let last = sent["agents"][0]["told"][2]["id"].clone();
    let refused = takes_back(&app, CHAT, RUN, last.as_str().unwrap()).await;
    assert_eq!(refused.unwrap_err(), "This sub-agent no longer runs.");
    std::fs::write(&list, whole).unwrap();
    assert!(runs.record.is_kept().await);
    assert_eq!(told(&app), 3);
}

#[tokio::test]
async fn an_end_the_disk_did_not_take_is_saved_once_it_does() {
    let (_dir, app) = app();
    app.manage(Full::default());
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 0, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    let full = |is: bool| {
        let full = app.state::<Full>();
        full.0.store(is, std::sync::atomic::Ordering::SeqCst);
    };
    full(true);
    feed.send(RunEvent::Text {
        text: "Two tests are left.".into(),
    })
    .unwrap();
    let stopping = crate::cut_off::stopping(&app, crate::cut_off::By::Quit);
    record.end(&Ok("cancelled".into())).await;
    drop(stopping);
    assert_eq!(saved_reply(&app)["status"], "running");
    // Until then the app says of it what no file does.
    let records = app.state::<Records>();
    assert!(records.keeps(RUN));
    assert_eq!(records.cut_off(RUN).unwrap()["by"], "quit");
    assert_eq!(records.save_ends().await, HashSet::from([RUN.to_owned()]));
    full(false);
    let until = Instant::now() + Duration::from_secs(20);
    while saved_reply(&app)["status"] == "running" {
        assert!(Instant::now() < until, "never saved");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let reply = saved_reply(&app);
    assert_eq!(reply["status"], "cancelled");
    assert_eq!(reply[crate::cut_off::MARK]["by"], "quit");
    assert_eq!(
        crate::relay_sync::json::message_text(&reply),
        "Two tests are left."
    );
    // Nothing keeps it any longer.
    while !lock(&records.late).is_empty() {
        assert!(Instant::now() < until, "never let go");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!records.keeps(RUN) && records.cut_off(RUN).is_none());
}

/// A Monitor of a chat whose agent had saved for a restart has its CLI begin a turn: the chat waits for its
/// user as before, and goes on only as they say.
#[tokio::test]
async fn a_turn_the_cli_begins_after_its_agent_saved_leaves_the_chat_waiting() {
    let mut saved = placeholder();
    saved["id"] = json!("c0000000-0000-4000-8000-0000000000c2");
    saved["runId"] = json!("d0000000-0000-4000-8000-0000000000d2");
    saved["status"] = json!("complete");
    saved[crate::cut_off::MARK] =
        json!({"at": "2026-12-20T10:00:00.000Z", "by": "computer", "saved": true});
    let mut cut = saved.clone();
    cut[crate::cut_off::MARK]["saved"].take();
    let mut asked = user();
    asked["id"] = json!("b0000000-0000-4000-8000-0000000000b2");
    let mut reports = asked.clone();
    reports["fromWork"] = json!({"kind": "monitor"});
    for (before, asked, waits) in [
        (&saved, &reports, true),
        // Its user goes on with words of their own.
        (&saved, &asked, false),
        (&cut, &reports, false),
    ] {
        let (_dir, app) = app();
        let messages = vec![user(), before.clone(), asked.clone(), placeholder()];
        save(&app, vec![chat(CHAT, messages)]);
        let feeds = Feeds::default();
        let feed = feeds.open(RUN, Some(CHAT.into()), false, 0, no_window());
        let record = start(&app, &request(), &feed).unwrap();
        record.end(&Ok("complete".into())).await;
        let mark = saved_reply(&app).get(crate::cut_off::MARK).cloned();
        // With when the work began that waits, by which the chats go on that it had started.
        let mut left = saved[crate::cut_off::MARK].clone();
        left["since"] = saved["createdAt"].clone();
        assert_eq!(mark, waits.then_some(left));
    }
}

/// A save that finds nothing new in its chat's file, as where a window saved the same, drops nothing of what
/// the reply came to in that moment.
#[tokio::test]
async fn an_end_that_comes_as_nothing_new_was_saved_is_not_lost() {
    // What there was is in the file, as by a save before this one, or a window's.
    for had in [Applied::Nothing, Applied::Streamed] {
        ends_as_nothing_new_is_saved(had).await;
    }
}

async fn ends_as_nothing_new_is_saved(had: Applied) {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 0, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    // It has the reply as its file does.
    record.save().await;
    lock(&record.state).dirty = had;
    let own = record.clone();
    let ends = move || {
        let mut state = lock(&own.state);
        end(state.message.as_mut().unwrap(), &Ok("complete".into()), 1);
        (state.dirty, state.ended_at) = (Applied::Told, Some(now()));
    };
    app.manage(Meanwhile(Mutex::new(Some(Box::new(ends)))));
    assert!(record.save().await);
    assert_eq!(saved_reply(&app)["status"], "running");
    assert!(record.save().await);
    assert_eq!(saved_reply(&app)["status"], "complete");
}

/// What the disk did not take may come into its file by another save, or be wanted by nobody any more.
#[tokio::test]
async fn an_end_that_nothing_is_left_to_save_of_is_kept_no_longer() {
    for now in ["saved", "taken back", "deleted"] {
        let (_dir, app) = app();
        app.manage(Full::default());
        save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
        let feeds = Feeds::default();
        let feed = feeds.open(RUN, Some(CHAT.into()), false, 0, no_window());
        let record = start(&app, &request(), &feed).unwrap();
        let full = |is: bool| {
            let full = app.state::<Full>();
            full.0.store(is, std::sync::atomic::Ordering::SeqCst);
        };
        record.save().await;
        full(true);
        record.end(&Ok("complete".into())).await;
        let records = app.state::<Records>();
        assert!(records.keeps(RUN));
        let chats = match now {
            "deleted" => vec![],
            "taken back" => vec![chat(CHAT, vec![user()])],
            // As a window that changes the chat saves it, with what the app holds of the reply.
            _ => {
                let text = saved_chat(&app, CHAT).to_string();
                let settled = records.settle(CHAT, &text, None).unwrap();
                vec![serde_json::from_str(&settled).unwrap()]
            }
        };
        save(&app, chats);
        full(false);
        assert!(records.save_ends().await.is_empty(), "{now}");
        assert!(!records.keeps(RUN));
    }
}

#[tokio::test]
async fn an_end_that_no_chat_holds_yet_is_kept_by_the_app() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 0, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    let records = app.state::<Records>();
    record.end(&Ok("complete".into())).await;
    assert!(records.keeps(RUN));
    assert_eq!(records.save_ends().await, HashSet::from([RUN.to_owned()]));
    // The chat comes with the reply, as the device that asked for it published it, to a disk that takes
    // nothing more for a moment.
    app.manage(Full::default());
    let full = app.state::<Full>();
    full.0.store(true, std::sync::atomic::Ordering::SeqCst);
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    records.arrived(&[CHAT.into()]);
    tokio::time::sleep(SAVE_AGAIN * 2).await;
    assert_eq!(saved_reply(&app)["status"], "running");
    full.0.store(false, std::sync::atomic::Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(20);
    while records.keeps(RUN) {
        assert!(Instant::now() < until, "never saved");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(saved_reply(&app)["status"], "complete");
}

/// How many bytes were written to the files below `folder` since the last look at them: all of one that is new
/// or was replaced, and the end of one that grew.
fn written_to(folder: &Path, seen: &mut HashMap<PathBuf, (u64, SystemTime)>) -> u64 {
    let mut bytes = 0;
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            bytes += written_to(&path, seen);
            continue;
        }
        let file = std::fs::metadata(&path).unwrap();
        let now = (file.len(), file.modified().unwrap());
        bytes += match seen.insert(path, now) {
            Some(before) if before == now => 0,
            Some((before, _)) if before < now.0 => now.0 - before,
            _ => now.0,
        };
    }
    bytes
}

/// The file a chat has of its own, and how many bytes were added to it since.
fn file_of(app: &App, id: &str) -> (String, u64) {
    let root = app.path().app_local_data_dir().unwrap();
    let Found::Listed(listed) = WORKSPACE.read(&root).unwrap() else {
        panic!("the workspace is a list");
    };
    let chat = listed.chats.iter().find(|chat| chat.id == id).unwrap();
    let own = std::fs::metadata(root.join("chats").join(chat.file())).unwrap();
    (chat.file().into(), chat.size() - own.len())
}

/// A chat with a long history, and the reply that runs in it.
fn long_chat() -> Value {
    let earlier = |n: u64| {
        let mut reply = placeholder();
        reply["id"] = json!(format!("c0000000-0000-4000-8000-{n:012}"));
        reply["runId"] = json!(format!("d0000000-0000-4000-8000-{n:012}"));
        reply["status"] = json!("complete");
        reply["blocks"] = json!([{"type": "markdown", "text": "What it said. ".repeat(3_000)}]);
        reply
    };
    let mut messages: Vec<Value> = (100..150).map(earlier).collect();
    messages.extend([user(), placeholder()]);
    chat(CHAT, messages)
}

/// Six chats at work wrote 1,027 MB in four minutes for the 0.07 MB that were new in them (1 January 2027):
/// each save of a reply wrote its chat whole, also where only the time of its running call had moved on.
#[tokio::test]
async fn a_running_reply_writes_what_is_new_in_it_and_its_chat_once_it_ends() {
    let (dir, app) = app();
    save(&app, vec![long_chat()]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    let whole = saved_chat(&app, CHAT).to_string().len() as u64;
    assert!(whole > 2_000_000);
    let mut seen = HashMap::new();
    written_to(dir.path(), &mut seen);
    let mut written = 0;
    for second in 1..=20 {
        record.take(
            json!({"kind": "tool", "tool": tool("t1", second, "running", second * 15_000)}),
            false,
        );
        record.save().await;
        written += written_to(dir.path(), &mut seen);
        let reply = saved_reply(&app);
        assert_eq!(reply["blocks"][0]["tool"]["elapsedMs"], second * 15_000);
    }
    assert!(
        written < 20_000,
        "{written} bytes for what 20 readings of a clock said, in a chat of {whole}"
    );
    record.end(&Ok("complete".into())).await;
    written += written_to(dir.path(), &mut seen);
    assert_eq!(saved_reply(&app)["status"], "complete");
    assert!(
        written < whole * 11 / 10,
        "{written} bytes for a whole reply, in a chat of {whole}"
    );
}

#[tokio::test]
async fn a_reply_that_a_crash_cut_off_has_what_it_came_to_until_its_last_save() {
    let (dir, app) = app();
    save(&app, vec![long_chat()]);
    let (file, _) = file_of(&app, CHAT);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    for (said, call) in [("One", "running"), ("One and two", "complete")] {
        feed.send(RunEvent::Text { text: said.into() }).unwrap();
        let revision = 1 + u64::from(call == "complete");
        record.take(
            json!({"kind": "tool", "tool": tool("t1", revision, call, 5)}),
            false,
        );
        record.save().await;
    }
    feed.send(RunEvent::Text {
        text: "Never saved".into(),
    })
    .unwrap();
    // The app is gone. The next one finds the chat's file as it was before the reply, which is what a
    // version that knows of no additions reads, and beside it what the reply came to.
    let next = App::headless(dir.path());
    crate::manage_states(&next);
    assert_eq!(file_of(&next, CHAT).0, file);
    let own = std::fs::read(dir.path().join("chats").join(&file)).unwrap();
    let own: Value = serde_json::from_slice(&own).unwrap();
    assert_eq!(own, long_chat());
    let reply = saved_reply(&next);
    assert_eq!(reply["blocks"][0]["text"], "One and two");
    assert_eq!(reply["blocks"][1]["tool"]["status"], "complete");
    // Whoever ends it there writes the chat whole.
    let mut stopped = reply.clone();
    stopped["status"] = json!("stopped");
    change(
        &next,
        &[CHAT],
        vec![json!({"id": CHAT, "put": [stopped.clone()]})],
    );
    assert_eq!(saved_reply(&next), stopped);
    let (now, added) = file_of(&next, CHAT);
    assert!(now != file && added == 0);
    assert_eq!(
        std::fs::read_dir(dir.path().join("chat-additions"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn work_that_outlives_its_reply_is_added_as_it_goes_and_its_outcome_written_whole() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    let agent = |revision: u64, status: &str, said: &str| {
        let mut agent = tool("sub", revision, status, 0);
        agent["category"] = json!("agent");
        agent["detail"] = json!(said);
        json!({"kind": "tool", "tool": agent})
    };
    record.take(agent(1, "running", "Looks"), false);
    record.end(&Ok("complete".into())).await;
    let (ended, added) = file_of(&app, CHAT);
    assert_eq!(added, 0, "the reply ended, so its chat is whole");
    let until = |what: &'static str, status: &'static str| {
        let app = app.clone();
        async move {
            for _ in 0..400 {
                let call = saved_reply(&app)["blocks"][0]["tool"].clone();
                if call["detail"] == what && call["status"] == status {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("{what} was never saved");
        }
    };
    outcome(&app, CHAT, RUN, agent(2, "running", "Found it"));
    until("Found it", "running").await;
    let (now, added) = file_of(&app, CHAT);
    assert!(now == ended && added > 0);
    // The app ends while that still goes on: what it leaves is whole.
    assert!(!crate::has_owned_work(&app) && !crate::can_go(&app));
    crate::release_owned_work(&app).await;
    assert!(crate::can_go(&app));
    let (whole, added) = file_of(&app, CHAT);
    assert!(whole != ended && added == 0);
    until("Found it", "running").await;
    outcome(&app, CHAT, RUN, agent(3, "running", "Mends it"));
    until("Mends it", "running").await;
    outcome(&app, CHAT, RUN, agent(4, "complete", "Mended"));
    until("Mended", "complete").await;
    let (now, added) = file_of(&app, CHAT);
    assert!(now != whole && added == 0);
    assert_eq!(saved_reply(&app)["status"], "complete");
}

#[tokio::test]
async fn a_reply_goes_on_over_what_else_changes_its_chat() {
    let (_dir, app) = app();
    let mut waiting = placeholder();
    waiting["id"] = json!("c0000000-0000-4000-8000-0000000000c2");
    waiting["runId"] = json!("d0000000-0000-4000-8000-0000000000d2");
    save(
        &app,
        vec![chat(CHAT, vec![user(), waiting.clone(), placeholder()])],
    );
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    // One that waits for its background work runs in the same chat.
    let mut other = request();
    other.run_id = "d0000000-0000-4000-8000-0000000000d2".into();
    let feed = feeds.open(&other.run_id, Some(CHAT.into()), false, 1, no_window());
    let beside = start(&app, &other, &feed).unwrap();
    let says = |record: &Arc<Record>, text: &str| {
        record.take(json!({"kind": "text", "text": text}), false)
    };
    let said = |at: usize| saved_chat(&app, CHAT)["messages"][at]["blocks"][0]["text"].clone();
    says(&record, "One");
    record.save().await;
    says(&beside, "Beside");
    beside.save().await;
    assert_eq!((said(1), said(2)), (json!("Beside"), json!("One")));
    let (file, _) = file_of(&app, CHAT);
    // Its user gives the chat another name.
    let mut head = chat(CHAT, vec![]);
    head["title"] = json!("Renamed");
    change(&app, &[CHAT], vec![json!({"id": CHAT, "head": head})]);
    let (renamed, added) = file_of(&app, CHAT);
    assert!(renamed != file && added == 0);
    assert_eq!((said(1), said(2)), (json!("Beside"), json!("One")));
    says(&record, "One and two");
    record.save().await;
    says(&beside, "Beside it");
    beside.save().await;
    assert_eq!(
        (said(1), said(2)),
        (json!("Beside it"), json!("One and two"))
    );
    // One ends, which writes the other along.
    beside.end(&Ok("complete".into())).await;
    assert_eq!(file_of(&app, CHAT).1, 0);
    assert_eq!(
        (said(1), said(2)),
        (json!("Beside it"), json!("One and two"))
    );
    says(&record, "One, two and three");
    record.save().await;
    assert_eq!(said(2), "One, two and three");
    assert_eq!(saved_chat(&app, CHAT)["title"], "Renamed");
    // Its user takes the reply back: nothing brings it back again.
    change(
        &app,
        &[CHAT],
        vec![json!({"id": CHAT, "messages": [USER, waiting["id"]]})],
    );
    says(&record, "Gone");
    record.save().await;
    record.end(&Ok("complete".into())).await;
    assert_eq!(
        saved_chat(&app, CHAT)["messages"].as_array().unwrap().len(),
        2
    );
}

/// Whatever a reply reports, and whoever else changes its chat meanwhile: each save leaves all of it, and
/// the same as the rules make of the events.
#[tokio::test]
async fn a_chat_has_all_its_reply_came_to_after_each_save() {
    let (_dir, app) = app();
    save(&app, vec![chat(CHAT, vec![user(), placeholder()])]);
    let feeds = Feeds::default();
    let feed = feeds.open(RUN, Some(CHAT.into()), false, 1, no_window());
    let record = start(&app, &request(), &feed).unwrap();
    let mut told = message(placeholder());
    let mut places = Places::default();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let (mut answer, mut files, mut whole) = (String::new(), HashMap::new(), 0);
    for step in 0..1_500u64 {
        let (id, revision) = (next(40), step + 1);
        let event = match next(7) {
            0 | 1 => {
                let status = if next(4) == 0 { "complete" } else { "running" };
                let mut call = tool(&format!("t{id}"), revision, status, step * 10);
                if id < 5 {
                    // A sub-agent's group grows by what its agents do.
                    call["category"] = json!("agent");
                    let work = (0..revision / 50).map(|n| format!("Step {n} of {id}"));
                    call["facts"] = work
                        .map(|text| json!({"label": "Did", "value": text}))
                        .collect();
                }
                json!({"kind": "tool", "tool": call})
            }
            2 => {
                json!({"kind": "progress", "id": format!("p{id}"), "revision": revision, "text": format!("Comment {id} at {step}")})
            }
            3 => {
                json!({"kind": "reasoning", "id": format!("r{id}"), "revision": revision, "text": "Thinks é ".repeat(1 + id as usize), "truncated": false})
            }
            4 => json!({"kind": "backgroundwait", "wait": next(3)}),
            5 => {
                if next(30) == 0 {
                    answer.clear();
                } else {
                    answer.push_str(" and 😀 more");
                }
                json!({"kind": "text", "text": answer})
            }
            _ => {
                json!({"kind": "usage", "input": step, "output": 1, "cachedInput": null, "reasoningOutput": null, "contextInput": step, "contextWindow": null, "costUsd": 0.1 * step as f64, "model": null, "revision": step})
            }
        };
        apply(&mut told, &mut places, &event);
        record.take(event, false);
        if next(60) == 0 {
            let mut head = chat(CHAT, vec![]);
            head["title"] = json!(format!("Title {step}"));
            change(&app, &[CHAT], vec![json!({"id": CHAT, "head": head})]);
        }
        if next(3) == 0 {
            record.save().await;
            assert_eq!(
                saved_reply(&app),
                Value::Object(told.clone()),
                "step {step}"
            );
            let (file, added) = file_of(&app, CHAT);
            *files.entry(file).or_insert(0) += 1;
            whole += u64::from(added == 0);
        }
    }
    // Most of these saves wrote no file of the chat.
    let saves: u64 = files.values().sum();
    assert!(
        saves > 400 && files.len() < 60 && whole < 30,
        "{saves} {} {whole}",
        files.len()
    );
    record.end(&Ok("complete".into())).await;
    let reply = saved_reply(&app);
    assert_eq!(
        (&reply["blocks"], &reply["status"]),
        (&told["blocks"], &json!("complete"))
    );
    assert_eq!(file_of(&app, CHAT).1, 0);
}

#[test]
fn streamed_changes_wait_the_pace_the_window_saved_at() {
    let mut state = State::default();
    let now = Instant::now();
    assert!(
        state.due(Applied::Streamed) <= Instant::now(),
        "the first save is at once"
    );
    state.saved_at = Some(now);
    state.save_ms = 10;
    state.save_bytes = 100_000;
    assert_eq!(
        state.due(Applied::Streamed),
        now + Duration::from_millis(1_000)
    );
    assert_eq!(state.due(Applied::Clock), now + QUIET);
    // A large chat that is slow to write waits longer, up to 15 seconds.
    state.save_bytes = 5_120_000;
    assert_eq!(
        state.due(Applied::Streamed),
        now + Duration::from_millis(10_000)
    );
    state.save_ms = 1_000;
    assert_eq!(
        state.due(Applied::Streamed),
        now + Duration::from_millis(15_000)
    );
}

#[test]
fn a_long_reply_finds_each_block_as_a_fresh_index_does() {
    // A reply of thousands of calls, comments, notes and reasoning, each reported again at later
    // revisions and out of order, applied with the index kept from event to event and with one
    // made afresh for each event, which reads every block.
    let mut kept = message(placeholder());
    let mut fresh = message(placeholder());
    let mut places = Places::default();
    let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
    let mut next = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    for step in 0..6_000u64 {
        let id = next(1_000);
        let revision = next(5) + 1;
        let event = match next(6) {
            0 => {
                json!({"kind": "tool", "tool": tool(&format!("t{id}"), revision, if revision > 3 { "complete" } else { "running" }, revision * 100)})
            }
            1 => {
                json!({"kind": "progress", "id": format!("p{id}"), "revision": revision, "text": format!("Comment {id} at {revision}")})
            }
            2 => json!({"kind": "activity", "text": format!("Note {}", id % 50)}),
            3 => {
                json!({"kind": "reasoning", "id": format!("r{id}"), "revision": revision, "text": format!("Thought {id}"), "truncated": false})
            }
            4 => {
                json!({"kind": "text", "text": if step % 97 == 0 { String::new() } else { format!("Answer {step}") }})
            }
            _ => {
                json!({"kind": "usage", "input": step, "output": 1, "cachedInput": null, "reasoningOutput": null, "contextInput": step, "contextWindow": null, "costUsd": null, "model": null, "revision": step})
            }
        };
        let one = apply(&mut kept, &mut places, &event);
        let other = apply(&mut fresh, &mut Places::default(), &event);
        assert_eq!(one, other, "step {step}");
    }
    assert_eq!(Value::Object(kept.clone()), Value::Object(fresh));
    assert!(kept["blocks"].as_array().unwrap().len() > 1_500);
}

#[tokio::test]
async fn a_turn_the_cli_began_by_itself_joins_its_chat_and_is_recorded_without_a_window() {
    use crate::peer_replies::{Begun, PeerTurn, TurnIds};
    const TURN: &str = "e0000000-0000-4000-8000-0000000000e1";
    const SENT: &str = "e0000000-0000-4000-8000-0000000000e2";
    const ANSWER: &str = "e0000000-0000-4000-8000-0000000000e3";
    let (_dir, app) = app();
    let mut earlier = placeholder();
    earlier["status"] = json!("complete");
    earlier["executionLabel"] = json!("This computer · CLI login");
    let mut rewound = user();
    rewound["id"] = json!("b0000000-0000-4000-8000-0000000000b2");
    let mut archived = chat(CHAT, vec![user(), earlier]);
    archived["archived"] = json!(true);
    archived["rewind"] = json!({"removed": [rewound], "createdAt": "2026-12-20T10:00:01.000Z"});
    save(&app, vec![archived]);
    let begun = Begun::Peer(PeerTurn {
        // Not one of this computer's chats, as an id the window would not keep.
        chat_id: Some("socket-7".into()),
        name: "Fix the build".into(),
        text: "The build is green.".into(),
        at: 1_797_772_800_000,
        ids: TurnIds {
            message_id: SENT.into(),
            reply_id: ANSWER.into(),
        },
    });
    add_turn(&app, CHAT, TURN, &begun).await;
    // A window that added them first, or a second call, adds nothing.
    add_turn(&app, CHAT, TURN, &begun).await;
    let saved = saved_chat(&app, CHAT);
    let messages = saved["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 4);
    assert_eq!(
        messages[2],
        json!({
            "id": SENT,
            "role": "user",
            "fromChat": {"name": "Fix the build"},
            "blocks": [{"type": "markdown", "text": "The build is green."}],
            "status": "complete",
            "createdAt": "2026-12-20T13:20:00.000Z"
        })
    );
    assert_eq!(messages[3]["id"], ANSWER);
    assert_eq!(messages[3]["runId"], TURN);
    assert_eq!(messages[3]["status"], "running");
    assert_eq!(messages[3]["settings"], settings());
    assert_eq!(messages[3]["modelName"], "Sonnet");
    assert_eq!(messages[3]["executionLabel"], "This computer · CLI login");
    assert_eq!(saved["archived"], false);
    assert!(saved.get("rewind").is_none());
    assert_eq!(saved["updatedAt"], "2026-12-20T13:20:00.000Z");
    // Its reply goes into it with no window following.
    let feeds = Feeds::default();
    let feed = feeds.open_unfollowed(TURN, CHAT.into(), begun.clone());
    let mut asked = request();
    asked.run_id = TURN.into();
    let record = start(&app, &asked, &feed).unwrap();
    feed.send(RunEvent::Text {
        text: "Thanks, merging.".into(),
    })
    .unwrap();
    record.end(&Ok("complete".into())).await;
    let reply = &saved_chat(&app, CHAT)["messages"][3];
    assert_eq!(reply["status"], "complete");
    assert_eq!(
        reply["blocks"],
        json!([{"type": "markdown", "text": "Thanks, merging."}])
    );
}

/// Opt-in: the last reply of each chat of a copy of the app's data, `CHATS_REAL`, runs once more, step by
/// step to what it came to. After each the chat is what it would be if it had been written whole. Tells
/// sizes and counts, and nothing a chat says.
#[test]
#[ignore = "Opt-in: takes a copy of the app's data folder (CHATS_REAL)."]
fn the_last_reply_of_every_real_chat_runs_once_more() {
    let real = PathBuf::from(std::env::var("CHATS_REAL").expect("CHATS_REAL names the copy"));
    let Found::Listed(listed) = WORKSPACE.read(&real).unwrap() else {
        panic!("the workspace is a list");
    };
    let run_again = |entry: &crate::chat_files::Entry| -> Option<[u64; 4]> {
        let text = WORKSPACE.text(&real, entry).unwrap();
        let end: Value = serde_json::from_str(&text).unwrap();
        let messages = end["messages"].as_array()?;
        let is = |message: &Value| message["role"] == "assistant" && message["runId"].is_string();
        let at = messages.iter().rposition(is)?;
        let run = messages[at]["runId"].as_str()?.to_owned();
        let last = message(messages[at].clone());
        let blocks = last["blocks"].as_array()?.clone();
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), workspace_file::Held::default());
        let id = entry.id.clone();
        // How the reply stood with this many of its blocks: the last of them still at work.
        let state = |count: usize, step: u64| {
            let mut now = last.clone();
            let mut blocks = blocks[..count].to_vec();
            if let Some(Value::Object(block)) = blocks.last_mut() {
                if let Some(Value::Object(tool)) = block.get_mut("tool") {
                    tool.insert("status".into(), "running".into());
                    tool.insert("elapsedMs".into(), (step * 15_000).into());
                } else if let Some(Value::String(text)) = block.get_mut("text") {
                    *text = text.chars().take(text.chars().count() / 2).collect();
                }
            }
            now.insert("blocks".into(), blocks.into());
            now.insert("status".into(), "running".into());
            if count < 3 {
                for later in ["usage", "fileChanges", "plan", "accountUsage", "timeSpent"] {
                    now.remove(later);
                }
            }
            now
        };
        let with = |now: &Map<String, Value>| {
            let now = serde_json::to_string(now).unwrap();
            with_reply(&text, &run, &now, None).unwrap()
        };
        let mut began = state(0, 0);
        began.insert("blocks".into(), json!([]));
        let chat: Value = serde_json::from_str(&with(&began)).unwrap();
        workspace_file::save_whole(
            root,
            &mut held,
            json!({"version": 3, "preferences": {}, "conversations": [chat]}),
        )
        .unwrap();
        let counts = (1..=8).map(|part| blocks.len() * part / 8);
        let steps = counts.chain([blocks.len(), blocks.len()]);
        let (mut saves, mut added, mut whole) = (0, 0, 0);
        for (step, count) in steps.enumerate() {
            let now = state(count, step as u64);
            let change = |saved: &Map<String, Value>| Some(differ(saved, &now));
            let before = match workspace_file::add_to_reply(root, &mut held, &id, &run, change) {
                Added::To(chat) => chat.size(),
                Added::Nothing => continue,
                Added::NoReply => panic!("the chat holds its reply"),
                Added::Not => {
                    let whole_text = with(&now);
                    workspace_file::change_text(root, &mut held, &id, |_| Ok(Some(whole_text)))
                        .unwrap();
                    whole += 1;
                    0
                }
            };
            saves += 1;
            added = before.max(added);
            let found = WORKSPACE.find(root, &id).unwrap().unwrap();
            let found: Value = serde_json::from_str(&found).unwrap();
            let want: Value = serde_json::from_str(&with(&now)).unwrap();
            assert!(found == want, "chat {id}: step {step} of its last reply");
        }
        workspace_file::make_whole(root, &mut held).unwrap();
        let ended = WORKSPACE.find(root, &id).unwrap().unwrap();
        let want = with(&state(blocks.len(), 9));
        let same = serde_json::from_str::<Value>(&ended).unwrap()
            == serde_json::from_str::<Value>(&want).unwrap();
        assert!(same, "chat {id}: as the app ends");
        Some([saves, whole, text.len() as u64, added])
    };
    let run: Vec<[u64; 4]> = light::each(&listed.chats, run_again)
        .into_iter()
        .flatten()
        .collect();
    let sum = |at: usize| run.iter().map(|one| one[at]).sum::<u64>();
    eprintln!(
        "{} chats of {}, {} saves, {} of them whole, {} MB of chats",
        run.len(),
        listed.chats.len(),
        sum(0),
        sum(1),
        sum(2) / 1_000_000
    );
    assert!(!run.is_empty());
}

/// Opt-in: what a save of a running reply takes, in chats of several sizes, beside one that writes the chat
/// whole. In a release build, on a computer that does nothing else.
#[test]
#[ignore = "Opt-in: measures."]
fn what_a_save_takes() {
    let megabytes = |bytes: u64| bytes as f64 / 1e6;
    for history in [300, 5_000, 23_000, 268_000] {
        let folder = tempfile::tempdir().unwrap();
        let (root, mut held) = (folder.path(), workspace_file::Held::default());
        // A reply of 600 calls after others of a kilobyte a block, and a list of 3,000 chats.
        let block = |n: usize| {
            let mut call = tool(&format!("t{n}"), 1, "complete", 1_000);
            call["command"] = json!("cargo test ".repeat(50));
            json!({"type": "activity", "text": "Run command", "tool": call, "order": n})
        };
        let blocks = |count: usize| Value::Array((0..count).map(block).collect());
        let earlier = (0..history / 100).map(|n| {
            let mut reply = placeholder();
            reply["runId"] = json!(format!("earlier-{n}"));
            reply["blocks"] = blocks(130);
            reply
        });
        let mut now = placeholder();
        now["blocks"] = blocks(600);
        let messages = earlier.chain([now.clone()]).collect();
        let mut chats = vec![chat(CHAT, messages)];
        chats.extend(
            (0..3_000).map(|n| chat(&format!("{n:08x}-0000-4000-8000-000000000000"), vec![])),
        );
        let all = json!({"version": 3, "preferences": {}, "conversations": chats});
        workspace_file::save_whole(root, &mut held, all).unwrap();
        let mut now = message(now);
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        let mut seen = HashMap::new();
        written_to(root, &mut seen);
        let mut bytes = [0, 0];
        for step in 1..=10u64 {
            now["blocks"][599]["tool"]["elapsedMs"] = json!(step * 15_000);
            let began = Instant::now();
            let change = |saved: &Map<String, Value>| Some(differ(saved, &now));
            let added = workspace_file::add_to_reply(root, &mut held, CHAT, RUN, change);
            times[0].push(began.elapsed());
            assert!(matches!(added, Added::To(_)));
            bytes[0] += written_to(root, &mut seen);
            let began = Instant::now();
            WORKSPACE.find(root, CHAT).unwrap();
            times[1].push(began.elapsed());
        }
        for step in 1..=10u64 {
            now["blocks"][599]["tool"]["elapsedMs"] = json!(step * 15_001);
            let began = Instant::now();
            workspace_file::change_text(root, &mut held, CHAT, |text| {
                let now = serde_json::to_string(&now).unwrap();
                Ok(with_reply(text, RUN, &now, None))
            })
            .unwrap();
            times[2].push(began.elapsed());
            bytes[1] += written_to(root, &mut seen);
        }
        let middle = times.map(|mut times| {
            times.sort();
            times[5].as_secs_f64() * 1e3
        });
        let size = WORKSPACE.find(root, CHAT).unwrap().unwrap().len() as u64;
        eprintln!(
            "{:6.1} MB: added {:6.1} ms, {:.4} MB; whole {:6.1} ms, {:6.1} MB; read with additions {:6.1} ms",
            megabytes(size),
            middle[0],
            megabytes(bytes[0]) / 10.0,
            middle[2],
            megabytes(bytes[1]) / 10.0,
            middle[1],
        );
    }
}

/// Opt-in: a real Claude reply through the app's own runner with no window to save it, saved in
/// full by the app. `REPLY_RECORD_REAL_OUT` names a folder for what the reply reported and what
/// the app saved, which src/lib/reply-record-real.test.ts applies by the window's rules to compare.
#[tokio::test]
#[ignore = "Opt-in installed Claude CLI test; uses subscription capacity and a model's tool choice."]
async fn installed_claude_reply_is_saved_in_full_without_a_window() {
    let (_dir, app) = app();
    let asked = "Run the shell command `echo recorded-by-the-app` once, then answer with exactly the word Done.";
    let mut first = user();
    first["blocks"] = json!([{"type": "markdown", "text": asked}]);
    save(&app, vec![chat(CHAT, vec![first, placeholder()])]);
    let request: RunRequest = serde_json::from_value(json!({
        "runId": RUN,
        "conversationId": CHAT,
        "agent": {"provider": "claude", "model": "haiku", "instructions": ""},
        "messages": [{"role": "user", "text": asked}]
    }))
    .unwrap();
    request.validate().unwrap();
    // What reaches the window, which saves none of it: only kept to compare.
    let reported = Arc::new(Mutex::new(Vec::<RunEvent>::new()));
    let kept = reported.clone();
    let window: Window = Arc::new(move |delivery| {
        lock(&kept).extend(delivery.events);
        Ok(())
    });
    let feed = app
        .state::<crate::runner::Runs>()
        .2
        .open(RUN, Some(CHAT.into()), false, 1, window);
    let profile = crate::profiles::resolve(&app, "claude", None).unwrap();
    let ended = tokio::time::timeout(
        Duration::from_secs(300),
        crate::profiles::scope(
            profile,
            crate::runner::run(
                app.clone(),
                request,
                feed,
                tokio_util::sync::CancellationToken::new(),
                None,
            ),
        ),
    )
    .await
    .expect("the reply ended in time");
    // The chat's CLI waits parked for its next reply, which a test's runtime would wait for.
    app.state::<crate::pool::Pool>().shutdown().await;
    assert_eq!(ended, Ok("complete".into()));
    let reply = saved_reply(&app);
    assert_eq!(reply["status"], "complete");
    assert!(
        reply["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|block| block["tool"]["command"]
                .as_str()
                .is_some_and(|command| command.contains("recorded-by-the-app"))),
        "the call is recorded: {reply}"
    );
    assert!(crate::relay_sync::json::message_text(&reply).contains("Done"));
    assert!(reply["usage"]["output"].as_u64().is_some());
    assert!(reply["durationMs"].as_u64().is_some());
    assert_eq!(crate::relay_sync::schema::message_problem(&reply), None);
    if let Ok(out) = std::env::var("REPLY_RECORD_REAL_OUT") {
        let out = std::path::Path::new(&out);
        std::fs::create_dir_all(out).unwrap();
        let events: Vec<String> = lock(&reported)
            .iter()
            .map(|event| serde_json::to_string(event).unwrap())
            .collect();
        std::fs::write(out.join("events.jsonl"), events.join("\n")).unwrap();
        std::fs::write(out.join("placeholder.json"), placeholder().to_string()).unwrap();
        std::fs::write(out.join("saved.json"), reply.to_string()).unwrap();
    }
}
