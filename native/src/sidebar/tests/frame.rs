//! The sidebar around its lists: their row, its buttons, its keys and its width.
use super::*;
use crate::testing::{click, focused, keys};

/// A key with Ctrl, or with Command on macOS.
fn ctrl(key: &str) -> String {
    format!(
        "{}-{key}",
        if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        }
    )
}

#[gpui_kit::test]
fn the_row_of_lists_leaves_the_window_where_it_is(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    let saved = flow("report", "Nightly report", json!({}));
    keeps(vec![saved], &staged, cx);
    click("list/flows", cx);
    assert_eq!(lines(cx), ["workflow:report", "new-workflow"]);
    assert_eq!(read("list/flows", cx).unwrap()["selected"], true);
    assert_eq!(label("workflow:report", cx), "Nightly report, never ran");
    assert_eq!(label("new-workflow", cx), "New workflow");
    assert_eq!(shown(cx).as_deref(), Some("first"));
    keys("right", cx);
    assert_eq!(focused(cx).as_deref(), Some("list/chats"));
    assert_eq!(rows(cx).len(), 3);
    keys("left", cx);
    assert_eq!(focused(cx).as_deref(), Some("list/flows"));
    click("workflow:report", cx);
    assert_eq!(shown(cx), None);
    assert_eq!(lines(cx), ["workflow:report", "new-workflow"]);
    // Going to a chat from elsewhere shows its list again.
    cx.update(|_, cx| go(Place::Chat("second".into()), cx));
    settle(cx);
    assert_eq!(read("list/chats", cx).unwrap()["selected"], true);
}

#[gpui_kit::test]
fn the_lists_stand_as_their_reader_has_them(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let order = |cx: &mut VisualTestContext| {
        let lists = ["chats", "history", "screens", "flows"].into_iter();
        let mut lists: Vec<_> = lists
            .filter_map(|list| Some((place(&format!("list/{list}"), cx)?.left(), list)))
            .collect();
        lists.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        lists.into_iter().map(|(_, list)| list).collect::<Vec<_>>()
    };
    assert_eq!(order(cx), ["chats", "history", "screens", "flows"]);
    cx.update(|_, cx| look::set("lists", json!(["flows", "chats"]), cx));
    settle(cx);
    assert_eq!(order(cx), ["flows", "chats"]);
}

#[gpui_kit::test]
fn a_new_chat_begins_from_its_button_and_its_key(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    click("new-chat", cx);
    assert_eq!(place_of(cx), Place::NewChat);
    click("chat:second", cx);
    keys(&ctrl("n"), cx);
    assert_eq!(place_of(cx), Place::NewChat);
    // A dialog over the window is answered first.
    click("chat:second", cx);
    ask_menu("chat:second", cx);
    click("menu/Delete", cx);
    keys(&ctrl("n"), cx);
    assert_eq!(shown(cx).as_deref(), Some("second"));
    assert!(has("delete-chat", cx));
}

#[gpui_kit::test]
fn each_key_can_be_another_one(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    cx.update(|_, cx| look::set("keys.new", "Ctrl J", cx));
    settle(cx);
    keys(&ctrl("n"), cx);
    assert_eq!(
        shown(cx).as_deref(),
        Some("first"),
        "that key does nothing any more"
    );
    keys(&ctrl("j"), cx);
    assert_eq!(place_of(cx), Place::NewChat);
    // The one that leads to Now, and back to the chat before by another.
    keys(&ctrl("0"), cx);
    assert_eq!(place_of(cx), Place::Now);
    click("chat:first", cx);
    keys("alt-down", cx);
    assert_eq!(shown(cx).as_deref(), Some("second"));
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
    click("list/chats", cx);
    tab_to("chat:c1", cx);
    let before = place("chat:c1", cx).unwrap();
    keys("space", cx);
    assert_eq!(shown(cx).as_deref(), Some("c1"));
    assert_eq!(place("chat:c1", cx).unwrap(), before);
    // The list itself scrolls by the keys, as a page does.
    click("list/chats", cx);
    tab_to("chat:c1", cx);
    keys("pagedown", cx);
    assert_ne!(place("chat:c1", cx), Some(before));
}

