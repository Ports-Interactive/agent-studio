//! The window's own buttons (`frame/window_keys.rs`) at the end of whatever is at its top: how wide each is,
//! what the system takes it for, and that what stands beside them gives way to them. macOS draws its own, at
//! the other end. And that the system takes nothing else that can be pressed there for its own.
use super::{chat, chats_of, go, open, scene, tree, workspace};
use crate::{
    frame,
    look::{self, HasLook, arranged::Tab},
    model::Place,
    panels,
    testing::{click, focused, keys, place, places, reads, settle},
    ui::Measures,
    workflows,
};
use gpui_kit::{
    Bounds, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent, SharedString,
    TestAppContext, VisualTestContext, WindowControlArea, point, px, size,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::Duration};

/// As wide as Windows has those of its own captions, which 1.x's are too.
const WIDE: Pixels = px(46.);
/// As large as the square is that shows in one under the pointer: slightly more than the usual 30 of an icon's.
const SQUARE: Pixels = px(34.);
/// What a length may be off by, which is laid out in parts of a pixel.
const HAIR: Pixels = px(0.05);
/// As wide as each letter is in a test, at the size of the window's own.
const LETTER: f32 = 13. * 0.6;
/// The room a row of tabs has around them for the ring of the keyboard.
const EDGE: Pixels = px(3.);

const BUTTONS: [(&str, WindowControlArea); 3] = [
    ("minimize", WindowControlArea::Min),
    ("maximize", WindowControlArea::Max),
    ("close", WindowControlArea::Close),
];

fn name(world: &Value, path: &str) -> SharedString {
    let own = world["names"].pointer(path).and_then(Value::as_str);
    own.expect(path).to_owned().into()
}

fn buttons(cx: &mut VisualTestContext) -> [Bounds<Pixels>; 3] {
    BUTTONS.map(|(name, _)| place(name, cx).unwrap_or_else(|| panic!("there is no {name}")))
}

fn area(at: Point<Pixels>, cx: &mut VisualTestContext) -> Option<WindowControlArea> {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| window.hovered_window_control())
}

/// Assistive technology is told of them once, and the keyboard comes to no others that nobody sees.
#[track_caller]
fn are_told_once(says: &str, cx: &mut VisualTestContext) {
    let all = reads(cx);
    for name in ["Window controls", "Minimize window", "Close window"] {
        let own: Vec<_> = all.iter().filter(|line| line.contains(name)).collect();
        assert_eq!(own.len(), 1, "{says}: {own:?}");
    }
}

fn near(one: Pixels, other: Pixels) -> bool {
    (one - other).abs() <= HAIR
}

/// Each is as wide as the system's, from the upper edge of what they stand in down to its lower one, or a pixel past
/// that beside the tabs, as far as their square goes, and the last of them ends where that does: in its very corner a
/// press closes the window. Nothing pushes them out of a window that is narrower than any, as one is that is zoomed in,
/// beside a sidebar as wide as it can be made.
#[gpui_kit::test]
fn they_are_as_wide_as_the_systems_in_every_arrangement(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let [flow, run] = ["/flows/ship", "/flows/ship~1r9"].map(|path| name(&world, path));
    let (_, cx) = open(world, Place::Chat(chat.clone()), cx);
    let places: [(&str, Place); 5] = [
        ("a chat", Place::Chat(chat)),
        ("a page", Place::Now),
        ("a workflow", Place::Workflow(flow)),
        ("a page with tabs", Place::Usage),
        ("a run", Place::Workflow(run)),
    ];
    for (tabs, frame, side, panel, [wide, high, sidebar]) in [
        (true, "inset", "left", "right", [1294., 860., 284.]),
        (true, "full", "left", "right", [1294., 860., 284.]),
        (true, "inset", "right", "right", [1294., 860., 284.]),
        (false, "inset", "left", "right", [1294., 860., 284.]),
        (false, "full", "left", "right", [1294., 860., 284.]),
        (false, "inset", "right", "right", [1294., 860., 284.]),
        (false, "inset", "left", "bottom", [1294., 860., 284.]),
        (false, "inset", "left", "right", [640., 480., 320.]),
    ] {
        cx.simulate_resize(size(px(wide), px(high)));
        cx.update(|_, cx| {
            look::set("top.tabs", tabs, cx);
            look::set("frame", frame, cx);
            look::set("side.at", side, cx);
            look::set("side.width", sidebar, cx);
            look::set("panel.at", panel, cx);
            // As many buttons as the head of a chat can have.
            let head = ["archive", "snooze", "pin", "flow", "fork", "time"];
            let more = ["context", "instructions", "find", "more", "panel"];
            let head = head.into_iter().chain(more);
            look::set("head", json!(head.collect::<Vec<_>>()), cx);
        });
        // Each kind of head once, and all of them in the narrow window.
        let places = if wide > 1000. {
            &places[..3]
        } else {
            &places[..]
        };
        for (called, to) in places {
            let says = format!(
                "{called}, {wide} wide, tabs: {tabs}, {frame}, side: {side}, panel: {panel}"
            );
            cx.update(|_, cx| go(to.clone(), cx));
            settle(cx);
            let ends = place(if tabs { "tabs" } else { "sheet" }, cx).expect("the top");
            let own = buttons(cx);
            let head = match (tabs, frame) {
                (true, "inset") => ends.size.height + px(1.),
                (true, _) => ends.size.height,
                _ => px(46.),
            };
            for (at, own) in own.iter().enumerate() {
                assert!(near(own.size.width, WIDE), "{says}: {own:?}");
                assert!(near(own.top(), ends.top()), "{says}: {own:?} in {ends:?}");
                assert!(near(own.size.height, head), "{says}: {own:?} in {ends:?}");
                let first = own.left() - WIDE * at as f32;
                let ends = ends.right() - WIDE * 3.;
                assert!(near(first, ends), "{says}: {own:?}, not from {ends:?}");
            }
            // To its first and its last pixel, but where the edge of a sidebar beside it is dragged.
            let edge = px(if side == "right" { 6. } else { 1. });
            for (own, (_, is)) in own.iter().zip(BUTTONS) {
                for x in [own.left() + px(1.), own.right() - edge] {
                    let now = area(point(x, own.center().y), cx);
                    assert_eq!(now, Some(is), "{says}: at {x} of {own:?}");
                }
            }
            are_told_once(&says, cx);
        }
    }
}

