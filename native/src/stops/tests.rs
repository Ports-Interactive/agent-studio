//! What a user sees and does as something stops their chats from outside, in the whole window over an app a
//! test plays.
use super::*;
use crate::{
    format, look,
    model::{Model, Place, staged::Staged},
    shell::Shell,
    sidebar::{self, LightState},
    testing::{click, dead, disabled, keys, place, places, reads, settle, silent, stage},
};
use gpui_kit::{AppContext as _, IntoElement as _, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use std::time::Duration;

const NOW: &str = "2026-12-28T21:00:00.000Z";
const STOPPED: &str = "2026-12-28T20:46:00.000Z";

fn with(value: &mut Value, more: Value) {
    let more = more.as_object().cloned().unwrap_or_default();
    value.as_object_mut().unwrap().extend(more);
}

fn call(id: &str, name: &str, status: &str) -> Value {
    json!({ "type": "activity", "text": "", "tool": {
        "id": id, "revision": 1, "category": "tool", "status": status, "name": name,
        "startMs": 60_000, "facts": [], "sources": [], "agents": [],
    } })
}

/// A chat whose last reply has `reply` beside what every one has.
fn chat(id: &str, title: &str, reply: Value) -> Value {
    let at = "2026-12-28T20:00:00.000Z";
    let settings = json!({ "provider": "claude", "model": "opus", "connectionId": "mine" });
    let mut said = json!({
        "id": format!("{id}-said"), "role": "assistant", "status": "complete",
        "runId": format!("{id}-run"), "createdAt": at, "durationMs": 1000, "settings": settings,
        "blocks": [{ "type": "markdown", "text": "It is done." }],
    });
    with(&mut said, reply);
    json!({
        "id": id, "title": title, "titleStatus": "generated", "createdAt": at, "updatedAt": at,
        "settings": settings,
        "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\Projects\\studio" },
        "messages": [
            { "id": format!("{id}-asked"), "role": "user", "status": "complete", "createdAt": at,
                "blocks": [{ "type": "markdown", "text": title }] },
            said,
        ],
    })
}

/// A reply a stop cut off in the middle of a command.
fn cut(by: &str) -> Value {
    json!({
        "status": "cancelled", "error": "This response was interrupted when the app closed.",
        "cutOff": { "at": STOPPED, "by": by },
        "blocks": [{ "type": "markdown", "text": "The tests come next." },
            call("tests", "Bash", "running")],
    })
}

fn saved() -> Value {
    json!({ "cutOff": { "at": STOPPED, "by": "computer", "saved": true } })
}

fn runs(name: &str) -> Value {
    json!({ "status": "running", "blocks": [call("own", name, "running")], "durationMs": null })
}

/// The window over these chats, which shows `at`, over an app that runs the replies that run.
fn open(chats: Vec<Value>, at: Place, cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    open_with(chats, json!({}), at, cx)
}

/// The same with `more` in the workspace.
fn open_with(
    chats: Vec<Value>,
    more: Value,
    at: Place,
    cx: &mut TestAppContext,
) -> (Staged, &mut VisualTestContext) {
    format::set_locale("en-US");
    let live: Vec<Value> = chats
        .iter()
        .filter_map(|chat| {
            let last = chat["messages"].as_array()?.last()?;
            (last["status"] == "running").then(|| {
                json!({ "runId": last["runId"], "conversationId": chat["id"], "job": false,
                    "ended": false, "seq": 0 })
            })
        })
        .collect();
    let mut workspace = json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "me", "name": "Personal", "provider": "claude", "purpose": "personal" }],
            "connections": [{ "id": "mine", "environmentId": "win", "accountId": "me",
                "profile": "isolated" }],
        },
        "accounts": { "statuses": { "mine": { "id": "claude", "installed": true, "auth": "ready" } } },
        "answers": { "live_runs": live, "resource_usage": null },
        "conversations": chats,
    });
    with(&mut workspace, more);
    let staged = cx.update(|cx| {
        look::init(&Default::default(), None, cx);
        let staged = Model::stage(workspace, format::parse(NOW).unwrap(), cx);
        for name in ["desktop_notification", "release_conversation"] {
            staged.answers(name, |_| Ok(Value::Null));
        }
        staged.answers("restart_computer", |_| Ok(json!(true)));
        staged.answers("go_on_after_stop", |_| Ok(json!([])));
        staged.answers("stop_waiting_command", |_| Ok(Value::Null));
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(at, cx));
        staged
    });
    let mut shell = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let shell = shell.get_or_insert_with(|| cx.new(|cx| Shell::new(window, cx)));
        shell.clone().into_any_element()
    });
    cx.simulate_resize(size(px(1400.), px(1000.)));
    settle(cx);
    (staged, cx)
}

/// Which chats the app was asked to go on with, from which reply and with what answers: each names the settings
/// its user sees.
fn asked_on(staged: &Staged) -> Vec<Value> {
    let mut asked = staged.asked("go_on_after_stop");
    for own in asked
        .iter_mut()
        .flat_map(|own| own["chats"].as_array_mut().unwrap())
    {
        let settings = own.as_object_mut().unwrap().remove("settings").unwrap();
        assert_eq!(settings["connectionId"], "mine", "{own}");
    }
    asked
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

/// The core tells how the computer stands.
fn tells(computer: Value, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-computer", &computer, cx);
    });
    settle(cx);
}

fn light(id: &str, cx: &mut VisualTestContext) -> Option<LightState> {
    cx.update(|_, cx| sidebar::light_of(&id.to_owned().into(), cx).state)
}

/// How many chats the app's own icon says need their user.
fn needs(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| sidebar::waiting_chats(cx).read(cx).needs)
}

fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    let mut all = reads(cx);
    all.retain(|line| !line.trim().is_empty());
    all
}

#[track_caller]
fn is_read(text: &str, cx: &mut VisualTestContext) {
    let read = lines(cx);
    assert!(
        read.iter().any(|line| line.contains(text)),
        "nothing reads {text}: {read:#?}"
    );
}

#[track_caller]
fn is_not_read(text: &str, cx: &mut VisualTestContext) {
    let read = lines(cx);
    assert!(
        !read.iter().any(|line| line.contains(text)),
        "{text} is read: {read:#?}"
    );
}

fn waits(more: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(more);
    settle(cx);
}

