//! What goes back in the tab that shows: its arrow, its key, the button at the side of a mouse, and the list of
//! where its reader was.
use super::{chat, chats_of, on, open};
use crate::{
    composer, frame, look,
    model::{HasModel, How, Place, Start, staged::Staged},
    sidebar,
    testing::{click, disabled, keys, place, places, reads, settle, told},
};
use gpui_kit::{
    Modifiers, MouseButton, NavigationDirection, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, WindowControlArea, point, px, size,
};
use serde_json::{Map, Value, json};

const COMPOSER: &str = "MultilineTextInput Message";
const ARROW: &str = "go-back";

fn is(chat: &str) -> Place {
    Place::Chat(chat.to_owned().into())
}

fn shown(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
}

fn goes(place: Place, cx: &mut VisualTestContext) {
    cx.update(|_, cx| super::go(place, cx));
    settle(cx);
}

fn goes_apart(place: Place, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go_as(place, How::Apart, cx));
    });
    settle(cx);
}

/// Four chats of a folder, the first of them open.
fn four(cx: &mut TestAppContext) -> &mut VisualTestContext {
    staged(cx).1
}

fn staged(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let chats = [
        ("first", "14:00"),
        ("second", "13:00"),
        ("third", "12:00"),
        ("fourth", "11:00"),
    ];
    let chats = chats.map(|(id, used)| chat(id, used, json!({})));
    open(chats_of(chats.into(), json!({})), is("first"), cx)
}

/// Where the arrow says that it leads, or none where it can't be pressed. It is told of once, with its key, which the
/// arrow of a page itself does not name.
#[track_caller]
fn leads(cx: &mut VisualTestContext) -> Option<String> {
    let told = reads(cx).into_iter();
    let arrows: Vec<_> = told
        .filter(|line| line.starts_with("Button Back") && line.ends_with(')'))
        .collect();
    let [own] = &arrows[..] else {
        panic!("{arrows:?}");
    };
    let is_off = disabled(cx).contains(own);
    let (says, _) = own.rsplit_once(" (").expect("its key");
    let to = says.strip_prefix("Button Back to ").map(str::to_owned);
    assert_eq!(is_off, to.is_none(), "{own}, disabled: {is_off}");
    to
}

fn presses(button: MouseButton, name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let (at, none) = (at.center(), Modifiers::default());
    cx.simulate_mouse_move(at, None, none);
    cx.simulate_mouse_down(at, button, none);
    cx.simulate_mouse_up(at, button, none);
    settle(cx);
}

const SIDE: MouseButton = MouseButton::Navigate(NavigationDirection::Back);

/// Begins a new chat and writes `text` in it, which goes nowhere.
fn writes(text: &str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| composer::new_chat(Start::default(), cx));
    settle(cx);
    cx.simulate_input(text);
    settle(cx);
}

/// What shows, where that is a new chat with what is written in it.
fn written(cx: &mut VisualTestContext) -> Option<String> {
    let shows = shown(cx) == Place::NewChat;
    shows.then(|| cx.update(|_, cx| composer::text(cx)))
}

fn puts_away(chat: &str, cx: &mut VisualTestContext) {
    let chat = chat.to_owned().into();
    cx.update(|_, cx| sidebar::archive(&chat, cx));
    settle(cx);
}

/// Has the tab that shows stay whatever is gone to, or lets go of it.
fn keeps_tab(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.toggle_kept(nav.tab(), cx));
    });
    settle(cx);
}

/// Presses the key that goes back while nobody writes, as a Mac hears it too.
fn key_back(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.blur(cx));
    keys("alt-left", cx);
}

