//! What the lists show: their order, the search, History's sessions and what is folded away.
use super::*;
use crate::{
    model::Start,
    sidebar::state::Scope,
    testing::{click, focused, keys},
};
use gpui_kit::App;

#[gpui_kit::test]
fn chats_are_listed_by_computer_and_folder_the_newest_first(cx: &mut TestAppContext) {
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
    assert_eq!(label("tab-active", cx), "Active 4");
    assert_eq!(label("tab-history", cx), "History 1");
    // The open chat's row says so.
    assert_eq!(read("chat:newest", cx).unwrap()["selected"], true);
    assert_eq!(label("chat:older", cx), "Older");
    click("chat:older", cx);
    assert_eq!(shown(cx).as_deref(), Some("older"));
    click("tab-history", cx);
    assert_eq!(rows(cx), ["away"]);
    // The arrows go along the tabs, around their ends.
    keys("left", cx);
    assert_eq!(focused(cx).as_deref(), Some("tab-active"));
    assert_eq!(rows(cx).len(), 4);
    keys("end", cx);
    assert_eq!(focused(cx).as_deref(), Some("tab-screens"));
    keys("right", cx);
    assert_eq!(focused(cx).as_deref(), Some("tab-active"));
}

#[gpui_kit::test]
fn a_new_chat_the_window_begins_by_itself_leaves_the_tab(cx: &mut TestAppContext) {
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
    click("tab-history", cx);
    assert_eq!(begin(true, cx), Scope::History);
    assert_eq!(begin(false, cx), Scope::Active);
}

#[gpui_kit::test]
fn a_search_shows_what_matches_in_every_tab(cx: &mut TestAppContext) {
    let away = json!({ "archived": true });
    let chats = vec![
        chat("deploy", "Deploy notes", "14:00", json!({})),
        chat("other", "Unrelated", "13:00", json!({})),
        chat("list", "Deploy checklist", "12:00", away),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "other", cx);
    click("search", cx);
    cx.simulate_input("deploy");
    settle(cx);
    assert_eq!(rows(cx), ["deploy"]);
    assert_eq!(label("tab-active", cx), "Active 1");
    assert_eq!(label("tab-history", cx), "History 1");
    click("tab-history", cx);
    assert_eq!(rows(cx), ["list"]);
    click("clear-search", cx);
    assert!(!kept(cx, |lists| lists.searches()));
    click("tab-active", cx);
    assert_eq!(rows(cx).len(), 2);
    click("search", cx);
    cx.simulate_input("zebra");
    settle(cx);
    assert_eq!(lines(cx), ["empty"]);
    // What brings a chat in from elsewhere shows it.
    cx.update(|_, cx| super::super::show(&"list".into(), cx));
    settle(cx);
    assert_eq!(rows(cx), ["list"]);
    let written = read("search", cx).map(|field| field["value"].clone());
    assert!(written.is_none_or(|text| text == Value::Null || text == ""));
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
    click("section:active/pc", cx);
    assert_eq!(lines(cx), ["section:active/pc"]);
    // A chat begun on the computer shows where it is listed.
    click("section:active/pc/new", cx);
    assert_eq!(shown(cx), None);
    assert!(lines(cx).len() > 1);
    click(&format!("{folder}/new"), cx);
    let location = cx.update(|_, cx| cx.model().next.read(cx).location(cx));
    assert_eq!(location.unwrap().path, STUDIO);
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
    click("tab-history", cx);
    assert_eq!(rows(cx), ["late", "review", "plan", "old"]);
    let sections = of_kind("section:history/", cx);
    assert_eq!(sections.len(), 3, "{sections:?}");
    let first = format!("section:history/{}", sections[0]);
    assert!(
        label(&first, cx).starts_with("Today, "),
        "{}",
        label(&first, cx)
    );
    let last = format!("section:history/{}", sections[2]);
    assert_eq!(label(&last, cx), "Saturday");
    // A session folds away, and a search keeps the sessions of its matches.
    click(&first, cx);
    assert_eq!(rows(cx), ["review", "plan", "old"]);
    click(&first, cx);
    click("search", cx);
    cx.simulate_input("morning");
    settle(cx);
    assert_eq!(rows(cx), ["review", "plan"]);
    assert_eq!(of_kind("section:history/", cx).len(), 1);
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
    let question = json!({ "questions": [{ "id": "q", "revision": 1, "status": "pending",
        "questions": [] }] });
    let chats = vec![
        running("plan", "Rework the importer", "14:47", plan),
        running("asks", "Choose a cache", "14:40", question),
        chat("turn", "Land the fix", "14:00", json!({})),
        chat("quiet", "Quiet", "13:00", json!({})),
    ];
    let (_, cx) = open(workspace(chats, json!({})), "quiet", cx);
    let turn = json!({ "id": "t", "name": "landing", "landing": true, "conversationId": "turn",
        "purpose": "Land the fix", "askedAt": 1, "grantedAt": 2 });
    tell("studio-pc", json!({ "turns": [turn] }), cx);
    assert_eq!(
        label("chat:plan", cx),
        "Rework the importer, plan step 2 of 3"
    );
    assert_eq!(
        label("chat:turn", cx),
        "Land the fix, holding the landing turn"
    );
    assert_eq!(label("chat:quiet", cx), "Quiet");
    let quiet = read("chat:quiet", cx).unwrap();
    assert_eq!(quiet["description"], "Opus · Personal");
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
    assert_eq!(label("tab-active", cx), "Active 2");
    assert_eq!(label("chat:a", cx), "Compare parsers, comparison of 2 runs");
    // It is the row of each run, and stays in Active while one of them works.
    cx.update(|_, cx| go(Place::Chat("b".into()), cx));
    settle(cx);
    assert_eq!(read("chat:a", cx).unwrap()["selected"], true);
    assert!(!has("chat:a/archive", cx));
}
