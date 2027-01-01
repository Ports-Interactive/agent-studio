//! Rewinding a chat, copying it and taking back its files, over a staged app.
use super::{fork, is_busy, rewind, undo_all, undo_files, undo_rewind};
use crate::{
    look,
    model::{HasModel, How, Model, Place, staged::Staged},
    testing::{click, keys, place, reads, settle, stage_over},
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

/// What a rewind took out nobody goes back to, a sub-agent among it, and its tab closes. What stayed is where it was.
#[gpui_kit::test]
fn a_rewind_takes_its_sub_agents_off_the_way_back(cx: &mut TestAppContext) {
    let by = |id: &str| {
        let agent = json!({ "id": id, "agentId": format!("agent-{id}"), "name": id,
            "status": "complete", "startMs": 1_000, "elapsedMs": 1_000 });
        json!([{ "type": "activity", "text": "", "tool": { "id": "claude:agents", "revision": 1,
            "name": "Sub-agents", "category": "agent", "status": "complete", "agents": [agent] } }])
    };
    let mut messages = two_turns();
    messages[1]["blocks"] = by("early");
    messages[3]["blocks"] = by("late");
    staged(messages, cx);
    let agent = |id: &str| Place::Agent {
        chat: CHAT.into(),
        id: id.to_owned().into(),
    };
    for id in ["early", "late"] {
        go(agent(id), cx);
        go(Place::Chat(CHAT.into()), cx);
    }
    let nav = cx.update(|cx| cx.model().nav.clone());
    nav.update(cx, |nav, cx| {
        for id in ["early", "late"] {
            nav.go_as(agent(id), How::Apart, cx);
        }
        nav.go(Place::Chat(CHAT.into()), cx);
    });
    let count = |id: &str, cx: &mut TestAppContext| {
        let to = agent(id);
        nav.read_with(cx, |nav, _| nav.places().filter(|own| **own == to).count())
    };
    // In a tab of its own, in the first one before, and in the window.
    assert_eq!([count("early", cx), count("late", cx)], [3, 3]);
    cx.update(|cx| rewind(&chat(), Some(&"u2".into()), cx));
    cx.run_until_parked();
    assert_eq!([count("early", cx), count("late", cx)], [3, 0]);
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

const EDITED: &str = "20000000-0000-4000-8000-000000000001";

fn edited() -> Vec<Value> {
    let edits = |run: &str| json!({ "runId": run, "fileChanges": { "revision": 1, "edits": [{ "id": "e", "files": [] }] } });
    vec![
        said("u1", json!({})),
        said("a1", edits(EDITED)),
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

/// What is asked of the computer, with `more` beside whose edits they are.
fn wants(commit: bool, more: Value) -> Value {
    let mut asked =
        json!({ "conversationId": CHAT, "runId": EDITED, "connectionId": "c1", "commit": commit });
    let more = more.as_object().cloned().unwrap_or_default();
    asked.as_object_mut().unwrap().extend(more);
    asked
}

fn part(name: &str, [undone, changed]: [bool; 2]) -> Value {
    json!({ "name": name, "paths": [name], "undone": undone, "changed": changed })
}

fn reply_of(staged: &Staged) -> Value {
    staged.chat(CHAT).unwrap()["messages"][1].clone()
}

#[gpui_kit::test]
fn the_chosen_files_are_taken_back_and_brought_back(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    let told = |undone: &[&str], revision: u64| {
        json!([{ "runId": EDITED, "filesUndone": false,
            "undoneEdits": { "revision": revision, "files": undone } }])
    };
    staged.answers("undo_files", move |asked| {
        let is = |name: &str| {
            asked["files"]
                .as_array()
                .is_some_and(|files| files.contains(&name.into()))
        };
        if asked.get("back").is_some() {
            return Ok(
                json!({ "files": ["a.rs"], "undone": false, "parts": [], "marks": told(&[], 2) }),
            );
        }
        let parts = [
            part("src/a.rs", [is("src/a.rs"), false]),
            part("src/b.rs", [is("src/b.rs"), false]),
            part("src/c.rs", [false, true]),
            part("src/d.rs", [true, false]),
        ];
        let mut answer = json!({ "files": ["src/a.rs"], "undone": false, "parts": parts });
        if asked["commit"] == true {
            answer["receipt"] = "it".into();
            answer["marks"] = told(&["src/a.rs"], 1);
        }
        Ok(answer)
    });
    let cx = stage_over(cx);
    open_undo(cx);
    assert_eq!(
        staged.asked("undo_files"),
        [wants(false, json!({ "files": [] }))],
        "it only looks at first"
    );
    let boxes = |cx: &mut VisualTestContext| -> Vec<String> {
        let read = reads(cx);
        read.into_iter()
            .filter(|line| line.contains("src/") && line.starts_with("CheckBox"))
            .collect()
    };
    // One that is undone is not among them, and one its user changed since stays as it is.
    assert_eq!(
        boxes(cx),
        [
            "CheckBox src/a.rs",
            "CheckBox src/b.rs",
            "CheckBox src/c.rs, changed since"
        ]
    );
    assert!(reads(cx).iter().any(|line| line == "Button Undo 2 files"));
    click("undo-files/check/src/b.rs", cx);
    assert!(reads(cx).iter().any(|line| line == "Button Undo 1 file"));
    // Its whole line is pressed as well, and nothing is undone where none is chosen.
    click("undo-files/line/src/a.rs", cx);
    click("undo-files/confirm", cx);
    assert_eq!(staged.asked("undo_files").len(), 1);
    click("undo-files/line/src/c.rs", cx);
    click("undo-files/line/src/a.rs", cx);
    click("undo-files/confirm", cx);
    assert_eq!(
        staged.asked("undo_files")[1],
        wants(true, json!({ "files": ["src/a.rs"] }))
    );
    assert!(place("undo-files", cx).is_none());
    let reply = reply_of(&staged);
    assert_eq!(
        reply["undoneEdits"],
        json!({ "revision": 1, "files": ["src/a.rs"] })
    );
    assert!(reply.get("filesUndone").is_none());
    assert!(
        reads(cx)
            .iter()
            .any(|line| line.contains("1 file as before."))
    );
    click("toast-way", cx);
    assert_eq!(
        staged.asked("undo_files")[2],
        wants(true, json!({ "back": "it" }))
    );
    assert_eq!(
        reply_of(&staged)["undoneEdits"],
        json!({ "revision": 2, "files": [] })
    );
}

#[gpui_kit::test]
fn a_computer_of_an_earlier_release_takes_back_all_of_them(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.answers("undo_files", |asked| {
        Ok(json!({ "files": ["src/a.rs", "src/b.rs"], "undone": asked["commit"] }))
    });
    let cx = stage_over(cx);
    open_undo(cx);
    assert!(place("undo-files/files", cx).is_some());
    assert!(
        place("undo-files/check/src/a.rs", cx).is_none(),
        "none of them is chosen by itself"
    );
    assert!(reply_of(&staged).get("filesUndone").is_none());
    click("undo-files/confirm", cx);
    assert_eq!(staged.asked("undo_files")[1], wants(true, json!({})));
    assert!(place("undo-files", cx).is_none());
    assert_eq!(reply_of(&staged)["filesUndone"], true);
    assert!(
        place("toast-way", cx).is_none(),
        "it cannot bring them back"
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

/// It may turn out only then to be a chat that a workflow's run started.
#[gpui_kit::test]
fn nothing_is_taken_back_in_a_chat_of_a_run(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.answers("undo_files", |asked| {
        Ok(json!({ "files": ["a.rs"], "undone": asked["commit"], "parts": [part("a.rs", [false, false])] }))
    });
    let cx = stage_over(cx);
    open_undo(cx);
    cx.update(|_, cx| {
        let flows = cx.model().flows.clone();
        flows.update(cx, |flows, cx| flows.own(&chat(), cx));
    });
    settle(cx);
    click("undo-files/confirm", cx);
    assert_eq!(staged.asked("undo_files").len(), 1, "it was only looked at");
    let read = crate::testing::reads(cx);
    let says = |line: &String| line.contains("A workflow works in this chat");
    assert!(read.iter().any(says), "{read:#?}");
}

#[gpui_kit::test]
fn the_edits_of_the_whole_chat_are_taken_back_together(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.answers("undo_files", |asked| {
        Ok(json!({ "files": ["a.rs"], "undone": asked["commit"], "parts": [part("a.rs", [false, false])] }))
    });
    let cx = stage_over(cx);
    cx.update(|_, cx| undo_all(&chat(), cx));
    settle(cx);
    click("undo-files/confirm", cx);
    let whole = |commit: bool, more: Value| {
        let mut asked = wants(commit, more);
        asked["whole"] = true.into();
        asked
    };
    let asked = [whole(false, json!({ "files": [] })), whole(true, json!({}))];
    assert_eq!(staged.asked("undo_files"), asked);
}

/// The dialog shows once it has what it is about, or a moment later in the size it stays.
#[gpui_kit::test]
fn the_files_come_with_the_dialog_or_into_its_room(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.holds("undo_files");
    let cx = stage_over(cx);
    cx.update(|_, cx| undo_files(&chat(), None, cx));
    assert!(place("comes", cx).is_some(), "nothing of it shows yet");
    settle(cx);
    assert!(place("comes", cx).is_none());
    let late = place("undo-files", cx).expect("it shows without them");
    let files = json!({ "files": ["a.rs"], "undone": false });
    staged.release("undo_files", Ok(files.clone()));
    settle(cx);
    assert_eq!(place("undo-files", cx), Some(late));
    keys("escape", cx);
    // Read within that moment they are in it as it shows, and it is as high as they are.
    staged.answers("undo_files", move |_| Ok(files.clone()));
    open_undo(cx);
    assert!(place("undo-files", cx).unwrap().size.height < late.size.height);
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
    assert!(reply_of(&staged).get("filesUndone").is_none());
    keys("escape", cx);
    assert!(place("undo-files", cx).is_none());
}

#[gpui_kit::test]
fn files_taken_back_already_are_marked_as_they_are_found(cx: &mut TestAppContext) {
    let staged = staged(edited(), cx);
    staged.answers("undo_files", |_| {
        Ok(json!({ "files": ["a.rs"], "undone": true, "parts": [part("a.rs", [true, false])] }))
    });
    let cx = stage_over(cx);
    open_undo(cx);
    assert_eq!(reply_of(&staged)["filesUndone"], true);
    assert!(
        reads(cx)
            .iter()
            .any(|line| line.contains("No edits to undo."))
    );
    click("undo-files/confirm", cx);
    assert_eq!(
        staged.asked("undo_files").len(),
        1,
        "nothing is restored again"
    );
}