/// The boxes that are drawn: where each lies, how round it is, and whether it is a line around something.
fn boxes(cx: &mut VisualTestContext) -> Vec<(Bounds<Pixels>, Pixels, bool)> {
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let own = |side: gpui_kit::ScaledPixels| px(side.as_f32() / scale);
        let all = window.rendered_scene().quads.iter();
        all.map(|quad| {
            let bounds = quad.bounds.map(own);
            let is_line = quad.border_widths.top.as_f32() > 0.;
            (bounds, own(quad.corner_radii.top_left), is_line)
        })
        .collect()
    })
}

/// What shows under the pointer is a rounded square around the icon, wherever on the button the pointer is, right in
/// the middle of the bar: none that is larger moves the icon. The ring of the keyboard goes around the same, whole.
#[gpui_kit::test]
fn a_rounded_square_shows_in_the_middle_of_each(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let (_, cx) = open(workspace("world"), Place::Now, cx);
    cx.simulate_resize(size(px(1294.), px(860.)));
    let away = point(px(700.), px(700.));
    // The tabs stand below the edge of the window, where the buttons begin. Without a frame around the page a line
    // lies right under them, which a larger square would touch.
    for (tabs, frame, middle, large) in [
        (true, "inset", px(23.5), SQUARE),
        (false, "inset", px(23.), SQUARE),
        (false, "full", px(23.), SQUARE),
        (true, "full", px(20.), px(30.)),
    ] {
        cx.update(|_, cx| {
            look::set("top.tabs", tabs, cx);
            look::set("frame", frame, cx);
        });
        settle(cx);
        area(away, cx);
        settle(cx);
        let ends = place(if tabs { "tabs" } else { "sheet" }, cx).expect("the top");
        let middle = ends.top() + middle;
        for (own, (name, part)) in buttons(cx).into_iter().zip(BUTTONS) {
            let before = boxes(cx);
            area(own.origin + point(px(1.), px(1.)), cx);
            // It has come by then, and what the button is called has not.
            for _ in 0..4 {
                cx.executor().advance_clock(Duration::from_millis(50));
                cx.update(|window, _| window.refresh());
                cx.run_until_parked();
            }
            let mut shows = boxes(cx);
            shows.retain(|one| !before.contains(one));
            let is_round = shows.iter().any(|(_, round, _)| *round > px(4.));
            assert!(is_round, "{name}, tabs: {tabs}, {frame}: {shows:?}");
            for (square, _, _) in shows {
                let says = format!("{name}, tabs: {tabs}, {frame}: {square:?} in {own:?}");
                assert!(near(square.size.width, large), "{says}");
                assert!(near(square.size.height, large), "{says}");
                let is = square.center();
                assert!(near(is.x, own.center().x), "{says}");
                assert!(near(is.y, middle), "{says}, not at {middle:?}");
                // All that is lit is the button's, its first and its last row as well. In a window that does not fill
                // the screen Windows has the upper edge size it, here too, which no test sees.
                for y in [square.top() + px(0.25), square.bottom() - px(0.25)] {
                    assert_eq!(area(point(is.x, y), cx), Some(part), "{says}, at {y:?}");
                }
            }
            area(away, cx);
            settle(cx);
        }
    }
    for (frame, large) in [("full", px(34.)), ("inset", SQUARE + px(6.))] {
        cx.update(|_, cx| look::set("frame", frame, cx));
        settle(cx);
        click("tab-1", cx);
        for _ in 0..8 {
            keys("tab", cx);
            if focused(cx).as_deref() == Some("minimize") {
                break;
            }
        }
        assert_eq!(focused(cx).as_deref(), Some("minimize"));
        let own = buttons(cx)[0];
        let rings = boxes(cx).into_iter().filter(|(ring, _, is_line)| {
            *is_line && near(ring.center().x, own.center().x) && ring.size.width < WIDE
        });
        // Each is drawn in parts, all of which know where it lies.
        let mut rings: Vec<_> = rings.map(|(ring, _, _)| ring).collect();
        rings.dedup();
        let sheet = place("sheet", cx).expect("the page");
        let says = format!("{frame}: {rings:?} over the page at {:?}", sheet.top());
        assert_eq!(rings.len(), 1, "{says}");
        assert!(near(rings[0].size.width, large), "{says}");
        assert!(rings[0].bottom() <= sheet.top(), "{says}");
    }
}

