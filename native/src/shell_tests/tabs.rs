//! The tabs above the page: the room they have and how many there are say how wide each is, and nothing
//! that goes on in one of them. Past the narrowest they scroll, and each end counts those out of sight.
use super::{chat, chats_of, open};
use crate::{
    model::{HasModel, How, Nav, Place},
    testing::{click, keys, place, places, reads, settle, turn, wheel},
};
use gpui_kit::{
    Bounds, Context, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    point, px, size,
};
use serde_json::json;

/// As narrow as the sheet lets a tab get, and as wide.
const LEAST: f32 = 120.;
const FULL: f32 = 212.;

fn on(chat: &str) -> Place {
    Place::Chat(chat.to_owned().into())
}

/// Whether both are at the same place, a pixel of the display aside: what is scrolled is by whole ones.
fn near(one: Pixels, other: Pixels) -> bool {
    (one - other).abs() <= px(1.)
}

fn nav<T>(cx: &mut VisualTestContext, does: impl FnOnce(&mut Nav, &mut Context<Nav>) -> T) -> T {
    let told = cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, does)
    });
    settle(cx);
    told
}

/// The tabs in their order, by their ids.
fn ids(cx: &mut VisualTestContext) -> Vec<u64> {
    cx.update(|_, cx| {
        let tabs = cx.model().nav.read(cx).tabs().iter();
        tabs.map(|tab| tab.id).collect()
    })
}

/// Where each tab lies, from the left.
fn tabs(cx: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    let ids = ids(cx);
    let lies = places("tab-", cx);
    let lies = |id: u64| {
        let name = format!("tab-{id}");
        let own = lies.iter().find(|(own, _)| *own == name);
        own.expect("a tab").1
    };
    ids.into_iter().map(lies).collect()
}

fn widths(cx: &mut VisualTestContext) -> Vec<f32> {
    let tabs = tabs(cx).into_iter();
    tabs.map(|tab| tab.size.width.as_f32()).collect()
}

fn opens_apart(place: Place, cx: &mut VisualTestContext) {
    nav(cx, |nav, cx| nav.go_as(place, How { apart: true }, cx));
}

/// A window with `count` chats in tabs of their own, called `0-chat` and so on, of which the last shows.
fn with_tabs(count: usize, cx: &mut TestAppContext) -> &mut VisualTestContext {
    let names: Vec<String> = (0..count).map(|at| format!("{at}-chat")).collect();
    let title = |at: usize| format!("Number {at}{}", " of the tide".repeat(at % 4));
    let chats = names.iter().enumerate();
    let chats = chats.map(|(at, id)| chat(id, "14:00", json!({ "title": title(at) })));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), on(&names[0]), cx);
    for id in &names[1..] {
        opens_apart(on(id), cx);
    }
    cx
}

/// What the strip shows of its tabs, and how many it counts out of sight at either end, each with where
/// what counts them lies.
struct Strip {
    view: Bounds<Pixels>,
    before: (usize, Option<Bounds<Pixels>>),
    after: (usize, Option<Bounds<Pixels>>),
}

fn strip(cx: &mut VisualTestContext) -> Strip {
    let [before, after] = ["tabs-before", "tabs-after"].map(|name| place(name, cx));
    let told = reads(cx).into_iter();
    let told = told.filter_map(|line| {
        let line = line.strip_prefix("Button ")?;
        let count = line
            .strip_suffix(" more tabs")
            .or(line.strip_suffix(" more tab"))?;
        count.parse().ok()
    });
    let mut told = told.collect::<Vec<usize>>().into_iter();
    let mut count = |own: Option<Bounds<Pixels>>| own.map_or(0, |_| told.next().expect("a count"));
    let counts = (count(before), count(after));
    assert_eq!(told.next(), None);
    Strip {
        view: place("tabs-strip", cx).expect("the strip"),
        before: (counts.0, before),
        after: (counts.1, after),
    }
}

/// Whether the tab at `at` lies whole in the strip, with nothing of what counts the others over it.
fn is_clear(at: usize, cx: &mut VisualTestContext) -> bool {
    let (strip, tab) = (strip(cx), tabs(cx)[at]);
    let from = strip.before.1.map_or(strip.view.left(), |own| own.right());
    let to = strip.after.1.map_or(strip.view.right(), |own| own.left());
    tab.left() >= from - px(0.1) && tab.right() <= to + px(0.1)
}