/// Asked for on 2026-12-31: "Add a "go back" button".
#[gpui_kit::test]
fn the_arrow_says_where_it_leads_and_goes_there(cx: &mut TestAppContext) {
    let cx = four(cx);
    // The window opened there, and nobody was at what it began with.
    assert_eq!(leads(cx), None);
    key_back(cx);
    assert_eq!(shown(cx), is("first"));
    for (to, from) in [
        (is("second"), "First"),
        (Place::Now, "Second"),
        (is("third"), "Now"),
    ] {
        goes(to, cx);
        assert_eq!(leads(cx).as_deref(), Some(from));
    }
    click(ARROW, cx);
    assert_eq!(
        (shown(cx), leads(cx).as_deref()),
        (Place::Now, Some("Second"))
    );
    // The chat it leads to is written in at once, as one that is opened from the list.
    click(ARROW, cx);
    assert_eq!(shown(cx), is("second"));
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
    // Its key is heard while one writes, but for a Mac.
    match cfg!(target_os = "macos") {
        true => key_back(cx),
        false => keys("alt-left", cx),
    }
    assert_eq!((shown(cx), leads(cx)), (is("first"), None));
    // Whoever has the cursor stay where it is has it stay.
    cx.update(|_, cx| look::set("do.opened", false, cx));
    goes(is("second"), cx);
    key_back(cx);
    assert_eq!(shown(cx), is("first"));
    assert_ne!(on(cx).as_deref(), Some(COMPOSER));
}

/// A chat gets its name while its reader is somewhere else already, and the arrow says that one: in the bar of the
/// tabs, in the head of a chat and in that of a page.
#[gpui_kit::test]
fn it_says_what_a_chat_is_called_by_now(cx: &mut TestAppContext) {
    let cx = four(cx);
    let called = [
        (true, is("second"), "first", "The tide"),
        (false, is("second"), "first", "The wind"),
        (false, Place::Settings, "second", "The rain"),
    ];
    for (tabs, shows, last, name) in called {
        goes(shows, cx);
        cx.update(|_, cx| look::set("top.tabs", tabs, cx));
        settle(cx);
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                let named =
                    |raw: &mut Map<String, Value>| _ = raw.insert("title".into(), name.into());
                workspace.change_chat(last, named, cx);
            });
        });
        // Nothing has the window drawn whole here, which would hide a part that missed it.
        cx.run_until_parked();
        let says = format!("Button Back to {name} (");
        assert!(
            told(cx).iter().any(|line| line.starts_with(&says)),
            "{says}"
        );
    }
}

/// As in a browser it leads out of what was opened in a chat before it leaves that, and leaves it at once where that was
/// open as one came.
#[gpui_kit::test]
fn it_leads_out_of_what_was_opened_first(cx: &mut TestAppContext) {
    const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--atlas\\memory\\wind.md";
    let reads_it = json!({ "type": "activity", "text": "", "tool": { "id": "r", "revision": 1,
        "category": "tool", "name": "Read", "operation": "read", "status": "complete", "path": KEPT,
        "startMs": 100, "elapsedMs": 100 } });
    let mut read = chat("second", "13:00", json!({}));
    let blocks = read["messages"][1]["blocks"].as_array_mut().unwrap();
    blocks.push(reads_it);
    let chats = vec![chat("first", "14:00", json!({})), read];
    let (staged, cx) = open(chats_of(chats, json!({})), is("first"), cx);
    staged.answers("manage_memories", |_| {
        Ok(
            json!([{ "path": KEPT, "version": "1", "modified": 1, "begins": "It turns at noon.",
            "tokens": 5, "text": "It turns at noon." }]),
        )
    });
    let opens = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let memory = frame::At::of("memory", format!("second-said/{KEPT}"));
            frame::show_in_panel(look::arranged::Tab::Context, Some(memory), cx);
        });
        settle(cx);
        assert!(place("opened", cx).is_some());
    };
    let is_open = |cx: &mut VisualTestContext| place("opened", cx).is_some();
    goes(is("second"), cx);
    for tabs in [true, false] {
        cx.update(|_, cx| look::set("top.tabs", tabs, cx));
        settle(cx);
        opens(cx);
        assert_eq!(leads(cx).as_deref(), Some("the chat"), "tabs: {tabs}");
        // Without tabs one arrow stands in that head, and what puts it away at the end of it.
        assert_eq!(place("opened/back", cx).is_some(), tabs);
        // All that the arrow leads to is listed, and what it leads out of first.
        presses(MouseButton::Right, ARROW, cx);
        assert!(place("menu/way/out", cx).is_some() && place("menu/way/0", cx).is_some());
        keys("escape", cx);
        for way in ["the arrow", "the mouse", "the list"] {
            assert!(is_open(cx), "{way}");
            match way {
                "the arrow" => click(ARROW, cx),
                "the mouse" => presses(SIDE, "opened", cx),
                _ => {
                    presses(MouseButton::Right, ARROW, cx);
                    click("menu/way/out", cx);
                }
            }
            assert!(!is_open(cx), "{way}");
            assert_eq!(
                (shown(cx), leads(cx).as_deref()),
                (is("second"), Some("First"))
            );
            opens(cx);
        }
        // It is there again as one comes back, and led out of then. Nothing is written in the message box it covers.
        goes(is("first"), cx);
        click(ARROW, cx);
        assert!(is_open(cx) && leads(cx).as_deref() == Some("the chat"));
        keys("x", cx);
        assert!(cx.update(|_, cx| composer::is_empty(cx)));
        // Whoever goes there finds it open, and came from elsewhere.
        goes(is("first"), cx);
        goes(is("second"), cx);
        assert!(is_open(cx) && leads(cx).as_deref() == Some("First"));
        click("opened/close", cx);
    }
}

