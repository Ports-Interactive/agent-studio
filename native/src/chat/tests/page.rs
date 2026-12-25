//! The page of a chat: its head, with its name, its project and the pieces its user put there, and how it
//! stands beside a workflow.
use super::*;
use crate::look;
#[gpui_kit::test]
fn a_chat_is_renamed_in_its_head(cx: &mut TestAppContext) {
    let mut chat = long("one", 1);
    chat["titleStatus"] = "pending".into();
    let used = chat["updatedAt"].clone();
    let mut shown = open(
        json!({ "conversations": [chat] }),
        Place::Chat("one".into()),
        cx,
    );
    click("name", shown.cx);
    assert!(shown.place("naming").is_some());
    choose_all(shown.cx);
    shown.cx.simulate_input("The tide");
    keys("enter", shown.cx);
    assert!(shown.place("naming").is_none());
    let named = shown.app.chat("one").unwrap();
    assert_eq!(named["title"], "The tide");
    // No agent names it any more, and it keeps its place among the others.
    assert_eq!(named["titleStatus"], "generated");
    assert_eq!(named["updatedAt"], used);
    // Escape leaves it as it was, and so does an empty name.
    click("name", shown.cx);
    choose_all(shown.cx);
    shown.cx.simulate_input("Another");
    keys("escape", shown.cx);
    click("name", shown.cx);
    choose_all(shown.cx);
    keys("backspace enter", shown.cx);
    assert_eq!(shown.app.chat("one").unwrap()["title"], "The tide");
}

#[gpui_kit::test]
fn the_head_has_the_pieces_its_user_put_there(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    assert!(shown.place("archive").is_some() && shown.place("more").is_some());
    assert!(shown.place("find").is_none());
    shown
        .cx
        .update(|_, cx| look::set("head", json!(["find", "more"]), cx));
    settle(shown.cx);
    assert!(shown.place("archive").is_none());
    click("find", shown.cx);
    settle(shown.cx);
    assert!(shown.place("find-close").is_some(), "the finder opened");
}

/// What was pressed with the right button is what one may customize; the button of the menu is no such part.
#[gpui_kit::test]
fn the_menu_of_the_head_customizes_what_was_pressed(cx: &mut TestAppContext) {
    let mut shown = open(
        json!({ "conversations": [long("one", 1)] }),
        Place::Chat("one".into()),
        cx,
    );
    let customizes = |shown: &mut Shown<'_>| {
        let all = reads(shown.cx);
        assert!(
            all.iter().any(|line| line.starts_with("MenuItem Rename")),
            "{all:#?}"
        );
        all.iter().any(|line| line == "MenuItem Customize this")
    };
    click("more", shown.cx);
    settle(shown.cx);
    assert!(!customizes(&mut shown));
    keys("escape", shown.cx);
    let head = shown.place("chat/head").unwrap().center();
    let right = gpui_kit::MouseButton::Right;
    shown
        .cx
        .simulate_mouse_down(head, right, Default::default());
    shown.cx.simulate_mouse_up(head, right, Default::default());
    settle(shown.cx);
    assert!(customizes(&mut shown));
}

#[gpui_kit::test]
fn a_limited_chat_says_when_it_goes_on_and_can_be_kept_from_it(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(204).into()), cx);
    let reply = shown.app.chat(&id(204)).unwrap()["messages"][1]["id"].clone();
    let reply = reply.as_str().unwrap().to_owned();
    assert!(shown.place(&format!("{reply}/limit")).is_some());
    let cancel = format!("{reply}/limit/cancel");
    click(&cancel, shown.cx);
    let plan = shown.app.chat(&id(204)).unwrap()["messages"][1]["autoContinue"].clone();
    assert_eq!(plan["off"], true);
    assert!(shown.place(&cancel).is_none(), "it no longer goes on");
}

/// Beside a workflow's graph the chat is a part of its page, which has the head and the side panel.
#[gpui_kit::test]
fn a_chat_beside_a_workflows_graph_has_no_head_of_its_own(cx: &mut TestAppContext) {
    let mut shown = open(pictured(), Place::Chat(id(201).into()), cx);
    let lies_beside = |beside: bool, shown: &mut Shown<'_>| {
        shown
            .page
            .update(shown.cx, |page, cx| page.lies_beside(beside, cx));
        settle(shown.cx);
    };
    assert!(shown.place("chat/head").is_some());
    lies_beside(true, &mut shown);
    assert!(shown.place("chat/head").is_none());
    assert!(shown.place("message-box").is_some());
    lies_beside(false, &mut shown);
    assert!(shown.place("chat/head").is_some());
}

/// What a reply is sending has a card, with a line below it that says so, until the files are there.
#[gpui_kit::test]
fn what_is_sent_has_a_card_until_it_is_there(cx: &mut TestAppContext) {
    let sends = |status: &str| {
        let input = json!({ "files": ["/shots/one.png", "/shots/two.png"] }).to_string();
        json!([{ "type": "activity", "text": "", "tool": {
            "id": "claude:sent", "revision": 1, "category": "tool", "status": status,
            "name": "mcp__agent_studio__send_files", "input": input,
            "facts": [], "sources": [], "agents": [],
        } }])
    };
    let mut chat = long("sends", 1);
    chat["messages"][1]["blocks"] = sends("running");
    chat["messages"][1]["status"] = "running".into();
    let workspace = json!({ "version": 3, "conversations": [chat] });
    let shown = open(workspace, Place::Chat("sends".into()), cx);
    let told = reads(shown.cx);
    for line in ["Status 2 pictures, Sending", "Status Sending 2 pictures"] {
        assert!(told.iter().any(|told| told == line), "{line}: {told:#?}");
    }
    let done = sends("complete");
    shown.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let chat = workspace.update(cx, |workspace, cx| workspace.hold("sends", cx).unwrap());
        chat.update(cx, |chat, cx| {
            chat.messages[1].blocks = serde_json::from_value(done).unwrap();
            chat.messages[1].changes += 1;
            cx.notify();
        });
    });
    settle(shown.cx);
    let told = reads(shown.cx);
    let sends = told.iter().any(|told| told.contains("Sending"));
    assert!(!sends, "{told:#?}");
}
