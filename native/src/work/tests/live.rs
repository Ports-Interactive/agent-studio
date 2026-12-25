//! The work of a reply as it runs: a line for each step with what came of it, what waits and what went
//! wrong, and how what is done folds.
use super::*;
use crate::{
    look,
    testing::{focused, keys},
};

fn begun(cx: &mut TestAppContext) -> Shown<'_> {
    open(vec![asked("ask"), reply("running", vec![], json!({}))], cx)
}

/// What a computer answers of a call it ran.
fn output(stdout: &str) -> Value {
    json!({ "truncated": false, "images": [], "imagesOmitted": 0,
        "stdout": { "text": stdout, "bytes": stdout.len(), "complete": true },
        "stderr": { "text": "", "bytes": 0, "complete": true } })
}

fn returned(lines: u64) -> Value {
    json!({ "status": "complete", "revision": 2,
        "output": { "lines": lines, "bytes": 30, "exitCode": 0 } })
}

#[gpui_kit::test]
fn each_step_is_a_line_and_files_read_together_share_one(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.says(vec![
        comment("c", "I will look first."),
        tool(read("one", "C:\\studio\\app.ts", done(1))),
        tool(read("two", "C:\\studio\\b.ts", done(1))),
        tool(command("git", "git status --short", json!({}))),
    ]);
    assert_eq!(shown.entries(), ["progress:c", "call:one", "call:git"]);
    assert!(shown.reads("I will look first."));
    assert!(shown.reads("Read 2 files app.ts, b.ts"));
    assert!(shown.reads("git status --short"));
    // It opens to the files, and each of those to what was read.
    shown.click(&part("looks:one"));
    assert!(shown.has(&part("tool:one")) && shown.has(&part("tool:two")));
    // What comes joins it only right after.
    shown.says(vec![tool(read("three", "C:\\studio\\c.ts", done(1)))]);
    assert_eq!(
        shown.entries(),
        ["progress:c", "call:one", "call:git", "call:three"]
    );
}

#[gpui_kit::test]
fn a_command_shows_what_it_prints_once_it_ended(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown
        .app
        .answers("read_tool_output", |_| Ok(output(" M src/app.ts\n M src/b.ts")));
    shown.says(vec![tool(command("git", "git status --short", json!({})))]);
    assert!(shown.app.asked("read_tool_output").is_empty());
    shown.says(vec![tool(command("git", "git status --short", returned(2)))]);
    assert!(shown.reads("M src/app.ts"));
    let asked = shown.app.asked("read_tool_output");
    assert_eq!(asked.len(), 1, "once alone");
    assert_eq!(
        (&asked[0]["runId"], &asked[0]["toolId"], &asked[0]["connectionId"]),
        (&json!(RUN), &json!("git"), &json!("c1"))
    );
}

#[gpui_kit::test]
fn tests_say_how_many_passed_and_which_failed(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let printed = " ✓ rests\n × turns at the ebb 5ms\n   → expected 2 to be 3\n      Tests  1 failed | 1 passed (2)";
    shown
        .app
        .answers("read_tool_output", move |_| Ok(output(printed)));
    let ended = json!({ "status": "error", "revision": 2,
        "output": { "lines": 4, "bytes": 90, "exitCode": 1 } });
    shown.says(vec![tool(command("t", "npx vitest run tide", ended))]);
    assert!(shown.reads("turns at the ebb 5ms"));
    assert!(shown.reads("expected 2 to be 3"));
    assert!(shown.reads("1 failed"));
}

#[gpui_kit::test]
fn what_failed_or_was_stopped_says_so(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let ended = |status: &str| json!({ "revision": 2, "status": status });
    shown.says(vec![
        tool(command("bad", "make all", ended("error"))),
        tool(command("cut", "make some", ended("cancelled"))),
    ]);
    assert!(shown.reads("make all failed"));
    assert!(shown.reads("make some stopped"));
}

#[gpui_kit::test]
fn the_last_line_says_what_no_step_does(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    assert!(shown.reads("Thinking") || shown.reads("Starting"));
    // A step that runs says it itself.
    shown.says(vec![tool(command("git", "git fetch", json!({})))]);
    assert!(!shown.has("reply/now"));
    shown.says(vec![tool(command("git", "git fetch", done(2)))]);
    assert!(shown.has("reply/now"));
    shown.ends("complete");
    assert!(!shown.has("reply/now"));
}

#[gpui_kit::test]
fn what_is_new_comes_every_few_seconds_at_most(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("acts.pace", "calm", cx));
    let step = |id: &str| tool(command(id, &format!("make {id}"), done(1)));
    shown.says(vec![step("a")]);
    shown.passes(4);
    let first = shown.entries();
    assert_eq!(first, ["call:a"]);
    shown.says(vec![step("b")]);
    shown.says(vec![step("c")]);
    let soon = shown.entries().len();
    assert!(soon < 3, "they do not all come at once");
    shown.passes(4);
    shown.passes(4);
    assert_eq!(shown.entries(), ["call:a", "call:b", "call:c"]);
}