/// "I think this can be per tab (the back behavior)".
#[gpui_kit::test]
fn it_goes_by_the_tab_that_shows(cx: &mut TestAppContext) {
    let cx = four(cx);
    goes(is("second"), cx);
    goes_apart(is("third"), cx);
    assert_eq!(leads(cx), None);
    goes(is("fourth"), cx);
    assert_eq!(leads(cx).as_deref(), Some("Third"));
    click("tab-1", cx);
    assert_eq!(
        (shown(cx), leads(cx).as_deref()),
        (is("second"), Some("First"))
    );
    // One that is kept open stays what it is.
    keeps_tab(cx);
    assert_eq!(leads(cx), None);
    presses(SIDE, "message", cx);
    assert_eq!(shown(cx), is("second"));
}

/// Each message that is not sent yet is gone back to by itself, and each tab has those that were begun in it.
#[gpui_kit::test]
fn it_goes_back_to_the_message_that_was_left(cx: &mut TestAppContext) {
    let cx = four(cx);
    writes("One", cx);
    writes("Two", cx);
    goes(is("second"), cx);
    for name in ["Two", "One"] {
        assert_eq!(leads(cx).as_deref(), Some(name));
        click(ARROW, cx);
        assert_eq!(written(cx).as_deref(), Some(name));
    }
    assert_eq!(leads(cx).as_deref(), Some("First"));
    // One in a tab of its own, where none of those was.
    goes(is("second"), cx);
    cx.update(|_, cx| composer::new_chat_in_tab(Start::default(), cx));
    settle(cx);
    assert_eq!(leads(cx), None);
    cx.simulate_input("Three");
    settle(cx);
    goes(is("third"), cx);
    assert_eq!(leads(cx).as_deref(), Some("Three"));
    goes(is("second"), cx);
    assert_eq!(leads(cx).as_deref(), Some("One"));
    // A page closes onto the one that was in its tab, whichever was written in since.
    click(ARROW, cx);
    goes(Place::Usage, cx);
    goes(is("third"), cx);
    click(ARROW, cx);
    assert_eq!(written(cx).as_deref(), Some("Three"));
    goes(is("fourth"), cx);
    goes(Place::Usage, cx);
    keys("ctrl-w", cx);
    assert_eq!(written(cx).as_deref(), Some("One"));
    // One that is thrown away is gone back to by nobody, and neither is one in which nothing was written.
    goes(is("first"), cx);
    assert_eq!(leads(cx).as_deref(), Some("One"));
    cx.update(|_, cx| {
        let chats = cx.model().next.read(cx).scratches().iter();
        let one = chats.filter(|own| own.title == "One");
        let one = one.map(|own| own.id.clone()).next().unwrap();
        composer::discard(&one, cx);
    });
    settle(cx);
    assert_eq!(leads(cx), None);
    writes("", cx);
    goes(is("second"), cx);
    assert_eq!(leads(cx).as_deref(), Some("New chat"));
    writes("", cx);
    assert_eq!(leads(cx).as_deref(), Some("Second"));
    goes(is("third"), cx);
    goes(is("second"), cx);
    presses(MouseButton::Right, ARROW, cx);
    let told = reads(cx);
    let new = told.iter().filter(|line| *line == "MenuItem New chat");
    assert_eq!(new.count(), 1, "{told:#?}");
}

