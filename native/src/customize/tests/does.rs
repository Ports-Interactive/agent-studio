//! What the window does by what is chosen under Behavior, and by its keys, as its user goes about it. What
//! belongs to one part of the window alone is tested there: answers that go at once and numbers that choose
//! (questions, composer), new pages that open by themselves (panels), the pace of new steps (work).
use super::*;
use crate::{frame::keys::Does, model::HasModel};

/// A chat whose reply runs, so long that it scrolls.
fn at_work(id: &str) -> Value {
    let mut chat = chat(id, "14:30", json!({}));
    let long = "It goes on for some lines, and then for some more.\n\n".repeat(30);
    chat["messages"][1]["blocks"][0]["text"] = long.into();
    let more = [
        json!({ "id": "asked-again", "role": "user", "status": "complete",
            "createdAt": "2026-12-22T14:50:00.000Z",
            "blocks": [{ "type": "markdown", "text": "And then?" }] }),
        json!({ "id": "now", "role": "assistant", "status": "running", "runId": "at-work",
            "createdAt": "2026-12-22T14:50:01.000Z", "settings": chat["settings"],
            "blocks": [{ "type": "markdown", "text": "So far" }] }),
    ];
    chat["messages"].as_array_mut().unwrap().extend(more);
    chat
}

/// The window on a chat whose reply runs, with two others.
fn working(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let chats = vec![
        chat("first", "10:00", json!({})),
        chat("second", "14:00", json!({})),
        at_work("busy"),
    ];
    let more =
        json!({ "answers": { "live_runs": [{ "runId": "at-work", "conversationId": "busy" }] } });
    let (staged, cx) = open(chats_of(chats, more), Place::Chat("busy".into()), cx);
    staged.answers("steer_run", |_| Ok(Value::Null));
    cx.simulate_resize(size(px(1500.), px(900.)));
    settle(cx);
    (staged, cx)
}

fn go(to: Place, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(to, cx));
    });
    settle(cx);
}

/// Has the keyboard nowhere in the message box.
fn elsewhere(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
}

/// The keyboard is in the message.
fn writes(cx: &mut VisualTestContext) -> bool {
    crate::shell_tests::on(cx).as_deref() == Some("MultilineTextInput Message")
}

fn message(cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| crate::composer::text(cx))
}

