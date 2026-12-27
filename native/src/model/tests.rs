//! What the screens share, over an app a test plays.
use super::*;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use serde_json::{Value, json};
use staged::Staged;

const CHAT: &str = "00000000-0000-4000-8000-000000000001";

fn stage(cx: &mut TestAppContext) -> (Staged, Model) {
    let chat = json!({
        "id": CHAT, "title": "A chat", "messages": [],
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" },
    });
    let workspace = json!({ "version": 3, "conversations": [chat] });
    let staged = cx.update(|cx| Model::stage(workspace, 1_800_000_000_000, cx));
    let model = cx.update(|cx| cx.model().clone());
    cx.run_until_parked();
    (staged, model)
}

fn send(
    model: &Model,
    text: &str,
    cx: &mut TestAppContext,
) -> gpui_kit::Task<Result<Sent, String>> {
    let letter = Letter {
        message: Some(Value::Object(user_message(text))),
        model_name: "Opus 5.6".into(),
        ..Letter::default()
    };
    let id: SharedString = CHAT.into();
    model
        .replies
        .update(cx, |replies, cx| replies.send(&id, letter, cx))
}

/// A message goes, its reply is followed as it comes, and the chat is read again as it ended.
#[gpui_kit::test]
async fn a_message_and_its_reply(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    let chat = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold(CHAT, cx).unwrap());
    let sending = send(&model, "Write the tests", cx);
    // Both show before the app answers.
    chat.read_with(cx, |chat, _| {
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[0].text(), "Write the tests");
        assert!(chat.messages[1].is_running());
    });
    let Ok(Sent::Sent { run }) = sending.await else {
        panic!("it went");
    };
    cx.run_until_parked();
    let row = |cx: &mut TestAppContext| {
        model
            .workspace
            .read_with(cx, |workspace, _| workspace.row(CHAT).unwrap().clone())
    };
    assert!(row(cx).running().is_some());
    staged.says(&run, vec![json!({ "kind": "text", "text": "Writing" })]);
    let asks = json!({ "kind": "question", "question": {
        "id": "00000000-0000-4000-8000-000000000002", "revision": 1, "status": "pending",
        "questions": [{ "id": "q", "header": "", "question": "Which?", "options": [],
            "multiSelect": false }],
    } });
    staged.says(
        &run,
        vec![asks, json!({ "kind": "text", "text": "Written" })],
    );
    cx.run_until_parked();
    chat.read_with(cx, |chat, _| assert_eq!(chat.messages[1].text(), "Written"));
    assert!(
        row(cx).running().unwrap().awaits_answer(),
        "the lists tell so"
    );
    staged.ends(&run, "complete");
    cx.run_until_parked();
    assert!(row(cx).running().is_none());
    assert_eq!(model.replies.read_with(cx, |replies, _| replies.count()), 0);
    chat.read_with(cx, |chat, _| {
        assert_eq!(chat.messages[1].status, Status::Complete);
        assert_eq!(chat.messages.len(), 2);
    });
}

/// What the app refuses stays in the chat, with why, for the user to send again.
#[gpui_kit::test]
async fn a_message_that_could_not_go(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    staged.answers("send_message", |_| Err("Sign in first.".into()));
    assert_eq!(
        send(&model, "Hello", cx).await,
        Err("Sign in first.".into())
    );
    cx.run_until_parked();
    let saved = staged.chat(CHAT).unwrap();
    assert_eq!(saved["messages"][0]["blocks"][0]["text"], "Hello");
    assert_eq!(saved["messages"][1]["error"], "Sign in first.");
    // One another reply holds back leaves nothing behind.
    staged.answers("send_message", |_| Ok(json!({ "kind": "busy" })));
    assert_eq!(send(&model, "Again", cx).await, Ok(Sent::Busy));
    let chat = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold(CHAT, cx).unwrap());
    chat.read_with(cx, |chat, _| assert_eq!(chat.messages.len(), 2));
}

