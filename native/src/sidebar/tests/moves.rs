//! Moving chats and folders, with the pointer and with the keyboard.
use super::*;
use crate::{
    sidebar::list,
    testing::{click, focused, keys},
};
use gpui_kit::{Keystroke, MouseMoveEvent, PlatformInput, point};

/// Just above or beneath the middle of the line `name`.
fn past(name: &str, above: bool, cx: &mut VisualTestContext) -> Point<Pixels> {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let y = if above {
        at.top() + px(2.)
    } else {
        at.bottom() - px(2.)
    };
    point(at.center().x, y)
}

fn move_to(name: &str, to: &str, above: bool, cx: &mut VisualTestContext) {
    let at = past(to, above, cx);
    drag(name, at, cx);
    let_go(at, cx);
}

/// The ids the workspace keeps places of, by the list they are in.
fn places(staged: &Staged, space: &str) -> Vec<String> {
    let settings = staged.settings();
    let ranks = settings["sidebarOrder"][space].as_array().cloned();
    let ids = ranks.unwrap_or_default();
    ids.iter()
        .map(|one| one["id"].as_str().unwrap().to_owned())
        .collect()
}

/// The folder of the lists whose path ends so.
fn folder(path: &str, cx: &mut VisualTestContext) -> String {
    let folders = of_kind("folder:", cx);
    let found = folders.into_iter().find(|folder| folder.ends_with(path));
    format!(
        "folder:{}",
        found.unwrap_or_else(|| panic!("there is no folder {path}"))
    )
}

#[gpui_kit::test]
fn a_chat_is_dragged_to_its_place_and_keeps_it(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    move_to("chat:third", "chat:first", true, cx);
    assert_eq!(rows(cx), ["third", "first", "second"]);
    assert_eq!(shown(cx).as_deref(), Some("first"), "a drag opens nothing");
    let mut kept = places(&staged, "chats");
    kept.sort();
    assert_eq!(kept, ["first", "second", "third"]);
    move_to("chat:third", "chat:second", false, cx);
    assert_eq!(rows(cx), ["first", "second", "third"]);
    // A press that does not move still opens the chat.
    click("chat:third", cx);
    assert_eq!(shown(cx).as_deref(), Some("third"));
}

/// A chat is read as its row is pressed, and let go of where the press opens nothing.
#[gpui_kit::test]
fn a_press_that_opens_nothing_keeps_no_chat(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let expected = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.model().workspace.read(cx).expected(cx).cloned())
    };
    move_to("chat:third", "chat:first", true, cx);
    assert_eq!(expected(cx), None, "its row was moved");
    let at = place("chat:second", cx).unwrap().center();
    let button = MouseButton::Left;
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, button, Modifiers::control());
    cx.run_until_parked();
    assert_eq!(expected(cx).as_deref(), Some("second"));
    let beside = at + point(px(500.), px(0.));
    cx.simulate_mouse_move(beside, button, Modifiers::control());
    let_go(beside, cx);
    assert_eq!(expected(cx), None, "it was let go beside it");
    click("chat:second", cx);
    assert_eq!(shown(cx).as_deref(), Some("second"));
    assert_eq!(expected(cx), None);
}

#[gpui_kit::test]
fn what_is_dragged_shows_where_it_would_land(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let first = place("chat:first", cx).unwrap();
    let at = past("chat:first", true, cx);
    drag("chat:third", at, cx);
    // The others make room, and nothing is ordered yet.
    let moved = place("chat:first", cx).unwrap();
    assert!(
        (moved.top() - first.top() - px(31.)).abs() < px(1.),
        "{moved:?}"
    );
    assert!(kept(cx, |lists| lists.scope().id() == "active"));
    keys("escape", cx);
    let_go(at, cx);
    assert_eq!(
        rows(cx),
        ["first", "second", "third"],
        "Escape puts it back"
    );
    assert_eq!(
        shown(cx).as_deref(),
        Some("first"),
        "and its release opens nothing"
    );
}

#[gpui_kit::test]
fn folders_move_with_their_chats(cx: &mut TestAppContext) {
    let tools = json!({ "location": at_folder(TOOLS) });
    let chats = vec![
        chat("studio", "Studio chat", "14:00", json!({})),
        chat("tools", "Tools chat", "13:00", tools),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "tools", cx);
    let (studio, tools) = (folder(STUDIO, cx), folder(TOOLS, cx));
    move_to(&studio, &tools, true, cx);
    assert_eq!(rows(cx), ["studio", "tools"]);
    assert_eq!(
        read(&studio, cx).unwrap()["expanded"],
        true,
        "a drag folds nothing"
    );
    assert_eq!(places(&staged, "folders").len(), 2);
    // The keyboard moves it back.
    click("list/chats", cx);
    tab_to(&studio, cx);
    keys("alt-down", cx);
    assert_eq!(rows(cx), ["tools", "studio"]);
    assert_eq!(focused(cx).as_deref(), Some(studio.as_str()));
}

#[gpui_kit::test]
fn the_snoozed_chats_of_a_folder_go_where_it_does(cx: &mut TestAppContext) {
    let (_, cx) = super::chats::of_projects(cx);
    let studio = folder(STUDIO, cx);
    click("list/chats", cx);
    tab_to(&studio, cx);
    keys("alt-down", cx);
    assert_eq!(rows(cx), ["tools3", "studio3"]);
    let by_project = ["tools2", "tools1", "studio2", "studio1", "own2", "own1"];
    assert_eq!(of_kind("card:", cx), by_project);
    assert_eq!(focused(cx).as_deref(), Some(studio.as_str()));
    click("list/history", cx);
    assert_eq!(rows(cx)[..6], by_project);
}

