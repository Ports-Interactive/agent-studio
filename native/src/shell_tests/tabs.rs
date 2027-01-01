//! The tabs above the page: the room they have and how many there are say how wide each is, and nothing
//! that goes on in one of them. Past the narrowest they scroll, and each end counts those out of sight.
use super::{chat, chats_of, open};
use crate::{
    frame, look,
    model::{HasModel, How, Nav, Place},
    testing::{click, focused, keys, place, places, reads, settle, turn, wheel},
    ui::Measures,
};
use gpui_kit::{
    Bounds, Context, InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, WindowControlArea, accesskit, point, px, size,
};
use serde_json::json;
use std::time::Duration;

/// As narrow as the sheet lets a tab get, and as wide.
const LEAST: f32 = 120.;
const FULL: f32 = 212.;
/// So much at the left lies beneath what counts those there, whose button is a part of that.
const COVERS: f32 = 72.;
/// What the tabs have more on a Mac, whose window's own buttons are not at their end.
const KEYS: f32 = if cfg!(target_os = "macos") { 138. } else { 0. };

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
    nav(cx, |nav, cx| nav.go_as(place, How::Apart, cx));
}

/// A window with `count` chats in tabs of their own, called `0-chat` and so on, of which the last shows.
fn with_tabs(count: usize, cx: &mut TestAppContext) -> &mut VisualTestContext {
    let names: Vec<String> = (0..count).map(|at| format!("{at}-chat")).collect();
    let title = |at: usize| format!("Number {at}{}", " of the tide".repeat(at % 4));
    let chats = names.iter().enumerate();
    let chats = chats.map(|(at, id)| chat(id, "14:00", json!({ "title": title(at) })));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), on(&names[0]), cx);
    nav(cx, |nav, cx| {
        for id in &names[1..] {
            nav.go_as(on(id), How::Apart, cx);
        }
    });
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
    let told = reads(cx);
    let mut end = |name: &str, side: &str| {
        let own = place(name, cx);
        let counts = told.iter().filter_map(|line| {
            let line = line.strip_prefix("Button ")?.strip_suffix(side)?;
            let line = line.strip_suffix(" more tabs");
            line.or(line.is_none().then_some("1"))?
                .parse::<usize>()
                .ok()
        });
        let counts: Vec<_> = counts.collect();
        assert_eq!(counts.len(), usize::from(own.is_some()), "{side}: {told:?}");
        (counts.first().copied().unwrap_or_default(), own)
    };
    let before = end("tabs-before", " to the left");
    let after = end("tabs-after", " to the right");
    Strip {
        view: place("tabs-strip", cx).expect("the strip"),
        before,
        after,
    }
}

/// Whether the tab at `at` lies whole in the strip, with nothing of what counts the others over it.
fn is_clear(at: usize, cx: &mut VisualTestContext) -> bool {
    let tab = tabs(cx)[at];
    lies_clear(tab, cx)
}

fn lies_clear(own: Bounds<Pixels>, cx: &mut VisualTestContext) -> bool {
    let strip = strip(cx);
    let view = strip.view;
    // Where there is less beside the tab that shows, it is the button alone.
    let covers = COVERS.min((view.size.width.as_f32() - LEAST) / 2.);
    let covers = |own: Bounds<Pixels>| own.right().max(view.left() + px(covers));
    let from = strip.before.1.map_or(view.left(), covers);
    let to = strip.after.1.map_or(view.right(), |own| own.left());
    own.left() >= from - px(0.1) && own.right() <= to + px(0.1)
}

