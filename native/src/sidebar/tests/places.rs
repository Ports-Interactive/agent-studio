//! What the reader of the list sees stays where it is while chats and sub-chats come, go and move by
//! themselves, over blank room, and closes up at once for what they do themself.
use super::*;
use crate::{
    sidebar::state::Scope,
    testing::{self, click, focused, keys, places},
};
use gpui_kit::{
    App, Bounds, MouseDownEvent, MouseExitEvent, MouseUpEvent, ScrollDelta, ScrollEvent, accesskit,
    point,
};
use serde_json::Map;
use std::{collections::BTreeMap, time::Duration};

/// How high a sub-chat's row is with the room above it, and what is beneath the last of them.
const UNDER: f32 = 28.;
const AFTER_UNDER: f32 = 0.;
/// How high a chat's row is with the room above it.
const ROW: f32 = 31.;

/// A chat whose reply runs, atop `count` others of its folder: c1, c2 and so on.
fn at_work(count: usize, cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let mut chats = vec![running("mine", "Look around", "14:50", json!({}))];
    chats.extend((1..=count).map(|at| {
        let used = format!("{:02}:{:02}", 13 - at / 60, 59 - at % 60);
        chat(&format!("c{at}"), &format!("Chat {at}"), &used, json!({}))
    }));
    open(workspace(chats, json!({})), "c1", cx)
}

/// Has the running chat tell that these sub-agents of it are at work, and no others.
fn agents(names: &[&str], staged: &Staged, cx: &mut VisualTestContext) {
    says_agents(names, staged);
    settle(cx);
}

fn says_agents(names: &[&str], staged: &Staged) {
    thread_local!(static REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
    let revision = REVISION.get() + 1;
    REVISION.set(revision);
    let all: Vec<String> = ('a'..='p').map(String::from).collect();
    let agents = all.iter().map(|name| {
        let status = if names.contains(&name.as_str()) {
            "running"
        } else {
            "complete"
        };
        json!({ "id": name, "name": format!("Agent {name}"), "status": status })
    });
    let holder = json!({ "id": "claude:agents", "revision": revision, "category": "agent",
        "name": "Agents", "status": "running", "agents": agents.collect::<Vec<_>>() });
    staged.says("mine-run", vec![json!({ "kind": "tool", "tool": holder })]);
}

/// The box in which the list shows.
fn view(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    place("list", cx).unwrap()
}

/// Where every line of the kind `kind` in sight begins, by its name.
fn tops(kind: &str, cx: &mut VisualTestContext) -> BTreeMap<String, f32> {
    let view = view(cx);
    let parts = ["/archive", "/back", "/new", "/project"];
    let lines = places(kind, cx).into_iter();
    let lines = lines.filter(|(name, _)| !parts.iter().any(|part| name.ends_with(part)));
    let seen = lines.filter(|(_, at)| at.bottom() > view.top() && at.top() < view.bottom());
    seen.map(|(name, at)| (name, at.top().as_f32())).collect()
}

/// The chats in sight, and where each begins.
fn chats(cx: &mut VisualTestContext) -> BTreeMap<String, f32> {
    tops("chat:", cx)
}

fn top(name: &str, cx: &mut VisualTestContext) -> f32 {
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name}"));
    at.top().as_f32()
}

/// Whether each of `before` that still shows begins where it did.
#[track_caller]
fn assert_still(before: &BTreeMap<String, f32>, after: &BTreeMap<String, f32>, why: &str) {
    let mut kept = 0;
    for (name, top) in before {
        if let Some(now) = after.get(name) {
            assert!(
                (now - top).abs() < 0.01,
                "{why}: {name} went from {top} to {now}"
            );
            kept += 1;
        }
    }
    assert!(kept > 1, "{why}: {before:?} became {after:?}");
}

/// Has that many sub-agents of the running chat come and be done, which leave their room under it.
fn leaves_room(count: usize, staged: &Staged, cx: &mut VisualTestContext) {
    agents(&["a", "b", "c", "d"][..count], staged, cx);
    agents(&[], staged, cx);
    let room = count as f32 * UNDER + AFTER_UNDER;
    let next = top("chat:mine", cx) + ROW + room;
    assert_eq!(top("chat:c1", cx), next);
}

/// The chat that shows first in the list, and which others do.
fn first_of(chats: &BTreeMap<String, f32>) -> (String, Vec<String>) {
    let mut names: Vec<&String> = chats.keys().collect();
    names.sort_by(|a, b| chats[*a].total_cmp(&chats[*b]));
    let mut names = names.into_iter().cloned();
    (names.next().unwrap(), names.collect())
}

/// Takes the pointer to the chat's side of the window.
fn point_elsewhere(cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(point(px(800.), px(500.)), None, Modifiers::default());
    settle(cx);
}

/// Another device moves the chat to History, or back.
fn put_away(id: &str, away: bool, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let put = |raw: &mut Map<String, Value>| {
            raw.insert("archived".into(), away.into());
        };
        workspace.change_chat(id, put, cx);
    });
}

fn away_elsewhere(id: &str, away: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| put_away(id, away, cx));
    settle(cx);
}

/// Turns the wheel over the list by so many pixels, down where that is more than nothing.
fn wheel(by: f32, cx: &mut VisualTestContext) {
    let at = view(cx).center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
        ..ScrollEvent::default()
    });
    settle(cx);
}

/// Turns the wheel as far as the list goes, and takes the pointer away.
fn to_the_end(cx: &mut VisualTestContext) {
    wheel(9000., cx);
    point_elsewhere(cx);
}

#[gpui_kit::test]
fn a_sub_agent_that_comes_or_goes_moves_no_other_chat(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b", "c"], &staged, cx);
    let before = chats(cx);
    let under = top("chat:mine", cx) + ROW;
    let own = |cx: &mut VisualTestContext| tops("agent:", cx).into_values().collect::<Vec<_>>();
    let at = |lines: usize| (0..lines).map(|line| under + line as f32 * UNDER);
    assert_eq!(own(cx), at(3).collect::<Vec<_>>());
    // Those left close up under their chat, and the room of the one that ended is after them.
    agents(&["b", "c"], &staged, cx);
    assert_still(&before, &chats(cx), "one ended");
    assert_eq!(own(cx), at(2).collect::<Vec<_>>());
    agents(&[], &staged, cx);
    assert!(own(cx).is_empty());
    assert_still(&before, &chats(cx), "all of them ended");
    // The next ones take the room there is, and only what is more than that moves the rest.
    agents(&["d"], &staged, cx);
    assert_still(&before, &chats(cx), "another began");
    assert_eq!(own(cx), at(1).collect::<Vec<_>>());
    agents(&["d", "e", "f"], &staged, cx);
    assert_still(&before, &chats(cx), "as many work as before");
    agents(&["d", "e", "f", "g"], &staged, cx);
    let after = chats(cx);
    assert_eq!(after["chat:mine"], before["chat:mine"]);
    assert_eq!(after["chat:c1"], before["chat:c1"] + UNDER);
    assert_eq!(after["chat:c8"], before["chat:c8"] + UNDER);
}

#[gpui_kit::test]
fn a_reply_that_ends_leaves_the_list_as_it_is(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b"], &staged, cx);
    let before = chats(cx);
    staged.ends("mine-run", "complete");
    settle(cx);
    assert!(tops("agent:", cx).is_empty());
    assert_still(&before, &chats(cx), "the reply ended with its sub-agents");
}

#[gpui_kit::test]
fn a_scrolled_list_stays_while_rows_above_it_come_and_go(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    let first = top("chat:mine", cx);
    wheel(400., cx);
    point_elsewhere(cx);
    let before = chats(cx);
    assert!(!before.contains_key("chat:mine"), "{before:?}");
    agents(&["a", "b", "c"], &staged, cx);
    assert_still(&before, &chats(cx), "three began above");
    agents(&["a"], &staged, cx);
    assert_still(&before, &chats(cx), "two ended above");
    away_elsewhere("c2", true, cx);
    assert_still(&before, &chats(cx), "a chat above went to History");
    // Out of sight nothing was left blank.
    wheel(-9000., cx);
    assert_eq!(top("chat:mine", cx), first);
    assert_eq!(top("chat:c1", cx), first + ROW + UNDER + AFTER_UNDER);
    assert_eq!(top("chat:c3", cx), first + 2. * ROW + UNDER + AFTER_UNDER);
}

#[gpui_kit::test]
fn a_chat_that_leaves_by_itself_leaves_its_room(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let before = chats(cx);
    away_elsewhere("c4", true, cx);
    let after = chats(cx);
    assert!(!after.contains_key("chat:c4"));
    assert_still(&before, &after, "a chat went to History elsewhere");
    away_elsewhere("c4", false, cx);
    let back = chats(cx);
    assert_eq!(back, before, "it came back to its room");
}

