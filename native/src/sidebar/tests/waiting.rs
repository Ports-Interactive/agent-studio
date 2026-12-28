//! What waits for the user, as the badge on the app's icon tells of it: how many chats and runs, and which of them
//! say something they have never read.
use super::*;
use crate::{sidebar, testing::click};
use std::{cell::Cell, rc::Rc};

/// How many need them, for an answer or as they failed, and of the others how many are unread, and how many read.
fn waits(cx: &mut VisualTestContext) -> (usize, usize, usize) {
    let waiting = cx.update(|_, cx| *sidebar::waiting_chats(cx).read(cx));
    (waiting.needs, waiting.unread, waiting.read)
}

/// The user goes to another program, and comes back.
fn leaves(cx: &mut VisualTestContext) {
    cx.deactivate_window();
    settle(cx);
}

fn comes_back(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.activate_window());
    settle(cx);
}

fn asks(run: &str, id: &str, status: &str, staged: &Staged, cx: &mut VisualTestContext) {
    let revision = if status == "pending" { 1 } else { 2 };
    let question = json!({ "id": id, "revision": revision, "status": status, "questions": [
        { "id": "a", "header": "", "question": "Which?", "multiSelect": false,
            "options": [{ "label": "One", "description": "" }] }] });
    staged.says(
        run,
        vec![json!({ "kind": "question", "question": question })],
    );
    settle(cx);
}

/// Two chats at work, one at rest and one of History, with the chat `shown` open.
fn four<'a>(shown: &str, cx: &'a mut TestAppContext) -> (Staged, &'a mut VisualTestContext) {
    let chats = vec![
        running("first", "First task", "14:50", json!({})),
        running("second", "Second task", "14:40", json!({})),
        chat("rests", "At rest", "14:00", json!({})),
        chat("gone", "Put away", "13:00", json!({ "archived": true })),
    ];
    open(workspace(chats, json!({})), shown, cx)
}

#[gpui_kit::test]
fn every_chat_in_use_waits_until_it_works_or_is_put_away(cx: &mut TestAppContext) {
    let (staged, cx) = four("rests", cx);
    assert_eq!(waits(cx), (0, 0, 1), "neither those at work nor History's");
    staged.ends("first-run", "complete");
    staged.ends("second-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (1, 1, 1), "one that failed needs them");
    click("chat:second", cx);
    assert_eq!(waits(cx), (0, 1, 2), "until they saw that");
    click("chat:first", cx);
    assert_eq!(waits(cx), (0, 0, 3), "reading one leaves it there");
    cx.update(|_, cx| crate::composer::say(&"second".into(), "Again", cx));
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 2), "it works again");
    cx.update(|_, cx| _ = sidebar::archive(&"rests".into(), cx));
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 1));
}

#[gpui_kit::test]
fn one_on_screen_behind_another_program_was_not_read(cx: &mut TestAppContext) {
    let (staged, cx) = four("first", cx);
    leaves(cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 1, 1));
    assert_eq!(label("chat:first", cx), "First task", "it shows already");
    comes_back(cx);
    assert_eq!(waits(cx), (0, 0, 2));
    // One that ends before their eyes is read.
    click("chat:second", cx);
    staged.ends("second-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 3));
    leaves(cx);
    assert_eq!(waits(cx), (0, 0, 3), "and stays so as they leave");
}

/// As an alert of another chat is pressed, which has the window go there before it comes to the front.
#[gpui_kit::test]
fn one_that_was_left_unseen_has_its_light_then(cx: &mut TestAppContext) {
    let (staged, cx) = four("first", cx);
    leaves(cx);
    staged.ends("first-run", "complete");
    settle(cx);
    cx.update(|_, cx| go(Place::Chat("rests".into()), cx));
    settle(cx);
    assert_eq!(label("chat:first", cx), "First task, new reply");
    comes_back(cx);
    assert_eq!(waits(cx), (0, 1, 1));
    click("chat:first", cx);
    assert_eq!(label("chat:first", cx), "First task");
    assert_eq!(waits(cx), (0, 0, 2));
    // What needs its user is counted beside Now too by then, which assistive technology hears.
    let needs = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| sidebar::pending_watch(cx).read(cx).pending())
    };
    click("chat:second", cx);
    leaves(cx);
    staged.ends("second-run", "error");
    settle(cx);
    assert_eq!((needs(cx), waits(cx)), (0, (1, 0, 2)));
    cx.update(|_, cx| go(Place::Chat("rests".into()), cx));
    settle(cx);
    assert_eq!((needs(cx), waits(cx)), (1, (1, 0, 2)));
}

