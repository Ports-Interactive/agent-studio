//! What the reader of the list sees stays where it is while they use it and chats and sub-chats come, go and
//! move by themselves, over blank room, and closes up at once for what they do themself. For whoever does
//! something else no room is left at all.
use super::*;
use crate::{
    sidebar::{list, state::Scope},
    testing::{self, click, focused, keys, places},
};
use gpui_kit::{
    App, Bounds, MouseDownEvent, MouseExitEvent, MouseUpEvent, PlatformInput, ScrollDelta,
    ScrollEvent, accesskit, point,
};
use serde_json::Map;
use std::{collections::BTreeMap, fmt::Debug, time::Duration};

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

pub(super) fn says_agents(names: &[&str], staged: &Staged) {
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
    let at = place(name, cx).unwrap_or_else(|| panic!("there is no {name} of {:?}", lines(cx)));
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

/// Every line in sight, and where it begins.
pub(super) fn all_tops(cx: &mut VisualTestContext) -> BTreeMap<String, f32> {
    let view = view(cx);
    let all = lines(cx).into_iter();
    let measures = cx.update(|_, cx| cx.global::<Measures>().0.clone());
    let all = all.filter_map(|name| Some((measures.get(name.as_str()).copied()?, name)));
    let seen = all.filter(|(at, _)| at.bottom() > view.top() && at.top() < view.bottom());
    seen.map(|(at, name)| (name, at.top().as_f32())).collect()
}

/// Has `change` happen, for which each line that shows before it and after goes straight from the one place to
/// the other, in every frame. The cards of a box are none: they go with that, and are elsewhere in it at once.
#[track_caller]
pub(super) fn goes_straight<T: Debug>(
    why: &str,
    change: impl FnOnce(&mut VisualTestContext) -> T,
    cx: &mut VisualTestContext,
) -> T {
    let mut before = all_tops(cx);
    before.retain(|name, _| !name.starts_with("card:"));
    let what = change(cx);
    cx.run_until_parked();
    let mut frames = vec![all_tops(cx)];
    for _ in 0..24 {
        pass(10, cx);
        frames.push(all_tops(cx));
    }
    let after = frames.last().unwrap().clone();
    for (name, from) in &before {
        let Some(to) = after.get(name) else { continue };
        let ways: Vec<Option<f32>> = frames.iter().map(|own| own.get(name).copied()).collect();
        // Within a pixel, by which what moves goes.
        let is_on_way = |at: f32| (from.min(*to) - 1.1..=from.max(*to) + 1.1).contains(&at);
        let mut left = (from - to).abs();
        let is_straight = ways.iter().all(|at| {
            let is_nearer = at.is_some_and(|at| is_on_way(at) && (at - to).abs() < left + 1.1);
            left = at.map_or(left, |at| left.min((at - to).abs()));
            is_nearer
        });
        assert!(
            is_straight,
            "{why}, {what:?}: {name} went from {from} to {to} by {ways:?}"
        );
    }
    what
}

/// Has that many sub-agents of the running chat come and be done while its reader is in the list, which
/// leave their room under it.
#[track_caller]
fn leaves_room(count: usize, staged: &Staged, cx: &mut VisualTestContext) {
    agents(&["a", "b", "c", "d"][..count], staged, cx);
    stir(cx);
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

/// Has the pointer do something in the list, for the next three seconds of which nothing its reader sees
/// moves for what happens by itself: beneath the last line, so that it is at none of them.
fn stir(cx: &mut VisualTestContext) {
    let view = view(cx);
    let beneath = point(view.center().x, view.bottom() - px(6.));
    nudge(beneath, cx);
}

/// Moves the pointer to `to`, or a pixel beside it where it is there already.
pub(super) fn nudge(to: Point<Pixels>, cx: &mut VisualTestContext) {
    let at = cx.update(|window, _| window.mouse_position());
    let beside = if at == to { px(1.) } else { px(0.) };
    let to = to + point(beside, px(0.));
    cx.simulate_mouse_move(to, None, Modifiers::default());
    cx.run_until_parked();
}

/// Moves the pointer by a pixel where it is.
pub(super) fn goes_on(cx: &mut VisualTestContext) {
    let at = cx.update(|window, _| window.mouse_position());
    nudge(at, cx);
}

/// Another device moves the chat to History, or back.
pub(super) fn put_away(id: &str, away: bool, cx: &mut App) {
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
    let agents = |names: &[&str], staged: &Staged, cx: &mut VisualTestContext| {
        stir(cx);
        agents(names, staged, cx);
    };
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
    stir(cx);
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
    stir(cx);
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
    // It rests on a chat as its user writes to that, for whom what came atop shows again.
    leaves_room(2, &staged, cx);
    point_at("chat:c5", cx);
    keys("a", cx);
    is_tidy("they write", cx);
    // A key that writes nothing has nobody tell the list, which looks once no more was done in it for a
    // while, and waits no longer then.
    leaves_room(2, &staged, cx);
    point_at("chat:c5", cx);
    cx.simulate_keystrokes("right");
    pass(2700, cx);
    is_tidy("they went on in what they wrote", cx);
    // Who goes on there after a while is not waited for at all.
    agents(&["a", "b"], &staged, cx);
    point_at("chat:c5", cx);
    pass(3100, cx);
    cx.simulate_keystrokes("right");
    says_agents(&[], &staged);
    cx.run_until_parked();
    pass(200, cx);
    is_tidy("they had rested in it for long", cx);
    point_at("chat:c5", cx);
    agents(&["a"], &staged, cx);
    assert_eq!(top("chat:mine", cx), first - UNDER);
    keys("b", cx);
    assert_eq!(top("chat:mine", cx), first);
    agents(&[], &staged, cx);
    is_tidy("they go on writing", cx);
    // Or it left the window from there, which macOS only tells once.
    leaves_room(2, &staged, cx);
    point_at("chat:c5", cx);
    cx.simulate_event(MouseExitEvent {
        position: point(px(-1.), px(400.)),
        ..MouseExitEvent::default()
    });
    settle(cx);
    is_tidy("the pointer left the window", cx);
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
    is_tidy("nobody was in it", cx);
    // Its user went to another program, with the pointer where it was.
    leaves_room(2, &staged, cx);
    cx.deactivate_window();
    pass(300, cx);
    is_tidy("the window was left", cx);
}

/// Reported on 2026-12-27: "the left panel still keeping the layout wrong or with big holes for a long time
/// before correcting itself". Three days of the user's own chats had room in the list for half of the time,
/// since nothing closed what came to be blank while the pointer was over the chat.
#[gpui_kit::test]
fn what_leaves_by_itself_closes_up_for_whoever_does_something_else(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let first = chats(cx);
    let below = |of: &BTreeMap<String, f32>, by: f32| -> BTreeMap<String, f32> {
        let down = |name: &String| if name == "chat:mine" { 0. } else { by };
        let moved = of
            .iter()
            .map(|(name, top)| (name.clone(), top + down(name)));
        moved.collect()
    };
    point_elsewhere(cx);
    agents(&["a", "b", "c"], &staged, cx);
    assert_eq!(chats(cx), below(&first, 3. * UNDER));
    // Those beneath set off from where they were, and are there within a fifth of a second.
    says_agents(&["c"], &staged);
    cx.run_until_parked();
    assert_eq!(chats(cx), below(&first, 3. * UNDER));
    pass(50, cx);
    let on_its_way = top("chat:c1", cx) - first["chat:c1"];
    assert!((UNDER..3. * UNDER).contains(&on_its_way), "{on_its_way}");
    pass(150, cx);
    assert_eq!(chats(cx), below(&first, UNDER));
    // So with the reply itself, and with a chat another device puts away.
    staged.ends("mine-run", "complete");
    cx.run_until_parked();
    pass(400, cx);
    assert_eq!(chats(cx), first);
    cx.update(|_, cx| put_away("c4", true, cx));
    cx.run_until_parked();
    pass(200, cx);
    let after = chats(cx);
    assert_eq!(after["chat:c3"], first["chat:c3"]);
    assert_eq!(after["chat:c5"], first["chat:c4"]);
    assert_eq!(after["chat:c8"], first["chat:c7"]);
}

#[gpui_kit::test]
fn room_stays_while_the_pointer_goes_on_in_the_list_and_closes_once_it_rests(
    cx: &mut TestAppContext,
) {
    let (staged, cx) = at_work(8, cx);
    let first = chats(cx);
    agents(&["a", "b", "c"], &staged, cx);
    let before = chats(cx);
    point_at("chat:c4", cx);
    agents(&["b"], &staged, cx);
    away_elsewhere("c6", true, cx);
    // However long it goes on.
    for _ in 0..8 {
        goes_on(cx);
        pass(2500, cx);
        assert_still(&before, &chats(cx), "its reader looks for something there");
    }
    // Windows tells of a pointer that did not move as well, which is none that goes on.
    let at = cx.update(|window, _| window.mouse_position());
    cx.simulate_mouse_move(at, None, Modifiers::default());
    pass(400, cx);
    assert_still(&before, &chats(cx), "it rests for a moment");
    pass(300, cx);
    let after = chats(cx);
    assert_eq!(after["chat:mine"], first["chat:mine"]);
    assert_eq!(after["chat:c1"], first["chat:c1"] + UNDER);
    assert_eq!(after["chat:c7"], first["chat:c6"] + UNDER);
    // What happens from then on closes at once, for the pointer rests still.
    says_agents(&[], &staged);
    cx.run_until_parked();
    pass(200, cx);
    assert_eq!(top("chat:c1", cx), first["chat:c1"]);
    // As it moves again its reader is back.
    goes_on(cx);
    let before = chats(cx);
    away_elsewhere("c2", true, cx);
    assert_still(&before, &chats(cx), "they use it again");
}

#[gpui_kit::test]
fn what_came_atop_the_row_under_the_pointer_shows_once_that_rests(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let first = chats(cx);
    point_at("chat:c3", cx);
    agents(&["a", "b"], &staged, cx);
    let after = chats(cx);
    assert_eq!(after["chat:c3"], first["chat:c3"]);
    assert_eq!(after["chat:mine"], first["chat:mine"] - 2. * UNDER);
    pass(3000, cx);
    let after = chats(cx);
    assert_eq!(
        after["chat:mine"], first["chat:mine"],
        "it is at its beginning"
    );
    assert_eq!(after["chat:c3"], first["chat:c3"] + 2. * UNDER);
    // While it rests what comes shows at once.
    says_agents(&["a", "b", "c"], &staged);
    cx.run_until_parked();
    pass(200, cx);
    assert_eq!(top("chat:mine", cx), first["chat:mine"]);
    assert_eq!(top("chat:c3", cx), first["chat:c3"] + 3. * UNDER);
}

#[gpui_kit::test]
fn a_scrolled_list_closes_around_the_row_the_pointer_rests_at(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    wheel(400., cx);
    let seen = rows(cx);
    let own = format!("chat:{}", seen[9]);
    point_at(&own, cx);
    let before = chats(cx);
    for gone in [&seen[4], &seen[6], &seen[12]] {
        away_elsewhere(gone, true, cx);
        assert_still(&before, &chats(cx), "it is used");
        goes_on(cx);
    }
    let closes = |cx: &mut VisualTestContext| {
        let after = chats(cx);
        assert_eq!(after[&own], before[&own], "the row at hand stays");
        let mut tops: Vec<f32> = after.values().copied().collect();
        tops.sort_by(f32::total_cmp);
        let apart = tops.windows(2).map(|two| two[1] - two[0]);
        let apart: Vec<f32> = apart.filter(|apart| (apart - ROW).abs() > 0.01).collect();
        assert_eq!(apart, [0.; 0], "no room is left");
    };
    pass(3300, cx);
    closes(cx);
    // At rest too, whatever goes above it or beneath.
    for gone in [&seen[7], &seen[11]] {
        cx.update(|_, cx| put_away(gone, true, cx));
        cx.run_until_parked();
        pass(200, cx);
        closes(cx);
    }
}

#[gpui_kit::test]
fn room_at_the_end_keeps_the_row_the_pointer_rests_at(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    to_the_end(cx);
    let first = chats(cx);
    // Chats are put away one after another, with a long look at each: the next is under the pointer.
    for own in 50..=54 {
        point_at(&format!("chat:c{own}"), cx);
        click(&format!("chat:c{own}/archive"), cx);
        pass(4000, cx);
        let after = chats(cx);
        assert_eq!(after["chat:c49"], first["chat:c49"], "c{own} went");
        assert_eq!(after[&format!("chat:c{}", own + 1)], first["chat:c50"]);
    }
    // So it is as one goes by itself, long after they did anything.
    away_elsewhere("c60", true, cx);
    pass(500, cx);
    assert_eq!(chats(cx)["chat:c55"], first["chat:c50"]);
    // Once the pointer left, the list ends where the view does.
    cx.simulate_mouse_move(point(px(800.), px(500.)), None, Modifiers::default());
    pass(600, cx);
    assert_eq!(chats(cx)["chat:c59"], first["chat:c60"]);
}

#[gpui_kit::test]
fn nothing_moves_while_something_in_it_is_held(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let first = chats(cx);
    let (left, held) = (MouseButton::Left, Modifiers::default());
    for name in ["chat:c4", "chat:c4/archive"] {
        point_elsewhere(cx);
        agents(&["a", "b"], &staged, cx);
        let before = chats(cx);
        point_at("chat:c4", cx);
        let at = place(name, cx).unwrap().center();
        cx.simulate_mouse_move(at, None, held);
        cx.simulate_mouse_down(at, left, held);
        says_agents(&[], &staged);
        cx.run_until_parked();
        pass(8000, cx);
        assert_still(&before, &chats(cx), "a button of the mouse is down on it");
        if name == "chat:c4" {
            cx.simulate_mouse_up(at, left, held);
            pass(2500, cx);
            assert_still(&before, &chats(cx), "it was let go a moment ago");
            pass(900, cx);
        } else {
            // Let go of elsewhere it puts no chat away.
            let beside = point(px(800.), px(500.));
            cx.simulate_mouse_move(beside, left, held);
            pass(4000, cx);
            assert_still(&before, &chats(cx), "it is down still");
            cx.simulate_mouse_up(beside, left, held);
            pass(700, cx);
        }
        assert_eq!(chats(cx), first, "{name} was let go of");
    }
}

/// What the lists hold may change while something of them is held: it is drawn as it was until that is let go
/// of, and right after shows what came of the rest.
#[gpui_kit::test]
fn what_changes_during_a_drag_shows_once_that_is_over(cx: &mut TestAppContext) {
    let (_, cx) = open(two_folders(), "", cx);
    let (left, held) = (MouseButton::Left, Modifiers::default());
    let before = lines(cx);
    let at = place("chat:a2", cx).unwrap().center();
    drag("chat:a2", at + point(px(0.), px(8.)), cx);
    // The other folder goes with the last of its chats, and one goes from where the drag is.
    cx.update(|_, cx| {
        for gone in ["b1", "b2", "a3"] {
            put_away(gone, true, cx);
        }
    });
    settle(cx);
    assert_eq!(lines(cx), before);
    for by in [20., 90., 160., 8.] {
        cx.simulate_mouse_move(at + point(px(0.), px(by)), left, held);
        pass(50, cx);
    }
    // Back in its place already, it is over with the next frame.
    cx.simulate_mouse_move(at, left, held);
    pass(50, cx);
    cx.simulate_mouse_up(at, left, held);
    pass(20, cx);
    let shown = cx.update(|_, cx| list::stands(cx)).lines;
    let shown: Vec<_> = shown.iter().map(|(name, _)| name.as_ref()).collect();
    assert_eq!(shown[1..], ["chat:a1", "chat:a2"]);
}

/// The button may be let go of where nobody tells of it, as over a window of the system's.
#[gpui_kit::test]
fn a_pointer_with_no_button_down_drags_nothing(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let (left, held) = (MouseButton::Left, Modifiers::default());
    let before = chats(cx);
    let at = place("chat:c3", cx).unwrap().center();
    let to = at + point(px(0.), px(3. * ROW));
    // Before it became a drag, and amid one.
    for drags in [false, true] {
        cx.simulate_mouse_move(at, None, held);
        cx.simulate_mouse_down(at, left, held);
        if drags {
            cx.simulate_mouse_move(at + point(px(0.), px(2. * ROW)), left, held);
            pass(200, cx);
            assert_ne!(chats(cx), before, "others make way");
        }
        cx.simulate_mouse_move(to, None, held);
        pass(500, cx);
        assert_eq!(chats(cx), before, "amid a drag: {drags}");
    }
    assert_eq!(rows(cx)[..5], ["mine", "c1", "c2", "c3", "c4"]);
}

/// A Mac tells of a press with Control as the right button's, and of its end as the other's where Control changed
/// meanwhile: it is over all the same.
#[gpui_kit::test]
fn a_press_that_ends_as_another_buttons_is_over(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let (left, right, held) = (MouseButton::Left, MouseButton::Right, Modifiers::default());
    let first = chats(cx);
    // What was dragged lands where it is.
    let to = place("chat:c3", cx).unwrap().center() - point(px(0.), px(4.));
    drag("chat:c5", to, cx);
    cx.simulate_mouse_up(to, right, held);
    settle(cx);
    assert_eq!(rows(cx)[..6], ["mine", "c1", "c2", "c5", "c3", "c4"]);
    // And nothing holds the list from then on, whichever of the two went down.
    for [down, up] in [[left, right], [right, left]] {
        point_elsewhere(cx);
        agents(&["a", "b"], &staged, cx);
        stir(cx);
        let at = cx.update(|window, _| window.mouse_position());
        cx.simulate_mouse_down(at, down, held);
        says_agents(&[], &staged);
        cx.run_until_parked();
        pass(3500, cx);
        assert!(top("chat:c1", cx) > first["chat:c1"], "it is held");
        cx.simulate_mouse_up(at, up, held);
        pass(3500, cx);
        assert_eq!(
            top("chat:c1", cx),
            first["chat:c1"],
            "{down:?} was let go of"
        );
    }
}

#[gpui_kit::test]
fn a_drag_that_goes_back_leaves_no_room(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    let first = chats(cx);
    let (left, held) = (MouseButton::Left, Modifiers::default());
    for escapes in [false, true] {
        leaves_room(2, &staged, cx);
        let at = place("chat:c5", cx).unwrap().center() + point(px(0.), px(6.));
        drag("chat:c5", at, cx);
        if escapes {
            cx.simulate_keystrokes("escape");
        }
        cx.simulate_mouse_up(at, left, held);
        // It settles, after which nothing else has the list drawn again.
        pass(3700, cx);
        assert_eq!(chats(cx), first, "by Escape: {escapes}");
        point_elsewhere(cx);
    }
}

/// The keyboard may have other things show in the sidebar before the button comes up, which is heard there too.
#[gpui_kit::test]
fn a_drag_is_over_as_its_button_comes_up_whatever_shows(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let shows = |scope: Scope, cx: &mut VisualTestContext| {
        cx.update(|_, cx| lists(cx).update(cx, |lists, cx| lists.show(scope, cx)));
        settle(cx);
    };
    let at = place("chat:c3", cx).unwrap().center();
    drag("chat:c5", at, cx);
    shows(Scope::Screens, cx);
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    settle(cx);
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| list::drawn(cx));
    let before = drawn(cx);
    pass(1000, cx);
    assert!(drawn(cx) - before < 4, "it is drawn on and on");
    shows(Scope::Active, cx);
    let before = chats(cx);
    cx.simulate_mouse_move(at + point(px(0.), px(3. * ROW)), None, Modifiers::default());
    settle(cx);
    assert_eq!(chats(cx), before, "nothing is held");
}

/// Whatever has the list lie elsewhere, nothing goes there by another way: what stays was never seen to move.
#[gpui_kit::test]
fn every_row_goes_straight_to_its_place(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    let works = |names: &'static [&'static str]| {
        let staged = staged.clone();
        move |_: &mut VisualTestContext| says_agents(names, &staged)
    };
    let away = |id: &'static str| {
        move |cx: &mut VisualTestContext| cx.update(|_, cx| put_away(id, true, cx))
    };
    // From its beginning, with the pointer resting further down, elsewhere, and in use.
    for (rests, waits) in [(true, 4000), (true, 0), (false, 0)] {
        match rests {
            true => point_at("chat:c8", cx),
            false => point_elsewhere(cx),
        }
        for names in [&["a", "b", "c"][..], &["c", "d"], &[]] {
            pass(waits, cx);
            goes_straight(
                &format!("{names:?} work, {rests} {waits}"),
                works(names),
                cx,
            );
        }
        pass(4000, cx);
    }
    // Scrolled, and at its end.
    for by in [400., 9000.] {
        wheel(by, cx);
        for (at, waits) in [(3, 4000), (9, 0)] {
            let row = format!("chat:{}", rows(cx)[at]);
            point_at(&row, cx);
            pass(waits, cx);
            goes_straight("three work above", works(&["a", "b", "c"]), cx);
            goes_straight("they are done", works(&[]), cx);
        }
    }
    point_elsewhere(cx);
    for id in ["c44", "c60", "c52"] {
        goes_straight(id, away(id), cx);
    }
    // What its user does from elsewhere is there at once.
    let toolbar = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| _ = super::super::archive(&"c55".into(), cx));
    };
    goes_straight("by its toolbar", toolbar, cx);
    let before = all_tops(cx);
    cx.update(|_, cx| _ = super::super::archive(&"c57".into(), cx));
    cx.run_until_parked();
    let after = all_tops(cx);
    pass(300, cx);
    assert_eq!(all_tops(cx), after, "nothing is on its way");
    assert_eq!(after["chat:c59"], before["chat:c59"]);
    // The last goes from under the pointer as one comes back above it, for which the end stays where it was.
    wheel(9000., cx);
    point_at("chat:c59", cx);
    pass(4000, cx);
    let at_once = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            put_away("c52", false, cx);
            put_away("c59", true, cx);
        });
    };
    goes_straight("one for another", at_once, cx);
}