/// A message whose turn has not come: a change made before it is being saved.
fn waits(
    staged: &Staged,
    model: &Model,
    cx: &mut TestAppContext,
) -> gpui_kit::Task<Result<Sent, String>> {
    staged.holds("change_workspace");
    model.workspace.update(cx, |workspace, cx| {
        let pinned = |raw: &mut serde_json::Map<String, Value>| {
            raw.insert("pins".into(), json!([]));
        };
        workspace.change_settings(pinned, cx);
    });
    let sending = send(model, "Not that", cx);
    cx.run_until_parked();
    sending
}

fn stop(model: &Model, cx: &mut TestAppContext) {
    let id: SharedString = CHAT.into();
    let stopping = model
        .replies
        .update(cx, |replies, cx| replies.stop(&id, cx));
    stopping.detach();
    cx.run_until_parked();
}

fn is_stopping(model: &Model, cx: &mut TestAppContext) -> bool {
    model
        .replies
        .read_with(cx, |replies, cx| replies.is_stopping(CHAT, cx))
}

/// Stop pressed while a message waits for its turn keeps it from going: the chat holds it, with a
/// reply that was stopped, and the next one can be stopped again.
#[gpui_kit::test]
async fn a_message_stopped_before_its_turn_does_not_go(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    let sending = waits(&staged, &model, cx);
    stop(&model, cx);
    staged.goes_on("change_workspace");
    assert_eq!(sending.await, Ok(Sent::Stopped));
    cx.run_until_parked();
    assert!(staged.asked("send_message").is_empty());
    let saved = staged.chat(CHAT).unwrap();
    assert_eq!(saved["messages"][0]["blocks"][0]["text"], "Not that");
    assert_eq!(saved["messages"][1]["status"], "cancelled");
    assert!(!is_stopping(&model, cx));
}

/// One pressed while the app takes the message in, which knows of no such reply yet, is asked again
/// once it runs.
#[gpui_kit::test]
async fn a_message_stopped_as_the_app_takes_it_is_stopped_once_it_runs(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    staged.holds("send_message");
    let sending = send(&model, "Not that", cx);
    cx.run_until_parked();
    stop(&model, cx);
    let before = staged.asked("cancel_run").len();
    staged.goes_on("send_message");
    let Ok(Sent::Sent { run }) = sending.await else {
        panic!("the app had it");
    };
    cx.run_until_parked();
    let asked = staged.asked("cancel_run");
    assert_eq!(asked[before..], [json!({ "runId": run })]);
    staged.ends(&run, "cancelled");
    cx.run_until_parked();
    assert!(!is_stopping(&model, cx));
}

/// A reply that takes over the one before it runs while the app still saves that one, for seconds. A Stop is for it, and
/// it is what the chat does.
#[gpui_kit::test]
fn a_stop_is_for_the_newest_reply(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    let chat = model
        .workspace
        .update(cx, |workspace, cx| workspace.hold(CHAT, cx).unwrap());
    // As the lists, the chat itself and Stop have it.
    let running = |cx: &mut TestAppContext| {
        let of = |reply: Option<&Message>| reply.and_then(|reply| reply.run_id.clone());
        let listed = model.workspace.read_with(cx, |workspace, _| {
            of(workspace.row(CHAT).unwrap().running())
        });
        assert_eq!(chat.read_with(cx, |chat, _| of(chat.running())), listed);
        let followed = model
            .replies
            .read_with(cx, |replies, cx| replies.running(CHAT, cx).cloned());
        assert_eq!(followed, listed);
        listed.map(|run| run.to_string())
    };
    let runs = [1, 2, 3, 4, 5, 6].map(|nth| format!("00000000-0000-4000-8000-0000000000a{nth}"));
    for run in &runs {
        let reply = run.replace("0000000000a", "0000000000b");
        let ask = json!({ "conversationId": CHAT, "runId": run, "replyId": reply,
            "at": "2026-12-22T11:00:00.000Z", "message": user_message("Kiwi?") });
        cx.update(|cx| {
            let sent = model
                .client
                .call::<Value>("send_message", json!({ "ask": ask }));
            cx.background_spawn(sent).detach();
            let began = json!({ "conversationId": CHAT, "runId": run });
            model.client.tell("studio-reply", &began, cx);
        });
        cx.run_until_parked();
        assert_eq!(running(cx).as_ref(), Some(run));
    }
    stop(&model, cx);
    let last = json!({ "runId": runs[5] });
    assert_eq!(staged.asked("cancel_run"), [last]);
    // The one before it ends meanwhile, and that one is still the one to stop.
    staged.ends(&runs[4], "complete");
    cx.run_until_parked();
    assert!(is_stopping(&model, cx));
    staged.ends(&runs[5], "cancelled");
    cx.run_until_parked();
    assert!(!is_stopping(&model, cx));
    assert_eq!(running(cx).as_ref(), Some(&runs[3]));
}

