//! What was written survives at every moment: it is the saved draft of its composer until the message
//! it became, or the queue it waits in, is saved, and it comes back where neither could be.
use super::{super::images::Source, *};
use crate::composer::{self, images::tests::png};

const FULL: &str = "The disk is full.";
const LOGIN: &str = "Fix the login redirect";

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

fn idle() -> Value {
    workspace(vec![chat(ONE, "Idle", codex(), json!({}))])
}

/// Nothing of the workspace can be saved any more, a message in its chat neither.
fn disk_fills(app: &Staged) {
    for call in ["change_workspace", "send_message"] {
        app.answers(call, |_| Err(FULL.into()));
    }
}

fn disk_has_room(app: &Staged) {
    for call in ["change_workspace", "send_message"] {
        app.goes_on(call);
    }
}

/// The texts of the messages of the chat `id`, as the app holds it.
fn kept(stand: &Stand, id: &str) -> Vec<String> {
    let chat = stand.app.chat(id).unwrap_or_default();
    let messages = chat["messages"].as_array().cloned().unwrap_or_default();
    let texts = messages.iter().filter(|message| message["role"] == "user");
    texts
        .map(|message| message["blocks"][0]["text"].as_str().unwrap().to_owned())
        .collect()
}

/// How many messages the window shows of the chat `id`.
fn shown_of(stand: &mut Stand, id: &str) -> usize {
    stand.cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held(id).unwrap();
        chat.read(cx).messages.len()
    })
}