#[gpui_kit::test]
fn a_chat_that_was_cut_off_goes_on_from_its_end(cx: &mut TestAppContext) {
    let chats = vec![
        chat("one", "Move the store", cut("computer")),
        chat("two", "Name the store", cut("quit")),
        chat("three", "Test the store", json!({})),
    ];
    let (staged, cx) = open(chats, at("one"), cx);
    is_read("Cut off as the computer restarted", cx);
    is_read(", running", cx);
    // Nothing offers to answer its message anew, and nobody stopped it.
    is_not_read("Retry", cx);
    is_not_read("Stopped", cx);
    assert_eq!(light("one", cx), Some(LightState::CutOff));
    assert_eq!(light("three", cx), None);
    assert!(silent(cx).is_empty(), "{:?}", silent(cx));
    assert!(dead(cx).is_empty(), "{:?}", dead(cx));
    staged.holds("go_on_after_stop");
    click("one-said/cut/go-on", cx);
    // It works from the press on, whatever the app still does for that, and a second press does nothing.
    assert_eq!(light("one", cx), Some(LightState::Works));
    assert!(place("one-said/cut/go-on", cx).is_none());
    cx.update(|_, cx| go_on(&["one".into()], cx));
    // From the reply its user saw it end in, and from no other.
    assert_eq!(
        asked_on(&staged),
        [json!({ "chats": [{ "chat": "one", "reply": "one-said" }] })]
    );
    staged.release(
        "go_on_after_stop",
        Ok(json!([{ "chat": "one", "error": "Sign in first." }])),
    );
    settle(cx);
    is_read("Move the store could not go on. Sign in first.", cx);
    waits(Duration::from_secs(6), cx);
    assert_eq!(light("one", cx), Some(LightState::CutOff));
}

/// The app saved a chat of this window anew, as where another device had it go on.
fn changes(staged: &Staged, chat: &str, saved: Value, cx: &mut VisualTestContext) {
    staged.saves(chat, saved);
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-sync", &json!({ "chats": [chat] }), cx);
    });
    settle(cx);
}

#[gpui_kit::test]
fn a_chat_goes_on_with_what_was_chosen_for_it_before(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", cut("computer"))];
    let (staged, cx) = open(chats, at("one"), cx);
    staged.answers("change_workspace", |_| Ok(json!(0)));
    staged.holds("change_workspace");
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let sonnet = |raw: &mut serde_json::Map<String, Value>| {
                raw["settings"]["model"] = "sonnet".into();
            };
            workspace.change_chat("one", sonnet, cx);
        });
    });
    click("one-said/cut/go-on", cx);
    assert_eq!(light("one", cx), Some(LightState::Works));
    let asked = || asked_on(&staged).len();
    assert_eq!(asked(), 0, "the app has yet to hear of the model");
    staged.lets_go("change_workspace");
    settle(cx);
    assert_eq!(asked(), 1);
}

