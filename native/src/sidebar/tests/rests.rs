//! Whatever happens, and whatever its reader does meanwhile, a moment after they are done the list is what its
//! lines alone make it: nothing in it is blank, and its beginning shows if they were there. Reported on
//! 2026-12-27: "the left panel still keeping the layout wrong or with big holes for a long time before
//! correcting itself".
use super::{
    places::{goes_on, goes_straight, nudge, of, put_away, says_agents, used_at},
    *,
};
use crate::{
    model::next::Scratch,
    sidebar::{list, state::Scope},
    testing::{click, keys, wheel},
};
use gpui_kit::{App, WindowVisibility, point};
use serde_json::Map;
use std::time::Duration;

const GARDEN: &str = "C:\\Projects\\garden";

/// Numbers that look like chance, and are the same each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }
}

/// A sidebar with something of each kind: chats that are back, pinned ones, drafts, sub-agents and chats that
/// were started for others in three folders, and some of History.
fn of_all_kinds(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let away = |mut chat: Value| {
        with(&mut chat, json!({ "archived": true }));
        chat
    };
    let started = |mut chat: Value, by: &str| {
        with(&mut chat, json!({ "startedBy": { "chatId": by } }));
        chat
    };
    let works = |id: &str, since: &str| running(id, &format!("Chat {id}"), since, json!({}));
    let mut listed = vec![
        away(of("due1", "10:00", STUDIO)),
        away(of("due2", "10:10", TOOLS)),
        away(of("due3", "10:20", STUDIO)),
        limited("reset1", "Reset one"),
        of("pin1", "13:10", STUDIO),
        of("pin2", "13:05", TOOLS),
        works("mine", "14:50"),
        of("boss", "14:40", STUDIO),
        started(works("kid1", "14:41"), "boss"),
        started(works("kid2", "14:42"), "boss"),
        started(works("kid3", "14:43"), "boss"),
        of("lead", "14:30", TOOLS),
        started(works("aid", "14:31"), "lead"),
        started(of("done", "14:32", TOOLS), "lead"),
        away(of("h1", "12:00", STUDIO)),
        away(of("h2", "11:50", TOOLS)),
    ];
    for (at, folder) in [STUDIO, TOOLS, GARDEN, STUDIO, TOOLS, GARDEN]
        .iter()
        .enumerate()
    {
        listed.push(of(&format!("c{at}"), &format!("13:{}", 50 - at), folder));
    }
    let snooze = |id: &str, at: &str| {
        json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
            "at": format!("2026-12-22T{at}:00.000Z") })
    };
    let pin = |id: &str| json!({ "conversationId": id, "at": NOW });
    let more = json!({
        "snoozes": [snooze("due1", "13:03"), snooze("due2", "13:02"), snooze("due3", "13:01")],
        "pins": [pin("pin1"), pin("pin2")],
        "appSessions": [{ "id": "now", "environmentId": "win",
            "startedAt": "2026-12-22T14:00:00.000Z" }],
    });
    let (staged, cx) = open(workspace(listed, more), "c1", cx);
    let draft = |id: &'static str, path: &str, created_at: i64| Scratch {
        id: id.into(),
        title: format!("Draft {id}").into(),
        location: serde_json::from_value(at_folder(path)).ok(),
        created_at,
        filled: true,
        ..Scratch::default()
    };
    cx.update(|_, cx| {
        let drafts = vec![draft("d1", STUDIO, 3), draft("d2", TOOLS, 2)];
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.restore(drafts, cx));
    });
    staged.answers("cancel_run", |_| Ok(Value::Null));
    settle(cx);
    (staged, cx)
}

/// Another device changes what the lists are arranged by.
fn arranged(put: impl FnOnce(&mut Map<String, Value>), cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    workspace.update(cx, |workspace, cx| workspace.change_settings(put, cx));
}

/// Takes the one of `id` out of the list `of`, or puts `own` there.
fn turns(of: &str, id: &str, own: Value, raw: &mut Map<String, Value>) {
    let all = raw.entry(of).or_insert_with(|| json!([]));
    let all = all.as_array_mut().expect("it is a list");
    let before = all.len();
    all.retain(|own| own["conversationId"] != id);
    if all.len() == before {
        all.push(own);
    }
}

/// How many of the things that happen do so by themselves, and how many there are.
const BY_ITSELF: usize = 10;
const ALL: usize = 24;

