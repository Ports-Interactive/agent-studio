//! What one part of the window asks of another, as its user sees it: the acts of a card, a panel or a
//! page that reach the lists, the composer and the new chat beside them.
use super::{chat, chats_of, go, on, open};
use crate::{
    format,
    model::{HasModel, Place, staged::Staged},
    settings::Played,
    sidebar,
    testing::{self, choose, click, keys, place, settle},
};
use gpui_kit::{SharedString, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};

const COMPOSER: &str = "MultilineTextInput Message";

fn shown(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
}

fn is(chat: &str) -> Place {
    Place::Chat(chat.to_owned().into())
}

/// A chat put away while it waited for its usage limit, which has reset since.
fn held(id: &str) -> Value {
    let mut chat = chat(id, "12:00", json!({ "archived": true }));
    let text = "You've hit your session limit · resets 2pm (UTC)";
    let stopped = json!({
        "status": "error", "error": text, "usageLimit": { "revision": 1, "text": text },
        "autoContinue": { "at": "2026-12-22T14:01:00.000Z", "held": true,
            "changedAt": "2026-12-22T12:30:00.000Z" },
    });
    let stopped = stopped.as_object().cloned().unwrap();
    chat["messages"][1].as_object_mut().unwrap().extend(stopped);
    chat
}

/// The keys of Find are the chat's, wherever the keyboard is, and do nothing on a page.
#[gpui_kit::test]
fn words_are_looked_for_in_a_chat_alone(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "14:00", json!({}))];
    let (_, cx) = open(chats_of(chats, json!({})), is("one"), cx);
    for from in ["message", "search"] {
        click(from, cx);
        let before = on(cx);
        keys("ctrl-f", cx);
        assert_eq!(on(cx).as_deref(), Some("SearchInput Find"), "from {from}");
        keys("escape", cx);
        assert_eq!(on(cx), before);
        assert!(place("find-close", cx).is_none());
    }
    for page in [Place::Settings, Place::Usage, Place::Now] {
        cx.update(|_, cx| go(page, cx));
        settle(cx);
        keys("ctrl-f f3", cx);
        assert!(place("find-close", cx).is_none());
    }
}

/// Whether assistive technology reads `line` in the window.
fn says(line: &str, cx: &mut VisualTestContext) -> bool {
    testing::told(cx).iter().any(|told| told == line)
}

fn archived(staged: &Staged, chat: &str) -> bool {
    staged.chat(chat).unwrap()["archived"] == true
}

/// Its own card sends it on as the card atop Active does: back in Active, and past what another
/// device queued behind the reply, which waits for its user.
#[gpui_kit::test]
fn a_held_chat_goes_on_from_its_own_card_and_comes_back(cx: &mut TestAppContext) {
    let queued = json!({ "queuedMessages": [{ "id": "later", "conversationId": "held",
        "text": "Then the tests.", "held": true, "from": "laptop" }] });
    let workspace = chats_of(
        vec![held("held"), chat("other", "14:00", json!({}))],
        queued,
    );
    let (staged, cx) = open(workspace, is("held"), cx);
    assert!(says("Tab Active 1", cx), "it is in History");
    click("held-said/continue", cx);
    let sent = staged.asked("send_message");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["ask"]["conversationId"], "held");
    assert_eq!(sent[0]["ask"]["message"]["sentBy"], "limit");
    assert!(!archived(&staged, "held"));
    assert!(says("Tab Active 2", cx), "the lists have it back");
    assert!(place("chat:held", cx).is_some());
    assert_eq!(staged.settings()["queuedMessages"][0]["id"], "later");
}

#[gpui_kit::test]
fn a_held_chat_whose_account_cannot_answer_opens_instead(cx: &mut TestAppContext) {
    let mut workspace = chats_of(vec![held("held")], json!({}));
    workspace["accounts"]["statuses"]["mine"]["auth"] = json!("login");
    let (staged, cx) = open(workspace, Place::NewChat, cx);
    click("card:held/go-on", cx);
    assert_eq!(shown(cx), is("held"));
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
    assert!(staged.asked("send_message").is_empty());
    assert!(archived(&staged, "held"), "it stays where it is");
}

#[gpui_kit::test]
fn a_copy_of_a_chat_ends_the_search_that_hides_it(cx: &mut TestAppContext) {
    let chats = vec![
        chat("first", "14:00", json!({})),
        chat("second", "13:00", json!({})),
    ];
    let (_, cx) = open(chats_of(chats, json!({})), is("first"), cx);
    click("search", cx);
    keys("s e c", cx);
    assert!(place("chat:first", cx).is_none() && place("chat:second", cx).is_some());
    click("fork", cx);
    let Place::Chat(copy) = shown(cx) else {
        panic!("the copy opens");
    };
    assert_ne!(copy, "first");
    assert_eq!(cx.update(|_, cx| sidebar::search(cx)), "");
    assert!(place(&format!("chat:{copy}"), cx).is_some());
}

/// Compacting brings a chat back from History, as whatever is sent in it does.
#[gpui_kit::test]
fn compacting_brings_a_chat_back(cx: &mut TestAppContext) {
    let mut chat = chat("away", "14:00", json!({ "archived": true }));
    chat["messages"][1]["settings"] = chat["settings"].clone();
    let (staged, cx) = open(chats_of(vec![chat], json!({})), is("away"), cx);
    staged.answers("read_context", |_| {
        Ok(json!({ "provider": "claude", "commands": [], "entries": [] }))
    });
    click("message", cx);
    cx.simulate_input("/compact");
    settle(cx);
    // It is completed first, and then sent.
    keys("enter enter", cx);
    let sent = staged.asked("send_message");
    assert_eq!(sent.len(), 1, "{sent:?} {:#?}", testing::reads(cx));
    assert_eq!(sent[0]["ask"]["compact"], true);
    assert!(!archived(&staged, "away"));
}