#[gpui_kit::test]
fn all_go_on_with_one_press_but_those_that_ask_something(cx: &mut TestAppContext) {
    let mut asks = cut("computer");
    asks["questions"] = json!([{ "id": "ask", "revision": 1, "status": "pending", "questions": [
        { "id": "where", "header": "", "question": "Where does it keep them?",
            "options": [{ "label": "Disk", "description": "" }, { "label": "Memory" }] }] }]);
    let mut away = chat("away", "An old one", cut("computer"));
    away["archived"] = true.into();
    // One that works for the first goes on with it, and one whose starter had ended needs its user itself.
    let started = |id: &str, title: &str, by: &str| {
        let mut own = chat(id, title, cut("computer"));
        own["startedBy"] = json!({ "chatId": by, "runId": format!("{by}-run") });
        own["messages"][0]["senders"] = json!([{ "chatId": by, "name": by }]);
        own
    };
    let chats = vec![
        chat("one", "Move the store", cut("computer")),
        chat("two", "Name the store", cut("app")),
        chat("asks", "Which store", asks),
        started("under", "Review the move", "one"),
        chat("ended", "Test the store", json!({})),
        started("alone", "Review the test", "ended"),
        away,
    ];
    let (staged, cx) = open(chats, at("two"), cx);
    is_read("Cut off as Agent Studio stopped", cx);
    is_read("Continue: All 3 chats", cx);
    // In the list the one that goes on with its chat is left out.
    let rows = places("started:", cx);
    let rows: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
    assert!(
        rows.contains(&"started:alone") && !rows.contains(&"started:under"),
        "{rows:?}"
    );
    // The three, the one that asks, and the chat that ended for the one it had started.
    assert_eq!(needs(cx), 4);
    click("two-said/cut/all", cx);
    let asked = asked_on(&staged);
    let mut went: Vec<&str> = asked[0]["chats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|own| own["chat"].as_str().unwrap())
        .collect();
    went.sort();
    assert_eq!(went, ["alone", "one", "two"]);
}

#[gpui_kit::test]
fn the_row_of_a_comparison_has_each_run_go_on_that_was_cut_off(cx: &mut TestAppContext) {
    let chats = vec![
        chat("one", "Compare the stores", json!({})),
        chat("two", "Compare the stores", cut("computer")),
        chat("three", "Compare the stores", cut("computer")),
        chat("other", "Name the store", cut("computer")),
    ];
    let runs = ["one", "two", "three"].map(|run| json!({ "conversationId": run }));
    let comparison = json!({ "comparisons": [{ "id": "own", "createdAt": STOPPED, "at": STOPPED,
        "isolation": "worktree", "runs": runs }] });
    let (staged, cx) = open_with(chats, comparison, at("other"), cx);
    // Its first run had ended, and its row says that others wait.
    assert_eq!(light("one", cx), Some(LightState::CutOff));
    is_read("Continue: All 3 chats", cx);
    click("chat:one/go-on", cx);
    let asked = asked_on(&staged);
    let two = json!({ "chat": "two", "reply": "two-said" });
    let three = json!({ "chat": "three", "reply": "three-said" });
    assert_eq!(asked, [json!({ "chats": [two, three] })]);
}

#[gpui_kit::test]
fn what_it_had_asked_is_answered_and_the_chat_goes_on_with_that(cx: &mut TestAppContext) {
    let mut asks = cut("computer");
    asks["questions"] = json!([{ "id": "ask", "revision": 1, "status": "pending", "questions": [
        { "id": "where", "header": "", "question": "Where does it keep them?",
            "options": [{ "label": "Disk", "description": "" }, { "label": "Memory" }] }] }]);
    let (staged, cx) = open(vec![chat("one", "Move the store", asks)], at("one"), cx);
    assert_eq!(light("one", cx), Some(LightState::Asks));
    is_read("Where does it keep them?", cx);
    is_read("Cut off as the computer restarted", cx);
    assert!(
        place("one-said/cut/go-on", cx).is_none(),
        "it goes on with the answer"
    );
    let part = |ends: &str, cx: &mut VisualTestContext| {
        let parts = places("question/ask", cx);
        let own = parts.iter().find(|(name, _)| name.ends_with(ends));
        own.unwrap_or_else(|| panic!("no {ends} among {parts:?}"))
            .0
            .clone()
    };
    let disk = part("option-0", cx);
    click(&disk, cx);
    let send = part("send", cx);
    click(&send, cx);
    assert_eq!(
        asked_on(&staged),
        [
            json!({ "chats": [{ "chat": "one", "reply": "one-said", "answer": {
            "requestId": "ask", "answers": [{ "id": "where", "values": ["Disk"] }], "skipped": false,
        } }] })
        ]
    );
    assert!(
        staged.asked("answer_question").is_empty(),
        "no reply waits for it"
    );
}

#[gpui_kit::test]
fn an_answer_the_chat_went_on_without_is_told_of_where_its_question_is_gone(
    cx: &mut TestAppContext,
) {
    let mut asks = cut("computer");
    asks["questions"] = json!([question("ask", "pending", "Where to?")]);
    let own = chat("one", "Move the store", asks);
    let (staged, cx) = open(vec![own.clone()], at("one"), cx);
    let press = |ends: &str, cx: &mut VisualTestContext| {
        let parts = places("question/ask", cx);
        let own = parts.iter().find(|(name, _)| name.ends_with(ends));
        click(&own.unwrap().0.clone(), cx);
    };
    let why = "This chat went on before your answer reached it.";
    staged.holds("go_on_after_stop");
    press("option-0", cx);
    press("send", cx);
    // Refused while its question is still there, the form says so, and what was chosen stays.
    let refused = json!([{ "chat": "one", "error": "The disk is full." }]);
    staged.release("go_on_after_stop", Ok(refused));
    waits(Duration::from_secs(8), cx);
    is_read("The disk is full.", cx);
    is_not_read("Move the store: ", cx);
    press("send", cx);
    let mut went = own;
    let messages = went["messages"].as_array_mut().unwrap();
    messages.push(
        json!({ "id": "mine", "role": "user", "status": "complete", "createdAt": NOW,
        "blocks": [{ "type": "markdown", "text": "Never mind" }] }),
    );
    let mut reply = chat("one", "", json!({}))["messages"][1].clone();
    with(&mut reply, json!({ "id": "said-2", "runId": "run-2" }));
    messages.push(reply);
    changes(&staged, "one", went, cx);
    let refused = json!([{ "chat": "one", "error": why }]);
    staged.release("go_on_after_stop", Ok(refused));
    waits(Duration::from_secs(8), cx);
    is_read(&format!("Move the store: {why}"), cx);
}

/// What a reply asks, which one answer chosen of two ends.
fn question(id: &str, status: &str, question: &str) -> Value {
    json!({ "id": id, "revision": 1, "status": status, "nonblocking": true, "questions": [
        { "id": "q", "header": "", "question": question,
            "options": [{ "label": "Disk", "description": "" }, { "label": "Memory" }] }] })
}

#[gpui_kit::test]
fn a_chat_that_had_asked_twice_waits_for_both_answers(cx: &mut TestAppContext) {
    let mut asks = saved();
    let two = [("first", "Where to?"), ("second", "How often?")];
    asks["questions"] = json!(two.map(|(id, says)| question(id, "pending", says)));
    let (staged, cx) = open(
        vec![chat("one", "Move the store", asks.clone())],
        at("one"),
        cx,
    );
    let chooses = |id: &str, cx: &mut VisualTestContext| {
        for ends in ["option-0", "send"] {
            let parts = places(&format!("question/{id}"), cx);
            let own = parts.iter().find(|(name, _)| name.ends_with(ends));
            let own = own.unwrap_or_else(|| panic!("no {ends} of {id}")).0.clone();
            click(&own, cx);
        }
    };
    staged.holds("go_on_after_stop");
    chooses("first", cx);
    // It is still its user's turn, and not its agent's.
    assert_eq!(light("one", cx), Some(LightState::Asks));
    let id = |asked: &Value| asked["chats"][0]["answer"]["requestId"].clone();
    let asked = asked_on(&staged);
    assert_eq!(asked.iter().map(id).collect::<Vec<_>>(), ["first"]);
    staged.release("go_on_after_stop", Ok(json!([])));
    let mut answered = question("first", "answered", "Where to?");
    let response = json!({ "requestId": "first", "answers": [{ "id": "q", "values": ["Disk"] }],
        "skipped": false });
    with(
        &mut answered,
        json!({ "revision": 3, "response": response }),
    );
    asks["questions"][0] = answered;
    staged.records("one-run", json!({ "questions": asks["questions"] }));
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        client.tell("studio-sync", &json!({ "chats": ["one"] }), cx);
    });
    settle(cx);
    is_read("How often?", cx);
    chooses("second", cx);
    let asked = asked_on(&staged);
    assert_eq!(
        asked.iter().map(id).collect::<Vec<_>>(),
        ["first", "second"]
    );
    // With that one it goes on.
    assert_eq!(light("one", cx), Some(LightState::Works));
}

#[gpui_kit::test]
fn now_has_what_it_had_asked_answered_as_well(cx: &mut TestAppContext) {
    let mut asks = cut("computer");
    asks["questions"] = json!([{ "id": "ask", "revision": 1, "status": "pending", "questions": [
        { "id": "where", "header": "", "question": "Where does it keep them?",
            "options": [{ "label": "Disk", "description": "" }, { "label": "Memory" }] }] }]);
    let (staged, cx) = open(vec![chat("one", "Move the store", asks)], Place::Now, cx);
    is_read("Where does it keep them?", cx);
    let part = |ends: &str, cx: &mut VisualTestContext| {
        let all = places("question/ask", cx);
        let own = all.iter().find(|(name, _)| name.ends_with(ends));
        own.unwrap_or_else(|| panic!("no {ends} among {all:?}"))
            .0
            .clone()
    };
    let memory = part("option-1", cx);
    click(&memory, cx);
    let send = part("send", cx);
    click(&send, cx);
    let asked = asked_on(&staged);
    assert_eq!(
        asked[0]["chats"][0]["answer"]["answers"][0]["values"],
        json!(["Memory"])
    );
}