/// Settings and Usage come back with the page that was left there, whichever a tab beside them showed since.
#[gpui_kit::test]
fn a_page_comes_back_as_it_was_left(cx: &mut TestAppContext) {
    let cx = four(cx);
    for (entry, from, to) in [
        ("setting/about", "second", "third"),
        ("setting/look", "fourth", "second"),
    ] {
        goes(Place::Settings, cx);
        click(entry, cx);
        goes(is(from), cx);
        match to {
            "third" => goes_apart(is(to), cx),
            _ => goes(is(to), cx),
        }
    }
    let is_look = |cx: &mut VisualTestContext| place("look-keep", cx).is_some();
    for (chat, look) in [("second", false), ("fourth", true)] {
        goes(is(chat), cx);
        assert_eq!(leads(cx).as_deref(), Some("Settings"));
        click(ARROW, cx);
        assert!(
            place("setting/look", cx).is_some() && is_look(cx) == look,
            "{chat}"
        );
        goes(is(chat), cx);
    }
}

/// Whatever lies beneath the pointer, which never hears of that press.
#[gpui_kit::test]
fn the_button_at_the_side_of_a_mouse_goes_back(cx: &mut TestAppContext) {
    let cx = four(cx);
    for over in ["message", "chat:third", "new-tab", "settings", ARROW] {
        goes(is("second"), cx);
        presses(SIDE, over, cx);
        assert_eq!(shown(cx), is("first"), "over {over}");
    }
    // What lies over the window is answered first: a menu goes as with any press beside it, and a dialog stays.
    goes(is("second"), cx);
    presses(MouseButton::Right, "chat:third", cx);
    assert!(place("menu", cx).is_some());
    presses(SIDE, "message", cx);
    assert!(place("menu", cx).is_none());
    assert_eq!(shown(cx), is("second"));
    keys("ctrl-k", cx);
    presses(SIDE, "message", cx);
    keys("alt-left", cx);
    assert_eq!(shown(cx), is("second"));
    keys("escape", cx);
    // Customize shows in the place of the page, and is what was gone to last.
    for goes_back in ["the mouse", "the key"] {
        cx.update(|_, cx| frame::customize("", cx));
        settle(cx);
        match goes_back {
            "the key" => key_back(cx),
            _ => presses(SIDE, "customize/done", cx),
        }
        let is_open = cx.update(|_, cx| cx.model().frame.read(cx).edit.is_some());
        assert!(!is_open, "{goes_back}");
        assert_eq!(shown(cx), is("second"), "{goes_back}");
    }
    // So it is for whoever finds it with Ctrl K there.
    cx.update(|_, cx| frame::customize("", cx));
    settle(cx);
    keys("ctrl-k", cx);
    cx.simulate_input("go back");
    settle(cx);
    assert!(reads(cx).iter().any(|line| line.contains("Go back Second")));
    keys("enter", cx);
    let is_open = cx.update(|_, cx| cx.model().frame.read(cx).edit.is_some());
    assert!(!is_open);
    assert_eq!(shown(cx), is("second"));
    presses(SIDE, "message", cx);
    assert_eq!(shown(cx), is("first"));
    // The other one at the side goes nowhere.
    goes(is("second"), cx);
    let on = MouseButton::Navigate(NavigationDirection::Forward);
    presses(on, "message", cx);
    assert_eq!(shown(cx), is("second"));
}

