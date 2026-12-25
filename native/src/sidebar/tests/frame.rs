//! The sidebar around its lists: the modes, its buttons, its keys and its width.
use super::*;
use crate::testing::{click, focused, keys};

#[gpui_kit::test]
fn the_modes_switch_between_chats_and_workflows(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    let saved = flow("report", "Nightly report", json!({}));
    keeps(vec![saved], &staged, cx);
    click("mode-workflow", cx);
    assert_eq!(lines(cx), ["workflow:report"]);
    assert_eq!(read("mode-workflow", cx).unwrap()["selected"], true);
    assert!(!has("scopes", cx));
    assert_eq!(label("new-workflow", cx), "New workflow");
    // It goes back to the chat that was shown, and the keyboard goes with the tabs.
    tab_to("mode-workflow", cx);
    keys("left", cx);
    assert_eq!(shown(cx).as_deref(), Some("first"));
    assert_eq!(focused(cx).as_deref(), Some("mode-agent"));
    assert_eq!(rows(cx).len(), 3);
    keys("right", cx);
    assert_eq!(focused(cx).as_deref(), Some("mode-workflow"));
    click("workflow:report", cx);
    // It shows beside the chat that becomes its assistant with a first message.
    let becomes = cx.update(|_, cx| cx.model().next.read(cx).scratch().cloned());
    let flow = becomes.and_then(|scratch| scratch.flow);
    assert_eq!(flow.and_then(|flow| flow.id).as_deref(), Some("report"));
    assert_eq!(shown(cx), None);
}

#[gpui_kit::test]
fn a_new_chat_begins_from_its_button_and_its_key(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let key = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    };
    click("new-conversation", cx);
    assert_eq!(shown(cx), None);
    click("chat:second", cx);
    keys(key, cx);
    assert_eq!(shown(cx), None);
    // A dialog over the window is answered first.
    click("chat:second", cx);
    ask_menu("chat:second", cx);
    click("chat-menu/delete", cx);
    keys(key, cx);
    assert_eq!(shown(cx).as_deref(), Some("second"));
    assert!(has("delete-chat", cx));
}

#[gpui_kit::test]
fn a_key_on_a_row_opens_it_and_scrolls_nothing(cx: &mut TestAppContext) {
    let chats: Vec<Value> = (0..60)
        .map(|at| {
            let used = format!("{:02}:{:02}", 13 - at / 60, 59 - at % 60);
            chat(&format!("c{at}"), &format!("Chat {at}"), &used, json!({}))
        })
        .collect();
    let (_, cx) = open(workspace(chats, json!({})), "c0", cx);
    click("tab-active", cx);
    tab_to("chat:c1", cx);
    let before = place("chat:c1", cx).unwrap();
    keys("space", cx);
    assert_eq!(shown(cx).as_deref(), Some("c1"));
    assert_eq!(place("chat:c1", cx).unwrap(), before);
    // The list itself scrolls by the keys, as a page does.
    keys("pagedown", cx);
    assert_ne!(place("chat:c1", cx), Some(before));
}

#[gpui_kit::test]
fn the_sidebar_is_as_wide_as_it_was_left(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    let width = |cx: &mut VisualTestContext| place("sidebar", cx).unwrap().size.width.as_f32();
    let usual = width(cx);
    click("sidebar-resizer", cx);
    keys("right", cx);
    assert_eq!(width(cx), usual + 10.);
    keys("shift-right", cx);
    assert_eq!(width(cx), usual + 60.);
    keys("home", cx);
    let least = width(cx);
    assert!(least < usual);
    keys("left", cx);
    assert_eq!(width(cx), least, "it gets no narrower");
    keys("enter", cx);
    assert_eq!(width(cx), usual);
    // By the pointer, and Escape puts it back.
    let edge = place("sidebar-resizer", cx).unwrap().center();
    drag(
        "sidebar-resizer",
        gpui_kit::point(edge.x + px(40.), edge.y),
        cx,
    );
    assert_eq!(width(cx), usual + 40.);
    keys("escape", cx);
    assert_eq!(width(cx), usual);
    let_go(edge, cx);
    drag(
        "sidebar-resizer",
        gpui_kit::point(edge.x + px(40.), edge.y),
        cx,
    );
    let_go(gpui_kit::point(edge.x + px(40.), edge.y), cx);
    assert_eq!(width(cx), usual + 40.);
    let kept = staged.asked("change_device_settings");
    assert!(!kept.is_empty(), "this device keeps it");
}

#[gpui_kit::test]
fn the_buttons_at_its_foot_open_pages_and_go_back(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let place =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    for (button, page) in [("costs", Place::Usage), ("connections", Place::Connections)] {
        click(button, cx);
        assert_eq!(place(cx), page);
        click(button, cx);
        assert_eq!(place(cx), Place::Chat("first".into()));
    }
    click("costs", cx);
    click("brand", cx);
    assert_eq!(
        place(cx),
        Place::Chat("first".into()),
        "the wordmark goes back too"
    );
}

#[gpui_kit::test]
fn a_server_has_no_button_that_turns_it_off(cx: &mut TestAppContext) {
    let mut workspace = workspace(vec![chat("one", "One", "14:00", json!({}))], json!({}));
    workspace["installation"]["server"] = true.into();
    let (_, cx) = open(workspace, "one", cx);
    assert!(has("settings", cx));
    assert!(!has("shut-down", cx));
}
