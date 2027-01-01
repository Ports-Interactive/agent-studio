//! Customize as its reader uses it, in the whole window.
mod does;
mod draws;

use super::*;
use crate::{
    frame,
    look::{self, arranged::Limits},
    model::{HasModel, Place, staged::Staged},
    shell_tests::{chat, chats_of, open},
    sidebar,
    testing::{click, focused, keys, place, reads, settle, wheel},
    ui,
};
use gpui_kit::{
    Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use serde_json::{Value, json};
use std::rc::Rc;

fn staged(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let chats = vec![
        chat("first", "10:00", json!({})),
        chat("second", "14:00", json!({})),
    ];
    let (staged, cx) = open(chats_of(chats, json!({})), Place::Chat("second".into()), cx);
    cx.simulate_resize(size(px(1500.), px(1000.)));
    settle(cx);
    (staged, cx)
}

fn window(cx: &mut TestAppContext) -> &mut VisualTestContext {
    staged(cx).1
}

fn at(cx: &mut VisualTestContext) -> Place {
    cx.update(|_, cx| cx.model().nav.read(cx).place().clone())
}

fn does(path: &str, to: impl Into<Value>, cx: &mut VisualTestContext) {
    let to = to.into();
    cx.update(|_, cx| look::set(path, to, cx));
    settle(cx);
}

fn customize(part: &'static str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| crate::frame::customize(part, cx));
    settle(cx);
}

fn own(cx: &mut VisualTestContext) -> Rc<look::Arranged> {
    cx.update(|_, cx| look::chosen(cx))
}

fn shows(name: &str, cx: &mut VisualTestContext) -> bool {
    place(name, cx).is_some()
}

/// Holds the button at `from`, goes to `to` in some steps and lets go there.
fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
    let none = Modifiers::default();
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Left, none);
    settle(cx);
    for step in 1..=4 {
        let share = step as f32 / 4.;
        let at = from + point((to.x - from.x) * share, (to.y - from.y) * share);
        cx.simulate_mouse_move(at, Some(MouseButton::Left), none);
        settle(cx);
    }
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    settle(cx);
}

/// The part that is customized, if any is.
fn part(cx: &mut VisualTestContext) -> Option<&'static str> {
    cx.update(|_, cx| frame::customized(cx))
}

fn point_at(name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    cx.simulate_mouse_move(at.center(), None, Modifiers::default());
    settle(cx);
}

/// Has `name` in sight in the column beside the stage.
fn reach(name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let body = place("customize/body", cx).unwrap();
    wheel("customize/body", (at.top() - body.top()).as_f32() - 20., cx);
}

/// What is written within `name`.
fn texts_in(name: &str, cx: &mut VisualTestContext) -> Vec<String> {
    let within = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let texts = texts.filter(|(_, at)| within.contains(&at.center()));
    texts.map(|(text, _)| text).collect()
}

/// Whether `name` lies whole in the column and in the window.
fn is_in_sight(name: &str, cx: &mut VisualTestContext) {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    let column = place("customize/body", cx).expect("the column");
    let whole = at.top() >= column.top() && at.bottom() <= column.bottom();
    assert!(whole, "{name}: {at:?} in {column:?}");
}

fn says(name: &str, text: &str, cx: &mut VisualTestContext) -> bool {
    texts_in(name, cx).iter().any(|own| own == text)
}

/// The list of Settings with the parts stands where the chats do otherwise, the sample where the chat does, and what there
/// is to choose where that has its side panel. What is around all of that stays.
#[gpui_kit::test]
fn it_has_the_places_of_a_chat_and_gives_them_back(cx: &mut TestAppContext) {
    let cx = window(cx);
    let second = Place::Chat("second".into());
    let of = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name);
    const AROUND: [&str; 5] = ["side-top", "now", "tabs", "tools", "sheet"];
    click("message", cx);
    let around = AROUND.map(|name| of(name, cx));
    let [chats, chat, panel] = ["lists", "main", "panel-box"].map(|name| of(name, cx));
    customize("", cx);
    // The first time it is on all of the window.
    assert_eq!((part(cx), at(cx)), (Some("window"), Place::Settings));
    assert!(!shows("chat:first", cx) && !shows("message", cx) && !shows("panel-box", cx));
    assert_eq!(AROUND.map(|name| of(name, cx)), around);
    let [back, list, page, choices] = [
        "settings/back",
        "customize/part/now",
        "customize/stage",
        "customize/column",
    ]
    .map(|name| of(name, cx));
    assert_eq!((back.top(), back.left()), (chats.top(), chats.left()));
    assert!(list.right() < chat.left() && page.left() == chat.left());
    assert!(page.right() <= choices.left() + px(1.) && choices.right() == panel.right());
    assert!(page.size.width > choices.size.width && choices.top() == panel.top());
    click("customize/part/composer", cx);
    assert_eq!(part(cx), Some("composer"));
    click("settings/back", cx);
    assert_eq!((part(cx), at(cx)), (None, second.clone()));
    assert!(shows("chat:first", cx) && !shows("customize", cx));
    cx.simulate_input("Still here");
    settle(cx);
    let told = reads(cx).join("\n");
    assert!(
        told.contains("Still here"),
        "the keyboard is back where it was: {told}"
    );
    // It opens where it was left, and Escape leads back.
    customize("", cx);
    assert_eq!(part(cx), Some("composer"));
    keys("escape", cx);
    assert_eq!((part(cx), at(cx)), (None, second.clone()));
    // So does the button of Settings, which is where it was left as well.
    click("settings", cx);
    assert_eq!(part(cx), Some("composer"));
    click("settings", cx);
    assert_eq!((part(cx), at(cx)), (None, second));
    // Whoever goes somewhere meanwhile is there.
    customize("do", cx);
    keys("ctrl-n", cx);
    assert_eq!((part(cx), at(cx)), (None, Place::NewChat));
}

/// However it is left, its reader is where they were, be that a sub-agent or a page, with the keyboard in the message there:
/// what one goes on writing is never another chat's.
#[gpui_kit::test]
fn it_leads_back_to_where_one_came_from(cx: &mut TestAppContext) {
    let mut first = chat("first", "10:00", json!({}));
    first["messages"][1]["blocks"] = json!([{ "type": "activity", "text": "", "tool": {
        "id": "claude:agents", "name": "Sub-agents", "category": "agent", "revision": 1,
        "status": "running", "agents": [{ "id": "maps", "name": "Old maps", "status": "running",
            "task": "Look at the maps.", "startMs": 10 }] } }]);
    let chats = vec![first, chat("second", "14:00", json!({}))];
    let on = |id: &'static str| Place::Chat(id.into());
    let agent = Place::Agent {
        chat: "first".into(),
        id: "maps".into(),
    };
    let (_, cx) = open(chats_of(chats, json!({})), on("second"), cx);
    cx.simulate_resize(size(px(1500.), px(1000.)));
    // Nobody writes there by a letter pressed anywhere: what has the keyboard has it.
    does("do.anywhere", false, cx);
    let goes = |place: Place, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(place, cx));
        });
        settle(cx);
    };
    let leaves = [
        "escape",
        "ctrl-w",
        "settings/back",
        "settings",
        "close the tab",
    ];
    for way in leaves {
        for from in [on("second"), agent.clone(), Place::Now] {
            goes(from.clone(), cx);
            let writes = place("message", cx).is_some();
            if writes {
                click("message", cx);
                crate::testing::choose_all(cx);
                cx.simulate_input("Before");
                settle(cx);
            }
            customize("row", cx);
            match way {
                "escape" | "ctrl-w" => keys(way, cx),
                "close the tab" => {
                    let tab = cx.update(|_, cx| cx.model().nav.read(cx).tab());
                    click(&format!("close-tab-{tab}"), cx);
                }
                button => click(button, cx),
            }
            assert_eq!(at(cx), from, "by {way}");
            if writes {
                cx.simulate_input(" after");
                settle(cx);
                let text = cx.update(|_, cx| crate::composer::text(cx));
                assert_eq!(text, "Before after", "in {from:?} by {way}");
            }
        }
    }
    // So it is where that is open in a tab that stays, and the chat whose room Settings had there has it again.
    goes(on("first"), cx);
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.toggle_kept(nav.tab(), cx));
    });
    let open = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let tabs = cx.model().nav.read(cx).tabs().iter();
            tabs.map(|tab| tab.place.clone()).collect::<Vec<_>>()
        })
    };
    for way in ["escape", "ctrl-w"] {
        goes(on("second"), cx);
        goes(on("first"), cx);
        customize("row", cx);
        assert_eq!(open(cx), [on("first"), Place::Settings]);
        keys(way, cx);
        assert_eq!(
            (at(cx), open(cx)),
            (on("first"), vec![on("first"), on("second")])
        );
    }
}

