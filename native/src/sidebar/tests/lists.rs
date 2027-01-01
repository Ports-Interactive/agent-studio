//! What the lists show: their order, History's sessions and what is folded away.
use super::*;
use crate::{
    model::Start,
    sidebar::{LightState, list, state::Scope},
    testing::{click, focused, keys},
};
use gpui_kit::App;
use std::time::Duration;

#[gpui_kit::test]
fn chats_are_listed_by_folder_the_newest_first(cx: &mut TestAppContext) {
    let away = json!({ "archived": true });
    let elsewhere = json!({ "location": at_folder(TOOLS) });
    let alone = json!({ "location": at_folder("") });
    let chats = vec![
        chat("newest", "Newest", "14:00", json!({})),
        chat("tools", "Tools", "13:30", elsewhere),
        chat("alone", "Alone", "13:00", alone),
        chat("older", "Older", "12:00", json!({})),
        chat("away", "Away", "11:00", away),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "newest", cx);
    let folders = of_kind("folder:active/pc/", cx);
    assert_eq!(folders.len(), 3, "{folders:?}");
    assert_eq!(rows(cx), ["newest", "older", "tools", "alone"]);
    // The open chat's row says so.
    assert_eq!(read("chat:newest", cx).unwrap()["selected"], true);
    assert_eq!(label("chat:older", cx), "Older");
    click("chat:older", cx);
    assert_eq!(shown(cx).as_deref(), Some("older"));
    click("list/history", cx);
    assert_eq!(rows(cx), ["away"]);
    assert_eq!(read("list/history", cx).unwrap()["selected"], true);
    // The arrows go along the lists, around their ends, and Tab from the one that shows into it.
    keys("left", cx);
    assert_eq!(focused(cx).as_deref(), Some("list/chats"));
    assert_eq!(rows(cx).len(), 4);
    keys("end", cx);
    assert_eq!(focused(cx).as_deref(), Some("list/flows"));
    keys("right", cx);
    assert_eq!(focused(cx).as_deref(), Some("list/chats"));
    tab_to("chat:newest", cx);
}