/// Where all of it shows by the window's measure and not by the display's pixels, or the other way around, it would
/// close up again with each frame.
#[gpui_kit::test]
fn a_list_about_as_high_as_its_view_comes_to_rest(cx: &mut TestAppContext) {
    let (_, cx) = at_work(20, cx);
    cx.simulate_scale_factor_change(1.25);
    // Three go, or come back, as one does the other above them.
    let put = |from: usize, away: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            (from..from + 3).for_each(|at| put_away(&format!("c{at}"), away, cx));
            put_away("c5", !away, cx);
        });
        settle(cx);
    };
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| list::drawn(cx));
    put(18, true, cx);
    // Each row that is left out has it end at another part of a pixel of the display.
    for last in (14..=17).rev() {
        let resize = |high: f32, cx: &mut VisualTestContext| {
            cx.simulate_resize(size(px(1200.), px(high)));
            settle(cx);
            view(cx).size.height.as_f32()
        };
        let high = cx.update(|_, cx| list::stands(cx)).high;
        let more = resize(900., cx) - high;
        assert!((resize(900. - more, cx) - high).abs() < 0.01);
        // It scrolls as long as the three are there, which go from beneath the pointer's row.
        put(last + 1, false, cx);
        to_the_end(cx);
        point_at(&format!("chat:c{}", last - 4), cx);
        pass(3100, cx);
        put(last + 1, true, cx);
        pass(1000, cx);
        let before = drawn(cx);
        pass(1000, cx);
        let draws = drawn(cx) - before;
        assert!(draws < 4, "{draws} a second with {last}");
        // All of it shows then, and so it does from its beginning.
        let list::Stands { past, more, .. } = cx.update(|_, cx| list::stands(cx));
        assert_eq!([past, more], [0., 0.], "with {last}");
        cx.update(|_, cx| put_away(&format!("c{last}"), true, cx));
        settle(cx);
    }
}