#[gpui_kit::test]
fn a_chat_that_went_on_says_what_became_of_it(cx: &mut TestAppContext) {
    let mut went = chat("one", "Move the store", cut("computer"));
    let after = |id: &str, by: &str| {
        json!({ "id": id, "role": "user", "status": "complete", "createdAt": NOW,
            "afterStop": { "by": by }, "blocks": [{ "type": "markdown", "text": "Go on, agent." }] })
    };
    let reply = |id: &str, more: Value| {
        let mut own = chat("one", "", more)["messages"][1].clone();
        own["id"] = id.into();
        own["runId"] = format!("{id}-run").into();
        own
    };
    let messages = went["messages"].as_array_mut().unwrap();
    messages.push(after("after-1", "computer"));
    messages.push(reply("said-2", saved()));
    messages.push(after("after-2", "none"));
    messages.push(reply("said-3", json!({})));
    let mut own = chat("two", "Name the store", cut("quit"));
    let messages = own["messages"].as_array_mut().unwrap();
    messages.push(
        json!({ "id": "mine", "role": "user", "status": "complete", "createdAt": NOW,
        "blocks": [{ "type": "markdown", "text": "continue" }] }),
    );
    messages.push(reply("said-4", json!({})));
    let (_, cx) = open(vec![went, own], at("one"), cx);
    is_read("Went on after the restart", cx);
    is_read("Went on: no restart", cx);
    // One line says it, and what its agent was told is none of its reader's.
    is_not_read("Cut off", cx);
    is_not_read("Ended for the restart", cx);
    is_not_read("Go on, agent.", cx);
    assert_eq!(light("one", cx), None);
    assert!(places("one-said/cut/", cx).is_empty());
    // Where its user went on with words of their own nothing else says what had become of it.
    cx.update(|_, cx| sidebar::open(&"two".into(), cx));
    settle(cx);
    is_read("Cut off as Agent Studio was closed", cx);
    assert_eq!(light("two", cx), None);
}

#[gpui_kit::test]
fn a_second_stop_soon_after_the_first_is_said(cx: &mut TestAppContext) {
    let mut again = chat("one", "Move the store", cut("app"));
    let mut second = again["messages"][1].clone();
    with(
        &mut second,
        json!({ "id": "said-2", "runId": "run-2",
            "cutOff": { "at": "2026-12-28T20:55:00.000Z", "by": "app" } }),
    );
    let messages = again["messages"].as_array_mut().unwrap();
    messages.push(
        json!({ "id": "after", "role": "user", "status": "complete", "createdAt": STOPPED,
        "afterStop": { "by": "app" }, "blocks": [] }),
    );
    messages.push(second);
    let ended = chat("two", "Name the store", saved());
    let mut asked = cut("computer");
    asked["cutOff"]["asked"] = true.into();
    let asked = chat("three", "Test the store", asked);
    let (_, cx) = open(vec![again, ended, asked], at("one"), cx);
    is_read("Cut off twice in 9 minutes", cx);
    cx.update(|_, cx| sidebar::open(&"three".into(), cx));
    settle(cx);
    is_read("Cut off for the restart", cx);
    cx.update(|_, cx| sidebar::open(&"two".into(), cx));
    settle(cx);
    is_read("Ended for the restart", cx);
    is_read("saved where it stood", cx);
}

#[gpui_kit::test]
fn the_list_and_now_have_it_go_on_as_well(cx: &mut TestAppContext) {
    let chats = vec![
        chat("one", "Move the store", cut("computer")),
        chat("two", "Name the store", saved()),
    ];
    let (staged, cx) = open(chats, Place::Now, cx);
    assert!(place("chat:one/go-on", cx).is_some());
    assert!(
        place("chat:one/archive", cx).is_none(),
        "one thing at a time"
    );
    is_read("Saved where it stood", cx);
    let tiles = places("now/go-on/", cx);
    assert_eq!(tiles.len(), 2);
    click("now/go-on/two", cx);
    assert_eq!(
        asked_on(&staged),
        [json!({ "chats": [{ "chat": "two", "reply": "two-said" }] })]
    );
    assert!(silent(cx).is_empty(), "{:?}", silent(cx));
}

fn hangs(chats: Value) -> Value {
    json!({ "powershell": { "hangs": true, "chats": chats } })
}

#[gpui_kit::test]
fn a_command_that_waits_for_powershell_says_so_below_it(cx: &mut TestAppContext) {
    let since = format::parse("2026-12-28T20:54:00.000Z").unwrap();
    let chats = vec![
        chat("one", "Move the store", runs("PowerShell")),
        chat("two", "Name the store", runs("Read")),
    ];
    let (staged, cx) = open(chats, at("one"), cx);
    assert_eq!(light("one", cx), Some(LightState::Works));
    tells(hangs(json!({ "one": since })), cx);
    assert_eq!(light("one", cx), Some(LightState::Hangs));
    assert_eq!(light("two", cx), Some(LightState::Works));
    let shown = crate::chat::said_at("2026-12-28T20:54:00.000Z", format::parse(NOW).unwrap());
    let shown = shown.unwrap();
    is_read(
        &format!(
            "This command has waited for it since {shown}. Only a restart of the computer helps."
        ),
        cx,
    );
    assert_eq!(needs(cx), 1);
    click("one-said/powershell/stop", cx);
    assert_eq!(
        staged.asked("stop_waiting_command"),
        [json!({ "conversationId": "one" })]
    );
    // One that was left behind waits on, though PowerShell starts again.
    tells(
        json!({ "powershell": { "hangs": false, "chats": { "one": since } } }),
        cx,
    );
    is_read("PowerShell starts again", cx);
    assert!(place("one-said/powershell/restart", cx).is_none());
    assert!(place("one-said/powershell/stop", cx).is_some());
    tells(json!({ "powershell": { "hangs": false, "chats": {} } }), cx);
    is_not_read("PowerShell starts", cx);
    is_not_read("PowerShell does not", cx);
    assert_eq!(light("one", cx), Some(LightState::Works));
    // Now has it among what needs its user.
    tells(hangs(json!({ "two": since })), cx);
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
    });
    settle(cx);
    assert!(
        lines(cx)
            .iter()
            .any(|line| line.ends_with("PowerShell does not start"))
    );
    assert!(place("now/powershell/two/stop", cx).is_none());
    click("now/powershell/two/restart", cx);
    assert_eq!(
        staged.asked("restart_computer"),
        [json!({ "request": { "op": "begin" } })]
    );
    keys("escape", cx);
    // Once PowerShell starts again nothing calls for a restart, and the command it left behind can go.
    let left = json!({ "powershell": { "hangs": false, "chats": { "two": since } } });
    tells(left, cx);
    assert!(place("now/powershell/two/restart", cx).is_none());
    click("now/powershell/two/stop", cx);
    let last = staged.asked("stop_waiting_command").pop().unwrap();
    assert_eq!(last, json!({ "conversationId": "two" }));
}