#[gpui_kit::test]
fn a_list_that_names_no_folder_goes_by_the_chat_used_last(cx: &mut TestAppContext) {
    let elsewhere = json!({ "location": at_folder(TOOLS) });
    let chats = vec![
        chat("one", "One", "14:00", json!({})),
        chat("two", "Two", "13:00", elsewhere),
        chat("three", "Three", "12:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "one", cx);
    let stepped = |cx: &mut VisualTestContext| {
        let all = cx.update(|_, cx| super::super::active_chats(cx));
        all.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(rows(cx), ["one", "three", "two"]);
    assert_eq!(stepped(cx), ["one", "three", "two"]);
    for group in ["none", "state"] {
        cx.update(|_, cx| look::set("side.group", group, cx));
        settle(cx);
        assert_eq!(rows(cx), ["one", "two", "three"], "{group}");
        assert_eq!(stepped(cx), ["one", "two", "three"], "{group}");
    }
}

#[gpui_kit::test]
fn a_new_chat_the_window_begins_by_itself_leaves_the_list(cx: &mut TestAppContext) {
    let (_, cx) = open(of_three(), "", cx);
    let begin = |quiet: bool, cx: &mut VisualTestContext| {
        let start = Start {
            quiet,
            ..Start::default()
        };
        cx.update(|_, cx| {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| next.start(start, cx));
        });
        settle(cx);
        kept(cx, |lists| lists.scope())
    };
    click("list/history", cx);
    assert_eq!(begin(true, cx), Scope::History);
    assert_eq!(begin(false, cx), Scope::Active);
}

#[gpui_kit::test]
fn a_chat_that_comes_from_elsewhere_shows_in_its_list(cx: &mut TestAppContext) {
    let away = |path: &str| json!({ "archived": true, "location": at_folder(path) });
    let chats = vec![
        chat("open", "Open chat", "14:00", json!({})),
        chat("fork", "Its fork", "12:00", away(TOOLS)),
        chat("other", "Another", "11:00", away(STUDIO)),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "open", cx);
    click("list/history", cx);
    let mut folders = of_kind("folder:", cx).into_iter();
    let folder = folders.find(|id| id.ends_with(TOOLS)).unwrap();
    click(&format!("folder:{folder}"), cx);
    assert_eq!(rows(cx), ["other"]);
    click("list/chats", cx);
    // Its list shows, the folder it is in unfolds, and the open chat stays.
    cx.update(|_, cx| super::super::show(&"fork".into(), cx));
    settle(cx);
    let mut all = rows(cx);
    all.sort();
    assert_eq!(all, ["fork", "other"]);
    assert_eq!(shown(cx).as_deref(), Some("open"));
}

#[gpui_kit::test]
fn groups_fold_away_and_begin_chats_where_they_are(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let folder = of_kind("folder:", cx).remove(0);
    let folder = format!("folder:{folder}");
    assert!(folder.starts_with("folder:active/pc/") && folder.ends_with(STUDIO));
    click(&folder, cx);
    assert_eq!(rows(cx), [""; 0]);
    assert_eq!(read(&folder, cx).unwrap()["expanded"], false);
    keys("enter", cx);
    assert_eq!(rows(cx).len(), 3, "Enter on a heading unfolds it");
    click(&folder, cx);
    assert_eq!(lines(cx), std::slice::from_ref(&folder));
    // A chat begun there shows where it is listed.
    click(&format!("{folder}/new"), cx);
    assert_eq!(shown(cx), None);
    assert_eq!(rows(cx).len(), 3);
    let location = cx.update(|_, cx| cx.model().next.read(cx).location(cx));
    assert_eq!(location.unwrap().path, STUDIO);
}

#[gpui_kit::test]
fn a_folder_of_history_begins_a_chat_and_moves(cx: &mut TestAppContext) {
    let away = |path: &str| json!({ "archived": true, "location": at_folder(path) });
    let elsewhere = json!({ "archived": true,
        "location": { "computerId": "lap", "environmentId": "mac", "path": "/home/me/tide" } });
    let chats = vec![
        chat("three", "Three", "14:00", elsewhere),
        chat("two", "Two", "13:00", away(TOOLS)),
        chat("one", "One", "12:00", away(STUDIO)),
    ];
    let mut workspace = workspace(chats, json!({}));
    let fleet = &mut workspace["fleet"];
    let laptop = json!({ "id": "lap", "name": "Laptop" });
    fleet["computers"].as_array_mut().unwrap().push(laptop);
    let mac = json!({ "id": "mac", "computerId": "lap", "name": "macOS", "platform": "macos" });
    fleet["environments"].as_array_mut().unwrap().push(mac);
    let (_, cx) = open(workspace, "", cx);
    click("list/history", cx);
    let folders = |cx: &mut VisualTestContext| {
        let all = lines(cx).into_iter();
        all.filter(|key| key.starts_with("folder:"))
            .collect::<Vec<_>>()
    };
    let all = folders(cx);
    assert_eq!(all.len(), 3);
    // Where it is, in full as the pointer rests on it, and whether that computer answers.
    let told = label(&all[2], cx);
    assert!(
        told.contains("tide") && told.contains("Laptop, offline"),
        "{told}"
    );
    tab_to(&all[0], cx);
    keys("alt-down", cx);
    settle(cx);
    let moved = folders(cx);
    assert_eq!([&moved[0], &moved[1]], [&all[1], &all[0]]);
    // The same order as folders alone, which begin a chat too.
    cx.update(|_, cx| crate::look::set("side.past", "folders", cx));
    settle(cx);
    let alone = folders(cx);
    assert!(
        alone[0].ends_with("tools") && alone[1].ends_with("studio"),
        "{alone:?}"
    );
    point_at(&alone[0], cx);
    click(&format!("{}/new", alone[0]), cx);
    let begun = cx.update(|_, cx| {
        let next = cx.model().next.read(cx);
        next.scratch().and_then(|own| own.location.clone())
    });
    assert_eq!(begun.unwrap().path, TOOLS);
}

#[gpui_kit::test]
fn history_goes_by_the_session_a_chat_was_last_used_in(cx: &mut TestAppContext) {
    let away = || json!({ "archived": true });
    let chats = vec![
        chat("review", "Morning review", "09:20", away()),
        chat("plan", "Morning plan", "09:10", away()),
        chat("late", "Afternoon chat", "14:10", away()),
        chat("old", "Older chat", "2026-12-19T10:00", away()),
    ];
    let session = |id: &str, at: &str| json!({ "id": id, "environmentId": "win", "startedAt": at });
    let more = json!({ "appSessions": [
        session("morning", "2026-12-22T09:00:00.000Z"),
        session("afternoon", "2026-12-22T14:00:00.000Z"),
    ] });
    let (_, cx) = open(workspace(chats, more), "", cx);
    click("list/history", cx);
    let sections = |cx: &mut VisualTestContext| {
        let ids = of_kind("section:history/", cx).into_iter();
        ids.map(|id| format!("section:history/{id}"))
            .collect::<Vec<_>>()
    };
    let all = sections(cx);
    assert_eq!(all.len(), 3, "{all:?}");
    let first = label(&all[0], cx);
    assert!(
        first.starts_with("Today, ") && first.ends_with(" 1"),
        "{first}"
    );
    assert_eq!(label(&all[2], cx), "Saturday 1");
    // Those before the last two are folded away until their reader opens them.
    assert_eq!(rows(cx), ["late", "review", "plan"]);
    click(&all[2], cx);
    assert_eq!(rows(cx), ["late", "review", "plan", "old"]);
    click(&all[2], cx);
    // One that is opened from elsewhere shows there.
    cx.update(|_, cx| go(Place::Chat("old".into()), cx));
    settle(cx);
    assert_eq!(rows(cx), ["late", "review", "plan", "old"]);
    click(&all[2], cx);
    click(&all[0], cx);
    assert_eq!(rows(cx), ["review", "plan"]);
    click(&all[0], cx);
    // By folder alone, each has its chats of every session.
    cx.update(|_, cx| look::set("side.past", "folder", cx));
    settle(cx);
    assert_eq!(rows(cx), ["late", "review", "plan", "old"]);
    assert!(sections(cx).is_empty());
}

/// The rows drawn after `change` in the frame that comes by itself: `settle` and what names a
/// place have the whole window drawn, whatever changed.
fn drawn_after(change: impl FnOnce(&mut App), cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| cx.global_mut::<Measures>().0.clear());
    cx.update(|_, cx| change(cx));
    cx.run_until_parked();
    let drawn = cx.update(|_, cx| cx.global::<Measures>().0.clone());
    let rows = drawn.keys().filter(|name| name.starts_with("chat:"));
    rows.filter(|name| !name.contains('/'))
        .map(ToString::to_string)
        .collect()
}

#[gpui_kit::test]
fn the_lists_are_drawn_again_as_what_they_tell_of_changes(cx: &mut TestAppContext) {
    let (_, cx) = open_unread(of_three(), "first", cx);
    let all = ["chat:first", "chat:second", "chat:third"];
    let nothing = drawn_after(|_| {}, cx);
    assert_eq!(nothing, [""; 0], "they stay as they were drawn");
    let away = |cx: &mut App| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            let archive = |raw: &mut serde_json::Map<String, Value>| {
                raw.insert("archived".into(), true.into());
            };
            workspace.change_chat("third", archive, cx);
        });
    };
    assert_eq!(
        drawn_after(away, cx),
        [""; 0],
        "the others show what they did"
    );
    let opens = |cx: &mut App| go(Place::Chat("second".into()), cx);
    assert_eq!(drawn_after(opens, cx), all[..2]);
    let builds = |cx: &mut App| {
        let work = json!({ "conversationId": "first", "weight": "build", "label": "Build it",
            "since": 1 });
        let told = json!({ "works": [work] });
        cx.model().client.clone().tell("studio-pc", &told, cx);
    };
    assert_eq!(drawn_after(builds, cx), all[..1]);
    let watches = |cx: &mut App| {
        let run = json!({ "id": "m", "runId": "first-run", "kind": "monitor", "label": "Watch it",
            "elapsedMs": 1 });
        let told = json!({ "kind": "snapshot", "conversationId": "first", "runs": [run],
            "monitored": true });
        let event = agent_studio_core::background_work::EVENT;
        cx.model().client.clone().tell(event, &told, cx);
    };
    assert_eq!(drawn_after(watches, cx), all[..1]);
    assert_eq!(drawn_after(super::super::look_again, cx), [""; 0]);
    let history = |cx: &mut App| {
        lists(cx).update(cx, |lists, cx| {
            lists.show(crate::sidebar::state::Scope::History, cx);
        });
    };
    assert_eq!(drawn_after(history, cx), all[2..]);
}

