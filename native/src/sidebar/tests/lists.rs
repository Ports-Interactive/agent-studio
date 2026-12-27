//! What the lists show: their order, the search, History's sessions and what is folded away.
use super::*;
use crate::{
    kit::css,
    look::HasLook,
    model::Start,
    sidebar::{LightState, state::Scope},
    testing::{click, focused, keys},
};
use gpui_kit::{App, Hsla};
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
fn history_is_searched_by_name_folder_and_agent(cx: &mut TestAppContext) {
    let away = |path: &str| json!({ "archived": true, "location": at_folder(path) });
    let chats = vec![
        chat("deploy", "Deploy notes", "14:00", json!({})),
        chat("water", "Water the plants", "12:00", away(TOOLS)),
        chat("list", "Deploy checklist", "11:00", away(STUDIO)),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "deploy", cx);
    seek("deploy", cx);
    assert_eq!(rows(cx), ["list"]);
    let writes = |words: &str, cx: &mut VisualTestContext| {
        testing::choose_all(cx);
        cx.simulate_input(words);
        settle(cx);
        lines(cx)
            .into_iter()
            .filter(|line| !line.contains('/'))
            .collect::<Vec<_>>()
    };
    assert_eq!(writes("projects\\tools", cx), ["chat:water"]);
    assert_eq!(writes("claude", cx), ["chat:list", "chat:water"]);
    assert_eq!(writes("zebra", cx), ["empty"]);
    // What brings a chat in from elsewhere shows it.
    cx.update(|_, cx| super::super::show(&"list".into(), cx));
    settle(cx);
    assert_eq!(rows(cx), ["list", "water"]);
    assert!(!kept(cx, |lists| lists.searches()));
    // Another list has nothing of what was looked for.
    seek("deploy", cx);
    click("list/chats", cx);
    assert_eq!(rows(cx), ["deploy"]);
    click("list/history", cx);
    assert_eq!(rows(cx), ["list", "water"]);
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
    // A search shows the sessions of its matches, whatever is folded.
    click("find-in-history", cx);
    cx.simulate_input("chat");
    settle(cx);
    assert_eq!(rows(cx), ["late", "old"]);
    assert_eq!(sections(cx).len(), 2);
    testing::choose_all(cx);
    keys("backspace", cx);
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
    assert_eq!(drawn_after(away, cx), all[..2]);
    let opens = |cx: &mut App| go(Place::Chat("second".into()), cx);
    assert_eq!(drawn_after(opens, cx), all[..2]);
    let builds = |cx: &mut App| {
        let work = json!({ "conversationId": "first", "weight": "build", "label": "Build it",
            "since": 1 });
        let told = json!({ "works": [work] });
        cx.model().client.clone().tell("studio-pc", &told, cx);
    };
    assert_eq!(drawn_after(builds, cx), all[..2]);
    let watches = |cx: &mut App| {
        let run = json!({ "id": "m", "runId": "first-run", "kind": "monitor", "label": "Watch it",
            "elapsedMs": 1 });
        let told = json!({ "kind": "snapshot", "conversationId": "first", "runs": [run],
            "monitored": true });
        let event = agent_studio_core::background_work::EVENT;
        cx.model().client.clone().tell(event, &told, cx);
    };
    assert_eq!(drawn_after(watches, cx), all[..2]);
    assert_eq!(drawn_after(super::super::look_again, cx), all[..2]);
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
    assert_eq!(quiet["description"], "Opus · Personal");
}