/// How far the strip is scrolled: where its first tab lies.
fn first(cx: &mut VisualTestContext) -> f32 {
    let left = place("tabs-strip", cx).expect("the strip").left();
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

/// What counts those out of sight has the light of one that asks for its reader, from the frame on in which
/// that does.
#[gpui_kit::test]
fn a_count_has_the_light_of_one_that_asks(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..14).map(|at| format!("{at}-chat")).collect();
    let mut chats: Vec<_> = names
        .iter()
        .map(|id| chat(id, "14:00", json!({})))
        .collect();
    let reply = &mut chats[12]["messages"][1];
    (reply["status"], reply["durationMs"]) = ("running".into(), json!(null));
    let live = json!([{ "runId": "12-chat-run", "conversationId": "12-chat" }]);
    let more = json!({ "answers": { "live_runs": live } });
    let (staged, cx) = open(chats_of(chats, more), on("0-chat"), cx);
    nav(cx, |nav, cx| {
        for id in &names[1..] {
            nav.go_as(on(id), How::Apart, cx);
        }
        nav.go(on("0-chat"), cx);
    });
    let before = strip(cx).after.1.expect("a count").size.width;
    let question = json!({ "id": "ask", "revision": 1, "status": "pending", "questions": [
        { "id": "where", "header": "Where", "question": "Where does it keep them?",
            "multiSelect": false, "options": [{ "label": "Disk", "description": "" }] }] });
    cx.update(|_, cx| cx.global_mut::<Measures>().0.clear());
    let asks = json!({ "kind": "question", "question": question });
    staged.says("12-chat-run", vec![asks]);
    cx.run_until_parked();
    // As it was drawn, with nothing asking for another frame.
    let now = cx.update(|_, cx| cx.global::<Measures>().0.get("tabs-after").copied());
    let now = now.expect("the count").size.width;
    assert!(now > before + px(14.), "{now:?} after {before:?}");
}

/// The next has its own × where the pointer is, until that leaves them.
#[gpui_kit::test]
fn the_others_wait_for_the_pointer_after_it_closed_one(cx: &mut TestAppContext) {
    let cx = with_tabs(6, cx);
    // As wide as six have room in without scrolling.
    cx.simulate_resize(size(px(1240.), px(900.)));
    settle(cx);
    let are = |wide: f32, cx: &mut VisualTestContext| {
        let all = widths(cx);
        all.iter().all(|own| (own - wide).abs() < 0.05)
    };
    let leaves = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(point(px(700.), px(500.)), None, Modifiers::default());
        settle(cx);
    };
    let of_six = widths(cx)[0];
    assert!(of_six > LEAST && of_six < FULL, "{of_six}");
    let all = ids(cx);
    let at = place(&format!("close-tab-{}", all[1]), cx).unwrap();
    for (gone, next) in [(all[1], all[2]), (all[2], all[3])] {
        click(&format!("close-tab-{gone}"), cx);
        assert!(are(of_six, cx), "{:?}", widths(cx));
        assert_eq!(place(&format!("close-tab-{next}"), cx), Some(at));
        // The button for another follows the last of them.
        let (last, new) = (*tabs(cx).last().unwrap(), place("new-tab", cx).unwrap());
        assert!(
            near(new.left(), last.right() + px(4.)),
            "{new:?} after {last:?}"
        );
    }
    // Another that opens has all of them take the room at once, with the pointer still there.
    click("new-tab", cx);
    let of_five = widths(cx)[0];
    assert!(
        of_five > of_six + 20. && are(of_five, cx),
        "{:?}",
        widths(cx)
    );
    // It leaves for the page.
    let first = ids(cx)[0];
    click(&format!("close-tab-{first}"), cx);
    assert!(are(of_five, cx), "{:?}", widths(cx));
    leaves(cx);
    let of_four = widths(cx)[0];
    assert!(
        of_four > of_five + 20. && are(of_four, cx),
        "{:?}",
        widths(cx)
    );
    // The middle button does the same.
    opens_apart(Place::Usage, cx);
    let closed = tabs(cx)[2].center();
    middle(closed, cx);
    assert_eq!(ids(cx).len(), 4);
    assert!(are(of_five, cx), "{:?}", widths(cx));
    leaves(cx);
    assert!(are(of_four, cx), "{:?}", widths(cx));
    // Without the pointer nobody waits.
    opens_apart(Place::Now, cx);
    assert!(are(of_five, cx), "{:?}", widths(cx));
    keys("ctrl-w", cx);
    assert!(are(of_four, cx), "{:?}", widths(cx));
}

