//! Who answers the next message, as the menu by the box has it, and what the toolbar's actions open.
use super::*;
use crate::chat::Card;
use std::cell::Cell;

/// A new chat goes with the agent and the account chosen by its box, whose menu stays open meanwhile.
#[gpui_kit::test]
fn a_new_chat_takes_the_agent_and_the_account_chosen(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    assert_eq!(shown.next().0["provider"], "claude");
    // An agent with one account alone.
    click("engine", shown.cx);
    click("tab/Codex", shown.cx);
    assert_eq!(shown.next().0["connectionId"], id(122));
    // One of the two accounts of another.
    click("tab/Claude", shown.cx);
    click("menu/Work", shown.cx);
    let (settings, _) = shown.next();
    assert_eq!(settings["provider"], "claude");
    assert_eq!(settings["connectionId"], id(123));
    assert!(shown.place("engine-menu").is_some());
}

/// The menu checks this computer's accounts as it opens, but not at every opening.
#[gpui_kit::test]
fn the_menu_of_who_answers_checks_accounts_now_and_then(cx: &mut TestAppContext) {
    let shown = open(pictured(), Place::NewChat, cx);
    let checks = |cx: &mut VisualTestContext| {
        click("engine", cx);
        keys("escape", cx);
        shown.app.asked("detect_connection")
    };
    shown.cx.executor().advance_clock(Duration::from_secs(11));
    let before = shown.app.asked("detect_connection").len();
    let first = checks(shown.cx);
    assert!(first.len() > before, "each is looked at again");
    for asked in &first[before..] {
        let id: SharedString = asked["connectionId"].as_str().unwrap().to_owned().into();
        let here = shown.cx.update(|_, cx| {
            let workspace = cx.model().workspace.read(cx);
            workspace.host_of(Some(&id)) == crate::client::Host::Here
        });
        assert!(here, "{id} is another computer's");
        let provider = asked["provider"].as_str().unwrap();
        assert!(matches!(provider, "claude" | "codex"), "{provider}");
    }
    assert_eq!(checks(shown.cx).len(), first.len(), "that was just now");
    shown.cx.executor().advance_clock(Duration::from_secs(11));
    assert!(checks(shown.cx).len() > first.len());
}

/// A chat keeps its agent: only its account changes, for the next message, which the line under the
/// toolbar says.
#[gpui_kit::test]
fn a_limited_chat_goes_on_with_another_account(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(204).into()), cx);
    assert!(shown.place("next-message").is_none());
    click("switch-account", shown.cx);
    assert!(shown.place("engine-menu").is_some() && shown.place("tab/Codex").is_none());
    assert!(shown.place("menu/Least used").is_none(), "that is for a new chat");
    click("menu/Work", shown.cx);
    keys("escape", shown.cx);
    assert_eq!(shown.next().0["connectionId"], id(123));
    assert!(shown.place("next-message").is_some());
}

/// What the chat waits for can be turned off.
#[gpui_kit::test]
fn a_chat_is_kept_from_going_on_after_its_limit(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(204).into()), cx);
    let reply = shown.app.chat(&id(204)).unwrap()["messages"][1]["id"].clone();
    let cancel = format!("{}/cancel", reply.as_str().unwrap());
    assert!(shown.place("limit").is_some());
    click(&cancel, shown.cx);
    let plan = shown.app.chat(&id(204)).unwrap()["messages"][1]["autoContinue"].clone();
    assert_eq!(plan["off"], true);
    assert!(shown.place(&cancel).is_none(), "it no longer goes on");
}

/// The instructions are written in their dialog, which Enter in a line of it saves.
#[gpui_kit::test]
fn chat_instructions_are_kept_with_the_chat(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    click("instructions", shown.cx);
    shown.cx.simulate_input("Answer in one line.");
    settle(shown.cx);
    click("instructions/fallback", shown.cx);
    shown.cx.simulate_input("sonnet,,haiku");
    keys("enter", shown.cx);
    assert!(
        shown.place("chat-instructions").is_some(),
        "that names no models"
    );
    choose_all(shown.cx);
    shown.cx.simulate_input("sonnet, haiku");
    keys("enter", shown.cx);
    assert!(shown.place("chat-instructions").is_none());
    let (settings, _) = shown.next();
    assert_eq!(settings["instructions"], "Answer in one line.");
    assert_eq!(settings["fallbackModel"], "sonnet,haiku");
}

/// They are those of the chat they were opened for: an alert leads to another while they are open.
#[gpui_kit::test]
fn chat_instructions_close_as_the_window_goes_to_another_chat(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    click("instructions", shown.cx);
    shown.cx.simulate_input("Answer in one line.");
    settle(shown.cx);
    shown.go(Place::Chat(id(204).into()));
    assert!(shown.place("chat-instructions").is_none());
    assert_ne!(shown.next().0["instructions"], "Answer in one line.");
}

