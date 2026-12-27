//! The window's own buttons (`frame/window_keys.rs`) at the end of whatever is at its top: how wide each is,
//! what the system takes it for, and that what stands beside them gives way to them.
use super::{go, open, workspace};
use crate::{
    frame,
    look::{self, arranged::Tab},
    model::Place,
    panels,
    testing::{click, place, places, settle},
    workflows,
};
use gpui_kit::{
    Bounds, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, SharedString, TestAppContext,
    VisualTestContext, WindowControlArea, point, px, size,
};
use serde_json::Value;

/// As wide as Windows has those of its own captions, which 1.x's are too.
const WIDE: Pixels = px(46.);
/// What a length may be off by, which is laid out in parts of a pixel.
const HAIR: Pixels = px(0.05);
/// As wide as each letter is in a test, at the size of the window's own.
const LETTER: f32 = 13. * 0.6;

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

fn near(one: Pixels, other: Pixels) -> bool {
    (one - other).abs() <= HAIR
}

/// Each is as wide as the system's, from the upper edge of what they stand in down, and the last of them ends
/// where that does: in its very corner a press closes the window.
#[gpui_kit::test]
fn they_are_as_wide_as_the_systems_in_every_arrangement(cx: &mut TestAppContext) {
    let world = workspace("world");
    let (chat, flow) = (name(&world, "/tide"), name(&world, "/flows/ship"));
    let (_, cx) = open(world, Place::Chat(chat.clone()), cx);
    cx.simulate_resize(size(px(1294.), px(860.)));
    let places: [(&str, Place); 3] = [
        ("a chat", Place::Chat(chat)),
        ("a page", Place::Now),
        ("a workflow", Place::Workflow(flow)),
    ];
    for (tabs, frame, side, panel) in [
        (true, "inset", "left", "right"),
        (true, "full", "left", "right"),
        (true, "inset", "right", "right"),
        (false, "inset", "left", "right"),
        (false, "full", "left", "right"),
        (false, "inset", "right", "right"),
        (false, "inset", "left", "bottom"),
    ] {
        cx.update(|_, cx| {
            look::set("top.tabs", tabs, cx);
            look::set("frame", frame, cx);
            look::set("side.at", side, cx);
            look::set("panel.at", panel, cx);
        });
        for (called, to) in &places {
            let says = format!("{called}, tabs: {tabs}, {frame}, side: {side}, panel: {panel}");
            cx.update(|_, cx| go(to.clone(), cx));
            settle(cx);
            let ends = place(if tabs { "tabs" } else { "sheet" }, cx).expect("the top");
            let own = buttons(cx);
            let head = if tabs { ends.size.height } else { px(46.) };
            for (at, own) in own.iter().enumerate() {
                assert!(near(own.size.width, WIDE), "{says}: {own:?}");
                assert!(near(own.top(), ends.top()), "{says}: {own:?} in {ends:?}");
                assert!(near(own.size.height, head), "{says}: {own:?} in {ends:?}");
                let before = own.left() - WIDE * at as f32;
                assert!(near(before, ends.right() - WIDE * 3.), "{says}: {own:?}");
            }
            // To its first and its last pixel, but where the edge of a sidebar beside it is dragged.
            let edge = px(if side == "right" { 6. } else { 1. });
            for (own, (_, is)) in own.iter().zip(BUTTONS) {
                for x in [own.left() + px(1.), own.right() - edge] {
                    let now = area(point(x, own.center().y), cx);
                    assert_eq!(now, Some(is), "{says}: at {x} of {own:?}");
                }
            }
        }
    }
}

/// Customize stands at the end of the window, and what it lies beside keeps them.
#[gpui_kit::test]
fn they_stay_while_the_window_is_customized(cx: &mut TestAppContext) {
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let (_, cx) = open(world, Place::Chat(chat), cx);
    cx.simulate_resize(size(px(1900.), px(900.)));
    cx.update(|_, cx| frame::customize("", cx));
    for tabs in [true, false] {
        cx.update(|_, cx| look::set("top.tabs", tabs, cx));
        settle(cx);
        assert!(place("panel/close", cx).is_some(), "the panel gave way");
        let ends = place(if tabs { "tabs" } else { "sheet" }, cx).expect("the top");
        assert!(ends.right() < px(1600.), "Customize is not there: {ends:?}");
        let own = buttons(cx);
        assert!(
            near(own[0].left(), ends.right() - WIDE * 3.),
            "{own:?} in {ends:?}"
        );
        assert_eq!(area(own[2].center(), cx), Some(WindowControlArea::Close));
    }
}