/// Its user may have seen it long ago: a chat that asks waits for their answer, and for nothing less.
#[gpui_kit::test]
fn a_question_waits_until_it_is_answered(cx: &mut TestAppContext) {
    let (staged, cx) = four("rests", cx);
    asks("first-run", "one", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    click("chat:first", cx);
    assert_eq!(waits(cx), (1, 0, 1), "seen or not");
    click("chat:rests", cx);
    // A chat that asks twice is one chat.
    asks("first-run", "two", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    asks("first-run", "one", "answered", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    asks("second-run", "one", "pending", &staged, cx);
    assert_eq!(waits(cx), (2, 0, 1));
    // Answered, as on another device, it works again, and is news as it ends.
    asks("first-run", "two", "answered", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (1, 1, 1));
    // One that was stopped as it asked asks no more.
    staged.ends("second-run", "cancelled");
    settle(cx);
    assert_eq!(waits(cx), (0, 2, 1));
}

/// A form of an MCP server is asked as a question is.
#[gpui_kit::test]
fn a_form_waits_as_a_question_does(cx: &mut TestAppContext) {
    let form = json!({ "id": "one", "runId": "first-run", "revision": 1, "status": "pending",
        "mode": "form", "serverName": "tracker" });
    let asks = json!({ "elicitations": [form] });
    let chats = vec![
        running("first", "First task", "14:50", asks),
        chat("rests", "At rest", "14:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "rests", cx);
    assert_eq!(waits(cx), (1, 0, 1));
    click("chat:first", cx);
    assert_eq!(waits(cx), (1, 0, 1));
}

/// The badge is set as what it tells changes, and for nothing else.
#[gpui_kit::test]
fn it_is_told_once_for_each_change(cx: &mut TestAppContext) {
    let (staged, cx) = four("rests", cx);
    let told = Rc::new(Cell::new(0));
    let counted = told.clone();
    cx.update(|_, cx| {
        let waiting = sidebar::waiting_chats(cx);
        cx.observe(&waiting, move |_, _| counted.set(counted.get() + 1))
            .detach();
    });
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!((told.get(), waits(cx)), (1, (0, 1, 1)));
    // What it tells of stays the same.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |_, cx| cx.notify());
    });
    settle(cx);
    leaves(cx);
    comes_back(cx);
    assert_eq!(told.get(), 1);
    click("chat:first", cx);
    assert_eq!((told.get(), waits(cx)), (2, (0, 0, 2)));
}

#[gpui_kit::test]
fn a_run_that_asks_waits_until_it_is_answered(cx: &mut TestAppContext) {
    let (staged, cx) = four("rests", cx);
    let run = |revision: u64, questions: u64| {
        let run = json!({ "kind": "run", "mode": "dynamic", "status": "running",
            "createdAt": NOW, "revision": revision, "questions": questions });
        vec![flow("run", "Sounds", run)]
    };
    keeps_then(1, run(1, 0), &staged, cx);
    assert_eq!(waits(cx), (0, 0, 1), "one that works");
    keeps_then(2, run(2, 2), &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    cx.update(|_, cx| go(Place::Workflow("run".into()), cx));
    settle(cx);
    assert_eq!(waits(cx), (1, 0, 1));
    keeps_then(3, run(3, 0), &staged, cx);
    assert_eq!(waits(cx), (0, 0, 1));
}

/// What a run's own chats come to is the run's.
#[gpui_kit::test]
fn a_chat_of_a_run_waits_for_nobody(cx: &mut TestAppContext) {
    let (staged, cx) = four("rests", cx);
    let run = json!({ "kind": "run", "status": "running", "createdAt": NOW,
        "conversations": ["first"] });
    keeps(vec![flow("run", "Sounds", run)], &staged, cx);
    staged.ends("first-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 1));
}

#[gpui_kit::test]
fn one_an_agent_started_waits_only_with_a_question(cx: &mut TestAppContext) {
    let mut review = running("review", "Review", "14:51", json!({}));
    with(&mut review, json!({ "startedBy": { "chatId": "first" } }));
    let asked = json!({ "senders": [{ "chatId": "first", "name": "First task" }] });
    with(&mut review["messages"][0], asked);
    let mut answers = chat("answers", "Answers its user", "14:52", json!({}));
    with(&mut answers, json!({ "startedBy": { "chatId": "first" } }));
    let first = chat("first", "First task", "14:50", json!({}));
    // Both stand by themselves, since they are pinned.
    let pins = ["review", "answers"].map(|id| json!({ "conversationId": id, "at": NOW }));
    let chats = workspace(vec![first, review, answers], json!({ "pins": pins }));
    let (staged, cx) = open(chats, "", cx);
    assert_eq!(rows(cx).len(), 3);
    assert_eq!(waits(cx), (0, 0, 0), "the first waits for the review");
    asks("review-run", "q", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 0));
    asks("review-run", "q", "answered", &staged, cx);
    assert_eq!(waits(cx), (0, 0, 0), "it works again");
    staged.ends("review-run", "complete");
    settle(cx);
    assert_eq!(
        waits(cx),
        (0, 1, 0),
        "the first has finished with it, alone"
    );
}

/// Whatever ask of those a chat's agent started, the chat counts, once, and then as its own reply ended with `end`.
fn counts_once(end: &str, then: (usize, usize, usize), cx: &mut TestAppContext) {
    let helper = |id: &str, by: &str| {
        let mut helper = running(id, id, "14:51", json!({}));
        let asked = json!({ "senders": [{ "chatId": by, "name": by }] });
        with(&mut helper, json!({ "startedBy": { "chatId": by } }));
        with(&mut helper["messages"][0], asked);
        helper
    };
    let chats = vec![
        running("first", "First task", "14:50", json!({})),
        helper("one", "first"),
        helper("two", "first"),
        helper("below", "two"),
        chat("rests", "At rest", "14:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "rests", cx);
    assert_eq!(waits(cx), (0, 0, 1));
    asks("one-run", "q", "pending", &staged, cx);
    asks("below-run", "q", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1), "though it works itself");
    // It waits itself as well by then: what they ask comes first.
    staged.ends("first-run", end);
    settle(cx);
    assert_eq!(waits(cx), (1, 0, 1));
    asks("one-run", "q", "answered", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1), "the other asks still");
    asks("below-run", "q", "answered", &staged, cx);
    assert_eq!(waits(cx), then, "what became of it is still to be read");
}

#[gpui_kit::test]
fn a_chat_counts_once_for_all_that_ask_of_those_it_started(cx: &mut TestAppContext) {
    counts_once("cancelled", (0, 1, 1), cx);
}

#[gpui_kit::test]
fn one_that_failed_needs_its_user_after_those_it_started_ask_no_more(cx: &mut TestAppContext) {
    counts_once("error", (1, 0, 1), cx);
}

/// A chat whose agent the chat `first` started, at work on what that asked for, or else on what its user did.
fn helper(id: &str, by_its_user: bool) -> Value {
    let mut helper = running(id, id, "14:51", json!({}));
    with(&mut helper, json!({ "startedBy": { "chatId": "first" } }));
    if !by_its_user {
        let asked = json!({ "senders": [{ "chatId": "first", "name": "First task" }] });
        with(&mut helper["messages"][0], asked);
    }
    helper
}

/// What an agent started counts by itself once nobody is above it in Chats. Its end is told to nobody still, by the
/// badge's color as by an alert, unless its user asked for it.
#[gpui_kit::test]
fn one_whose_starter_was_put_away_waits_by_itself(cx: &mut TestAppContext) {
    let first = json!({ "archived": true });
    let chats = vec![
        chat("first", "First task", "14:50", first),
        helper("theirs", false),
        helper("theirs-failed", false),
        helper("mine", true),
        helper("mine-failed", true),
        chat("rests", "At rest", "14:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "rests", cx);
    assert_eq!(waits(cx), (0, 0, 1));
    staged.ends("theirs-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 2));
    staged.ends("theirs-failed-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 3));
    staged.ends("mine-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 1, 3));
    staged.ends("mine-failed-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (1, 1, 3));
    click("chat:mine", cx);
    assert_eq!(waits(cx), (1, 0, 4));
    click("chat:mine-failed", cx);
    assert_eq!(waits(cx), (0, 0, 5));
}

/// Nor does one that was put away itself, though it lies under its chat still and failed unseen.
#[gpui_kit::test]
fn one_that_was_put_away_under_its_chat_counts_nowhere(cx: &mut TestAppContext) {
    let chats = vec![
        chat("first", "First task", "14:50", json!({})),
        helper("mine", true),
        chat("rests", "At rest", "14:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "rests", cx);
    assert_eq!(waits(cx), (0, 0, 2));
    staged.ends("mine-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 2), "it is its chat that waits");
    cx.update(|_, cx| _ = sidebar::archive(&"mine".into(), cx));
    settle(cx);
    assert_eq!(staged.chat("mine").unwrap()["archived"], true);
    assert_eq!(waits(cx), (0, 0, 2));
}

/// Reading what failed changes the color and no number, whatever of its chat goes on.
#[gpui_kit::test]
fn a_chat_that_failed_waits_beside_its_monitor(cx: &mut TestAppContext) {
    let (staged, cx) = four("rests", cx);
    let watches = json!({ "id": "m", "runId": "first-run", "kind": "monitor", "label": "Watch it",
        "elapsedMs": 1 });
    let told = json!({ "kind": "snapshot", "conversationId": "first", "runs": [watches],
        "monitored": true });
    tell(agent_studio_core::background_work::EVENT, told, cx);
    staged.ends("first-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (1, 0, 1));
    click("chat:first", cx);
    assert_eq!(waits(cx), (0, 0, 2));
    click("chat:rests", cx);
    assert_eq!(label("chat:first", cx), "First task, a monitor watches");
    assert_eq!(waits(cx), (0, 0, 2));
}

/// A comparison of the runs `a` and `b` that has `more`, and another chat, which is open.
fn comparison(
    [a, b]: [Value; 2],
    more: Value,
    cx: &mut TestAppContext,
) -> (Staged, &mut VisualTestContext) {
    let chats = vec![a, b, chat("c", "Something else", "13:00", json!({}))];
    let runs = ["a", "b"].map(|id| json!({ "conversationId": id, "worktree": 0, "branch": id }));
    let mut own = json!({ "id": "k", "createdAt": NOW, "at": NOW, "runs": runs,
        "isolation": "worktree", "location": at_folder(STUDIO) });
    with(&mut own, more);
    open(workspace(chats, json!({ "comparisons": [own] })), "c", cx)
}

/// One of two runs at work.
fn compared(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let runs = ["a", "b"].map(|id| running(id, "Compare parsers", "14:00", json!({})));
    comparison(runs, json!({}), cx)
}

/// A comparison waits once all of its runs have ended: one whose Monitor still runs has not, whatever another came to.
#[gpui_kit::test]
fn a_comparison_waits_for_the_monitor_of_each_run(cx: &mut TestAppContext) {
    let (staged, cx) = compared(cx);
    let monitors = |on: bool, cx: &mut VisualTestContext| {
        let run = json!({ "id": "m", "runId": "b-run", "kind": "monitor", "label": "Watch it",
            "elapsedMs": 1 });
        let runs = if on { json!([run]) } else { json!([]) };
        let told = json!({ "kind": "snapshot", "conversationId": "b", "runs": runs,
            "monitored": on });
        tell(agent_studio_core::background_work::EVENT, told, cx);
    };
    monitors(true, cx);
    staged.ends("b-run", "complete");
    asks("a-run", "q", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1), "but for what one asks");
    asks("a-run", "q", "answered", &staged, cx);
    staged.ends("a-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 1));
    click("chat:a", cx);
    click("chat:c", cx);
    assert_eq!(waits(cx), (0, 0, 1), "read or not");
    monitors(false, cx);
    settle(cx);
    assert_eq!(waits(cx), (0, 1, 1), "they saw what failed");
}

/// A comparison waits for an answer while any of its runs does.
#[gpui_kit::test]
fn a_question_of_any_run_is_the_comparison_s(cx: &mut TestAppContext) {
    let (staged, cx) = compared(cx);
    asks("b-run", "q", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    asks("a-run", "q", "pending", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    asks("b-run", "q", "answered", &staged, cx);
    assert_eq!(waits(cx), (1, 0, 1));
    asks("a-run", "q", "answered", &staged, cx);
    assert_eq!(waits(cx), (0, 0, 1));
}

#[gpui_kit::test]
fn a_comparison_waits_as_one(cx: &mut TestAppContext) {
    let (staged, cx) = compared(cx);
    assert_eq!(waits(cx), (0, 0, 1));
    staged.ends("a-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 1), "the other run works still");
    staged.ends("b-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (0, 1, 1));
    click("chat:a", cx);
    assert_eq!(waits(cx), (0, 0, 2));
}

/// One of its runs that failed needs its user as a chat of its own does, once all have ended.
#[gpui_kit::test]
fn a_failure_of_any_run_is_the_comparison_s(cx: &mut TestAppContext) {
    let (staged, cx) = compared(cx);
    staged.ends("b-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (0, 0, 1), "the other run works still");
    staged.ends("a-run", "complete");
    settle(cx);
    assert_eq!(waits(cx), (1, 0, 1));
    click("chat:a", cx);
    assert_eq!(waits(cx), (0, 0, 2));
}

/// Where runs take turns the next one begins by itself a moment later, but for one that could not, which waits for
/// Start now: the comparison counts until then.
#[gpui_kit::test]
fn a_comparison_whose_next_run_has_yet_to_begin_waits(cx: &mut TestAppContext) {
    let [a, mut b] = ["a", "b"].map(|id| running(id, "Compare parsers", "14:00", json!({})));
    b["messages"].as_array_mut().unwrap().truncate(1);
    let (staged, cx) = comparison([a, b], json!({ "oneAtATime": true }), cx);
    assert_eq!(waits(cx), (0, 0, 1));
    staged.ends("a-run", "error");
    settle(cx);
    assert_eq!(waits(cx), (1, 0, 1));
}