/// Room at the end is for a row under the pointer, and for no more than half of what shows.
#[gpui_kit::test]
fn room_at_the_end_goes_where_there_is_no_row_to_keep(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    let ends = |last: &str, why: &str, cx: &mut VisualTestContext| {
        let beneath = view(cx).bottom().as_f32() - top(last, cx) - ROW;
        assert!((0. ..20.).contains(&beneath), "{why}: {beneath}");
    };
    // The last rows go one after another, from under a pointer that is over none then.
    to_the_end(cx);
    for own in 56..=60 {
        point_at(&format!("chat:c{own}"), cx);
        click(&format!("chat:c{own}/archive"), cx);
    }
    pass(2000, cx);
    assert!(view(cx).bottom().as_f32() - top("chat:c55", cx) > 5. * ROW);
    pass(1600, cx);
    ends("chat:c55", "nothing is under the pointer", cx);
    // It rests at a row that stays for it, as its user goes to another program, and then leaves that.
    to_the_end(cx);
    point_at("chat:c50", cx);
    away_elsewhere("c55", true, cx);
    pass(4000, cx);
    cx.update(|_, cx| list::leave(cx));
    pass(500, cx);
    assert!(view(cx).bottom().as_f32() - top("chat:c54", cx) > 1.5 * ROW);
    cx.simulate_mouse_move(point(px(800.), px(500.)), None, Modifiers::default());
    pass(500, cx);
    ends("chat:c54", "the pointer left a window that was left", cx);
    away_elsewhere("c55", false, cx);
    // So much goes beneath the one it is at that hardly anything else shows.
    to_the_end(cx);
    point_at("chat:c35", cx);
    let own = top("chat:c35", cx);
    for gone in (36..=55).rev() {
        goes_on(cx);
        away_elsewhere(&format!("c{gone}"), true, cx);
    }
    assert_eq!(top("chat:c35", cx), own, "it is used");
    pass(3600, cx);
    ends("chat:c35", "it is bare", cx);
}

