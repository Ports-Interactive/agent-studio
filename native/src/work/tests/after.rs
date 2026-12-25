//! The line under a reply: how long it took and what it changed, which open the side panel, and what can
//! be done with it.
use super::*;

fn edit(id: &str, path: &str, lines: [&str; 2]) -> Value {
    json!({ "id": id, "files": [{ "path": path, "kind": "modified", "hunks": [{ "oldStart": 1,
        "oldLines": 1, "newStart": 1, "newLines": 1, "lines": lines }] }] })
}

/// A reply that edited six files and a memory, after one that edited another.
fn edited(cx: &mut TestAppContext) -> Shown<'_> {
    let path = |at: usize| format!("C:\\studio\\src\\{at}.ts");
    let mut edits: Vec<Value> = (0..6)
        .map(|at| edit(&format!("e{at}"), &path(at), ["-a", "+b"]))
        .collect();
    let memory = "C:\\Users\\me\\.claude\\projects\\C--studio\\memory\\size.md";
    edits.push(edit("m", memory, ["-old", "+new"]));
    let changes = |edits: Vec<Value>| json!({ "fileChanges": { "revision": 1, "edits": edits } });
    let before = json!({ "id": "before", "runId": "run-before", "durationMs": 60_000 });
    let before = with(
        before,
        changes(vec![edit("b", "C:\\studio\\b.ts", ["-1", "+2"])]),
    );
    let plan = json!({ "durationMs": 65_000, "plan": { "revision": 1, "steps": [
        { "id": "s1", "title": "Read it", "status": "complete" },
        { "id": "s2", "title": "Fix it", "status": "complete" }] } });
    open(
        vec![
            asked("ask"),
            reply("complete", vec![answer("Read.")], before),
            asked("again"),
            reply(
                "complete",
                vec![answer("Done.")],
                with(plan, changes(edits)),
            ),
        ],
        cx,
    )
}

#[gpui_kit::test]
fn the_line_says_what_the_reply_took_and_changed(cx: &mut TestAppContext) {
    let mut shown = edited(cx);
    shown.is_read("1m 05s");
    shown.is_read("6 files +6 −6");
    assert!(
        shown.reads("1 memory"),
        "a memory is no file of the project"
    );
    shown.is_read("Plan 2/2");
    assert!(shown.reads("1 file +1 −1"), "that of the reply before");
    for part in ["time", "files", "memories", "plan", "copy", "fork", "undo"] {
        assert!(shown.has(&format!("{REPLY}/after/{part}")), "{part}");
    }
    assert!(!shown.has(&format!("{REPLY}/after/retry")), "it went well");
}

#[gpui_kit::test]
fn a_reply_offers_what_can_be_done_with_it_now(cx: &mut TestAppContext) {
    let failed = reply("cancelled", vec![answer("I began.")], json!({}));
    let mut shown = open(vec![asked("ask"), failed], cx);
    shown.is_read("Stopped");
    assert!(shown.has(&format!("{REPLY}/after/fork")));
    assert!(
        shown.has(&format!("{REPLY}/after/retry")),
        "the last one was stopped"
    );
    assert!(
        !shown.has(&format!("{REPLY}/after/undo")),
        "it edited nothing"
    );
}

#[gpui_kit::test]
fn a_reply_that_failed_shows_its_work_and_offers_to_try_again(cx: &mut TestAppContext) {
    let blocks = vec![block(command("a", "make all", done(1))), answer("I began.")];
    let more = json!({ "error": "The CLI ended." });
    let mut shown = open(
        vec![asked("ask"), reply("error", blocks.clone(), more.clone())],
        cx,
    );
    assert_eq!(shown.entries(), ["call:a"], "it stays as it was read");
    shown.is_read("The CLI ended.");
    assert!(shown.has(&format!("{REPLY}/retry")));
    assert!(!shown.has(&format!("{REPLY}/after")));
    drop(shown);
}

#[gpui_kit::test]
fn what_stopped_an_earlier_reply_is_a_line(cx: &mut TestAppContext) {
    let blocks = vec![block(command("a", "make all", done(1))), answer("I began.")];
    let limit = json!({ "usageLimit": { "revision": 1, "text": "You've hit your weekly limit · resets 2pm" } });
    let mut shown = open(
        vec![
            asked("ask"),
            reply("error", blocks, limit),
            asked("again"),
            reply(
                "complete",
                vec![answer("Done.")],
                json!({ "id": "next", "runId": "run-next" }),
            ),
        ],
        cx,
    );
    assert_eq!(shown.entries(), ["history"]);
    shown.is_read("Weekly limit reached on");
    shown.is_read("Went on.");
}

#[gpui_kit::test]
fn a_compaction_is_one_line_that_says_what_it_left(cx: &mut TestAppContext) {
    let compaction = json!({ "id": "k", "revision": 2, "status": "complete", "trigger": "manual",
        "preTokens": 371_204, "postTokens": 48_100, "usageRevision": 1 });
    let more = json!({ "compact": true, "durationMs": 41_000, "compactions": [compaction] });
    let mut shown = open(vec![asked("ask"), reply("complete", vec![], more)], cx);
    let lines = shown.lines();
    let own = lines.iter().find(|line| line.contains("ompacted"));
    let own = own.unwrap_or_else(|| panic!("{lines:#?}"));
    assert!(own.contains("371"), "{own}");
    assert!(shown.entries().is_empty());
}