#[gpui_kit::test]
fn the_sidebar_is_as_wide_as_it_was_left(cx: &mut TestAppContext) {
    let (staged, cx) = three(cx);
    let width = |cx: &mut VisualTestContext| place("sidebar", cx).unwrap().size.width.as_f32();
    let usual = width(cx);
    tab_to("grip/sidebar", cx);
    keys("right", cx);
    assert_eq!(width(cx), usual + 10.);
    keys("shift-right", cx);
    assert_eq!(width(cx), usual + 60.);
    keys("enter", cx);
    assert_eq!(width(cx), usual);
    // By the pointer, all of a drag one step of Undo.
    let pull = |by: f32, cx: &mut VisualTestContext| {
        let edge = place("grip/sidebar", cx).unwrap().center();
        let to = gpui_kit::point(edge.x + px(by), edge.y);
        drag("grip/sidebar", to, cx);
        let_go(to, cx);
    };
    pull(40., cx);
    assert_eq!(width(cx), usual + 40.);
    cx.update(|_, cx| look::undo(cx));
    settle(cx);
    assert_eq!(width(cx), usual);
    // Pulled far in, it shows the prints alone, and comes back as it is pulled out.
    pull(-160., cx);
    assert_eq!(width(cx), crate::frame::RAIL);
    assert_eq!(rows(cx), ["first", "second", "third"]);
    assert!(!has("list/chats", cx));
    pull(200., cx);
    assert!(width(cx) > 200. && has("list/chats", cx));
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    settle(cx);
    let kept = staged.asked("change_device_settings");
    assert!(!kept.is_empty(), "this device keeps it");
}

#[gpui_kit::test]
fn the_buttons_at_its_foot_open_pages_and_go_back(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    has_all(cx);
    let first = Place::Chat("first".into());
    click("foot/usage", cx);
    assert_eq!(place_of(cx), Place::Usage);
    assert_eq!(read("foot/usage", cx).unwrap()["toggled"], "True");
    click("foot/usage", cx);
    assert_eq!(place_of(cx), first);
    // The mark and the line under it lead to Now.
    for button in ["brand", "now"] {
        click(button, cx);
        assert_eq!(place_of(cx), Place::Now, "{button}");
        click("chat:first", cx);
        assert_eq!(place_of(cx), first);
    }
}

/// The computer's meters open what is known of it, and the button of Usage the limits, whichever of its pages showed last.
#[gpui_kit::test]
fn usage_opens_on_the_limits_and_the_meters_on_the_computer(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let first = Place::Chat("first".into());
    let shows = |cx: &mut VisualTestContext| {
        let page = cx.update(|_, cx| cx.model().nav.read(cx).page(&Place::Usage));
        (place_of(cx), page.to_string())
    };
    let usage = |page: &str| (Place::Usage, page.to_owned());
    for last in ["computer", "costs", "time", "context", "limits"] {
        // From a chat, where that page of Usage was the last.
        cx.update(|_, cx| crate::frame::go_usage(last, cx));
        settle(cx);
        click("chat:first", cx);
        click("foot/usage", cx);
        assert_eq!(shows(cx), usage("limits"), "after {last}");
        // From that page itself.
        cx.update(|_, cx| crate::frame::go_usage(last, cx));
        settle(cx);
        if last != "limits" {
            click("foot/usage", cx);
            assert_eq!(shows(cx), usage("limits"), "on {last}");
        }
        click("resources-meters", cx);
        assert_eq!(shows(cx), usage("computer"));
        // Once more on the limits it leads back to the chat.
        click("foot/usage", cx);
        assert_eq!(shows(cx), usage("limits"));
        click("foot/usage", cx);
        assert_eq!(place_of(cx), first);
    }
}

/// Whether `words` stand in the window as it is drawn.
fn stands(words: &str, cx: &mut VisualTestContext) -> bool {
    let words = format!("{words:?}");
    let drawn = testing::drawn(cx);
    drawn.iter().any(|line| line.starts_with(&words))
}