/// A row the keyboard is on goes with the list, and needs no room at its end.
#[gpui_kit::test]
fn the_keyboard_keeps_no_room_at_the_end(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    to_the_end(cx);
    click("list/chats", cx);
    tab_to("chat:c46", cx);
    to_the_end(cx);
    let before = chats(cx);
    for gone in ["c60", "c59", "c58"] {
        away_elsewhere(gone, true, cx);
    }
    assert_eq!(top("chat:c46", cx), before["chat:c46"], "it is used");
    pass(3300, cx);
    let beneath = view(cx).bottom().as_f32() - top("chat:c57", cx) - ROW;
    assert!((0. ..20.).contains(&beneath), "{beneath}");
}

/// What the keyboard comes to is brought into view, for which the room its reader had seen is out of sight.
#[gpui_kit::test]
fn room_closes_as_the_keyboard_leaves_it_behind(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    click("list/chats", cx);
    wheel(400., cx);
    stir(cx);
    let gone = rows(cx)[22].clone();
    away_elsewhere(&gone, true, cx);
    let stands = |cx: &mut VisualTestContext| cx.update(|_, cx| list::stands(cx));
    assert!(stands(cx).more > 0.9 * ROW, "{gone} left its room");
    // It is drawn as it is by then, for as long as nothing else happens.
    keys("tab", cx);
    let now = stands(cx);
    assert!(now.past < 100. && now.more == 0., "{now:?}");
}

/// A trackpad scrolls by parts of a pixel, by which the list is at its beginning and is not.
#[gpui_kit::test]
fn a_part_of_a_pixel_from_its_beginning_the_list_comes_to_rest(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| list::drawn(cx));
    for scale in [1., 1.25, 1.5] {
        cx.simulate_scale_factor_change(scale);
        settle(cx);
        wheel(-9000., cx);
        let first = top("chat:mine", cx);
        let atop = top(&heading(STUDIO, cx), cx);
        wheel(0.25, cx);
        point_elsewhere(cx);
        pass(1000, cx);
        // Nothing of it is still to be done, for which a pointer that moves elsewhere would have it drawn.
        let before = drawn(cx);
        for by in 1..40 {
            nudge(point(px(800. + by as f32), px(500.)), cx);
        }
        assert!(drawn(cx) - before < 3, "at {scale} it is drawn for others");
        says_agents(&["a"], &staged);
        cx.run_until_parked();
        pass(1000, cx);
        // But for the time its reply takes, which goes on.
        let before = drawn(cx);
        pass(900, cx);
        assert!(drawn(cx) - before < 3, "at {scale} it is drawn on and on");
        assert_eq!(top("chat:mine", cx), first, "at {scale}");
        agents(&[], &staged, cx);
        // It is at its beginning to whoever looks at it, where what comes atop shows.
        wheel(0.25, cx);
        point_elsewhere(cx);
        for pins in [json!([{ "conversationId": "c30", "at": NOW }]), json!([])] {
            let is_pinned = pins != json!([]);
            cx.update(|_, cx| {
                let workspace = cx.model().workspace.clone();
                workspace.update(cx, |workspace, cx| {
                    let put = |raw: &mut Map<String, Value>| {
                        raw.insert("pins".into(), pins);
                    };
                    workspace.change_settings(put, cx);
                });
            });
            settle(cx);
            let leads = if is_pinned {
                "pins".to_owned()
            } else {
                heading(STUDIO, cx)
            };
            assert_eq!(top(&leads, cx), atop, "{leads} at {scale}");
        }
        assert_eq!(top("chat:mine", cx), first, "at {scale}");
    }
}