/// So has the next at the end of a strip that scrolls, where fewer would let the ones before move up.
#[gpui_kit::test]
fn the_next_closes_where_one_did_at_the_end_too(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    let all = ids(cx);
    let at = place(&format!("close-tab-{}", all[10]), cx).unwrap();
    for gone in &all[10..13] {
        let close = format!("close-tab-{gone}");
        assert_eq!(place(&close, cx), Some(at));
        click(&close, cx);
        assert!(!ids(cx).contains(gone));
    }
    // The last of them leaves its place to the one before, here with the middle button.
    let last = place(&format!("close-tab-{}", all[13]), cx).unwrap();
    assert_eq!(last, at);
    middle(last.center(), cx);
    assert_eq!(ids(cx), all[..10]);
    assert_eq!(place(&format!("close-tab-{}", all[9]), cx), Some(at));
    // Once the pointer left them the strip ends with the last again.
    let ends = |cx: &mut VisualTestContext| {
        let last = *tabs(cx).last().unwrap();
        assert!(near(last.right(), strip(cx).view.right()), "{last:?}");
        assert_eq!(strip(cx).after.0, 0);
    };
    cx.simulate_mouse_move(point(px(700.), px(500.)), None, Modifiers::default());
    settle(cx);
    ends(cx);
    // And so it does as others go without the pointer, though that waits there.
    click(&format!("close-tab-{}", all[8]), cx);
    keys("ctrl-w", cx);
    assert_eq!(ids(cx), all[..8]);
    ends(cx);
}

/// A page that closes there gives its room back to the chat it took that from, which lies where it did.
#[gpui_kit::test]
fn a_page_leaves_its_chat_where_it_closed(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(Place::Usage, cx));
    let all = ids(cx);
    click(&format!("close-tab-{}", all[12]), cx);
    let before = tabs(cx);
    let close = format!("close-tab-{}", all[13]);
    let at = place(&close, cx);
    click(&close, cx);
    assert!(is_open("13-chat", cx) && !is_open("12-chat", cx));
    assert_eq!((tabs(cx), place(&close, cx)), (before, at));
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
        cx.global_mut::<Measures>().0.clear();
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            let shown = nav.read_tabs(&kept, |_| true, cx);
            nav.go(shown.unwrap(), cx);
        });
    });
    // As it was drawn, with nothing asking for another frame.
    let stands = |cx: &mut VisualTestContext| {
        let all = cx.update(|_, cx| cx.global::<Measures>().0.clone());
        let own = |name: &str| *all.get(name).unwrap_or_else(|| panic!("no {name}"));
        let ends = ["tabs-strip", "tabs-before", "tabs-after"].map(own);
        let ids = ids(cx).into_iter();
        (
            ends,
            ids.map(|id| own(&format!("tab-{id}"))).collect::<Vec<_>>(),
        )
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

fn pressed(position: Point<Pixels>) -> PlatformInput {
    let event = MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..MouseDownEvent::default()
    };
    event.to_platform_input()
}

fn dragged(position: Point<Pixels>) -> PlatformInput {
    let event = MouseMoveEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        ..MouseMoveEvent::default()
    };
    event.to_platform_input()
}

fn let_go(position: Point<Pixels>) -> PlatformInput {
    let event = MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 1,
        ..MouseUpEvent::default()
    };
    event.to_platform_input()
}

fn pressed_twice(position: Point<Pixels>) -> PlatformInput {
    let event = MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        ..MouseDownEvent::default()
    };
    event.to_platform_input()
}

fn let_go_twice(position: Point<Pixels>) -> PlatformInput {
    let event = MouseUpEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        ..MouseUpEvent::default()
    };
    event.to_platform_input()
}

/// All of these come before the next frame, as from a mouse that tells a thousand times a second.
fn at_once(events: impl IntoIterator<Item = PlatformInput>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        for event in events {
            window.dispatch_event(event, cx);
        }
    });
    settle(cx);
}