/// What a key of the window does to a chat does nothing to the one that was left for it, and the look is changed from
/// anywhere while it shows.
#[gpui_kit::test]
fn the_chat_that_was_left_for_it_is_as_it_was(cx: &mut TestAppContext) {
    let cx = window(cx);
    let second = Place::Chat("second".into());
    let has_panel = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.model().frame.read(cx).panel("second", cx).open)
    };
    let before = has_panel(cx);
    customize("row", cx);
    keys("ctrl-b", cx);
    keys("alt-h", cx);
    keys("ctrl-f", cx);
    assert_eq!((has_panel(cx), at(cx)), (before, Place::Settings));
    assert_eq!(part(cx), Some("row"));
    keys("ctrl-w", cx);
    assert_eq!((part(cx), at(cx)), (None, second.clone()));
    assert!(shows("message", cx), "its tab is still there");
    let finds = |words: &str, cx: &mut VisualTestContext| {
        keys("ctrl-k", cx);
        cx.simulate_input(words);
        settle(cx);
        keys("enter", cx);
    };
    customize("row", cx);
    finds("look: light", cx);
    assert_eq!(
        (part(cx), own(cx).value()["mode"].clone()),
        (Some("row"), json!("light"))
    );
    // It is taken back wherever the keyboard is, but for a field, which takes back what was written in it.
    click("customize/part/row", cx);
    keys("ctrl-z", cx);
    assert_eq!(own(cx).value()["mode"], json!("dark"));
    keys("ctrl-shift-z", cx);
    assert_eq!(own(cx).value()["mode"], json!("light"));
    click("find-setting", cx);
    keys("ctrl-z", cx);
    assert_eq!(own(cx).value()["mode"], json!("light"));
    // A setting that has a name of its own is found with it, in its tab: after the page it is on, where that is found by
    // the same word.
    for (words, goes, on, has) in [
        ("letters and", "enter", "window", "choice/font/Geist"),
        ("shortcuts", "down enter", "do", "key/search"),
        ("theme", "down enter", "window", "theme/sepia"),
    ] {
        keys("ctrl-k", cx);
        cx.simulate_input(words);
        settle(cx);
        keys(goes, cx);
        assert_eq!(part(cx), Some(on), "{words}");
        // The shortcuts stand below all else the window does, and are in sight all the same.
        is_in_sight(has, cx);
    }
    // So is each part of the window by its name, and all of it, from wherever that was left.
    for own in parts::NAMED.iter().rev() {
        keys("ctrl-k", cx);
        let words = match own.id {
            "window" => own.name.to_owned(),
            "do" => format!("Customize its {}", own.name),
            _ => format!("Customize: {}", own.name),
        };
        cx.simulate_input(&words);
        settle(cx);
        keys("enter", cx);
        assert_eq!(part(cx), Some(own.id));
    }
}

/// The parts are found by their names beneath the page they are on, which shows the first of them where it shows none.
#[gpui_kit::test]
fn a_part_is_found_in_the_list(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    let parts = |cx: &mut VisualTestContext| -> Vec<&'static str> {
        let all = parts::NAMED.iter().map(|part| part.id);
        all.filter(|id| shows(&format!("customize/part/{id}"), cx))
            .collect()
    };
    let all = parts(cx).len();
    assert_eq!(all, parts::NAMED.len());
    let seeks = |words: &str, cx: &mut VisualTestContext| {
        click("find-setting", cx);
        keys("ctrl-a", cx);
        cx.simulate_input(words);
        settle(cx);
    };
    seeks("mess", cx);
    assert_eq!(parts(cx), ["messages", "composer"]);
    assert_eq!(part(cx), Some("messages"));
    assert!(shows("setting/look", cx) && !shows("setting/about", cx));
    click("customize/part/composer", cx);
    seeks("message", cx);
    assert_eq!(part(cx), Some("composer"), "one that is meant stays");
    // Another page has none of them, and the one with all of them has them again.
    seeks("chime", cx);
    assert_eq!((parts(cx).len(), part(cx)), (0, None));
    seeks("look", cx);
    assert_eq!((parts(cx).len(), part(cx)), (all, Some("composer")));
    // What is called so itself comes before the page it is on, whatever of that shows: a part, or the tab of one.
    for (words, on, has) in [
        ("behavior", "do", "key/search"),
        ("theme", "window", "theme/nord"),
        ("sidebar", "sidebar", "customize/stage"),
        ("letters", "window", "choice/font/Geist"),
        ("shortcuts", "do", "key/search"),
    ] {
        seeks(words, cx);
        assert_eq!(part(cx), Some(on), "{words}");
        assert!(shows(has, cx), "{words}");
        assert!(shows(&format!("customize/part/{on}"), cx), "{words}");
    }
    is_in_sight("key/search", cx);
    // From another page as well.
    click("find-setting", cx);
    seeks("accounts", cx);
    assert_eq!(part(cx), None);
    seeks("behavior", cx);
    assert!(part(cx) == Some("do") && !shows("setting/about", cx));
    // Escape takes the words away first.
    keys("escape", cx);
    assert!(shows("setting/about", cx) && part(cx) == Some("do"));
    keys("escape", cx);
    assert_eq!((part(cx), at(cx)), (None, Place::Chat("second".into())));
    // Words for something else do not hide what one goes to since, be that from there or after they left.
    for leaves in [true, false] {
        cx.update(|_, cx| frame::go_setting("accounts", cx));
        settle(cx);
        seeks("chime", cx);
        assert!(!shows("setting/look", cx));
        if leaves {
            click("settings/back", cx);
        }
        customize("composer", cx);
        assert!(shows("customize/part/composer", cx) && shows("setting/about", cx));
        keys("escape", cx);
    }
}

/// As narrow as a phone the window has the list or its page. The list stays under the hands of who writes in its field, and
/// the page comes once they are through.
#[gpui_kit::test]
fn on_a_phone_what_is_sought_is_written_to_its_end(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    cx.simulate_resize(size(px(390.), px(760.)));
    settle(cx);
    click("to-list", cx);
    let seeks = |words: &str, cx: &mut VisualTestContext| {
        click("find-setting", cx);
        keys("ctrl-a", cx);
        cx.simulate_input(words);
        settle(cx);
        assert!(shows("settings/list", cx) && !shows("customize/stage", cx));
    };
    for by in ["enter", "a press"] {
        seeks("Message box", cx);
        assert!(shows("customize/part/composer", cx) && !shows("customize/part/messages", cx));
        match by {
            "enter" => keys("enter", cx),
            _ => click("customize/part/composer", cx),
        }
        assert!(shows("customize/stage", cx), "by {by}");
        assert_eq!(part(cx), Some("composer"));
        click("to-list", cx);
    }
    // What nothing is called leads nowhere.
    seeks("Nothing of that name", cx);
    keys("enter", cx);
    assert!(shows("settings/list", cx));
}

/// Whoever has no list at the side has the one of Settings there while they are in it, as wide as a list of theirs was.
#[gpui_kit::test]
fn the_list_of_settings_is_there_without_one_of_chats(cx: &mut TestAppContext) {
    let cx = window(cx);
    let chat = |cx: &mut VisualTestContext| place("main", cx).unwrap().left();
    click("message", cx);
    for kind in ["rail", "hidden"] {
        does("side.kind", kind, cx);
        let before = chat(cx);
        customize("row", cx);
        let list = place("side-box", cx).expect("the list");
        assert_eq!(list.size.width, px(284.), "{kind}");
        assert!(shows("settings/back", cx) && chat(cx) >= list.right());
        // Its edge makes it wider, and never one of prints.
        let edge = place("grip/sidebar", cx).unwrap().center();
        drag(edge, edge - point(px(250.), px(0.)), cx);
        assert_eq!(place("side-box", cx).unwrap().size.width, px(200.));
        assert_eq!(own(cx).value()["side"]["kind"], json!(kind));
        keys("ctrl-z", cx);
        keys("escape", cx);
        assert_eq!(chat(cx), before, "{kind}");
    }
    // The one that lies over the page for a moment is as wide.
    click("to-list", cx);
    assert_eq!(place("sidebar", cx).unwrap().size.width, px(284.));
}

/// A part is customized from where it is, by the other button of the mouse: the message box on its text too.
#[gpui_kit::test]
fn a_part_leads_to_where_it_is_customized(cx: &mut TestAppContext) {
    let cx = window(cx);
    let message = place("message", cx).expect("the message").center();
    let none = Modifiers::default();
    cx.simulate_mouse_move(message, None, none);
    cx.simulate_mouse_down(message, MouseButton::Right, none);
    cx.simulate_mouse_up(message, MouseButton::Right, none);
    settle(cx);
    let told = reads(cx);
    let menu: Vec<_> = told
        .iter()
        .filter(|line| line.starts_with("MenuItem"))
        .collect();
    assert_eq!(menu.last().unwrap().as_str(), "MenuItem Customize this");
    keys("up enter", cx);
    assert_eq!((part(cx), at(cx)), (Some("composer"), Place::Settings));
    keys("escape", cx);
    // A chat of the list.
    let row = place("chat:first", cx).expect("the row").center();
    cx.simulate_mouse_move(row, None, none);
    cx.simulate_mouse_down(row, MouseButton::Right, none);
    cx.simulate_mouse_up(row, MouseButton::Right, none);
    settle(cx);
    click("menu/Customize this", cx);
    assert_eq!(part(cx), Some("row"));
}

/// The choices are as wide as their reader makes them, on this device, and go by the page until then and once their edge is
/// pressed twice.
#[gpui_kit::test]
fn the_choices_are_as_wide_as_they_are_made(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    let wide = |cx: &mut VisualTestContext| place("customize/column", cx).unwrap().size.width;
    let first = wide(cx);
    let edge = place("grip/choices", cx).unwrap().center();
    drag(edge, edge - point(px(120.), px(0.)), cx);
    assert_eq!(wide(cx), first + px(120.));
    let kept = |cx: &mut VisualTestContext| cx.update(|_, cx| left_on(cx.model().device.read(cx)));
    assert_eq!(kept(cx), ("row", Some((first + px(120.)).as_f32())));
    assert!(!cx.update(|_, cx| look::steps(cx).0), "it is no look");
    // No narrower than they can be read, nor so wide that they leave the sample none.
    let edge = place("grip/choices", cx).unwrap().center();
    drag(edge, edge + point(px(900.), px(0.)), cx);
    assert_eq!(wide(cx), px(330.));
    let edge = place("grip/choices", cx).unwrap().center();
    drag(edge, edge - point(px(1400.), px(0.)), cx);
    assert_eq!(place("customize/stage", cx).unwrap().size.width, px(360.));
    let edge = place("grip/choices", cx).unwrap().center();
    for click_count in [1, 2] {
        let none = Modifiers::default();
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: edge,
            button: MouseButton::Left,
            modifiers: none,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: edge,
            button: MouseButton::Left,
            modifiers: none,
            click_count,
        });
        settle(cx);
    }
    assert_eq!((wide(cx), kept(cx)), (first, ("row", None)));
}

