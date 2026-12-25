//! Rewinding a chat, copying it and taking back its files, over a staged app.
use super::{fork, is_busy, rewind, undo_files, undo_rewind};
use crate::{
    look,
    model::{HasModel, Model, Place, staged::Staged},
    testing::{click, keys, place, settle, stage_over},
};
use gpui_kit::{App, SharedString, TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const CHAT: &str = "10000000-0000-4000-8000-000000000001";

fn said(id: &str, more: Value) -> Value {
    let role = if id.starts_with('u') {
        "user"
    } else {
        "assistant"
    };
    let mut message = json!({ "id": id, "role": role, "status": "complete",
        "createdAt": "2026-12-22T10:00:00.000Z",
        "blocks": [{ "type": "markdown", "text": format!("Text of {id}") }] });
    let more = more.as_object().cloned().unwrap_or_default();
    message.as_object_mut().unwrap().extend(more);
    message
}

/// A chat of these messages, which the window shows.
fn staged(messages: Vec<Value>, cx: &mut TestAppContext) -> Staged {
    let workspace = json!({
        "installation": { "id": "win", "computerId": "pc", "name": "PC", "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "PC" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            ],
            "accounts": [{ "id": "a", "name": "Work", "provider": "claude", "purpose": "work" }],
            "connections": [
                { "id": "c1", "accountId": "a", "environmentId": "win", "profile": "existing" },
            ],
        },
        "conversations": [{
            "id": CHAT, "title": "Atlas", "createdAt": "2026-12-22T10:00:00.000Z",
            "updatedAt": "2026-12-22T10:00:00.000Z",
            "settings": { "provider": "claude", "model": "opus", "reasoning": "",
                "instructions": "", "connectionId": "c1" },
            "messages": messages,
        }],
    });
    let staged = cx.update(|cx| {
        look::init(&Default::default(), None, cx);
        Model::stage(workspace, 0, cx)
    });
    staged.answers("release_conversation", |_| Ok(Value::Null));
    cx.run_until_parked();
    go(Place::Chat(CHAT.into()), cx);
    staged
}

fn go(place: Place, cx: &mut TestAppContext) {
    let nav = cx.update(|cx| cx.model().nav.clone());
    nav.update(cx, |nav, cx| nav.go(place, cx));
    cx.run_until_parked();
}

fn two_turns() -> Vec<Value> {
    ["u1", "a1", "u2", "a2"]
        .map(|id| said(id, json!({})))
        .into()
}

fn ids(messages: &Value) -> Vec<String> {
    let messages = messages.as_array().into_iter().flatten();
    messages
        .map(|message| message["id"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn notice(cx: &App) -> Option<SharedString> {
    cx.model().nav.read(cx).notice().cloned()
}

fn chat() -> SharedString {
    CHAT.into()
}

#[gpui_kit::test]
fn a_pressed_message_is_returned_to_at_once_and_back(cx: &mut TestAppContext) {
    let staged = staged(two_turns(), cx);
    cx.update(|cx| {
        rewind(&chat(), Some(&"u2".into()), cx);
        assert!(is_busy(CHAT, cx));
        // One change at a time.
        undo_rewind(&chat(), cx);
        assert_eq!(
            notice(cx).unwrap(),
            "Wait for the response to finish before rewinding."
        );
    });
    cx.run_until_parked();
    assert_eq!(ids(&staged.chat(CHAT).unwrap()["messages"]), ["u1", "a1"]);
    let released = json!({ "conversationId": CHAT, "closed": false });
    assert_eq!(staged.asked("release_conversation"), [released]);
    // The window shows it as it is saved.
    cx.update(|cx| {
        assert!(!is_busy(CHAT, cx));
        let workspace = cx.model().workspace.read(cx);
        assert!(workspace.row(CHAT).unwrap().rewind.is_some());
        let held = workspace.held(CHAT).unwrap();
        assert_eq!(held.read(cx).messages.len(), 2);
        undo_rewind(&chat(), cx);
    });
    cx.run_until_parked();
    let saved = staged.chat(CHAT).unwrap();
    assert_eq!(ids(&saved["messages"]), ["u1", "a1", "u2", "a2"]);
    assert!(saved.get("rewind").is_none());
}

#[gpui_kit::test]
fn a_chat_waits_for_its_reply_and_its_queue(cx: &mut TestAppContext) {
    let mut messages = two_turns();
    messages[3]["status"] = "running".into();
    messages[3]["runId"] = "20000000-0000-4000-8000-000000000001".into();
    let staged = staged(messages, cx);
    let told = |act: fn(&mut App), cx: &mut TestAppContext| {
        cx.update(act);
        cx.run_until_parked();
        cx.update(|cx| notice(cx).unwrap().to_string())
    };
    let why = "Wait for the response and queued messages to finish before rewinding.";
    assert_eq!(told(|cx| rewind(&chat(), Some(&"u1".into()), cx), cx), why);
    assert_eq!(told(|cx| rewind(&chat(), None, cx), cx), why);
    let why = "Open an idle conversation before Undo.";
    assert_eq!(told(|cx| undo_files(&chat(), None, cx), cx), why);
    assert_eq!(ids(&staged.chat(CHAT).unwrap()["messages"]).len(), 4);
}

#[gpui_kit::test]
fn the_command_asks_which_of_your_messages_it_is(cx: &mut TestAppContext) {
    let mut messages = two_turns();
    messages.push(said(
        "u3",
        json!({ "fromChat": { "chatId": "o", "name": "Other" } }),
    ));
    let staged = staged(messages, cx);
    let cx = stage_over(cx);
    cx.update(|_, cx| rewind(&chat(), None, cx));
    settle(cx);
    assert!(place("rewind", cx).is_some());
    click("rewind/cancel", cx);
    assert!(place("rewind", cx).is_none());
    assert_eq!(ids(&staged.chat(CHAT).unwrap()["messages"]).len(), 5);
    // The last of the user's own is chosen: another chat's is none to write again.
    cx.update(|_, cx| rewind(&chat(), None, cx));
    settle(cx);
    click("rewind/confirm", cx);
    assert!(place("rewind", cx).is_none());
    assert_eq!(ids(&staged.chat(CHAT).unwrap()["messages"]), ["u1", "a1"]);
    // An earlier one is picked from the list.
    cx.update(|_, cx| {
        undo_rewind(&chat(), cx);
    });
    settle(cx);
    cx.update(|_, cx| rewind(&chat(), None, cx));
    settle(cx);
    click("rewind/to/u1", cx);
    click("rewind/confirm", cx);
    assert!(ids(&staged.chat(CHAT).unwrap()["messages"]).is_empty());
    cx.update(|_, cx| {
        rewind(&chat(), None, cx);
        assert_eq!(notice(cx).unwrap(), "There are no messages to rewind.");
    });
}

#[gpui_kit::test]
fn a_rewind_that_cannot_be_saved_leaves_the_chat_and_says_why(cx: &mut TestAppContext) {
    let staged = staged(two_turns(), cx);
    let cx = stage_over(cx);
    cx.update(|_, cx| rewind(&chat(), None, cx));
    settle(cx);
    staged.answers("read_saved_chats", |_| Err("The disk is full.".into()));
    click("rewind/confirm", cx);
    assert!(place("rewind", cx).is_some(), "it says why");
    assert!(staged.asked("release_conversation").is_empty());
    keys("escape", cx);
    assert!(place("rewind", cx).is_none());
}

/// The chats as the window lists them, by their titles.
fn titles(cx: &App) -> Vec<SharedString> {
    let workspace = cx.model().workspace.read(cx);
    workspace.rows().map(|row| row.title.clone()).collect()
}

#[gpui_kit::test]
fn a_fork_opens_and_leaves_its_source_as_it_was(cx: &mut TestAppContext) {
    let staged = staged(two_turns(), cx);
    let cx = stage_over(cx);
    let before = staged.chat(CHAT);
    cx.update(|_, cx| {
        fork(&chat(), Some(&"a1".into()), cx);
        fork(&chat(), Some(&"a1".into()), cx);
    });
    cx.run_until_parked();
    let shown = cx.update(|_, cx| {
        assert_eq!(
            titles(cx),
            ["Atlas (fork)", "Atlas"],
            "a second press makes no other"
        );
        cx.model().nav.read(cx).chat().cloned().unwrap()
    });
    assert_ne!(shown, CHAT);
    let copy = staged.chat(&shown).unwrap();
    assert_eq!(copy["messages"].as_array().unwrap().len(), 2);
    assert_eq!(copy["forkedFrom"], json!([CHAT]));
    assert_eq!(staged.chat(CHAT), before);
}

#[gpui_kit::test]
fn a_fork_stays_in_the_list_for_who_went_on_elsewhere(cx: &mut TestAppContext) {
    let staged = staged(two_turns(), cx);
    let cx = stage_over(cx);
    cx.update(|_, cx| fork(&chat(), None, cx));
    go(Place::Settings, cx);
    cx.update(|_, cx| {
        assert_eq!(*cx.model().nav.read(cx).place(), Place::Settings);
        assert_eq!(notice(cx).unwrap(), "“Atlas (fork)” created in Active.");
        assert_eq!(titles(cx).len(), 2);
    });
    // One that has no reply to end at is none.
    staged.answers("read_saved_chats", |_| {
        Ok(json!([{ "id": CHAT, "messages": [] }]))
    });
    cx.update(|_, cx| fork(&chat(), None, cx));
    cx.run_until_parked();
    let why = "Could not fork conversation: A finished reply is needed to fork this conversation.";
    cx.update(|_, cx| assert_eq!(notice(cx).unwrap(), why));
}

fn edited() -> Vec<Value> {
    let edits = |run: &str| json!({ "runId": run, "fileChanges": { "revision": 1, "edits": [{ "id": "e", "files": [] }] } });
    vec![
        said("u1", json!({})),
        said("a1", edits("20000000-0000-4000-8000-000000000001")),
        said("u2", json!({})),
        said(
            "a2",
            json!({ "runId": "20000000-0000-4000-8000-000000000002" }),
        ),
    ]
}

fn open_undo(cx: &mut VisualTestContext) {
    cx.update(|_, cx| undo_files(&chat(), None, cx));
    settle(cx);
}

#[gpui_kit::test]
fn files_are_taken_back_once_confirmed(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.answers("undo_files", |asked| {
        Ok(json!({ "files": ["src/a.rs", "src/b.rs"], "undone": asked["commit"] }))
    });
    let cx = stage_over(cx);
    open_undo(cx);
    assert!(place("undo-files/files", cx).is_some());
    let wants = |commit: bool| {
        json!({ "conversationId": CHAT, "runId": "20000000-0000-4000-8000-000000000001",
            "connectionId": "c1", "commit": commit })
    };
    assert_eq!(
        staged.asked("undo_files"),
        [wants(false)],
        "it only looks at first"
    );
    assert!(
        staged.chat(CHAT).unwrap()["messages"][1]
            .get("filesUndone")
            .is_none()
    );
    click("undo-files/confirm", cx);
    assert_eq!(staged.asked("undo_files")[1], wants(true));
    assert!(place("undo-files", cx).is_none());
    assert_eq!(
        staged.chat(CHAT).unwrap()["messages"][1]["filesUndone"],
        true
    );
    // Nothing is left to take back.
    cx.update(|_, cx| {
        undo_files(&chat(), None, cx);
        assert_eq!(
            notice(cx).unwrap(),
            "There are no recorded file edits to undo."
        );
    });
}

#[gpui_kit::test]
fn a_check_can_be_left_but_not_files_being_restored(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.holds("undo_files");
    let cx = stage_over(cx);
    open_undo(cx);
    keys("escape", cx);
    assert!(place("undo-files", cx).is_none());
    staged.answers("undo_files", |_| {
        Ok(json!({ "files": ["a.rs"], "undone": false }))
    });
    open_undo(cx);
    staged.holds("undo_files");
    click("undo-files/confirm", cx);
    keys("escape", cx);
    assert!(place("undo-files", cx).is_some());
    staged.release("undo_files", Err("a.rs changed since.".into()));
    settle(cx);
    assert!(
        place("undo-files", cx).is_some(),
        "it says why, and can be tried again"
    );
    assert!(
        staged.chat(CHAT).unwrap()["messages"][1]
            .get("filesUndone")
            .is_none()
    );
    keys("escape", cx);
    assert!(place("undo-files", cx).is_none());
}

#[gpui_kit::test]
fn files_taken_back_already_are_marked_as_they_are_found(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.answers("undo_files", |_| {
        Ok(json!({ "files": ["a.rs"], "undone": true }))
    });
    let cx = stage_over(cx);
    open_undo(cx);
    assert_eq!(
        staged.chat(CHAT).unwrap()["messages"][1]["filesUndone"],
        true
    );
    click("undo-files/confirm", cx);
    assert!(place("undo-files", cx).is_none());
    assert_eq!(
        staged.asked("undo_files").len(),
        1,
        "nothing is restored again"
    );
}