#[gpui_kit::test]
fn the_computers_meters_stand_among_the_buttons_or_above_them(cx: &mut TestAppContext) {
    let reading = json!({
        "at": 1, "cores": 32, "cpu": { "total": 23.4, "studio": 9.1 },
        "memory": { "total": 64e9, "used": 26e9, "studio": 4e9 },
        "gpu": { "total": 12, "studio": 3 },
    });
    let mut of_three = of_three();
    of_three["answers"]["resource_usage"] = json!({ "$waits": true });
    let (staged, cx) = open(of_three, "first", cx);
    let set = |path: &str, to: Value, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::set(path, to, cx));
        settle(cx);
    };
    let lie = |how: &str, cx: &mut VisualTestContext| {
        set("meters", how.into(), cx);
        ["resources-meters", "foot/usage", "settings"].map(|name| place(name, cx).unwrap())
    };
    // Their room is there before the first of them was read, and nothing moves as they are.
    let unread = ["compact", "row", "bars"].map(|how| lie(how, cx));
    assert!(stands("CPU", cx) && !stands("23%", cx));
    // An app whose window nobody saw as it asked answers nothing.
    for answer in [Value::Null, reading] {
        staged.release("resource_usage", Ok(answer));
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        settle(cx);
        assert_eq!(["compact", "row", "bars"].map(|how| lie(how, cx)), unread);
    }
    for words in ["CPU", "23%", "RAM", "41%", "GPU", "12%"] {
        assert!(stands(words, cx), "{words}");
    }
    let side = place("sidebar", cx).unwrap();
    let [small, row, full] = unread;
    for [meters, usage, settings] in [small, row] {
        assert_eq!(
            (meters.top(), meters.bottom()),
            (usage.top(), usage.bottom())
        );
        assert_eq!(settings.top(), usage.top());
    }
    // Those in a row take all the room the buttons leave, and those above them have the whole width.
    assert!(row[0].right() > side.right() - px(80.) && row[0].size.width > small[0].size.width);
    assert!(full[0].bottom() <= full[1].top());
    assert!(full[0].size.width > side.size.width - px(20.));
    // As narrow as the sidebar can be, with what waits and with many buttons, they keep to their rows.
    let slot = json!({ "conversationId": "second", "label": "Build", "since": 0, "why": "slots" });
    tell("studio-pc", json!({ "slots": [slot] }), cx);
    set("side.width", 196.into(), cx);
    assert!(stands("1 waits", cx));
    let [meters, ..] = lie("bars", cx);
    assert!(meters.size.height < full[0].size.height * 2., "{meters:?}");
    set(
        "foot",
        json!(["meters", "gauge", "usage", "gap", "settings"]),
        cx,
    );
    let [meters, usage, settings] = lie("row", cx);
    assert_eq!((meters.top(), settings.top()), (usage.top(), usage.top()));
    assert!(settings.right() <= place("sidebar", cx).unwrap().right());
    // Where the buttons leave it no room, what waits gives way, and lies over none of them.
    let many = ["meters", "usage", "accounts", "time", "gap", "customize"];
    set("foot", json!([&many[..], &["settings"]].concat()), cx);
    for wide in [220, 236, 300] {
        set("side.width", wide.into(), cx);
        let [meters, usage, _] = lie("compact", cx);
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let mut own = texts.filter(|(_, at)| meters.contains(&at.center()));
        let over = own.find(|(_, at)| at.right() > usage.left());
        assert!(over.is_none(), "{over:?} over {usage:?} at {wide}");
    }
    assert!(stands("1 waits", cx));
    // They lead to all that is known of the computer.
    click("resources-meters", cx);
    assert_eq!(place_of(cx), Place::Usage);
    assert_eq!(
        cx.update(|_, cx| cx.model().nav.read(cx).page(&Place::Usage)),
        "computer"
    );
}

#[gpui_kit::test]
fn a_computer_that_cannot_be_read_has_no_meters(cx: &mut TestAppContext) {
    let mut of_three = of_three();
    of_three["installation"]["platform"] = "macos".into();
    of_three["answers"]["resource_usage"] = Value::Null;
    let (_, cx) = open(of_three, "first", cx);
    for how in ["bars", "row", "compact"] {
        cx.update(|_, cx| look::set("meters", how, cx));
        settle(cx);
        assert!(!has("resources-meters", cx), "{how}");
        assert!(has("foot/usage", cx));
    }
}

#[gpui_kit::test]
fn the_line_of_now_counts_what_each_chat_does(cx: &mut TestAppContext) {
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [] }] });
    let chats = vec![
        running("asks", "Choose a cache", "14:40", question),
        running("works", "Land the fix", "14:30", json!({})),
        running("too", "Rework it", "14:20", json!({})),
        chat("quiet", "Quiet", "13:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "quiet", cx);
    let said = "Now, 1 needs you, 2 working, 0 waiting, 0 finished";
    assert_eq!(label("now", cx), said);
    let told = read("pending-chats", cx).expect("what is told of the count");
    assert_eq!(told["live"], "Polite", "told as it changes");
    // What its reader leaves out of the sidebar is gone from it.
    cx.update(|_, cx| look::set("side.lights", false, cx));
    settle(cx);
    assert!(!has("now", cx));
}

#[gpui_kit::test]
fn a_server_has_no_button_that_turns_it_off(cx: &mut TestAppContext) {
    let mut workspace = workspace(vec![chat("one", "One", "14:00", json!({}))], json!({}));
    workspace["installation"]["server"] = true.into();
    let (_, cx) = open(workspace, "one", cx);
    has_all(cx);
    assert!(has("settings", cx) && has("connections", cx));
    assert!(!has("shut-down", cx));
}