/// A narrow chat folds its actions into a menu, which stays while they are used and whose button
/// closes it as it opened it.
#[gpui_kit::test]
fn a_narrow_chat_folds_its_actions(cx: &mut TestAppContext) {
    use gpui_kit::size;
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    shown.cx.simulate_resize(size(px(520.), px(700.)));
    settle(shown.cx);
    assert!(shown.place("pin").is_none());
    click("actions", shown.cx);
    click("pin", shown.cx);
    let settings = shown.app.settings();
    assert_eq!(settings["pins"][0]["conversationId"], id(201));
    assert!(shown.place("pin").is_some(), "it stays");
    click("actions", shown.cx);
    assert!(shown.place("pin").is_none());
    click("actions", shown.cx);
    click("chat", shown.cx);
    assert!(shown.place("pin").is_none(), "a press beside it closes it");
    // What an action opens gives the keyboard back to the button.
    click("actions", shown.cx);
    click("instructions", shown.cx);
    assert!(shown.place("chat-instructions").is_some());
    keys("escape", shown.cx);
    assert_eq!(focused(shown.cx).as_deref(), Some("actions"));
}

/// What an action of that menu opens in it is chosen from, though it reaches past the menu's edge.
#[gpui_kit::test]
fn a_folded_action_opens_its_own_list(cx: &mut TestAppContext) {
    use gpui_kit::size;
    let mut shown = open(pictured(), Place::Chat(id(211).into()), cx);
    shown.cx.simulate_resize(size(px(520.), px(700.)));
    settle(shown.cx);
    click("actions", shown.cx);
    click("sub-chats", shown.cx);
    assert!(shown.place("sub-chats/popover").is_some());
    // Its field finds one by its name.
    shown.cx.simulate_input("parser");
    settle(shown.cx);
    let option = |number: u32| format!("sub-chats/options/chat:{}", id(number));
    assert!(shown.place(&option(212)).is_none());
    click(&option(213), shown.cx);
    let place = shown
        .model()
        .nav
        .read_with(shown.cx, |nav, _| nav.chat().cloned());
    assert_eq!(place.as_deref(), Some(id(213).as_str()));
    // A press beside it closes the list first, and the next one the menu.
    shown.go(Place::Chat(id(211).into()));
    click("actions", shown.cx);
    click("sub-chats", shown.cx);
    click("chat", shown.cx);
    assert!(shown.place("sub-chats/popover").is_none());
    assert!(shown.place("sub-chats").is_some());
    click("chat", shown.cx);
    assert!(shown.place("sub-chats").is_none());
    // One that was open as the actions folded, or as their menu closed, holds that menu open no more.
    for (from, to) in [(1300., 520.), (520., 520.)] {
        shown.cx.simulate_resize(size(px(from), px(700.)));
        settle(shown.cx);
        if from == to {
            click("actions", shown.cx);
        }
        click("sub-chats", shown.cx);
        assert!(shown.place("sub-chats/popover").is_some());
        shown.cx.simulate_resize(size(px(to), px(700.)));
        settle(shown.cx);
        click("actions", shown.cx);
        if from == to {
            click("actions", shown.cx);
        }
        assert!(shown.place("sub-chats/popover").is_none());
        click("chat", shown.cx);
        assert!(shown.place("sub-chats").is_none());
    }
}

/// Beside a workflow's graph the chat is a card, which its toolbar closes, and which has no side
/// panel of its own.
#[gpui_kit::test]
fn a_chat_beside_a_workflows_graph_closes_from_its_toolbar(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    let lie_in = |card: Option<Card>, shown: &mut Shown<'_>| {
        shown
            .page
            .update(shown.cx, |page, cx| page.lie_in(card, cx));
        settle(shown.cx);
    };
    assert!(shown.place("close-chat").is_none());
    let closed: Rc<Cell<bool>> = Rc::default();
    let closes = closed.clone();
    let card = Card {
        close: Some(Rc::new(move |_, _| closes.set(true))),
        home: None,
    };
    lie_in(Some(card), &mut shown);
    click("close-chat", shown.cx);
    assert!(closed.get());
    // The chat of a workflow that has yet to be made stays.
    let card = Card {
        close: None,
        home: None,
    };
    lie_in(Some(card), &mut shown);
    assert!(shown.place("close-chat").is_none() && shown.place("toolbar").is_some());
    lie_in(None, &mut shown);
    assert!(shown.place("chat").is_some());
}