/// While the window is customized they end the head of what stands at its end, however narrow it is: that of the choices
/// beside the sample, and that of the sample where those stand below it.
#[gpui_kit::test]
fn they_stay_while_the_window_is_customized(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let (_, cx) = open(world, Place::Chat(chat), cx);
    cx.update(|_, cx| {
        look::set("top.tabs", false, cx);
        // As off the edges of the window it would stand elsewhere.
        look::set("frame", "full", cx);
        frame::customize("row", cx);
        // What keeps it as a template shows then.
        look::set("row.time", false, cx);
    });
    // The last is the smallest window at three times its size.
    for wide in [1900., 980., 900., 640., 390., 340., 339., 300., 299., 280.] {
        cx.simulate_resize(size(px(wide), px(900.)));
        settle(cx);
        let own = buttons(cx);
        assert!(
            near(own[0].left(), px(wide) - WIDE * 3.),
            "{own:?} in {wide}"
        );
        assert_eq!(area(own[2].center(), cx), Some(WindowControlArea::Close));
        for text in [13, 17, 20] {
            cx.update(|_, cx| look::set("text", text, cx));
            settle(cx);
            let (first, last) = (buttons(cx)[0], buttons(cx)[2]);
            assert!((last.right() - px(wide)).abs() <= px(1.), "{wide}");
            // None of what stands in the heads lies over another, or is cut.
            let mut before = None::<Bounds<Pixels>>;
            for name in ["undo", "redo", "original"] {
                let own = place(&format!("customize/{name}"), cx).expect(name);
                let says = format!("{name} {own:?} before {first:?} with {text} in {wide}");
                assert!(own.right() <= first.left() + px(1.), "{says}");
                assert!(own.size.width > px(24.), "{says}");
                assert!(
                    before.is_none_or(|last| last.right() <= own.left() + px(1.)),
                    "{says}"
                );
                before = Some(own);
            }
            let keeps = place("customize/keep", cx).expect("Keep");
            let views = place("customize/view/Window", cx).expect("the views");
            assert!(keeps.right() <= views.left(), "{wide} with {text}");
        }
        cx.update(|_, cx| look::set("text", 13, cx));
        settle(cx);
        are_told_once("customized", cx);
    }
}

/// In a window too narrow for both the panel lies over the page, whose head ends with them: they end its own
/// then, and what closes it is none of them.
#[gpui_kit::test]
fn a_side_panel_over_the_page_ends_with_them(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let (_, cx) = open(world, Place::Chat(chat.clone()), cx);
    cx.simulate_resize(size(px(840.), px(640.)));
    for at in ["right", "bottom"] {
        cx.update(|_, cx| {
            look::set("top.tabs", false, cx);
            look::set("panel.at", at, cx);
            panels::show(&chat, Tab::Work, None, cx);
        });
        settle(cx);
        let [panel, sheet] = ["panel", "sheet"].map(|name| place(name, cx).expect(name));
        assert!(near(panel.right(), sheet.right()), "{panel:?} in {sheet:?}");
        for (own, (_, is)) in buttons(cx).iter().zip(BUTTONS) {
            let within = own.left() > panel.left() && near(own.top(), panel.top());
            assert!(within, "{own:?} in {panel:?}");
            assert_eq!(area(own.center(), cx), Some(is));
        }
        are_told_once(at, cx);
        let closes = place("panel/close", cx).unwrap().center();
        assert_eq!(area(closes, cx), None, "a press there is the window's");
        click("panel/close", cx);
        assert_eq!(place("panel/close", cx), None);
        assert!(near(buttons(cx)[2].right(), sheet.right()));
        are_told_once(at, cx);
    }
}

/// The middle of a control and next to two of its corners, where what it holds may leave it free.
fn within(own: Bounds<Pixels>) -> [Point<Pixels>; 3] {
    let edge = point(px(2.), px(2.));
    [own.center(), own.origin + edge, own.bottom_right() - edge]
}

/// The controls of the window which the system takes for something of its own: the pointer comes onto each as the
/// keyboard does.
fn the_systems(cx: &mut VisualTestContext) -> Vec<(String, WindowControlArea)> {
    let (mut seen, mut all) = (BTreeSet::new(), Vec::new());
    for _ in 0..600 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        cx.update(|_, cx| cx.global_mut::<Measures>().0.clear());
        let tree = tree(cx);
        let Some(at) = tree["gpui_focus"].as_str() else {
            continue;
        };
        if !seen.insert(tree["nodes"][at]["accesskit_id"].to_string()) {
            return all;
        }
        let ring = cx.update(|_, cx| {
            let mut lie = cx.global::<Measures>().0.iter();
            lie.find_map(|(name, at)| Some((name.strip_prefix("focus on ")?.to_owned(), *at)))
        });
        // A field shows no ring around itself.
        let Some((name, at)) = ring else { continue };
        for to in within(at) {
            match area(to, cx) {
                Some(WindowControlArea::Drag) => {
                    all.push((
                        format!("{name} at {to:?} of {at:?}"),
                        WindowControlArea::Drag,
                    ));
                }
                Some(is) if all.last().is_none_or(|(last, _)| *last != name) => {
                    all.push((name.clone(), is));
                }
                _ => {}
            }
        }
    }
    panic!("the keyboard never comes back");
}

/// A chat with a branch of its own that another one started, which its head says.
const STARTED: &str = "started";
/// So wide that all a head can have stands in it, with some to spare.
const WHOLE: f32 = 2400.;