#[gpui_kit::test]
fn the_row_under_the_pointer_stays_there(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let first = top("chat:mine", cx);
    let own = top("chat:c3", cx);
    point_at("chat:c3", cx);
    agents(&["a", "b"], &staged, cx);
    let after = chats(cx);
    assert_eq!(after["chat:c3"], own, "what comes above goes up from it");
    assert_eq!(after["chat:c8"], own + 5. * ROW);
    // Once it leaves the list, that is as it is without a pointer: from its beginning, room for all.
    point_elsewhere(cx);
    let after = chats(cx);
    assert_eq!(after["chat:mine"], first);
    assert_eq!(after["chat:c3"], own + 2. * UNDER + AFTER_UNDER);
}

#[gpui_kit::test]
fn a_sub_chats_own_row_stays_under_the_pointer(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b", "c"], &staged, cx);
    let before = chats(cx);
    let rows = tops("agent:", cx);
    let last = rows.iter().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    let (last, at) = (last.0.clone(), *last.1);
    point_at(&last, cx);
    agents(&["b", "c"], &staged, cx);
    let own = tops("agent:", cx).into_values().fold(0., f32::max);
    assert_eq!(own, at, "the last of them is still under the pointer");
    assert_still(&before, &chats(cx), "one above it ended");
}

#[gpui_kit::test]
fn room_goes_as_its_reader_goes_elsewhere(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let first = top("chat:mine", cx);
    let is_tidy = |why: &str, cx: &mut VisualTestContext| {
        assert_eq!(top("chat:mine", cx), first, "{why}");
        assert_eq!(top("chat:c1", cx), first + ROW, "{why}");
        assert_eq!(top("chat:c8", cx), first + 8. * ROW, "{why}");
    };
    // The pointer was in the list, and left it.
    leaves_room(2, &staged, cx);
    point_at("chat:c5", cx);
    assert_eq!(top("chat:c1", cx), first + ROW + 2. * UNDER + AFTER_UNDER);
    point_elsewhere(cx);
    is_tidy("the pointer left", cx);
    // It rests on a chat as its user writes to that, for whom what comes atop shows again.
    point_at("chat:c5", cx);
    leaves_room(2, &staged, cx);
    keys("a", cx);
    is_tidy("they write", cx);
    agents(&["a"], &staged, cx);
    assert_eq!(top("chat:mine", cx), first);
    agents(&[], &staged, cx);
    point_at("chat:c5", cx);
    point_elsewhere(cx);
    // Or it left the window from there, which macOS only tells once.
    point_at("chat:c5", cx);
    leaves_room(2, &staged, cx);
    cx.simulate_event(MouseExitEvent {
        position: point(px(-1.), px(400.)),
        ..MouseExitEvent::default()
    });
    settle(cx);
    is_tidy("the pointer left the window", cx);
    // Another chat shows.
    leaves_room(2, &staged, cx);
    cx.update(|_, cx| go(Place::Chat("c4".into()), cx));
    settle(cx);
    is_tidy("another chat shows", cx);
    // The list of another tab was looked at, also while the row under the pointer had others go up.
    leaves_room(2, &staged, cx);
    click("list/history", cx);
    click("list/chats", cx);
    is_tidy("another tab showed", cx);
    point_at("chat:c5", cx);
    agents(&["a", "b"], &staged, cx);
    assert_eq!(top("chat:c5", cx), first + 5. * ROW);
    for tab in [Scope::History, Scope::Active] {
        cx.update(|_, cx| lists(cx).update(cx, |lists, cx| lists.show(tab, cx)));
        settle(cx);
    }
    assert_eq!(top("chat:mine", cx), first);
    point_elsewhere(cx);
    agents(&[], &staged, cx);
    cx.update(|_, cx| go(Place::Chat("c1".into()), cx));
    settle(cx);
    is_tidy("yet another chat showed", cx);
    // Its user went to another program.
    leaves_room(2, &staged, cx);
    cx.deactivate_window();
    settle(cx);
    is_tidy("the window was left", cx);
}

#[gpui_kit::test]
fn what_its_user_does_to_a_row_closes_up(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let before = chats(cx);
    point_at("chat:c4", cx);
    click("chat:c4/archive", cx);
    let after = chats(cx);
    assert_eq!(after["chat:c3"], before["chat:c3"]);
    assert_eq!(
        after["chat:c5"], before["chat:c4"],
        "the next is in its place"
    );
    assert_eq!(after["chat:c8"], before["chat:c7"]);
    point_elsewhere(cx);
    assert_eq!(chats(cx), after);
    // From its toolbar too, with the pointer elsewhere.
    cx.update(|_, cx| _ = super::super::archive(&"c5".into(), cx));
    settle(cx);
    assert_eq!(chats(cx)["chat:c6"], before["chat:c4"]);
}

/// Four chats that are back, of which two were snoozed and two let go of by a limit, atop six others.
fn with_cards(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let away = || json!({ "archived": true });
    let mut listed = vec![
        chat("s1", "First snoozed", "10:00", away()),
        chat("s2", "Second snoozed", "11:00", away()),
        limited("l1", "First limited"),
        limited("l2", "Second limited"),
    ];
    listed.extend((1..=6).map(|at| {
        let used = format!("13:{}", 59 - at);
        chat(&format!("c{at}"), &format!("Chat {at}"), &used, json!({}))
    }));
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let more = json!({
        "snoozes": [snooze("s1", "13:02"), snooze("s2", "13:01")],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    open(workspace(listed, more), "c1", cx)
}

/// How far beneath the box of the cards the first folder begins.
fn beneath_cards(cx: &mut VisualTestContext) -> f32 {
    let folder = heading(STUDIO, cx);
    top(&folder, cx) - place("backs", cx).unwrap().bottom().as_f32()
}

/// Reported on 2026-12-26: "dismissing and closing chats, etc keeps the layout for a long time rather
/// than reducing in size immediatelly".
#[gpui_kit::test]
fn a_card_its_user_puts_away_leaves_no_room(cx: &mut TestAppContext) {
    let (_, cx) = with_cards(cx);
    assert_eq!(of_kind("card:", cx), ["s1", "s2", "l1", "l2"]);
    assert_eq!(beneath_cards(cx), 10.);
    let first = top("card:s1", cx);
    // One after another, and a card of two lines is higher.
    let acts = [
        ("s1/close", "s2", ROW),
        ("s2/again", "l1", ROW),
        ("l1/dismiss", "l2", ROW + 15.),
    ];
    for (act, next, height) in acts {
        let before = chats(cx);
        point_at(&format!("card:{}", &act[..2]), cx);
        click(&format!("card:{act}"), cx);
        assert_eq!(top(&format!("card:{next}"), cx), first, "under the pointer");
        assert_eq!(beneath_cards(cx), 10., "after {act}");
        let up = before.into_iter().map(|(name, top)| (name, top - height));
        assert_eq!(chats(cx), up.collect(), "after {act}");
    }
    // The last takes the box along, and nothing is left to close as the pointer leaves.
    click("card:l2/dismiss", cx);
    assert!(!has("backs", cx));
    let folder = heading(STUDIO, cx);
    assert_eq!(top(&folder, cx), view(cx).top().as_f32());
    let now = chats(cx);
    point_elsewhere(cx);
    assert_eq!(chats(cx), now);
}

/// Clicks where `name` names something, so many times one right after another.
fn clicks(name: &str, times: usize, cx: &mut VisualTestContext) {
    let position = place(name, cx).unwrap().center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(position, None, modifiers);
    for click_count in 1..=times {
        cx.simulate_event(MouseDownEvent {
            position,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position,
            button,
            modifiers,
            click_count,
        });
        settle(cx);
    }
}

#[gpui_kit::test]
fn one_click_too_many_puts_away_nothing_else(cx: &mut TestAppContext) {
    let (_, cx) = with_cards(cx);
    // All four cards as fast as one can, and two clicks more, which are on a chat's button by then.
    clicks("card:s1/close", 6, cx);
    assert!(!has("backs", cx));
    assert_eq!(rows(cx), ["c1", "c2", "c3", "c4", "c5", "c6"]);
    assert_eq!(shown(cx).as_deref(), Some("c1"));
    // One by itself does what it says, and so do those of a series on what is alike.
    clicks("chat:c2/archive", 1, cx);
    assert_eq!(rows(cx), ["c1", "c3", "c4", "c5", "c6"]);
    clicks("chat:c3/archive", 2, cx);
    assert_eq!(rows(cx), ["c1", "c5", "c6"]);
}

#[gpui_kit::test]
fn a_card_leaves_no_room_whatever_puts_it_away(cx: &mut TestAppContext) {
    let (_, cx) = with_cards(cx);
    // Its own chat, as from the head of it, with the pointer nowhere near.
    point_elsewhere(cx);
    let first = top("card:s1", cx);
    cx.update(|_, cx| super::super::end_snooze(&"s1".into(), cx));
    settle(cx);
    assert_eq!(top("card:s2", cx), first);
    assert_eq!(beneath_cards(cx), 10.);
    // The keyboard, while the pointer rests on another row.
    point_at("chat:c4", cx);
    click("list/chats", cx);
    tab_to("card:s2/close", cx);
    keys("enter", cx);
    assert_eq!(of_kind("card:", cx), ["l1", "l2"]);
    assert_eq!(beneath_cards(cx), 10.);
    // One that goes on leaves the box for its folder, where the others make room for it.
    let before = chats(cx);
    click("card:l1/go-on", cx);
    assert_eq!(of_kind("card:", cx), ["l2"]);
    assert_eq!(rows(cx)[0], "l1");
    assert_eq!(beneath_cards(cx), 10.);
    let after = chats(cx);
    assert_eq!(after["chat:c1"], before["chat:c1"] - (ROW + 15.) + ROW);
}

#[gpui_kit::test]
fn a_card_that_goes_by_itself_leaves_its_room(cx: &mut TestAppContext) {
    let (_, cx) = with_cards(cx);
    let before = chats(cx);
    // What its user did to another of them does not show yet.
    cx.update(|_, cx| super::super::state::acts_on(&["l1".into()], cx));
    // Another device ends the snooze of one.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let ends = |raw: &mut Map<String, Value>| {
                let snoozes = raw["snoozes"].as_array_mut().unwrap();
                snoozes.retain(|snooze| snooze["conversationId"] != "s2");
            };
            workspace.change_settings(ends, cx);
        });
    });
    settle(cx);
    assert_eq!(of_kind("card:", cx), ["s1", "l1", "l2"]);
    wait(60., cx);
    assert_eq!(chats(cx), before, "nothing moves by itself");
    assert_eq!(beneath_cards(cx), 10. + ROW);
    cx.update(|_, cx| go(Place::Chat("c4".into()), cx));
    settle(cx);
    assert_eq!(beneath_cards(cx), 10.);
    assert_eq!(top("chat:c1", cx), before["chat:c1"] - ROW);
}

