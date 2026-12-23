//! What one does in the time report.
use crate::{
    format::{self, Millis},
    model::{HasModel, Model, Place, staged::Staged},
    testing::{click, keys, place, reads, settle, stage},
    usage,
};
use gpui_kit::{
    IntoElement, ParentElement, SharedString, Styled, TestAppContext, VisualTestContext, div,
};
use serde_json::{Value, json};

const CHAT: &str = "00000000-0000-4000-8000-000000000001";

fn now() -> Millis {
    format::parse("2026-12-22T15:00:00.000Z").unwrap()
}

fn asked(at: usize, text: &str) -> Value {
    json!({ "id": format!("u{at}"), "role": "user", "status": "complete",
        "createdAt": "2026-12-22T10:00:00.000Z", "blocks": [{ "type": "markdown", "text": text }] })
}

/// A reply that thought and ran commands, with as many calls.
fn replied(at: usize, minutes: u64, calls: usize) -> Value {
    let ms = minutes * 60_000;
    let call = |n: usize| {
        json!({ "type": "activity", "text": "Bash", "tool": {
            "id": format!("call-{at}-{n}"), "revision": 1, "category": "tool", "name": "Bash",
            "status": "complete", "command": format!("node step-{n}.mjs"), "commandRun": true,
            "startMs": n * 1000, "elapsedMs": 2000 + n * 100, "facts": [], "sources": [],
            "agents": [] } })
    };
    json!({ "id": format!("a{at}"), "role": "assistant", "status": "complete",
        "runId": format!("run-{at}"), "createdAt": "2026-12-22T10:00:00.000Z", "durationMs": ms,
        "blocks": (0..calls).map(call).collect::<Vec<_>>(),
        "timeSpent": { "version": 1, "revision": 1, "runId": format!("run-{at}"), "requests": 3,
            "spent": { "thinking": ms / 4, "commands": ms - ms / 4 },
            "timeline": { "kinds": ["thinking", "commands"], "runs": [0, ms / 4, 1, ms - ms / 4] },
            "steps": [{ "at": 0, "title": "Read" }, { "at": ms / 2, "title": "Write" }] } })
}

fn workspace(messages: Vec<Value>) -> Value {
    json!({ "version": 3, "conversations": [{
        "id": CHAT, "title": "A chat of three", "messages": messages,
        "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
        "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" },
    }] })
}

fn three() -> Vec<Value> {
    vec![
        asked(1, "Read the parser"),
        replied(1, 10, 2),
        asked(2, "**Rework** it\nall"),
        replied(2, 30, 9),
        asked(3, "Tidy up"),
        replied(3, 1, 0),
    ]
}

/// The window's reports over a chat of `messages`, open on the reply `on`.
fn open<'a>(
    messages: Vec<Value>,
    on: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (Staged, Model, &'a mut VisualTestContext) {
    let staged = cx.update(|cx| {
        format::set_locale("en-US");
        Model::stage(workspace(messages), now(), cx)
    });
    let model = cx.update(|cx| cx.model().clone());
    let to = Place::Chat(SharedString::from(CHAT));
    model.nav.update(cx, |nav, cx| nav.go(to, cx));
    cx.run_until_parked();
    let (_, cx) = stage(cx, |_, cx| {
        let nav = cx.model().nav.read(cx);
        let over: Vec<_> = nav.over().map(|(_, view)| view.clone()).collect();
        div()
            .relative()
            .size_full()
            .children(over)
            .into_any_element()
    });
    let on = on.map(|on| SharedString::from(on.to_owned()));
    cx.update(|_, cx| usage::time_report(&CHAT.into(), on.as_ref(), cx));
    settle(cx);
    (staged, model, cx)
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    place("time-report", cx).is_some()
}

/// The words of the first thing read aloud that begins with `role` and holds `words`.
fn read(role: &str, words: &str, cx: &mut VisualTestContext) -> Option<String> {
    let lines = reads(cx);
    let mut found = lines
        .iter()
        .filter(|line| line.starts_with(role) && line.contains(words));
    found.next().cloned()
}

#[gpui_kit::test]
fn it_goes_from_reply_to_reply_and_to_the_whole_chat(cx: &mut TestAppContext) {
    let (_, _, cx) = open(three(), Some("a2"), cx);
    assert!(
        read("", "2 of 3 Rework it", cx).is_some(),
        "named by what was asked"
    );
    assert!(read("", "30m 0s 3 model requests", cx).is_some());
    assert!(place("ribbon", cx).is_some());
    click("earlier", cx);
    assert!(read("", "1 of 3 Read the parser", cx).is_some());
    click("earlier", cx);
    assert!(read("", "1 of 3", cx).is_some(), "there is none before it");
    click("later", cx);
    click("later", cx);
    assert!(read("", "3 of 3 Tidy up", cx).is_some());
    click("time-scope/chat", cx);
    assert!(read("", "41m 0s 3 replies · 9 model requests", cx).is_some());
    assert!(place("ribbon", cx).is_none(), "a timeline is one reply's");
    assert!(place("earlier", cx).is_none());
    // One response is the last one, and a row goes to its own.
    click("time-scope/reply", cx);
    assert!(read("", "3 of 3", cx).is_some());
    click("time-scope/chat", cx);
    click("time-report/chat/replies/0/opens", cx);
    assert!(read("", "1 of 3 Read the parser", cx).is_some());
}