/// Windows' own PowerShell and the newer one are two programs, of which one may start again alone.
#[gpui_kit::test]
fn each_command_goes_by_the_powershell_it_waits_for(cx: &mut TestAppContext) {
    let since = format::parse("2026-12-28T20:54:00.000Z").unwrap();
    let chats = vec![
        chat("one", "Move the store", runs("PowerShell")),
        chat("two", "Name the store", runs("PowerShell")),
    ];
    let (_, cx) = open(chats, at("one"), cx);
    let both = json!({ "one": since, "two": since });
    tells(
        json!({ "powershell": { "hangs": true, "chats": both, "left": ["one"] } }),
        cx,
    );
    is_read("PowerShell starts again", cx);
    is_not_read("Only a restart of the computer helps.", cx);
    assert!(place("one-said/powershell/restart", cx).is_none());
    assert!(place("one-said/powershell/stop", cx).is_some());
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
    });
    settle(cx);
    assert!(place("now/powershell/one/restart", cx).is_none());
    assert!(place("now/powershell/one/stop", cx).is_some());
    assert!(place("now/powershell/two/restart", cx).is_some());
}

#[gpui_kit::test]
fn a_reader_elsewhere_is_told_once_that_commands_hang(cx: &mut TestAppContext) {
    let chats = vec![
        chat("one", "Move the store", runs("PowerShell")),
        chat("two", "Name the store", runs("PowerShell")),
    ];
    let (staged, cx) = open(chats, at("one"), cx);
    let told = || -> Vec<Value> {
        let all = staged.asked("desktop_notification").into_iter();
        let notices = all.map(|asked| asked["notice"].clone());
        notices
            .filter(|notice| notice["kind"] == "powershell")
            .collect()
    };
    let hangs = |since: i64, chats: &[&str]| {
        let chats: Value = chats
            .iter()
            .map(|id| ((*id).to_owned(), json!(since)))
            .collect();
        json!({ "powershell": { "hangs": true, "since": since, "chats": chats } })
    };
    // The window in front says so itself, and nothing rings later for what was seen there.
    tells(hangs(1_000, &["one"]), cx);
    cx.deactivate_window();
    tells(hangs(1_000, &["one", "two"]), cx);
    assert_eq!(told(), Vec::<Value>::new());
    // None starts, but no command waits for one yet.
    tells(hangs(2_000, &[]), cx);
    assert_eq!(told(), Vec::<Value>::new());
    tells(hangs(2_000, &["two"]), cx);
    tells(hangs(2_000, &["one", "two"]), cx);
    let notice = json!({ "kind": "powershell", "conversationId": "two", "tag": "powershell:2000" });
    assert_eq!(told(), [notice]);
}

fn restarts(chats: Value) -> Value {
    restarts_as(7, chats)
}

fn restarts_as(number: u64, chats: Value) -> Value {
    let all = chats.as_object().unwrap().keys();
    let runs = all.map(|id| (id.clone(), json!(format!("{id}-run"))));
    let runs: Value = runs.collect();
    json!({ "powershell": { "hangs": true, "chats": {} },
        "restart": { "chats": chats, "now": false, "number": number, "runs": runs } })
}

#[gpui_kit::test]
fn a_restart_waits_for_every_chat_and_counts_down(cx: &mut TestAppContext) {
    let mut review = chat("review", "Review the move", runs("Read"));
    review["startedBy"] = json!({ "chatId": "one", "runId": "one-run" });
    review["messages"][0]["senders"] = json!([{ "chatId": "one", "name": "Move the store" }]);
    let chats = vec![
        chat("one", "Move the store", runs("Bash")),
        chat("two", "Name the store", runs("Write")),
        chat("three", "Test the store", runs("Bash")),
        review,
    ];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    is_read("Restarting the computer", cx);
    let steps = |one: &str, two: &str, three: &str, review: &str| {
        restarts(json!({ "one": one, "two": two, "three": three, "review": review }))
    };
    tells(steps("saves", "works", "hangs", "works"), cx);
    // The chat an agent started is that one's row.
    assert_eq!(
        places("restart/", cx)
            .iter()
            .filter(|own| !own.0.contains("restart/skip")
                && [
                    "restart/one",
                    "restart/two",
                    "restart/three",
                    "restart/review"
                ]
                .contains(&own.0.as_str()))
            .count(),
        3
    );
    is_read("Saves where it stands", cx);
    is_read("Cannot hear it: its command hangs", cx);
    is_read("1 of 3 ready", cx);
    // Its command has run for an hour, so nobody has to wait for it.
    click("restart/skip/two", cx);
    let last = staged.asked("restart_computer").pop().unwrap();
    assert_eq!(
        last,
        json!({ "request": { "op": "skip", "number": 7, "chats": {
            "two": { "run": "two-run", "step": "works" } } } })
    );
    // Hidden, it goes on behind, and comes back as it counts down.
    keys("escape", cx);
    is_not_read("Restarting the computer", cx);
    tells(steps("saved", "skipped", "hangs", "works"), cx);
    is_not_read("Restarting the computer", cx);
    tells(steps("saved", "skipped", "hangs", "ended"), cx);
    is_read("Restarting the computer", cx);
    is_read("In ", cx);
    is_read("Is cut off", cx);
    assert!(silent(cx).is_empty(), "{:?}", silent(cx));
    waits(Duration::from_secs(4), cx);
    let last = staged.asked("restart_computer").pop().unwrap();
    // As the chats stand then, which the app looks at itself.
    let now = json!({ "request": { "op": "now", "number": 7, "forced": false } });
    assert_eq!(last, now);
    // Nothing calls it off once the app says that it comes.
    assert!(!disabled(cx).iter().any(|line| line.contains("Cancel")));
    let mut comes = steps("saved", "skipped", "hangs", "ended");
    comes["restart"]["now"] = true.into();
    tells(comes, cx);
    assert!(disabled(cx).iter().any(|line| line.contains("Cancel")));
}