fn drag(to: Point<Pixels>, cx: &mut VisualTestContext) {
    at_once([dragged(to), dragged(to), dragged(to)], cx);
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

/// A quick hand passes several between two frames, and lets go of it over the last of those.
#[gpui_kit::test]
fn a_tab_is_dragged_as_fast_as_the_hand(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let (before, lies) = (ids(cx), tabs(cx));
    let at = |tab: usize| {
        let own = lies[tab];
        point(own.left() + own.size.width * 0.6, own.center().y)
    };
    press(at(1), cx);
    at_once(
        [2, 3, 4]
            .map(|tab| dragged(at(tab)))
            .into_iter()
            .chain([let_go(at(4))]),
        cx,
    );
    let [first, held, second, third, fourth, ..] = before[..] else {
        unreachable!()
    };
    assert_eq!(ids(cx)[..5], [first, second, third, fourth, held]);
    // And back, with nothing else between.
    press(at(4), cx);
    let left = |tab: usize| at(tab) - point(lies[tab].size.width * 0.2, px(0.));
    at_once(
        [3, 2, 1]
            .map(|tab| dragged(left(tab)))
            .into_iter()
            .chain([let_go(left(1))]),
        cx,
    );
    assert_eq!(ids(cx), before);
    // One movement may go over several, to short of the middle of the next, and the release be the first that is
    // heard of it.
    let short = at(4) - point(lies[4].size.width * 0.4, px(0.));
    press(at(1), cx);
    at_once([dragged(short), let_go(short)], cx);
    assert_eq!(ids(cx)[..5], [first, second, third, held, fourth]);
    press(at(3), cx);
    at_once([let_go(left(1))], cx);
    assert_eq!(ids(cx), before);
}

/// What closes a tab is no handle to drag that by, wherever it lies as the button is let go of.
#[gpui_kit::test]
fn a_drag_from_what_closes_a_tab_does_nothing(cx: &mut TestAppContext) {
    let cx = with_tabs(6, cx);
    let before = ids(cx);
    let close = |at: usize, cx: &mut VisualTestContext| {
        let own = place(&format!("close-tab-{}", before[at]), cx);
        own.unwrap().center()
    };
    let (from, to) = (close(1, cx), close(2, cx));
    press(from, cx);
    settle(cx);
    drag(to, cx);
    assert_eq!(ids(cx), before);
    at_once([let_go(to)], cx);
    assert_eq!(ids(cx), before);
    // Let go of where it was pressed it closes the tab.
    press(from, cx);
    at_once([let_go(from)], cx);
    assert_eq!(ids(cx), [&before[..1], &before[2..]].concat());
}

/// The strip stops under a hand that takes a tab while the wheel still moves it.
#[gpui_kit::test]
fn a_tab_that_is_taken_holds_the_strip(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let at = strip(cx).view.center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    crate::wheel::forget_movement();
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0., -9.)),
        ..ScrollEvent::default()
    });
    cx.executor().advance_clock(Duration::from_millis(40));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let on_its_way = first(cx);
    assert!(on_its_way < -2. && on_its_way > -290., "{on_its_way}");
    let before = ids(cx);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    settle(cx);
    assert!((first(cx) - on_its_way).abs() < 1.1, "{}", first(cx));
    // So a small movement passes one tab at most, and none here.
    let beside = tabs(cx).into_iter().find(|tab| tab.contains(&at)).unwrap();
    let way = (beside.center().x - at.x).as_f32().signum();
    drag(at + point(px(8.) * way, px(0.)), cx);
    at_once([let_go(at)], cx);
    assert_eq!(ids(cx), before);
}

/// Others may go meanwhile, as that of a chat that is deleted elsewhere: nobody knows where the rest lie until
/// the next frame, so it stays until then.
#[gpui_kit::test]
fn a_tab_is_held_while_others_go(cx: &mut TestAppContext) {
    let cx = with_tabs(6, cx);
    let (before, lies) = (ids(cx), tabs(cx));
    press(lies[1].center(), cx);
    let to = lies[5].center() + point(px(9.), px(0.));
    cx.update(|window, cx| {
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| {
            for id in &before[3..] {
                nav.close_tab(*id, cx);
            }
        });
        window.dispatch_event(dragged(to), cx);
    });
    assert_eq!(ids(cx), before[..3]);
    drag(to, cx);
    assert_eq!(ids(cx), [before[0], before[2], before[1]]);
}

