//! What becomes of the window's changes where the app cannot save them, or is busy with others.
use super::*;
use crate::model::{HasModel, Letter, Model, Sent, staged::Staged, user_message};
use gpui_kit::{Task, TestAppContext};

const CHAT: &str = "00000000-0000-4000-8000-000000000001";
const OTHER: &str = "00000000-0000-4000-8000-000000000002";

fn chat(id: &str, title: &str) -> Value {
    json!({
        "id": id, "title": title, "messages": [],
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" },
    })
}

fn stage(cx: &mut TestAppContext) -> (Staged, Model) {
    let chats = [chat(CHAT, "A chat"), chat(OTHER, "Another")];
    let staged =
        cx.update(|cx| Model::stage(json!({ "version": 3, "conversations": chats }), 0, cx));
    cx.run_until_parked();
    (staged, cx.update(|cx| cx.model().clone()))
}

/// The app can save nothing, as while its disk is full, until it `recovers`.
fn is_full(staged: &Staged) {
    staged.answers("change_workspace", |_| Err("The disk is full.".into()));
}

fn rename(model: &Model, id: &str, title: &str, cx: &mut TestAppContext) {
    model.workspace.update(cx, |workspace, cx| {
        let change = |raw: &mut Map<String, Value>| _ = raw.insert("title".into(), title.into());
        workspace.change_chat(id, change, cx);
    });
    cx.run_until_parked();
}

fn title(staged: &Staged, id: &str) -> Value {
    staged.chat(id).unwrap_or_default()["title"].clone()
}

fn trouble(model: &Model, cx: &mut TestAppContext) -> Option<SharedString> {
    model
        .workspace
        .read_with(cx, |held, _| held.trouble.clone())
}

fn send(model: &Model, id: &str, cx: &mut TestAppContext) -> Task<Result<Sent, String>> {
    let letter = Letter {
        message: Some(Value::Object(user_message("Go on"))),
        ..Letter::default()
    };
    let id = id.to_owned().into();
    let sending = model
        .replies
        .update(cx, |replies, cx| replies.send(&id, letter, cx));
    cx.run_until_parked();
    sending
}

#[gpui_kit::test]
fn a_change_that_could_not_be_saved_is_tried_again(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    is_full(&staged);
    rename(&model, CHAT, "Renamed", cx);
    let says = "Changes could not be saved: The disk is full.";
    assert_eq!(trouble(&model, cx).as_deref(), Some(says));
    // The user is told for as long as it lasts.
    cx.executor().advance_clock(Duration::from_secs(30));
    cx.run_until_parked();
    assert_eq!(trouble(&model, cx).as_deref(), Some(says));
    assert!(staged.asked("change_workspace").len() > 2);
    staged.recovers("change_workspace");
    cx.executor().advance_clock(Duration::from_secs(30));
    cx.run_until_parked();
    assert_eq!(title(&staged, CHAT), "Renamed");
    assert_eq!(trouble(&model, cx), None);
    // Nothing is left to try.
    let asked = staged.asked("change_workspace").len();
    cx.executor().advance_clock(Duration::from_secs(60));
    cx.run_until_parked();
    assert_eq!(staged.asked("change_workspace").len(), asked);
}

/// Whoever waits for the changes to be saved, as the app does before it ends, has them tried at once.
#[gpui_kit::test]
fn what_waits_to_be_saved_goes_before_the_app_ends(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    is_full(&staged);
    rename(&model, CHAT, "Renamed", cx);
    staged.recovers("change_workspace");
    let saved = model.workspace.read_with(cx, |held, _| held.saved());
    cx.background_executor.spawn(saved).detach();
    cx.run_until_parked();
    assert_eq!(title(&staged, CHAT), "Renamed");
    assert_eq!(trouble(&model, cx), None);
}

/// A chat the window is about to read, once the line of saves comes to it, is deleted before that.
#[gpui_kit::test]
fn a_chat_deleted_before_a_copy_of_it_is_read_stays_deleted(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    staged.holds("send_message");
    let sending = send(&model, OTHER, cx);
    let changed = json!({ "chats": [CHAT], "removed": [], "meta": false });
    cx.update(|cx| model.client.tell("studio-sync", &changed, cx));
    cx.run_until_parked();
    model.workspace.update(cx, |workspace, cx| {
        workspace.remove_chats(&[CHAT.into()], cx);
    });
    staged.release("send_message", Ok(json!({ "kind": "busy" })));
    cx.run_until_parked();
    drop(sending);
    assert!(staged.chat(CHAT).is_none(), "the app deleted it");
    let held = |cx: &mut TestAppContext| {
        let ids = |held: &Workspace| held.rows().map(|row| row.id.to_string()).collect();
        model
            .workspace
            .read_with(cx, |held, _| -> Vec<String> { ids(held) })
    };
    assert_eq!(held(cx), [OTHER]);
    // Nor does a later change bring it back.
    rename(&model, OTHER, "Renamed", cx);
    assert!(staged.chat(CHAT).is_none());
}

/// A copy of a chat, or an imported one, that was saved and then could not be read again.
#[gpui_kit::test]
fn a_chat_that_was_added_stays_whatever_becomes_of_reading_it(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    staged.answers("adopt_chats", |_| Err("It cannot be read now.".into()));
    let copy = "00000000-0000-4000-8000-000000000003";
    let mut whole = chat(copy, "A chat (fork)");
    whole["messages"] = json!([user_message("Hello")]);
    let added = model
        .workspace
        .update(cx, |workspace, _| workspace.add_whole(whole.clone()));
    let added = cx.foreground_executor().spawn(added);
    cx.run_until_parked();
    assert_eq!(cx.foreground_executor().block_test(added), Ok(()));
    rename(&model, OTHER, "Renamed", cx);
    assert_eq!(staged.chat(copy), Some(whole));
    model.workspace.read_with(cx, |held, _| {
        let row = held.row(copy).expect("the lists show it");
        assert_eq!((&*row.title, row.messages), ("A chat (fork)", 1));
        assert_eq!(held.rows().next().unwrap().id, copy, "it comes first");
    });
}

/// A message goes after the changes made before it, but waits for a save the app never answers no
/// longer than ten seconds.
#[gpui_kit::test]
fn a_message_waits_ten_seconds_for_the_changes_before_it(cx: &mut TestAppContext) {
    let (staged, model) = stage(cx);
    staged.holds("change_workspace");
    staged.holds("send_message");
    rename(&model, CHAT, "Renamed", cx);
    let sending = send(&model, CHAT, cx);
    cx.executor().advance_clock(Duration::from_secs(9));
    cx.run_until_parked();
    assert_eq!(staged.asked("send_message").len(), 0);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(staged.asked("send_message").len(), 1);
    // A change made after it waits for it as well.
    rename(&model, CHAT, "Again", cx);
    staged.release("change_workspace", Ok(json!(0)));
    cx.run_until_parked();
    assert_eq!(staged.asked("change_workspace").len(), 1);
    staged.release("send_message", Ok(json!({ "kind": "busy" })));
    cx.run_until_parked();
    assert_eq!(staged.asked("change_workspace").len(), 2);
    // It went once.
    assert_eq!(cx.foreground_executor().block_test(sending), Ok(Sent::Busy));
    cx.executor().advance_clock(Duration::from_secs(20));
    cx.run_until_parked();
    assert_eq!(staged.asked("send_message").len(), 1);
}