/// How often the app was asked to restart the computer.
fn asked_now(staged: &Staged) -> Vec<Value> {
    let asked = staged.asked("restart_computer").into_iter();
    asked.filter(|own| own["request"]["op"] == "now").collect()
}

/// What the app was asked of the restart, in order.
fn asked_of_it(staged: &Staged) -> Vec<String> {
    let asked = staged.asked("restart_computer").into_iter();
    asked
        .map(|own| own["request"]["op"].as_str().unwrap().to_owned())
        .collect()
}

#[gpui_kit::test]
fn a_restart_called_off_before_the_app_had_it_never_comes(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    staged.holds("restart_computer");
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    is_read("Restarting the computer", cx);
    is_not_read(" ready", cx);
    assert!(!disabled(cx).iter().any(|line| line.contains("Cancel")));
    click("restart/cancel", cx);
    is_not_read("Restarting the computer", cx);
    assert_eq!(asked_of_it(&staged), ["begin"]);
    // The app has it on its way, with every chat ready.
    tells(restarts(json!({ "one": "saved" })), cx);
    assert_eq!(asked_of_it(&staged), ["begin", "cancel"]);
    waits(Duration::from_secs(5), cx);
    is_not_read("Restarting the computer", cx);
    is_not_read("The computer stays on.", cx);
    // It is said once the app has called it off.
    for _ in 0..2 {
        staged.release("restart_computer", Ok(json!(true)));
        settle(cx);
    }
    is_read("The computer stays on.", cx);
    tells(json!({}), cx);
    waits(Duration::from_secs(5), cx);
    assert_eq!(asked_of_it(&staged), ["begin", "cancel"]);
}

#[gpui_kit::test]
fn a_restart_wanted_again_while_it_is_called_off_is_begun_anew(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "works" })), cx);
    staged.holds("restart_computer");
    click("restart/cancel", cx);
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    is_read("Restarting the computer", cx);
    assert_eq!(asked_of_it(&staged), ["begin", "cancel"]);
    // Called off as well, and wanted once more.
    click("restart/cancel", cx);
    is_not_read("Restarting the computer", cx);
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    staged.release("restart_computer", Ok(json!(true)));
    tells(json!({}), cx);
    is_not_read("The computer stays on.", cx);
    assert_eq!(asked_of_it(&staged), ["begin", "cancel", "begin"]);
    tells(restarts(json!({ "one": "works" })), cx);
    is_read("0 of 1 ready", cx);
    // Wanted at once before the app has it on its way, it comes as soon as it does.
    click("restart/cancel", cx);
    staged.lets_go("restart_computer");
    tells(json!({}), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    click("restart/now", cx);
    assert!(asked_now(&staged).is_empty());
    tells(restarts(json!({ "one": "works" })), cx);
    let forced = json!({ "request": { "op": "now", "number": 7, "forced": true } });
    assert_eq!(asked_now(&staged), [forced]);
}

#[gpui_kit::test]
fn the_last_word_on_a_restart_wanted_again_counts(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "works" })), cx);
    staged.holds("restart_computer");
    click("restart/cancel", cx);
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    click("restart/cancel", cx);
    is_not_read("Restarting the computer", cx);
    staged.release("restart_computer", Ok(json!(true)));
    tells(json!({}), cx);
    is_read("The computer stays on.", cx);
    waits(Duration::from_secs(10), cx);
    assert_eq!(asked_of_it(&staged), ["begin", "cancel"]);
}

#[gpui_kit::test]
fn a_restart_can_be_called_off_while_the_window_saves(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", json!({}))];
    let (staged, cx) = open(chats, at("one"), cx);
    staged.answers("save_drafts", |_| Ok(Value::Null));
    staged.holds("save_drafts");
    click("message", cx);
    cx.simulate_input("Half a thought");
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({})), cx);
    waits(Duration::from_secs(4), cx);
    is_read("Saving", cx);
    assert!(!disabled(cx).iter().any(|line| line.contains("Cancel")));
    click("restart/cancel", cx);
    is_not_read("Restarting the computer", cx);
    is_read("The computer stays on.", cx);
    staged.lets_go("save_drafts");
    settle(cx);
    tells(json!({}), cx);
    assert_eq!(asked_of_it(&staged), ["begin", "cancel"]);
}

/// What was pressed for a restart that is over comes to nothing in the one that followed it.
#[gpui_kit::test]
fn a_restart_called_off_as_it_saved_says_nothing_of_the_next(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    staged.answers("save_drafts", |_| Ok(Value::Null));
    staged.holds("save_drafts");
    click("message", cx);
    cx.simulate_input("Half a thought");
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts_as(1, json!({ "one": "works" })), cx);
    // Its user has it come at once, whatever the chats do, and thinks better of it as it saves.
    click("restart/now", cx);
    is_read("Saving", cx);
    click("restart/cancel", cx);
    tells(json!({}), cx);
    // The next one waits for its chat, and saves in turn once that is ready.
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts_as(2, json!({ "one": "saved" })), cx);
    waits(Duration::from_secs(4), cx);
    is_read("Saving", cx);
    assert!(asked_now(&staged).is_empty());
    staged.lets_go("save_drafts");
    settle(cx);
    let now = json!({ "request": { "op": "now", "number": 2, "forced": false } });
    assert_eq!(asked_now(&staged), [now]);
}

/// Each opening waits for its own news: that of one before says nothing of it.
#[gpui_kit::test]
fn a_restart_asked_for_anew_waits_for_its_own_news(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts_as(1, json!({ "one": "works" })), cx);
    click("restart/cancel", cx);
    tells(json!({}), cx);
    waits(Duration::from_secs(2), cx);
    staged.holds("restart_computer");
    cx.update(|_, cx| ask_to_restart(cx));
    settle(cx);
    // By now the first would have heard, however long the app takes for this one.
    waits(Duration::from_secs(4), cx);
    is_read("Restarting the computer", cx);
    tells(restarts_as(2, json!({ "one": "works" })), cx);
    is_read("0 of 1 ready", cx);
}