/// A whole look goes to another device as text, from below those there are.
#[gpui_kit::test]
fn a_look_goes_as_text(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("window", cx);
    does("corners", "soft", cx);
    wheel("customize/body", 9000., cx);
    click("look-copy", cx);
    let text = cx.update(|_, cx| cx.read_from_clipboard().and_then(|own| own.text()));
    let text = text.expect("the look");
    assert!(text.contains("soft"), "{text}");
    does("corners", "square", cx);
    wheel("customize/body", 9000., cx);
    click("look-paste", cx);
    cx.simulate_input(&text);
    settle(cx);
    click("look-use", cx);
    assert_eq!(own(cx).value()["corners"], json!("soft"));
    // No other part is one.
    customize("row", cx);
    assert!(!shows("look-copy", cx));
}

/// The chats of a sample are nobody's: nothing in it can be pressed or is read aloud, and the app's own chats are
/// nowhere in it.
#[gpui_kit::test]
fn a_sample_is_there_to_be_looked_at(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    let all = texts_in("customize/window", cx);
    assert!(
        all.iter().any(|text| text.starts_with("Larger hours")),
        "{all:?}"
    );
    assert!(
        !all.iter().any(|text| text.starts_with("Second")),
        "{all:?}"
    );
    let told = reads(cx).join("\n");
    assert!(!told.contains("Larger hours"), "{told}");
    assert!(
        told.contains("The window") && told.contains("Finish one"),
        "{told}"
    );
    // A press in it does nothing.
    let at = place("customize/window", cx).unwrap();
    cx.simulate_click(at.center(), Modifiers::default());
    settle(cx);
    assert_eq!(part(cx), Some("row"));
}

#[gpui_kit::test]
fn a_template_shows_under_the_pointer_and_stays_once_it_is_pressed(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    let first = own(cx);
    assert!(says("customize/window", "14m ago", cx));
    point_at("template/row/quiet", cx);
    assert!(!says("customize/window", "14m ago", cx), "it has no tags");
    assert_eq!(own(cx), first, "nothing was chosen");
    point_at("customize/part/row", cx);
    assert!(says("customize/window", "14m ago", cx));
    // With the keyboard as well.
    click("tab/Templates", cx);
    keys("tab tab tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("template/row/quiet"));
    assert!(!says("customize/window", "14m ago", cx));
    keys("enter", cx);
    let chosen = own(cx);
    assert!(chosen.row.way.mark.is_empty() && chosen.corners == first.corners);
    point_at("customize/part/row", cx);
    assert!(
        !says("customize/window", "14m ago", cx),
        "the sample keeps it"
    );
    click("customize/undo", cx);
    assert_eq!(own(cx), first);
    click("customize/redo", cx);
    assert_eq!(own(cx), chosen);
    click("customize/restore", cx);
    assert_eq!(own(cx), first);
}

#[gpui_kit::test]
fn what_one_made_of_a_part_is_kept_as_a_template(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    assert!(!shows("customize/keep", cx), "it is one of them");
    does("limits", "bars", cx);
    click("customize/keep", cx);
    let kept = |cx: &mut VisualTestContext| {
        let all = cx.update(|_, cx| look::templates(cx));
        all.iter()
            .map(|own| (own.part.clone(), own.name.clone(), own.set.clone()))
            .collect::<Vec<_>>()
    };
    let mine = |name: &str| {
        (
            "composer".to_owned(),
            name.to_owned(),
            json!({"limits": "bars"}),
        )
    };
    assert_eq!(kept(cx), [mine("Mine")]);
    assert!(!shows("customize/keep", cx), "it is on");
    // Another name for it at once, or later from its menu.
    click("toast-way", cx);
    keys("ctrl-a", cx);
    cx.simulate_input("My box");
    settle(cx);
    click("name/yes", cx);
    assert_eq!(kept(cx), [mine("My box")]);
    let id = cx.update(|_, cx| look::templates(cx)[0].id.clone());
    let card = format!("template/composer/{id}");
    assert!(shows(&card, cx));
    // Another part has none of it.
    click("customize/part/header", cx);
    assert!(!shows(&card, cx));
    click("customize/part/composer", cx);
    click("template/composer/tall", cx);
    assert_eq!(own(cx).limits, Limits::Line);
    reach(&card, cx);
    click(&card, cx);
    assert_eq!(own(cx).limits, Limits::Bars);
    point_at(&card, cx);
    click(&format!("{card}/delete"), cx);
    assert!(kept(cx).is_empty() && own(cx).limits == Limits::Bars);
    click("toast-way", cx);
    assert_eq!(kept(cx), [mine("My box")]);
}

/// What one can do with a template of their own shows on it with the pointer, before which none of it takes a press, and
/// a menu has the same, which the keyboard opens too.
#[gpui_kit::test]
fn a_template_of_ones_own_gets_another_name_and_goes(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    does("limits", "bars", cx);
    click("customize/keep", cx);
    let names = |cx: &mut VisualTestContext| -> Vec<String> {
        let all = cx.update(|_, cx| look::templates(cx));
        all.iter().map(|own| own.name.clone()).collect()
    };
    let id = cx.update(|_, cx| look::templates(cx)[0].id.clone());
    let card = format!("template/composer/{id}");
    does("limits", "ring", cx);
    reach(&card, cx);
    let at = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name).center();
    for way in ["delete", "rename"] {
        point_at("customize/part/composer", cx);
        let hidden = at(&format!("{card}/{way}"), cx);
        cx.simulate_click(hidden, Modifiers::default());
        settle(cx);
        assert_eq!(names(cx), ["Mine"], "nobody saw it: {way}");
        assert!(!shows("name/yes", cx));
    }
    let named = |to: &str, cx: &mut VisualTestContext| {
        keys("ctrl-a", cx);
        cx.simulate_input(to);
        settle(cx);
        click("name/yes", cx);
        assert_eq!(names(cx), [to]);
    };
    point_at(&card, cx);
    click(&format!("{card}/rename"), cx);
    named("By its pencil", cx);
    let menu = |cx: &mut VisualTestContext| {
        ["Rename", "Delete"].map(|name| shows(&format!("menu/{name}"), cx))
    };
    let on = at(&card, cx);
    cx.simulate_mouse_down(on, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(on, MouseButton::Right, Modifiers::default());
    settle(cx);
    assert_eq!(menu(cx), [true; 2]);
    click("menu/Rename", cx);
    named("By its menu", cx);
    // From the keyboard, which is on the card.
    click(&card, cx);
    for keys_of_menu in ["shift-f10", "menu"] {
        keys(keys_of_menu, cx);
        assert_eq!(menu(cx), [true; 2], "{keys_of_menu}");
        keys("escape", cx);
        assert_eq!(focused(cx).as_deref(), Some(card.as_str()));
        assert_eq!(part(cx), Some("composer"), "that closed the menu alone");
    }
    keys("f2", cx);
    named("By its key", cx);
    // One of the app's own has nothing of that.
    reach("template/composer/card", cx);
    click("template/composer/card", cx);
    keys("shift-f10", cx);
    assert_eq!(menu(cx), [false; 2]);
    assert!(!shows("template/composer/card/delete", cx));
}

/// One deletion after another leaves a way back to each, also once the line that told of it has gone.
#[gpui_kit::test]
fn every_template_that_was_deleted_can_come_back(cx: &mut TestAppContext) {
    let cx = window(cx);
    let names = |part: &str, cx: &mut VisualTestContext| -> Vec<String> {
        cx.update(|_, cx| match part {
            "window" => look::mine(cx).iter().map(|own| own.name.clone()).collect(),
            _ => (look::templates(cx).iter())
                .map(|own| own.name.clone())
                .collect(),
        })
    };
    for part in ["composer", "window"] {
        customize(part, cx);
        for to in ["bars", "ring"] {
            does("limits", to, cx);
            click("customize/keep", cx);
        }
        let ids: Vec<String> = cx.update(|_, cx| match part {
            "window" => look::mine(cx).iter().map(|own| own.id.clone()).collect(),
            _ => (look::templates(cx).iter())
                .map(|own| own.id.clone())
                .collect(),
        });
        for id in &ids {
            cx.update(|_, cx| templates::forget(part, id, cx));
            settle(cx);
        }
        assert!(names(part, cx).is_empty());
        click("toast-way", cx);
        assert_eq!(names(part, cx), ["Mine 2"]);
        click("customize/undo", cx);
        assert_eq!(names(part, cx), ["Mine", "Mine 2"]);
        click("customize/redo", cx);
        assert_eq!(names(part, cx), ["Mine 2"]);
        click("customize/undo", cx);
        assert_eq!(names(part, cx), ["Mine", "Mine 2"]);
    }
}

/// The line that tells of a deletion goes as that is undone in another way: it has nothing to take back any more.
#[gpui_kit::test]
fn a_line_goes_once_what_it_tells_of_was_undone(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    does("limits", "bars", cx);
    click("customize/keep", cx);
    let names = |cx: &mut VisualTestContext| cx.update(|_, cx| look::templates(cx).len());
    let id = cx.update(|_, cx| look::templates(cx)[0].id.clone());
    cx.update(|_, cx| templates::forget("composer", &id, cx));
    settle(cx);
    assert!(shows("toast-way", cx) && names(cx) == 0);
    click("customize/undo", cx);
    assert!(!shows("toast-way", cx) && names(cx) == 1);
    // Another Undo has yet to come, which the line would have done again.
    click("customize/undo", cx);
    assert!(!shows("toast-way", cx) && names(cx) == 0);
    // It is deleted again.
    click("customize/redo", cx);
    click("customize/redo", cx);
    assert!(shows("toast-way", cx) && names(cx) == 0);
    click("toast-way", cx);
    assert_eq!(names(cx), 1);
}

/// What has nothing to do is no stop of the keyboard, and a press that changes nothing takes no way on away.
#[gpui_kit::test]
fn what_changes_nothing_leaves_what_can_be_done_again(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    let off = |cx: &mut VisualTestContext| -> Vec<String> {
        let all = crate::testing::disabled(cx).into_iter();
        let mut all: Vec<String> = all
            .filter(|line| {
                ["Undo", "Redo", "As it was"]
                    .iter()
                    .any(|own| line.contains(own))
            })
            .collect();
        all.sort();
        all
    };
    let all = ["Button As it was", "Button Redo", "Button Undo"];
    assert_eq!(off(cx), all);
    click("template/row/quiet", cx);
    assert_eq!(off(cx), all[1..2]);
    click("customize/undo", cx);
    assert_eq!(off(cx), [all[0], all[2]]);
    // It is on already.
    click("template/row/studio", cx);
    assert_eq!(off(cx), [all[0], all[2]]);
    // Tab passes by what cannot be used.
    click("tab/Templates", cx);
    for _ in 0..6 {
        keys("shift-tab", cx);
        assert_ne!(focused(cx).as_deref(), Some("customize/restore"));
    }
    click("customize/redo", cx);
    assert!(own(cx).row.way.mark.is_empty());
}

/// Undo of a deletion brings back that template alone, where it stood: what was done to the others since stays.
#[gpui_kit::test]
fn what_comes_back_is_what_was_deleted(cx: &mut TestAppContext) {
    let cx = window(cx);
    let names = |part: &str, cx: &mut VisualTestContext| -> Vec<String> {
        cx.update(|_, cx| match part {
            "window" => look::mine(cx).iter().map(|own| own.name.clone()).collect(),
            _ => (look::templates(cx).iter())
                .map(|own| own.name.clone())
                .collect(),
        })
    };
    for part in ["composer", "window"] {
        customize(part, cx);
        for to in ["bars", "ring"] {
            does("limits", to, cx);
            click("customize/keep", cx);
        }
        assert_eq!(names(part, cx), ["Mine", "Mine 2"]);
        let ids: Vec<String> = cx.update(|_, cx| match part {
            "window" => look::mine(cx).iter().map(|own| own.id.clone()).collect(),
            _ => (look::templates(cx).iter())
                .map(|own| own.id.clone())
                .collect(),
        });
        cx.update(|window, cx| {
            templates::forget(part, &ids[0], cx);
            templates::rename(part, &ids[1], window, cx);
        });
        settle(cx);
        keys("ctrl-a", cx);
        cx.simulate_input("Another");
        settle(cx);
        click("name/yes", cx);
        assert_eq!(names(part, cx), ["Another"]);
        click("toast-way", cx);
        assert_eq!(names(part, cx), ["Mine", "Another"]);
    }
}

/// What is held as its reader leaves, or as another part shows, is let go of there: the press that ends later changes
/// nothing of what lies beneath the pointer by then.
#[gpui_kit::test]
fn a_drag_ends_with_what_it_is_of(cx: &mut TestAppContext) {
    let cx = window(cx);
    let none = Modifiers::default();
    let holds = |from: &str, to: &str, cx: &mut VisualTestContext| {
        let [from, to] = [from, to].map(|name| place(name, cx).expect(name).center());
        cx.simulate_mouse_move(from, None, none);
        cx.simulate_mouse_down(from, MouseButton::Left, none);
        settle(cx);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), none);
        settle(cx);
        to
    };
    customize("header", cx);
    click("tab/Choices", cx);
    let before = own(cx);
    for leaves in ["escape", "another part"] {
        customize("header", cx);
        let at = holds("chip/head/more", "chip/head/pr", cx);
        match leaves {
            "escape" => keys("escape", cx),
            _ => customize("composer", cx),
        }
        customize("composer", cx);
        cx.simulate_mouse_up(at, MouseButton::Left, none);
        settle(cx);
        assert_eq!(own(cx), before, "{leaves}");
        customize("header", cx);
        cx.simulate_mouse_move(at + point(px(40.), px(0.)), None, none);
        cx.simulate_mouse_up(at, MouseButton::Left, none);
        settle(cx);
        assert_eq!(own(cx), before, "{leaves}, and back");
    }
    // An entry of a list is let go of as well.
    customize("panel", cx);
    let at = holds("order/tabs/work/move", "order/tabs/results/move", cx);
    keys("escape", cx);
    customize("panel", cx);
    cx.simulate_mouse_up(at, MouseButton::Left, none);
    settle(cx);
    assert_eq!(own(cx), before);
}