/// Has the first of the snoozed chats of History come to be, as another device says it, before the
/// pinned ones there: their heading fades in where nothing stood before it, with a box that was
/// already laid out as it was drawn.
#[gpui_kit::test]
fn the_snoozed_heading_that_comes_by_itself_draws_in_whatever_it_is_drawn(cx: &mut TestAppContext) {
    let away = || json!({ "archived": true });
    let listed = vec![
        chat("s1", "First snoozed", "10:00", away()),
        chat("p", "A pinned one", "10:02", away()),
        chat("c1", "Another chat", "13:59", json!({})),
    ];
    let pin = json!({ "conversationId": "p", "at": NOW });
    let more = json!({
        "snoozes": [],
        "pins": [pin],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (_, cx) = open(workspace(listed, more), "c1", cx);
    click("list/history", cx);
    assert!(!has("snoozed", cx) && has("pins", cx));
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let snooze = json!({ "conversationId": "s1", "lastMessageId": "s1-said",
                "at": "2026-12-22T13:01:00.000Z" });
            let put = |raw: &mut Map<String, Value>| {
                raw.insert("snoozes".into(), json!([snooze]));
            };
            workspace.change_settings(put, cx);
        });
    });
    // Every frame of its coming in, not just the one it is done in: `place` draws each for real, as a
    // box laid out before it was faded in would not be.
    let mut fades = false;
    for _ in 0..20 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        fades |= place("snoozed", cx).is_some();
    }
    assert!(fades, "its heading showed while it came in");
    settle(cx);
    assert!(box_over(&["snoozed", "chat:s1"], cx).is_some());
}

/// What comes last among the snoozed ones of History, as another device says it, never has their box
/// lie under what has yet to clear the place it takes: it would shade a heading that is not one of them.
#[gpui_kit::test]
fn the_box_of_the_snoozed_ones_never_lies_under_what_comes_after(cx: &mut TestAppContext) {
    let away = || json!({ "archived": true });
    let of_own = json!({ "location": at_folder(TOOLS), "archived": true });
    let listed = vec![
        chat("s1", "First snoozed", "10:00", away()),
        chat("own", "Of its own project", "10:01", of_own),
        chat("p", "A pinned one", "10:02", away()),
        chat("c1", "Another chat", "13:59", json!({})),
    ];
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let pin = json!({ "conversationId": "p", "at": NOW });
    let more = json!({
        "snoozes": [snooze("s1", "13:01")],
        "pins": [pin],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (_, cx) = open(workspace(listed, more), "c1", cx);
    click("list/history", cx);
    settle(cx);
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let own = snooze("own", "13:02");
            let put = |raw: &mut Map<String, Value>| {
                raw["snoozes"].as_array_mut().unwrap().push(own);
            };
            workspace.change_settings(put, cx);
        });
    });
    // Right as it begins, well before the room for it is there.
    for _ in 0..6 {
        cx.executor().advance_clock(Duration::from_millis(4));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        let pins = place("pins", cx).unwrap();
        let s1 = place("chat:s1", cx).unwrap();
        // There throughout, and never so short that the one that was already here lies outside it.
        let ground = ground_from("snoozed", cx).expect("the box is there at every frame");
        assert!(
            ground.bottom() <= pins.top() + px(0.7),
            "{ground:?} covers {pins:?}"
        );
        assert!(
            ground.bottom() >= s1.bottom() - px(0.7),
            "{ground:?} leaves {s1:?} out"
        );
    }
    settle(cx);
    assert_eq!(rows(cx)[..2], ["s1", "own"]);
}

/// A second snoozed chat and a chat now pinned arrive in the same sync, one after another: the new
/// heading for the pinned one is already where it belongs, so what the box still has to wait for is
/// the folder beneath it, which neither knew of the other two.
#[gpui_kit::test]
fn the_box_waits_for_what_is_truly_on_its_way_past_another_that_came_with_it(
    cx: &mut TestAppContext,
) {
    let away = || json!({ "archived": true });
    let of_own = json!({ "location": at_folder(TOOLS), "archived": true });
    let of_folder = || json!({ "location": at_folder(STUDIO), "archived": true });
    let listed = vec![
        chat("s1", "First snoozed", "10:00", away()),
        chat("own", "Of its own project", "10:01", of_own),
        // Two of the same folder: one is pinned away below, while the other keeps it there throughout.
        chat("stays", "Stays in its folder", "10:02", of_folder()),
        chat("leaves", "Leaves to be pinned", "10:03", of_folder()),
        chat("c1", "Another chat", "13:59", json!({})),
    ];
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let more = json!({
        "snoozes": [snooze("s1", "13:01")],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (_, cx) = open(workspace(listed, more), "c1", cx);
    cx.update(|_, cx| look::set("side.past", "folder", cx));
    click("list/history", cx);
    settle(cx);
    let folder = heading(STUDIO, cx);
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let own = snooze("own", "13:02");
            let pin = json!({ "conversationId": "leaves", "at": NOW });
            let put = |raw: &mut Map<String, Value>| {
                raw["snoozes"].as_array_mut().unwrap().push(own);
                raw.insert("pins".into(), json!([pin]));
            };
            workspace.change_settings(put, cx);
        });
    });
    for _ in 0..6 {
        cx.executor().advance_clock(Duration::from_millis(4));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        let at = place(&folder, cx).unwrap();
        let s1 = place("chat:s1", cx).unwrap();
        let ground = ground_from("snoozed", cx).expect("the box is there at every frame");
        assert!(
            ground.bottom() <= at.top() + px(0.7),
            "{ground:?} covers the folder at {at:?}, still on its way"
        );
        assert!(
            ground.bottom() >= s1.bottom() - px(0.7),
            "{ground:?} leaves {s1:?}, already here, out"
        );
    }
    settle(cx);
    assert_eq!(
        lines(cx)[..5],
        ["snoozed", "chat:s1", "chat:own", "pins", "chat:leaves"]
    );
}

/// A chat pinned while it was itself still coming in, and pushed further down as another is snoozed
/// right after: nothing else stands beneath it to give the box anything else to wait for by mistake.
#[gpui_kit::test]
fn the_box_waits_for_one_that_goes_on_fading_as_it_moves(cx: &mut TestAppContext) {
    let away = || json!({ "archived": true });
    let of_own = json!({ "location": at_folder(TOOLS), "archived": true });
    let listed = vec![
        chat("s1", "First snoozed", "10:00", away()),
        chat("own", "Of its own project", "10:01", of_own),
        chat("leaves", "Leaves to be pinned", "10:03", away()),
        chat("c1", "Another chat", "13:59", json!({})),
    ];
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let more = json!({
        "snoozes": [snooze("s1", "13:01")],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (_, cx) = open(workspace(listed, more), "c1", cx);
    click("list/history", cx);
    settle(cx);
    // Pinned alone first: its heading and chat begin to fade in where neither was before.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let pin = json!({ "conversationId": "leaves", "at": NOW });
            let put = |raw: &mut Map<String, Value>| {
                raw.insert("pins".into(), json!([pin]));
            };
            workspace.change_settings(put, cx);
        });
    });
    for _ in 0..8 {
        cx.executor().advance_clock(Duration::from_millis(16));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        assert!(place("pins", cx).is_some());
    }
    // A chat of another project is snoozed while the pinned one still fades, which moves it down too.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let own = snooze("own", "13:02");
            let put = |raw: &mut Map<String, Value>| {
                raw["snoozes"].as_array_mut().unwrap().push(own);
            };
            workspace.change_settings(put, cx);
        });
    });
    for _ in 0..6 {
        cx.executor().advance_clock(Duration::from_millis(4));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        let pins = place("pins", cx).unwrap();
        let s1 = place("chat:s1", cx).unwrap();
        let ground = ground_from("snoozed", cx).expect("the box is there at every frame");
        assert!(
            ground.bottom() <= pins.top() + px(0.7),
            "{ground:?} covers {pins:?}, still on its way"
        );
        assert!(
            ground.bottom() >= s1.bottom() - px(0.7),
            "{ground:?} leaves {s1:?}, already here, out"
        );
    }
    settle(cx);
    assert_eq!(lines(cx)[..4], ["snoozed", "chat:s1", "chat:own", "pins"]);
}

