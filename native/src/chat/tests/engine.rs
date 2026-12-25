//! Who answers the next message, as the menu by the box has it.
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