#[gpui_kit::test]
fn the_other_button_lists_where_its_reader_was(cx: &mut TestAppContext) {
    let cx = four(cx);
    let listed = |cx: &mut VisualTestContext| -> Vec<String> {
        let told = reads(cx).into_iter();
        let told = told.filter_map(|line| Some(line.strip_prefix("MenuItem ")?.to_owned()));
        told.collect()
    };
    // There is nothing to list yet.
    presses(MouseButton::Right, ARROW, cx);
    assert!(place("menu", cx).is_none());
    for to in [
        is("second"),
        Place::Usage,
        is("third"),
        Place::Usage,
        is("fourth"),
    ] {
        goes(to, cx);
    }
    presses(MouseButton::Right, ARROW, cx);
    assert_eq!(listed(cx), ["Usage", "Third", "Second", "First"]);
    let [arrow, menu] = [ARROW, "menu"].map(|name| place(name, cx).unwrap());
    assert_eq!(menu.left(), arrow.left());
    assert!(
        (menu.top() - arrow.bottom() - px(6.)).abs() < px(0.1),
        "{menu:?} at {arrow:?}"
    );
    keys("down enter", cx);
    assert!(place("menu", cx).is_none());
    assert_eq!(
        (shown(cx), leads(cx).as_deref()),
        (is("third"), Some("Second"))
    );
    assert_eq!(on(cx).as_deref(), Some(COMPOSER));
    presses(MouseButton::Right, ARROW, cx);
    keys("escape", cx);
    assert_eq!(shown(cx), is("third"));
}

/// Whoever was at a great many places finds all of them there, below the arrow and in the window.
#[gpui_kit::test]
fn a_long_way_is_listed_whole(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..160).map(|at| format!("{at}-chat")).collect();
    let chats = names.iter().map(|id| chat(id, "14:00", json!({})));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), is(&names[0]), cx);
    cx.update(|_, cx| {
        for id in &names[1..] {
            super::go(is(id), cx);
        }
    });
    settle(cx);
    presses(MouseButton::Right, ARROW, cx);
    let lies = |cx: &mut VisualTestContext| {
        let [arrow, menu] = [ARROW, "menu"].map(|name| place(name, cx).unwrap());
        assert!(
            (menu.top() - arrow.bottom() - px(6.)).abs() < px(0.1),
            "{menu:?} at {arrow:?}"
        );
        assert!(menu.bottom() <= px(892.), "{menu:?}");
        menu
    };
    let menu = lies(cx);
    let first = "menu/way/158";
    assert!(place("menu/way/0", cx).is_some() && place(first, cx).is_none());
    // By its edge, where nothing answers the pointer, and by whole lines: a print that is cut looks a hair otherwise
    // until the list rests.
    let edge = point(menu.left() + px(2.), menu.center().y);
    cx.simulate_mouse_move(edge, None, Modifiers::default());
    for _ in 0..40 {
        cx.simulate_event(ScrollEvent {
            position: edge,
            delta: ScrollDelta::Pixels(point(px(0.), px(-28. * 32.))),
            ..ScrollEvent::default()
        });
        settle(cx);
        if place(first, cx).is_some_and(|own| own.bottom() <= menu.bottom()) {
            break;
        }
    }
    assert_eq!(lies(cx), menu);
    // The keyboard goes around all of them, those out of sight among them.
    let lit = |cx: &mut VisualTestContext| on(cx).unwrap_or_default();
    keys("down", cx);
    assert_eq!(lit(cx), "MenuItem 157-chat");
    keys("home", cx);
    assert_eq!(lit(cx), "MenuItem 158-chat");
    assert!(place("menu/way/0", cx).is_some_and(|own| menu.contains(&own.center())));
    keys("up", cx);
    assert_eq!(lit(cx), "MenuItem 0-chat");
    assert!(place(first, cx).is_some_and(|own| menu.contains(&own.center())));
    for _ in 0..60 {
        cx.simulate_keystrokes("up");
    }
    settle(cx);
    assert_eq!(lit(cx), "MenuItem 60-chat");
    let at = place("menu/way/98", cx).expect("the one with the keyboard");
    assert!(menu.contains(&at.center()), "{at:?} in {menu:?}");
    keys("end enter", cx);
    assert_eq!((shown(cx), leads(cx)), (is("0-chat"), None));
}