/// How far the strip is scrolled: where its first tab lies.
fn first(cx: &mut VisualTestContext) -> f32 {
    let left = strip(cx).view.left();
    (tabs(cx)[0].left() - left).as_f32()
}

fn shows(cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| {
        let nav = cx.model().nav.read(cx);
        let at = nav.tabs().iter().position(|tab| tab.id == nav.tab());
        at.expect("one shows")
    })
}

/// Asked for on 2026-12-27: "Can you make the tabs width fixed so it doesn't grow up while I'm writing a
/// draft".
#[gpui_kit::test]
fn a_tab_is_as_wide_whatever_it_is_called(cx: &mut TestAppContext) {
    let long = "A chat with a name that is far longer than any tab above the page can ever be";
    let chats = [
        chat("a", "14:00", json!({ "title": "Go" })),
        chat("b", "13:00", json!({ "title": long })),
    ];
    let (_, cx) = open(chats_of(chats.into(), json!({})), on("a"), cx);
    assert_eq!(widths(cx), [FULL]);
    opens_apart(on("b"), cx);
    assert_eq!(widths(cx), [FULL; 2]);
    // The draft gives its tab a name that grows with every word.
    click("new-tab", cx);
    let before = tabs(cx);
    assert_eq!(widths(cx), [FULL; 3]);
    let new = place("new-tab", cx);
    click("message", cx);
    let mut draft = String::new();
    for word in "Can you make the tabs as wide as one another, whatever I write?".split(' ') {
        let word = if draft.is_empty() {
            word.to_owned()
        } else {
            format!(" {word}")
        };
        cx.simulate_input(&word);
        settle(cx);
        draft += &word;
        let told = reads(cx);
        assert!(told.contains(&format!("Tab {draft}")), "{draft}: {told:#?}");
        assert_eq!(tabs(cx), before, "{draft}");
        assert_eq!(place("new-tab", cx), new, "{draft}");
    }
}

/// They get narrower as others open, all at once and alike, and have their width back with the room.
#[gpui_kit::test]
fn tabs_share_the_room_there_is(cx: &mut TestAppContext) {
    let cx = with_tabs(1, cx);
    let mut last = FULL;
    for page in [Place::Now, Place::Usage, Place::Settings, Place::NewChat] {
        opens_apart(page, cx);
        let all = widths(cx);
        assert!(all.iter().all(|own| (own - all[0]).abs() < 0.05), "{all:?}");
        assert!(all[0] <= last && all[0] >= LEAST, "{all:?} after {last}");
        last = all[0];
    }
    assert!(last < FULL, "all of them had room");
    assert_eq!((strip(cx).before.0, strip(cx).after.0), (0, 0));
    cx.simulate_resize(size(px(2560.), px(900.)));
    settle(cx);
    assert_eq!(widths(cx), [FULL; 5]);
    cx.simulate_resize(size(px(1200.), px(900.)));
    settle(cx);
    assert_eq!(widths(cx)[0], last);
}

#[gpui_kit::test]
fn what_has_no_room_is_counted_at_the_ends(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    assert!(
        widths(cx).iter().all(|own| (own - LEAST).abs() < 0.05),
        "{:?}",
        widths(cx)
    );
    // The button for another stands beside the strip, which ends with its last tab.
    let ends = strip(cx);
    let new = place("new-tab", cx).unwrap();
    assert!(new.left() >= ends.view.right() && new.left() < ends.view.right() + px(8.));
    assert!(near(tabs(cx)[13].right(), ends.view.right()));
    assert_eq!(ends.after.0, 0);
    let seen = 14 - ends.before.0;
    assert!((5..9).contains(&seen), "{seen} are in sight");
    // Whichever is gone to comes into sight, however that is done, and those beside it are told of.
    for at in [0, 7, 3, 12, 5, 13, 6, 0, 13] {
        nav(cx, |nav, cx| nav.go(on(&format!("{at}-chat")), cx));
        assert_eq!(shows(cx), at);
        assert!(is_clear(at, cx), "{at} is not clear");
        let ends = strip(cx);
        let seen = 14 - ends.before.0 - ends.after.0;
        assert!((5..9).contains(&seen), "{seen} are in sight at {at}");
        assert!(ends.before.0 <= at && ends.after.0 <= 13 - at);
    }
    // And so does another beside the one that shows.
    nav(cx, |nav, cx| nav.go(on("6-chat"), cx));
    click("new-tab", cx);
    assert_eq!((shows(cx), ids(cx).len()), (7, 15));
    assert!(is_clear(7, cx));
}

