//! What the app follows of its chats whichever window shows them: the count, the marks and alerts of
//! those that finished, and shutting down once none is left at work.
use super::*;
use crate::{
    kit::css,
    sidebar::{shutdown::shutdown, watch::watch},
    testing::{click, keys},
};

/// What the computer was asked to alert of.
fn alerts(staged: &Staged) -> Vec<(String, String)> {
    let asked = staged.asked("desktop_notification").into_iter();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let told = asked.map(|asked| {
        let notice = &asked["notice"];
        (text(&notice["kind"]), text(&notice["conversationId"]))
    });
    told.collect()
}

fn count(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| watch(cx).read(cx).pending())
}

/// Two chats, the first of them at work and the second open.
fn one_at_work(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let chats = vec![
        running("first", "First task", "14:50", json!({})),
        chat("second", "Second task", "14:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "second", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    (staged, cx)
}

#[gpui_kit::test]
fn a_chat_that_finishes_out_of_sight_is_marked_until_it_is_opened(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    assert_eq!(alerts(&staged), [("complete".into(), "first".into())]);
    assert_eq!(count(cx), 0, "it is there to be read, and needs nobody");
    click("chat:first", cx);
    assert_eq!(label("chat:first", cx), "First task");
    assert_eq!(alerts(&staged).len(), 1);
}

#[gpui_kit::test]
fn what_needs_the_user_is_one_number(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    assert_eq!(count(cx), 0, "neither one at work nor one at rest");
    // One that failed out of sight, until it is looked at.
    staged.ends("first-run", "error");
    settle(cx);
    assert_eq!(count(cx), 1);
    // And a run that asks, which no chat of its user's tells of.
    let run = |id: &str, asks: bool| {
        let run = json!({ "kind": "run", "mode": "dynamic", "status": "running", "createdAt": NOW,
            "questions": usize::from(asks) });
        flow(id, "Sounds", run)
    };
    keeps(vec![run("asks", true), run("works", false)], &staged, cx);
    assert_eq!(count(cx), 2);
    let told = read("pending-chats", cx).expect("what is told of the count");
    assert_eq!(told["label"], "2 need you");
    let said = "Now, 2 need you, 1 working, 0 waiting, 0 finished";
    assert_eq!(
        label("now", cx),
        said,
        "Now says the same, and has a light for each run"
    );
    click("chat:first", cx);
    assert_eq!(count(cx), 1);
}

#[gpui_kit::test]
fn the_chat_being_read_never_alerts(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    click("chat:first", cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert!(alerts(&staged).is_empty());
    assert_eq!(label("chat:first", cx), "First task");
}

#[gpui_kit::test]
fn a_reply_that_ends_behind_a_page_marks_its_chat(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    click("chat:first", cx);
    click("foot/usage", cx);
    assert_eq!(shown(cx), None);
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    assert_eq!(alerts(&staged).len(), 1);
    // The same button goes back to the chat, which is read then.
    click("foot/usage", cx);
    assert_eq!(shown(cx).as_deref(), Some("first"));
    assert_eq!(label("chat:first", cx), "First task");
}

/// Customize has the place of the chat and of the list: what comes of that chat is news as behind any page, until its
/// reader is back at it.
#[gpui_kit::test]
fn a_reply_that_ends_behind_customize_marks_its_chat(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    click("chat:first", cx);
    let customize = |part: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::frame::customize(part, cx));
        settle(cx);
    };
    let is_unread =
        |cx: &mut VisualTestContext| cx.update(|_, cx| watch(cx).read(cx).is_unread("first"));
    customize("row", cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert!(is_unread(cx));
    assert_eq!(alerts(&staged), [("complete".into(), "first".into())]);
    customize("", cx);
    assert_eq!(shown(cx).as_deref(), Some("first"));
    assert!(!is_unread(cx));
    assert_eq!(label("chat:first", cx), "First task");
    // One that ends before their eyes is read, and stays so as Customize opens.
    staged.asked("desktop_notification");
    customize("row", cx);
    assert!(!is_unread(cx));
}

#[gpui_kit::test]
fn a_question_is_told_at_once(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    let options = json!([{ "label": "Disk", "description": "" }]);
    let question = json!({ "id": "q", "revision": 1, "status": "pending", "questions": [
        { "id": "a", "header": "Cache", "question": "Which cache?", "multiSelect": false,
            "options": options }] });
    staged.says(
        "first-run",
        vec![json!({ "kind": "question", "question": question })],
    );
    settle(cx);
    assert_eq!(alerts(&staged), [("attention".into(), "first".into())]);
    assert_eq!(count(cx), 1, "it waits for its user");
}

#[gpui_kit::test]
fn a_run_alerts_for_its_chats_and_an_assistant_for_itself(cx: &mut TestAppContext) {
    let chats = ["assistant", "orchestrator", "worker"].map(|id| {
        let title = format!("The {id}");
        running(id, &title, "14:50", json!({}))
    });
    let mut chats = chats.to_vec();
    chats.push(chat("open", "Open task", "14:00", json!({})));
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    let review = json!({ "chat": "assistant", "conversations": ["assistant"] });
    let sounds = json!({ "kind": "run", "mode": "dynamic", "status": "running", "createdAt": NOW,
        "chat": "orchestrator", "conversations": ["orchestrator", "worker"] });
    let flows = vec![
        flow("flow", "Review", review),
        flow("goal", "Sounds", sounds),
    ];
    keeps(flows, &staged, cx);
    for id in ["assistant", "orchestrator", "worker"] {
        let question = json!({ "id": format!("{id}-q"), "revision": 1, "status": "pending",
            "questions": [{ "id": "a", "header": "", "question": "Which?", "multiSelect": false,
                "options": [{ "label": "One", "description": "" }] }] });
        let asks = json!({ "kind": "question", "question": question });
        staged.says(&format!("{id}-run"), vec![asks]);
    }
    settle(cx);
    assert_eq!(alerts(&staged), [("attention".into(), "assistant".into())]);
}

#[gpui_kit::test]
fn what_a_runs_chat_started_ends_quietly_too(cx: &mut TestAppContext) {
    // Its starter was stopped, so what it does is no news of that chat's.
    let mut worker = chat("worker", "The worker", "14:50", json!({}));
    worker["messages"][1]["status"] = "cancelled".into();
    let helpers = ["helper", "asker"].map(|id| {
        let mut helper = running(id, &format!("The {id}"), "14:51", json!({}));
        with(&mut helper, json!({ "startedBy": { "chatId": "worker" } }));
        let asked = json!({ "senders": [{ "chatId": "worker", "name": "The worker" }] });
        with(&mut helper["messages"][0], asked);
        helper
    });
    let mut chats = vec![worker, chat("open", "Open task", "14:00", json!({}))];
    chats.extend(helpers);
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    let run = json!({ "kind": "run", "status": "running", "createdAt": NOW,
        "conversations": ["worker"] });
    keeps(vec![flow("goal", "Sounds", run)], &staged, cx);
    staged.ends("helper-run", "complete");
    settle(cx);
    assert!(alerts(&staged).is_empty(), "{:?}", alerts(&staged));
    // What one asks its user nobody else tells of.
    let question = json!({ "id": "q", "revision": 1, "status": "pending", "questions": [
        { "id": "a", "header": "", "question": "Which?", "multiSelect": false,
            "options": [{ "label": "One", "description": "" }] }] });
    staged.says(
        "asker-run",
        vec![json!({ "kind": "question", "question": question })],
    );
    settle(cx);
    assert_eq!(alerts(&staged), [("attention".into(), "asker".into())]);
}

/// A chat, a review at work for it that its agent started, and another chat.
fn with_a_review(first: Value) -> Value {
    let mut review = running("review", "Review", "14:51", json!({}));
    with(&mut review, json!({ "startedBy": { "chatId": "first" } }));
    let asked = json!({ "senders": [{ "chatId": "first", "name": "First task" }] });
    with(&mut review["messages"][0], asked);
    let second = chat("second", "Second task", "14:00", json!({}));
    workspace(vec![first, review, second], json!({}))
}

#[gpui_kit::test]
fn a_chat_finishes_once_its_agent_heard_from_the_one_it_started(cx: &mut TestAppContext) {
    let first = running("first", "First task", "14:50", json!({}));
    let (staged, cx) = open(with_a_review(first), "second", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    let unheard = |chats: Value, cx: &mut VisualTestContext| {
        tell("studio-workflows", json!({ "unheard": chats }), cx);
        settle(cx);
    };
    unheard(json!({ "review": "review-run" }), cx);
    // While the other works for it, the chat has not finished, though its reply ended.
    staged.ends("first-run", "complete");
    settle(cx);
    assert!(alerts(&staged).is_empty(), "{:?}", alerts(&staged));
    assert_eq!(label("chat:first", cx), "First task, waits for Review");
    // Nor has it as the other ends, which its agent is about to hear.
    staged.ends("review-run", "complete");
    settle(cx);
    assert!(!has("started:review", cx), "it is its starter's news");
    assert_eq!(label("chat:first", cx), "First task, waits for Review");
    assert!(alerts(&staged).is_empty(), "{:?}", alerts(&staged));
    unheard(json!({}), cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    assert_eq!(alerts(&staged), [("complete".into(), "first".into())]);
}

/// An agent wrote to a chat of the user's that it did not start: what it needs is its own news, with which it goes
/// on, and what the user had it write there is theirs.
#[gpui_kit::test]
fn a_chat_that_answers_another_s_agent_says_nothing_to_its_user(cx: &mut TestAppContext) {
    let first = running("first", "First task", "14:50", json!({}));
    let asked = |id: &str, title: &str, more: Value| {
        let mut own = running(id, title, "14:51", json!({}));
        let sender = json!({ "senders": [{ "chatId": "first", "name": "First task" }] });
        with(&mut own["messages"][0], sender);
        with(&mut own["messages"][0], more);
        own
    };
    let chats = vec![
        first,
        asked("needed", "Its helper", json!({ "answerTo": "first" })),
        asked("wished", "Told to go on", json!({})),
        chat("open", "Open task", "14:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    let owes = |asked: Value, cx: &mut VisualTestContext| {
        tell("studio-workflows", json!({ "asked": asked }), cx);
        settle(cx);
    };
    owes(json!({ "first": ["needed"] }), cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(label("chat:first", cx), "First task, waits for Its helper");
    staged.ends("needed-run", "complete");
    settle(cx);
    assert_eq!(label("chat:needed", cx), "Its helper");
    assert_eq!(label("chat:first", cx), "First task, waits for Its helper");
    assert!(alerts(&staged).is_empty(), "{:?}", alerts(&staged));
    owes(json!({}), cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    staged.ends("wished-run", "complete");
    settle(cx);
    assert_eq!(label("chat:wished", cx), "Told to go on, new reply");
    let told = ["first", "wished"].map(|chat| ("complete".to_owned(), chat.to_owned()));
    assert_eq!(alerts(&staged), told);
}

/// One that ended unread and then failed another chat's agent has done what its user asked, and says so.
#[gpui_kit::test]
fn a_chat_that_failed_another_s_agent_keeps_what_its_user_has_yet_to_read(cx: &mut TestAppContext) {
    let mut own = running("own", "Moves the updates", "14:50", json!({}));
    let mut answer = own["messages"][1].clone();
    with(
        &mut answer,
        json!({ "id": "answer", "runId": "answer-run", "status": "error", "error": "Overloaded" }),
    );
    let asked = json!({ "id": "asked", "role": "user", "status": "complete", "createdAt": NOW,
        "blocks": [], "senders": [{ "chatId": "open", "name": "Open task" }], "answerTo": "open" });
    let chats = vec![own.clone(), chat("open", "Open task", "14:00", json!({}))];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    own["messages"][1]["status"] = "complete".into();
    own["messages"]
        .as_array_mut()
        .unwrap()
        .extend([asked, answer]);
    staged.saves("own", own);
    staged.ends("own-run", "complete");
    tell("studio-sync", json!({ "chats": ["own"] }), cx);
    settle(cx);
    assert_eq!(label("chat:own", cx), "Moves the updates, new reply");
    assert_eq!(alerts(&staged), [("complete".into(), "own".into())]);
}

#[gpui_kit::test]
fn a_started_chat_ends_quietly_whatever_became_of_its_starter(cx: &mut TestAppContext) {
    let mut first = chat("first", "First task", "14:50", json!({}));
    first["messages"][1]["status"] = "error".into();
    let mut workspace = with_a_review(first);
    // As versions 1.5.10 to 2.0.1 saved the message its starter sent it.
    let asked = &mut workspace["conversations"][1]["messages"][0];
    asked["senders"][0]["result"] = "complete".into();
    let (staged, cx) = open(workspace, "second", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    staged.ends("review-run", "complete");
    settle(cx);
    assert!(alerts(&staged).is_empty(), "{:?}", alerts(&staged));
}

#[test]
fn a_chat_that_nothing_wakes_has_finished_whatever_it_started() {
    type Change = fn(&mut Value);
    let waits = |change: Change| {
        let first = chat("first", "First task", "14:50", json!({}));
        let mut workspace = with_a_review(first);
        change(&mut workspace);
        let mut cx = TestAppContext::single();
        let (_, cx) = open(workspace, "second", &mut cx);
        cx.update(|_, cx| watch(cx).read(cx).monitored().contains("first"))
    };
    assert!(waits(|_| {}));
    let changes: [(&str, Change); 6] = [
        ("one put away", |it| {
            it["conversations"][0]["archived"] = true.into();
        }),
        ("one rewound", |it| {
            it["conversations"][0]["rewind"] = json!({ "removed": [], "createdAt": NOW });
        }),
        ("one its user stopped", |it| {
            it["conversations"][0]["messages"][1]["status"] = "cancelled".into();
        }),
        ("one whose account is signed out", |it| {
            it["accounts"]["statuses"]["mine"]["auth"] = "login".into();
        }),
        ("one whose account is used up", |it| {
            let week = json!({ "id": "seven_day", "label": "Weekly", "usedPercent": 100,
                "windowMinutes": 10080, "resetsAt": 4_102_444_800_i64, "bucket": "claude" });
            it["accounts"]["usage"] =
                json!({ "mine": { "provider": "claude", "checkedAt": 1, "windows": [week] } });
        }),
        ("one that started a chat to stand apart", |it| {
            it["conversations"][1]["startedBy"]["apart"] = true.into();
        }),
    ];
    for (which, change) in changes {
        assert!(!waits(change), "{which} waits");
    }
}

#[gpui_kit::test]
fn a_chat_a_monitor_keeps_at_work_finishes_as_it_ends(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    let tells = |runs: bool, on: bool, cx: &mut VisualTestContext| {
        let run = json!({ "id": "m", "runId": "first-run", "kind": "monitor", "label": "Watch it",
            "elapsedMs": 1 });
        let runs = if runs { json!([run]) } else { json!([]) };
        let told = json!({ "kind": "snapshot", "conversationId": "first", "runs": runs,
            "monitored": on });
        tell(agent_studio_core::background_work::EVENT, told, cx);
        settle(cx);
    };
    let watches = |on: bool, cx: &mut VisualTestContext| tells(on, on, cx);
    watches(true, cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(label("chat:first", cx), "First task, a monitor watches");
    assert!(alerts(&staged).is_empty());
    // What it reported begins another turn in a moment, for which the chat goes on.
    tells(false, true, cx);
    assert_eq!(label("chat:first", cx), "First task, acting on its monitor");
    watches(false, cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    assert_eq!(alerts(&staged), [("complete".into(), "first".into())]);
}

#[gpui_kit::test]
fn a_failed_reply_needs_its_reader_whatever_its_monitor_does(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    let run = json!({ "id": "m", "runId": "first-run", "kind": "monitor", "label": "Watch it",
        "elapsedMs": 1 });
    let told = json!({ "kind": "snapshot", "conversationId": "first", "runs": [run],
        "monitored": true });
    tell(agent_studio_core::background_work::EVENT, told, cx);
    staged.ends("first-run", "error");
    settle(cx);
    assert_eq!(label("chat:first", cx), "First task, failed");
    assert_eq!(count(cx), 1);
    let (light, texts) = shines("chat:first", cx);
    let light = light.map(|light| css(Hsla { a: 1., ..light }));
    assert_eq!(light, Some(hue(Hue::Red)), "and so says all of its row");
    assert_eq!(texts, ["First task", "10m ago", "!"]);
    // Once that was seen the monitor is what there is to tell.
    click("chat:first", cx);
    click("chat:second", cx);
    assert_eq!(label("chat:first", cx), "First task, a monitor watches");
}

#[gpui_kit::test]
fn what_a_chat_did_for_its_starter_is_no_news_where_it_stands_by_itself(cx: &mut TestAppContext) {
    let first = running("first", "First task", "14:50", json!({}));
    let mut workspace = with_a_review(first);
    let pin = json!([{ "conversationId": "review", "at": NOW }]);
    with(&mut workspace, json!({ "pins": pin }));
    let (staged, cx) = open(workspace, "second", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    assert_eq!(label("chat:review", cx), "Review, studio, working");
    staged.ends("review-run", "complete");
    settle(cx);
    assert_eq!(label("chat:review", cx), "Review, studio");
    // It is quiet, as one that was read: its light is that, and no more.
    let (light, _) = shines("chat:review", cx);
    assert!(light.is_some_and(|light| light.a < 0.4), "{light:?}");
}

/// The app's own compaction of a chat that is idle is no work of its agent's, and no reply that could fail.
#[gpui_kit::test]
fn a_chat_compacted_while_it_is_idle_stays_its_reader_s_turn(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    staged.ends("first-run", "complete");
    settle(cx);
    let becomes = |status: &str, cx: &mut VisualTestContext| {
        let mut chat = staged.chat("first").unwrap();
        let messages = chat["messages"].as_array_mut().unwrap();
        messages.truncate(2);
        let mut asked = messages[0].clone();
        with(
            &mut asked,
            json!({ "id": "asks", "idleCompact": true, "createdAt": NOW }),
        );
        let mut reply = messages[1].clone();
        let own = json!({ "id": "compacts", "runId": "compacts-run", "status": status,
            "idleCompact": true, "compact": true, "createdAt": NOW, "blocks": [] });
        with(&mut reply, own);
        messages.extend([asked, reply]);
        let taken = json!({ "chats": [{ "id": "first", "file": status, "chat": chat }] });
        staged.answers("adopt_chats", move |_| Ok(taken.clone()));
        tell("studio-sync", json!({ "chats": ["first"] }), cx);
        settle(cx);
    };
    becomes("running", cx);
    assert_eq!(label("chat:first", cx), "First task, compacting");
    assert!(
        shines("chat:first", cx).0.is_some(),
        "it does not step back"
    );
    // Beside a Monitor that keeps the chat at work it does.
    let keeps = |on: bool, cx: &mut VisualTestContext| {
        let run = json!({ "id": "m", "runId": "first-run", "kind": "monitor", "label": "Watch it",
            "elapsedMs": 1 });
        let runs = if on { json!([run]) } else { json!([]) };
        let told = json!({ "kind": "snapshot", "conversationId": "first", "runs": runs,
            "monitored": on });
        tell(agent_studio_core::background_work::EVENT, told, cx);
        settle(cx);
        shines("chat:first", cx).0.is_none()
    };
    assert!(keeps(true, cx));
    assert_eq!(label("chat:first", cx), "First task, compacting");
    assert!(!keeps(false, cx));
    becomes("error", cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    let light = shines("chat:first", cx)
        .0
        .map(|light| css(Hsla { a: 1., ..light }));
    assert_eq!(light, Some(hue(Hue::Green)));
}

#[gpui_kit::test]
fn a_chat_another_computer_finished_waits_for_its_word(cx: &mut TestAppContext) {
    let theirs = json!({ "settings": { "provider": "claude", "model": "opus",
        "connectionId": "theirs" } });
    let chats = vec![
        chat("away", "Long run", "14:50", theirs),
        chat("open", "Open chat", "14:00", json!({})),
    ];
    let mut workspace = workspace(chats, json!({}));
    let fleet = &mut workspace["fleet"];
    let server = json!({ "id": "server", "computerId": "vps", "name": "Linux",
        "platform": "linux" });
    fleet["environments"].as_array_mut().unwrap().push(server);
    let connection = json!({ "id": "theirs", "environmentId": "server", "accountId": "me",
        "profile": "existing" });
    fleet["connections"]
        .as_array_mut()
        .unwrap()
        .push(connection);
    let says = json!([{ "environmentId": "server", "online": true, "monitoring": [] }]);
    workspace["accounts"]["presence"] = says.clone();
    let (staged, cx) = open(workspace, "open", cx);
    staged.answers("desktop_notification", |_| Ok(Value::Null));
    let heard = json!({ "peers": says, "work": [] });
    staged.answers("relay_devices", move |_| Ok(heard.clone()));
    staged.holds("relay_devices");
    // The sync brings another reply of it, which ended there.
    let mut synced = staged.chat("away").unwrap();
    let mut again = synced["messages"][1].clone();
    with(
        &mut again,
        json!({ "id": "again", "runId": "again-run", "createdAt": NOW }),
    );
    synced["messages"].as_array_mut().unwrap().push(again);
    let taken = json!({ "chats": [{ "id": "away", "file": "synced", "chat": synced }] });
    staged.answers("adopt_chats", move |_| Ok(taken.clone()));
    tell("studio-sync", json!({ "chats": ["away"] }), cx);
    settle(cx);
    // It may go on there by a Monitor: that it ended is no news yet, nor is it told of as read.
    assert_eq!(label("chat:away", cx), "Long run, working");
    assert!(alerts(&staged).is_empty());
    // It says what it said before: nothing of the chat goes on there.
    staged.lets_go("relay_devices");
    settle(cx);
    assert_eq!(label("chat:away", cx), "Long run, new reply");
    assert_eq!(alerts(&staged), [("complete".into(), "away".into())]);
}

#[gpui_kit::test]
fn the_computer_stays_on_while_changes_cannot_be_saved(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    has_all(cx);
    for call in ["set_shutdown_watch", "shutdown_watch"] {
        staged.answers(call, |_| Ok(json!({ "running": [] })));
    }
    staged.answers("shut_down_computer", |_| Ok(json!("shutting")));
    let counts_down = |cx: &mut VisualTestContext| {
        click("shut-down", cx);
        for _ in 0..70 {
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            settle(cx);
        }
    };
    staged.answers("change_workspace", |_| Err("The disk is full.".into()));
    point_at("chat:second", cx);
    click("chat:second/archive", cx);
    counts_down(cx);
    assert!(staged.asked("shut_down_computer").is_empty());
    assert!(!cx.update(|_, cx| shutdown(cx).read(cx).is_on()));
    let told = cx.update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    let why = "Changes could not be saved: The disk is full.";
    assert_eq!(told.as_deref(), Some(why));
    // What waited is saved first once it can be.
    staged.recovers("change_workspace");
    counts_down(cx);
    assert_eq!(staged.chat("second").unwrap()["archived"], true);
    assert_eq!(staged.asked("shut_down_computer").len(), 1);
}

#[gpui_kit::test]
fn the_computer_turns_off_once_every_chat_finished(cx: &mut TestAppContext) {
    let (staged, cx) = one_at_work(cx);
    has_all(cx);
    staged.answers("set_shutdown_watch", |_| Ok(json!({ "running": [] })));
    staged.answers("shutdown_watch", |_| Ok(json!({ "running": [] })));
    let hint = |cx: &mut VisualTestContext| cx.update(|_, cx| shutdown(cx).read(cx).hint());
    let on = |cx: &mut VisualTestContext| cx.update(|_, cx| shutdown(cx).read(cx).is_on());
    click("shut-down", cx);
    assert_eq!(hint(cx), "Shut down when chats finish · Waiting for 1 chat");
    assert!(
        !has("shutdown", cx),
        "nothing counts down while a reply runs"
    );
    let look = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(3));
        settle(cx);
    };
    staged.ends("first-run", "complete");
    look(cx);
    assert!(has("shutdown", cx));
    // A key pressed by chance keeps the computer on.
    keys("enter", cx);
    assert!(!has("shutdown", cx));
    assert!(!on(cx));
    assert_eq!(hint(cx), "Shut down when chats finish");
    let armed: Vec<Value> = staged.asked("set_shutdown_watch");
    let armed: Vec<bool> = armed.iter().map(|asked| asked["armed"] == true).collect();
    assert_eq!(armed, [true, false]);
    // A reply another device began here ends the countdown.
    click("shut-down", cx);
    look(cx);
    assert!(has("shutdown", cx));
    staged.answers("shutdown_watch", |_| Ok(json!({ "running": ["phone"] })));
    look(cx);
    assert!(!has("shutdown", cx));
    assert!(on(cx));
}