/// A chat another one started, which works for that or stands `apart` from it, and a sub-agent of the other.
fn started(apart: bool) -> Value {
    let mut by = json!({ "chatId": "first", "runId": "first-run" });
    if apart {
        by["apart"] = true.into();
    }
    let more = json!({ "worktree": { "branch": "wind", "folder": "C:\\worktrees\\atlas" },
        "startedBy": by });
    let mut first = chat("first", "12:00", json!({}));
    first["messages"][1]["blocks"] = json!([{ "type": "activity", "text": "", "tool": {
        "id": "claude:agents", "name": "Sub-agents", "category": "agent", "revision": 1,
        "status": "complete", "agents": [{ "id": "maps", "name": "Old maps", "status": "complete",
            "task": "Look at the maps.", "result": "They are old.", "startMs": 10 }] } }]);
    let chats = vec![first, chat(STARTED, "13:00", more)];
    chats_of(chats, json!({}))
}

fn sub_agent() -> Place {
    Place::Agent {
        chat: "first".into(),
        id: "maps".into(),
    }
}

/// The system takes a press on a control for one on the bar that moves the window wherever that shows through, and
/// moves the window by it, for which the control may do nothing. It takes none for that but the window's own buttons
/// for theirs.
fn takes_no_other(wide: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(wide), px(900.)));
    cx.update(|_, cx| {
        let head = ["archive", "snooze", "pin", "flow", "fork", "time"];
        let more = ["context", "instructions", "find", "more", "panel"];
        let head = head.into_iter().chain(more);
        look::set("head", json!(head.collect::<Vec<_>>()), cx);
    });
    settle(cx);
    let own = BUTTONS.map(|(name, is)| (name.to_owned(), is));
    let side = cx.read(|cx| cx.own().side.kind);
    assert_eq!(the_systems(cx), own, "{wide} wide, {side:?}");
}

#[gpui_kit::test]
fn no_control_of_a_chat_is_taken_for_the_bar_that_moves_the_window(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let (_, cx) = open(started(true), Place::Chat(STARTED.into()), cx);
    // As wide as all that a head can have needs, and as narrow as a phone, where a button leads back to the list.
    takes_no_other(WHOLE, cx);
    takes_no_other(560., cx);
    assert!(place("to-list", cx).is_some());
    // A sidebar of icons moves the window with all that is free of it.
    for side in ["rail", "hidden"] {
        cx.update(|_, cx| look::set("side.kind", side, cx));
        takes_no_other(WHOLE, cx);
    }
    // The list lies over the head then, and over what the keyboard still comes to in it.
    click("to-list", cx);
    let [now, head] = ["now", "chat/head"].map(|name| place(name, cx).expect(name));
    assert!(head.contains(&now.center()), "{now:?} is not over {head:?}");
    for at in within(now) {
        assert_eq!(area(at, cx), None, "{at:?} of {now:?}");
    }
    keys("escape", cx);
    settle(cx);
    assert!(place("now", cx).is_none(), "the list stays");
    // Nor any in the heads of Customize, which move the window with what is free of them where no tabs stand above.
    cx.update(|_, cx| {
        look::set("top.tabs", false, cx);
        frame::customize("header", cx);
    });
    settle(cx);
    for name in [
        "customize/restore",
        "customize/view/Focused",
        "customize/undo",
        "customize/redo",
        "customize/original",
        "tab/Templates",
        "tab/Choices",
    ] {
        let at = place(name, cx).expect(name).center();
        assert_eq!(area(at, cx), None, "{name}");
    }
    for name in ["customize/head", "customize/beside/head"] {
        let [restores, views] =
            ["customize/restore", "customize/view/Window"].map(|name| place(name, cx).unwrap());
        let (head, choices) = (place(name, cx).unwrap(), place("tab/Choices", cx).unwrap());
        let free = match name {
            "customize/head" => (restores.right() + views.left()) / 2.,
            _ => choices.right() + px(30.),
        };
        let at = point(free, head.center().y);
        assert_eq!(area(at, cx), Some(WindowControlArea::Drag), "{name}");
    }
    click("settings/back", cx);
    click("name", cx);
    let field = place("naming", cx).expect("the field").center();
    assert_eq!(area(field, cx), None);
}

/// Where no tabs stand above, the head of a page moves the window.
#[test]
fn no_control_of_a_page_is_taken_for_the_bar_that_moves_the_window() {
    if cfg!(target_os = "macos") {
        return;
    }
    let flow = "workflow:6a097e88-2598-4aca-8643-94cc05aa806a";
    for (app, at) in [
        ("world", None),
        ("world", Some("now")),
        ("world", Some("usage/costs")),
        ("workflows", Some(flow)),
    ] {
        let mut cx = TestAppContext::single();
        let (_, cx) = scene(app, at, &mut cx);
        cx.update(|_, cx| look::set("top.tabs", false, cx));
        takes_no_other(WHOLE, cx);
        // The field a workflow is called in shows no ring.
        if at == Some(flow) {
            let field = place("flow-name", cx).expect("the field").center();
            assert_eq!(area(field, cx), None);
        }
    }
    let mut cx = TestAppContext::single();
    let screen = Place::Screen {
        environment: "00000000-0000-4000-8000-000000000102".into(),
        id: "00000000-0000-4000-8000-000000000501".into(),
    };
    let (_, cx) = open(workspace("screens"), screen, &mut cx);
    cx.update(|_, cx| look::set("top.tabs", false, cx));
    takes_no_other(WHOLE, cx);
    assert!(place("screen/more", cx).is_some(), "no screen shows");
}