fn on(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

#[gpui_kit::test]
fn the_cursor_goes_into_the_message_where_that_was_chosen(cx: &mut TestAppContext) {
    let cx = window(cx);
    for goes in [true, false] {
        // After a search.
        does("do.found", goes, cx);
        go(on("second"), cx);
        elsewhere(cx);
        keys("ctrl-k", cx);
        cx.simulate_input("First");
        settle(cx);
        keys("enter", cx);
        assert_eq!((at(cx), writes(cx)), (on("first"), goes), "after a search");
        // With +.
        does("do.plus", goes, cx);
        elsewhere(cx);
        click("new-chat", cx);
        assert_eq!((at(cx), writes(cx)), (Place::NewChat, goes), "with +");
        // As a chat is opened, from the list or by its tab.
        does("do.opened", goes, cx);
        elsewhere(cx);
        click("chat:second", cx);
        assert_eq!(
            (at(cx), writes(cx)),
            (on("second"), goes),
            "as it is opened"
        );
        // What is written with the keyboard nowhere.
        does("do.anywhere", goes, cx);
        elsewhere(cx);
        keys("h i", cx);
        assert_eq!(
            (message(cx).as_str(), writes(cx)),
            (if goes { "hi" } else { "" }, goes)
        );
        if goes {
            keys("ctrl-a backspace", cx);
        }
    }
}

#[gpui_kit::test]
fn enter_sends_or_begins_a_line(cx: &mut TestAppContext) {
    let (staged, cx) = staged(cx);
    let sent = || staged.asked("send_message").len();
    click("message", cx);
    cx.simulate_input("One");
    keys("enter", cx);
    assert_eq!((sent(), message(cx).as_str()), (1, ""));
    go(on("first"), cx);
    does("do.enter", "line", cx);
    click("message", cx);
    cx.simulate_input("One");
    keys("enter", cx);
    cx.simulate_input("Two");
    settle(cx);
    assert_eq!((sent(), message(cx).as_str()), (1, "One\nTwo"));
    keys("ctrl-enter", cx);
    assert_eq!((sent(), message(cx).as_str()), (2, ""));
}

#[gpui_kit::test]
fn enter_waits_for_the_end_or_steers(cx: &mut TestAppContext) {
    let (staged, cx) = working(cx);
    let went = |staged: &Staged| {
        let queued = staged.settings()["queuedMessages"]
            .as_array()
            .map_or(0, Vec::len);
        (queued, staged.asked("steer_run").len())
    };
    click("message", cx);
    cx.simulate_input("Then this");
    keys("enter", cx);
    assert_eq!(went(&staged), (1, 0));
    does("do.working", "steer", cx);
    cx.simulate_input("And that now");
    keys("enter", cx);
    assert_eq!(went(&staged), (1, 1));
    // With Ctrl it does the other, whichever that is.
    cx.simulate_input("After all");
    keys("ctrl-enter", cx);
    assert_eq!(went(&staged), (2, 1));
}

/// The places that are open as tabs, each with whether it stays as another is gone to.
fn tabs(cx: &mut VisualTestContext) -> Vec<(Place, bool)> {
    cx.update(|_, cx| {
        let row = look::acts(cx).row;
        let tabs = cx.model().nav.read(cx).tabs().iter();
        tabs.map(|tab| (tab.place.clone(), tab.stays(row)))
            .collect()
    })
}

/// Writes `text` in the message box and presses Enter.
fn send(text: &str, cx: &mut VisualTestContext) {
    click("message", cx);
    cx.simulate_input(text);
    keys("enter", cx);
}

/// Asked for on 2026-12-26: "Instead of opening many tabs by default everytime I create or open a new chat,
/// can you "resuse"/swap in place the tab by default?"
#[gpui_kit::test]
fn a_chat_opens_in_the_tab_that_shows(cx: &mut TestAppContext) {
    let (staged, cx) = working(cx);
    // Whatever was written, queued and sent in the one before.
    send("Then this", cx);
    click("chat:first", cx);
    assert_eq!(tabs(cx), [(on("first"), false)]);
    send("Look", cx);
    assert_eq!(staged.asked("send_message").len(), 1);
    // A new chat too, by its button and by its key, and the chat its first message makes.
    click("new-chat", cx);
    assert_eq!(tabs(cx), [(Place::NewChat, false)]);
    click("chat:second", cx);
    keys("ctrl-n", cx);
    assert_eq!(tabs(cx), [(Place::NewChat, false)]);
    send("Another one", cx);
    let made = at(cx);
    assert!(matches!(&made, Place::Chat(id) if !["first", "second", "busy"].contains(&&**id)));
    assert_eq!(tabs(cx), [(made, false)]);
    // And a page, which gives it back as it closes.
    click("chat:second", cx);
    click("settings", cx);
    assert_eq!(tabs(cx), [(Place::Settings, false)]);
    keys("ctrl-w", cx);
    assert_eq!(tabs(cx), [(on("second"), false)]);
    // Pressed twice it is no other.
    let row = place("chat:first", cx).unwrap().center();
    for count in [1, 2] {
        let none = Modifiers::default();
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: row,
            button: MouseButton::Left,
            modifiers: none,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: row,
            button: MouseButton::Left,
            modifiers: none,
            click_count: count,
        });
        settle(cx);
    }
    assert_eq!(tabs(cx), [(on("first"), false)]);
}

#[gpui_kit::test]
fn a_tab_of_its_own_is_asked_for(cx: &mut TestAppContext) {
    let cx = window(cx);
    let middle = |name: &str, cx: &mut VisualTestContext| {
        let at = place(name, cx).unwrap().center();
        let none = Modifiers::default();
        cx.simulate_mouse_down(at, MouseButton::Middle, none);
        cx.simulate_mouse_up(at, MouseButton::Middle, none);
        settle(cx);
    };
    middle("chat:first", cx);
    assert_eq!(tabs(cx), [(on("second"), false), (on("first"), false)]);
    click("new-tab", cx);
    let open = [on("second"), on("first"), Place::NewChat];
    assert_eq!(tabs(cx), open.map(|place| (place, false)));
    // One that is open shows in its own.
    click("chat:second", cx);
    assert_eq!((tabs(cx).len(), at(cx)), (3, on("second")));
}

#[gpui_kit::test]
fn a_tab_is_kept_open_from_its_menu(cx: &mut TestAppContext) {
    let cx = window(cx);
    let menu = |name: &str, cx: &mut VisualTestContext| {
        let tab = cx.update(|_, cx| cx.model().nav.read(cx).tab());
        let at = place(&format!("tab-{tab}"), cx).unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        settle(cx);
        click(&format!("menu/{name}"), cx);
    };
    menu("Keep open", cx);
    assert_eq!(tabs(cx), [(on("second"), true)]);
    click("chat:first", cx);
    assert_eq!(tabs(cx), [(on("second"), true), (on("first"), false)]);
    // The next goes there, and so does one from the tab that stays.
    keys("ctrl-n", cx);
    click("chat:second", cx);
    click("chat:first", cx);
    assert_eq!(tabs(cx), [(on("second"), true), (on("first"), false)]);
    click("chat:second", cx);
    menu("Kept open", cx);
    keys("ctrl-n", cx);
    assert_eq!(tabs(cx), [(Place::NewChat, false), (on("first"), false)]);
}