#[gpui_kit::test]
fn the_wheel_moves_the_tabs(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let from = first(cx);
    let over = format!("tab-{}", ids(cx)[2]);
    // A notch goes as far as anywhere else, down to the right and up to the left.
    turn(&over, 1., cx);
    assert!((first(cx) - from + 100.).abs() < 0.5, "{}", first(cx));
    turn(&over, 2., cx);
    assert!((first(cx) - from + 300.).abs() < 0.5, "{}", first(cx));
    assert_eq!(strip(cx).before.0, 3);
    // It stays where its reader scrolled it to, whatever goes on in the tabs, and so does what it shows.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |_, cx| cx.notify());
    });
    settle(cx);
    cx.simulate_resize(size(px(1180.), px(900.)));
    settle(cx);
    assert!((first(cx) - from + 300.).abs() < 0.5, "{}", first(cx));
    assert_eq!(shows(cx), 0);
    // Its own fingers on a touchpad move it as they do, and it ends where the tabs do.
    let over = format!("tab-{}", ids(cx)[5]);
    wheel(&over, -40., cx);
    assert!((first(cx) - from + 260.).abs() < 0.5, "{}", first(cx));
    wheel(&over, 9000., cx);
    assert!(near(tabs(cx)[13].right(), strip(cx).view.right()));
    assert_eq!(strip(cx).after.0, 0);
    // The one that shows comes back into sight as another chat takes its room.
    nav(cx, |nav, cx| nav.go(Place::Usage, cx));
    assert_eq!(shows(cx), 0);
    assert!(is_clear(0, cx));
}

#[gpui_kit::test]
fn a_press_on_a_count_lists_those_out_of_sight(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("6-chat"), cx));
    let ends = strip(cx);
    let (before, after) = (ends.before.0, ends.after.0);
    assert!(before > 1 && after > 1, "{before} and {after}");
    let listed = |cx: &mut VisualTestContext| -> Vec<String> {
        let told = reads(cx).into_iter();
        let told = told.filter_map(|line| Some(line.strip_prefix("MenuItemRadio ")?.to_owned()));
        told.collect()
    };
    let title = |at: usize| format!("Number {at}{}", " of the tide".repeat(at % 4));
    let titles = |from: usize, to: usize| (from..to).map(title).collect::<Vec<_>>();
    click("tabs-before", cx);
    assert_eq!(listed(cx), titles(0, before));
    // The same button puts it away.
    click("tabs-before", cx);
    assert!(listed(cx).is_empty());
    click("tabs-after", cx);
    assert_eq!(listed(cx), titles(14 - after, 14));
    // One goes there, by its whole name, and has the keyboard in its message.
    click(&format!("menu/{}", title(12)), cx);
    assert!(listed(cx).is_empty());
    assert_eq!(shows(cx), 12);
    assert!(is_clear(12, cx));
    let writes = super::on(cx);
    assert_eq!(writes.as_deref(), Some("MultilineTextInput Message"));
    // Another can be closed there, and the list stays for the next.
    click("tabs-before", cx);
    let all = listed(cx);
    let gone = ids(cx)[1];
    click(&format!("close-line-{gone}"), cx);
    assert!(!ids(cx).contains(&gone));
    assert_eq!(listed(cx).len(), all.len() - 1);
    assert_eq!(shows(cx), 11);
    // As the last of them goes, so does the list.
    for id in ids(cx).into_iter().take(all.len() - 1) {
        click(&format!("close-line-{id}"), cx);
    }
    assert!(listed(cx).is_empty());
    assert!(place("menu", cx).is_none());
}