/// A key holds nothing down: with one the original shows until it is pressed again, or whoever pressed goes on.
#[gpui_kit::test]
fn the_original_shows_by_the_keyboard_too(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    click("template/row/quiet", cx);
    click("customize/undo", cx);
    click("customize/redo", cx);
    keys("tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("customize/original"));
    let is_original = |cx: &mut VisualTestContext| says("customize/window", "14m ago", cx);
    assert!(!is_original(cx));
    keys("enter", cx);
    assert!(is_original(cx));
    keys("enter", cx);
    assert!(!is_original(cx));
    keys("space", cx);
    assert!(is_original(cx));
    keys("tab", cx);
    assert!(!is_original(cx), "it goes with the keyboard");
}

/// A template that takes the part away has none of it in the light, and what one looks at is the whole window.
#[gpui_kit::test]
fn a_part_that_is_taken_away_is_not_looked_at(cx: &mut TestAppContext) {
    let cx = window(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    customize("tabs", cx);
    let percent = |cx: &mut VisualTestContext| -> String {
        let texts = texts_in("customize/tools", cx).into_iter();
        texts.filter(|text| text.ends_with(" %")).collect()
    };
    let tabs = percent(cx);
    customize("window", cx);
    let whole = percent(cx);
    assert_ne!(tabs, whole);
    customize("tabs", cx);
    point_at("template/tabs/none", cx);
    assert_eq!(percent(cx), whole);
    point_at("customize/part/tabs", cx);
    assert_eq!(percent(cx), tabs);
    click("template/tabs/none", cx);
    assert_eq!(percent(cx), whole);
    click("template/tabs/tabs", cx);
    assert_eq!(percent(cx), tabs);
}

#[gpui_kit::test]
fn the_original_shows_while_its_button_is_held(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    click("template/row/quiet", cx);
    point_at("customize/part/row", cx);
    let chosen = own(cx);
    let holds = place("customize/original", cx).unwrap().center();
    cx.simulate_mouse_move(holds, None, Modifiers::default());
    cx.simulate_mouse_down(holds, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert!(says("customize/window", "14m ago", cx));
    assert_eq!(own(cx), chosen);
    cx.simulate_mouse_up(holds, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert!(!says("customize/window", "14m ago", cx));
}

/// Where a text of the sample lies, and how high its letters are.
fn text(says: &str, cx: &mut VisualTestContext) -> gpui_kit::Bounds<Pixels> {
    let within = place("customize/window", cx).unwrap();
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let mut texts = texts.filter(|(text, at)| text == says && within.contains(&at.center()));
    texts
        .next()
        .unwrap_or_else(|| panic!("nothing says {says}"))
        .1
}

#[gpui_kit::test]
fn the_window_is_zoomed_dragged_and_centered(cx: &mut TestAppContext) {
    let cx = window(cx);
    // Each comes at once then. How it moves is told by `drawn_tests` and the camera's own tests.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    customize("row", cx);
    let percent = |cx: &mut VisualTestContext| {
        // The window lies beneath them.
        let texts = texts_in("customize/tools", cx).into_iter();
        texts
            .filter(|text| text.ends_with(" %"))
            .collect::<String>()
    };
    let first = text("tidepool", cx);
    assert_eq!(percent(cx), "100 %");
    // The wheel makes it larger where the pointer is, which stays on what it is on.
    let at = first.center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: at,
        delta: gpui_kit::ScrollDelta::Lines(point(0., 3.)),
        ..Default::default()
    });
    settle(cx);
    let larger = text("tidepool", cx);
    assert_eq!(percent(cx), "117 %");
    assert!(
        (larger.center().x - at.x).abs() < px(1.5) && (larger.center().y - at.y).abs() < px(1.5)
    );
    // Dragged it goes with the pointer.
    let floor = place("customize/window", cx).unwrap();
    let from = floor.center();
    drag(from, from + point(px(-60.), px(40.)), cx);
    let moved = text("tidepool", cx);
    assert_eq!((moved.left() - larger.left()).round(), px(-60.));
    assert_eq!((moved.top() - larger.top()).round(), px(40.));
    // Center leads back, and so does another part.
    click("customize/center", cx);
    assert_eq!((text("tidepool", cx), percent(cx)), (first, "100 %".into()));
    click("customize/smaller", cx);
    assert_eq!(percent(cx), "80 %");
    click("customize/part/sidebar", cx);
    assert_eq!(percent(cx), "100 %");
    // The keys do the same.
    click("customize/window", cx);
    keys("+", cx);
    assert_eq!(percent(cx), "125 %");
    keys("0", cx);
    assert_eq!(percent(cx), "100 %");
    let before = text("tidepool", cx);
    keys("down", cx);
    assert_eq!(
        (text("tidepool", cx).top() - before.top()).round(),
        px(-60.)
    );
    // By itself the part has nothing of that.
    click("customize/view/Focused", cx);
    assert!(!shows("customize/window", cx) && !shows("customize/tools", cx));
}

#[gpui_kit::test]
fn a_chat_of_the_sample_finishes_and_asks(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    click("customize/view/Focused", cx);
    assert!(!says("customize/stage", "now", cx));
    click("customize/plays/false", cx);
    let all = texts_in("customize/stage", cx);
    assert!(says("customize/stage", "now", cx), "{all:?}");
    click("customize/plays/true", cx);
    let now = texts_in("customize/stage", cx)
        .into_iter()
        .filter(|text| text == "now");
    assert_eq!(now.count(), 2);
    // Another time it begins anew.
    click("settings/back", cx);
    customize("row", cx);
    assert!(!says("customize/stage", "now", cx));
    // However long its reader was at something that shows none of them, one that asks does so now.
    click("customize/part/do", cx);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(200));
    settle(cx);
    // Pressed at once, before another second has them all go on.
    for name in ["customize/part/row", "customize/plays/true"] {
        let at = place(name, cx).unwrap().center();
        cx.simulate_click(at, Modifiers::default());
    }
    settle(cx);
    let all = texts_in("customize/stage", cx);
    assert!(says("customize/stage", "now", cx), "{all:?}");
}

#[gpui_kit::test]
fn any_number_of_ways_are_on_at_once(cx: &mut TestAppContext) {
    use look::ways::{AtWork, Hue, Light, Mark, Read};
    let cx = window(cx);
    customize("row", cx);
    click("tab/Choices", cx);
    click("choice/row.way.work/faded", cx);
    click("choice/row.way.work/sweep", cx);
    assert_eq!(
        own(cx).row.way.work,
        [AtWork::Grey, AtWork::Tint, AtWork::Faded]
    );
    click("tab/Finished", cx);
    click("choice/row.way.mark/says", cx);
    assert_eq!(own(cx).row.way.mark, [Mark::Tag, Mark::Says, Mark::Badge]);
    click("tab/Read", cx);
    click("choice/row.way.read/same", cx);
    assert_eq!(
        own(cx).row.way.read,
        Vec::<Read>::new(),
        "none is a choice too"
    );
    click("tab/Light", cx);
    click("choice/row.way.light/halo", cx);
    click("choice/row.way.sides/left", cx);
    assert_eq!(own(cx).row.way.light, [Light::Strip, Light::Halo]);
    assert_eq!(own(cx).row.way.sides.len(), 2);
    let reach = place("choice/row.way.reach", cx).unwrap();
    drag(reach.center(), point(reach.right(), reach.center().y), cx);
    assert_eq!(own(cx).row.way.reach, 100.);
    click("tab/Colors", cx);
    click("choice/row.way.colors/Teal and violet", cx);
    assert_eq!(own(cx).row.way.colors.work, Hue::Teal);
    let set = |cx: &mut VisualTestContext| {
        let sets = crate::testing::pressed(cx).into_iter();
        let mut sets = sets.filter(|name| look::ways::SETS.iter().any(|own| own.name == name));
        sets.next()
    };
    assert_eq!(set(cx).as_deref(), Some("Teal and violet"));
    click("choice/read/pink", cx);
    assert_eq!(own(cx).row.way.colors.read, Some(Hue::Pink));
    assert_eq!(set(cx), None, "a press on it would take that color away");
    // It keeps that, whatever what is finished comes to.
    click("choice/finished/pink", cx);
    click("choice/finished/violet", cx);
    assert_eq!(own(cx).row.way.colors.read, Some(Hue::Pink));
    click("choice/read/violet", cx);
    assert_eq!(
        own(cx).row.way.colors.read,
        None,
        "it goes with what is finished"
    );
    // So do names at work, and the light over them, with what works.
    let names = |cx: &mut VisualTestContext| {
        let colors = own(cx).row.way.colors;
        (colors.name, colors.sweep)
    };
    click("choice/name at work/mint", cx);
    click("choice/moving light/aqua", cx);
    assert_eq!(names(cx), (Some(Hue::Mint), Some(Hue::Aqua)));
    click("choice/name at work/teal", cx);
    click("choice/moving light/teal", cx);
    assert_eq!(names(cx), (None, None));
}

#[gpui_kit::test]
fn the_buttons_of_a_bar_are_chips_to_press_and_to_drag(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    click("tab/Choices", cx);
    assert_eq!(own(cx).tools, ["plus", "templates"]);
    let mode = place("chip/tools/mode", cx).unwrap();
    click("chip/tools/mode", cx);
    assert_eq!(own(cx).tools, ["plus", "templates", "mode"]);
    assert_eq!(
        place("chip/tools/mode", cx),
        Some(mode),
        "it stays under the pointer"
    );
    let plus = place("chip/tools/plus", cx).unwrap();
    drag(mode.center(), plus.center(), cx);
    assert_eq!(own(cx).tools, ["mode", "plus", "templates"]);
    click("chip/tools/plus", cx);
    assert_eq!(own(cx).tools, ["mode", "templates"]);
    click("customize/undo", cx);
    click("customize/undo", cx);
    assert_eq!(
        own(cx).tools,
        ["plus", "templates", "mode"],
        "a drag is one step"
    );
    // With the keys too, and the foot has room to put between its buttons.
    click("chip/tools/plus", cx);
    click("chip/tools/plus", cx);
    keys("alt-right", cx);
    assert_eq!(own(cx).tools, ["templates", "plus", "mode"]);
    click("customize/part/footer", cx);
    click("chip/foot/gap", cx);
    click("chip/foot/gauge", cx);
    assert_eq!(own(cx).foot, ["meters", "usage", "gauge", "settings"]);
}

/// The samples of the templates and the choices are drawn once each, one with every frame, or once more by the rules
/// of its own widths, and none of them again as the pointer goes over one, or as another part of the look changes.
#[gpui_kit::test]
fn what_is_drawn_small_is_drawn_once(cx: &mut TestAppContext) {
    let cx = window(cx);
    let count = |cx: &mut VisualTestContext| {
        settle(cx);
        ui::drawn()
            .get("customize/shot")
            .copied()
            .unwrap_or_default()
    };
    ui::drawn();
    customize("window", cx);
    let all = |of: usize| of..=of * 2;
    assert!(all(look::arranged::LOOKS.len()).contains(&count(cx)));
    point_at("template/window/pixels", cx);
    assert_eq!(count(cx), 0);
    click("customize/part/messages", cx);
    assert!(all(5).contains(&count(cx)), "each template of it");
    // While assistive technology is told where everything is, as here, nothing slides (`drawn_tests`).
    reach("template/messages/book", cx);
    count(cx);
    click("template/messages/book", cx);
    assert_eq!(count(cx), 0, "they look the same, whichever is on");
    does("chat.mine", "bubble", cx);
    assert_eq!(count(cx), 0, "what is part of them is their own");
    does("corners", "square", cx);
    assert!(all(5).contains(&count(cx)));
}

/// A page with no room for both has the choices below the sample, and a window as narrow as a phone the list or the page.
#[gpui_kit::test]
fn on_a_narrow_page_its_choices_stand_below(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    let of = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name);
    let (stage, column) = (of("customize/stage", cx), of("customize/column", cx));
    assert!(stage.right() <= column.left() + px(1.));
    for (wide, high) in [(980., 800.), (760., 800.), (640., 700.), (390., 760.)] {
        cx.simulate_resize(size(px(wide), px(high)));
        settle(cx);
        let (stage, column) = (of("customize/stage", cx), of("customize/column", cx));
        assert!(
            stage.bottom() <= column.top() + px(1.),
            "{stage:?} {column:?} at {wide}"
        );
        for own in [stage, column, of("customize/head", cx)] {
            assert!(
                own.right() <= px(wide) && own.bottom() <= px(high),
                "{own:?} in {wide}"
            );
        }
        assert!(stage.size.height > px(200.) && column.size.height > px(200.));
    }
    assert!(!shows("settings/list", cx) && !shows("sidebar", cx));
    click("to-list", cx);
    assert!(shows("customize/part/row", cx) && !shows("customize/stage", cx));
    click("customize/part/row", cx);
    assert!(shows("customize/stage", cx) && !shows("sidebar", cx));
    assert_eq!(part(cx), Some("row"));
    // Back from there are the chats, whose list had its place.
    click("to-list", cx);
    click("settings/back", cx);
    assert!(shows("chat:first", cx) && !shows("message", cx));
    assert_eq!(at(cx), Place::Chat("second".into()));
}