/// What the row `name` lies on by itself, and how much its chat's mark is veiled.
fn stands_out(name: &str, cx: &mut VisualTestContext) -> (Option<Hsla>, f32) {
    let row = place(name, cx).unwrap();
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window.rendered_scene().quads.iter();
        let quads: Vec<_> = quads
            .filter_map(|quad| {
                let color = quad.background.as_solid().filter(|color| color.a > 0.)?;
                let origin = quad.bounds.origin.map(|at| px(at.as_f32() / scale));
                let size = quad.bounds.size.map(|side| px(side.as_f32() / scale));
                Some((gpui_kit::Bounds { origin, size }, color))
            })
            .collect();
        let near = |one: Pixels, other: Pixels| (one - other).abs() < px(0.7);
        let is_row = |at: &gpui_kit::Bounds<Pixels>| {
            near(at.top(), row.top()) && near(at.bottom(), row.bottom())
        };
        let ground = quads
            .iter()
            .find(|(at, _)| is_row(at) && near(at.size.width, row.size.width));
        // The frame of its print, in the color of the account, and what lies over all of that.
        let marks = quads.iter().filter(|(at, _)| {
            near(at.size.width, px(17.))
                && near(at.center().y, row.center().y)
                && at.left() < row.left() + px(12.)
        });
        let marks: Vec<f32> = marks.map(|(_, color)| color.a).collect();
        assert!(marks.contains(&1.), "its mark is there: {marks:?}");
        let veil = marks.into_iter().find(|shows| *shows < 1.);
        (ground.map(|(_, color)| *color), veil.unwrap_or(0.))
    })
}

/// All of a row goes by what its chat does: one that works by itself steps back, and one whose turn is its
/// reader's has the color of its light until they saw what that is about.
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
    let look = cx.update(|_, cx| cx.look());
    let [seen, faded] = [0., 0.58];
    let is = |name: &str, ground: Option<Hsla>, veil: f32, cx: &mut VisualTestContext| {
        let (own, lies) = stands_out(name, cx);
        assert_eq!(own.map(css), ground.map(css), "what {name} lies on");
        assert!((lies - veil).abs() < 0.01, "{name} has a veil of {lies}");
    };
    is("chat:works", None, faded, cx);
    is("chat:ends", None, faded, cx);
    is("chat:asks", Some(look.warning_soft), seen, cx);
    is("chat:quiet", None, seen, cx);
    // The mark of each would be drawn apart from all else, at every frame, were it to fade by itself.
    let apart =
        |window: &mut gpui_kit::Window, _: &mut App| window.rendered_scene().group_opacities.len();
    assert_eq!(cx.update(apart), 0);
    staged.ends("ends-run", "complete");
    staged.ends("fails-run", "error");
    settle(cx);
    is("chat:ends", Some(look.info_soft), seen, cx);
    is("chat:fails", Some(look.danger_soft), seen, cx);
    is("chat:works", None, faded, cx);
    // It was seen, so that it lies on the ground of the one that is open alone.
    click("chat:ends", cx);
    is("chat:ends", Some(look.selected), seen, cx);
    is("chat:open", None, seen, cx);
    // Whoever wants neither has neither.
    cx.update(|_, cx| {
        look::set("row.dim", false, cx);
        look::set("row.lit", false, cx);
    });
    settle(cx);
    for name in ["chat:works", "chat:asks", "chat:fails", "chat:open"] {
        is(name, None, seen, cx);
    }
}

/// As a chat ends its row goes to how it stands from then on, without a leap, and rests there.
#[gpui_kit::test]
fn a_row_goes_to_how_its_chat_stands(cx: &mut TestAppContext) {
    let chats = vec![
        running("ends", "Ends", "14:47", json!({})),
        chat("open", "Open", "12:00", json!({})),
    ];
    let (staged, cx) = open_unread(workspace(chats, json!({})), "open", cx);
    let blue = cx.update(|_, cx| cx.look()).info_soft.a;
    let moves = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let (ground, veil) = stands_out("chat:ends", cx);
        (ground.map_or(0., |ground| ground.a), veil)
    };
    assert_eq!(moves(cx), (0., 0.58));
    staged.ends("ends-run", "complete");
    cx.run_until_parked();
    let way: Vec<(f32, f32)> = (0..20).map(|_| moves(cx)).collect();
    let between = way.iter().filter(|(ground, veil)| {
        (0.001..blue - 0.001).contains(ground) && (0.001..0.579).contains(veil)
    });
    assert!((6..=10).contains(&between.count()), "{way:?}");
    let steps = way.windows(2);
    let goes_on = |two: &[(f32, f32)]| two[0].0 <= two[1].0 && two[0].1 >= two[1].1;
    assert!(steps.into_iter().all(goes_on), "{way:?}");
    assert_eq!(way.last(), Some(&(blue, 0.)));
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
        light.plan.map(|plan| (plan.count, plan.total))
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