/// Scrolled to a part of a pixel, as by a trackpad, it is put back to a whole one, which is nobody's doing.
#[gpui_kit::test]
fn what_the_list_corrects_itself_is_no_use_of_it(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    for scale in [1., 1.25, 1.5] {
        cx.simulate_scale_factor_change(scale);
        settle(cx);
        // Room at the end keeps the row under the pointer where it is.
        wheel(9000., cx);
        wheel(-0.75, cx);
        point_at("chat:c50", cx);
        pass(4000, cx);
        away_elsewhere("c60", true, cx);
        let goes = |id: &str, away: bool, cx: &mut VisualTestContext| {
            cx.update(|_, cx| put_away(id, away, cx));
            cx.run_until_parked();
            pass(300, cx);
        };
        // What goes a moment later leaves none of its own.
        goes("c55", true, cx);
        let apart = top("chat:c56", cx) - top("chat:c54", cx);
        assert!((apart - ROW).abs() < 0.01, "{apart} at {scale}");
        for back in ["c60", "c55"] {
            goes(back, false, cx);
        }
    }
}

/// Whoever writes where the pointer rests and then turns the wheel is at the row under it again, until the next
/// key or until they leave.
#[gpui_kit::test]
fn the_wheel_has_the_pointer_over_the_list_after_a_key(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    // Down where that is more than nothing.
    let types_and_turns = |by: f32, cx: &mut VisualTestContext| {
        point_at("chat:c5", cx);
        pass(4000, cx);
        cx.simulate_keystrokes("right");
        let position = cx.update(|window, _| window.mouse_position());
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
            ..ScrollEvent::default()
        });
        pass(700, cx);
    };
    // Where it goes on, and where it does not.
    for by in [10., -10.] {
        wheel(-9000., cx);
        agents(&[], &staged, cx);
        types_and_turns(by, cx);
        let own = top("chat:c5", cx);
        agents(&["a", "b", "c"], &staged, cx);
        assert_eq!(top("chat:c5", cx), own, "three came above it, {by}");
    }
    // A key has nobody there, for which the list is at its beginning again.
    let own = top("chat:c5", cx);
    cx.simulate_keystrokes("right");
    pass(600, cx);
    assert_eq!(top("chat:c5", cx), own + 3. * UNDER + AFTER_UNDER);
    // So has a pointer that leaves.
    types_and_turns(-10., cx);
    agents(&[], &staged, cx);
    assert!(top("chat:c1", cx) - top("chat:mine", cx) > 2. * ROW);
    point_elsewhere(cx);
    assert_eq!(top("chat:c1", cx) - top("chat:mine", cx), ROW);
    // And a key that the list takes itself, at whose end no room stays for the pointer then.
    click("list/chats", cx);
    point_at("chat:c5", cx);
    keys("tab", cx);
    let position = cx.update(|window, _| window.mouse_position());
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-10.))),
        ..ScrollEvent::default()
    });
    keys("end", cx);
    pass(1000, cx);
    let beneath =
        |last: &str, cx: &mut VisualTestContext| view(cx).bottom().as_f32() - top(last, cx) - ROW;
    let least = beneath("chat:c60", cx);
    away_elsewhere("c60", true, cx);
    pass(3500, cx);
    assert_eq!(beneath("chat:c59", cx), least);
}

/// The pointer rests at one place, and its reader goes on with its button, with the wheel or elsewhere.
#[gpui_kit::test]
fn a_press_and_the_wheel_are_use_without_a_move(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    let (left, held) = (MouseButton::Left, Modifiers::default());
    // A press, the wheel, and the wheel where the list goes on no further, also after a key was pressed elsewhere,
    // since when the pointer is over nothing.
    let by = [None, Some(-10.), Some(10.)].map(|by| (by, false));
    for (turns, has_typed) in by
        .into_iter()
        .chain([(Some(-10.), true), (Some(10.), true)])
    {
        wheel(-9000., cx);
        point_elsewhere(cx);
        agents(&["a", "b"], &staged, cx);
        point_at("chat:c4", cx);
        let at = place("chat:c4", cx).unwrap().center();
        if has_typed {
            cx.simulate_keystrokes("right");
        }
        pass(4000, cx);
        if let Some(by) = turns {
            cx.simulate_event(ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.), px(by))),
                ..ScrollEvent::default()
            });
        } else {
            cx.simulate_mouse_down(at, left, held);
            cx.simulate_mouse_up(at, left, held);
        }
        pass(700, cx);
        let before = chats(cx);
        says_agents(&[], &staged);
        cx.run_until_parked();
        pass(1500, cx);
        assert_still(&before, &chats(cx), "it was used a moment ago");
        pass(1500, cx);
        let apart = top("chat:c1", cx) - top("chat:mine", cx);
        assert_eq!(apart, ROW, "by the wheel: {turns:?}, {has_typed}");
    }
    // A button that was let go of where nobody told of it holds nothing.
    wheel(-9000., cx);
    agents(&["a", "b"], &staged, cx);
    let at = place("chat:c4", cx).unwrap().center();
    cx.simulate_mouse_move(at, None, held);
    cx.simulate_mouse_down(at, left, held);
    says_agents(&[], &staged);
    cx.run_until_parked();
    pass(500, cx);
    cx.simulate_mouse_move(point(px(800.), px(500.)), None, held);
    pass(700, cx);
    assert_eq!(top("chat:c1", cx) - top("chat:mine", cx), ROW);
}

#[gpui_kit::test]
fn a_list_nobody_saw_is_there_at_once(cx: &mut TestAppContext) {
    use gpui_kit::WindowVisibility::{Hidden, Visible};
    let (staged, cx) = at_work(8, cx);
    let first = chats(cx);
    agents(&["a", "b", "c"], &staged, cx);
    cx.simulate_visibility_change(Hidden);
    says_agents(&[], &staged);
    cx.update(|_, cx| put_away("c4", true, cx));
    cx.run_until_parked();
    cx.simulate_visibility_change(Visible);
    cx.update(|window, _| window.refresh());
    let after = chats(cx);
    assert_eq!(after["chat:c1"], first["chat:c1"]);
    assert_eq!(after["chat:c5"], first["chat:c4"]);
    pass(100, cx);
    assert_eq!(chats(cx), after, "and stays");
}