#[gpui_kit::test]
fn what_ends_with_a_reply_its_user_stops_leaves_no_room(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    cx.update(|_, cx| go(Place::Chat("mine".into()), cx));
    settle(cx);
    agents(&["a", "b", "c"], &staged, cx);
    let first = top("chat:mine", cx);
    assert_eq!(top("chat:c1", cx), first + ROW + 3. * UNDER);
    staged.answers("cancel_run", |_| Ok(Value::Null));
    click("send", cx);
    assert_eq!(staged.asked("cancel_run").len(), 1, "it is Stop by then");
    // Its agent has twenty seconds to end.
    wait(19., cx);
    assert_eq!(tops("agent:", cx).len(), 3);
    staged.ends("mine-run", "cancelled");
    settle(cx);
    assert!(tops("agent:", cx).is_empty());
    assert_eq!(top("chat:mine", cx), first);
    assert_eq!(top("chat:c1", cx), first + ROW);
}

#[gpui_kit::test]
fn the_chats_of_a_run_its_user_ends_leave_no_room(cx: &mut TestAppContext) {
    let listed = vec![
        chat("mine", "My chat", "14:00", json!({})),
        chat("other", "Another", "13:00", json!({})),
        running("step", "Draw the sword", "14:20", json!({})),
        running("next", "Draw the shield", "14:21", json!({})),
    ];
    let (staged, cx) = open(workspace(listed, json!({})), "other", cx);
    // Has the store tell how the run `id` stands, which my chat started and works in the two others, and
    // answers how far beneath my chat the next one is then.
    let tells = |at: u64, id: &str, status: &str, cx: &mut VisualTestContext| {
        let run = json!({ "kind": "run", "revision": at, "status": status, "caller": "mine",
            "createdAt": "2026-12-22T14:20:00.000Z", "definitionId": "art",
            "conversations": ["step", "next"] });
        let docs = [flow(id, "Art", run), flow("art", "Art", json!({}))];
        let listed = json!({ "revision": at, "now": 0, "docs": docs, "removed": [], "leases": {},
            "store": "local" });
        staged.answers("workflow_store", move |_| Ok(listed.clone()));
        let told = json!({ "mode": "local", "revision": at });
        tell("studio-workflows", told, cx);
        settle(cx);
        let works = if status == "running" { 2 } else { 0 };
        assert_eq!(of_kind("worker:", cx).len(), works, "{id} is {status}");
        top("chat:other", cx) - top("chat:mine", cx)
    };
    let of_two = ROW + 2. * UNDER;
    assert_eq!(tells(1, "one", "running", cx), of_two);
    // One that ends by itself leaves the room of its chats, which the next takes.
    assert_eq!(tells(2, "one", "completed", cx), of_two);
    assert_eq!(tells(3, "run", "running", cx), of_two);
    cx.update(|window, cx| crate::workflows::ask_to_stop(&"run".into(), &"Art".into(), window, cx));
    settle(cx);
    click("ends/yes", cx);
    assert_eq!(tells(4, "run", "stopped", cx), ROW);
}

/// Lets so many seconds pass in which nothing happens.
fn wait(seconds: f32, cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(Duration::from_secs_f32(seconds));
    settle(cx);
}

/// Asked for on 2026-12-24: "so the left menu doesn't have layout shift or scroll shift everytime a
/// chat/subchat is removed".
#[gpui_kit::test]
fn nothing_moves_by_itself_however_long_room_was_left(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b", "c"], &staged, cx);
    let before = chats(cx);
    // Nobody is in the list, then the pointer rests in it.
    agents(&["c"], &staged, cx);
    agents(&[], &staged, cx);
    away_elsewhere("c6", true, cx);
    wait(60., cx);
    assert_still(&before, &chats(cx), "its reader does something else");
    point_at("chat:c4", cx);
    wait(60., cx);
    assert_still(&before, &chats(cx), "the pointer rests in it");
    // As its reader goes on, all of it closes.
    point_elsewhere(cx);
    let first = before["chat:mine"];
    assert_eq!(top("chat:c1", cx), first + ROW);
    assert_eq!(top("chat:c8", cx), first + 7. * ROW);
}

#[gpui_kit::test]
fn a_new_chat_that_is_emptied_leaves_no_room(cx: &mut TestAppContext) {
    let (_, cx) = open(two_folders(), "", cx);
    let before = chats(cx);
    let studio = heading(STUDIO, cx);
    point_at(&studio, cx);
    click(&format!("{studio}/new"), cx);
    cx.simulate_input("Water the plants");
    settle(cx);
    assert_eq!(of_kind("draft:", cx).len(), 1);
    assert_eq!(top("chat:a1", cx), before["chat:a1"] + ROW);
    testing::choose_all(cx);
    keys("backspace", cx);
    assert!(tops("draft:", cx).is_empty());
    assert_eq!(chats(cx), before);
}

#[gpui_kit::test]
fn a_card_whose_chat_goes_on_leaves_no_room(cx: &mut TestAppContext) {
    let (staged, cx) = with_cards(cx);
    // Its row is higher than its card was, so that it takes more than that left.
    cx.update(|_, cx| look::set("row.lines", 2, cx));
    settle(cx);
    click("card:s1/open", cx);
    assert_eq!(beneath_cards(cx), 10.);
    cx.simulate_input("Going on");
    keys("enter", cx);
    assert_eq!(staged.asked("send_message").len(), 1);
    assert_eq!(of_kind("card:", cx), ["s2", "l1", "l2"]);
    assert_eq!(rows(cx)[0], "s1");
    assert_eq!(beneath_cards(cx), 10.);
}

#[gpui_kit::test]
fn nothing_closes_under_an_open_menu(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b"], &staged, cx);
    ask_menu("chat:c4", cx);
    let before = chats(cx);
    agents(&[], &staged, cx);
    away_elsewhere("c6", true, cx);
    wait(30., cx);
    assert!(has("menu/Pin", cx));
    assert_still(&before, &chats(cx), "a menu of it is open");
    keys("escape", cx);
    assert_still(&before, &chats(cx), "the keyboard is on the row again");
    cx.simulate_click(point(px(800.), px(500.)), Modifiers::default());
    settle(cx);
    assert_eq!(top("chat:c1", cx), before["chat:mine"] + ROW);
}

#[gpui_kit::test]
fn the_next_row_comes_under_the_pointer_beneath_room_too(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    leaves_room(3, &staged, cx);
    let before = chats(cx);
    // Right beneath the room, and one after another.
    for (own, next) in [("c1", "c2"), ("c2", "c3")] {
        point_at(&format!("chat:{own}"), cx);
        click(&format!("chat:{own}/archive"), cx);
        let after = chats(cx);
        assert_eq!(after["chat:mine"], before["chat:mine"]);
        assert_eq!(after[&format!("chat:{next}")], before["chat:c1"]);
    }
    // One pinned from further down takes of the room what it needs.
    let before = chats(cx);
    cx.update(|_, cx| super::super::pin(&"c6".into(), cx));
    settle(cx);
    let after = chats(cx);
    for still in ["c3", "c4", "c5"].map(|id| format!("chat:{id}")) {
        assert_eq!(after[&still], before[&still], "{still}");
    }
    assert_eq!(after["chat:c7"], before["chat:c6"]);
}

/// A chat of the folder at `folder`.
fn of(id: &str, used: &str, folder: &str) -> Value {
    let more = json!({ "location": at_folder(folder) });
    chat(id, &format!("Chat {id}"), used, more)
}

/// Two folders, the first of which was used first.
fn two_folders() -> Value {
    let listed = vec![
        of("a1", "14:50", STUDIO),
        of("b1", "14:00", TOOLS),
        of("b2", "13:50", TOOLS),
        of("a2", "13:00", STUDIO),
        of("a3", "12:00", STUDIO),
    ];
    workspace(listed, json!({}))
}

/// The heading of the folder at `path`.
fn heading(path: &str, cx: &mut VisualTestContext) -> String {
    let mut folders = of_kind("folder:", cx).into_iter();
    let folder = folders.find(|folder| folder.ends_with(path));
    format!("folder:{}", folder.expect("it is in sight"))
}