/// The tabs `names` of the head that holds the row `row`, in the order they stand.
fn tabs(row: &str, names: &[&str], cx: &mut VisualTestContext) -> Vec<(String, Bounds<Pixels>)> {
    let within = place(row, cx).unwrap_or_else(|| panic!("there is no {row}"));
    let all = places("tab/", cx).into_iter().filter(|(name, own)| {
        names.contains(&&name["tab/".len()..]) && near(own.center().y, within.center().y)
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|(_, own)| own.left());
    let own: Vec<&str> = all.iter().map(|(name, _)| &name["tab/".len()..]).collect();
    assert_eq!(own, names);
    all
}

/// A head that has a row of tabs beside the window's buttons, with what closes what it is of.
struct Head {
    row: &'static str,
    names: &'static [&'static str],
    /// What each takes beside its name at least.
    around: f32,
    closes: &'static str,
}

/// Whether the tab `chosen` shows whole in its row, each has room for its name, and none runs into another,
/// into what closes them or into the window's buttons.
#[track_caller]
fn give_way(head: &Head, chosen: &str, cx: &mut VisualTestContext) {
    let &Head {
        row,
        names,
        around,
        closes,
    } = head;
    let all = tabs(row, names, cx);
    for (name, own) in &all {
        let least = px(LETTER * (name.len() - "tab/".len()) as f32 + around);
        assert!(own.size.width >= least - HAIR, "{name} is cut: {own:?}");
    }
    for pair in all.windows(2) {
        let [(one, left), (other, right)] = pair else {
            unreachable!()
        };
        assert!(
            left.right() <= right.left() + HAIR,
            "{one} {left:?} runs into {other} {right:?}"
        );
    }
    let (within, closes) = (place(row, cx).unwrap(), place(closes, cx).unwrap());
    let [first, .., last] = buttons(cx);
    let window = cx.update(|window, _| window.viewport_size());
    assert!(
        within.right() <= closes.left() + HAIR,
        "{within:?} runs into {closes:?}"
    );
    assert!(
        closes.right() <= first.left() + HAIR,
        "{closes:?} runs into {first:?}"
    );
    assert!(
        last.right() <= window.width,
        "{last:?} is out of the window"
    );
    let (_, own) = all
        .iter()
        .find(|(name, _)| name[4..] == *chosen)
        .expect(chosen);
    // One longer than the row begins there.
    let ends = own.right() <= within.right() + HAIR || own.size.width > within.size.width;
    let shows = own.left() >= within.left() - HAIR && ends;
    assert!(shows, "{chosen} is out of sight: {own:?} in {within:?}");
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
        cx.update(|_, cx| look::set("panel.width", wide, cx));
        for (tab, name) in [
            (Tab::Details, "Details"),
            (Tab::Work, "Work"),
            (Tab::Results, "Results"),
        ] {
            shows(tab, cx);
            give_way(&head, name, cx);
        }
    }
    // Made narrower, the one that shows stays in view.
    shows(Tab::Details, cx);
    for wide in [400., 320., 250.] {
        cx.update(|_, cx| look::set("panel.width", wide, cx));
        settle(cx);
        give_way(&head, "Details", cx);
    }
    // Where its reader has them, whatever is drawn anew.
    let within = place("panel/tabs", cx).unwrap();
    cx.simulate_mouse_move(within.center(), None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: within.center(),
        delta: ScrollDelta::Pixels(point(px(400.), px(0.))),
        ..ScrollEvent::default()
    });
    settle(cx);
    let there = tabs(head.row, head.names, cx);
    assert!(
        near(there[0].1.left(), within.left()),
        "{there:?} in {within:?}"
    );
    cx.update(|window, _| window.refresh());
    settle(cx);
    assert_eq!(tabs(head.row, head.names, cx), there);
}

/// In a window too narrow for both the panel lies over the page, whose head ends with them: they end its own
/// then, and what closes it is none of them.
#[gpui_kit::test]
fn a_side_panel_over_the_page_ends_with_them(cx: &mut TestAppContext) {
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
            assert!(
                own.left() > panel.left() && near(own.top(), panel.top()),
                "{own:?}"
            );
            assert_eq!(area(own.center(), cx), Some(is));
        }
        let closes = place("panel/close", cx).unwrap().center();
        assert_eq!(area(closes, cx), None, "a press there is the window's");
        click("panel/close", cx);
        assert_eq!(place("panel/close", cx), None);
        assert!(near(buttons(cx)[2].right(), sheet.right()));
    }
}

/// As those beside a workflow's graph do.
#[gpui_kit::test]
fn the_tabs_beside_a_workflow_give_way_to_them(cx: &mut TestAppContext) {
    let head = Head {
        row: "side/tabs",
        names: &["Workflow", "Runs", "Chat"],
        around: 18.,
        closes: "side/close",
    };
    let world = workspace("world");
    let flow = name(&world, "/flows/ship");
    let (_, cx) = open(world, Place::NewChat, cx);
    cx.simulate_resize(size(px(1294.), px(860.)));
    cx.update(|_, cx| {
        look::set("top.tabs", false, cx);
        workflows::open(&flow, cx);
    });
    settle(cx);
    for wide in [230., 300., 400., 480.] {
        cx.update(|_, cx| look::set("panel.width", wide, cx));
        settle(cx);
        give_way(&head, "Workflow", cx);
    }
}