/// Whether the other button of the mouse opens the menu of a head at `at`.
fn menu_at(at: Point<Pixels>, cx: &mut VisualTestContext) -> bool {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    settle(cx);
    // What was pressed can be customized from that menu, and not from the one of the button "…".
    let opened = reads(cx)
        .iter()
        .any(|line| line == "MenuItem Customize this");
    keys("escape", cx);
    opened
}

/// The head of a sub-agent does as that of a chat, and so does that of a chat that works for another. The line under
/// it, which says whose they are, is no part of the bar.
#[gpui_kit::test]
fn the_head_of_what_works_for_a_chat_is_one_as_any_other(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let (_, cx) = open(started(false), Place::Chat(STARTED.into()), cx);
    for place_of in [Place::Chat(STARTED.into()), sub_agent()] {
        cx.update(|_, cx| super::go(place_of.clone(), cx));
        settle(cx);
        for wide in [WHOLE, 560.] {
            takes_no_other(wide, cx);
            let line = place("chat/whose", cx).expect("whose it is");
            for at in [line.center(), place("whose/back", cx).unwrap().center()] {
                assert_eq!(area(at, cx), None, "{at:?} of {line:?}, {wide} wide");
            }
        }
    }
    cx.simulate_resize(size(px(1900.), px(900.)));
    settle(cx);
    let [project, more] = ["project", "more"].map(|name| place(name, cx).expect(name));
    let free = point((project.right() + more.left()) / 2., more.center().y);
    assert_eq!(area(free, cx), Some(WindowControlArea::Drag), "{free:?}");
    for at in [
        free,
        project.center(),
        more.center(),
        place("side-panel", cx).unwrap().center(),
    ] {
        assert!(menu_at(at, cx), "{at:?} has no menu");
    }
}

/// What is free of the head of a chat moves the window, and the other button of the mouse opens the menu of the chat
/// on all of it, whatever it is pressed on.
#[gpui_kit::test]
fn the_head_of_a_chat_moves_the_window_and_has_its_menu_everywhere(cx: &mut TestAppContext) {
    let (_, cx) = open(started(true), Place::Chat(STARTED.into()), cx);
    cx.simulate_resize(size(px(1900.), px(900.)));
    settle(cx);
    let [by, first] = ["of-chat", "archive"].map(|name| place(name, cx).expect(name));
    let free = point((by.right() + first.left()) / 2., first.center().y);
    assert_eq!(area(free, cx), Some(WindowControlArea::Drag), "{free:?}");
    assert!(menu_at(free, cx), "the free part has no menu");
    let controls = [
        "project",
        "name",
        "branch",
        "of-chat",
        "archive",
        "more",
        "side-panel",
    ];
    for name in controls {
        let at = place(name, cx).expect(name).center();
        assert_eq!(area(at, cx), None, "{name}");
        assert!(menu_at(at, cx), "{name} has no menu");
    }
    click("name", cx);
    let field = place("naming", cx).expect("the field").center();
    assert_eq!(area(field, cx), None);
    keys("escape", cx);
    // Where no sidebar stands beside it a button there shows the list, and in a narrow window it leads back to it.
    cx.update(|_, cx| {
        look::set("side.kind", "hidden", cx);
        look::set("top.tabs", false, cx);
    });
    for wide in [1900., 560.] {
        cx.simulate_resize(size(px(wide), px(900.)));
        settle(cx);
        let list = place("to-list", cx).expect("the way to the list").center();
        assert_eq!(area(list, cx), None, "{wide} wide");
        assert!(menu_at(list, cx), "it has no menu, {wide} wide");
    }
    click("to-list", cx);
    assert!(place("chat/head", cx).is_none(), "it leads nowhere");
    // The list is as wide as the window, with nothing in it over anything else.
    let now = place("now", cx).expect("Now");
    assert!(now.size.width > px(500.), "{now:?}");
    let mut lists: Vec<_> = places("list/", cx)
        .into_iter()
        .map(|(_, own)| own)
        .collect();
    lists.sort_by_key(|own| own.left());
    assert_eq!(lists.len(), 4);
    for two in lists.windows(2) {
        assert!(two[0].right() <= two[1].left() + HAIR, "{lists:?}");
    }
    assert!(lists[3].right() - lists[0].left() > px(500.), "{lists:?}");
    // The page it was opened from is there again once that is chosen in it.
    cx.update(|_, cx| {
        let nav = &crate::model::HasModel::model(cx).nav;
        let open = nav.read(cx).place().clone();
        go(open, cx);
    });
    settle(cx);
    assert!(place("chat/head", cx).is_some(), "it stays at the list");
}

/// A head that has a row of tabs beside the window's buttons, with what closes what it is of.
struct Head {
    row: &'static str,
    names: &'static [&'static str],
    /// What each takes beside its name at least.
    around: f32,
    closes: &'static str,
}

impl Head {
    /// Its tabs, in the order they stand.
    #[track_caller]
    fn tabs(&self, cx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
        let row = place(self.row, cx).unwrap_or_else(|| panic!("there is no {}", self.row));
        let all = places("tab/", cx).into_iter();
        let all = all.map(|(name, own)| (name["tab/".len()..].to_owned(), own));
        let mut all: Vec<_> = all
            .filter(|(name, own)| {
                self.names.contains(&&**name) && near(own.center().y, row.center().y)
            })
            .collect();
        all.sort_by_key(|(_, own)| own.left());
        let own: Vec<&str> = all.iter().map(|(name, _)| &**name).collect();
        assert_eq!(own, self.names);
        all
    }