/// Another device has the folders at `paths` stand in this order.
fn placed_elsewhere(paths: &[&str], cx: &mut VisualTestContext) {
    let ranks = paths.iter().zip(1..).map(|(path, at)| {
        json!({ "id": format!("pc/win/win/{path}"), "rank": at.to_string(), "at": NOW })
    });
    let order = json!({ "folders": ranks.collect::<Vec<_>>() });
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let put = |raw: &mut Map<String, Value>| {
                raw.insert("sidebarOrder".into(), order);
            };
            workspace.change_settings(put, cx);
        });
    });
    settle(cx);
}

/// The window over a folder of ten chats, a1 to a10, the last of which is the last that shows, and
/// another beneath it. The next chat, which the keyboard goes on to from a10, is out of sight.
fn ten_in_sight(cx: &mut TestAppContext) -> (BTreeMap<String, f32>, &mut VisualTestContext) {
    let mut listed: Vec<Value> = (1..=10)
        .map(|at| of(&format!("a{at}"), &format!("13:{}", 59 - at), STUDIO))
        .collect();
    listed.extend((1..=9).map(|at| of(&format!("b{at}"), &format!("14:{}", 59 - at), TOOLS)));
    let (_, cx) = open(workspace(listed, json!({})), "a1", cx);
    let beneath = view(cx).bottom().as_f32() - top("chat:a10", cx) - 40.;
    cx.simulate_resize(size(px(1200.), px(1000. - beneath)));
    settle(cx);
    let before = chats(cx);
    assert!(before.contains_key("chat:a10") && !before.contains_key("chat:b1"));
    (before, cx)
}

#[gpui_kit::test]
fn the_last_chat_of_a_folder_leaves_all_above_it_where_it_is(cx: &mut TestAppContext) {
    let (before, cx) = ten_in_sight(cx);
    point_at("chat:a10", cx);
    click("chat:a10/archive", cx);
    let after = chats(cx);
    for own in (1..10).map(|at| format!("chat:a{at}")) {
        assert_eq!(after.get(&own), before.get(&own), "{own}");
    }
    let tools = heading(TOOLS, cx);
    let below = top(&tools, cx) - before["chat:a10"];
    assert!((0. ..15.).contains(&below), "{below}");
}

#[gpui_kit::test]
fn a_row_put_away_from_its_menu_scrolls_nothing(cx: &mut TestAppContext) {
    let (before, cx) = ten_in_sight(cx);
    ask_menu("chat:a10", cx);
    click("menu/Snooze", cx);
    let after = chats(cx);
    assert!(!after.contains_key("chat:a10"));
    for own in (1..10).map(|at| format!("chat:a{at}")) {
        assert_eq!(after.get(&own), before.get(&own), "{own}");
    }
}

#[gpui_kit::test]
fn what_takes_the_keyboard_comes_into_view_for_assistive_technology(cx: &mut TestAppContext) {
    let (_, cx) = ten_in_sight(cx);
    let tree = cx.update(|window, _| window.debug_a11y_tree_json());
    let tree: Value = serde_json::from_str(&tree.unwrap()).unwrap();
    let mut nodes = tree["nodes"].as_object().unwrap().values();
    let button = "Move Chat a10 to history";
    let node = nodes.find(|node| node["aria"]["label"] == button);
    let node = node.expect("it is read")["accesskit_id"].as_str().unwrap();
    let node = accesskit::NodeId(node.parse().unwrap());
    cx.simulate_accessibility_action(node, accesskit::Action::Click);
    settle(cx);
    assert_eq!(staged_away("a10", cx), Some(true));
    // It presses in the middle of the button, where no pointer moved to.
    let next = place("chat:b1", cx).expect("it is drawn");
    assert!(
        next.bottom() <= view(cx).bottom(),
        "{next:?} is out of sight"
    );
}

/// Whether the chat is in History.
fn staged_away(id: &str, cx: &mut VisualTestContext) -> Option<bool> {
    let workspace = cx.update(|_, cx| cx.model().workspace.clone());
    cx.update(|_, cx| Some(workspace.read(cx).row(id)?.archived))
}

#[gpui_kit::test]
fn one_put_away_after_another_brings_nothing_down(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    to_the_end(cx);
    let before = chats(cx);
    let first = before["chat:c44"];
    assert!(view(cx).bottom().as_f32() - first > view(cx).size.height.as_f32() / 2.);
    for own in 44..=60 {
        point_at(&format!("chat:c{own}"), cx);
        click(&format!("chat:c{own}/archive"), cx);
        let after = chats(cx);
        assert_eq!(after["chat:c43"], before["chat:c43"], "c{own} went");
        assert!(own == 60 || after[&format!("chat:c{}", own + 1)] == first);
    }
    // Hardly a chat shows by then: once the pointer left, the end of the list is where the view ends.
    point_elsewhere(cx);
    let beneath = view(cx).bottom().as_f32() - top("chat:c43", cx) - ROW;
    assert!((0. ..20.).contains(&beneath), "{beneath}");
}

#[gpui_kit::test]
fn the_list_stays_as_the_row_with_the_keyboard_ends_by_itself(cx: &mut TestAppContext) {
    let mut listed: Vec<Value> = (1..=50)
        .map(|at| {
            let used = format!("{:02}:{:02}", 13 - at / 60, 59 - at % 60);
            chat(&format!("c{at}"), &format!("Chat {at}"), &used, json!({}))
        })
        .collect();
    listed.push(running("mine", "Look around", "13:39", json!({})));
    let (staged, cx) = open(workspace(listed, json!({})), "c1", cx);
    agents(&["a", "b", "c"], &staged, cx);
    wheel(20. * ROW, cx);
    point_elsewhere(cx);
    let row = of_kind("agent:", cx)
        .into_iter()
        .find(|row| row.ends_with(":b"));
    let row = format!("agent:{}", row.expect("its sub-agents are in sight"));
    click("list/chats", cx);
    tab_to(&row, cx);
    let before = chats(cx);
    assert!(!before.contains_key("chat:c1"), "{before:?}");
    agents(&["a", "c"], &staged, cx);
    assert!(!has(&row, cx));
    assert_still(&before, &chats(cx), "it ended");
    assert_eq!(chats(cx).len(), before.len());
}

#[gpui_kit::test]
fn a_folder_stays_as_its_latest_chats_are_put_away(cx: &mut TestAppContext) {
    let (_, cx) = open(two_folders(), "b1", cx);
    let before = chats(cx);
    assert_eq!(rows(cx), ["a1", "a2", "a3", "b1", "b2"]);
    for next in ["a2", "a3"] {
        let own = format!("a{}", if next == "a2" { 1 } else { 2 });
        point_at(&format!("chat:{own}"), cx);
        click(&format!("chat:{own}/archive"), cx);
        let at = chats(cx)[&format!("chat:{next}")];
        assert_eq!(at, before["chat:a1"], "after {own}");
        // The keyboard goes on to it as well, not to the one that is first by now.
        keys("tab shift-tab", cx);
        assert_eq!(focused(cx), Some(format!("chat:{next}")));
        assert_eq!(chats(cx)[&format!("chat:{next}")], at);
    }
    // With the keyboard in the list its reader is there, wherever the pointer is.
    point_elsewhere(cx);
    assert_eq!(top("chat:a3", cx), before["chat:a1"]);
    cx.simulate_click(point(px(800.), px(500.)), Modifiers::default());
    settle(cx);
    assert_eq!(rows(cx), ["a3", "b1", "b2"]);
    assert_eq!(top("chat:a3", cx), before["chat:a1"]);
}

/// Nothing a chat does by itself, and none its user begins, has its folder change places with another.
#[gpui_kit::test]
fn folders_stay_whatever_their_chats_do(cx: &mut TestAppContext) {
    let elsewhere = json!({ "location": at_folder(TOOLS) });
    let mut works = running("works", "Sharpen the saw", "14:50", json!({}));
    with(&mut works, elsewhere);
    let listed = vec![
        works,
        chat("studio", "Paint the wall", "14:00", json!({})),
        of("alone", "13:00", ""),
        of("tools", "12:30", TOOLS),
        chat("first", "Build the studio", "12:00", json!({})),
    ];
    let (staged, cx) = open(workspace(listed, json!({})), "studio", cx);
    let order = ["studio", "first", "works", "tools", "alone"];
    assert_eq!(rows(cx), order);
    let before = tops("folder:", cx);
    assert_eq!(before.len(), 3);
    staged.ends("works-run", "complete");
    settle(cx);
    assert_eq!(rows(cx), order, "its reply ended");
    use_again("tools", cx);
    assert_eq!(
        rows(cx),
        ["studio", "first", "tools", "works", "alone"],
        "it was used again, and leads its own folder"
    );
    assert_eq!(tops("folder:", cx), before);
    // One begun in the last folder stands there, as a draft and once another device sent it.
    let tools = heading(TOOLS, cx);
    point_at(&tools, cx);
    click(&format!("{tools}/new"), cx);
    cx.simulate_input("Oil the hinges");
    settle(cx);
    let drafted = lines(cx);
    let draft = drafted.iter().position(|line| line.starts_with("draft:"));
    assert_eq!(drafted[draft.unwrap() - 1], tools);
    assert_eq!(of_kind("folder:", cx).len(), 3);
    let above = |own: &BTreeMap<String, f32>| -> Vec<f32> {
        let mut tops: Vec<f32> = own.values().copied().collect();
        tops.sort_by(f32::total_cmp);
        tops[..2].to_vec()
    };
    assert_eq!(above(&tops("folder:", cx)), above(&before));
    // Neither does one put away: what is in History counts for its folder's place too.
    away_elsewhere("first", true, cx);
    away_elsewhere("studio", true, cx);
    away_elsewhere("studio", false, cx);
    assert_eq!(rows(cx), ["studio", "tools", "works", "alone"]);
}