/// It is held no longer than the button is down, whatever of that comes before the next frame or never.
#[gpui_kit::test]
fn a_tab_that_was_let_go_of_stays_where_it_is(cx: &mut TestAppContext) {
    let cx = with_tabs(6, cx);
    let (before, lies) = (ids(cx), tabs(cx));
    let [from, to] = [lies[1].center(), lies[4].center() + point(px(9.), px(0.))];
    let passes = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(to, None, Modifiers::default());
        settle(cx);
        cx.simulate_mouse_move(from, None, Modifiers::default());
        settle(cx);
        cx.simulate_mouse_move(to, None, Modifiers::default());
        settle(cx);
    };
    at_once([pressed(from), let_go(from)], cx);
    passes(cx);
    assert_eq!(ids(cx), before);
    // Another program took the pointer, and the release with it.
    at_once([pressed(from)], cx);
    passes(cx);
    assert_eq!(ids(cx), before);
    // Nor is it held again by a button that is pressed elsewhere since, also where it was let go of between two.
    let between = lies[1].center() + point(lies[1].size.width / 2. + px(1.), px(0.));
    assert!(lies.iter().all(|tab| !tab.contains(&between)));
    at_once([pressed(lies[1].center()), let_go(between)], cx);
    for to in [to, from, to] {
        at_once([dragged(to)], cx);
    }
    assert_eq!(ids(cx), before);
}

/// Every tab can be come to with the keyboard, and so can what closes it, forth and back, and each lies
/// clear of what counts the others as it is.
#[gpui_kit::test]
fn the_keyboard_brings_a_tab_into_sight(cx: &mut TestAppContext) {
    let cx = with_tabs(10, cx);
    let ids = ids(cx);
    // What has the keyboard in the strip: a tab by where it stands, or what closes that. It is there at once.
    let goes = |key: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let closes: Option<u64> =
            focused(cx).and_then(|own| own.strip_prefix("close-tab-")?.parse().ok());
        let on = match closes {
            Some(id) => (ids.iter().position(|own| *own == id)?, true),
            None => {
                let name = super::on(cx)?;
                let title = name.strip_prefix("Tab Number ")?;
                (title.split(' ').next()?.parse().ok()?, false)
            }
        };
        let own = match on {
            (at, true) => place(&format!("close-tab-{}", ids[at]), cx).unwrap(),
            (at, false) => tabs(cx)[at],
        };
        assert!(lies_clear(own, cx), "{on:?} at {own:?} after {key}");
        Some(on)
    };
    let all: Vec<_> = (0..10).flat_map(|at| [(at, false), (at, true)]).collect();
    // Past the chats at the side to the first, while the last shows.
    let first = (0..200).find_map(|_| goes("tab", cx));
    assert_eq!(first, all.first().copied());
    for on in &all[1..] {
        assert_eq!(goes("tab", cx), Some(*on));
    }
    for on in all.iter().rev().skip(1) {
        assert_eq!(goes("shift-tab", cx), Some(*on));
    }
}

/// Has assistive technology press the tab at `at`, or what closes it.
fn pressed_by_reader(at: usize, closes: bool, cx: &mut VisualTestContext) {
    let tree = super::tree(cx);
    let nodes = tree["nodes"].as_object().unwrap();
    let mut lists = nodes
        .values()
        .filter(|node| node["aria"]["role"] == "TabList");
    let list = lists.find(|node| node["aria"]["label"] == "Open");
    // Each tab is followed by what closes it.
    let own = &list.expect("the strip")["children"][at * 2 + usize::from(closes)];
    let own = &nodes[own.as_str().unwrap()];
    let role = if closes { "Button" } else { "Tab" };
    assert_eq!(own["aria"]["role"], role);
    let node = own["accesskit_id"].as_str().unwrap().parse().unwrap();
    cx.simulate_accessibility_action(accesskit::NodeId(node), accesskit::Action::Click);
    settle(cx);
}