/// A wide window that is too low for the sample beside its choices has them below it as well, and nothing around a list
/// takes all of its room there.
#[gpui_kit::test]
fn in_a_low_window_the_sample_has_its_room(cx: &mut TestAppContext) {
    let cx = window(cx);
    let of = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name);
    customize("row", cx);
    click("customize/view/Focused", cx);
    for (wide, high) in [(1500., 300.), (1080., 213.), (1080., 256.), (900., 213.)] {
        cx.simulate_resize(size(px(wide), px(high)));
        settle(cx);
        let (stage, column) = (of("customize/stage", cx), of("customize/column", cx));
        let beside = column.left() >= stage.right() - px(1.);
        assert_eq!(beside, high >= 300., "{wide} by {high}");
        assert!(
            stage.size.height >= px(160.),
            "{stage:?} in {wide} by {high}"
        );
    }
    click("customize/view/Window", cx);
    cx.simulate_resize(size(px(1500.), px(1000.)));
    does("foot", json!(["meters", "gap", "settings"]), cx);
    does("meters", "bars", cx);
    let high = of("resources-meters", cx).size.height;
    for text in [13, 17] {
        does("text", text, cx);
        cx.simulate_resize(size(px(640.), px(213.)));
        settle(cx);
        let (list, foot) = (of("settings/list", cx), of("tools", cx));
        let entry = of("setting/accounts", cx).size.height;
        assert!(list.size.height > entry, "{list:?} with {text}");
        assert!(
            list.bottom() <= foot.top() + px(1.),
            "{list:?} over {foot:?}"
        );
        cx.simulate_resize(size(px(1500.), px(1000.)));
        settle(cx);
    }
    does("text", 13, cx);
    assert_eq!(
        of("resources-meters", cx).size.height,
        high,
        "they are whole again"
    );
}