#[gpui_kit::test]
fn the_first_row_in_sight_takes_no_other_along(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    wheel(400., cx);
    point_elsewhere(cx);
    // Its user pins it: the next is in its place.
    let before = chats(cx);
    let (first, others) = first_of(&before);
    let id = first.strip_prefix("chat:").unwrap().to_owned();
    cx.update(|_, cx| super::super::pin(&id.into(), cx));
    settle(cx);
    let after = chats(cx);
    for other in &others {
        assert_eq!(after.get(other), Some(&(before[other] - ROW)), "{other}");
    }
    // It is used again under the pointer: the others stay.
    let (first, others) = first_of(&after);
    let half = view(cx).top().as_f32() - after[&first] > 15.;
    let (own, others) = match half {
        true => (&others[0], &others[1..]),
        false => (&first, &others[..]),
    };
    point_at(own, cx);
    use_again(own.strip_prefix("chat:").unwrap(), cx);
    let again = chats(cx);
    assert!(!again.contains_key(own), "{own} went atop: {again:?}");
    for other in others {
        assert_eq!(again.get(other), Some(&after[other]), "{other}");
    }
}

#[gpui_kit::test]
fn what_its_user_does_out_of_sight_moves_nothing(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    wheel(400., cx);
    point_elsewhere(cx);
    let before = chats(cx);
    assert!(!before.contains_key("chat:c2"), "{before:?}");
    cx.update(|_, cx| _ = super::super::archive(&"c2".into(), cx));
    settle(cx);
    assert_eq!(chats(cx), before, "a chat above");
    cx.update(|_, cx| super::super::pin(&"c55".into(), cx));
    settle(cx);
    assert_eq!(chats(cx), before, "one from below to above");
}

#[gpui_kit::test]
fn settings_leave_no_room(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let before = chats(cx);
    agents(&["a", "b"], &staged, cx);
    let subchats = |to: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| look::set("row.subs", to, cx));
        settle(cx);
    };
    subchats("chats", cx);
    assert_eq!(chats(cx), before, "its rows go with what they took");
    subchats("all", cx);
    assert_eq!(
        chats(cx)["chat:c1"],
        before["chat:c1"] + 2. * UNDER + AFTER_UNDER
    );
}

#[gpui_kit::test]
fn room_at_the_top_edge_closes_from_above(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    wheel(400., cx);
    point_elsewhere(cx);
    let seen = rows(cx);
    // Of these the first shows in part at most, and the ones after it are gone from sight's top.
    for gone in &seen[2..5] {
        away_elsewhere(gone, true, cx);
    }
    let after = chats(cx);
    wheel(
        after[&format!("chat:{}", seen[5])] - view(cx).top().as_f32() - 50.,
        cx,
    );
    point_elsewhere(cx);
    let next = format!("chat:{}", seen[5]);
    let at = top(&next, cx);
    assert!((at - view(cx).top().as_f32() - 50.).abs() < 1., "{at}");
    // What closes it comes from above, and what shows stays.
    let row = format!("chat:{}", seen[1]);
    assert!((top(&row, cx) - (at - ROW)).abs() < 0.01);
}

#[gpui_kit::test]
fn a_deleted_chat_leaves_no_room(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let before = chats(cx);
    ask_menu("chat:c4", cx);
    click("menu/Delete", cx);
    click("delete-confirm", cx);
    let after = chats(cx);
    assert_eq!(after["chat:c3"], before["chat:c3"]);
    assert_eq!(after["chat:c5"], before["chat:c4"]);
}

#[gpui_kit::test]
fn the_end_of_the_list_stays_as_rows_leave(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    to_the_end(cx);
    let before = chats(cx);
    assert!(before.contains_key("chat:c60"), "{before:?}");
    // One its user puts away gives its place to the next, and nothing comes down.
    point_at("chat:c56", cx);
    click("chat:c56/archive", cx);
    let after = chats(cx);
    assert_eq!(after["chat:c55"], before["chat:c55"]);
    assert_eq!(after["chat:c57"], before["chat:c56"]);
    assert_eq!(after["chat:c60"], before["chat:c59"]);
    // The blank room beneath is no place to scroll to, and goes as its reader scrolls up.
    wheel(300., cx);
    assert_eq!(chats(cx), after, "there is nothing further down");
    wheel(-10., cx);
    assert_eq!(top("chat:c50", cx), after["chat:c50"] + 10.);
    wheel(300., cx);
    assert_eq!(top("chat:c50", cx), after["chat:c50"] + 10.);
    // Once they left it is where the view ends again.
    point_elsewhere(cx);
    assert_eq!(chats(cx)["chat:c60"], before["chat:c60"]);
    // One that leaves by itself moves nothing either.
    let before = chats(cx);
    away_elsewhere("c52", true, cx);
    wait(60., cx);
    assert_still(&before, &chats(cx), "one went to History elsewhere");
}

#[gpui_kit::test]
fn the_end_of_the_list_stays_as_the_window_gets_higher(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    to_the_end(cx);
    for gone in ["c58", "c59", "c60"] {
        away_elsewhere(gone, true, cx);
    }
    let before = chats(cx);
    let (first, _) = first_of(&before);
    let is_hidden = view(cx).top().as_f32() - before[&first];
    cx.simulate_resize(size(px(1200.), px(1040.)));
    settle(cx);
    assert_eq!(
        chats(cx),
        before,
        "{is_hidden} of the first is out of sight"
    );
}

#[gpui_kit::test]
fn a_list_that_fits_again_is_at_its_beginning_once_it_is_left(cx: &mut TestAppContext) {
    let (_, cx) = at_work(12, cx);
    cx.simulate_resize(size(px(1200.), px(520.)));
    settle(cx);
    let first = top("chat:mine", cx);
    wheel(20., cx);
    assert_eq!(top("chat:mine", cx), first - 20.);
    // From the last on, so that no room is left between two of them.
    for gone in (5..=12).rev() {
        away_elsewhere(&format!("c{gone}"), true, cx);
    }
    assert_eq!(rows(cx), ["mine", "c1", "c2", "c3", "c4"]);
    assert_eq!(top("chat:mine", cx), first - 20., "the pointer is in it");
    let ends = top("chat:c4", cx) + ROW + 20. + 12.;
    assert!(ends < view(cx).bottom().as_f32(), "all of it would show");
    point_elsewhere(cx);
    assert_eq!(top("chat:mine", cx), first);
}

#[gpui_kit::test]
fn a_list_never_shows_more_room_than_lines(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(30, cx);
    cx.simulate_resize(size(px(1200.), px(560.)));
    settle(cx);
    let (first, height) = (top("chat:mine", cx), view(cx).size.height.as_f32());
    let all: Vec<String> = ('a'..='p').map(String::from).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    assert!(height < 16. * UNDER, "they fill all of it: {height}");
    // So much at once that hardly a chat is left where they were.
    agents(&all, &staged, cx);
    assert!(!chats(cx).contains_key("chat:c1"));
    agents(&[], &staged, cx);
    assert_eq!(top("chat:mine", cx), first);
    assert_eq!(top("chat:c1", cx), first + ROW);
    // Where none is, those above come down, or those beneath up.
    agents(&all, &staged, cx);
    let above = first + ROW - view(cx).top().as_f32();
    assert!(
        height + above < first + 16. * UNDER,
        "nor does what is beneath"
    );
    wheel(above, cx);
    point_elsewhere(cx);
    assert_eq!(chats(cx).len(), 0, "only what works for one shows");
    agents(&[], &staged, cx);
    let shown = chats(cx);
    assert!(shown.len() as f32 > height / ROW - 2., "{shown:?}");
}