/// A tab beneath what counts the others is pressed all the same by whoever does not see that, and so is what
/// closes it.
#[gpui_kit::test]
fn assistive_technology_presses_a_tab_beneath_a_count(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    let mut left: Vec<String> = (0..14).map(|at| format!("{at}-chat")).collect();
    let goes = |to: &str, cx: &mut VisualTestContext| nav(cx, |nav, cx| nav.go(on(to), cx));
    for (at, closes) in [(5, false), (4, true), (5, true), (2, false), (3, true)] {
        // Come to from the right it has the one before beneath the count, but for the end of that.
        goes(left.last().unwrap(), cx);
        goes(&left[at + 1], cx);
        let count = strip(cx).before.1.expect("what counts them");
        let own = tabs(cx)[at];
        assert!(own.left() < count.left() && own.right() > count.right());
        pressed_by_reader(at, closes, cx);
        if closes {
            left.remove(at);
        }
        assert_eq!(ids(cx).len(), left.len());
        assert!(
            left.iter().all(|id| is_open(id, cx)),
            "{at} went for another"
        );
        assert_eq!(shows(cx), at);
        assert!(closes || is_clear(at, cx), "{at}");
    }
    // One that is out of sight all of it is as well, and hears of it once: a page that is closed there gives its
    // room back to the chat it took that from.
    goes(&left[0], cx);
    pressed_by_reader(9, false, cx);
    assert_eq!(shows(cx), 9);
    assert!(is_clear(9, cx));
    nav(cx, |nav, cx| nav.go(Place::Usage, cx));
    assert!(!is_open(&left[9], cx));
    wheel("tabs-strip", -9000., cx);
    assert!(tabs(cx)[9].left() > strip(cx).view.right());
    pressed_by_reader(9, true, cx);
    assert_eq!((ids(cx).len(), shows(cx)), (left.len(), 9));
    assert!(is_open(&left[9], cx));
}

/// A press of the middle button is of what it began on: whatever comes under the pointer before it is let go
/// of stays.
#[gpui_kit::test]
fn the_middle_button_closes_what_it_was_pressed_on(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let none = Modifiers::default();
    let before = ids(cx);
    let at = tabs(cx)[2].center();
    cx.simulate_mouse_move(at, None, none);
    cx.simulate_mouse_down(at, MouseButton::Middle, none);
    turn(&format!("tab-{}", before[2]), 3., cx);
    assert!(!tabs(cx)[2].contains(&at), "the strip went on");
    cx.simulate_mouse_up(at, MouseButton::Middle, none);
    settle(cx);
    assert_eq!(ids(cx), before);
    // The same goes for the list of those out of sight.
    click("tabs-after", cx);
    let line = |at: usize, cx: &mut VisualTestContext| {
        let own = format!("tab-line-{}", before[at]);
        place(&own, cx).expect("a line").center()
    };
    let [from, to] = [12, 10].map(|at| line(at, cx));
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Middle, none);
    cx.simulate_mouse_move(to, Some(MouseButton::Middle), none);
    cx.simulate_mouse_up(to, MouseButton::Middle, none);
    settle(cx);
    assert_eq!(ids(cx), before);
    keys("escape", cx);
    // And for the chats at the side.
    let [from, to] = [3, 5].map(|at| place(&format!("chat:{at}-chat"), cx).unwrap().center());
    let count = ids(cx).len();
    let gone = ids(cx)[3..6].to_vec();
    for id in gone {
        nav(cx, |nav, cx| nav.close_tab(id, cx));
    }
    cx.simulate_mouse_move(from, None, none);
    cx.simulate_mouse_down(from, MouseButton::Middle, none);
    cx.simulate_mouse_move(to, Some(MouseButton::Middle), none);
    cx.simulate_mouse_up(to, MouseButton::Middle, none);
    settle(cx);
    assert_eq!(ids(cx).len(), count - 3);
}

/// What the system takes a place of the window for as the pointer comes there.
fn area(at: Point<Pixels>, cx: &mut VisualTestContext) -> Option<WindowControlArea> {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, _| window.hovered_window_control())
}

/// The system moves the window by what is free beside the tabs, and by none of them nor of what counts them:
/// it takes every press there for its own, wherever the bar shows through for it.
#[gpui_kit::test]
fn a_press_on_a_tab_is_never_the_systems(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("6-chat"), cx));
    let (ends, new) = (strip(cx), place("new-tab", cx).unwrap());
    let clear: Vec<_> = tabs(cx)
        .into_iter()
        .filter(|tab| lies_clear(*tab, cx))
        .collect();
    assert!(clear.len() > 2, "{clear:?}");
    let mut held: Vec<_> = clear.iter().map(|tab| tab.center()).collect();
    let covered = point(ends.view.left() + px(COVERS - 9.), ends.view.center().y);
    let counts = [ends.before.1, ends.after.1].map(|own| own.unwrap().center());
    held.extend([covered, new.center()].into_iter().chain(counts));
    for at in held {
        assert_eq!(area(at, cx), None, "{at:?}");
    }
    let ends = place("minimize", cx).map_or(px(1200.), |own| own.left());
    let free = point((new.right() + ends) / 2., new.center().y);
    assert_eq!(area(free, cx), Some(WindowControlArea::Drag));
}