#[gpui_kit::test]
fn the_rows_are_read_whatever_else_is_drawn(cx: &mut TestAppContext) {
    let (_, cx) = three(cx);
    let beside = |cx: &mut App| {
        let resources = cx.model().resources.clone();
        resources.update(cx, |_, cx| cx.notify());
    };
    drawn_after(beside, cx);
    let told = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .unwrap();
    assert!(told.contains("Second chat"), "{told}");
}

/// The row of a chat under another has its print whatever those of the others have, and one mark on that.
#[gpui_kit::test]
fn a_chat_under_another_asks_once(cx: &mut TestAppContext) {
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [] }] });
    let mut below = running("below", "Below", "14:41", question);
    with(&mut below, json!({ "startedBy": { "chatId": "above" } }));
    let above = running("above", "Above", "14:40", json!({}));
    let chats = vec![above, below, chat("open", "Open", "12:00", json!({}))];
    let (_, cx) = open(workspace(chats, json!({})), "open", cx);
    for (print, mark) in [
        (true, json!(["tag", "badge"])),
        (false, json!(["tag", "badge"])),
        (false, json!(["badge"])),
    ] {
        cx.update(|_, cx| {
            look::set("row.print", print, cx);
            look::set("row.way.mark", mark.clone(), cx);
        });
        settle(cx);
        let says = shines("started:below", cx).1;
        // In its tag as well, since nobody noted when it asked.
        let marks = 1 + usize::from(mark.as_array().unwrap().len() == 2);
        assert_eq!(
            says.iter().filter(|text| *text == "?").count(),
            marks,
            "{print} {says:?}"
        );
    }
}