/// The next has its own × where the pointer is, until that leaves them.
#[gpui_kit::test]
fn the_others_wait_for_the_pointer_after_it_closed_one(cx: &mut TestAppContext) {
    let cx = with_tabs(6, cx);
    let wide = widths(cx)[0];
    assert!(wide > LEAST && wide < FULL, "{wide}");
    let all = ids(cx);
    let at = place(&format!("close-tab-{}", all[1]), cx).unwrap();
    for (gone, next) in [(all[1], all[2]), (all[2], all[3])] {
        click(&format!("close-tab-{gone}"), cx);
        assert!(widths(cx).iter().all(|own| (own - wide).abs() < 0.05));
        assert_eq!(place(&format!("close-tab-{next}"), cx), Some(at));
    }
    // It leaves for the page.
    cx.simulate_mouse_move(point(px(700.), px(500.)), None, Modifiers::default());
    settle(cx);
    assert!(widths(cx)[0] > wide + 20., "{:?}", widths(cx));
    // The middle button does the same, and another that opens has the room at once.
    let cx_wide = widths(cx)[0];
    opens_apart(Place::Usage, cx);
    opens_apart(Place::Now, cx);
    let wide = widths(cx)[0];
    assert!(wide < cx_wide);
    let closed = tabs(cx)[2].center();
    middle(closed, cx);
    assert_eq!(widths(cx).len(), 5);
    assert!(widths(cx).iter().all(|own| (own - wide).abs() < 0.05));
    opens_apart(Place::Settings, cx);
    opens_apart(Place::NewChat, cx);
    let all = widths(cx);
    assert!(all.iter().all(|own| (own - all[0]).abs() < 0.05) && all[0] < wide);
    // Without the pointer nobody waits.
    let wide = widths(cx)[0];
    keys("ctrl-w", cx);
    assert!(widths(cx)[0] > wide);
}

/// The one that shows is not lost as the window gets narrower or others go, but it stays away for whoever
/// scrolled it there.
#[gpui_kit::test]
fn the_tab_that_shows_stays_in_sight(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("8-chat"), cx));
    for wide in [1500., 1300., 1120., 1000., 940., 1400., 2560., 980.] {
        cx.simulate_resize(size(px(wide), px(900.)));
        settle(cx);
        assert!(is_clear(8, cx), "{wide} wide");
    }
    cx.simulate_resize(size(px(1200.), px(900.)));
    settle(cx);
    for at in (0..8).rev() {
        let id = ids(cx)[at];
        nav(cx, |nav, cx| nav.close_tab(id, cx));
        assert_eq!(shows(cx), at);
        assert!(is_clear(at, cx), "{at}");
    }
}

/// The window opens its tabs of the last time with the one that shows in sight from the first frame.
#[gpui_kit::test]
fn the_tabs_of_the_last_time_stand_at_once(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..14).map(|at| format!("{at}-chat")).collect();
    let chats = names.iter().map(|id| chat(id, "14:00", json!({})));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), Place::NewChat, cx);
    let kept: Vec<_> = names
        .iter()
        .map(|id| json!({ "place": { "page": "chat", "id": id }, "shows": id == "9-chat" }))
        .collect();
    let kept = json!({ "version": 2, "tabs": kept }).to_string();
    cx.update(|_, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            let shown = nav.read_tabs(&kept, |_| true, cx);
            nav.go(shown.unwrap(), cx);
        });
    });
    cx.run_until_parked();
    let stands = |cx: &mut VisualTestContext| {
        let [view, before, after] =
            ["tabs-strip", "tabs-before", "tabs-after"].map(|name| place(name, cx).unwrap());
        (view, before, after, tabs(cx))
    };
    let first = stands(cx);
    assert_eq!(shows(cx), 9);
    settle(cx);
    assert_eq!(stands(cx), first);
    assert!(is_clear(9, cx));
}

/// Presses the middle button.
fn middle(at: Point<Pixels>, cx: &mut VisualTestContext) {
    let none = Modifiers::default();
    cx.simulate_mouse_move(at, None, none);
    cx.simulate_mouse_down(at, MouseButton::Middle, none);
    cx.simulate_mouse_up(at, MouseButton::Middle, none);
    settle(cx);
}

/// The same button closes a tab in the list of those out of sight, which is longer here than the window is
/// high.
#[gpui_kit::test]
fn the_middle_button_closes_a_tab_in_a_long_list(cx: &mut TestAppContext) {
    let cx = with_tabs(40, cx);
    cx.simulate_resize(size(px(1200.), px(620.)));
    settle(cx);
    click("tabs-before", cx);
    for left in [39, 38] {
        let gone = ids(cx)[3];
        let line = place(&format!("tab-line-{gone}"), cx).unwrap();
        middle(line.center(), cx);
        assert_eq!(ids(cx).len(), left);
        assert!(!ids(cx).contains(&gone));
        assert!(place("panning", cx).is_none());
    }
    assert!(place("menu", cx).is_some());
}