#[gpui_kit::test]
fn the_steps_of_a_plan_are_headings_that_fold_by_their_reader(cx: &mut TestAppContext) {
    let blocks = vec![
        block(command("a", "make a", with(done(1), json!({ "startMs": 1000, "elapsedMs": 2000 })))),
        block(command("b", "make b", with(done(1), json!({ "startMs": 5000, "elapsedMs": 2000 })))),
    ];
    let steps = json!([{ "at": 0, "title": "Read the code" }, { "at": 4000, "title": "Fix it" }]);
    let spent = json!({ "timeSpent": { "version": 1, "revision": 1, "runId": RUN, "spent": {},
        "steps": steps } });
    let mut shown = open(vec![asked("ask"), reply("running", blocks, spent)], cx);
    let steps = |shown: &mut Shown| -> Vec<String> {
        let own = shown.entries().into_iter();
        own.map(|name| name.rsplit('/').next().unwrap_or_default().to_owned()).collect()
    };
    assert_eq!(steps(&mut shown), ["step-0", "call:a", "step-1", "call:b"]);
    assert!(shown.reads("Read the code") && shown.reads("Fix it"));
    // The one worked at stays open; one that is done says what it came to.
    shown.click(&part("stretch:/step-0"));
    assert_eq!(steps(&mut shown), ["step-0", "step-1", "call:b"]);
    assert!(shown.reads("Ran 1 command"));
    shown.click(&part("stretch:/step-0"));
    assert_eq!(steps(&mut shown), ["step-0", "call:a", "step-1", "call:b"]);
}

#[gpui_kit::test]
fn an_opened_step_stays_open_as_the_reply_goes_on_and_ends(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let more = |revision: u64| with(done(revision), json!({ "detail": "See what changed" }));
    shown.says(vec![tool(command("git", "git diff", more(1)))]);
    let name = part("tool:git");
    keys("tab", shown.cx);
    shown.click(&name);
    let says = "bash";
    assert!(shown.reads(says), "{:#?}", shown.lines());
    shown.says(vec![tool(command("git", "git diff", more(2)))]);
    assert!(shown.reads(says));
    shown.says(vec![json!({ "kind": "text", "text": "Done." })]);
    shown.ends("complete");
    // The history folds, and shows it as it was left.
    assert!(!shown.has(&name));
    shown.click(&part("history"));
    assert!(shown.reads(says));
    shown.go("other");
    shown.go(CHAT);
    assert!(shown.reads(says));
}

#[gpui_kit::test]
fn a_call_held_back_says_so_then_times_itself_alone(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let held = json!({ "waiting": true, "elapsedMs": 9000 });
    shown.says(vec![tool(command("b", "make b", held))]);
    assert!(shown.reads("make b waits"));
    let ran = json!({ "revision": 2, "status": "complete", "elapsedMs": 9000, "waitMs": 6000 });
    shown.says(vec![tool(command("b", "make b", ran))]);
    assert!(shown.reads("make b 3s"));
}

#[gpui_kit::test]
fn sub_agents_say_what_they_do_where_they_were_started(cx: &mut TestAppContext) {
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
    assert_eq!(shown.entries(), ["call:agents"], "its own steps are its own");
    assert!(shown.reads("Started 1 agent"));
    assert!(shown.reads("Explore the auth flow"));
    assert!(shown.reads("session.ts"));
    shown.says(vec![agent("complete", 2)]);
    assert!(!shown.reads("session.ts"));
}

#[gpui_kit::test]
fn steps_open_from_the_keyboard_and_keep_it(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    let more = with(done(1), json!({ "detail": "See what changed" }));
    shown.says(vec![tool(command("git", "git diff", more))]);
    let name = part("tool:git");
    for _ in 0..40 {
        if focused(shown.cx).as_deref() == Some(&*name) {
            break;
        }
        keys("tab", shown.cx);
    }
    assert_eq!(focused(shown.cx), Some(name.clone()));
    keys("enter", shown.cx);
    assert!(shown.reads("bash"));
    assert_eq!(focused(shown.cx), Some(name));
    keys("space", shown.cx);
    assert!(!shown.reads("bash"));
}

#[gpui_kit::test]
fn summed_up_its_calls_are_lines_that_open_to_each(cx: &mut TestAppContext) {
    let mut shown = begun(cx);
    shown.cx.update(|_, cx| look::set("chat.work", "steps", cx));
    shown.says(vec![
        tool(read("one", "C:\\studio\\app.ts", done(1))),
        tool(command("git", "git status", done(1))),
        comment("c", "Now the tests."),
        tool(command("t", "npx vitest run", done(1))),
    ]);
    assert_eq!(shown.entries(), ["call:one", "progress:c", "call:t"]);
    assert!(shown.reads("Read 1 file and ran 1 command"));
    assert!(!shown.has(&part("tool:git")));
    shown.click(&part("work:one"));
    assert!(shown.has(&part("tool:one")) && shown.has(&part("tool:git")));
}