#[gpui_kit::test]
fn a_row_says_what_its_chat_does(cx: &mut TestAppContext) {
    let plan = json!({ "plan": { "revision": 1, "steps": [
        { "id": "a", "title": "Read", "status": "complete" },
        { "id": "b", "title": "Write", "status": "running" },
        { "id": "c", "title": "Test", "status": "pending" },
    ] } });
    let ended = json!({ "status": "complete", "plan": plan["plan"] });
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [] }] });
    let chats = vec![
        running("plan", "Rework the importer", "14:47", plan),
        running("asks", "Choose a cache", "14:40", question),
        // Its reply ended, and its agent goes on with the plan once its build is through.
        running("waits", "Build the importer", "14:20", ended),
        chat("turn", "Land the fix", "14:00", json!({})),
        chat("quiet", "Quiet", "13:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "quiet", cx);
    let turn = json!({ "id": "t", "name": "landing", "landing": true, "conversationId": "turn",
        "purpose": "Land the fix", "askedAt": 1, "grantedAt": 2 });
    let slot = json!({ "conversationId": "waits", "label": "Build", "since": 0, "why": "slots" });
    tell("studio-pc", json!({ "turns": [turn], "slots": [slot] }), cx);
    let waits = label("chat:waits", cx);
    let told = "Build the importer, plan step 2 of 3, waiting for a build slot";
    assert!(waits.starts_with(told), "{waits}");
    assert_eq!(
        label("chat:plan", cx),
        "Rework the importer, plan step 2 of 3, working"
    );
    assert_eq!(label("chat:asks", cx), "Choose a cache, waits for you");
    assert_eq!(
        label("chat:turn", cx),
        "Land the fix, holding the landing turn"
    );
    assert_eq!(label("chat:quiet", cx), "Quiet");
    let quiet = read("chat:quiet", cx).unwrap();
    assert_eq!(quiet["description"], "Opus · Personal, finished 1h ago");
}

/// All of a row goes by what its chat does: a light passes over the name of one that works, and one whose turn is
/// its reader's has a tag, a mark on its icon and a light in the color of what it is about, until they saw that.
#[gpui_kit::test]
fn a_row_stands_as_its_chat_does(cx: &mut TestAppContext) {
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [] }] });
    let chats = vec![
        running("ends", "Ends", "14:47", json!({})),
        running("fails", "Fails", "14:45", json!({})),
        running("asks", "Asks", "14:40", question),
        running("works", "Works", "14:30", json!({})),
        chat("quiet", "Quiet", "13:00", json!({})),
        chat("open", "Open", "12:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    // The light beside a row by its color, whole or paler, and what its row says.
    let is = |name: &str, light: Option<(Hue, bool)>, says: &[&str], cx: &mut VisualTestContext| {
        let (own, texts) = shines(name, cx);
        let color = own.map(|own| css(Hsla { a: 1., ..own }));
        let due = light.map(|(color, pale)| match pale {
            true => dimmed(color, cx),
            false => hue(color),
        });
        assert_eq!(color, due, "beside {name}");
        if let Some((own, (_, pale))) = own.zip(light) {
            // As much of it as is chosen, 43 hundredths, and 38 of those once it was read.
            let due = if pale { 0.432 * 0.38 } else { 0.432 };
            assert!((own.a - due).abs() < 0.01, "{name} shows {}", own.a);
        }
        assert_eq!(texts, says, "{name}");
    };
    is("chat:works", None, &["Works", "30m 00s"], cx);
    is("chat:ends", None, &["Ends", "13m 00s"], cx);
    is(
        "chat:asks",
        Some((Hue::Amber, false)),
        &["Asks", "?", "?"],
        cx,
    );
    // It asked before this window was there, and nobody noted when: only one whose question it saw come says that.
    let shown = read("chat:asks", cx).unwrap();
    assert_eq!(shown["description"], "Opus \u{b7} Personal");
    // One light over the names of the three that work, and all of them together.
    let passes = cx.update(|window, cx| window.letter_lights(cx));
    let places: Vec<i32> = (passes.iter())
        .map(|(colors, _)| colors[2].1.as_f32().round() as i32)
        .collect();
    assert_eq!(places, [places[0]; 3]);
    // The mark of each would be drawn apart from all else, at every frame, were it to fade by itself.
    let apart =
        |window: &mut gpui_kit::Window, _: &mut App| window.rendered_scene().group_opacities.len();
    assert_eq!(cx.update(apart), 0);
    staged.ends("ends-run", "complete");
    staged.ends("fails-run", "error");
    // What comes to a row grows in there for longer than one of these.
    settle(cx);
    settle(cx);
    is(
        "chat:ends",
        Some((Hue::Green, false)),
        &["Ends", "13m ago"],
        cx,
    );
    is(
        "chat:fails",
        Some((Hue::Red, false)),
        &["Fails", "15m ago", "!"],
        cx,
    );
    is("chat:works", None, &["Works", "30m 00s"], cx);
    // It was seen, so that it is paler, and so is every other whose turn is its reader's.
    click("chat:ends", cx);
    // Under the pointer its tag gives its place to what one can do with it.
    is("chat:ends", Some((Hue::Green, true)), &["Ends"], cx);
    point_at("now", cx);
    settle(cx);
    is(
        "chat:ends",
        Some((Hue::Green, true)),
        &["Ends", "13m ago"],
        cx,
    );
    let (light, _) = shines("chat:open", cx);
    assert!(light.is_some_and(|light| light.a < 0.4));
    assert_eq!(cx.update(apart), 0);
    // In History its row looks as it always did, seen or not.
    point_at("chat:fails", cx);
    click("chat:fails/archive", cx);
    click("list/history", cx);
    point_at("now", cx);
    is("chat:fails", None, &["Fails", "!"], cx);
    assert_eq!(label("chat:fails", cx), "Fails, failed");
    click("list/chats", cx);
    // Whoever wants none of it has none.
    cx.update(|_, cx| {
        for ways in ["mark", "read", "light"] {
            look::set(&format!("row.way.{ways}"), json!([]), cx);
        }
    });
    settle(cx);
    is("chat:asks", None, &["Asks", "?"], cx);
    is("chat:ends", None, &["Ends"], cx);
}

/// The light over names in full color has another color than those, and comes to each as much later as that stands
/// further down the list, whatever stands between them.
#[gpui_kit::test]
fn the_light_over_names_in_full_color_goes_down_the_list_at_a_slant(cx: &mut TestAppContext) {
    let chats = vec![
        running("first", "First", "14:47", json!({})),
        running("second", "Second", "14:45", json!({})),
        chat("quiet", "Quiet", "14:40", json!({})),
        running("last", "Last", "14:30", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "quiet", cx);
    assert_eq!(rows(cx), ["first", "second", "quiet", "last"]);
    let mint = look::arranged::LOOKS.iter().find(|look| look.id == "mint");
    cx.update(|_, cx| look::wear(&(mint.unwrap().own)(), cx));
    settle(cx);
    // By then they have their new colors.
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(cx);
    let lights = cx.update(|window, cx| window.letter_lights(cx));
    assert_eq!(lights.len(), 3);
    for (colors, _) in &lights {
        let own: Vec<String> = colors.iter().map(|(color, _)| css(*color)).collect();
        let due = [Hue::Mint, Hue::Aqua, Hue::Aqua, Hue::Mint].map(hue);
        assert_eq!(own, due);
    }
    // 590 pixels in 2.94 of the 4.2 seconds a round takes, and 0.14 seconds from line to line. More than half the time
    // all three are on their way.
    let line = 590. / 2.94 * 0.14;
    let (mut seen, mut slanted) = (Vec::new(), 0);
    for _ in 0..8 {
        settle(cx);
        let lights = cx.update(|window, cx| window.letter_lights(cx));
        let at: Vec<f32> = lights.iter().map(|own| own.0[1].1.as_f32()).collect();
        let behind = [at[0] - at[1], at[0] - at[2]];
        let due = [line, 3. * line];
        let is = |(own, due): (&f32, &f32)| (own - due).abs() < 0.5;
        slanted += usize::from(behind.iter().zip(&due).all(is));
        seen.push(at);
    }
    assert!(slanted >= 3, "{seen:?}");
}

/// Only what works shows by its light where in the list it stands: no other line is drawn again for standing elsewhere.
#[gpui_kit::test]
fn what_rests_stays_as_it_was_drawn_where_the_light_goes_by_places(cx: &mut TestAppContext) {
    let chats = vec![
        chat("gone", "Gone", "14:50", json!({})),
        chat("above", "Above", "14:49", json!({})),
        chat("later", "Later", "14:48", json!({})),
        running("first", "First", "14:47", json!({})),
        chat("quiet", "Quiet", "14:40", json!({})),
        running("last", "Last", "14:30", json!({})),
        chat("open", "Open", "14:20", json!({})),
    ];
    let (_, cx) = open_unread(workspace(chats, json!({})), "open", cx);
    let away = |id: &'static str| {
        move |cx: &mut App| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| {
                let archive = |raw: &mut serde_json::Map<String, Value>| {
                    raw.insert("archived".into(), true.into());
                };
                workspace.change_chat(id, archive, cx);
            });
        }
    };
    assert_eq!(drawn_after(away("gone"), cx), [""; 0]);
    let mint = look::arranged::LOOKS.iter().find(|look| look.id == "mint");
    cx.update(|_, cx| look::wear(&(mint.unwrap().own)(), cx));
    settle(cx);
    assert_eq!(drawn_after(|_| {}, cx), [""; 0]);
    assert_eq!(drawn_after(away("above"), cx), ["chat:first", "chat:last"]);
    // Where nothing moves the light stands still, and so does what it goes over.
    cx.update(|_, cx| look::set("motion", "off", cx));
    settle(cx);
    assert_eq!(drawn_after(away("later"), cx), [""; 0]);
}

