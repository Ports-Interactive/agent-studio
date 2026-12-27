//! The window's own buttons (`frame/window_keys.rs`) at the end of whatever is at its top: how wide each is,
//! what the system takes it for, and that what stands beside them gives way to them. macOS draws its own, at
//! the other end.
use super::{go, open, workspace};
use crate::{
    frame,
    look::{self, arranged::Tab},
    model::Place,
    panels,
    testing::{click, place, places, reads, settle},
    workflows,
};
use gpui_kit::{
    Bounds, Modifiers, Pixels, Point, ScrollDelta, ScrollEvent, SharedString, TestAppContext,
    VisualTestContext, WindowControlArea, point, px, size,
};
use serde_json::{Value, json};

/// As wide as Windows has those of its own captions, which 1.x's are too.
const WIDE: Pixels = px(46.);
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

/// Each is as wide as the system's, from the upper edge of what they stand in down, and the last of them ends
/// where that does: in its very corner a press closes the window. Nothing pushes them out of a window that is
/// narrower than any, as one is that is zoomed in, beside a sidebar as wide as it can be made.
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
        ("a page with tabs", Place::Usage),
        ("a workflow", Place::Workflow(flow)),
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
        for (called, to) in &places {
            let says = format!(
                "{called}, {wide} wide, tabs: {tabs}, {frame}, side: {side}, panel: {panel}"
            );
            cx.update(|_, cx| go(to.clone(), cx));
            settle(cx);
            let ends = place(if tabs { "tabs" } else { "sheet" }, cx).expect("the top");
            let own = buttons(cx);
            let head = if tabs { ends.size.height } else { px(46.) };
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

/// Customize stands at the end of the window, and what it lies beside keeps them, also where the sidebar leaves
/// that less room than they take.
#[gpui_kit::test]
fn they_stay_while_the_window_is_customized(cx: &mut TestAppContext) {
    if cfg!(target_os = "macos") {
        return;
    }
    let world = workspace("world");
    let chat = name(&world, "/tide");
    let (_, cx) = open(world, Place::Chat(chat), cx);
    cx.update(|_, cx| frame::customize("", cx));
    for (wide, sidebar, with_panel) in [(1900., 284., true), (900., 440., false)] {
        cx.simulate_resize(size(px(wide), px(900.)));
        cx.update(|_, cx| look::set("side.width", sidebar, cx));
        for tabs in [true, false] {
            cx.update(|_, cx| look::set("top.tabs", tabs, cx));
            settle(cx);
            let has_panel = place("panel/close", cx).is_some();
            assert_eq!(has_panel, with_panel, "{wide} wide");
            let ends = place(if tabs { "tabs" } else { "sheet" }, cx).expect("the top");
            let studio = px(wide) - ends.right();
            assert!(studio > px(300.), "Customize is not there: {ends:?}");
            let own = buttons(cx);
            let first = ends.right() - WIDE * 3.;
            assert!(near(own[0].left(), first), "{own:?} in {ends:?}");
            assert_eq!(area(own[2].center(), cx), Some(WindowControlArea::Close));
            are_told_once("customized", cx);
        }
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
        let begins = own.left() >= row.left() - HAIR;
        let shows = match own.size.width > row.size.width {
            true => near(own.left(), row.left()),
            false => begins && own.right() <= row.right() + HAIR,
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