    /// Each tab has room for its name, `chosen` is in sight, whole or from where it begins, and nothing runs into
    /// another tab, into what closes them, into the window's buttons or out of the window.
    #[track_caller]
    fn gives_way(&self, chosen: &str, cx: &mut VisualTestContext) {
        let all = self.tabs(cx);
        for (name, own) in &all {
            let least = px(LETTER * name.len() as f32 + self.around);
            assert!(own.size.width >= least - HAIR, "{name} is cut: {own:?}");
        }
        for pair in all.windows(2) {
            let meets = pair[0].1.right() <= pair[1].1.left() + HAIR;
            assert!(meets, "one runs into the next: {pair:?}");
        }
        let [row, closes] = [self.row, self.closes].map(|name| place(name, cx).expect(name));
        assert!(
            row.right() <= closes.left() + HAIR,
            "{row:?} runs into {closes:?}"
        );
        let end = place("sheet", cx).unwrap().right();
        let end = match cfg!(target_os = "macos") {
            true => end,
            false => {
                let [first, .., last] = buttons(cx);
                assert!(
                    near(last.right(), end),
                    "{last:?} ends elsewhere than {end:?}"
                );
                first.left()
            }
        };
        assert!(closes.right() <= end + HAIR, "{closes:?} runs into {end:?}");
        let (_, own) = all.iter().find(|(name, _)| name == chosen).expect(chosen);
        // How far the row is scrolled is drawn by whole pixels of the display.
        let drawn = px(0.5) + HAIR;
        let begins = own.left() >= row.left() - drawn;
        let shows = match own.size.width > row.size.width {
            true => (own.left() - row.left()).abs() <= drawn,
            false => begins && own.right() <= row.right() + drawn,
        };
        assert!(shows, "{chosen} is out of sight: {own:?} in {row:?}");
    }
}

/// Makes what stands at the right `wide`, as dragging its edge does.
fn makes(wide: f32, cx: &mut VisualTestContext) {
    cx.update(|_, cx| look::change(cx, |own| own.panel.width = wide));
    settle(cx);
}

/// Without tabs above, the buttons end the head of the side panel, whose tabs draw together there and then
/// scroll, however narrow it is made. The one chosen is in view, and where a reader scrolls them they stay.
#[gpui_kit::test]
fn the_tabs_of_the_side_panel_give_way_to_them(cx: &mut TestAppContext) {
    let head = Head {
        row: "panel/tabs",
        names: &["Work", "Changes", "Results", "Details"],
        around: 8.,
        closes: "panel/close",
    };
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let (_, cx) = open(world, Place::Chat(chat.clone()), cx);
    cx.simulate_resize(size(px(1294.), px(860.)));
    let shows = |tab: Tab, cx: &mut VisualTestContext| {
        cx.update(|_, cx| panels::show(&chat, tab, None, cx));
        settle(cx);
    };
    cx.update(|_, cx| look::set("top.tabs", false, cx));
    for wide in [230., 300., 400., 480., 650.] {
        makes(wide, cx);
        for (tab, name) in [
            (Tab::Details, "Details"),
            (Tab::Work, "Work"),
            (Tab::Results, "Results"),
        ] {
            shows(tab, cx);
            head.gives_way(name, cx);
        }
    }
    // Made narrower, the one that shows stays in view, and as the buttons come beside it.
    shows(Tab::Details, cx);
    for wide in [400., 320., 230.] {
        makes(wide, cx);
        head.gives_way("Details", cx);
    }
    makes(300., cx);
    for tabs in [true, false] {
        cx.update(|_, cx| look::set("top.tabs", tabs, cx));
        settle(cx);
        if !tabs {
            head.gives_way("Details", cx);
        }
    }
    // Where its reader has them, whatever is drawn anew.
    let row = place(head.row, cx).unwrap();
    cx.simulate_mouse_move(row.center(), None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: row.center(),
        delta: ScrollDelta::Pixels(point(px(400.), px(0.))),
        ..ScrollEvent::default()
    });
    settle(cx);
    let there = head.tabs(cx);
    let first = there[0].1.left();
    assert!(near(first, row.left() + EDGE), "{there:?} in {row:?}");
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(head.tabs(cx), there);
}

/// As those beside a workflow's graph do, also with the way back from a step before them.
#[gpui_kit::test]
fn the_tabs_beside_a_workflow_give_way_to_them(cx: &mut TestAppContext) {
    let world = workspace("world");
    let flow = name(&world, "/flows/ship");
    let (_, cx) = open(world, Place::NewChat, cx);
    cx.simulate_resize(size(px(1294.), px(860.)));
    cx.update(|_, cx| {
        look::set("top.tabs", false, cx);
        workflows::open(&flow, cx);
    });
    settle(cx);
    for (chosen, names) in [
        ("Workflow", &["Workflow", "Runs", "Chat"]),
        ("Agent", &["Agent", "Runs", "Chat"]),
    ] {
        if chosen == "Agent" {
            click("card/n2", cx);
        }
        let head = Head {
            row: "side/tabs",
            names,
            around: 18.,
            closes: "side/close",
        };
        for wide in [480., 400., 300., 230.] {
            makes(wide, cx);
            head.gives_way(chosen, cx);
        }
    }
}

/// The window as macOS has it, whose own buttons the system draws over it.
fn on_a_mac(cx: &mut TestAppContext) -> (SharedString, &mut VisualTestContext) {
    frame::AS_ON_A_MAC.set(true);
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let (_, cx) = open(world, Place::Chat(chat.clone()), cx);
    cx.simulate_resize(size(px(1294.), px(860.)));
    settle(cx);
    (chat, cx)
}