/// A stop asked of a reply that never came is not the next one's.
#[gpui_kit::test]
async fn a_stop_ends_with_the_message_it_was_for(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    for answer in [
        Ok(json!({ "kind": "busy" })),
        Err("Sign in first.".to_owned()),
    ] {
        staged.holds("send_message");
        let sending = send(&model, "Not that", cx);
        cx.run_until_parked();
        stop(&model, cx);
        assert!(is_stopping(&model, cx));
        staged.release("send_message", answer);
        let _ = sending.await;
        cx.run_until_parked();
        assert!(!is_stopping(&model, cx));
    }
}

/// The settings the window took are told by the reading they are of: another it asked for since, and
/// could not take as it had changed them itself, is not among them.
#[gpui_kit::test]
fn the_settings_taken_are_told_by_their_reading(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    let readings = std::sync::atomic::AtomicU64::new(0);
    let read = move |_: &Value| {
        let read = readings.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        Ok(json!({ "chats": [], "read": read, "index": { "version": 3, "pins": [] } }))
    };
    staged.answers("adopt_chats", read);
    let changed = json!({ "chats": [], "removed": [], "meta": true });
    let tell = |cx: &mut TestAppContext| {
        cx.update(|cx| model.client.tell("studio-sync", &changed, cx));
        cx.run_until_parked();
    };
    tell(cx);
    staged.holds("adopt_chats");
    tell(cx);
    model.workspace.update(cx, |workspace, cx| {
        let snoozed = |raw: &mut serde_json::Map<String, Value>| {
            raw.insert("snoozes".into(), json!([]));
        };
        workspace.change_settings(snoozed, cx);
    });
    let second = json!({ "chats": [], "read": 2, "index": { "version": 3, "pins": [] } });
    staged.release("adopt_chats", Ok(second));
    cx.run_until_parked();
    let sent = staged.asked("change_workspace").pop().unwrap();
    assert_eq!(sent["adoptedMeta"], 1);
}

/// A reply the app begins by itself is followed once its chat holds it.
#[gpui_kit::test]
fn a_reply_the_app_begins(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    let run = "00000000-0000-4000-8000-0000000000aa";
    let ask = json!({ "conversationId": CHAT, "runId": run,
        "replyId": "00000000-0000-4000-8000-0000000000ab", "at": "2026-12-22T11:00:00.000Z",
        "message": user_message("Queued") });
    cx.update(|cx| {
        let sent = model
            .client
            .call::<Value>("send_message", json!({ "ask": ask }));
        cx.background_spawn(sent).detach();
        let began = json!({ "conversationId": CHAT, "runId": run });
        model.client.tell("studio-reply", &began, cx);
    });
    cx.run_until_parked();
    model.replies.read_with(cx, |replies, cx| {
        assert_eq!(
            replies.running(CHAT, cx).map(|run| run.to_string()),
            Some(run.into())
        );
    });
    staged.says(run, vec![json!({ "kind": "text", "text": "On it" })]);
    cx.run_until_parked();
    let id: SharedString = CHAT.into();
    model
        .replies
        .update(cx, |replies, cx| replies.stop(&id, cx).detach());
    cx.run_until_parked();
    assert_eq!(staged.asked("cancel_run"), [json!({ "runId": run })]);
    staged.ends(run, "cancelled");
    cx.run_until_parked();
    model.workspace.read_with(cx, |workspace, _| {
        let row = workspace.row(CHAT).unwrap();
        assert_eq!(row.latest_reply().unwrap().status, Status::Cancelled);
    });
}
