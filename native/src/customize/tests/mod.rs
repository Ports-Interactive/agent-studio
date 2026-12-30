//! Customize as its reader uses it, over the whole window.
mod does;
mod draws;

use super::*;
use crate::{
    frame,
    look::{self, arranged::Limits},
    model::{Place, staged::Staged},
    shell_tests::{chat, chats_of, open},
    testing::{click, focused, keys, place, reads, settle},
};
use gpui_kit::{Modifiers, MouseButton, Point, TestAppContext, VisualTestContext, point, px, size};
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
fn drag(from: Point<gpui_kit::Pixels>, to: Point<gpui_kit::Pixels>, cx: &mut VisualTestContext) {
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

#[gpui_kit::test]
fn a_part_is_chosen_on_the_drawing_and_framed_in_the_window(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("", cx);
    assert!(shows("studio", cx) && shows("look/studio", cx));
    click("tab/Parts", cx);
    // The arrows go along the parts as the drawing has them.
    click("map/sidebar", cx);
    keys("right", cx);
    assert_eq!(focused(cx).as_deref(), Some("map/now"));
    assert_eq!(
        cx.update(|_, cx| cx.model().nav.read(cx).place().clone()),
        Place::Now
    );
    // Those that lie within the sidebar are pressed there while it is the one that is chosen.
    for part in ["now", "row", "footer"] {
        click("map/sidebar", cx);
        click(&format!("map/{part}"), cx);
        let edit = cx.update(|_, cx| cx.model().frame.read(cx).edit.clone());
        assert_eq!(&*edit.unwrap().part, part);
    }
    // One of a chat leads back to it.
    click("map/composer", cx);
    assert_eq!(
        cx.update(|_, cx| cx.model().nav.read(cx).chat().cloned()),
        Some("second".into())
    );
    // The pointer on the drawing frames the part in the window, and what is there goes on working.
    let title = place("studio", cx).unwrap().origin + point(px(4.), px(4.));
    cx.simulate_mouse_move(title, None, Modifiers::default());
    settle(cx);
    let on = |part: &str, cx: &mut VisualTestContext| {
        let at = place(&format!("map/{part}"), cx).unwrap().center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        settle(cx);
        cx.update(|_, cx| over::framed(cx))
    };
    // One that lies within another is pointed at alone, and so is that one beside it.
    for part in ["footer", "sidebar", "row", "composer"] {
        assert_eq!(on(part, cx), Some(part));
    }
    let (framed, composer) = (place("framed", cx).unwrap(), place("composer", cx).unwrap());
    assert_eq!(framed, composer);
    click("message", cx);
    assert_eq!(cx.update(|_, cx| over::framed(cx)), None);
    cx.simulate_input("Still here");
    settle(cx);
    assert!(reads(cx).iter().any(|line| line.contains("Still here")));
}

#[gpui_kit::test]
fn in_a_narrow_window_it_lies_over_the_foot(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    for (wide, share) in [(760., 0.5), (390., 0.57)] {
        cx.simulate_resize(size(px(wide), px(800.)));
        settle(cx);
        let (studio, box_) = (place("studio", cx).unwrap(), place("composer", cx).unwrap());
        assert_eq!((studio.size.width, studio.bottom()), (px(wide), px(800.)));
        assert!(
            (studio.size.height - px(800. * share)).abs() < px(1.),
            "{studio:?}"
        );
        assert!(
            box_.bottom() <= studio.top(),
            "the message box stays in sight: {box_:?}"
        );
    }
    // On a phone what a part has to choose comes from under the drawing it was chosen on.
    let head = |cx: &mut VisualTestContext| {
        place("customize/part", cx).unwrap().top() - place("customize/body", cx).unwrap().top()
    };
    assert!(head(cx) > px(150.));
    click("map/messages", cx);
    assert_eq!(head(cx).round(), px(6.));
}

#[gpui_kit::test]
fn a_press_picks_a_part_of_the_window_and_does_nothing_else(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("", cx);
    click("customize/pick", cx);
    // The row of another chat: it is the row that is chosen, and its chat does not open.
    let row = place("chat:first", cx).unwrap().center();
    cx.simulate_mouse_move(row, None, Modifiers::default());
    settle(cx);
    assert_eq!(cx.update(|_, cx| over::framed(cx)), Some("row"));
    cx.simulate_click(row, Modifiers::default());
    settle(cx);
    assert_eq!(
        cx.update(|_, cx| cx.model().nav.read(cx).chat().cloned()),
        Some("second".into())
    );
    let edit = cx
        .update(|_, cx| cx.model().frame.read(cx).edit.clone())
        .unwrap();
    assert_eq!((&*edit.tab, &*edit.part), ("parts", "row"));
    // It is done with: a press does what it does again.
    cx.simulate_click(row, Modifiers::default());
    settle(cx);
    assert_eq!(
        cx.update(|_, cx| cx.model().nav.read(cx).chat().cloned()),
        Some("first".into())
    );
    // Escape ends it without a choice, and then Customize where the keyboard is in it.
    click("customize/pick", cx);
    keys("escape", cx);
    assert!(!cx.update(|_, cx| cx.model().frame.read(cx).picking));
    assert!(shows("studio", cx));
    click("customize/pick", cx);
    click("customize/pick", cx);
    keys("escape", cx);
    assert!(!shows("studio", cx));
}

#[gpui_kit::test]
fn what_is_chosen_shows_at_once_and_can_be_taken_back(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    click("choice/limits/bars", cx);
    assert_eq!(own(cx).limits, Limits::Bars);
    click("choice/limits/ring", cx);
    click("customize/undo", cx);
    assert_eq!(own(cx).limits, Limits::Bars);
    // The part as it was, in one step.
    click("choice/composer/card", cx);
    click("customize/restore", cx);
    assert_eq!(
        (own(cx).limits, own(cx).composer.word()),
        (Limits::Line, "tall")
    );
    click("customize/undo", cx);
    assert_eq!(
        (own(cx).limits, own(cx).composer.word()),
        (Limits::Bars, "card")
    );
    // The design's own shows for as long as the button is held.
    let holds = place("customize/first", cx).unwrap().center();
    cx.simulate_mouse_move(holds, None, Modifiers::default());
    cx.simulate_mouse_down(holds, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(cx.update(|_, cx| cx.own().limits), Limits::Line);
    assert_eq!(own(cx).limits, Limits::Bars);
    cx.simulate_mouse_up(holds, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(cx.update(|_, cx| cx.own().limits), Limits::Bars);
    click("customize/reset", cx);
    assert_eq!(*own(cx), look::Arranged::default());
}

#[gpui_kit::test]
fn the_buttons_of_a_bar_are_dragged_in_the_window(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("composer", cx);
    assert_eq!(own(cx).tools, ["plus", "templates"]);
    // One that shows nowhere is pressed into its bar.
    click("tray/attach", cx);
    assert_eq!(own(cx).tools, ["plus", "templates", "attach"]);
    // Another is dragged between them.
    let from = place("tray/mode", cx).unwrap().center();
    let to = place("piece/templates", cx).unwrap();
    drag(from, point(to.left() + px(2.), to.center().y), cx);
    assert_eq!(own(cx).tools, ["plus", "mode", "templates", "attach"]);
    // One goes behind the others, out of its bar where it is let go of elsewhere, and by its cross.
    let from = place("piece/plus", cx).unwrap().center();
    let last = place("piece/attach", cx).unwrap();
    drag(from, point(last.right(), last.center().y), cx);
    assert_eq!(own(cx).tools, ["mode", "templates", "attach", "plus"]);
    let from = place("piece/attach", cx).unwrap().center();
    drag(from, from - point(px(0.), px(300.)), cx);
    assert_eq!(own(cx).tools, ["mode", "templates", "plus"]);
    for piece in ["mode", "templates"] {
        let at = place(&format!("piece/{piece}"), cx).unwrap().center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        settle(cx);
        click(&format!("piece/{piece}/away"), cx);
    }
    assert_eq!(own(cx).tools, ["plus"]);
    // What is only pressed does what it does.
    let plus = place("piece/plus", cx).unwrap().center();
    cx.simulate_click(plus, Modifiers::default());
    settle(cx);
    assert!(shows("menu/Templates", cx));
}

#[gpui_kit::test]
fn the_computers_meters_in_full_stand_above_the_buttons_they_are_among(cx: &mut TestAppContext) {
    let (staged, cx) = staged(cx);
    staged.answers("resource_usage", |_| {
        Ok(json!({
            "at": 1, "cores": 8, "cpu": { "total": 20, "studio": 5 },
            "memory": { "total": 64e9, "used": 32e9, "studio": 4e9 },
        }))
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    settle(cx);
    customize("footer", cx);
    let all = ["meters", "usage", "gap", "settings"];
    assert_eq!(own(cx).foot, all);
    let of = |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap();
    let small = of("piece/meters", cx);
    assert_eq!(small.top(), of("piece/usage", cx).top());
    // Among them it is one of them, and another can go before it.
    click("choice/meters/row", cx);
    let row = of("piece/meters", cx);
    assert_eq!(row.top(), of("piece/usage", cx).top());
    assert!(row.size.width > small.size.width * 2., "{row:?}, {small:?}");
    let usage = of("piece/usage", cx).center();
    drag(usage, point(row.left() + px(4.), row.center().y), cx);
    assert_eq!(own(cx).foot, ["usage", "meters", "gap", "settings"]);
    click("customize/undo", cx);
    click("choice/meters/bars", cx);
    let above = |cx: &mut VisualTestContext| {
        let (row, usage) = (of("piece/meters", cx), of("piece/usage", cx));
        row.bottom() <= usage.top() && row.right() >= of("piece/settings", cx).right()
    };
    assert!(above(cx));
    // The others are dragged among themselves.
    let (usage, settings) = (of("piece/usage", cx), of("piece/settings", cx));
    drag(settings.center(), point(usage.left(), usage.center().y), cx);
    assert_eq!(own(cx).foot, ["meters", "settings", "usage", "gap"]);
    click("customize/undo", cx);
    // Let go of over the foot it stays as it was, and elsewhere it goes.
    let row = of("piece/meters", cx).center();
    drag(row, of("piece/settings", cx).center(), cx);
    assert_eq!(own(cx).foot, all);
    assert!(above(cx));
    drag(row, row - point(px(0.), px(300.)), cx);
    assert_eq!(own(cx).foot, all[1..]);
    assert!(!shows("resources-meters", cx) && !shows("choice/meters/bars", cx));
    // It comes back by a press, or dragged to anywhere on the foot, and goes by its cross.
    click("tray/meters", cx);
    assert!(above(cx));
    cx.simulate_mouse_move(row, None, Modifiers::default());
    settle(cx);
    click("piece/meters/away", cx);
    assert_eq!(own(cx).foot, all[1..]);
    let tray = of("tray/meters", cx).center();
    drag(tray, of("piece/settings", cx).center(), cx);
    assert_eq!(own(cx).foot, all);
    assert!(above(cx));
}

#[gpui_kit::test]
fn lists_are_put_in_order_and_taken_away(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("sidebar", cx);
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
    assert!(!shows("list/flows", cx));
    click("order/lists/flows/shows", cx);
    assert_eq!(word(cx)[3], "flows");
}

#[gpui_kit::test]
fn a_changed_color_becomes_a_theme_of_ones_own(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("", cx);
    click("tab/Colors", cx);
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
    assert_eq!(own(cx).dark.theme, "graphite");
    click("toast-way", cx);
    assert_eq!(own(cx).dark.theme, id);
}

#[gpui_kit::test]
fn a_slider_is_dragged_and_stepped_as_one_change(cx: &mut TestAppContext) {
    let cx = window(cx);
    customize("", cx);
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
    let wheel = |cx: &mut VisualTestContext| crate::testing::wheel("customize/body", 4000., cx);
    wheel(cx);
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
    assert!(shows("studio", cx));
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
    // One that waits for a key goes with Customize, and the next key is the window's again.
    click("key/find", cx);
    cx.update(|_, cx| {
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, cx| {
            frame.edit = None;
            cx.notify();
        });
    });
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
    customize("", cx);
    assert!(!shows("look-keep", cx), "it is one of them");
    click("look/terminal", cx);
    assert!(own(cx).is_pixels());
    cx.update(|_, cx| look::set("corners", Value::from("soft"), cx));
    settle(cx);
    click("look-keep", cx);
    click("name/yes", cx);
    let mine = cx.update(|_, cx| look::mine(cx));
    assert_eq!((mine.len(), mine[0].name.as_str()), (1, "My look"));
    assert!(!shows("look-keep", cx));
    let card = place(&format!("look/{}", mine[0].id), cx).unwrap().center();
    cx.simulate_mouse_move(card, None, Modifiers::default());
    settle(cx);
    click(&format!("look/{}/delete", mine[0].id), cx);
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