#[gpui_kit::test]
fn no_look_opens_at_a_row_that_comes_under_a_resting_pointer(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b", "c"], &staged, cx);
    let own = place("chat:c3", cx).unwrap();
    // The look at the chat it came to rest on shows, and goes as that moves on.
    cx.simulate_mouse_move(own.center(), None, Modifiers::default());
    pass(700, cx);
    assert!(has("peek", cx), "it was gone to");
    says_agents(&["c"], &staged);
    cx.run_until_parked();
    pass(3000, cx);
    let under = |cx: &mut VisualTestContext| {
        let chats = places("chat:", cx).into_iter();
        let mut rows = chats.filter(|(name, _)| name.split('/').count() == 1);
        let own = rows.find(|(_, at)| at.contains(&own.center()));
        own.expect("a row is under the pointer").0
    };
    let next = under(cx);
    assert_ne!(next, "chat:c3", "another row came there");
    for _ in 0..4 {
        assert!(!has("peek", cx), "nobody went to {next}");
        pass(500, cx);
    }
    // Who goes to a row is told of its chat again, that one too.
    let beside = place("chat:c7", cx).unwrap().center();
    for at in [beside, own.center()] {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        pass(700, cx);
        assert!(has("peek", cx));
    }
    // It goes with its row, which another device puts away.
    pass(3000, cx);
    let next = under(cx);
    let id = next.strip_prefix("chat:").unwrap().to_owned();
    cx.update(|_, cx| put_away(&id, true, cx));
    cx.run_until_parked();
    for _ in 0..3 {
        pass(400, cx);
        assert!(!has("peek", cx), "{next} is gone");
    }
}

#[gpui_kit::test]
fn a_look_goes_with_the_chat_its_user_puts_away(cx: &mut TestAppContext) {
    let (_, cx) = at_work(4, cx);
    let tells_of = |title: &str, cx: &mut VisualTestContext| {
        let look = place("peek", cx).expect("a look shows");
        let texts = cx.update(|window, _| window.drawn_texts());
        let mut within = texts.iter().filter(|(_, at)| look.contains(&at.center()));
        assert!(within.any(|(text, _)| text == title), "{title}: {texts:?}");
    };
    // The next one is told of in its place, also where the list had moved by itself since the pointer came there.
    point_at("chat:c1", cx);
    let at = place("chat:c1/archive", cx).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    for own in 1..=3 {
        pass(700, cx);
        tells_of(&format!("Chat {own}"), cx);
        if own == 2 {
            away_elsewhere("c4", true, cx);
            tells_of("Chat 2", cx);
        }
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    }
    // After the last nobody is.
    pass(200, cx);
    assert!(!has("peek", cx), "none is there");
}

#[gpui_kit::test]
fn a_look_opens_at_what_is_scrolled_to_a_resting_pointer(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    let at = place("chat:c5", cx).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    pass(3500, cx);
    says_agents(&["a"], &staged);
    cx.run_until_parked();
    pass(1000, cx);
    assert!(!has("peek", cx), "another row came there by itself");
    // Down and up again: what comes from above is told of before what it takes the place of.
    for by in [-3. * ROW, 3. * ROW] {
        cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            ..ScrollEvent::default()
        });
        pass(1200, cx);
        assert!(has("peek", cx), "they scrolled to it by {by}");
    }
}

/// The list scrolled `rows` of its rows up by its reader, whose pointer rests at `at`.
fn scrolls(rows: f32, at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-rows * ROW))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

/// A look opens beside where its row is by then, though that was drawn elsewhere.
#[gpui_kit::test]
fn a_look_opens_beside_its_row(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    let at = place("chat:c5", cx).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.run_until_parked();
    // It scrolls on for longer than the look takes to open, a pixel at a time, under a pointer that is moved a little.
    scrolls(3., at, cx);
    let at = at + point(px(1.), px(0.));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    for _ in 0..120 {
        scrolls(1. / ROW, at, cx);
        pass(20, cx);
        if has("peek", cx) {
            break;
        }
    }
    pass(300, cx);
    let look = place("peek", cx).expect("the look at a chat");
    let texts = cx.update(|window, _| window.drawn_texts());
    let title = texts.iter().filter(|(_, own)| look.contains(&own.center()));
    let title = title.map(|(text, _)| text.clone()).next().unwrap();
    let row = chats(cx).into_iter().find(|(id, _)| {
        let number = title.trim_start_matches("Chat ");
        *id == format!("chat:c{number}")
    });
    let row = place(&row.expect("its row").0, cx).unwrap();
    let off = (look.top() - (row.top() - px(6.))).as_f32();
    assert!(off.abs() <= 1., "{title} is {off} beside its row");
}

/// Of a row that the edge of the list cuts one is told as of any other, beside where that is.
#[gpui_kit::test]
fn a_look_opens_at_a_row_that_shows_in_part(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    let (atop, row) = (view(cx).top(), place("chat:c5", cx).unwrap());
    wheel((row.bottom() - atop).as_f32() - 11., cx);
    let row = place("chat:c5", cx).unwrap();
    let shows = (row.bottom() - atop).as_f32();
    assert!((1. ..ROW / 2.).contains(&shows), "{shows} of it");
    let at = point(row.center().x, atop + px(shows / 2.));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    pass(700, cx);
    let look = place("peek", cx).expect("the look at a chat");
    let texts = cx.update(|window, _| window.drawn_texts());
    let mut within = texts.iter().filter(|(_, own)| look.contains(&own.center()));
    assert!(within.any(|(text, _)| text == "Chat 5"), "{texts:?}");
}

/// It stays beside its row as the list scrolls under a pointer that stays on that, and opens at none that has gone from
/// under it by then.
#[gpui_kit::test]
fn an_open_look_goes_along_with_its_row(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    // The row goes up by as much as it is scrolled, and is under the pointer all the while.
    let at = place("chat:c5", cx).unwrap().center() - point(px(0.), px(8.));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    pass(700, cx);
    let [look, row] = ["peek", "chat:c5"].map(|name| place(name, cx).expect(name).top());
    assert!((look - (row - px(6.))).as_f32().abs() <= 1.);
    // Its name stands in both, where the last frame drew it: looked up in another way all would be drawn anew for that.
    let names = |cx: &mut VisualTestContext| -> Vec<f32> {
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let names = texts.filter(|(text, _)| text == "Chat 5");
        names.map(|(_, at)| at.top().as_f32()).collect()
    };
    let before = names(cx);
    assert_eq!(before.len(), 2, "{before:?}");
    for further in 1..=3 {
        scrolls(4. / ROW, at, cx);
        for _ in 0..2 {
            let by = names(cx).into_iter().zip(&before).map(|(at, was)| at - was);
            let by: Vec<f32> = by.collect();
            assert!(
                by.iter().all(|by| (by + 4. * further as f32).abs() <= 1.),
                "{by:?}"
            );
            pass(1200, cx);
        }
    }
    // Out of sight there is nothing it could stand beside.
    scrolls(12., at, cx);
    assert!(!has("peek", cx));
    pass(1200, cx);
    let texts = cx.update(|window, _| window.drawn_texts());
    let look = place("peek", cx).expect("the look at the one that came there");
    let mut within = texts.iter().filter(|(_, own)| look.contains(&own.center()));
    assert!(!within.any(|(text, _)| text == "Chat 5"));
}

/// None opens at a row that has gone from under the pointer by the time it would, as in a list that goes on for longer
/// than that takes.
#[gpui_kit::test]
fn no_look_opens_at_a_row_that_was_scrolled_away(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let row = place("chat:c5", cx).unwrap();
    cx.simulate_mouse_move(row.center(), None, Modifiers::default());
    cx.run_until_parked();
    let away = Bounds::new(row.origin - point(px(0.), px(3. * ROW)), row.size);
    for (lies, opens) in [(Some(away), false), (None, false), (Some(row), true)] {
        cx.update(|window, cx| {
            let peeks = crate::sidebar::peeks(cx);
            crate::sidebar::peek::hovers(&"c5".into(), move || lies, true, window, cx);
            assert_eq!(peeks.read(cx).tells_of(), None);
        });
        pass(700, cx);
        assert_eq!(has("peek", cx), opens, "{lies:?}");
    }
}