/// Two accounts of one agent, the one new chats start with nearly used up.
fn of_two_accounts() -> Value {
    let now = format::now() / 1000;
    let used = |percent: f64| {
        let window = |id: &str, label: &str, minutes: i64| {
            json!({ "id": id, "label": label, "usedPercent": percent, "windowMinutes": minutes,
                "resetsAt": now + minutes * 30 })
        };
        json!({ "provider": "claude", "checkedAt": now, "windows": [
            window("five_hour", "5-hour", 300), window("seven_day", "Weekly", 10_080),
        ] })
    };
    let status = json!({ "id": "claude", "installed": true, "auth": "ready" });
    let mut workspace = chats_of(
        Vec::new(),
        json!({
            "preferences": {
            "lastProvider": "claude", "connectionByProvider": { "claude": "mine" },
            "recentLocations": [{ "computerId": "pc", "environmentId": "win",
                "path": "C:\\atlas" }],
        },
        }),
    );
    let fleet = &mut workspace["fleet"];
    fleet["accounts"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": "work", "name": "Work", "provider": "claude", "purpose": "work" }));
    fleet["connections"].as_array_mut().unwrap().push(
        json!({ "id": "other", "environmentId": "win", "accountId": "work", "profile": "isolated" }),
    );
    workspace["accounts"] = json!({
        "statuses": { "mine": status, "other": status },
        "usage": { "mine": used(95.), "other": used(5.) },
    });
    workspace
}

/// Settings turns balancing on behind the new chat that is open, which follows it at once.
#[gpui_kit::test]
fn a_new_chat_moves_to_the_least_used_account_as_settings_asks(cx: &mut TestAppContext) {
    let (_, cx) = open(of_two_accounts(), Place::NewChat, cx);
    let account = |cx: &mut VisualTestContext| {
        let settings = cx.update(|_, cx| cx.model().next.read(cx).settings(cx));
        settings.connection_id
    };
    assert_eq!(account(cx).as_deref(), Some("mine"));
    // High enough for the whole page.
    cx.simulate_resize(size(px(1200.), px(4000.)));
    cx.update(|_, cx| crate::frame::go_setting("agents", cx));
    settle(cx);
    choose("balance", "The least used account", cx);
    assert_eq!(account(cx).as_deref(), Some("other"));
    // Turned off again, the chat keeps the account it has.
    choose("balance", "The account used last", cx);
    assert_eq!(account(cx).as_deref(), Some("other"));
}

/// What an account is given by another is part of what its chats go with.
#[gpui_kit::test]
fn model_context_is_read_again_as_an_account_shares_anothers(cx: &mut TestAppContext) {
    let (staged, cx) = open(of_two_accounts(), Place::NewChat, cx);
    staged.answers("read_context", |_| {
        Ok(json!({ "provider": "claude", "model": "", "checkedAt": 1, "entries": [] }))
    });
    // A new chat has no panel yet, and says it in a dialog.
    cx.update(|_, cx| crate::context::open(cx));
    settle(cx);
    let read = staged.asked("read_context").len();
    assert!(read > 0, "it opened on what it read");
    let share = |cx: &mut VisualTestContext, from: &str| {
        let from = SharedString::from(from.to_owned());
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                workspace.change_settings(
                    |raw| {
                        let connection = &mut raw["fleet"]["connections"][0];
                        connection["sharedContextConnectionId"] = from.to_string().into();
                    },
                    cx,
                );
            });
        });
        settle(cx);
    };
    share(cx, "other");
    assert_eq!(staged.asked("read_context").len(), read + 1);
    share(cx, "other");
    assert_eq!(
        staged.asked("read_context").len(),
        read + 1,
        "nothing changed"
    );
}

#[gpui_kit::test]
fn the_app_restarts_to_update_once_everything_is_saved(cx: &mut TestAppContext) {
    let answers = json!({ "app_update_status": { "phase": "ready", "version": "2.0.1" } });
    let chats = vec![chat("first", "14:00", json!({}))];
    let workspace = chats_of(chats, json!({ "answers": answers }));
    let (staged, cx) = open(workspace, is("first"), cx);
    let played = cx.update(|_, cx| Played::stand_in(&answers, cx));
    let asked = || played.asked.borrow().clone();
    // A draft and a change of the chat are on their way to the app.
    for (save, saved) in [("save_drafts", Value::Null), ("change_workspace", json!(0))] {
        staged.answers(save, move |_| Ok(saved.clone()));
        staged.holds(save);
    }
    click("message", cx);
    keys("h i", cx);
    click("pin", cx);
    click("sidebar-update", cx);
    assert!(asked().is_empty(), "nothing is lost with the window");
    staged.lets_go("save_drafts");
    settle(cx);
    assert!(asked().is_empty());
    staged.lets_go("change_workspace");
    settle(cx);
    assert_eq!(asked(), ["restart"]);
    // Refused, it says why.
    *played.refuses.borrow_mut() = Some("The update could not be read.".into());
    click("sidebar-update", cx);
    let told = cx.update(|_, cx| cx.model().nav.read(cx).notice().cloned());
    assert_eq!(told.as_deref(), Some("The update could not be read."));
}