/// Whoever holds the wheel passes over all of a long list, and nothing in it is blank, however far it goes at once.
#[gpui_kit::test]
fn a_long_way_is_drawn_wherever_it_is_scrolled(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..400).map(|at| format!("{at}-chat")).collect();
    let chats = names.iter().map(|id| chat(id, "14:00", json!({})));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), is(&names[0]), cx);
    cx.update(|_, cx| {
        for id in &names[1..] {
            super::go(is(id), cx);
        }
    });
    settle(cx);
    presses(MouseButton::Right, ARROW, cx);
    let menu = place("menu", cx).unwrap();
    let edge = point(menu.left() + px(2.), menu.center().y);
    cx.simulate_mouse_move(edge, None, Modifiers::default());
    for lines in [1, 3, 20, 100, 200, -150, -5, -300] {
        cx.simulate_event(ScrollEvent {
            position: edge,
            delta: ScrollDelta::Pixels(point(px(0.), px(-32. * lines as f32))),
            ..ScrollEvent::default()
        });
        settle(cx);
        let mut drawn: Vec<_> = places("menu/way/", cx);
        drawn.retain(|(_, own)| menu.contains(&own.center()));
        drawn.sort_by(|(_, one), (_, other)| one.top().as_f32().total_cmp(&other.top().as_f32()));
        let (first, last) = (drawn.first().unwrap().1, drawn.last().unwrap().1);
        assert!(first.top() - menu.top() < px(36.), "{lines}: {first:?}");
        assert!(menu.bottom() - last.bottom() < px(36.), "{lines}: {last:?}");
        for pair in drawn.windows(2) {
            let gap = pair[1].1.top() - pair[0].1.top();
            assert!((gap - px(32.)).abs() < px(0.1), "{lines}: {pair:?}");
        }
        // It makes what is near and not all of it.
        let all = places("menu/way/", cx).len();
        assert!(all < 120, "{lines}: {all} are drawn");
    }
}

/// What was put away is not gone back to, but where that is taken back.
#[gpui_kit::test]
fn a_chat_that_is_gone_is_left_out(cx: &mut TestAppContext) {
    let cx = four(cx);
    for to in ["second", "third", "fourth"] {
        goes(is(to), cx);
    }
    // One that is deleted on another device, whose tab nobody closed.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.remove_chats(&["third".into()], cx);
        });
    });
    settle(cx);
    assert_eq!(leads(cx).as_deref(), Some("Second"));
    // The next in the list takes the room of one that is moved to History.
    goes(is("first"), cx);
    assert_eq!(leads(cx).as_deref(), Some("Fourth"));
    cx.update(|_, cx| sidebar::archive(&"first".into(), cx));
    settle(cx);
    assert_eq!(shown(cx), is("second"));
    assert_eq!(leads(cx).as_deref(), Some("Fourth"));
    click("toast-way", cx);
    assert_eq!(
        (shown(cx), leads(cx).as_deref()),
        (is("first"), Some("Fourth"))
    );
    key_back(cx);
    key_back(cx);
    assert_eq!((shown(cx), leads(cx)), (is("second"), None));
}

/// What was put away or deleted is not there at the next start either, though its reader went nowhere by that.
#[gpui_kit::test]
fn what_is_gone_is_not_kept_for_the_next_start(cx: &mut TestAppContext) {
    let cx = four(cx);
    for to in ["second", "third", "fourth"] {
        goes(is(to), cx);
    }
    writes("", cx);
    goes(is("fourth"), cx);
    let kept = |cx: &mut VisualTestContext| {
        let kept = cx.update(|_, cx| {
            let device = cx.model().device.read(cx);
            device.get(frame::TABS).map(str::to_owned)
        });
        kept.expect("the tabs")
    };
    let has = |id: &str, cx: &mut VisualTestContext| kept(cx).contains(&format!("\"{id}\""));
    assert!(has("second", cx) && has("third", cx));
    // A new chat with nothing in it is not there then.
    assert_eq!(leads(cx).as_deref(), Some("New chat"));
    assert!(!has("start", cx), "{}", kept(cx));
    puts_away("second", cx);
    assert!(!has("second", cx) && has("third", cx));
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.remove_chats(&["third".into()], cx);
        });
    });
    settle(cx);
    assert!(!has("third", cx) && has("first", cx));
}