/// Where macOS draws the window's own buttons, in the window's pixels: from the first to the end of the last.
fn those_of_macos(says: &str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    /// How large they are and how far from one another each begins on macOS 26, whose are the largest.
    const SIDE: f32 = 16.;
    const APART: f32 = 23.;
    let (at, zoom) = cx.update(|window, cx| {
        let at = frame::mac_buttons::place(window, cx);
        (at.expect(says), window.content_zoom())
    });
    let wide = APART * 2. + SIDE;
    Bounds::new(
        at.map(|own| own / zoom),
        size(px(wide / zoom), px(SIDE / zoom)),
    )
}

/// What stands `first` at the window's upper left begins beside them and no further off than it must, with them
/// in the middle of its row, or else beneath them.
fn begins_clear_of_them(says: &str, first: &str, cx: &mut VisualTestContext) {
    settle(cx);
    let own = those_of_macos(says, cx);
    let first = place(first, cx).unwrap_or_else(|| panic!("{says}: no {first}"));
    let beside = (first.left() - own.right()).as_f32();
    if first.top() < own.center().y {
        assert!(
            (0. ..=20.).contains(&beside),
            "{says}: {beside} beside them"
        );
        let off = (first.center().y - own.center().y).as_f32();
        assert!(off.abs() <= 1., "{says}: {off} off the middle of its row");
    } else {
        let below = (first.top() - own.bottom()).as_f32();
        assert!((4. ..=20.).contains(&below), "{says}: {below} below them");
    }
}

/// macOS draws the window's own buttons itself, over whatever stands at the upper left: the list, the prints
/// alone, the tabs or the head of the page. In every arrangement and at every zoom that begins beside them and
/// no further off than it must, and they are in the middle of its row, by which the window is moved.
#[gpui_kit::test]
fn those_of_macos_have_room_in_every_arrangement(cx: &mut TestAppContext) {
    let (chat, cx) = on_a_mac(cx);
    let checks = |says: &str, first: &str, cx: &mut VisualTestContext| {
        begins_clear_of_them(says, first, cx);
        let own = those_of_macos(says, cx);
        let zoom = cx.update(|window, _| window.content_zoom());
        // Beneath the second goes down the edge that makes the rail wider.
        let along: &[f32] = match says.starts_with("rail at the left") {
            true => &[0., 0.25, 0.75, 1.],
            false => &[0., 0.25, 0.5, 0.75, 1.],
        };
        for share in along {
            // The pointer goes by points of the screen.
            let here = point(own.left() + own.size.width * *share, own.center().y);
            assert_eq!(
                area(here.map(|own| own * zoom), cx),
                Some(WindowControlArea::Drag),
                "{says}: {here:?}"
            );
        }
    };
    for (kind, at) in [
        ("list", "left"),
        ("rail", "left"),
        ("hidden", "left"),
        ("list", "right"),
        ("rail", "right"),
    ] {
        for (tabs, own, page) in [
            (true, "inset", Place::Chat(chat.clone())),
            (true, "full", Place::Now),
            (false, "inset", Place::Chat(chat.clone())),
            (false, "full", Place::Chat(chat.clone())),
            (false, "inset", Place::Now),
        ] {
            cx.update(|_, cx| {
                look::set("side.kind", kind, cx);
                look::set("side.at", at, cx);
                look::set("top.tabs", tabs, cx);
                look::set("frame", own, cx);
            });
            cx.update(|_, cx| go(page.clone(), cx));
            // Larger, as usual and smaller, for the first of them.
            let zooms: &[Option<bool>] = match tabs && own == "inset" {
                true => &[None, Some(true), Some(false), Some(false)],
                false => &[None],
            };
            for zoom in zooms.iter().copied() {
                cx.update(|_, cx| look::step_zoom(zoom, cx));
                let first = match (kind, at) {
                    ("list" | "rail", "left") => "brand",
                    ("hidden", _) => "to-list",
                    _ => "go-back",
                };
                let says =
                    format!("{kind} at the {at}, tabs {tabs}, {own}, {page:?}, zoom {zoom:?}");
                checks(&says, first, cx);
            }
            cx.update(|_, cx| look::step_zoom(None, cx));
        }
    }
    // Filling the screen it has none, and what stood beside them takes their room.
    cx.update(|_, cx| {
        look::set("side.kind", "list", cx);
        look::set("side.at", "left", cx);
    });
    settle(cx);
    let beside = place("brand", cx).expect("the mark").left();
    cx.update(|window, _| window.toggle_fullscreen());
    settle(cx);
    cx.update(|window, cx| assert_eq!(frame::mac_buttons::place(window, cx), None));
    let alone = place("brand", cx).expect("the mark").left();
    assert!(beside - alone > px(60.), "{beside} and then {alone}");
}

