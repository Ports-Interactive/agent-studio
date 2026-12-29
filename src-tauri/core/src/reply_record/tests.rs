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
    assert_eq!(reply["steering"].as_array().unwrap().len(), 1);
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