/// What shows with the pointer stays with the row it was on while the list goes on, which draws none anew for that, and
/// is on the one beneath it once the list rests.
#[gpui_kit::test]
fn the_pointer_is_on_another_row_once_the_list_rests(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(60, cx);
    point_at("chat:c5", cx);
    let at = place("chat:c5/archive", cx).unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::default());
    pass(300, cx);
    crate::ui::drawn();
    // A little further with each frame, four rows in all, as a wheel has it that is turned.
    let steps = (4. * ROW / 4.) as usize;
    cx.update(|window, cx| {
        for _ in 0..steps {
            let scrolls = ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.), px(-4.))),
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(scrolls), cx);
            window.draw(cx).clear(cx);
        }
    });
    // Followed on its way, the pointer would have two more drawn for each row it is on for a moment.
    let came = crate::ui::drawn().remove("sidebar/line").unwrap_or(0);
    assert!(came <= 10, "only what came into sight is drawn: {came}");
    // What the row beneath it has for the pointer is there, and does what it says.
    pass(60, cx);
    cx.simulate_click(at, Modifiers::default());
    settle(cx);
    let archived = |id: &str| staged.chat(id).unwrap()["archived"] == true;
    assert!(archived("c9") && !archived("c5"));
}

/// What lies over the end of a row, and shows with the pointer, takes no press before it does: what is there until then
/// is the chat's, whose row the list brought under a pointer that rests.
#[gpui_kit::test]
fn a_button_takes_no_press_before_it_shows(cx: &mut TestAppContext) {
    let mut chats: Vec<Value> = (1..=60)
        .map(|at| {
            let used = format!("{:02}:{:02}", 13 - at / 60, 59 - at % 60);
            chat(&format!("c{at}"), &format!("Chat {at}"), &used, json!({}))
        })
        .collect();
    let cut = json!({ "at": "2026-12-22T14:48:00.000Z", "by": "computer" });
    for chat in &mut chats[7..12] {
        with(
            &mut chat["messages"][1],
            json!({ "status": "cancelled", "durationMs": 5, "cutOff": cut }),
        );
    }
    let (staged, cx) = open(workspace(chats, json!({})), "c1", cx);
    staged.answers("go_on_after_stop", |_| Ok(json!([])));
    let press = |at: Point<Pixels>, cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        pass(60, cx);
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        settle(cx);
    };
    // The frame that brings a row under the pointer shows nothing of that yet, and the button of the mouse goes down
    // with it. What lies there shows by the time it is let go of.
    let press_at_once =
        |rows: f32, at: Point<Pixels>, beside: Option<MouseButton>, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let scrolls = ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-rows * ROW))),
                    ..ScrollEvent::default()
                };
                window.dispatch_event(PlatformInput::Scroll(scrolls), cx);
                window.draw(cx).clear(cx);
                let down = MouseDownEvent {
                    button: MouseButton::Left,
                    position: at,
                    click_count: 1,
                    ..MouseDownEvent::default()
                };
                window.dispatch_event(PlatformInput::MouseDown(down), cx);
            });
            pass(60, cx);
            // Another button is no press of what shows by now.
            if let Some(button) = beside {
                cx.simulate_mouse_down(at, button, Modifiers::default());
            }
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            settle(cx);
        };
    let asked = |staged: &Staged| staged.asked("go_on_after_stop").len();
    let archived = |id: &str| staged.chat(id).unwrap()["archived"] == true;
    point_at("chat:c5", cx);
    let at = place("chat:c5/archive", cx).unwrap().center();
    // The fourth below it is one a stop cut off, whose time shows there.
    press_at_once(4., at, Some(MouseButton::Middle), cx);
    assert_eq!(asked(&staged), 0, "another button pressed nothing");
    press_at_once(-4., at, None, cx);
    assert!(!archived("c5"));
    point_elsewhere(cx);
    point_at("chat:c5", cx);
    press_at_once(4., at, None, cx);
    assert_eq!(asked(&staged), 0, "nobody saw a button there");
    assert_eq!(shown(cx).as_deref(), Some("c9"), "its chat opens");
    // With the pointer on it for a moment it shows, and does what it says.
    pass(200, cx);
    press(at, cx);
    assert_eq!(asked(&staged), 1);
    // Back up again: one that would be put away.
    press_at_once(-4., at, None, cx);
    assert!(!archived("c5"));
    assert_eq!(shown(cx).as_deref(), Some("c5"));
    pass(200, cx);
    press(at, cx);
    assert!(archived("c5"));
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
    // From its toolbar too, with the pointer elsewhere, where what goes by itself would slide.
    cx.update(|_, cx| _ = super::super::archive(&"c5".into(), cx));
    cx.run_until_parked();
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
    cx.run_until_parked();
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
    let ends = |own: &'static str, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                let ends = |raw: &mut Map<String, Value>| {
                    let snoozes = raw["snoozes"].as_array_mut().unwrap();
                    snoozes.retain(|snooze| snooze["conversationId"] != own);
                };
                workspace.change_settings(ends, cx);
            });
        });
        settle(cx);
    };
    stir(cx);
    ends("s2", cx);
    assert_eq!(of_kind("card:", cx), ["s1", "l1", "l2"]);
    assert_eq!(chats(cx), before, "its reader is in the list");
    assert_eq!(beneath_cards(cx), 10. + ROW);
    wait(3., cx);
    assert_eq!(beneath_cards(cx), 10.);
    assert_eq!(top("chat:c1", cx), before["chat:c1"] - ROW);
    // And none where they are not.
    point_elsewhere(cx);
    ends("s1", cx);
    assert_eq!(of_kind("card:", cx), ["l1", "l2"]);
    assert_eq!(beneath_cards(cx), 10.);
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
    // What ends by itself would leave its room now.
    stir(cx);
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
        // The list is used meanwhile.
        stir(cx);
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
    // Which is no more than a pointer that rests there.
    pass(3000, cx);
    assert_eq!(top("chat:c1", cx), before["chat:mine"] + ROW);
    assert_eq!(top("chat:c7", cx), before["chat:mine"] + 6. * ROW);
}

/// The list is scrolled for what goes above it, which its reader did not do: by how far is no number to add, of
/// which a part of a pixel is lost.
#[gpui_kit::test]
fn a_menu_stays_as_many_rows_above_it_go(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    let put = |away: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| (1..=15).for_each(|at| put_away(&format!("c{at}"), away, cx)));
        settle(cx);
    };
    for scale in [1., 1.25, 1.5] {
        cx.simulate_scale_factor_change(scale);
        settle(cx);
        wheel(-9000., cx);
        wheel(600., cx);
        ask_menu("chat:c25", cx);
        let own = top("chat:c25", cx);
        put(true, cx);
        assert!(has("menu/Pin", cx), "at {scale}");
        assert!((top("chat:c25", cx) - own).abs() < 0.01, "at {scale}");
        keys("escape", cx);
        put(false, cx);
    }
}