/// What counts those to the left lies over the end of the one there, and with it over what closes that.
#[gpui_kit::test]
fn nothing_is_pressed_through_what_counts_the_others(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("6-chat"), cx));
    let ends = strip(cx);
    let before = ids(cx);
    let at = place(&format!("close-tab-{}", before[5]), cx)
        .unwrap()
        .center();
    let (view, count) = (ends.view, ends.before.1.unwrap());
    assert!(
        at.x > count.right() && at.x < view.left() + px(COVERS),
        "{at:?} beside {count:?}"
    );
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    settle(cx);
    assert_eq!((ids(cx), shows(cx)), (before.clone(), 6));
    middle(at, cx);
    assert_eq!((ids(cx), shows(cx)), (before.clone(), 6));
    // But for the wheel.
    let from = first(cx);
    turns(at, 1., cx);
    assert!((first(cx) - from + 100.).abs() < 0.5, "{}", first(cx));
}

/// Whoever goes to the tab that shows sees it, though it shows already.
#[gpui_kit::test]
fn the_tab_that_shows_comes_back_as_it_is_asked_for(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    let title = |at: usize| format!("Number {at}{}", " of the tide".repeat(at % 4));
    let room = cx.update(|window, _| window.viewport_size());
    cx.simulate_resize(size(room.width - px(KEYS), room.height));
    settle(cx);
    nav(cx, |nav, cx| nav.go(on("7-chat"), cx));
    let own = format!("tab-{}", ids(cx)[7]);
    for (notches, count) in [(9., "tabs-before"), (-9., "tabs-after")] {
        turn(&own, notches, cx);
        assert!(!is_clear(7, cx));
        click(count, cx);
        click(&format!("menu/{}", title(7)), cx);
        assert_eq!(shows(cx), 7);
        assert!(is_clear(7, cx), "from {count}");
    }
    // Pressed itself where a part of it shows.
    let lies = tabs(cx)[7];
    let to = strip(cx).view.left() + px(COVERS) - lies.size.width * 0.4;
    wheel(&own, (lies.left() - to).as_f32(), cx);
    assert!(!is_clear(7, cx));
    let lies = tabs(cx)[7];
    let at = point(lies.left() + lies.size.width * 0.6, lies.center().y);
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    settle(cx);
    assert_eq!(shows(cx), 7);
    assert!(is_clear(7, cx));
    // Another press has its name changed, with the keyboard in the field for that alone.
    at_once([pressed_twice(at), let_go_twice(at)], cx);
    assert_eq!(super::on(cx).as_deref(), Some("TextInput Name of the chat"));
    assert!(is_clear(7, cx));
    keys("escape", cx);
    // What is asked of the chat that shows, as of its side panel, moves nothing for whoever scrolled it away.
    turn(&own, 9., cx);
    let from = first(cx);
    cx.update(|_, cx| frame::show_in_panel(look::arranged::Tab::Changes, None, cx));
    settle(cx);
    assert_eq!(first(cx), from);
    // Or its chat at the side, and a new one that is there already.
    assert!(!is_clear(7, cx));
    click("chat:7-chat", cx);
    assert!(is_clear(7, cx));
    click("new-tab", cx);
    assert_eq!(shows(cx), 8);
    wheel("tabs-strip", 9000., cx);
    assert!(!is_clear(8, cx));
    click("new-tab", cx);
    assert_eq!((shows(cx), ids(cx).len()), (8, 15));
    assert!(is_clear(8, cx));
}

/// Turns the wheel at a place, whatever lies there.
fn turns(at: Point<Pixels>, notches: f32, cx: &mut VisualTestContext) {
    crate::wheel::forget_movement();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0., -3. * notches)),
        ..ScrollEvent::default()
    });
    settle(cx);
}