/// What is about a part can be wider than a narrow page in the largest letters there are: what the keyboard comes to there
/// is in sight. And what the window does has no original to look at.
#[gpui_kit::test]
fn the_row_of_a_narrow_page_goes_sideways(cx: &mut TestAppContext) {
    let cx = window(cx);
    does("font", "OpenDyslexic", cx);
    does("text", 17, cx);
    does("row.time", false, cx);
    customize("row", cx);
    cx.simulate_resize(size(px(280.), px(540.)));
    settle(cx);
    click("customize/view/Window", cx);
    keys("right", cx);
    let own = place("customize/view/Focused", cx).expect("the other one");
    assert!(own.left() >= px(0.) && own.right() <= px(281.), "{own:?}");
    cx.simulate_resize(size(px(1500.), px(1000.)));
    settle(cx);
    assert!(shows("customize/original", cx));
    customize("do", cx);
    assert!(!shows("customize/original", cx) && shows("customize/undo", cx));
}

/// The smallest window at two and a half and at three times its size has room for neither: one goes down from the
/// sample to what there is to choose, by the wheel wherever the pointer is and by the keyboard.
#[gpui_kit::test]
fn in_a_window_too_low_for_both_one_goes_down_to_its_choices(cx: &mut TestAppContext) {
    let cx = window(cx);
    let of = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name);
    // What zooms it stands at its foot, which is out of sight at first, over a sample that tells of shares as well.
    let percent = |cx: &mut VisualTestContext| {
        let all = texts_in("customize/tools", cx);
        all.into_iter().find(|text| text.ends_with(" %")).unwrap()
    };
    // All the way up, after what the column has further up itself.
    let up = |cx: &mut VisualTestContext| {
        for _ in 0..2 {
            crate::wheel::forget_movement();
            wheel("customize/both", -4000., cx);
        }
    };
    for (wide, high) in [(336., 256.), (280., 213.)] {
        customize("row", cx);
        cx.simulate_resize(size(px(wide), px(high)));
        settle(cx);
        for part in ["row", "composer", "header"] {
            customize(part, cx);
            let (stage, column) = (of("customize/stage", cx), of("customize/column", cx));
            let says = format!("{part} in {high}: {stage:?} {column:?}");
            assert!(stage.bottom() <= column.top() + px(1.), "{says}");
            assert_eq!(stage.size.height, px(bench::SAMPLE), "{says}");
            assert!(column.size.height > px(230.), "{says}");
            for own in [stage, column] {
                assert!(own.left() >= px(0.) && own.right() <= px(wide), "{says}");
            }
            let to_foot = (stage.bottom() - px(high)).as_f32();
            wheel("customize/both", to_foot, cx);
            let seen = percent(cx);
            wheel("customize/tools", 8., cx);
            assert_eq!(percent(cx), seen, "it goes down alone");
            let by = stage.top() - of("customize/stage", cx).top();
            assert!((by.as_f32() - to_foot - 8.).abs() <= 1., "{says} by {by}");
            wheel("customize/both", 400., cx);
            let column = of("customize/column", cx);
            assert!(
                (column.bottom() - px(high)).abs() <= px(8.),
                "{says} went to {column:?} in {high}"
            );
            up(cx);
            assert_eq!(of("customize/stage", cx), stage);
        }
        // With Ctrl it zooms there too.
        customize("row", cx);
        let to_foot = (of("customize/stage", cx).bottom() - px(high)).as_f32();
        wheel("customize/both", to_foot, cx);
        let (seen, stage) = (percent(cx), of("customize/stage", cx));
        // Where it shows, above what stands over it.
        let floor = of("customize/window", cx);
        let shows = floor.top().max(of("customize/bar", cx).bottom());
        let position = point(floor.center().x, shows + px(12.));
        cx.simulate_mouse_move(position, None, Modifiers::default());
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., 3.)),
            modifiers: Modifiers::control(),
            ..ScrollEvent::default()
        });
        settle(cx);
        assert_ne!(percent(cx), seen);
        assert_eq!(of("customize/stage", cx), stage);
        // Whatever the keyboard comes to in there is in sight, and what stands above it stays.
        click("customize/center", cx);
        let above = of("customize/bar", cx).bottom();
        let stays = |name: &str| {
            let head = ["undo", "redo", "original", "restore", "keep"];
            let of_head = name
                .strip_prefix("customize/")
                .is_some_and(|name| name.starts_with("view/") || head.contains(&name));
            of_head || ["to-list", "minimize", "maximize", "close"].contains(&name)
        };
        let mut came = Vec::new();
        for _ in 0..40 {
            keys("tab", cx);
            let Some(name) = focused(cx).filter(|name| !stays(name)) else {
                continue;
            };
            let at = of(&name, cx);
            let shows = at.top() >= above - px(1.) || at.size.height > px(high) - above;
            assert!(shows && at.top() < px(high), "{name} in {high}: {at:?}");
            came.push(name);
        }
        for name in [
            "customize/larger",
            "customize/plays/true",
            "template/row/quiet",
        ] {
            assert!(came.iter().any(|own| own == name), "{name}: {came:?}");
        }
        up(cx);
        cx.simulate_resize(size(px(1500.), px(1000.)));
        settle(cx);
    }
}

/// What stands over the sample lies beside or above the other, whole in the stage, however little room there is.
#[gpui_kit::test]
fn nothing_over_the_sample_covers_another(cx: &mut TestAppContext) {
    let cx = window(cx);
    let of = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name);
    let rooms = [
        (1500., 1000.),
        (900., 760.),
        (760., 800.),
        (390., 760.),
        (336., 256.),
        (280., 213.),
    ];
    for (wide, high) in rooms {
        cx.simulate_resize(size(px(wide), px(high)));
        settle(cx);
        for text in [13, 17, 20] {
            does("text", text, cx);
            for part in ["composer", "row", "messages"] {
                customize(part, cx);
                let says = format!("{part} at {wide} with {text}");
                let [tools, plays, stage] =
                    ["customize/tools", "customize/plays", "customize/stage"]
                        .map(|name| of(name, cx));
                assert!(!tools.intersects(&plays), "{says}: {tools:?} {plays:?}");
                let head = of("customize/restore", cx);
                for own in [tools, plays] {
                    let whole = own.left() >= stage.left() && own.right() <= stage.right();
                    assert!(
                        whole && own.top() >= head.bottom() && own.bottom() <= stage.bottom(),
                        "{says}: {own:?} in {stage:?}"
                    );
                }
                // The one that zooms stays at the bottom, whatever stands beside it.
                assert!(stage.bottom() - tools.bottom() < px(20.), "{says}");
            }
            let [original, head] =
                ["customize/original", "customize/head"].map(|name| of(name, cx));
            assert!(
                original.size.width > px(20.) && original.right() <= head.right(),
                "{original:?} in {head:?} at {wide}"
            );
        }
    }
    // Center brings the part back in a small one too.
    cx.simulate_resize(size(px(390.), px(760.)));
    let percent = |cx: &mut VisualTestContext| {
        let all = texts_in("customize/tools", cx);
        all.into_iter().find(|text| text.ends_with(" %")).unwrap()
    };
    customize("composer", cx);
    let first = percent(cx);
    click("customize/larger", cx);
    assert_ne!(percent(cx), first);
    click("customize/center", cx);
    assert_eq!(percent(cx), first);
}

/// Whoever comes back to one of the halves, or to a tab, finds it scrolled as they left it.
#[gpui_kit::test]
fn the_column_is_found_as_it_was_left(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    let top = |name: &str, cx: &mut VisualTestContext| place(name, cx).expect(name).top();
    let first = "template/row/studio";
    let begins = top(first, cx);
    wheel("customize/body", 245., cx);
    let left = top(first, cx);
    assert!(begins - left > px(200.));
    click("tab/Choices", cx);
    let choice = "choice/row.way.work/grey";
    let had = top(choice, cx);
    click("tab/Finished", cx);
    click("tab/At work", cx);
    assert_eq!(top(choice, cx), had);
    click("tab/Templates", cx);
    assert_eq!(top(first, cx), left);
    // Another part begins at its top, and this one is as it was again after it.
    click("customize/part/messages", cx);
    assert!(top("template/messages/to-read", cx) >= begins - px(1.));
    click("customize/part/row", cx);
    assert_eq!(top(first, cx), left);
}