/// The menu goes at a press beside it, after which nothing else happens in the list.
#[gpui_kit::test]
fn room_closes_after_the_menu_that_kept_it(cx: &mut TestAppContext) {
    let (staged, cx) = at_work(8, cx);
    agents(&["a", "b"], &staged, cx);
    ask_menu("chat:c4", cx);
    let before = chats(cx);
    agents(&[], &staged, cx);
    assert_still(&before, &chats(cx), "a menu of it is open");
    let beside = point(px(800.), px(500.));
    cx.simulate_mouse_move(beside, None, Modifiers::default());
    cx.simulate_mouse_down(beside, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(beside, MouseButton::Left, Modifiers::default());
    pass(700, cx);
    assert!(!has("menu/Pin", cx));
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
pub(super) fn of(id: &str, used: &str, folder: &str) -> Value {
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
    let seen = rows(cx);
    point_at(&format!("chat:{}", seen[8]), cx);
    // Of these the first shows in part at most, and the ones after it are gone from sight's top.
    for gone in &seen[2..5] {
        goes_on(cx);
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
    // As one leaves by itself nothing moves for whoever uses it, and else it ends there still.
    let before = chats(cx);
    point_at("chat:c50", cx);
    away_elsewhere("c52", true, cx);
    assert_still(&before, &chats(cx), "one went to History elsewhere");
    point_elsewhere(cx);
    let after = chats(cx);
    assert_eq!(after["chat:c60"], before["chat:c60"]);
    assert_eq!(after["chat:c51"], before["chat:c52"]);
    away_elsewhere("c54", true, cx);
    let after = chats(cx);
    assert_eq!(after["chat:c60"], before["chat:c60"]);
    assert_eq!(after["chat:c53"], before["chat:c54"]);
}

#[gpui_kit::test]
fn the_end_of_the_list_stays_as_the_window_gets_higher(cx: &mut TestAppContext) {
    let (_, cx) = at_work(60, cx);
    to_the_end(cx);
    point_at("chat:c50", cx);
    for gone in ["c58", "c59", "c60"] {
        goes_on(cx);
        away_elsewhere(gone, true, cx);
    }
    let before = chats(cx);
    let (first, _) = first_of(&before);
    let is_hidden = view(cx).top().as_f32() - before[&first];
    cx.simulate_resize(size(px(1200.), px(1040.)));
    cx.run_until_parked();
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
        goes_on(cx);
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
    let [studio, tools] = [STUDIO, TOOLS].map(|path| heading(path, cx));
    folds(&tools, &studio, cx);
    // Also once the folders changed places, each known by what it is and not by where it stands.
    point_elsewhere(cx);
    placed_elsewhere(&[STUDIO, TOOLS], cx);
    assert_eq!(top(&studio, cx) + 3. * ROW + 9., top(&tools, cx));
    click(&tools, cx);
    folds(&studio, &tools, cx);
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
    // As it ends, nothing comes up under it while the list is used.
    stir(cx);
    backs(false, cx);
    assert!(!has("backs", cx));
    assert_eq!(top("chat:c3", cx), moved);
    // While the pointer is on a row, that stays, and what came shows once the pointer left.
    point_elsewhere(cx);
    assert_eq!(top("chat:c3", cx), own);
    point_at("chat:c3", cx);
    backs(true, cx);
    assert_eq!(top("chat:c3", cx), own);
    point_elsewhere(cx);
    assert!(is_atop(cx));
    assert_eq!(top("chat:c3", cx), moved);
}

/// The chat was used last at `at`.
pub(super) fn used_at(id: &str, at: &str, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| {
        let put = |raw: &mut Map<String, Value>| {
            raw.insert("updatedAt".into(), at.into());
        };
        workspace.change_chat(id, put, cx);
    });
}

/// The chat is the most recently used by now.
fn use_again(id: &str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| used_at(id, "2026-12-22T14:59:30.000Z", cx));
    settle(cx);
}

/// Where the pointer is as a folder goes elsewhere.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Folder,
    Another,
    Nowhere,
}

/// Another device puts the second of three folders of so many chats each above the others, in a list
/// scrolled so far: it goes out of sight, and nothing else moves, but what was beneath it comes up to what was
/// above it where nobody uses the list.
#[track_caller]
fn second_folder_goes(counts: [usize; 3], by: f32, pointer: At, cx: &mut TestAppContext) {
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
    let tools = heading(TOOLS, cx);
    let last = format!("chat:a{}", counts[0] - 1);
    match pointer {
        At::Folder => point_at(&tools, cx),
        At::Another => point_at(&last, cx),
        At::Nowhere => point_elsewhere(cx),
    }
    let (before, was) = (chats(cx), top(&tools, cx));
    assert!(before.contains_key("chat:b1") && before.contains_key("chat:c0"));
    placed_elsewhere(&[TOOLS, STUDIO, paths[2]], cx);
    let after = chats(cx);
    for (name, top) in &before {
        if name.starts_with("chat:a") || (name.starts_with("chat:c") && pointer != At::Nowhere) {
            assert_eq!(after.get(name), Some(top), "{name}");
        }
    }
    if pointer == At::Nowhere {
        let garden = heading(paths[2], cx);
        assert_eq!(top(&garden, cx), was, "the next is in its place");
    }
}

#[gpui_kit::test]
fn a_small_folder_that_goes_to_the_top_takes_no_other_along(cx: &mut TestAppContext) {
    second_folder_goes([20, 3, 30], 400., At::Another, cx);
}

#[gpui_kit::test]
fn a_small_folder_that_goes_from_under_the_pointer_takes_none_along(cx: &mut TestAppContext) {
    second_folder_goes([20, 3, 30], 400., At::Folder, cx);
}

#[gpui_kit::test]
fn a_folder_that_goes_above_a_shorter_one_takes_no_other_along(cx: &mut TestAppContext) {
    second_folder_goes([10, 8, 30], 150., At::Another, cx);
}

#[gpui_kit::test]
fn a_folder_that_goes_while_nobody_is_there_leaves_no_room(cx: &mut TestAppContext) {
    second_folder_goes([20, 3, 30], 400., At::Nowhere, cx);
}

#[gpui_kit::test]
fn an_act_does_not_outlive_its_moment(cx: &mut TestAppContext) {
    let (_, cx) = at_work(8, cx);
    let before = chats(cx);
    // Nothing of it shows in this list.
    cx.update(|_, cx| super::super::end_snooze(&"c4".into(), cx));
    cx.executor().advance_clock(Duration::from_secs(31));
    stir(cx);
    away_elsewhere("c4", true, cx);
    assert_still(&before, &chats(cx), "another device put it away later");
    // Nor once it showed: back from there, the same chat goes by itself right after.
    away_elsewhere("c4", false, cx);
    cx.update(|_, cx| _ = super::super::archive(&"c4".into(), cx));
    settle(cx);
    away_elsewhere("c4", false, cx);
    let before = chats(cx);
    assert!(before.contains_key("chat:c4"));
    stir(cx);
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
    let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| list::drawn(cx));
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
    // Neither does it as the pointer comes and goes, nor as it rests.
    let before = drawn(cx);
    goes(within, cx);
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    let row = drawn(cx) - before;
    cx.executor().advance_clock(Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!(
        drawn(cx) - before,
        row,
        "nothing has it drawn as time passes"
    );
    agents(&["a"], &staged, cx);
    goes_on(cx);
    agents(&[], &staged, cx);
    assert!(goes(beside, cx) > 0, "its room does");
}
