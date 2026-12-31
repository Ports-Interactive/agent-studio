//! What the field finds, in the whole window over an app a test plays.
use crate::{
    model::{HasModel, Place, Scratch},
    shell_tests::{chat, chats_of, open},
    testing::{keys, reads, settle},
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

/// The names of what is found, from the top, as assistive technology is told them.
fn found(cx: &mut VisualTestContext) -> Vec<String> {
    let all = reads(cx);
    let from = all.iter().position(|line| line.ends_with(" Found"));
    let from = from.unwrap_or_else(|| panic!("nothing is listed: {all:#?}"));
    let rows = all[from + 1..].iter();
    rows.filter_map(|line| line.strip_prefix("Button ").map(str::to_owned))
        .collect()
}

/// Writes `words` in the field, in place of what it holds.
fn look_for(words: &str, cx: &mut VisualTestContext) -> Vec<String> {
    keys("ctrl-a", cx);
    cx.simulate_input(words);
    settle(cx);
    found(cx)
}

fn three() -> Value {
    let away = json!({ "archived": true,
        "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\Trees\\blue-heron" },
        "worktree": { "id": "w", "folder": "C:\\Projects\\harbour", "branch": "x" } });
    let codex = json!({ "settings": { "provider": "codex", "model": "gpt-6.3-astra" } });
    let chats = vec![
        chat("tide", "14:00", json!({ "title": "The tide of the week" })),
        chat("old", "13:00", away),
        chat("other", "12:00", codex),
    ];
    chats_of(chats, json!({}))
}

#[gpui_kit::test]
fn a_chat_is_found_by_its_agent_its_account_and_where_it_is(cx: &mut TestAppContext) {
    let (_, cx) = open(three(), Place::Chat("tide".into()), cx);
    cx.update(super::toggle);
    settle(cx);
    let titles = |found: Vec<String>, titles: &[&str]| assert_eq!(found, titles);
    // Its project, which it is told by, its worktree, its agent and its account.
    titles(look_for("harbour", cx), &["Old harbour"]);
    titles(look_for("blue-heron", cx), &["Old harbour"]);
    titles(look_for("codex astra", cx), &["Other atlas"]);
    let found = look_for("personal", cx);
    assert_eq!(found.len(), 2, "{found:?}");
    // What is called so comes before what only has it around.
    let found = look_for("claude", cx);
    assert!(found[0].starts_with("Compact Claude chats at"), "{found:?}");
    assert!(
        found
            .iter()
            .any(|own| own.starts_with("The tide of the week")),
        "{found:?}"
    );
}

/// The lists have no field of their own: what is in History is found here, once it is looked for.
#[gpui_kit::test]
fn a_chat_of_history_is_found_by_its_name_and_opens(cx: &mut TestAppContext) {
    let away = json!({ "archived": true, "title": "Voice of the guide" });
    let chats = vec![
        chat("tide", "14:00", json!({})),
        chat("voice", "13:00", away),
    ];
    let (_, cx) = open(chats_of(chats, json!({})), Place::Chat("tide".into()), cx);
    cx.update(super::toggle);
    settle(cx);
    let before = found(cx);
    assert!(!before.iter().any(|own| own.starts_with("Voice")));
    assert_eq!(look_for("the guide", cx), ["Voice of the guide atlas"]);
    keys("enter", cx);
    settle(cx);
    let place = cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Chat("voice".into()));
}

/// The app's own updates are in About, and those of the CLIs with this computer.
#[gpui_kit::test]
fn updates_are_found_on_the_page_they_are_on(cx: &mut TestAppContext) {
    let (_, cx) = open(three(), Place::Chat("tide".into()), cx);
    cx.update(super::toggle);
    settle(cx);
    let found = look_for("updates", cx);
    let all = ["About", "CLI updates This computer", "App updates About"];
    assert_eq!(found, all);
    assert_eq!(look_for("cli updates", cx), [all[1]]);
    assert_eq!(look_for("app updates", cx), ["About", all[2]]);
    keys("enter", cx);
    settle(cx);
    cx.update(|_, cx| {
        let model = cx.model();
        assert_eq!(*model.nav.read(cx).place(), Place::Settings);
        assert_eq!(model.nav.read(cx).page(&Place::Settings), "about");
    });
}

/// The name of a chat keeps its room: why it failed or what it waits for is told where there is more.
#[gpui_kit::test]
fn beside_a_chat_stands_how_it_does_or_its_folder(cx: &mut TestAppContext) {
    let mut server = chat("server", "13:00", json!({}));
    let reply = &mut server["messages"][1];
    reply["status"] = "error".into();
    reply["error"] = "The server refused the key. Nothing was changed on it.".into();
    let chats = vec![
        chat("tide", "14:00", json!({})),
        chat("quiet", "12:00", json!({})),
        server,
    ];
    let (_, cx) = open(chats_of(chats, json!({})), Place::Chat("tide".into()), cx);
    cx.update(|_, cx| {
        let watch = crate::sidebar::pending_watch(cx);
        watch.update(cx, |watch, cx| {
            watch.holds_unread(vec!["server".into()], cx)
        });
    });
    cx.update(super::toggle);
    settle(cx);
    assert_eq!(look_for("quiet", cx), &["Quiet atlas"]);
    assert_eq!(look_for("server", cx)[0], "Server Failed");
}

#[gpui_kit::test]
fn a_draft_is_found_and_goes_on(cx: &mut TestAppContext) {
    let (_, cx) = open(three(), Place::Chat("tide".into()), cx);
    let draft = |id: &'static str, title: &'static str, filled: bool| Scratch {
        id: id.into(),
        title: title.into(),
        filled,
        ..Scratch::default()
    };
    cx.update(|_, cx| {
        let drafts = vec![
            draft("a", "Water the plants", true),
            draft("b", "New chat", false),
        ];
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.restore(drafts, cx));
    });
    cx.update(super::toggle);
    settle(cx);
    let found = look_for("water", cx);
    assert_eq!(found, ["Water the plants"]);
    keys("enter", cx);
    settle(cx);
    cx.update(|_, cx| {
        let model = cx.model().clone();
        assert_eq!(*model.nav.read(cx).place(), Place::NewChat);
        assert_eq!(model.next.read(cx).scratch().unwrap().id, "a");
    });
}