/// A chat that is put away behind a page makes room for another. Nobody was at that yet, so nothing leads back to it.
#[gpui_kit::test]
fn what_stands_in_for_a_chat_that_is_gone_is_on_no_way(cx: &mut TestAppContext) {
    let cx = four(cx);
    // The next of the list, or a new one.
    for (gone, before, comes) in [
        ("second", "First", is("third")),
        ("fourth", "Third", Place::NewChat),
    ] {
        for to in [is(gone), Place::Usage] {
            goes(to, cx);
        }
        puts_away(gone, cx);
        assert_eq!(shown(cx), Place::Usage, "{gone}");
        assert_eq!(leads(cx).as_deref(), Some(before), "{gone}");
        // Its page closes onto it all the same.
        click("costs", cx);
        assert_eq!(shown(cx), comes, "{gone}");
        assert_eq!(leads(cx).as_deref(), Some(before), "{gone}");
        cx.update(|_, cx| look::set("do.away", "new", cx));
    }
    goes(is("first"), cx);
    assert_eq!(leads(cx).as_deref(), Some("New chat"));
}

/// The new chat that comes for one put away is no other tab's, whose message is one step back, and Undo leaves nothing
/// of it.
#[gpui_kit::test]
fn what_comes_for_a_chat_takes_no_message_away(cx: &mut TestAppContext) {
    let cx = four(cx);
    cx.update(|_, cx| look::set("do.away", "new", cx));
    writes("Orange", cx);
    keeps_tab(cx);
    goes_apart(is("second"), cx);
    puts_away("second", cx);
    assert_eq!(written(cx).as_deref(), Some(""));
    assert_eq!(leads(cx).as_deref(), Some("Orange"));
    click(ARROW, cx);
    assert_eq!(written(cx).as_deref(), Some("Orange"));
    goes_apart(is("third"), cx);
    puts_away("third", cx);
    assert_eq!(written(cx).as_deref(), Some(""));
    click("toast-way", cx);
    assert_eq!(shown(cx), is("third"));
    goes(Place::NewChat, cx);
    assert_eq!(written(cx).as_deref(), Some("Orange"));
    assert_eq!(
        leads(cx),
        None,
        "it is kept open, and nothing was written after it"
    );
}

/// Now comes for the chat behind it, and closes all the same.
#[gpui_kit::test]
fn now_closes_whatever_it_came_for(cx: &mut TestAppContext) {
    let cx = four(cx);
    cx.update(|_, cx| look::set("do.away", "now", cx));
    goes_apart(is("second"), cx);
    goes(is("first"), cx);
    goes(Place::Now, cx);
    puts_away("first", cx);
    assert_eq!(shown(cx), Place::Now);
    keys("ctrl-w", cx);
    assert_eq!(shown(cx), is("second"));
}

/// One that another device deletes gives its place to a new chat, and is gone back to by nobody.
#[gpui_kit::test]
fn a_chat_that_goes_while_it_shows_is_left_out(cx: &mut TestAppContext) {
    let (app, cx) = staged(cx);
    goes(is("second"), cx);
    click("message", cx);
    cx.simulate_input("Not sent");
    settle(cx);
    app.answers("adopt_chats", |_| {
        Ok(json!({ "chats": [{ "id": "second", "file": "", "chat": null, "kept": [] }] }))
    });
    cx.update(|_, cx| {
        let client = cx.model().client.clone();
        let gone = json!({ "chats": [], "removed": ["second"], "meta": false });
        client.tell("studio-sync", &gone, cx);
    });
    settle(cx);
    assert_eq!(written(cx).as_deref(), Some("Not sent"));
    assert_eq!(leads(cx).as_deref(), Some("First"));
    goes(is("third"), cx);
    assert_eq!(leads(cx).as_deref(), Some("Not sent"));
}