/// Windows can have a notch turn a screen, which is as wide here as the strip shows.
#[gpui_kit::test]
fn a_wheel_that_turns_screens_turns_one_of_the_strip(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
    let (from, view) = (first(cx), strip(cx).view);
    let screen = u32::MAX as f32 / 3.;
    turns(view.center(), screen, cx);
    let by = (from - first(cx)) / view.size.width.as_f32();
    assert!((0.8..1.).contains(&by), "it went {by} of what shows");
    turns(view.center(), -screen, cx);
    assert!((first(cx) - from).abs() < 0.5);
}

/// At either end nothing is counted beyond it, whatever the pixels of the display are: what scrolls ends with
/// whole ones, which may be one less than there would be to go.
#[gpui_kit::test]
fn the_strip_ends_with_its_last_tab_on_every_display(cx: &mut TestAppContext) {
    let cx = with_tabs(13, cx);
    let window = cx.update(|window, _| window.window_handle());
    // So many tabs are longer there by a part of a pixel than what the display takes them for.
    for (scale, count) in [(1.1, 13), (0.9, 14)] {
        if ids(cx).len() < count {
            opens_apart(Place::Usage, cx);
        }
        cx.simulate_window_scale_factor_change(window, scale);
        for wide in (0..4).map(|step| 1187. + step as f32 / 4. / scale) {
            cx.simulate_resize(size(px(wide), px(900.)));
            // As far as it goes, by itself and by its reader.
            let last = cx.update(|_, cx| {
                let tabs = cx.model().nav.read(cx).tabs();
                tabs.last().unwrap().place.clone()
            });
            for goes in [true, false] {
                if goes {
                    nav(cx, |nav, cx| nav.go(last.clone(), cx));
                } else {
                    wheel("tabs-strip", 9000., cx);
                }
                let ends = strip(cx);
                assert!(ends.before.0 > 4, "{wide} at {scale}: {goes}");
                assert_eq!(ends.after.0, 0, "{wide} at {scale}: {goes}");
                nav(cx, |nav, cx| nav.go(on("0-chat"), cx));
                assert_eq!(strip(cx).before.0, 0, "{wide} at {scale}: {goes}");
            }
        }
    }
}

/// What counts the others is drawn as the room there is says, at every width: `settle` fails on what was
/// kept from the one before.
#[gpui_kit::test]
fn the_counts_go_by_the_room_there_is(cx: &mut TestAppContext) {
    let cx = with_tabs(14, cx);
    // The window's own buttons take their room but on a Mac, where a sidebar as wide as it gets does.
    let least = match cfg!(target_os = "macos") {
        true => {
            cx.update(|_, cx| look::set("side.width", 560., cx));
            2.5
        }
        false => 2.2,
    };
    nav(cx, |nav, cx| nav.go(on("6-chat"), cx));
    let mut narrowest = f32::MAX;
    for wide in [1200., 900., 740., 710., 690., 670., 655.] {
        cx.simulate_resize(size(px(wide), px(900.)));
        settle(cx);
        let view = place("tabs-strip", cx).expect("the strip");
        narrowest = narrowest.min(view.size.width.as_f32());
        assert!(
            is_clear(6, cx),
            "{wide} wide, of which {view:?} show the tabs"
        );
        let ends = strip(cx);
        assert!(ends.before.0 <= 6 && ends.after.0 <= 7);
    }
    assert!(narrowest < least * LEAST, "never less than {narrowest}");
}

/// The prints of the chats at the side, where nothing else of them shows, open in a tab of their own the same
/// way.
#[gpui_kit::test]
fn the_middle_button_opens_a_tab_from_the_rail(cx: &mut TestAppContext) {
    let names: Vec<String> = (0..60).map(|at| format!("{at}-chat")).collect();
    let chats = names.iter().map(|id| chat(id, "14:00", json!({})));
    let (_, cx) = open(chats_of(chats.collect(), json!({})), on("0-chat"), cx);
    cx.update(|_, cx| look::set("side.kind", "rail", cx));
    settle(cx);
    for (count, id) in [(2, "3-chat"), (3, "5-chat")] {
        let at = place(&format!("chat:{id}"), cx)
            .expect("its print")
            .center();
        middle(at, cx);
        assert_eq!(ids(cx).len(), count, "{id}");
        assert!(is_open(id, cx));
        cx.simulate_mouse_move(at + point(px(0.), px(90.)), None, Modifiers::default());
        settle(cx);
        assert!(place("panning", cx).is_none());
    }
}
