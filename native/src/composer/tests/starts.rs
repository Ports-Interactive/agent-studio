//! New chats whose start is prepared first: in a worktree of their own (worktrees/), or as the runs
//! of a comparison (comparisons/).
use super::*;
use crate::{
    comparisons,
    composer::drafts::{
        Drafts,
        saved::{Content, Key},
    },
    worktrees,
};

/// What the app tells of a folder's repository, but for where a worktree of it goes.
fn read() -> Value {
    json!({ "repository": true, "current": "main", "default": "main",
        "branches": [{ "name": "main" }] })
}

/// Has the app make a worktree as it is asked for one.
fn repositories(app: &Staged) {
    app.answers("release_conversation", |_| Ok(Value::Null));
    app.answers("manage_repository", |asked| {
        Ok(match asked["request"]["op"].as_str() {
            Some("branches") => read(),
            Some("create") => json!({ "path": "C:\\data\\made", "branch": "agent-studio/made",
                "base": "main" }),
            _ => Value::Null,
        })
    });
    app.answers("create_comparison_worktrees", |asked| {
        let trees = 1..=asked["count"].as_u64().unwrap();
        let trees = trees.map(|run| json!({ "path": format!("C:\\data\\{run}"), "branch": "b" }));
        Ok(json!({ "snapshot": "abc", "worktrees": trees.collect::<Vec<_>>() }))
    });
}

/// The same of a computer that says first where a worktree goes, as each does from 2.0.5 on.
fn telling(app: &Staged) {
    repositories(app);
    app.answers("manage_repository", |asked| {
        Ok(match asked["request"]["op"].as_str() {
            Some("branches") => json!({ "repository": true, "current": "main",
                "default": "main", "branches": [{ "name": "main" }],
                "apart": { "before": "C:\\data\\", "after": "\\app" } }),
            _ => Value::Null,
        })
    });
}

/// Has the app answer both that a start asks of such a computer: how the folder is, and then its worktree.
fn is_made(stand: &mut Stand) {
    let made = json!({ "path": "C:\\data\\made", "branch": "b", "base": "main" });
    for answer in [read(), made] {
        stand.app.release("manage_repository", Ok(answer));
        settle(stand.cx);
    }
}

/// A new chat that starts in a worktree of its own.
fn apart(stand: &mut Stand) -> SharedString {
    let id = stand.cx.update(|_, cx| {
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| {
            let id = next.scratch().unwrap().id.clone();
            next.change_scratch(&id, |scratch| scratch.worktree = Some(true), cx);
            id
        })
    });
    settle(stand.cx);
    id
}

#[gpui_kit::test]
fn a_new_chat_begins_in_the_worktree_made_for_it(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, repositories, cx);
    apart(&mut stand);
    stand.click("message");
    stand.types("Fix @src");
    stand.press("tab");
    stand.click("send");
    let chat = chat_of(stand.place());
    let kept = stand.app.chat(&chat).unwrap();
    assert_eq!(kept["location"]["path"], "C:\\data\\made");
    assert_eq!(kept["worktree"]["branch"], "agent-studio/made");
    let made = stand.app.asked("manage_repository");
    let made = made.iter().find(|asked| asked["request"]["op"] == "create");
    assert_eq!(made.unwrap()["request"]["id"], *chat);
    // A file named in the folder is the worktree's own.
    let mention = &stand.sent()[0]["message"]["mentions"][0];
    assert_eq!(mention["path"], "C:\\data\\made/src/my file.ts");
    assert!(stand.scratches().is_empty());
}

#[gpui_kit::test]
fn a_new_chat_shows_before_its_worktree_is_there(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, telling, cx);
    apart(&mut stand);
    // Whatever is asked of the folder from here on is not answered.
    stand.app.holds("manage_repository");
    stand.click("message");
    stand.types("Fix @src");
    stand.press("tab");
    stand.click("send");
    let chat = chat_of(stand.place());
    let kept = stand.app.chat(&chat).unwrap();
    let branch = kept["worktree"]["branch"].as_str().unwrap();
    let called = branch.strip_prefix("agent-studio/").unwrap();
    assert!(
        called.starts_with("fix-") && called.ends_with(&chat[..6]),
        "{called}"
    );
    assert_eq!(kept["worktree"]["id"], *chat);
    assert_eq!(kept["worktree"]["base"], "main");
    let path = format!("C:\\data\\{called}\\app");
    assert_eq!(kept["location"]["path"], path);
    // Its message went, with the files it names in the worktree, and its reply runs.
    let mention = &stand.sent()[0]["message"]["mentions"][0];
    assert_eq!(mention["path"], format!("{path}/src/my file.ts"));
    let runs = |cx: &App| {
        let row = cx.model().workspace.read(cx).row(&chat);
        row.is_some_and(|row| row.running().is_some())
    };
    assert!(stand.cx.update(|_, cx| runs(cx)));
    assert!(stand.scratches().is_empty());
    // What is written meanwhile is the next message.
    stand.fill("And test it");
    stand.press("enter");
    assert_eq!(stand.queued(), ["And test it"]);
}

