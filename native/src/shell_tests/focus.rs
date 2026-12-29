//! Where the keyboard is once the window shows something else: with what its user writes next.
use super::{chat, chats_of, on, open};
use crate::{
    frame::{
        self,
        keys::{Does, Pressed},
    },
    model::{HasModel, Place},
    testing::{choose, click, keys, place, places, reads, settle},
};
use gpui_kit::{Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use serde_json::json;

const COMPOSER: &str = "MultilineTextInput Message";

fn shown(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
}

fn is(chat: &str) -> Place {
    Place::Chat(chat.to_owned().into())
}

/// Two chats of a folder, the first of them open.
fn two(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let chats = [
        chat("first", "14:00", json!({})),
        chat("second", "13:00", json!({})),
    ];
    open(chats_of(chats.into(), json!({})), is("first"), cx).1
}

/// A control that goes as it is pressed leaves the keyboard to what was around it, as in a page.
#[gpui_kit::test]
fn the_keyboard_is_not_lost_with_what_had_it(cx: &mut TestAppContext) {
    let cx = two(cx);
    let dismissed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.tell("It is saved.", cx));
        });
        settle(cx);
        click("dismiss-notice", cx);
        assert!(place("dismiss-notice", cx).is_none());
    };
    dismissed(cx);
    keys("tab", cx);
    assert!(on(cx).is_some(), "Tab goes nowhere");
    dismissed(cx);
    keys(
        if cfg!(target_os = "macos") {
            "cmd-n"
        } else {
            "ctrl-n"
        },
        cx,
    );
    assert_eq!(shown(cx), Place::NewChat);
}

fn ask_menu(name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    settle(cx);
}

#[gpui_kit::test]
fn the_chat_in_the_place_of_one_put_away_is_ready_to_be_written_in(cx: &mut TestAppContext) {
    let cx = two(cx);
    click("archive", cx);
    assert_eq!(shown(cx), is("second"));
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
    // The last one gives way to Now, where nothing is written.
    choose("more", "Snooze", cx);
    assert_eq!(shown(cx), Place::Now);
}

#[gpui_kit::test]
fn the_chat_in_the_place_of_a_deleted_one_is_ready_to_be_written_in(cx: &mut TestAppContext) {
    let cx = two(cx);
    ask_menu("chat:first", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    assert_eq!(shown(cx), is("second"));
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
}

#[gpui_kit::test]
fn a_new_chat_in_a_chosen_folder_is_written_at_once(cx: &mut TestAppContext) {
    let cx = two(cx);
    let folder = places("folder:", cx)
        .into_iter()
        .find(|(name, _)| name.ends_with("/new"));
    click(&folder.expect("a folder has a + of its own").0, cx);
    assert_eq!(shown(cx), Place::NewChat);
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
    keys("h i", cx);
    // What is written is the new chat's alone, and stays there.
    click("chat:second", cx);
    assert_eq!(shown(cx), is("second"));
    cx.update(|_, cx| {
        let next = cx.model().next.read(cx);
        assert_eq!(next.scratches().len(), 1);
        assert_eq!(next.scratches()[0].title, "hi");
    });
}

/// Option with most keys writes something on a Mac: `ñ` begins with that and an N on many keyboards, others have
/// brackets on its digits. That goes into the message, whatever the window has the key for, which is heard
/// where nothing is written.
#[gpui_kit::test]
fn what_option_writes_on_a_mac_is_the_messages(cx: &mut TestAppContext) {
    let cx = two(cx);
    let press = |key: &str, writes: &str, cx: &mut VisualTestContext| {
        let keystroke = Keystroke {
            modifiers: Modifiers::alt(),
            key: key.to_owned(),
            key_char: Some(writes.to_owned()),
        };
        cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx));
        settle(cx);
    };
    let is_told = |cx: &mut VisualTestContext| {
        let all = reads(cx);
        all.iter().any(|line| line.contains("Nothing needs you."))
    };
    let new = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| super::go(Place::NewChat, cx));
        settle(cx);
        click("message", cx);
        assert_eq!(on(cx).as_deref(), Some(COMPOSER));
    };
    // Elsewhere it writes nothing, and the first digits choose where the chat begins.
    new(cx);
    press("n", "", cx);
    assert!(is_told(cx));
    frame::AS_ON_A_MAC.set(true);
    new(cx);
    let before = cx.update(|_, cx| cx.model().next.read(cx).location(cx));
    for (key, writes) in [
        ("n", "\u{2dc}"),
        ("5", "["),
        ("1", "\u{a1}"),
        ("h", "\u{2d9}"),
    ] {
        press(key, writes, cx);
    }
    cx.update(|_, cx| {
        let next = cx.model().next.read(cx);
        assert_eq!(next.scratches()[0].title, "\u{2dc}[\u{a1}\u{2d9}");
        assert_eq!(next.location(cx), before);
    });
    assert_eq!(shown(cx), Place::NewChat);
    // What is chosen in the menu bar right after one of them was not written by it.
    cx.update(|window, cx| window.dispatch_action(Box::new(Pressed::from(Does::Now)), cx));
    settle(cx);
    assert_eq!(shown(cx), Place::Now);
    // On a page nothing is written.
    cx.update(|_, cx| super::go(is("first"), cx));
    settle(cx);
    cx.update(|window, cx| window.blur(cx));
    press("h", "\u{2d9}", cx);
    let archived = cx.update(|_, cx| {
        let workspace = cx.model().workspace.read(cx);
        workspace.row("first").is_some_and(|row| row.archived)
    });
    assert!(archived, "it moves the chat to History there");
}

#[gpui_kit::test]
fn a_card_opens_its_chat_to_go_on_with(cx: &mut TestAppContext) {
    let away = chat("away", "10:00", json!({ "archived": true }));
    let chats = vec![away, chat("open", "14:00", json!({}))];
    let more = json!({
        "snoozes": [{ "conversationId": "away", "lastMessageId": "away-said",
            "at": "2026-12-22T13:00:00.000Z" }],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let cx = open(chats_of(chats, more), is("open"), cx).1;
    click("card:away/open", cx);
    assert_eq!(shown(cx), is("away"));
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
}

#[gpui_kit::test]
fn the_key_for_a_new_chat_is_heard_everywhere_but_under_a_dialog(cx: &mut TestAppContext) {
    let cx = two(cx);
    let key = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    };
    let goes = |to: Place, from: Option<&str>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| super::go(to, cx));
        settle(cx);
        if let Some(from) = from {
            click(from, cx);
        }
        keys(key, cx);
        shown(cx)
    };
    assert_eq!(goes(is("first"), None, cx), Place::NewChat);
    assert_eq!(goes(is("first"), Some("message"), cx), Place::NewChat);
    // The search is what the keyboard is in while it shows.
    assert_eq!(goes(is("first"), Some("search"), cx), is("first"));
    keys("escape", cx);
    for page in [Place::Settings, Place::Now, Place::Usage] {
        assert_eq!(goes(page, None, cx), Place::NewChat);
    }
    cx.update(|_, cx| super::go(is("first"), cx));
    settle(cx);
    ask_menu("chat:first", cx);
    click("menu/Delete", cx);
    keys(key, cx);
    assert_eq!(shown(cx), is("first"), "the question is answered first");
}