/// An answer of the app's that comes once another restart is on its way changes nothing of that.
#[gpui_kit::test]
fn what_became_of_one_restart_says_nothing_of_the_next(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    staged.answers("save_drafts", |_| Ok(Value::Null));
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts_as(1, json!({ "one": "saved" })), cx);
    staged.holds("restart_computer");
    waits(Duration::from_secs(4), cx);
    assert_eq!(asked_now(&staged).len(), 1);
    click("restart/cancel", cx);
    tells(json!({}), cx);
    // The next is wanted at once, and saves first.
    staged.holds("save_drafts");
    click("message", cx);
    cx.simulate_input("Half a thought");
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts_as(2, json!({ "one": "works" })), cx);
    click("restart/now", cx);
    is_read("Saving", cx);
    staged.release("restart_computer", Ok(json!(false)));
    settle(cx);
    staged.lets_go("save_drafts");
    settle(cx);
    let forced = json!({ "request": { "op": "now", "number": 2, "forced": true } });
    assert_eq!(asked_now(&staged).pop().unwrap(), forced);
}

/// The app takes back that the computer restarts, of which the window hears `before` why, or after.
fn did_not_come(before: bool, cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", json!({}))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "saved" })), cx);
    staged.holds("restart_computer");
    waits(Duration::from_secs(4), cx);
    assert_eq!(asked_now(&staged).len(), 1);
    let mut comes = restarts(json!({ "one": "saved" }));
    comes["restart"]["now"] = true.into();
    tells(comes, cx);
    is_read("Restarting", cx);
    let why = "Not every chat could be saved.";
    let stays = restarts(json!({ "one": "unsaved" }));
    if before {
        tells(stays, cx);
        staged.release("restart_computer", Err(why.into()));
        settle(cx);
    } else {
        staged.release("restart_computer", Err(why.into()));
        settle(cx);
        tells(stays, cx);
    }
    is_read(why, cx);
    is_read("0 of 1 ready", cx);
    assert!(!disabled(cx).iter().any(|line| line.contains("Cancel")));
    // Saved by now, it still comes only as they say.
    tells(restarts(json!({ "one": "ended" })), cx);
    waits(Duration::from_secs(10), cx);
    assert_eq!(asked_now(&staged).len(), 1);
}

#[gpui_kit::test]
fn a_restart_that_did_not_come_after_all_waits_for_its_user(cx: &mut TestAppContext) {
    did_not_come(true, cx);
}

#[gpui_kit::test]
fn so_does_one_whose_reason_came_before_it_was_taken_back(cx: &mut TestAppContext) {
    did_not_come(false, cx);
}

#[gpui_kit::test]
fn a_chat_that_has_yet_to_come_here_can_be_left_behind_too(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", json!({}))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    // A phone asked for its reply, and nobody knows since when it does what.
    tells(restarts(json!({ "far": "works" })), cx);
    is_read("0 of 1 ready", cx);
    assert!(place("restart/far", cx).is_some());
    assert!(place("restart/skip/far", cx).is_none());
    cx.update(|_, cx| {
        let clock = cx.model().clock.clone();
        let later = format::parse(NOW).unwrap() + 10 * 60_000;
        clock.update(cx, |clock, cx| clock.put(later, cx));
    });
    settle(cx);
    click("restart/skip/far", cx);
    let last = staged.asked("restart_computer").pop().unwrap();
    let skip = json!({ "op": "skip", "number": 7,
        "chats": { "far": { "run": "far-run", "step": "works" } } });
    assert_eq!(last, json!({ "request": skip }));
}

#[gpui_kit::test]
fn a_restart_that_can_no_longer_be_called_off_shows_again(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "works" })), cx);
    staged.answers("restart_computer", |asked| {
        Ok(json!(asked["request"]["op"] != "cancel"))
    });
    click("restart/cancel", cx);
    is_not_read("The computer stays on.", cx);
    is_read("Restarting the computer", cx);
    let comes = json!({ "restart": { "chats": { "one": "works" }, "now": true } });
    tells(comes, cx);
    assert!(disabled(cx).iter().any(|line| line.contains("Cancel")));
}

#[gpui_kit::test]
fn a_chat_that_works_again_as_it_counts_down_is_waited_for(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "hangs" })), cx);
    // The app finds that it goes on, before it told of that.
    staged.answers("restart_computer", |_| Ok(json!(false)));
    waits(Duration::from_secs(4), cx);
    assert_eq!(asked_now(&staged).len(), 1);
    tells(restarts(json!({ "one": "works" })), cx);
    waits(Duration::from_secs(10), cx);
    assert_eq!(asked_now(&staged).len(), 1);
    is_read("0 of 1 ready", cx);
    assert!(!disabled(cx).iter().any(|line| line.contains("Cancel")));
    // It comes once the chat is ready again.
    staged.answers("restart_computer", |_| Ok(json!(true)));
    tells(restarts(json!({ "one": "saved" })), cx);
    waits(Duration::from_secs(4), cx);
    assert_eq!(asked_now(&staged).len(), 2);
}

#[gpui_kit::test]
fn with_nobody_at_work_it_comes_at_once(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", json!({}))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({})), cx);
    is_read("In 3", cx);
    waits(Duration::from_secs(4), cx);
    assert_eq!(asked_now(&staged).len(), 1);
}

#[gpui_kit::test]
fn nothing_written_here_is_lost_with_it_unless_its_user_says_so(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", json!({}))];
    let (staged, cx) = open(chats, at("one"), cx);
    staged.answers("save_drafts", |_| Err("The disk is full.".into()));
    click("message", cx);
    cx.simulate_input("Half a thought");
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({})), cx);
    waits(Duration::from_secs(4), cx);
    is_read(
        "Unsent drafts could not be saved on this device. The disk is full.",
        cx,
    );
    // It comes by itself no more, however long it waits.
    waits(Duration::from_secs(30), cx);
    assert_eq!(asked_now(&staged), Vec::<Value>::new());
    is_read("Restarting the computer", cx);
    // They were told, and have it come all the same.
    click("restart/now", cx);
    let forced = json!({ "request": { "op": "now", "number": 7, "forced": true } });
    assert_eq!(asked_now(&staged), [forced]);
}

#[gpui_kit::test]
fn a_restart_that_was_refused_is_asked_for_again_by_its_user_alone(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", json!({}))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    let why = "Agent Studio cannot open by itself after the restart: Access is denied.";
    staged.answers("restart_computer", move |_| Err(why.into()));
    tells(restarts(json!({})), cx);
    waits(Duration::from_secs(4), cx);
    is_read(why, cx);
    waits(Duration::from_secs(30), cx);
    assert_eq!(asked_now(&staged).len(), 1);
    staged.answers("restart_computer", |_| Ok(json!(true)));
    click("restart/now", cx);
    assert_eq!(asked_now(&staged).len(), 2);
}