/// It stands first in the head of whatever shows, and the system takes no press on it for the bar's.
#[gpui_kit::test]
fn it_stands_in_the_head_where_no_tabs_are_above(cx: &mut TestAppContext) {
    let cx = four(cx);
    let before = |cx: &mut VisualTestContext| {
        let arrow = place(ARROW, cx).expect("the arrow");
        cx.simulate_mouse_move(arrow.center(), None, Modifiers::default());
        cx.run_until_parked();
        let area = cx.update(|window, _| window.hovered_window_control());
        assert_ne!(area, Some(WindowControlArea::Drag));
        arrow
    };
    goes(is("second"), cx);
    let (arrow, first, bar) = (before(cx), place("tab-1", cx), place("tabs", cx));
    let (first, bar) = (first.unwrap(), bar.unwrap());
    assert!(arrow.left() >= bar.left() && arrow.right() < first.left());
    assert_eq!(arrow.center().y, first.center().y);
    cx.update(|_, cx| look::set("top.tabs", false, cx));
    settle(cx);
    for to in [
        is("third"),
        Place::Now,
        Place::Settings,
        Place::Usage,
        Place::NewChat,
    ] {
        goes(to.clone(), cx);
        let (arrow, sheet) = (before(cx), place("sheet", cx).unwrap());
        let inset = (arrow.left() - sheet.left()).as_f32();
        assert!((7. ..9.).contains(&inset), "{inset} in {to:?}");
        assert!(arrow.bottom() < sheet.top() + px(46.), "{to:?}");
        let was = shown(cx);
        click(ARROW, cx);
        assert_ne!(shown(cx), was);
        goes(to, cx);
    }
    // After the button that shows the list, and not where that leads back to it.
    cx.update(|_, cx| look::set("side.kind", "hidden", cx));
    settle(cx);
    let (arrow, list) = (before(cx), place("to-list", cx).unwrap());
    assert!(list.right() <= arrow.left());
    cx.simulate_resize(size(px(560.), px(900.)));
    settle(cx);
    assert!(place(ARROW, cx).is_none() && place("to-list", cx).is_some());
    // Nobody sees tabs there, so its key goes by all of the window, whatever stands in them.
    cx.update(|_, cx| look::set("top.tabs", true, cx));
    goes(is("first"), cx);
    goes_apart(is("fourth"), cx);
    key_back(cx);
    assert_eq!(shown(cx), is("first"));
}

/// Without tabs nobody sees that a chat is open in one of its own, or that this one is kept open: what showed before is
/// what the arrow leads to. The tabs are as they were all the same, once they are seen again.
#[gpui_kit::test]
fn it_goes_by_what_can_be_seen_of_the_tabs(cx: &mut TestAppContext) {
    let cx = four(cx);
    goes_apart(is("second"), cx);
    goes(is("third"), cx);
    keeps_tab(cx);
    assert_eq!(leads(cx), None);
    let sees = |tabs: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::set("top.tabs", tabs, cx));
        settle(cx);
    };
    sees(false, cx);
    assert_eq!(leads(cx).as_deref(), Some("Second"));
    goes(is("first"), cx);
    assert_eq!(leads(cx).as_deref(), Some("Third"));
    goes_apart(is("fourth"), cx);
    assert_eq!(leads(cx).as_deref(), Some("First"));
    click(ARROW, cx);
    assert_eq!(
        (shown(cx), leads(cx).as_deref()),
        (is("first"), Some("Third"))
    );
    sees(true, cx);
    assert_eq!(leads(cx), None, "nothing was in its tab before");
    goes(is("third"), cx);
    assert_eq!(leads(cx), None, "it is kept open");
    keeps_tab(cx);
    assert_eq!(leads(cx).as_deref(), Some("Second"));
    // Where each place has a tab of its own, in which nothing was before, the arrow stands there all the same.
    cx.update(|_, cx| look::set("do.row", "own", cx));
    goes(is("second"), cx);
    assert_eq!(leads(cx), None);
    sees(false, cx);
    assert_eq!(leads(cx).as_deref(), Some("Third"));
}

/// On a Mac Option and an arrow go by a word where one writes, and go back anywhere else.
#[gpui_kit::test]
fn on_a_mac_a_field_has_the_key_for_itself(cx: &mut TestAppContext) {
    let cx = four(cx);
    goes(is("second"), cx);
    frame::AS_ON_A_MAC.set(true);
    click("message", cx);
    cx.simulate_input("Look at it");
    keys("alt-left", cx);
    assert_eq!(shown(cx), is("second"));
    key_back(cx);
    assert_eq!(shown(cx), is("first"));
}