#[gpui_kit::test]
fn a_heading_stays_as_it_folds_at_the_end(cx: &mut TestAppContext) {
    let listed = (0..50).map(|at| {
        let used = format!("{:02}:{:02}", 13 + at / 40, 59 - at % 40);
        let folder = if at < 40 { STUDIO } else { TOOLS };
        let more = json!({ "location": at_folder(folder) });
        chat(&format!("c{at}"), &format!("Chat {at}"), &used, more)
    });
    let (_, cx) = open(workspace(listed.collect(), json!({})), "c1", cx);
    to_the_end(cx);
    let mut tools = of_kind("folder:", cx).into_iter();
    let tools = tools.rfind(|folder| folder.ends_with(TOOLS));
    let tools = format!("folder:{}", tools.expect("its heading is in sight"));
    let (heading, before) = (top(&tools, cx), chats(cx));
    click(&tools, cx);
    assert_eq!(top(&tools, cx), heading, "it folds where it is");
    let after = chats(cx);
    assert_eq!(after["chat:c39"], before["chat:c39"]);
    click(&tools, cx);
    assert_eq!(top(&tools, cx), heading, "and unfolds there");
    assert_eq!(chats(cx), before);
}

#[gpui_kit::test]
fn whatever_its_reader_folds_closes_up_at_once(cx: &mut TestAppContext) {
    let away = |id: &str, used: &str, path: &str| {
        let mut chat = of(id, used, path);
        with(&mut chat, json!({ "archived": true }));
        chat
    };
    let mut review = running("review", "Review", "14:20", json!({}));
    with(&mut review, json!({ "startedBy": { "chatId": "a1" } }));
    let listed = vec![
        of("p1", "14:50", STUDIO),
        of("p2", "14:40", STUDIO),
        running("a1", "At work", "14:30", json!({})),
        review,
        of("a2", "14:10", STUDIO),
        away("h1", "12:40", STUDIO),
        away("h2", "12:30", STUDIO),
        away("t1", "12:20", TOOLS),
    ];
    let pin = |id: &str| json!({ "conversationId": id, "at": NOW });
    let more = json!({ "pins": [pin("p1"), pin("p2")] });
    let (_, cx) = open(workspace(listed, more), "a2", cx);
    // The pointer stays on the heading, for which nothing would close by itself.
    let folds = |heading: &str, next: &str, cx: &mut VisualTestContext| {
        let before = top(heading, cx);
        assert!(
            top(next, cx) - before > 60.,
            "{heading} has nothing to fold"
        );
        click(heading, cx);
        assert_eq!(top(heading, cx), before, "{heading} stays");
        assert_eq!(top(next, cx) - before, 40., "beneath {heading}");
    };
    let studio = heading(STUDIO, cx);
    folds("pins", &studio, cx);
    // What works for a chat, from the menu of its row.
    assert_eq!(top("chat:a2", cx) - top("chat:a1", cx), ROW + UNDER);
    ask_menu("chat:a1", cx);
    click("menu/Sub-chats", cx);
    assert_eq!(top("chat:a2", cx) - top("chat:a1", cx), ROW);
    let arranged = |name: &str, to: &str, cx: &mut VisualTestContext| {
        let (name, to) = (name.to_owned(), to.to_owned());
        cx.update(|_, cx| look::set(&name, to, cx));
        settle(cx);
    };
    arranged("side.group", "state", cx);
    folds("doing:Some(Works)", "doing:None", cx);
    arranged("side.past", "folder", cx);
    click("list/history", cx);
    let folders = places("folder:", cx).into_iter();
    let mut folders: Vec<_> = folders.filter(|own| !own.0.ends_with("/new")).collect();
    folders.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap());
    folds(&folders[0].0, &folders[1].0, cx);
}

#[gpui_kit::test]
fn what_comes_atop_the_list_shows(cx: &mut TestAppContext) {
    let mut listed: Vec<Value> = (1..=8)
        .map(|at| {
            chat(
                &format!("c{at}"),
                &format!("Chat {at}"),
                &format!("13:{}", 59 - at),
                json!({}),
            )
        })
        .collect();
    listed.push(chat(
        "away",
        "Snoozed",
        "10:00",
        json!({ "archived": true }),
    ));
    let more = json!({ "appSessions": [{ "id": "now", "environmentId": "win",
        "startedAt": "2026-12-22T14:00:00.000Z" }] });
    let (_, cx) = open(workspace(listed, more), "c1", cx);
    let is_atop = |cx: &mut VisualTestContext| {
        let below = view(cx).top().as_f32();
        has("backs", cx) && (top("backs", cx) - below).abs() < 2.
    };
    // Has another device say that a chat was snoozed until this start of the app, or never was.
    let backs = |is: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                let snooze = json!({ "conversationId": "away", "lastMessageId": "away-said",
                    "at": "2026-12-22T13:03:00.000Z" });
                let snoozes = if is { json!([snooze]) } else { json!([]) };
                let put = |raw: &mut Map<String, Value>| {
                    raw.insert("snoozes".into(), snoozes);
                };
                workspace.change_settings(put, cx);
            });
        });
        settle(cx);
    };
    let own = top("chat:c3", cx);
    backs(true, cx);
    assert!(is_atop(cx), "it stands atop the list");
    let moved = top("chat:c3", cx);
    assert!(moved > own);
    // As it ends, nothing comes up under it.
    backs(false, cx);
    assert!(!has("backs", cx));
    assert_eq!(top("chat:c3", cx), moved);
    // While the pointer is on a row, that stays, and what came shows once the pointer left.
    cx.update(|_, cx| go(Place::Chat("c4".into()), cx));
    settle(cx);
    assert_eq!(top("chat:c3", cx), own);
    point_at("chat:c3", cx);
    backs(true, cx);
    assert_eq!(top("chat:c3", cx), own);
    point_elsewhere(cx);
    assert!(is_atop(cx));
    assert_eq!(top("chat:c3", cx), moved);
}

/// The chat is the most recently used by now.
fn use_again(id: &str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let put = |raw: &mut Map<String, Value>| {
                raw.insert("updatedAt".into(), "2026-12-22T14:59:30.000Z".into());
            };
            workspace.change_chat(id, put, cx);
        });
    });
    settle(cx);
}

/// Another device puts the second of three folders of so many chats each above the others, in a list
/// scrolled so far: it goes out of sight, and nothing else moves.
#[track_caller]
fn second_folder_goes(counts: [usize; 3], by: f32, pointed: bool, cx: &mut TestAppContext) {
    let paths = [STUDIO, TOOLS, "C:\\Projects\\garden"];
    let of = |folder: usize| {
        let more = json!({ "location": at_folder(paths[folder]) });
        (0..counts[folder]).map(move |at| {
            let id = format!("{}{at}", ["a", "b", "c"][folder]);
            let used = format!("{}:{}", 12 + folder, 59 - at);
            chat(&id, &format!("Chat {id}"), &used, more.clone())
        })
    };
    let listed: Vec<Value> = (0..3).flat_map(of).collect();
    let (_, cx) = open(workspace(listed, json!({})), "a0", cx);
    wheel(by, cx);
    match pointed {
        true => {
            let tools = heading(TOOLS, cx);
            point_at(&tools, cx);
        }
        false => point_elsewhere(cx),
    }
    let before = chats(cx);
    assert!(before.contains_key("chat:b1") && before.contains_key("chat:c0"));
    placed_elsewhere(&[TOOLS, STUDIO, paths[2]], cx);
    let after = chats(cx);
    for (name, top) in &before {
        if !name.starts_with("chat:b") {
            assert_eq!(after.get(name), Some(top), "{name}");
        }
    }
}

#[gpui_kit::test]
fn a_small_folder_that_goes_to_the_top_takes_no_other_along(cx: &mut TestAppContext) {
    second_folder_goes([20, 3, 30], 400., false, cx);
}

#[gpui_kit::test]
fn a_small_folder_that_goes_from_under_the_pointer_takes_none_along(cx: &mut TestAppContext) {
    second_folder_goes([20, 3, 30], 400., true, cx);
}

#[gpui_kit::test]
fn a_folder_that_goes_above_a_shorter_one_takes_no_other_along(cx: &mut TestAppContext) {
    second_folder_goes([10, 8, 30], 150., false, cx);
}

#[gpui_kit::test]
fn an_act_does_not_outlive_its_moment(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let before = chats(cx);
    // Nothing of it shows in this list.
    cx.update(|_, cx| super::super::end_snooze(&"c4".into(), cx));
    cx.executor().advance_clock(Duration::from_secs(31));
    away_elsewhere("c4", true, cx);
    assert_still(&before, &chats(cx), "another device put it away later");
    // Nor once it showed: back from there, the same chat goes by itself right after.
    away_elsewhere("c4", false, cx);
    cx.update(|_, cx| _ = super::super::archive(&"c4".into(), cx));
    settle(cx);
    away_elsewhere("c4", false, cx);
    let before = chats(cx);
    assert!(before.contains_key("chat:c4"));
    away_elsewhere("c4", true, cx);
    assert_still(
        &before,
        &chats(cx),
        "another device put it away right after",
    );
}