/// Where the look has it so, a chat that ended, asks or failed says under its name what that is about, and its row
/// alone is higher for it.
#[gpui_kit::test]
fn a_row_says_what_its_chat_came_to(cx: &mut TestAppContext) {
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [{ "id": "a", "question": "How **large** may it get?" }] }] });
    let answer =
        json!([{ "type": "markdown", "text": "It reads `twice` a day now.\n\nNothing else." }]);
    let mut told = chat("told", "Told", "13:00", json!({}));
    told["messages"][1]["blocks"] = answer;
    let chats = vec![
        running("asks", "Asks", "14:40", question),
        running("works", "Works", "14:30", json!({})),
        told,
        chat("open", "Open", "12:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "open", cx);
    let high =
        |name: &str, cx: &mut VisualTestContext| place(name, cx).unwrap().size.height.as_f32();
    assert_eq!(high("chat:asks", cx), 31.);
    cx.update(|_, cx| look::set("row.way.mark", json!(["tag", "says"]), cx));
    settle(cx);
    let says = shines("chat:asks", cx).1;
    assert_eq!(says, ["Asks", "How large may it get?", "?"]);
    assert_eq!(
        shines("chat:told", cx).1[..2],
        ["Told", "It reads twice a day…"]
    );
    assert_eq!([high("chat:asks", cx), high("chat:told", cx)], [46.; 2]);
    assert_eq!(high("chat:works", cx), 31.);
    // What was read says nothing more where it has no marks of its own.
    cx.update(|_, cx| look::set("row.way.read", json!([]), cx));
    settle(cx);
    assert_eq!([high("chat:asks", cx), high("chat:told", cx)], [46., 31.]);
}

/// What a stop cut off, and what waits for a PowerShell that does not start, goes on once its reader sees to that: it
/// has the color of a question, a sign of its own, and since when it stands so.
#[gpui_kit::test]
fn what_a_stop_cut_off_is_marked_as_one_that_asks(cx: &mut TestAppContext) {
    let cut_off = |id: &str, title: &str, more: Value| {
        let mut own = chat(id, title, "14:20", json!({}));
        let last = &mut own["messages"][1];
        let cut = json!({ "at": "2026-12-22T14:48:00.000Z", "by": "computer" });
        with(
            last,
            json!({ "status": "cancelled", "durationMs": 5, "cutOff": cut }),
        );
        with(last, more);
        own
    };
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [{ "id": "a", "question": "How large?" }] }] });
    // A plan is no question of it any more.
    let asked = [
        ("14:44", "pending"),
        ("14:41", "pending"),
        ("14:39", "answered"),
    ];
    let mut several: Vec<Value> = (asked.iter())
        .map(|(at, status)| {
            json!({ "id": at, "revision": 1, "status": status, "questions": [],
                "askedAt": format!("2026-12-22T{at}:00.000Z") })
        })
        .collect();
    several.push(
        json!({ "id": "plan", "revision": 1, "status": "pending", "questions": [],
        "askedAt": "2026-12-22T14:40:00.000Z",
        "planApproval": { "action": "exit", "text": "A plan" } }),
    );
    // Nor is a form, whose server is gone.
    let form = json!({ "id": "form", "runId": "several-run", "revision": 1, "status": "pending",
        "mode": "form", "serverName": "tides", "askedAt": "2026-12-22T14:27:00.000Z" });
    let chats = vec![
        cut_off("cut", "Cut", json!({})),
        cut_off("asked", "Asked", question),
        cut_off(
            "several",
            "Several",
            json!({ "questions": several, "elicitations": [form] }),
        ),
        running("hangs", "Hangs", "14:30", json!({})),
        chat("open", "Open", "12:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "open", cx);
    let since = format::parse("2026-12-22T14:51:00.000Z").unwrap();
    let powershell = json!({ "hangs": true, "since": since, "chats": { "hangs": since } });
    tell("studio-computer", json!({ "powershell": powershell }), cx);
    // What comes to a row grows in there for longer than one of these.
    settle(cx);
    settle(cx);
    let is = |name: &str, says: &[&str], told: &str, cx: &mut VisualTestContext| {
        let (light, texts) = shines(name, cx);
        let color = light.map(|own| css(Hsla { a: 1., ..own }));
        assert_eq!(color, Some(hue(Hue::Amber)), "beside {name}");
        assert_eq!(texts, says, "{name}");
        let shown = read(name, cx).unwrap()["description"].clone();
        assert_eq!(shown, format!("Opus \u{b7} Personal{told}"), "{name}");
    };
    is("chat:cut", &["Cut", "12m ago"], ", cut off 12m ago", cx);
    is("chat:hangs", &["Hangs", "9m ago", "!"], ", hung 9m ago", cx);
    // Nobody noted when it had asked that.
    is("chat:asked", &["Asked", "?", "?"], "", cx);
    // Since the first of those that wait.
    let since = ", asked 19m ago";
    is("chat:several", &["Several", "19m ago", "?"], since, cx);
    assert_eq!(label("chat:cut", cx), "Cut, cut off");
    // Where the look has it so, each says under its name what that is about.
    cx.update(|_, cx| look::set("row.way.mark", json!(["says"]), cx));
    settle(cx);
    let mut says = |name: &str| shines(name, cx).1[1].clone();
    let cut = says("chat:cut");
    assert!(cut.starts_with("Cut off as the computer"), "{cut}");
    assert_eq!(says("chat:hangs"), "PowerShell does not start");
    assert_eq!(says("chat:asked"), "How large?");
}

/// Since when a chat asks is what its computer noted, whenever this window came to see that, and nothing of the question
/// before it.
#[gpui_kit::test]
fn since_when_a_chat_asks_is_told_by_its_computer(cx: &mut TestAppContext) {
    let asked = |id: &str, status: &str, at: Option<&str>| {
        let mut asked = json!({ "id": id, "revision": 1, "status": status, "questions": [] });
        if let Some(at) = at {
            asked["askedAt"] = json!(format!("2026-12-22T{at}:00.000Z"));
        }
        asked
    };
    let before = json!({ "questions": [asked("first", "pending", Some("14:41"))] });
    let chats = vec![
        running("asks", "Asks", "14:40", before),
        chat("open", "Open", "12:00", json!({})),
    ];
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    let tells = |cx: &mut VisualTestContext| {
        let told = read("chat:asks", cx).unwrap()["description"].clone();
        (shines("chat:asks", cx).1, told.as_str().unwrap().to_owned())
    };
    let says = |ago: &str| {
        (
            vec!["Asks".to_owned(), ago.to_owned(), "?".to_owned()],
            format!("Opus \u{b7} Personal, asked {ago}"),
        )
    };
    assert_eq!(tells(cx), says("19m ago"));
    // The next one came between two looks at it.
    let question = |own: Value| json!({ "kind": "question", "question": own });
    let mut answered = asked("first", "answered", Some("14:41"));
    answered["revision"] = json!(2);
    let next = asked("next", "pending", Some("14:48"));
    staged.says("asks-run", vec![question(answered), question(next)]);
    settle(cx);
    settle(cx);
    assert_eq!(tells(cx), says("12m ago"));
    // One of a release that noted nothing has no age that is made up.
    let mut next = asked("next", "answered", None);
    next["revision"] = json!(2);
    let old = asked("old", "pending", None);
    staged.says("asks-run", vec![question(next), question(old)]);
    settle(cx);
    settle(cx);
    assert_eq!(shines("chat:asks", cx).1, ["Asks", "?", "?"]);
    let told = read("chat:asks", cx).unwrap()["description"].clone();
    assert_eq!(told, "Opus \u{b7} Personal");
}

/// What a chat came to while its row was out of sight is there as that is, and does not come once more. And nothing is
/// kept of how one stood that is gone.
#[gpui_kit::test]
fn what_came_out_of_sight_does_not_come_again(cx: &mut TestAppContext) {
    let chats = vec![
        running("ends", "Ends", "14:47", json!({})),
        running("seen", "Seen", "14:47", json!({})),
        chat("open", "Open", "12:00", json!({})),
    ];
    let mut chats = chats;
    chats.push(running("covered", "Covered", "14:47", json!({})));
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    let came = |id: &str, cx: &mut VisualTestContext| cx.update(|_, cx| list::came(id, cx));
    staged.ends("seen-run", "complete");
    settle(cx);
    assert!(came("seen", cx).0, "it ended before its reader's eyes");
    // Where the list of Settings stands nobody sees this one.
    cx.update(|_, cx| crate::frame::customize("row", cx));
    settle(cx);
    staged.ends("covered-run", "complete");
    settle(cx);
    click("settings/back", cx);
    assert!(has("chat:covered", cx) && !came("covered", cx).0);
    let folder = of_kind("folder:active/", cx).remove(0);
    click(&format!("folder:active/{folder}"), cx);
    assert!(!has("chat:ends", cx));
    staged.ends("ends-run", "complete");
    settle(cx);
    click(&format!("folder:active/{folder}"), cx);
    assert!(has("chat:ends", cx));
    assert!(!came("ends", cx).0);
    let known = came("ends", cx).1;
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |own, cx| own.remove_chats(&["seen".into()], cx));
    });
    settle(cx);
    assert_eq!(came("ends", cx).1, known - 1);
}