#[gpui_kit::test]
fn it_closes_as_a_dialog_does(cx: &mut TestAppContext) {
    let (_, model, cx) = open(three(), None, cx);
    // What had the keyboard is gone with the whole chat's rows: Escape closes it all the same.
    click("time-report/chat/replies/1/opens", cx);
    keys("escape", cx);
    assert!(!is_open(cx));
    let again = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| usage::time_report(&CHAT.into(), None, cx));
        settle(cx);
        assert!(is_open(cx));
    };
    again(cx);
    click("time-report/close", cx);
    assert!(!is_open(cx));
    again(cx);
    keys("enter", cx);
    assert!(!is_open(cx), "its close button has the keyboard first");
    again(cx);
    model.nav.update(cx, |nav, cx| nav.go(Place::Settings, cx));
    settle(cx);
    assert!(!is_open(cx), "it is of the chat the window left");
}

#[gpui_kit::test]
fn a_list_shows_all_it_has_once_asked(cx: &mut TestAppContext) {
    let (_, _, cx) = open(three(), Some("a2"), cx);
    let calls = |cx: &mut VisualTestContext| {
        let lines = reads(cx);
        lines
            .iter()
            .filter(|line| line.contains("node step-"))
            .count()
    };
    assert_eq!(calls(cx), 6);
    assert!(read("Button", "Show all 9", cx).is_some());
    // They are the last of it.
    click("total", cx);
    keys("end", cx);
    click("more/ran", cx);
    assert_eq!(calls(cx), 9);
    keys("end", cx);
    click("more/ran", cx);
    assert_eq!(calls(cx), 6);
}

#[gpui_kit::test]
fn it_copies_what_shows_as_markdown(cx: &mut TestAppContext) {
    let (_, _, cx) = open(three(), Some("a2"), cx);
    let copied = |cx: &mut VisualTestContext| {
        let item = cx.update(|_, cx| cx.read_from_clipboard());
        item.and_then(|item| item.text()).unwrap_or_default()
    };
    click("copy", cx);
    let text = copied(cx);
    assert!(
        text.starts_with("# Time report: A chat of three\n\nThis response, 30m 0s"),
        "{text}"
    );
    assert!(read("Button", "Copied", cx).is_some());
    for _ in 0..3 {
        settle(cx);
    }
    assert!(read("Button", "Copied", cx).is_none(), "for a moment");
    click("time-scope/chat", cx);
    click("copy", cx);
    assert!(copied(cx).contains("\n\nWhole chat, 41m 0s over 3 replies"));
}

#[gpui_kit::test]
fn a_chat_that_recorded_nothing_says_so(cx: &mut TestAppContext) {
    let mut reply = replied(1, 1, 0);
    let fields = reply.as_object_mut().unwrap();
    fields.remove("durationMs");
    fields.remove("timeSpent");
    let (_, _, cx) = open(vec![asked(1, "Hello"), reply], None, cx);
    assert!(read("", "Not recorded for this chat.", cx).is_some());
    let before = cx.update(|_, cx| cx.read_from_clipboard());
    click("copy", cx);
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard()),
        before,
        "there is nothing to copy"
    );
    click("time-scope/reply", cx);
    assert!(
        read("", "Not recorded for this chat.", cx).is_some(),
        "nor a reply to go to"
    );
}

#[gpui_kit::test]
fn it_is_read_again_once_a_message_is_more(cx: &mut TestAppContext) {
    let (staged, model, cx) = open(three(), None, cx);
    assert!(read("", "41m 0s 3 replies", cx).is_some());
    let mut messages = three();
    messages.extend([asked(4, "One more"), replied(4, 9, 1)]);
    let chat = workspace(messages)["conversations"][0].clone();
    let change = json!({ "changes": [{ "id": CHAT, "whole": chat }], "order": [CHAT],
        "index": staged.settings() });
    cx.update(|_, cx| {
        let saved = model.client.call::<Value>("change_workspace", change);
        cx.background_executor().spawn(saved).detach();
        let told = json!({ "chats": [CHAT], "removed": [], "meta": false });
        model.client.tell("studio-sync", &told, cx);
    });
    settle(cx);
    assert!(read("", "50m 0s 4 replies", cx).is_some());
}
