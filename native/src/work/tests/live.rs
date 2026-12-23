//! A reply that runs: each of its calls says what it does in a row of its own, and folds into the count
//! of its group as the agent goes on (tests/live-activity.spec.ts).
use super::*;
use crate::testing::keys;

fn begun(cx: &mut TestAppContext) -> Shown<'_> {
    open(vec![asked("ask"), reply("running", vec![], json!({}))], cx)
}

#[gpui_kit::test]
fn calls_say_what_they_do_then_fold_into_their_group(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let image = |more| {
        let look = json!({ "name": "View image", "operation": "image",
            "path": "C:\\studio\\screens\\home.png" });
        call("shot", with(look, more))
    };
    shown.says(vec![
        comment("plan", "I will look."),
        tool(image(json!({}))),
    ]);
    assert_eq!(shown.rows(), ["Viewing screens/home.png Running"]);
    // A finished call stays in view, marked done, until the agent takes its next step.
    shown.says(vec![tool(image(done(2)))]);
    assert_eq!(shown.rows(), ["Viewed screens/home.png Completed"]);
    let test = |more| tool(command("tests", "npm test", more));
    shown.says(vec![test(json!({}))]);
    assert_eq!(shown.rows(), ["Viewed 1 image", "Running npm test Running"]);
    let gives = json!({ "revision": 2, "elapsedMs": 12000,
        "progress": { "kind": "output", "atElapsedMs": 11000 } });
    shown.says(vec![test(gives)]);
    assert_eq!(
        shown.rows()[1],
        "Running npm test Output received 12s Running"
    );
    // Calls that run at once have a row each, and fold as each of them ends.
    let reads = |name: &str, more| {
        let path = format!("C:\\studio\\src\\{name}.ts");
        tool(read(name, &path, more))
    };
    shown.says(vec![reads("app", json!({})), reads("menu", json!({}))]);
    assert_eq!(shown.rows().len(), 4);
    shown.says(vec![reads("app", done(2))]);
    assert_eq!(
        shown.rows(),
        [
            "Viewed 1 image and read 1 file",
            "Running npm test Output received 12s Running",
            "Reading src/menu.ts Running"
        ]
    );
    let ends = json!({ "revision": 3, "status": "complete", "elapsedMs": 14000 });
    shown.says(vec![test(ends), reads("menu", done(2))]);
    assert_eq!(
        shown.rows(),
        [
            "Viewed 1 image, ran 1 command, and read 1 file",
            "Read src/menu.ts Completed"
        ]
    );
    // Going on folds the latest too.
    shown.says(vec![comment("found", "The menu closes too early.")]);
    let summed = "Viewed 1 image, ran 1 command, and read 2 files";
    assert_eq!(shown.rows(), [summed]);
    shown.click(&row("tools:shot"));
    assert_eq!(
        shown.rows(),
        [
            summed,
            "View image, screens/home.png, Completed",
            "npm test, 14s, Completed",
            "Read, src/app.ts, Completed",
            "Read, src/menu.ts, Completed"
        ]
    );
    // Once the reply ended its work stands under one row, which begins closed.
    shown.says(vec![json!({ "kind": "text", "text": "Done." })]);
    shown.ends("complete");
    assert_eq!(shown.rows(), ["Work history"]);
    shown.click(&format!("{REPLY}/work//history"));
    assert_eq!(
        shown.rows(),
        ["Work history", summed, "Collapse Work history"]
    );
}

#[gpui_kit::test]
fn an_opened_row_stays_until_its_reader_closes_it(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let build = |more| tool(command("build", "npm run build\nnpm run lint", more));
    shown.says(vec![build(json!({}))]);
    assert_eq!(shown.rows(), ["Running npm run build … Running"]);
    shown.click(&row("tool:build"));
    assert!(shown.reads("Region Command"));
    assert!(shown.reads("npm run lint"));
    assert!(shown.reads("The output appears when the command finishes."));
    shown.says(vec![
        build(done(2)),
        tool(read("next", "C:\\studio\\next.ts", json!({}))),
    ]);
    let rows = shown.rows();
    assert_eq!(rows[0], "Ran npm run build … Completed");
    assert_eq!(rows.last().unwrap(), "Reading next.ts Running");
    assert!(shown.reads("Region Command"), "it is open still");
    shown.click(&row("tool:build"));
    assert_eq!(shown.rows(), ["Ran 1 command", "Reading next.ts Running"]);
}