#[gpui_kit::test]
fn a_chat_used_again_moves_only_those_it_passes(cx: &mut TestAppContext) {
    let (_, cx) = at_work(12, cx);
    let before = chats(cx);
    use_again("c6", cx);
    let after = chats(cx);
    assert_eq!(rows(cx)[..3], ["c6", "mine", "c1"]);
    assert_eq!(after["chat:c6"], before["chat:mine"]);
    assert_eq!(after["chat:c5"], before["chat:c6"]);
    for at in 7..=12 {
        let name = format!("chat:c{at}");
        assert_eq!(after[&name], before[&name]);
    }
}

#[gpui_kit::test]
fn a_chat_used_again_takes_the_room_there_is(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(12, cx);
    leaves_room(3, &staged, cx);
    let before = chats(cx);
    use_again("c6", cx);
    let after = chats(cx);
    assert_eq!(after["chat:c6"], before["chat:mine"]);
    assert_eq!(after["chat:mine"], before["chat:mine"] + ROW);
    for at in (1..=12).filter(|at| *at != 6) {
        let name = format!("chat:c{at}");
        assert_eq!(after[&name], before[&name], "{name}");
    }
}

#[gpui_kit::test]
fn a_chat_with_more_under_it_passes_the_row_under_the_pointer(cx: &mut TestAppContext) {
    let mut listed: Vec<Value> = (1..=8)
        .map(|at| {
            let used = format!("13:{}", 59 - at);
            chat(&format!("c{at}"), &format!("Chat {at}"), &used, json!({}))
        })
        .collect();
    for started in ["one", "two", "three"] {
        let mut at_work = running(started, started, "13:10", json!({}));
        with(&mut at_work, json!({ "startedBy": { "chatId": "c3" } }));
        listed.push(at_work);
    }
    let (_, cx) = open(workspace(listed, json!({})), "c1", cx);
    assert_eq!(of_kind("started:", cx).len(), 3);
    let before = chats(cx);
    point_at("chat:c2", cx);
    use_again("c3", cx);
    let order = cx.update(|_, cx| {
        let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
        let folder = board.borrow().groups.active.sections[0].folders[0].clone();
        folder.chats
    });
    assert_eq!(order[..3], ["c3", "c1", "c2"]);
    let after = chats(cx);
    assert!(!after.contains_key("chat:c3"), "it is above: {after:?}");
    assert_still(&before, &after, "one went atop");
    assert_eq!(after.len(), before.len() - 1);
}

#[gpui_kit::test]
fn the_list_stays_on_its_pixel_at_any_scale(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    cx.simulate_scale_factor_change(1.5);
    settle(cx);
    wheel(401., cx);
    point_elsewhere(cx);
    let pixels = |chats: &BTreeMap<String, f32>| -> BTreeMap<String, f32> {
        let whole = |y: &f32| (y * 1.5).round();
        chats
            .iter()
            .map(|(name, y)| (name.clone(), whole(y)))
            .collect()
    };
    let before = chats(cx);
    let (first, _) = first_of(&before);
    let still = |cx: &mut VisualTestContext, why: &str| {
        let after = chats(cx);
        for (name, y) in pixels(&after) {
            // What shows a pixel of itself at the edge may be there or not.
            let was = pixels(&before).get(&name).copied();
            assert!(was.is_none_or(|was| was == y), "{why}: {name} {was:?} {y}");
        }
        assert!(after.len() + 2 > before.len(), "{why}: {first} {after:?}");
    };
    for names in [&["a"][..], &["a", "b", "c"], &["b"], &[], &["d", "e"]] {
        agents(names, &staged, cx);
        still(cx, &format!("{names:?}"));
    }
    for gone in ["c1", "c3", "c4"] {
        away_elsewhere(gone, true, cx);
        still(cx, gone);
    }
}

/// Turns the wheel by notches without waiting for the way it glides.
fn notches(by: f32, name: &str, cx: &mut VisualTestContext) {
    crate::wheel::forget_movement();
    let at = place(name, cx).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0., -3. * by)),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

/// Lets `ms` pass with a frame every ten of them.
fn pass(ms: u64, cx: &mut VisualTestContext) {
    for _ in 0..ms.div_ceil(10) {
        cx.executor().advance_clock(Duration::from_millis(10));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_notch_on_its_way_goes_on_as_rows_above_come_and_go(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    wheel(500., cx);
    let row = format!("chat:{}", rows(cx)[8]);
    let from = top(&row, cx);
    notches(1., &row, cx);
    pass(70, cx);
    let before = top(&row, cx);
    assert!(
        before < from - 5. && before > from - 95.,
        "{from} to {before}"
    );
    says_agents(&["a", "b", "c"], &staged);
    cx.run_until_parked();
    let after = top(&row, cx);
    assert!(
        (after - before).abs() < 8.,
        "it jumped from {before} to {after}"
    );
    settle(cx);
    let ended = top(&row, cx);
    assert!(
        (ended - (from - 100.)).abs() < 1.,
        "it ended at {ended} from {from}"
    );
}

#[gpui_kit::test]
fn what_is_dragged_lands_among_rows_that_left_room(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    leaves_room(2, &staged, cx);
    // The room goes as the drag begins, with what is held where it is.
    let own = place("chat:c5", cx).unwrap().center();
    drag("chat:c5", own + point(px(0.), px(6.)), cx);
    let held = chats(cx);
    assert_eq!(held["chat:c1"], held["chat:mine"] + ROW);
    assert_eq!(held["chat:c4"], held["chat:mine"] + 4. * ROW);
    assert_eq!(held["chat:c6"], held["chat:mine"] + 6. * ROW);
    let to = place("chat:c2", cx).unwrap();
    let at = point(to.center().x, to.top() + px(2.));
    cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
    settle(cx);
    let_go(at, cx);
    assert_eq!(rows(cx)[..4], ["mine", "c1", "c5", "c2"]);
    let after = chats(cx);
    assert_eq!(after["chat:c2"], after["chat:c5"] + ROW);
    assert_eq!(
        after["chat:c1"],
        after["chat:mine"] + ROW,
        "no room is left blank"
    );
}

#[gpui_kit::test]
fn what_is_dragged_as_rows_slide_has_them_make_way(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let before = chats(cx);
    says_agents(&["a"], &staged);
    cx.run_until_parked();
    pass(50, cx);
    assert!(top("chat:c1", cx) < before["chat:c1"] + UNDER, "they slide");
    let own = place("chat:c5", cx).unwrap().center();
    drag("chat:c5", own - point(px(0.), px(2.2 * ROW)), cx);
    let down = UNDER + AFTER_UNDER;
    let held = chats(cx);
    assert_eq!(held["chat:c2"], before["chat:c2"] + down);
    assert_eq!(held["chat:c4"], before["chat:c5"] + down, "it made way");
}

#[gpui_kit::test]
fn what_has_to_move_slides_there(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let before = top("chat:c1", cx);
    says_agents(&["a"], &staged);
    cx.run_until_parked();
    assert_eq!(top("chat:c1", cx), before, "it sets off from where it was");
    pass(50, cx);
    let on_its_way = top("chat:c1", cx);
    let end = before + UNDER + AFTER_UNDER;
    assert!(before < on_its_way && on_its_way < end, "{on_its_way}");
    // Another that comes meanwhile takes it on from there.
    says_agents(&["a", "b"], &staged);
    cx.run_until_parked();
    assert!((top("chat:c1", cx) - on_its_way).abs() < 1.);
    settle(cx);
    assert_eq!(top("chat:c1", cx), end + UNDER);
    // Where nothing moves by itself it is there at once.
    cx.update(|_, cx| look::set("motion", "off", cx));
    settle(cx);
    says_agents(&["a", "b", "c"], &staged);
    cx.run_until_parked();
    assert_eq!(top("chat:c1", cx), end + 2. * UNDER);
}

#[gpui_kit::test]
fn the_row_with_the_keyboard_stays_there(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let own = top("chat:c3", cx);
    // The row itself, and then the button at its end.
    tab_to("chat:c3", cx);
    agents(&["a"], &staged, cx);
    assert_eq!(top("chat:c3", cx), own);
    tab_to("chat:c3/archive", cx);
    agents(&["a", "b"], &staged, cx);
    assert_eq!(top("chat:c3", cx), own);
    // Whatever row the pointer rests on meanwhile.
    point_at("chat:c1", cx);
    tab_to("chat:c4", cx);
    let own = top("chat:c4", cx);
    agents(&["a", "b", "c"], &staged, cx);
    assert_eq!(top("chat:c4", cx), own);
}

#[gpui_kit::test]
fn a_list_in_its_place_is_not_drawn_for_its_reader(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| super::super::list::drawn(cx));
    let goes = |to: Point<Pixels>, cx: &mut VisualTestContext| {
        let before = drawn(cx);
        cx.simulate_mouse_move(to, None, Modifiers::default());
        for _ in 0..40 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        drawn(cx) - before
    };
    let (within, beside) = (view(cx).center(), point(px(800.), px(500.)));
    goes(within, cx);
    assert_eq!(goes(beside, cx), 0, "nothing of it closes");
    agents(&["a"], &staged, cx);
    agents(&[], &staged, cx);
    goes(within, cx);
    assert!(goes(beside, cx) > 0, "its room does");
}