/// One of the first `of` things that happen, by itself or as its user does it, and what that was.
fn happens(
    chance: &mut Chance,
    of: usize,
    staged: &Staged,
    at: usize,
    cx: &mut VisualTestContext,
) -> String {
    const CHATS: [&str; 14] = [
        "c0", "c1", "c2", "c3", "c4", "c5", "pin1", "lead", "boss", "kid1", "kid2", "aid", "h1",
        "due1",
    ];
    let id = *chance.of(&CHATS);
    let shown = lines(cx);
    let line = chance.of(&shown).clone();
    let is_there = |name: &str, cx: &mut VisualTestContext| {
        let window = cx.update(|window, _| window.viewport_size());
        let at = place(name, cx).map(|at| at.center());
        let list = place("list", cx).unwrap();
        at.is_some_and(|at| at.x < window.width && list.contains(&at))
    };
    match chance.below(of) {
        0..=2 => {
            let names = ["a", "b", "c", "d", "e"].into_iter();
            let names: Vec<&str> = names.filter(|_| chance.below(3) > 0).collect();
            says_agents(&names, staged);
            format!("{names:?} work")
        }
        3 | 4 => {
            let is_away = |cx: &mut VisualTestContext| {
                cx.update(|_, cx| cx.model().workspace.read(cx).row(id).unwrap().archived)
            };
            let away = !is_away(cx);
            cx.update(|_, cx| put_away(id, away, cx));
            format!("another device has {id} in History: {away}")
        }
        5 | 6 => {
            cx.update(|_, cx| used_at(id, &format!("2026-12-22T14:55:{:02}.000Z", at % 60), cx));
            format!("{id} is used again")
        }
        7 => {
            let pin = json!({ "conversationId": id, "at": NOW });
            cx.update(|_, cx| arranged(|raw| turns("pins", id, pin, raw), cx));
            format!("another device pins {id}, or unpins it")
        }
        8 => {
            let id = *chance.of(&["due1", "due2", "due3", "h1", "h2"]);
            let snooze = json!({ "conversationId": id, "lastMessageId": format!("{id}-said"),
                "at": "2026-12-22T13:00:00.000Z" });
            cx.update(|_, cx| arranged(|raw| turns("snoozes", id, snooze, raw), cx));
            format!("another device snoozes {id}, or ends that")
        }
        9 => {
            let mut paths = [STUDIO, TOOLS, GARDEN];
            paths.swap(0, chance.below(3));
            paths.swap(1, 1 + chance.below(2));
            let ranks = paths.iter().zip(1..).map(|(path, at)| {
                json!({ "id": format!("pc/win/win/{path}"), "rank": at.to_string(), "at": NOW })
            });
            let order = json!({ "folders": ranks.collect::<Vec<_>>() });
            let put = |raw: &mut Map<String, Value>| {
                raw.insert("sidebarOrder".into(), order);
            };
            cx.update(|_, cx| arranged(put, cx));
            format!("another device has the folders as {paths:?}")
        }
        10..=12 if is_there(&line, cx) => {
            let to = place(&line, cx).unwrap().center();
            nudge(to, cx);
            format!("the pointer goes to {line}")
        }
        13 | 14 => {
            nudge(point(px(800.), px(500.)), cx);
            "the pointer leaves".into()
        }
        15 => {
            goes_on(cx);
            "the pointer goes on where it is".into()
        }
        16 => {
            let by = *chance.of(&[-600., -40., 0.3, 60., 300.]);
            wheel("list", by, cx);
            format!("the wheel turns by {by}")
        }
        17 | 18 if is_there(&line, cx) => {
            click(&line, cx);
            format!("{line} is pressed")
        }
        19 => {
            let buttons = ["archive", "close", "again", "dismiss"];
            let button = format!("{line}/{}", chance.of(&buttons));
            if !is_there(&button, cx) {
                return format!("there is no {button}");
            }
            point_at(&line, cx);
            click(&button, cx);
            format!("{button} is pressed")
        }
        20 if line.starts_with("chat:") && is_there(&line, cx) => {
            ask_menu(&line, cx);
            let entry = *chance.of(&["Pin", "Unpin", "Snooze", "Sub-chats", "none"]);
            if has(&format!("menu/{entry}"), cx) {
                click(&format!("menu/{entry}"), cx);
            }
            // An entry that cannot be chosen leaves it open, which keeps the list as it is.
            if has("menu/Delete", cx) {
                keys("escape", cx);
            }
            format!("{entry} of the menu of {line}")
        }
        21 => {
            let key = *chance.of(&["tab", "shift-tab", "a"]);
            keys(key, cx);
            format!("the key {key}")
        }
        22 => {
            let place = Place::Chat((*chance.of(&["c1", "kid1", "done", "boss"])).into());
            cx.update(|_, cx| go(place.clone(), cx));
            format!("the window goes to {place:?}")
        }
        23 => match chance.below(4) {
            0 => {
                for scope in [Scope::History, Scope::Active] {
                    cx.update(|_, cx| lists(cx).update(cx, |lists, cx| lists.show(scope, cx)));
                    settle(cx);
                }
                "History shows for a moment".into()
            }
            1 => {
                cx.deactivate_window();
                cx.run_until_parked();
                cx.update(|window, _| window.activate_window());
                "the window is left and comes back".into()
            }
            2 => {
                cx.simulate_visibility_change(WindowVisibility::Hidden);
                says_agents(&["a"], staged);
                cx.executor().advance_clock(Duration::from_secs(9));
                cx.simulate_visibility_change(WindowVisibility::Visible);
                cx.update(|window, _| window.refresh());
                "nobody sees the window for a while".into()
            }
            _ => {
                let lines = 1 + chance.below(2);
                cx.update(|_, cx| look::set("row.lines", lines, cx));
                format!("rows have {lines} lines")
            }
        },
        _ => "nothing".into(),
    }
}