/// What was open of a running reply's calls is closed for who comes back to it, but for the calls of
/// its summary, which are found as they were left.
#[gpui_kit::test]
fn a_running_call_is_closed_for_who_comes_back(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let first = |more| tool(command("first", "npm run lint", more));
    let second = |more| tool(command("second", "npm run build", more));
    shown.says(vec![first(json!({}))]);
    shown.says(vec![first(done(2)), second(json!({}))]);
    let rows = ["Ran 1 command", "Running npm run build Running"];
    assert_eq!(shown.rows(), rows);
    shown.click(&row("tool:second"));
    assert!(shown.reads("Region Command"));
    shown.go("other");
    shown.go(CHAT);
    assert_eq!(shown.rows(), rows);
    assert!(!shown.reads("Region Command"));
    shown.click(&row("tools:first"));
    shown.click(&row("tool:first"));
    assert!(shown.reads("Region Command"));
    shown.go("other");
    shown.go(CHAT);
    assert!(shown.reads("Region Command"));
}

#[gpui_kit::test]
fn a_call_held_back_says_so_then_times_itself_alone(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let draw = |more| tool(command("draw", "node sheet.mjs", more));
    let look = |more| {
        let sheet =
            json!({ "name": "View image", "operation": "image", "path": "C:\\studio\\s2.jpg" });
        tool(call("look", with(sheet, more)))
    };
    shown.says(vec![
        draw(json!({ "elapsedMs": 9000 })),
        look(json!({ "waiting": true, "elapsedMs": 9000 })),
    ]);
    assert_eq!(shown.rows()[1], "Waiting to view s2.jpg Waiting");
    shown.click(&row("tool:look"));
    assert!(shown.reads("Starts once earlier calls end."));
    shown.says(vec![
        draw(json!({ "revision": 2, "status": "complete", "elapsedMs": 275_000 })),
        look(json!({ "revision": 2, "elapsedMs": 276_000, "waitMs": 274_800 })),
    ]);
    assert_eq!(shown.rows()[1], "Viewing s2.jpg 1s Running");
    assert!(!shown.reads("Starts once earlier calls end."));
    shown.says(vec![look(json!({ "revision": 3, "status": "complete",
        "elapsedMs": 276_300, "waitMs": 274_800 }))]);
    assert!(shown.reads("Waited for earlier calls"));
    assert!(shown.reads("4m 34s"));
}

/// The app tells what a reply waits for on this computer, while the reply itself says nothing.
#[gpui_kit::test]
fn the_card_of_a_wait_takes_the_row_of_its_call_and_gives_it_back(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let wait = json!({ "name": "Wait for the computer", "operation": "pcWait" });
    shown.says(vec![tool(call("wait", wait))]);
    let its_row = row("tool:wait");
    assert!(shown.has(&its_row));
    let reserved = json!({ "id": "pc-1", "conversationId": "other", "purpose": "Frame timing",
        "phase": "draining", "askedAt": now(), "held": 1, "waitingFor": [] });
    let waits = json!({ "conversationId": CHAT, "since": now() - 30_000,
        "label": "Run the tests `npm test`" });
    let state = json!({ "revision": 1, "reservations": [reserved], "waiting": [CHAT],
        "waits": [waits] });
    shown.hears("studio-pc", state);
    assert!(shown.reads("Group Waiting for the computer"));
    assert!(!shown.has(&its_row));
    shown.hears("studio-pc", json!({ "revision": 2 }));
    assert!(!shown.reads("Group Waiting for the computer"));
    assert!(shown.has(&its_row));
}