#[gpui_kit::test]
fn a_chat_that_is_being_prepared_waits_and_can_be_called_off(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, repositories, cx);
    apart(&mut stand);
    settle(stand.cx);
    stand.app.holds("manage_repository");
    stand.fill("Fix the login");
    stand.click("send");
    let preparing = stand.cx.update(|_, cx| worktrees::preparing(cx));
    assert!(preparing.unwrap().can_stop);
    assert_eq!(stand.button(), ("Send", false));
    stand.click("message");
    stand.types("ignored");
    assert_eq!(stand.text(), "Fix the login", "its text waits too");
    stand.cx.update(|_, cx| worktrees::give_up(cx));
    settle(stand.cx);
    assert_eq!(stand.place(), Place::NewChat);
    assert_eq!(stand.text(), "Fix the login");
    assert_eq!(stand.button(), ("Send", true));
    assert!(stand.sent().is_empty());
}

#[gpui_kit::test]
fn a_start_that_fails_keeps_the_message_wherever_its_user_went(cx: &mut TestAppContext) {
    let chats = vec![chat(ONE, "First", codex(), json!({}))];
    let mut stand = open_with(workspace(chats), Place::NewChat, repositories, cx);
    let id = apart(&mut stand);
    settle(stand.cx);
    let full = || Err("The disk is full.".to_owned());
    stand.app.holds("manage_repository");
    stand.fill("Fix the login");
    stand.click("send");
    stand.app.release("manage_repository", full());
    settle(stand.cx);
    assert_eq!(stand.notice().as_deref(), Some("The disk is full."));
    assert_eq!(stand.text(), "Fix the login");
    // Left meanwhile, it is told atop the window.
    stand.click("send");
    stand.chat(ONE);
    stand.app.release("manage_repository", full());
    settle(stand.cx);
    let told = "A new chat could not start: The disk is full.";
    assert_eq!(stand.told().as_deref(), Some(told));
    assert_eq!(stand.notice(), None);
    let next = stand.cx.update(|_, cx| cx.model().next.clone());
    next.update(stand.cx, |next, cx| next.open(&id, How::Here, cx));
    settle(stand.cx);
    assert_eq!(stand.text(), "Fix the login");
}

#[gpui_kit::test]
fn a_chat_left_as_it_is_prepared_begins_out_of_sight(cx: &mut TestAppContext) {
    let chats = vec![chat(ONE, "First", codex(), json!({}))];
    let mut stand = open_with(workspace(chats), Place::NewChat, repositories, cx);
    apart(&mut stand);
    settle(stand.cx);
    stand.app.holds("manage_repository");
    stand.fill("Fix the login");
    stand.click("send");
    stand.chat(ONE);
    stand.fill("Meanwhile");
    is_made(&mut stand);
    assert_eq!(stand.last_text(), "Fix the login");
    assert_eq!(stand.place(), Place::Chat(ONE.into()));
    assert_eq!(stand.text(), "Meanwhile");
    assert!(stand.scratches().is_empty());
}

#[gpui_kit::test]
fn other_chats_take_messages_while_one_is_prepared(cx: &mut TestAppContext) {
    let running = chat(TWO, "Runs", codex(), json!({ "status": "running" }));
    let chats = vec![chat(ONE, "First", codex(), json!({})), running];
    let mut stand = open_with(workspace(chats), Place::NewChat, repositories, cx);
    apart(&mut stand);
    settle(stand.cx);
    stand.app.holds("manage_repository");
    stand.fill("Fix the login");
    stand.click("send");
    assert_eq!(stand.button(), ("Send", false));
    stand.chat(ONE);
    stand.fill("Meanwhile");
    assert_eq!(stand.button(), ("Send", true));
    stand.press("enter");
    assert_eq!(stand.last_text(), "Meanwhile");
    stand.chat(TWO);
    stand.fill("And this after it");
    stand.press("enter");
    assert_eq!(stand.queued(), ["And this after it"]);
    // The one that was prepared begins all the same.
    is_made(&mut stand);
    assert_eq!(stand.last_text(), "Fix the login");
}

/// Another device goes on with the new chat the window shows: it holds `text` now.
fn written_elsewhere(stand: &mut Stand, text: &str) {
    stand.cx.update(|_, cx| {
        let id = cx.model().next.read(cx).scratch().unwrap().id.clone();
        let content = Content {
            text: text.to_owned().into(),
            ..Content::default()
        };
        Drafts::of(cx).update(cx, |drafts, cx| {
            drafts.replace(&Key::scratch(&id), content, cx);
        });
    });
    settle(stand.cx);
}