#[gpui_kit::test]
fn a_press_in_the_list_has_a_tab_that_passes_or_one_of_its_own(cx: &mut TestAppContext) {
    let (staged, cx) = working(cx);
    does("do.row", "passing", cx);
    click("chat:first", cx);
    assert_eq!(tabs(cx), [(on("first"), false)]);
    click("chat:busy", cx);
    // Queued behind the reply that runs.
    send("Then this", cx);
    assert_eq!(tabs(cx), [(on("busy"), true)]);
    // Sent.
    click("chat:first", cx);
    assert_eq!(tabs(cx)[1], (on("first"), false));
    send("Look", cx);
    assert_eq!(staged.asked("send_message").len(), 1);
    assert_eq!(tabs(cx)[1], (on("first"), true));
    // A tab for each.
    does("do.row", "own", cx);
    click("chat:second", cx);
    let open = [on("busy"), on("first"), on("second")];
    assert_eq!(tabs(cx), open.map(|place| (place, true)));
    click("chat:first", cx);
    assert_eq!(tabs(cx).len(), 3, "one that has its tab goes there");
    // Back to one, and none of them was asked to stay.
    does("do.row", "same", cx);
    keys("ctrl-n", cx);
    let open = [on("busy"), Place::NewChat, on("second")];
    assert_eq!(tabs(cx), open.map(|place| (place, false)));
}

#[gpui_kit::test]
fn a_tab_that_passes_stays_once_its_reply_was_steered(cx: &mut TestAppContext) {
    let (staged, cx) = working(cx);
    does("do.row", "passing", cx);
    click("message", cx);
    cx.simulate_input("This too");
    keys("ctrl-enter", cx);
    assert_eq!(staged.asked("steer_run").len(), 1);
    assert_eq!(tabs(cx), [(on("busy"), true)]);
}

#[gpui_kit::test]
fn a_chat_is_looked_at_on_hover_where_that_is_wanted(cx: &mut TestAppContext) {
    let cx = window(cx);
    let hovers = |cx: &mut VisualTestContext| {
        let row = place("chat:first", cx).unwrap().center();
        cx.simulate_mouse_move(row + point(px(0.), px(400.)), None, Modifiers::default());
        settle(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        settle(cx);
        cx.simulate_mouse_move(row, None, Modifiers::default());
        settle(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        settle(cx);
        super::shows("peek", cx)
    };
    assert!(hovers(cx));
    does("do.peek", false, cx);
    assert!(!hovers(cx));
}

#[gpui_kit::test]
fn a_chat_follows_what_comes_or_stands_still(cx: &mut TestAppContext) {
    let (staged, cx) = working(cx);
    let grows = |lines: usize, cx: &mut VisualTestContext| {
        let text = "It goes on for some lines, and then for some more.\n\n".repeat(lines);
        staged.says("at-work", vec![json!({ "kind": "text", "text": text })]);
        for _ in 0..80 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(100));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            settle(cx);
        }
        // The way back to the end shows for whoever is not there.
        !super::shows("jump-to-latest", cx)
    };
    for (follow, lines) in [("end", 60), ("page", 120)] {
        does("do.follow", follow, cx);
        assert!(grows(lines, cx), "{follow}");
    }
    does("do.follow", "off", cx);
    assert!(!grows(240, cx));
}

#[gpui_kit::test]
fn nothing_moves_where_no_motion_is_wanted(cx: &mut TestAppContext) {
    let cx = window(cx);
    let still = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.reduce_motion());
    does("motion", "calm", cx);
    assert!(!still(cx));
    does("motion", "off", cx);
    assert!(still(cx));
}

#[gpui_kit::test]
fn the_side_panel_is_of_each_chat_or_the_same_for_all(cx: &mut TestAppContext) {
    use crate::look::arranged::Tab;
    let cx = window(cx);
    let tab = |id: &str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.model().frame.read(cx).panel(id, cx).tab)
    };
    click("tab/Changes", cx);
    assert_eq!(
        (tab("second", cx), tab("first", cx)),
        (Tab::Changes, Tab::Work)
    );
    does("do.panel", "all", cx);
    click("chat:first", cx);
    click("tab/Details", cx);
    assert_eq!(
        (tab("second", cx), tab("first", cx)),
        (Tab::Details, Tab::Details)
    );
}