/// The middle button opens a chat of the sidebar in a tab of its own, however long the list is that it would
/// scroll anywhere else.
#[gpui_kit::test]
fn the_middle_button_opens_a_tab_from_a_long_list(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..60).map(|at| format!("{at}-chat")).collect();
    let chats = names.iter().map(|id| chat(id, "14:00", json!({})));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), on("0-chat"), cx);
    for count in 2..5 {
        let row = places("chat:", cx).into_iter().find(|(name, at)| {
            let id = name.strip_prefix("chat:").unwrap_or_default();
            let is_row = names.iter().any(|own| own == id);
            let seen = at.top() > px(200.) && at.bottom() < px(800.);
            is_row && seen && !is_open(id, cx)
        });
        let (name, at) = row.expect("a chat in sight that has no tab");
        middle(at.center(), cx);
        assert_eq!(ids(cx).len(), count, "{name}");
        assert!(is_open(&name["chat:".len()..], cx));
        // And nothing goes on scrolling with the pointer.
        cx.simulate_mouse_move(
            at.center() + point(px(0.), px(90.)),
            None,
            Modifiers::default(),
        );
        settle(cx);
        assert!(place("panning", cx).is_none());
    }
}

fn is_open(id: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| {
        let nav = cx.model().nav.read(cx);
        nav.tabs().iter().any(|tab| tab.place == on(id))
    })
}

fn press(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
}

fn drag(to: Point<Pixels>, cx: &mut VisualTestContext) {
    let held = Some(MouseButton::Left);
    // Several moves come to a frame, as from a mouse that tells a thousand times a second.
    for _ in 0..3 {
        cx.simulate_mouse_move(to, held, Modifiers::default());
    }
    settle(cx);
}

#[gpui_kit::test]
fn a_tab_is_dragged_among_the_others(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let (before, lies) = (ids(cx), tabs(cx));
    let held = before[1];
    let at = |tab: usize, share: f32| {
        let own = lies[tab];
        point(own.left() + own.size.width * share, own.center().y)
    };
    press(at(1, 0.3), cx);
    // Only past the middle of another.
    drag(at(2, 0.4), cx);
    assert_eq!(ids(cx), before);
    drag(at(2, 0.6), cx);
    assert_eq!(ids(cx)[..4], [before[0], before[2], held, before[3]]);
    drag(at(4, 0.6), cx);
    assert_eq!(ids(cx)[4], held);
    drag(at(1, 0.4), cx);
    assert_eq!(ids(cx), before);
    // At the end the strip goes on under it, as far as there are any.
    let view = strip(cx).view;
    drag(point(view.right() - px(2.), view.center().y), cx);
    for _ in 0..6 {
        settle(cx);
    }
    assert_eq!(strip(cx).after.0, 0);
    let last = ids(cx).into_iter().position(|id| id == held).unwrap();
    assert!(last >= 12, "it came to {last}");
    let end = tabs(cx)[13].center();
    drag(point(view.right() - px(20.), end.y), cx);
    assert_eq!(ids(cx)[13], held);
    // It opens nothing as it is let go of, and nothing moves after.
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert_eq!(shows(cx), 0);
    let stands = tabs(cx);
    cx.simulate_mouse_move(view.center(), None, Modifiers::default());
    settle(cx);
    assert_eq!(tabs(cx), stands);
}

/// Every tab can be come to with the keyboard, and lies clear of what counts the others as it is.
#[gpui_kit::test]
fn the_keyboard_brings_a_tab_into_sight(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let mut came = Vec::new();
    for _ in 0..300 {
        keys("tab", cx);
        let Some(name) = super::on(cx) else { continue };
        if let Some(title) = name.strip_prefix("Tab Number ") {
            let at: usize = title.split(' ').next().unwrap().parse().unwrap();
            assert!(is_clear(at, cx), "{at} is not clear");
            came.push(at);
        }
        if came.last() == Some(&13) {
            break;
        }
    }
    assert_eq!(came, (0..14).collect::<Vec<_>>());
}