#[gpui_kit::test]
fn the_keyboard_moves_a_chat_which_keeps_it(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    click("list/chats", cx);
    tab_to("chat:first", cx);
    keys("alt-down", cx);
    assert_eq!(rows(cx), ["second", "first", "third"]);
    assert_eq!(focused(cx).as_deref(), Some("chat:first"));
    keys("alt-down", cx);
    assert_eq!(rows(cx), ["second", "third", "first"]);
    // It stays at the end of its list.
    keys("alt-down", cx);
    assert_eq!(rows(cx), ["second", "third", "first"]);
    keys("alt-up", cx);
    assert_eq!(rows(cx), ["second", "first", "third"]);
    let read = read("chat:first", cx).unwrap();
    assert_eq!(read["keyboard_shortcut"], "Alt+ArrowUp Alt+ArrowDown");
}

/// Lines are known by their places in what the lists hold, which may have others there by the next frame.
#[gpui_kit::test]
fn nothing_moves_before_the_list_shows_what_changed(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    click("list/chats", cx);
    tab_to("chat:first", cx);
    let key = || Keystroke::parse("alt-down").unwrap();
    cx.update(|window, cx| {
        list::outdate(cx);
        window.dispatch_keystroke(key(), cx);
    });
    settle(cx);
    assert_eq!(rows(cx), ["first", "second", "third"]);
    // Nor by a pointer that has it already.
    let held = Modifiers::default();
    let at = place("chat:first", cx).unwrap().center();
    cx.simulate_mouse_move(at, None, held);
    cx.simulate_mouse_down(at, MouseButton::Left, held);
    let before = place("chat:second", cx);
    cx.update(|window, cx| {
        list::outdate(cx);
        let event = MouseMoveEvent {
            position: at + point(px(0.), px(60.)),
            pressed_button: Some(MouseButton::Left),
            modifiers: held,
        };
        window.dispatch_event(PlatformInput::MouseMove(event), cx);
    });
    settle(cx);
    assert_eq!(place("chat:second", cx), before);
    cx.simulate_mouse_up(at, MouseButton::Left, held);
    settle(cx);
    assert_eq!(rows(cx), ["first", "second", "third"]);
}

#[gpui_kit::test]
fn nothing_moves_while_a_search_hides_part_of_history(cx: &mut TestAppContext) {
    let away = || json!({ "archived": true });
    let chats = vec![
        chat("first", "First chat", "14:00", away()),
        chat("second", "Second chat", "13:00", away()),
        chat("third", "Third", "12:00", away()),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "", cx);
    seek("chat", cx);
    tab_to("chat:first", cx);
    keys("alt-down", cx);
    move_to("chat:second", "chat:first", true, cx);
    assert_eq!(rows(cx), ["first", "second"]);
    assert!(places(&staged, "chats").is_empty());
}

#[gpui_kit::test]
fn pinned_chats_keep_an_order_of_their_own(cx: &mut TestAppContext) {
    let pin = |id: &str, at: &str| json!({ "conversationId": id, "at": at });
    let chats = vec![
        chat("first", "First chat", "14:00", json!({})),
        chat("second", "Second chat", "13:00", json!({})),
        chat("third", "Third chat", "12:00", json!({})),
    ];
    let more = json!({ "pins": [
        pin("third", "2026-12-22T14:30:00.000Z"), pin("second", "2026-12-22T14:20:00.000Z"),
    ] });
    let (staged, cx) = open(workspace(chats, more), "first", cx);
    assert_eq!(rows(cx), ["third", "second", "first"]);
    move_to("chat:third", "chat:second", false, cx);
    assert_eq!(rows(cx), ["second", "third", "first"]);
    assert_eq!(places(&staged, "pinned").len(), 2);
    // Unpinned and pinned anew, it leads once more.
    let pin = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| super::super::pin(&"third".into(), cx));
        settle(cx);
    };
    pin(cx);
    pin(cx);
    assert_eq!(rows(cx), ["third", "second", "first"]);
}

#[gpui_kit::test]
fn the_folders_of_every_computer_are_one_list(cx: &mut TestAppContext) {
    let mut workspace = workspace(
        vec![
            chat(
                "there",
                "On the laptop",
                "12:00",
                json!({
                    "location": { "computerId": "lap", "environmentId": "mac", "path": "/src" },
                }),
            ),
            chat("here", "On the desktop", "13:00", json!({})),
        ],
        json!({}),
    );
    let fleet = &mut workspace["fleet"];
    let computers = fleet["computers"].as_array_mut().unwrap();
    computers.push(json!({ "id": "lap", "name": "Laptop" }));
    let environments = fleet["environments"].as_array_mut().unwrap();
    environments.push(json!({ "id": "mac", "computerId": "lap", "name": "macOS",
        "platform": "macos" }));
    let (staged, cx) = open(workspace, "here", cx);
    assert_eq!(rows(cx), ["there", "here"]);
    let (src, studio) = (folder("/src", cx), folder(STUDIO, cx));
    // One says which computer it is on, where that is not this one, and whether it is there.
    assert_eq!(label(&src, cx), "src Laptop, offline");
    assert_eq!(label(&studio, cx), "studio");
    move_to(&studio, &src, true, cx);
    assert_eq!(rows(cx), ["here", "there"]);
    assert_eq!(places(&staged, "folders").len(), 2);
}