/// Has so many things happen, one right after another or apart, and looks at the list each time its reader did
/// nothing for a while.
fn goes_by_chance(seed: u64, times: usize, cx: &mut TestAppContext) {
    let (staged, cx) = of_all_kinds(cx);
    let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    // One that shows whole, and ones that scroll in views of many heights, on displays of three kinds.
    let high = match seed.is_multiple_of(2) {
        true => 1300.,
        false => 600. + (seed * 37 % 101) as f32,
    };
    cx.simulate_scale_factor_change([1., 1.25, 1.5][seed as usize % 3]);
    cx.simulate_resize(size(px(1200.), px(high)));
    settle(cx);
    let (mut done, mut may_scroll, mut looks) = (Vec::new(), false, 0);
    for at in 0..times {
        let what = happens(&mut chance, ALL, &staged, at, cx);
        cx.run_until_parked();
        // The keyboard, which a menu gives back to its row, has what it comes to scroll into view, and so
        // has a press where assistive technology listens.
        let scrolls = ["the wheel", "the key", "the menu", "is pressed"];
        may_scroll |= scrolls.iter().any(|own| what.contains(own));
        let keeps = cx.update(|_, cx| list::stands(cx).keeps);
        done.push(format!("{what}: {keeps}"));
        let waits = *chance.of(&[0, 0, 100, 700, 3700]);
        for _ in 0..waits / 100 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        if waits < 3700 {
            continue;
        }
        looks += 1;
        // By then it is at rest, but for the time replies take: nothing had it drawn as it was asked for.
        let drawn = |cx: &mut VisualTestContext| cx.update(|_, cx| list::drawn(cx));
        // What went along as it was drawn is drawn again where it came to rest, a part of it with each frame: that is
        // soon over at the pace of a display.
        for _ in 0..120 {
            cx.executor().advance_clock(Duration::from_millis(4));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        let before = drawn(cx);
        for _ in 0..10 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        let draws = drawn(cx) - before;
        let list::Stands {
            lines,
            past,
            more,
            keeps,
            ..
        } = cx.update(|_, cx| list::stands(cx));
        let told = || {
            let last = &done[done.len().saturating_sub(8)..];
            format!(
                "seed {seed}, after {at}: {last:#?}\n{lines:?}\n{past} past, {more} more, {keeps}"
            )
        };
        assert!(draws < 4, "it is drawn {draws} times a second: {}", told());
        let first = lines[0].1;
        let uneven = lines.iter().find(|(_, by)| (by - first).abs() > 0.01);
        assert!(uneven.is_none(), "room is left at {uneven:?}: {}", told());
        assert!((0. ..1.).contains(&first), "it begins too low: {}", told());
        assert!(
            may_scroll || past == 0.,
            "its beginning is out of sight: {}",
            told()
        );
        // At its end the row under the pointer may stay over blank room.
        let pointer = cx.update(|window, _| window.mouse_position());
        let view = place("list", cx).unwrap();
        let most = match view.contains(&pointer) {
            true => view.size.height.as_f32() / 2. + 1.,
            false => 1.,
        };
        assert!(more < most, "it ends too late: {}", told());
        may_scroll &= past > 0.;
        // Laid out anew it holds the same lines in the same places: it missed nothing that happened.
        cx.update(|_, cx| lists(cx).update(cx, |lists, cx| lists.changed(cx)));
        cx.run_until_parked();
        let anew = cx.update(|_, cx| list::stands(cx));
        assert_eq!(
            (anew.lines, anew.past),
            (lines, past),
            "seed {seed}, after {at}"
        );
        // Whatever happens by itself next, no line goes to its place by another way.
        let next = |cx: &mut VisualTestContext| happens(&mut chance, BY_ITSELF, &staged, at, cx);
        done.push(goes_straight(&format!("seed {seed}, after {at}"), next, cx));
    }
    assert!(looks * 12 > times, "{looks} of {times}");
}

#[gpui_kit::test]
fn a_list_that_shows_whole_is_soon_what_its_lines_make_it(cx: &mut TestAppContext) {
    goes_by_chance(2, 80, cx);
}

#[gpui_kit::test]
fn a_list_that_scrolls_is_soon_what_its_lines_make_it(cx: &mut TestAppContext) {
    goes_by_chance(3, 80, cx);
}

#[gpui_kit::test]
fn a_list_between_pixels_is_soon_what_its_lines_make_it(cx: &mut TestAppContext) {
    goes_by_chance(1, 80, cx);
}

/// `SEED=7 TIMES=2000 cargo test --lib as_long_as_told -- --ignored`
#[gpui_kit::test]
#[ignore = "it goes on as long as it is told to"]
fn the_list_is_soon_what_its_lines_make_it_as_long_as_told(cx: &mut TestAppContext) {
    let number = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let (seed, times) = (number("SEED"), number("TIMES"));
    goes_by_chance(seed.unwrap_or(7), times.unwrap_or(600) as usize, cx);
}
