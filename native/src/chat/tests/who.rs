//! Who answers the next message, as the menu by the box has it, and what a chat has its agent told.
use super::*;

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

/// A chat keeps its agent: only its account changes, for the next message.
#[gpui_kit::test]
fn a_limited_chat_goes_on_with_another_account(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(204).into()), cx);
    let reply = shown.app.chat(&id(204)).unwrap()["messages"][1]["id"].clone();
    click(
        &format!("{}/limit/account", reply.as_str().unwrap()),
        shown.cx,
    );
    assert!(shown.place("engine-menu").is_some() && shown.place("tab/Codex").is_none());
    assert!(
        shown.place("menu/Least used").is_none(),
        "that is for a new chat"
    );
    click("menu/Work", shown.cx);
    keys("escape", shown.cx);
    assert_eq!(shown.next().0["connectionId"], id(123));
}

fn instructions(cx: &mut VisualTestContext) {
    cx.update(crate::chat::show_instructions);
    settle(cx);
}

/// A chat's stand in its side panel, and those of a new one are written in a dialog, which Enter in a line
/// of it saves.
#[gpui_kit::test]
fn chat_instructions_are_kept_with_the_chat(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    instructions(shown.cx);
    shown.cx.simulate_input("Answer in one line.");
    settle(shown.cx);
    click("instructions/json", shown.cx);
    click("instructions/schema", shown.cx);
    shown.cx.simulate_input("{ no");
    settle(shown.cx);
    click("instructions/budget", shown.cx);
    shown.cx.simulate_input("many");
    keys("enter", shown.cx);
    assert!(
        shown.place("chat-instructions").is_some(),
        "neither is any use"
    );
    choose_all(shown.cx);
    shown.cx.simulate_input("32000");
    keys("enter", shown.cx);
    assert!(
        shown.place("chat-instructions").is_some(),
        "the schema is none yet"
    );
    click("instructions/json", shown.cx);
    choose("fallback/0", "Sonnet 5.5", shown.cx);
    choose("fallback/1", "Haiku 5.5", shown.cx);
    click("instructions/budget", shown.cx);
    keys("enter", shown.cx);
    assert!(shown.place("chat-instructions").is_none());
    let (settings, _) = shown.next();
    assert_eq!(settings["instructions"], "Answer in one line.");
    assert_eq!(settings["maxThinkingTokens"], 32000);
    assert_eq!(settings["fallbackModel"], "sonnet,haiku");
    assert_eq!(settings["outputSchema"], Value::Null);
}

/// They are those of the chat they were opened for: an alert leads to another while they are open.
#[gpui_kit::test]
fn chat_instructions_close_as_the_window_goes_to_another_chat(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::NewChat, cx);
    instructions(shown.cx);
    shown.cx.simulate_input("Answer in one line.");
    settle(shown.cx);
    shown.go(Place::Chat(id(204).into()));
    assert!(shown.place("chat-instructions").is_none());
    assert_ne!(shown.next().0["instructions"], "Answer in one line.");
}