/// Rows beyond an edge of the list are drawn too, for the keyboard, and nobody sees those.
#[gpui_kit::test]
fn what_ends_beyond_the_edge_of_the_list_does_not_come(cx: &mut TestAppContext) {
    let mut chats: Vec<Value> = (0..40)
        .map(|at| {
            let since = format!("14:{:02}", 59 - at);
            running(&format!("c{at}"), &format!("Chat {at}"), &since, json!({}))
        })
        .collect();
    chats.push(chat("open", "Open", "12:00", json!({})));
    let (staged, cx) = open(workspace(chats, json!({})), "open", cx);
    let came = |id: &str, cx: &mut VisualTestContext| cx.update(|_, cx| list::came(id, cx));
    let edge = place("list", cx).unwrap().bottom();
    let ids: Vec<String> = (0..40).map(|at| format!("c{at}")).collect();
    let (seen, beyond): (Vec<_>, Vec<_>) = (ids.iter())
        .filter_map(|id| Some((id, place(&format!("chat:{id}"), cx)?)))
        .partition(|(_, at)| at.top() < edge);
    let (last, next) = (seen.last().unwrap().0, beyond.first().unwrap().0);
    for id in [last, next] {
        staged.ends(&format!("{id}-run"), "complete");
    }
    settle(cx);
    assert!(came(last, cx).0 && !came(next, cx).0, "{last} and {next}");
}