/// They are of the usual size in a window that is zoomed out, and take more of a list that is narrow. Its first row
/// is whole beside them for as long as it has room there, and else beneath them.
#[gpui_kit::test]
fn a_narrow_list_has_its_first_row_whole_with_those_of_macos(cx: &mut TestAppContext) {
    let (_, cx) = on_a_mac(cx);
    let mut beneath = 0;
    for (find, wide) in ["field", "icon"]
        .into_iter()
        .flat_map(|find| [196., 220., 264., 420.].map(|wide| (find, wide)))
    {
        for zoom in look::appearance::ZOOM_STEPS
            .into_iter()
            .filter(|zoom| *zoom < 2.)
        {
            cx.update(|_, cx| {
                look::change(cx, |own| {
                    own.side.find = match find {
                        "field" => look::arranged::Find::Field,
                        _ => look::arranged::Find::Icon,
                    };
                    own.side.width = wide;
                    own.zoom = zoom;
                });
            });
            let says = format!("{wide} wide with the {find} at {zoom}");
            begins_clear_of_them(&says, "brand", cx);
            let own = those_of_macos(&says, cx);
            let side = place("sidebar", cx).expect("the sidebar");
            let row = ["brand", "search", "new-chat"].map(|name| {
                let place = place(name, cx);
                place.unwrap_or_else(|| panic!("{says}: no {name}"))
            });
            let is_beneath = row[0].top() >= own.bottom();
            beneath += usize::from(is_beneath);
            for part in &row {
                assert!(!part.intersects(&own), "{says}: {part:?} under {own:?}");
                assert!(part.right() <= side.right(), "{says}: {part:?} in {side:?}");
            }
            for (one, next) in [(0, 1), (1, 2)] {
                let (one, next) = (row[one], row[next]);
                assert!(one.right() <= next.left() + HAIR, "{says}: {row:?}");
            }
            // Beside them the field says what it has room for. Elsewhere it is as in any list as narrow.
            if let Some(word) = place("search/word", cx).filter(|_| !is_beneath) {
                let least = LETTER * "Search".len() as f32;
                assert!(word.size.width >= px(least), "{says}: {word:?} is cut");
            }
        }
    }
    assert!(beneath > 0);
}

/// Where the window is as narrow as a phone what lies over the page lies over all of it, and stands beneath them.
#[gpui_kit::test]
fn what_fills_a_narrow_window_has_room_for_those_of_macos(cx: &mut TestAppContext) {
    let (chat, cx) = on_a_mac(cx);
    // A page in a tab of its own is as any other where the list is hidden.
    cx.update(|_, cx| {
        look::set("side.kind", "hidden", cx);
        look::set("top.tabs", false, cx);
        let id = "gone".into();
        go(
            Place::Result {
                chat: chat.clone(),
                id,
            },
            cx,
        );
    });
    begins_clear_of_them("a page an agent made", "to-list", cx);
    cx.update(|_, cx| go(Place::Chat(chat.clone()), cx));
    cx.simulate_resize(size(px(560.), px(860.)));
    begins_clear_of_them("a chat", "to-list", cx);
    cx.update(|_, cx| {
        let frame = crate::model::HasModel::model(cx).frame.clone();
        frame.update(cx, |frame, cx| {
            frame.sheet = true;
            cx.notify();
        });
    });
    begins_clear_of_them("the side panel", "panel/tabs", cx);
    // So it does over a page that a wide list at the right leaves narrow.
    cx.update(|_, cx| {
        look::set("side.kind", "list", cx);
        look::set("side.at", "right", cx);
        look::set("frame", "full", cx);
        look::change(cx, |own| own.side.width = 380.);
        panels::show(&chat, Tab::Details, Some(frame::At::new("time")), cx);
    });
    cx.simulate_resize(size(px(840.), px(860.)));
    begins_clear_of_them("the side panel beside a list", "panel/back", cx);
    // And where it leaves a little of the page in sight.
    cx.update(|_, cx| {
        look::change(cx, |own| {
            own.side.width = 204.;
            own.zoom = 2.;
        });
    });
    cx.simulate_resize(size(px(1400.), px(1400.)));
    begins_clear_of_them("the side panel over most of the page", "panel/back", cx);
    // Settings has its list at the side whatever else stands there, and its page begins there where that is at the right,
    // with what goes back.
    for (kind, side, begins) in [
        ("rail", "left", "brand"),
        ("hidden", "left", "brand"),
        ("hidden", "right", "go-back"),
    ] {
        cx.update(|_, cx| {
            look::set("side.kind", kind, cx);
            look::set("side.at", side, cx);
            look::change(cx, |own| own.zoom = 1.);
            frame::customize("row", cx);
        });
        begins_clear_of_them("Customize", begins, cx);
        cx.update(|_, cx| frame::customize("", cx));
        settle(cx);
    }
}

/// Over its graph in a low window the chat of a workflow leaves them in sight for as long as it has room itself, and
/// has them at its own end where it takes all of the page.
#[gpui_kit::test]
fn a_workflow_in_a_low_window_leaves_them_in_reach(cx: &mut TestAppContext) {
    let (_, cx) = open(workspace("world"), Place::NewChat, cx);
    if cfg!(target_os = "macos") {
        return;
    }
    cx.update(|_, cx| {
        look::set("top.tabs", false, cx);
        workflows::new_chat(cx);
    });
    let reached = |wide: f32, high: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(size(px(wide), px(high)));
        settle(cx);
        for ((name, control), own) in BUTTONS.into_iter().zip(buttons(cx)) {
            let there = area(own.center(), cx);
            assert_eq!(there, Some(control), "{name} at {wide} by {high}");
        }
        // Atop the page, and not once more beneath that.
        let atop = buttons(cx)[2].top();
        assert!(atop < px(16.), "at {wide} by {high} they are at {atop}");
    };
    for high in [340., 372., 400., 470., 480., 700.] {
        reached(560., high, cx);
        reached(700., high, cx);
    }
    // The page on which the window is customized ends with them as well.
    cx.update(|_, cx| frame::customize("composer", cx));
    for high in [640., 760., 860.] {
        reached(840., high, cx);
    }
}