#[gpui_kit::test]
fn lists_are_put_in_order_and_taken_away(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("sidebar", cx);
    click("tab/Choices", cx);
    let word = |cx: &mut VisualTestContext| -> Vec<&'static str> {
        own(cx).lists.iter().map(|list| list.word()).collect()
    };
    let from = place("order/lists/chats/move", cx).unwrap().center();
    let to = place("order/lists/screens", cx).unwrap().center();
    drag(from, point(from.x, to.y), cx);
    assert_eq!(word(cx), ["history", "screens", "chats", "flows"]);
    // With the arrows as well.
    click("order/lists/chats/move", cx);
    keys("up", cx);
    assert_eq!(word(cx)[..2], ["history", "chats"]);
    keys("up", cx);
    assert_eq!(
        word(cx)[..2],
        ["chats", "history"],
        "the keyboard goes with it"
    );
    click("order/lists/flows/shows", cx);
    assert_eq!(word(cx).len(), 3);
    assert!(!says("customize/window", "Workflows", cx));
    click("order/lists/flows/shows", cx);
    assert_eq!(word(cx)[3], "flows");
}

#[gpui_kit::test]
fn a_changed_color_becomes_a_theme_of_ones_own(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("window", cx);
    click("tab/Choices", cx);
    click("theme/nord", cx);
    click("accent/Orange", cx);
    assert_eq!(own(cx).dark.colors["accent"], "#fca864");
    click("theme-keep", cx);
    click("name/yes", cx);
    let mine = cx.update(|_, cx| look::themes(cx));
    assert_eq!((mine.len(), mine[0].name.as_str()), (1, "My Nord"));
    assert_eq!(mine[0].from.as_deref(), Some("nord"));
    assert_eq!(own(cx).dark, look::arranged::Paint::of(mine[0].id.clone()));
    // A color of it is changed by its text, and saved into it.
    click("color/text", cx);
    click("picked/text", cx);
    keys("ctrl-a", cx);
    cx.simulate_input("ffffff");
    settle(cx);
    assert_eq!(own(cx).dark.colors["text"], "#ffffff");
    keys("escape", cx);
    click("color/text/back", cx);
    assert!(own(cx).dark.colors.is_empty());
    click("accent/Teal", cx);
    click("theme-save", cx);
    let mine = cx.update(|_, cx| look::themes(cx));
    assert_eq!(mine[0].colors.accent.hex(), "#5fd3cf");
    // Copied as text it comes back as another.
    click("theme-copy", cx);
    let text = cx
        .read_from_clipboard()
        .and_then(|copied| copied.text())
        .unwrap();
    click("theme-import", cx);
    cx.simulate_input("no theme");
    settle(cx);
    click("look-use", cx);
    assert!(shows("look-bad", cx));
    click("look-text", cx);
    keys("ctrl-a", cx);
    cx.simulate_input(&text.replace('\n', " "));
    settle(cx);
    click("look-use", cx);
    let mine = cx.update(|_, cx| look::themes(cx));
    assert_eq!(
        mine.iter().map(|own| own.name.as_str()).collect::<Vec<_>>(),
        ["My Nord", "My Nord 2"]
    );
    // One that is deleted can come back, and what showed it shows the app's own.
    let id = mine[1].id.clone();
    let card = place(&format!("theme/{id}"), cx).unwrap().center();
    cx.simulate_mouse_move(card, None, Modifiers::default());
    settle(cx);
    click(&format!("theme/{id}/delete"), cx);
    assert_eq!(cx.update(|_, cx| look::themes(cx).len()), 1);
    assert_eq!(own(cx).dark.theme, "leaf-dark");
    click("toast-way", cx);
    assert_eq!(own(cx).dark.theme, id);
}

/// What was changed of a theme and not saved yet goes with it as it is deleted, and comes back with it, also where
/// something else of the look was changed meanwhile. Whoever chose another theme since keeps that.
#[gpui_kit::test]
fn a_deleted_theme_comes_back_with_the_colors_nobody_saved(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("window", cx);
    click("tab/Choices", cx);
    click("theme/nord", cx);
    click("accent/Orange", cx);
    click("theme-keep", cx);
    click("name/yes", cx);
    let id = cx.update(|_, cx| look::themes(cx)[0].id.clone());
    let card = format!("theme/{id}");
    click("accent/Teal", cx);
    let changed = own(cx).dark.clone();
    assert_eq!(
        (changed.theme.as_str(), changed.colors.len()),
        (id.as_str(), 1)
    );
    let gone = look::arranged::Paint::of("leaf-dark");
    for since in ["nothing", "corners", "theme"] {
        // Nobody sees the button before the pointer is there, nor can they press it.
        point_at("customize/part/window", cx);
        let hidden = place(&format!("{card}/delete"), cx).unwrap().center();
        cx.simulate_click(hidden, Modifiers::default());
        settle(cx);
        assert_eq!(cx.update(|_, cx| look::themes(cx).len()), 1);
        cx.update(|_, cx| look::change(cx, |own| own.dark = changed.clone()));
        settle(cx);
        point_at(&card, cx);
        click(&format!("{card}/delete"), cx);
        assert_eq!(own(cx).dark, gone);
        match since {
            "corners" => does("corners", "soft", cx),
            "theme" => cx.update(|_, cx| look::set("dark.theme", json!("nord"), cx)),
            _ => {}
        }
        click("toast-way", cx);
        assert_eq!(cx.update(|_, cx| look::themes(cx).len()), 1);
        match since {
            "theme" => assert_eq!(own(cx).dark, look::arranged::Paint::of("nord")),
            _ => assert_eq!(own(cx).dark, changed, "{since}"),
        }
    }
    assert_eq!(own(cx).corners, look::arranged::Corners::Soft);
}

/// A theme that is saved anew is another one, though the look names the same: what is drawn in it is drawn again.
#[gpui_kit::test]
fn a_theme_that_is_saved_anew_shows_at_once(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("window", cx);
    click("tab/Choices", cx);
    click("theme/nord", cx);
    click("accent/Orange", cx);
    click("theme-keep", cx);
    click("name/yes", cx);
    let accent = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let own = look::chosen(cx);
            let worn = [samples::Worn::of(&own, cx), samples::Worn::of_own(&own, cx)];
            assert!(own.dark.colors.is_empty());
            assert_eq!(worn[0].number, worn[1].number);
            worn[0].number
        })
    };
    let before = accent(cx);
    click("accent/Teal", cx);
    click("theme-save", cx);
    assert_ne!(accent(cx), before);
}

/// What is dragged further after a key took it back is a step as well: nothing one did is without a way back.
#[gpui_kit::test]
fn a_drag_that_is_taken_back_on_its_way_goes_on_as_another(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("row", cx);
    click("tab/Choices", cx);
    click("tab/Light", cx);
    let (first, none) = (own(cx).row.way.power, Modifiers::default());
    let slider = place("choice/row.way.power", cx).expect("the slider");
    let at = |share: f32| point(slider.left() + slider.size.width * share, slider.center().y);
    cx.simulate_mouse_move(at(0.5), None, none);
    cx.simulate_mouse_down(at(0.5), MouseButton::Left, none);
    let to = |share: f32, cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(at(share), Some(MouseButton::Left), none);
        settle(cx);
        own(cx).row.way.power
    };
    assert_ne!(to(0.95, cx), first);
    keys("ctrl-z", cx);
    assert_eq!(own(cx).row.way.power, first);
    let further = to(0.05, cx);
    assert_ne!(further, first);
    cx.simulate_mouse_up(at(0.05), MouseButton::Left, none);
    settle(cx);
    assert_eq!(own(cx).row.way.power, further);
    keys("ctrl-z", cx);
    assert_eq!(own(cx).row.way.power, first);
}

#[gpui_kit::test]
fn a_slider_is_dragged_and_stepped_as_one_change(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("window", cx);
    click("tab/Choices", cx);
    click("tab/Letters", cx);
    let slider = place("choice/text", cx).unwrap();
    let at = |share: f32| {
        point(
            slider.left() + px(8.) + (slider.size.width - px(16.)) * share,
            slider.center().y,
        )
    };
    drag(at(0.3), at(1.), cx);
    assert_eq!(own(cx).text, 17.);
    click("customize/undo", cx);
    assert_eq!(own(cx).text, 13., "the whole drag is one step");
    click("choice/font/Inter", cx);
    assert_eq!(
        (own(cx).font.as_str(), own(cx).chat_letters()),
        ("Inter", "Inter")
    );
}

#[gpui_kit::test]
fn a_key_is_pressed_anew(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("do", cx);
    wheel("customize/body", 9000., cx);
    click("key/away", cx);
    keys("ctrl-j", cx);
    assert_eq!(own(cx).keys["away"], "Ctrl J");
    // Another that has the same says so, and Escape leaves it as it is.
    click("key/needs", cx);
    keys("ctrl-j", cx);
    let told = reads(cx).join("\n");
    assert!(told.contains("also Move to history"), "{told}");
    click("key/needs", cx);
    keys("escape", cx);
    assert_eq!(own(cx).keys["needs"], "Ctrl J");
    assert!(shows("customize", cx));
    click("key/needs/back", cx);
    assert!(!own(cx).keys.contains_key("needs"));
    // A press elsewhere waits no more.
    click("key/new", cx);
    click("key/find", cx);
    keys("ctrl-g", cx);
    assert_eq!(own(cx).keys.get("new"), None);
    assert_eq!(own(cx).keys["find"], "Ctrl G");
    // What the app itself has a key for is told as well, and done only where nothing waits for it.
    cx.update(|_, cx| crate::window::bind_keys(cx));
    click("key/find", cx);
    keys("ctrl-=", cx);
    assert_eq!(
        (own(cx).keys["find"].as_str(), own(cx).zoom),
        ("Ctrl =", 1.)
    );
    keys("ctrl-+", cx);
    assert_eq!(
        (own(cx).keys["find"].as_str(), own(cx).zoom),
        ("Ctrl =", 1.1)
    );
    // Once it has its own again, the app does by that key what it did.
    let zoomed = |to: f64, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::change(cx, |own| own.zoom = to));
        settle(cx);
    };
    zoomed(1., cx);
    click("key/find/back", cx);
    keys("ctrl-=", cx);
    assert_eq!((own(cx).keys.get("find"), own(cx).zoom), (None, 1.1));
    zoomed(1., cx);
    // One that waits for a key goes with the page, and the next key is the window's again.
    click("key/find", cx);
    cx.update(|_, cx| frame::leave_settings(cx));
    settle(cx);
    keys("ctrl-+", cx);
    assert_eq!((own(cx).keys.get("find"), own(cx).zoom), (None, 1.1));
}