/// As a chat ends its marks grow in and its name goes to how it stands from then on, without a leap, and rest
/// there: only its own row is drawn for that.
#[gpui_kit::test]
fn a_row_goes_to_how_its_chat_stands(cx: &mut TestAppContext) {
    let mut chats = vec![running("ends", "Ends", "14:47", json!({}))];
    let others = ["one", "two", "three", "four", "open"];
    chats.extend(others.map(|id| chat(id, id, "12:00", json!({}))));
    let (staged, cx) = open_unread(workspace(chats, json!({})), "open", cx);
    let moves = |cx: &mut VisualTestContext| {
        crate::ui::drawn();
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let mut drawn = crate::ui::drawn();
        let mut count = |part: &str| drawn.remove(part).unwrap_or(0);
        let lines = [count("sidebar/line"), count("sidebar/lights-of")];
        let light = shines("chat:ends", cx).0;
        (light.map_or(0., |light| light.a), lines)
    };
    assert_eq!(moves(cx).0, 0.);
    staged.ends("ends-run", "complete");
    cx.run_until_parked();
    let way: Vec<(f32, [usize; 2])> = (0..30).map(|_| moves(cx)).collect();
    let light: Vec<f32> = way.iter().map(|own| own.0).collect();
    let between = light.iter().filter(|light| (0.001..0.431).contains(*light));
    assert!((8..=17).contains(&between.count()), "{light:?}");
    assert!(
        light.windows(2).all(|two| two[0] <= two[1] + 1e-4),
        "{light:?}"
    );
    assert!((light[29] - 0.432).abs() < 0.001, "{light:?}");
    let lines = &way[2..];
    assert!(
        lines
            .iter()
            .all(|(_, lines)| lines.iter().all(|own| *own <= 1)),
        "{way:?}"
    );
    assert!(
        way[20..].iter().all(|(_, lines)| *lines == [0, 0]),
        "{way:?}"
    );
}