/// The worktrees the app makes for two runs.
fn three_trees() -> Result<Value, String> {
    let tree = json!({ "path": "C:\\data\\run", "branch": "b" });
    Ok(json!({ "snapshot": "abc", "worktrees": [tree, tree, tree] }))
}

#[gpui_kit::test]
fn what_another_device_writes_while_a_chat_is_prepared_waits_in_it(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, repositories, cx);
    apart(&mut stand);
    settle(stand.cx);
    stand.app.holds("manage_repository");
    stand.fill("Fix the login");
    stand.click("send");
    written_elsewhere(&mut stand, "Fix the login today");
    is_made(&mut stand);
    chat_of(stand.place());
    assert_eq!(stand.last_text(), "Fix the login");
    assert_eq!(stand.text(), "Fix the login today");
    assert!(stand.scratches().is_empty());
}

#[gpui_kit::test]
fn a_task_stays_as_it_is_while_its_runs_are_prepared(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, repositories, cx);
    stand.fill("Fix the parser");
    stand.click("compare");
    stand.app.holds("create_comparison_worktrees");
    stand.click("send");
    assert!(stand.cx.update(|_, cx| comparisons::preparing(cx)));
    stand.click("message");
    stand.types("ignored");
    assert_eq!(stand.text(), "Fix the parser");
    stand
        .app
        .release("create_comparison_worktrees", three_trees());
    settle(stand.cx);
    assert_eq!(stand.sent().len(), 3);
    assert_eq!(stand.text(), "");
}

#[gpui_kit::test]
fn what_another_device_writes_while_runs_are_prepared_stays_a_new_chat(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, repositories, cx);
    stand.fill("Fix the parser");
    stand.click("compare");
    stand.app.holds("create_comparison_worktrees");
    stand.click("send");
    written_elsewhere(&mut stand, "Fix the parser today");
    stand
        .app
        .release("create_comparison_worktrees", three_trees());
    settle(stand.cx);
    assert_eq!(stand.sent().len(), 3);
    assert_eq!(stand.last_text(), "Fix the parser");
    assert_eq!(stand.scratches(), ["Fix the parser today"]);
    assert_eq!(stand.saved(), ["Fix the parser today"]);
}

#[gpui_kit::test]
fn the_accounts_wait_while_the_user_chooses_between_them(cx: &mut TestAppContext) {
    let mut stand = open_page(workspace(vec![]), Place::NewChat, cx);
    let picking = |stand: &mut Stand| {
        let menu = stand.cx.update(|_, cx| crate::kit::open_menu(cx));
        menu.is_some_and(|menu| menu.read_with(stand.cx, |menu, _| menu.kind() == "engine"))
    };
    assert!(!picking(&mut stand));
    stand.click("engine");
    assert!(picking(&mut stand));
    stand.press("escape");
    assert!(!picking(&mut stand));
}

#[gpui_kit::test]
fn a_task_goes_to_every_run_of_its_comparison(cx: &mut TestAppContext) {
    let mut stand = open_with(workspace(vec![]), Place::NewChat, repositories, cx);
    stand.fill("Fix the parser");
    stand.click("compare");
    assert!(stand.cx.update(|_, cx| comparisons::comparing(cx)));
    assert!(stand.shows("compare-runs"));
    // It begins with who answers, another model of that agent and one of the other agent.
    stand.click("send");
    let sent = stand.sent();
    assert_eq!(sent.len(), 3);
    assert_ne!(sent[0]["conversationId"], sent[1]["conversationId"]);
    let with = |at: usize| {
        let chat = stand
            .app
            .chat(sent[at]["conversationId"].as_str().unwrap())
            .unwrap();
        let of = |what: &str| chat["settings"][what].as_str().unwrap().to_owned();
        (of("provider"), of("model"), of("connectionId"))
    };
    let own =
        |agent: &str, model: &str, account: &str| (agent.into(), model.into(), account.into());
    assert_eq!(with(0), own("codex", "", CODEX));
    assert_eq!(with(1), own("codex", "astra", CODEX));
    assert_eq!(with(2), own("claude", "", CLAUDE));
    assert_eq!(stand.last_text(), "Fix the parser");
    // The window shows them, and nothing is left of the draft.
    assert_eq!(*chat_of(stand.place()), sent[0]["conversationId"]);
    assert_eq!(stand.text(), "");
    assert!(stand.scratches().is_empty());
    assert_eq!(stand.saved(), Vec::<String>::new());
}