/// A Mac has Control beside Command, which is what Ctrl is elsewhere. And the system has the keys with that of
/// Windows.
#[test]
fn a_key_is_told_with_all_that_is_held() {
    use crate::frame::keys::said;
    let press = |modifiers: Modifiers| {
        said(&gpui_kit::Keystroke {
            modifiers,
            key: "l".to_owned(),
            key_char: None,
        })
    };
    let of = |control: bool, platform: bool| Modifiers {
        control,
        platform,
        shift: true,
        ..Modifiers::default()
    };
    if !cfg!(target_os = "macos") {
        assert_eq!(press(of(true, false)).as_deref(), Some("Ctrl Shift L"));
        assert_eq!(press(of(false, true)), None);
    }
    frame::AS_ON_A_MAC.set(true);
    assert_eq!(press(of(true, false)).as_deref(), Some("Control Shift L"));
    assert_eq!(press(of(false, true)).as_deref(), Some("Ctrl Shift L"));
    let both = press(of(true, true));
    assert_eq!(both.as_deref(), Some("Control Ctrl Shift L"));
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn a_macs_control_key_is_told_apart(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("do", cx);
    crate::testing::wheel("customize/body", 4000., cx);
    click("key/find", cx);
    cx.simulate_keystrokes("ctrl-cmd-f");
    settle(cx);
    assert_eq!(own(cx).keys["find"], "Control Ctrl F");
    let told = reads(cx).join("\n");
    assert!(told.contains("\u{2303} \u{2318} F"), "{told}");
}

/// It is the one's that keeps it: what it was given to for a while does nothing by it any more.
#[gpui_kit::test]
fn a_key_that_two_things_had_is_the_ones_that_keeps_it(cx: &mut TestAppContext) {
    let (staged, cx) = staged(cx);
    for keys in [&[("away", "Ctrl N")][..], &[]] {
        cx.update(|_, cx| {
            look::change(cx, |own| {
                let keys = keys.iter().map(|(does, key)| (*does, *key));
                own.keys = keys.map(|(does, key)| (does.into(), key.into())).collect();
            });
        });
        settle(cx);
    }
    keys("ctrl-n", cx);
    assert_eq!(at(cx), Place::NewChat);
    assert_ne!(staged.chat("second").unwrap()["archived"], true);
}

/// Plan is done where a message is written alone: a page that has the keyboard has its key for itself, whichever it
/// has, and no other key of the window's.
#[gpui_kit::test]
fn a_page_has_the_key_of_plan_for_itself(cx: &mut TestAppContext) {
    use crate::frame::keys::is_for_a_message;
    use gpui_kit::{Keystroke, OperatingSystem};
    let cx = window(cx);
    let system = match cfg!(target_os = "macos") {
        true => OperatingSystem::Mac,
        false => OperatingSystem::Windows,
    };
    let own = |cx: &mut VisualTestContext| {
        // Ctrl, and ⌘ on a Mac.
        let all = [
            "shift-tab",
            "tab",
            "secondary-j",
            "secondary-k",
            "secondary-w",
        ];
        let all = all.map(|key| Keystroke::parse_with_os(key, system).unwrap());
        cx.update(|_, cx| all.map(|key| is_for_a_message(&key, cx)))
    };
    assert_eq!(own(cx), [true, false, false, false, false]);
    cx.update(|_, cx| {
        look::change(cx, |own| {
            own.keys = [("plan".into(), "Ctrl J".into())].into();
        });
    });
    settle(cx);
    assert_eq!(own(cx), [false, false, true, false, false]);
}

#[gpui_kit::test]
fn a_look_is_worn_kept_and_forgotten(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("window", cx);
    assert!(!shows("customize/keep", cx), "it is one of them");
    reach("template/window/terminal", cx);
    click("template/window/terminal", cx);
    assert!(own(cx).is_pixels());
    does("corners", "soft", cx);
    click("customize/keep", cx);
    let mine = cx.update(|_, cx| look::mine(cx));
    assert_eq!((mine.len(), mine[0].name.as_str()), (1, "Mine"));
    assert!(!shows("customize/keep", cx));
    let card = format!("template/window/{}", mine[0].id);
    wheel("customize/body", 9000., cx);
    point_at(&card, cx);
    click(&format!("{card}/delete"), cx);
    assert!(cx.update(|_, cx| look::mine(cx)).is_empty());
    click("toast-way", cx);
    assert_eq!(cx.update(|_, cx| look::mine(cx)).len(), 1);
}

#[gpui_kit::test]
fn a_chat_put_away_gives_way_to_what_was_chosen_for_that(cx: &mut TestAppContext) {
    let cx = window(cx);
    let away = |id: &str, cx: &mut VisualTestContext| {
        let id = id.to_owned().into();
        assert!(cx.update(|_, cx| sidebar::archive(&id, cx)));
        settle(cx);
    };
    does("do.away", "now", cx);
    away("second", cx);
    assert_eq!(at(cx), Place::Now);
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("first".into()), cx));
    });
    settle(cx);
    does("do.away", "new", cx);
    away("first", cx);
    assert_eq!(at(cx), Place::NewChat);
}

#[gpui_kit::test]
fn a_chat_goes_without_a_question_where_none_is_wanted(cx: &mut TestAppContext) {
    let cx = window(cx);
    let delete = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| sidebar::ask_to_delete(&"first".into(), cx));
        settle(cx);
        let there = cx.update(|_, cx| cx.model().workspace.read(cx).row("first").is_some());
        (
            there,
            cx.update(|_, cx| cx.model().nav.read(cx).over().count()),
        )
    };
    assert_eq!(delete(cx), (true, 1), "it asks");
    keys("escape", cx);
    does("do.ask", false, cx);
    assert_eq!(delete(cx), (false, 0));
}

#[gpui_kit::test]
fn the_app_keeps_whether_it_tells_of_chats(cx: &mut TestAppContext) {
    let (staged, cx) = staged(cx);
    let quiet = || json!({ "enabled": false, "sound": true });
    staged.answers("desktop_notification_settings", move |_| Ok(quiet()));
    staged.answers("set_desktop_notifications", |asked| Ok(asked.clone()));
    cx.update(|_, cx| begin(cx));
    settle(cx);
    assert_eq!((own(cx).acts.alerts, own(cx).acts.chime), (false, true));
    assert!(
        !cx.update(|_, cx| look::steps(cx).0),
        "that was no choice of its reader's"
    );
    does("do.alerts", true, cx);
    let sets = || staged.asked("set_desktop_notifications");
    assert_eq!(sets(), [json!({ "enabled": true, "sound": true })]);
    does("chat.width", "wide", cx);
    assert_eq!(sets().len(), 1, "it is told of nothing else");
    // What the app could not keep is not shown as if it did.
    staged.answers("set_desktop_notifications", |_| {
        Err("It could not be saved.".into())
    });
    does("do.chime", false, cx);
    assert!(own(cx).acts.chime);
}

#[gpui_kit::test]
fn the_window_opens_on_what_was_chosen_for_that(cx: &mut TestAppContext) {
    let chats = vec![
        chat("first", "10:00", json!({})),
        chat("second", "14:00", json!({})),
    ];
    let (_, cx) = open(chats_of(chats, json!({})), Place::NewChat, cx);
    let tabs = json!({ "version": 2, "tabs": [
        { "place": { "page": "usage" }, "keeps": false, "used": false, "shows": false },
        { "place": { "page": "chat", "id": "gone" }, "keeps": true, "used": true, "shows": false },
        { "place": { "page": "chat", "id": "first" }, "keeps": false, "used": true, "shows": true },
    ] });
    let starts = |on: &str, cx: &mut VisualTestContext| {
        does("do.start", on, cx);
        cx.update(|_, cx| {
            let frame = cx.model().frame.clone();
            frame.update(cx, |frame, _| frame.before = Some(tabs.to_string()));
            frame::open_again(cx);
        });
        settle(cx);
        let tabs = |cx: &App| -> Vec<Place> {
            let tabs = cx.model().nav.read(cx).tabs().iter();
            tabs.map(|tab| tab.place.clone()).collect()
        };
        (at(cx), cx.update(|_, cx| tabs(cx)))
    };
    let first = Place::Chat("first".into());
    // One that has written something already is left where they are, among the tabs of the last time: what
    // it opens on has the room of the one that showed.
    click("message", cx);
    cx.simulate_input("Look");
    settle(cx);
    let on = |place: &Place| (place.clone(), vec![Place::Usage, place.clone()]);
    assert_eq!(starts("last", cx), on(&Place::NewChat));
    keys("ctrl-a backspace", cx);
    assert_eq!(starts("new", cx), on(&Place::NewChat));
    assert_eq!(starts("last", cx), on(&first));
    // It went somewhere now.
    assert_eq!(starts("now", cx).0, first);
}