/// On a Mac Option writes something with most keys. One that was given to Steer writes it into the message.
#[gpui_kit::test]
fn a_key_that_writes_does_not_steer(cx: &mut TestAppContext) {
    let (staged, cx) = working(cx);
    frame::AS_ON_A_MAC.set(true);
    cx.update(|_, cx| {
        look::change(cx, |own| {
            _ = own.keys.insert(Does::Steer.id().into(), "Alt L".into());
        });
    });
    go(on("busy"), cx);
    click("message", cx);
    cx.simulate_input("Now");
    let press = |key: &str, writes: &str, cx: &mut VisualTestContext| {
        let keystroke = gpui_kit::Keystroke {
            modifiers: Modifiers::alt(),
            key: key.to_owned(),
            key_char: Some(writes.to_owned()),
        };
        cx.update(|window, cx| window.dispatch_keystroke(keystroke, cx));
        settle(cx);
    };
    press("l", "\u{ac}", cx);
    assert_eq!(message(cx), "Now\u{ac}");
    assert!(staged.asked("steer_run").is_empty());
    press("l", "", cx);
    assert_eq!(
        (message(cx).as_str(), staged.asked("steer_run").len()),
        ("", 1)
    );
    // Enter with something else held than Ctrl can be its key as well.
    cx.update(|_, cx| {
        look::change(cx, |own| {
            _ = own.keys.insert(Does::Steer.id().into(), "Alt Enter".into());
        });
    });
    settle(cx);
    cx.simulate_input("And");
    press("enter", "\n", cx);
    assert_eq!(
        (message(cx).as_str(), staged.asked("steer_run").len()),
        ("", 2)
    );
}

#[gpui_kit::test]
fn every_key_does_what_it_says_and_goes_where_it_is_put(cx: &mut TestAppContext) {
    let does_it = |which: Does, pressed: &str, cx: &mut VisualTestContext| {
        let state = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let nav = cx.model().nav.read(cx);
                let (place, over, tabs) =
                    (nav.place().clone(), nav.over().count(), nav.tabs().len());
                let frame = cx.model().frame.read(cx);
                let chat: gpui_kit::SharedString = "busy".into();
                let panel = frame.panel(&chat, cx).open;
                let row = cx
                    .model()
                    .workspace
                    .read(cx)
                    .row(&chat)
                    .map(|row| row.settings.plans());
                (place, over, tabs, panel, row)
            })
        };
        let before = (
            state(cx),
            super::shows("find", cx),
            super::shows("toast-way", cx),
        );
        keys(pressed, cx);
        let after = (
            state(cx),
            super::shows("find", cx),
            super::shows("toast-way", cx),
        );
        assert_ne!(before, after, "{} with {pressed}", which.name());
    };
    let (staged, cx) = working(cx);
    // As they are, and then each on a key of its own.
    for own in [false, true] {
        let mut free = "j l o p q u".split(' ');
        for which in Does::ALL {
            go(on("busy"), cx);
            click("message", cx);
            let mut pressed = match which.first() {
                "Alt \u{2191}" => "alt-up".to_owned(),
                "Alt \u{2193}" => "alt-down".to_owned(),
                "Alt \u{2190}" => "alt-left".to_owned(),
                key => key.to_lowercase().replace(' ', "-"),
            };
            if own {
                let Some(key) = free.next() else { break };
                let (id, now) = (
                    which.id().to_owned(),
                    format!("Ctrl {}", key.to_uppercase()),
                );
                cx.update(|_, cx| look::change(cx, |own| _ = own.keys.insert(id, now)));
                settle(cx);
                pressed = format!("ctrl-{key}");
            }
            match which {
                Does::Steer => {
                    cx.simulate_input("Now");
                    let before = staged.asked("steer_run").len();
                    keys(&pressed, cx);
                    assert_eq!(staged.asked("steer_run").len(), before + 1, "{pressed}");
                }
                // A chat whose reply runs is planned for no more, and none here needs its user.
                Does::Plan => {
                    go(on("first"), cx);
                    click("message", cx);
                    let plans = |cx: &mut VisualTestContext| {
                        let read = |cx: &App| {
                            let workspace = cx.model().workspace.read(cx);
                            workspace
                                .row("first")
                                .is_some_and(|row| row.settings.plans())
                        };
                        cx.update(|_, cx| read(cx))
                    };
                    let before = plans(cx);
                    keys(&pressed, cx);
                    assert_eq!(plans(cx), !before, "{pressed}");
                }
                Does::Needs => {
                    keys(&pressed, cx);
                    let told = reads(cx)
                        .iter()
                        .any(|line| line.contains("Nothing needs you."));
                    assert!(told, "{pressed}");
                }
                Does::Away => {
                    let goes = if own { "second" } else { "first" };
                    go(on(goes), cx);
                    keys(&pressed, cx);
                    assert_eq!(staged.chat(goes).unwrap()["archived"], true, "{pressed}");
                }
                _ => does_it(which, &pressed, cx),
            }
            // Whatever lies over the window, or was opened in it, is put away again.
            for _ in 0..2 {
                keys("escape", cx);
            }
        }
    }
}