#[gpui_kit::test]
fn what_failed_or_was_stopped_says_so_as_it_folds(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(vec![tool(command(
        "lint",
        "npm run lint",
        json!({ "status": "error" }),
    ))]);
    // It names the call without claiming that it ran.
    assert_eq!(shown.rows(), ["Command npm run lint Failed"]);
    let web = json!({ "category": "search", "name": "Web search", "query": "svelte flip" });
    shown.says(vec![tool(call("web", web))]);
    assert_eq!(
        shown.rows(),
        [
            "1 command failed",
            "Searching the web for svelte flip Running"
        ]
    );
    shown.ends("cancelled");
    assert_eq!(shown.rows()[0], "Work history");
    shown.click(&format!("{REPLY}/work//history"));
    assert_eq!(
        shown.rows()[1],
        "1 command failed and 1 web search, Stopped"
    );
}

#[gpui_kit::test]
fn a_sub_agent_shows_its_latest_call_below_its_row(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let agent = |status: &str, revision: u64| {
        let agents = json!([{ "id": "explore", "name": "Explore the auth flow", "status": status,
            "task": "Find sessions" }]);
        let more = json!({ "category": "agent", "name": "Sub-agents", "status": status,
            "revision": revision, "agents": agents });
        tool(call("agents", more))
    };
    let child = json!({ "parentId": "explore" });
    shown.says(vec![
        agent("running", 1),
        tool(read("within", "C:\\studio\\auth\\session.ts", child)),
    ]);
    assert_eq!(shown.rows(), ["Working with Explore the auth flow Running"]);
    let high = |shown: &mut Shown| {
        let place = place(&row("tool:agents"), shown.cx).expect("its row");
        place.size.height.as_f32()
    };
    let two_lines = high(&mut shown);
    shown.click(&row("tool:agents"));
    assert_eq!(
        shown.rows()[1],
        "Explore the auth flow, Find sessions, Running"
    );
    shown.click(&row("tool:agents"));
    shown.says(vec![agent("complete", 2)]);
    assert_eq!(
        shown.rows(),
        ["Worked with Explore the auth flow Completed"]
    );
    assert!(
        high(&mut shown) < two_lines - 10.,
        "the line below it has gone"
    );
}

#[gpui_kit::test]
fn rows_open_from_the_keyboard_and_keep_it(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(vec![
        tool(read("one", "C:\\studio\\one.ts", done(1))),
        tool(command("two", "npm test", json!({}))),
    ]);
    shown.click(&row("tools:one"));
    assert_eq!(shown.rows().len(), 3);
    keys("enter", shown.cx);
    assert_eq!(shown.rows(), ["Read 1 file", "Running npm test Running"]);
    keys("space", shown.cx);
    assert_eq!(shown.rows()[1], "Read, one.ts, Completed");
    keys("tab", shown.cx);
    keys("enter", shown.cx);
    assert!(shown.reads("Path"), "the call below it opened");
}

/// Rows that fold fade where they were for a moment, unless the system asks for less motion.
#[gpui_kit::test]
fn a_folded_row_fades_unless_less_motion_is_asked_for(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let calls = |shown: &mut Shown, name: &str| {
        shown.app.says(
            RUN,
            vec![
                tool(read(name, &format!("C:\\studio\\{name}.ts"), done(1))),
                tool(command(&format!("after-{name}"), "npm test", json!({}))),
            ],
        );
        shown.cx.run_until_parked();
    };
    calls(&mut shown, "one");
    settle(shown.cx);
    // The next pair folds the command that ran; of the frame that follows, it is still drawn.
    let ran = |more| tool(command("after-one", "npm test", more));
    shown.app.says(RUN, vec![ran(done(2))]);
    shown.cx.run_until_parked();
    calls(&mut shown, "two");
    assert!(shown.has(&row("tool:after-one")), "it fades where it was");
    settle(shown.cx);
    assert!(!shown.has(&row("tool:after-one")));
    shown.cx.update(|_, cx| cx.set_reduce_motion(true));
    let ran = |more| tool(command("after-two", "npm test", more));
    shown.app.says(RUN, vec![ran(done(2))]);
    shown.cx.run_until_parked();
    calls(&mut shown, "three");
    assert!(!shown.has(&row("tool:after-two")), "it folds at once");
}