#[gpui_kit::test]
fn a_restart_whose_dialog_is_closed_can_be_gone_back_to(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    assert!(place("sidebar-restart", cx).is_none());
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "deaf" })), cx);
    keys("escape", cx);
    is_not_read("Restarting the computer", cx);
    is_read("Restarts soon", cx);
    assert!(silent(cx).is_empty(), "{:?}", silent(cx));
    click("sidebar-restart", cx);
    is_read("Restarting the computer", cx);
    is_read("0 of 1 ready", cx);
    // It is the same restart.
    assert_eq!(staged.asked("restart_computer").len(), 1);
    click("restart/cancel", cx);
    tells(json!({}), cx);
    assert!(place("sidebar-restart", cx).is_none());
}

#[gpui_kit::test]
fn only_the_chat_a_row_names_is_waited_for_no_longer(cx: &mut TestAppContext) {
    let mut review = chat("review", "Review the move", runs("Read"));
    review["startedBy"] = json!({ "chatId": "one", "runId": "one-run" });
    review["messages"][0]["senders"] = json!([{ "chatId": "one", "name": "Move the store" }]);
    let chats = vec![chat("one", "Move the store", runs("Bash")), review];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "works", "review": "works" })), cx);
    is_read("Don’t wait for Move the store", cx);
    click("restart/skip/one", cx);
    let last = staged.asked("restart_computer").pop().unwrap();
    assert_eq!(
        last,
        json!({ "request": { "op": "skip", "number": 7, "chats": {
            "one": { "run": "one-run", "step": "works" } } } })
    );
    // Then the one that works for it, by its own name.
    tells(restarts(json!({ "one": "skipped", "review": "works" })), cx);
    is_read("Don’t wait for Review the move", cx);
    is_read("0 of 1 ready", cx);
    // What could not be saved can be left behind at once.
    tells(restarts(json!({ "one": "unsaved", "review": "saved" })), cx);
    is_read("Its reply cannot be saved", cx);
    assert!(place("restart/skip/one", cx).is_some());
}

/// A name and a command as agents write them, which no line has room for.
const LONG: &str = "Move the store of every station by the hour, with its gaps, its gusts and its nights, to the \
    other disk, wherever a reading is missing and whoever asks for it";

fn runs_long() -> Value {
    let mut own = runs("Bash");
    own["blocks"][0]["tool"]["operation"] = "command".into();
    own["blocks"][0]["tool"]["commandRun"] = true.into();
    own["blocks"][0]["tool"]["command"] = LONG.into();
    own
}

#[gpui_kit::test]
fn what_stands_beside_a_name_stays_however_long_that_is(cx: &mut TestAppContext) {
    let stopped = |mut own: Value| {
        with(
            &mut own,
            json!({ "status": "cancelled", "cutOff": { "at": STOPPED, "by": "app" } }),
        );
        own
    };
    let chats = vec![
        chat("one", "Name it", runs("Bash")),
        chat("two", LONG, runs_long()),
        chat("cut", "Test it", cut("app")),
        chat("cut-long", LONG, stopped(runs_long())),
    ];
    let (_, cx) = open(chats, at("cut"), cx);
    let lies = |name: &str, cx: &mut VisualTestContext| {
        place(name, cx).unwrap_or_else(|| panic!("{name} is not there"))
    };
    for size in [size(px(1400.), px(1000.)), size(px(840.), px(640.))] {
        cx.simulate_resize(size);
        // The card at a chat's end.
        for own in ["go-on", "all"] {
            let mut places = Vec::new();
            for id in ["cut", "cut-long"] {
                cx.update(|_, cx| sidebar::open(&id.into(), cx));
                settle(cx);
                places.push(lies(&format!("{id}-said/cut/{own}"), cx));
            }
            assert_eq!(
                places[0].size.width, places[1].size.width,
                "{own} at {size:?}"
            );
            assert_eq!(places[0].right(), places[1].right(), "{own} at {size:?}");
        }
        // The rows of the restart, whose times have the button to wait no longer beside them.
        cx.update(|_, cx| ask_to_restart(cx));
        tells(restarts(json!({ "one": "works", "two": "works" })), cx);
        let (short, long) = (lies("restart/skip/one", cx), lies("restart/skip/two", cx));
        assert_eq!(short.size, long.size, "at {size:?}");
        assert_eq!(short.right(), long.right(), "at {size:?}");
        let row = lies("restart/two", cx);
        assert!(long.left() > row.left() && long.right() < row.right() - px(44.));
        assert_eq!(
            lies("restart/one", cx).size,
            row.size,
            "one line each at {size:?}"
        );
        tells(json!({ "powershell": { "hangs": true, "chats": {} } }), cx);
    }
}

#[gpui_kit::test]
fn a_restart_is_called_off_while_it_waits_or_counts(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "Move the store", runs("Bash"))];
    let (staged, cx) = open(chats, at("one"), cx);
    cx.update(|_, cx| ask_to_restart(cx));
    tells(restarts(json!({ "one": "saved" })), cx);
    click("restart/cancel", cx);
    let last = staged.asked("restart_computer").pop().unwrap();
    assert_eq!(last, json!({ "request": { "op": "cancel", "number": 7 } }));
    is_read("The computer stays on.", cx);
    is_not_read("Restarting the computer", cx);
    tells(json!({ "powershell": { "hangs": true, "chats": {} } }), cx);
    waits(Duration::from_secs(5), cx);
    let asked = staged.asked("restart_computer");
    assert!(
        asked.iter().all(|own| own["request"]["op"] != "now"),
        "{asked:?}"
    );
}

#[gpui_kit::test]
fn a_chat_that_saved_waits_for_the_restart_and_not_for_its_user(cx: &mut TestAppContext) {
    let chats = vec![
        chat("one", "Move the store", saved()),
        chat("two", "Name the store", runs("Bash")),
    ];
    let (_, cx) = open(chats, at("one"), cx);
    tells(restarts(json!({ "one": "saved", "two": "works" })), cx);
    assert_eq!(light("one", cx), Some(LightState::Waits(None)));
    assert!(places("one-said/cut/", cx).is_empty());
    assert_eq!(needs(cx), 0);
    tells(json!({}), cx);
    assert_eq!(light("one", cx), Some(LightState::CutOff));
}