#[gpui_kit::test]
fn a_message_nothing_can_keep_comes_back_to_its_composer(cx: &mut TestAppContext) {
    let mut stand = open(idle(), at(ONE), cx);
    disk_fills(&stand.app);
    stand.fill(LOGIN);
    stand.press("enter");
    settle(stand.cx);
    assert_eq!(stand.text(), LOGIN);
    assert_eq!(stand.saved(), [LOGIN]);
    assert_eq!(shown_of(&mut stand, ONE), 2, "the chat shows none of it");
    assert_eq!(
        stand.told().as_deref(),
        Some("The message was not sent: The disk is full.")
    );
    // Nothing of it goes by itself once there is room, and it is sent once.
    disk_has_room(&stand.app);
    settle(stand.cx);
    assert_eq!(kept(&stand, ONE), ["Begin"]);
    stand.press("enter");
    assert_eq!(kept(&stand, ONE), ["Begin", LOGIN]);
    assert_eq!(stand.text(), "");
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn what_was_written_since_follows_what_comes_back(cx: &mut TestAppContext) {
    let mut stand = open(idle(), at(ONE), cx);
    stand.app.holds("send_message");
    stand.fill(LOGIN);
    stand.press("enter");
    assert_eq!(stand.text(), "", "it goes at once");
    stand.fill("And the tests");
    stand
        .app
        .answers("change_workspace", |_| Err(FULL.to_owned()));
    stand.app.release("send_message", Err(FULL.into()));
    settle(stand.cx);
    let both = "Fix the login redirect\n\nAnd the tests";
    assert_eq!(stand.text(), both);
    assert_eq!(stand.saved(), [both]);
}

#[gpui_kit::test]
fn a_message_is_the_saved_draft_until_its_chat_has_it(cx: &mut TestAppContext) {
    let mut stand = open(idle(), at(ONE), cx);
    stand.fill(LOGIN);
    assert_eq!(stand.saved(), [LOGIN]);
    stand.app.holds("send_message");
    stand.press("enter");
    assert_eq!(stand.text(), "");
    assert_eq!(stand.saved(), [LOGIN]);
    // What is written meanwhile is saved behind it.
    stand.fill("And the tests");
    assert_eq!(stand.saved(), ["Fix the login redirect\n\nAnd the tests"]);
    // The app ends only once it is known what became of it.
    let over = Rc::new(std::cell::Cell::new(false));
    let told = over.clone();
    stand.cx.update(|_, cx| {
        let saved = composer::saved(cx);
        cx.spawn(async move |_| {
            saved.await;
            told.set(true);
        })
        .detach();
    });
    settle(stand.cx);
    assert!(!over.get());
    stand.app.goes_on("send_message");
    settle(stand.cx);
    assert!(over.get());
    assert_eq!(stand.saved(), ["And the tests"]);
    assert_eq!(kept(&stand, ONE), ["Begin", LOGIN]);
}

#[gpui_kit::test]
fn a_message_a_chat_keeps_with_why_leaves_the_composer(cx: &mut TestAppContext) {
    let mut stand = open(idle(), at(ONE), cx);
    stand
        .app
        .answers("send_message", |_| Err("Sign in first.".into()));
    stand.fill(LOGIN);
    stand.press("enter");
    settle(stand.cx);
    assert_eq!(kept(&stand, ONE), ["Begin", LOGIN]);
    let chat = stand.app.chat(ONE).unwrap();
    assert_eq!(chat["messages"][3]["error"], "Sign in first.");
    assert_eq!(stand.text(), "");
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_new_chat_nothing_can_keep_is_a_new_chat_again(cx: &mut TestAppContext) {
    let mut stand = open(workspace(vec![]), Place::NewChat, cx);
    stand.app.holds("send_message");
    stand
        .app
        .answers("change_workspace", |_| Err(FULL.to_owned()));
    stand.fill(LOGIN);
    stand.press("enter");
    let chat = chat_of(stand.place());
    // What was written on in it, and queued behind the reply that never came, follows.
    stand.fill("And the tests");
    stand.press("enter");
    stand.fill("Then the docs");
    stand.app.release("send_message", Err(FULL.into()));
    settle(stand.cx);
    let all = "Fix the login redirect\n\nAnd the tests\n\nThen the docs";
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.text(), all);
    assert_eq!(stand.saved(), [all]);
    let rows = stand
        .cx
        .update(|_, cx| cx.model().workspace.read(cx).rows().count());
    assert_eq!(rows, 0, "no empty chat stays behind");
    disk_has_room(&stand.app);
    stand.press("enter");
    let again = chat_of(stand.place());
    assert_ne!(again, chat);
    assert_eq!(kept(&stand, &again), [all]);
    assert!(stand.app.chat(&chat).is_none());
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn one_left_meanwhile_waits_among_the_new_chats(cx: &mut TestAppContext) {
    let mut stand = open(idle(), Place::NewChat, cx);
    stand.app.holds("send_message");
    stand
        .app
        .answers("change_workspace", |_| Err(FULL.to_owned()));
    stand.fill(LOGIN);
    stand.press("enter");
    stand.chat(ONE);
    stand.fill("Meanwhile");
    stand.app.release("send_message", Err(FULL.into()));
    settle(stand.cx);
    assert_eq!(stand.place(), at(ONE));
    assert_eq!(stand.text(), "Meanwhile");
    assert_eq!(stand.scratches(), [LOGIN]);
    assert_eq!(stand.saved(), [LOGIN, "Meanwhile"]);
}

#[gpui_kit::test]
fn one_whose_chat_another_device_deleted_begins_as_new_chats_in_its_folder_do(
    cx: &mut TestAppContext,
) {
    let mut workspace = idle();
    let folder = format!(r"{HERE}/{HERE}/{HERE}/C:\Projects\studio");
    workspace["preferences"]["branchByFolder"] = json!({ folder: { "branch": "2.0" } });
    let mut stand = open(workspace, at(ONE), cx);
    stand.app.holds("send_message");
    stand.fill(LOGIN);
    stand.press("enter");
    super::drafts::deletes(&mut stand, ONE, false);
    stand.app.release("send_message", Err(FULL.into()));
    settle(stand.cx);
    assert_eq!(stand.scratches(), [LOGIN]);
    let next = stand.cx.update(|_, cx| cx.model().next.clone());
    let begun = next.read_with(stand.cx, |next, _| {
        let mut scratches = next.scratches().iter();
        scratches.find(|scratch| scratch.filled).unwrap().clone()
    });
    assert_eq!(begun.location.unwrap().path, r"C:\Projects\studio");
    assert_eq!(begun.last_branch.unwrap().branch, "2.0");
}

#[gpui_kit::test]
fn its_images_come_back_with_it(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("one.png");
    std::fs::write(&path, png(4, 4, 40)).unwrap();
    let answers = |app: &Staged| {
        app.answers("store_chat_image", |given| Ok(given.clone()));
        app.answers("read_chat_image", |_| Err("Gone.".into()));
    };
    let mut stand = open_with(idle(), at(ONE), answers, cx);
    stand.composer.update(stand.cx, |composer, cx| {
        composer.attach(vec![Source::File(path)], cx);
    });
    settle(stand.cx);
    stand.fill("With a picture");
    settle(stand.cx);
    disk_fills(&stand.app);
    stand.press("enter");
    settle(stand.cx);
    let names = |stand: &mut Stand| -> Vec<String> {
        stand.composer.read_with(stand.cx, |composer, _| {
            let images = composer.content.images.iter();
            images.map(|image| image.name.to_string()).collect()
        })
    };
    assert_eq!(names(&mut stand), ["one.png"]);
    let last = stand.app.asked("save_drafts").pop().unwrap();
    assert_eq!(last["drafts"]["drafts"][0]["images"][0]["name"], "one.png");
    disk_has_room(&stand.app);
    stand.press("enter");
    settle(stand.cx);
    let chat = stand.app.chat(ONE).unwrap();
    assert_eq!(chat["messages"][2]["images"][0]["name"], "one.png");
    assert_eq!(names(&mut stand), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_rewind_can_still_be_undone_after_a_message_nothing_could_keep(cx: &mut TestAppContext) {
    let mut rewound = chat(ONE, "Idle", codex(), json!({}));
    rewound["rewind"] = json!({ "createdAt": "2026-12-22T09:30:00.000Z",
        "removed": [message("later", "user", "Taken out", json!({}))] });
    let mut stand = open(workspace(vec![rewound]), at(ONE), cx);
    assert!(stand.shows("undo-rewind"));
    disk_fills(&stand.app);
    stand.fill(LOGIN);
    stand.press("enter");
    settle(stand.cx);
    disk_has_room(&stand.app);
    // Any later save of the chat leaves what the rewind took out where it is.
    stand.click("fast");
    let removed = &stand.app.chat(ONE).unwrap()["rewind"]["removed"];
    assert_eq!(removed[0]["blocks"][0]["text"], "Taken out");
    assert!(stand.shows("undo-rewind"));
    // One that goes ends it.
    stand.fill(LOGIN);
    stand.press("enter");
    settle(stand.cx);
    assert!(!stand.shows("undo-rewind"));
    stand.ends(ONE, "complete");
    assert!(stand.app.chat(ONE).unwrap().get("rewind").is_none());
    assert_eq!(stand.sent()[1]["rewound"], true);
}

#[gpui_kit::test]
fn a_queued_message_is_the_saved_draft_until_the_queue_is_saved(cx: &mut TestAppContext) {
    let running = chat(ONE, "Runs", codex(), json!({ "status": "running" }));
    let mut stand = open(workspace(vec![running]), at(ONE), cx);
    stand
        .app
        .answers("change_workspace", |_| Err(FULL.to_owned()));
    stand.fill("Follow-up");
    stand.press("enter");
    settle(stand.cx);
    // It waits in the queue the window shows, which cannot be saved yet.
    assert_eq!(stand.text(), "");
    assert!(stand.shows("queued"));
    assert_eq!(stand.saved(), ["Follow-up"]);
    stand.app.goes_on("change_workspace");
    stand.click("fast");
    settle(stand.cx);
    assert_eq!(stand.queued(), ["Follow-up"]);
    assert_eq!(stand.saved(), Vec::<String>::new());
}

#[gpui_kit::test]
fn nothing_waits_under_a_device_that_is_not_known(cx: &mut TestAppContext) {
    let running = chat(ONE, "Runs", codex(), json!({ "status": "running" }));
    let mut workspace = workspace(vec![running]);
    workspace["installation"] = Value::Null;
    let mut stand = open(workspace, at(ONE), cx);
    stand.fill("Follow-up");
    stand.press("enter");
    settle(stand.cx);
    assert!(stand.queued().is_empty());
    assert_eq!(stand.text(), "Follow-up");
    assert_eq!(
        stand.notice().as_deref(),
        Some("This computer is not known yet.")
    );
}

#[gpui_kit::test]
fn retry_goes_over_no_chat_that_lacks_its_message(cx: &mut TestAppContext) {
    let failed = json!({ "status": "error", "error": "It broke." });
    let mut stand = open(
        workspace(vec![chat(ONE, "Failed", codex(), failed)]),
        at(ONE),
        cx,
    );
    // The app holds the chat without the message the window shows.
    let mut lacks = chat(ONE, "Failed", codex(), json!({}));
    lacks["messages"].as_array_mut().unwrap().remove(0);
    lacks["messages"][0]["id"] = "earlier".into();
    stand
        .app
        .answers("read_saved_chats", move |_| Ok(json!([lacks])));
    let id = SharedString::from(ONE);
    stand.cx.update(|_, cx| composer::retry(&id, cx));
    settle(stand.cx);
    assert!(stand.sent().is_empty());
    assert_eq!(
        stand.told().as_deref(),
        Some("The message to answer is no longer in this chat. Send it again.")
    );
    // One that has it is asked again.
    stand.app.goes_on("read_saved_chats");
    stand.cx.update(|_, cx| composer::retry(&id, cx));
    settle(stand.cx);
    assert_eq!(stand.sent().len(), 1);
    assert_eq!(kept(&stand, ONE), ["Begin"]);
}

#[gpui_kit::test]
fn a_task_whose_runs_cannot_be_saved_stays_a_new_chat(cx: &mut TestAppContext) {
    let answers = |app: &Staged| {
        app.answers("create_comparison_worktrees", |_| {
            let tree = json!({ "path": "C:\\data\\run", "branch": "b" });
            Ok(json!({ "snapshot": "abc", "worktrees": [tree, tree, tree] }))
        });
        app.answers("remove_comparison_worktrees", |_| Ok(Value::Null));
        app.answers("manage_repository", |_| Ok(json!({ "repository": true })));
    };
    let mut stand = open_with(workspace(vec![]), Place::NewChat, answers, cx);
    stand.fill("Fix the parser");
    stand.click("compare");
    disk_fills(&stand.app);
    stand.click("send");
    settle(stand.cx);
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.text(), "Fix the parser");
    assert_eq!(stand.saved(), ["Fix the parser"]);
    assert!(stand.sent().is_empty(), "no run begins without its task");
    let made = stand.app.asked("create_comparison_worktrees");
    let removed = stand.app.asked("remove_comparison_worktrees");
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0]["comparisonId"], made[0]["comparisonId"]);
    disk_has_room(&stand.app);
    stand.click("send");
    settle(stand.cx);
    let sent = stand.sent();
    assert_eq!(sent.len(), 3);
    for sent in sent {
        let id = sent["conversationId"].as_str().unwrap();
        assert_eq!(kept(&stand, id), ["Fix the parser"]);
    }
    assert_eq!(stand.saved(), Vec::<String>::new());
}