/// The steps of a plan stand around the light of its chat, which goes from what it showed to what it is to
/// show by itself: as they come, as there are more of them, and as one is done.
#[gpui_kit::test]
fn the_light_of_a_chat_goes_along_with_its_plan(cx: &mut TestAppContext) {
    let chats = vec![
        running("plan", "Rework the importer", "14:47", json!({})),
        chat("quiet", "Quiet", "13:00", json!({})),
    ];
    let (staged, cx) = open_unread(workspace(chats, json!({})), "quiet", cx);
    // How many of the next twenty frames, a second in all, drew a line of the list, and how many lines.
    let moves = |cx: &mut VisualTestContext| {
        let lines = |_| {
            crate::ui::drawn();
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
            crate::ui::drawn().remove("sidebar/line").unwrap_or(0)
        };
        let lines: Vec<usize> = (0..20).map(lines).collect();
        assert!(lines.iter().all(|lines| *lines <= 1), "{lines:?}");
        lines.into_iter().sum::<usize>()
    };
    let shows = |cx: &mut VisualTestContext| {
        let light = cx.update(|_, cx| crate::sidebar::light_of(&"plan".into(), cx));
        light.ring().map(|plan| (plan.count, plan.total))
    };
    moves(cx);
    assert_eq!((moves(cx), shows(cx)), (0, None), "a dot alone");
    let mut revision = 0;
    let mut comes_to = |steps: &[&str], cx: &mut VisualTestContext| {
        revision += 1;
        let steps = steps.iter().enumerate();
        let steps: Vec<Value> = steps
            .map(|(at, status)| json!({ "id": at.to_string(), "title": "Step", "status": status }))
            .collect();
        let plan = json!({ "revision": revision, "steps": steps });
        staged.says("plan-run", vec![json!({ "kind": "plan", "plan": plan })]);
        cx.run_until_parked();
        let moved = moves(cx);
        assert!((8..=14).contains(&moved), "it takes its time: {moved}");
        assert_eq!(moves(cx), 0, "and rests");
        shows(cx)
    };
    let [done, now, next] = ["complete", "running", "pending"];
    assert_eq!(comes_to(&[now, next], cx), Some((1, 2)));
    assert_eq!(comes_to(&[now, next, next, next], cx), Some((1, 4)));
    assert_eq!(comes_to(&[done, now, next, next], cx), Some((2, 4)));
    let texts = cx.update(|window, _| window.drawn_texts());
    assert!(!texts.iter().any(|(text, _)| text == "2/4"), "{texts:?}");
    // In line for the computer it keeps its steps and goes grey, without a leap, and pulses no more.
    let pulses = |cx: &mut VisualTestContext| cx.update(|window, cx| window.moving_marks(cx).len());
    // Where its box is, and how many dots there are in the middle of that.
    let light = |cx: &mut VisualTestContext| {
        let own = place("light/plan", cx).unwrap();
        let dots = cx.update(|window, _| {
            let scale = window.scale_factor();
            let signs = window.rendered_scene().monochrome_sprites.iter();
            let middles = signs.map(|sign| sign.bounds.center().map(|at| at.as_f32() / scale));
            let middle = own.center().map(|at| at.as_f32());
            let is_there = |at: &Point<f32>| (at.x - middle.x).hypot(at.y - middle.y) < 1.;
            middles.filter(is_there).count()
        });
        (own, dots)
    };
    let works = light(cx);
    assert_eq!((works.0.size, works.1), (size(px(14.), px(14.)), 1));
    let slot = json!({ "conversationId": "plan", "label": "Build", "since": 0, "why": "slots" });
    for (slots, state, pulse) in [
        (json!([slot]), LightState::Waits(None), 0),
        (json!([]), LightState::Works, 1),
    ] {
        tell("studio-pc", json!({ "slots": slots }), cx);
        let moved = moves(cx);
        assert!((8..=14).contains(&moved), "it takes its time: {moved}");
        assert_eq!(moves(cx), 0, "and rests");
        assert_eq!((shows(cx), pulses(cx)), (Some((2, 4)), pulse));
        assert_eq!(light(cx), works, "it stands where it stood");
        let own = cx.update(|_, cx| crate::sidebar::light_of(&"plan".into(), cx));
        assert_eq!(own.state, Some(state));
    }
    // Whoever wants the dot alone has that.
    cx.update(|_, cx| look::set("row.plan", false, cx));
    moves(cx);
    assert_eq!(shows(cx), None);
}

#[gpui_kit::test]
fn a_comparison_has_the_one_row_of_its_first_run(cx: &mut TestAppContext) {
    let chats = vec![
        chat("a", "Compare parsers", "14:00", json!({})),
        running("b", "Compare parsers", "14:00", json!({})),
        chat("c", "Something else", "13:00", json!({})),
    ];
    let runs = json!([
        { "conversationId": "a", "worktree": 0, "branch": "x-1" },
        { "conversationId": "b", "worktree": 1, "branch": "x-2" },
    ]);
    let more = json!({ "comparisons": [{ "id": "k", "createdAt": NOW, "at": NOW, "runs": runs,
        "isolation": "worktree" }] });
    let (_, cx) = open(workspace(chats, more), "c", cx);
    assert_eq!(rows(cx), ["a", "c"]);
    let said = "Compare parsers, comparison of 2 runs, working";
    assert_eq!(label("chat:a", cx), said);
    // It is the row of each run, and stays in Active while one of them works.
    cx.update(|_, cx| go(Place::Chat("b".into()), cx));
    settle(cx);
    assert_eq!(read("chat:a", cx).unwrap()["selected"], true);
    assert!(!has("chat:a/archive", cx));
}
