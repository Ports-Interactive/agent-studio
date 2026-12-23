//! What stands under a reply: its panels, one at a time, the files it edited, and what goes on after it
//! (tests/file-changes.spec.ts, tests/background-work.spec.ts).
use super::*;
use crate::testing::keys;

fn toggle(name: &str) -> String {
    format!("{REPLY}/footer/{name}-toggle")
}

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
fn the_row_opens_one_panel_at_a_time_from_the_pointer_and_the_keyboard(cx: &mut TestAppContext) {
    let mut shown = edited(cx);
    let toggles = shown.all("Button");
    let says = [
        "Reply time, usage and cost: 1m 5s, 2m 5s total",
        "Files edited, 6",
        "Memories, 1",
        "Plan, 2/2",
        "Fork from here",
    ];
    for says in says {
        assert!(
            toggles.iter().any(|toggle| toggle == says),
            "{says} in {toggles:?}"
        );
    }
    shown.click(&toggle("usage"));
    assert!(shown.reads("Region Reply time, usage and cost"));
    assert!(shown.reads("Elapsed time: 1m 5s"));
    assert!(shown.reads("Total AI time: 2m 5s"));
    shown.click(&toggle("plan"));
    assert!(
        !shown.reads("Elapsed time: 1m 5s"),
        "another took its place"
    );
    assert!(shown.reads("Read it, Complete"));
    // The keyboard is on the toggle it pressed.
    keys("enter", shown.cx);
    assert!(!shown.reads("Read it, Complete"));
    keys("space", shown.cx);
    assert!(shown.reads("Read it, Complete"));
    keys("shift-tab", shown.cx);
    keys("enter", shown.cx);
    assert!(!shown.reads("Read it, Complete"));
    assert!(shown.reads("size.md, Edited, 1 added, 1 removed"));
    // Another chat and back finds the panel open.
    shown.go("other");
    shown.go(CHAT);
    assert!(shown.reads("size.md, Edited, 1 added, 1 removed"));
}

#[gpui_kit::test]
fn files_are_listed_for_the_reply_or_its_chat_and_open_to_their_diffs(cx: &mut TestAppContext) {
    let mut shown = edited(cx);
    shown.click(&toggle("files"));
    let files = |shown: &mut Shown| -> Vec<String> {
        let rows = shown.all("Button").into_iter();
        rows.filter(|row| row.contains(".ts, ")).collect()
    };
    let first = files(&mut shown);
    assert_eq!(first.len(), 5);
    assert_eq!(first[0], "src/0.ts, Edited, 1 added, 1 removed");
    assert!(shown.reads("6 files"));
    assert!(shown.reads("Lines added to existing files: 6"));
    shown.click(&format!("{REPLY}/footer/files/all"));
    assert_eq!(files(&mut shown).len(), 6);
    let name = "footer/files/response::C:\\studio\\src\\0.ts/row";
    shown.click(&format!("{REPLY}/{name}"));
    assert!(shown.reads("Region Diff for"));
    // The arrows go between the reply's own and all of the chat's.
    shown.click(&format!("{REPLY}/footer/files/tabs/response"));
    keys("right", shown.cx);
    let all = files(&mut shown);
    assert_eq!(all.len(), 5, "the chat's list is as it was left: short");
    assert_eq!(all[0], "b.ts, Edited, 1 added, 1 removed");
    assert!(shown.reads("7 files"));
    keys("home", shown.cx);
    assert_eq!(files(&mut shown).len(), 6, "and the reply's whole");
    assert!(shown.reads("Region Diff for"));
}

/// The list of the whole chat's edits is of those of its other replies as well, which change by
/// themselves: one is taken back while the latest reply lists them.
#[gpui_kit::test]
fn the_files_of_the_chat_follow_what_its_other_replies_edited(cx: &mut TestAppContext) {
    let mut shown = edited(cx);
    shown.click(&toggle("files"));
    shown.click(&format!("{REPLY}/footer/files/tabs/chat"));
    assert!(shown.reads("7 files"));
    let lists = |shown: &mut Shown| {
        let rows = shown.all("Button");
        rows.iter().any(|row| row.starts_with("b.ts, "))
    };
    assert!(lists(&mut shown));
    shown.cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held(CHAT).unwrap();
        chat.update(cx, |chat, cx| {
            let before = chat.message_mut("before").unwrap();
            before.files_undone = true;
            before.changes += 1;
            cx.notify();
        });
    });
    settle(shown.cx);
    assert!(shown.reads("6 files"));
    assert!(!lists(&mut shown));
}

fn snapshot(runs: Value) -> Value {
    json!({ "kind": "snapshot", "conversationId": CHAT, "runs": runs })
}

#[gpui_kit::test]
fn work_left_running_is_listed_until_it_ends_and_its_history_tells_how(cx: &mut TestAppContext) {
    let server = |more| {
        let server = json!({ "detail": "Start the preview server", "background": true });
        command("server", "npm run preview", with(server, more))
    };
    let mut shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    shown.says(vec![tool(server(json!({ "elapsedMs": 5000 })))]);
    shown.click(&toggle("background"));
    assert!(shown.reads("ListItem Start the preview server, Command, 5s"));
    shown.says(vec![json!({ "kind": "text", "text": "It runs." })]);
    shown.ends("complete");
    assert!(!shown.reads("Background work"), "its computer lists none");
    let runs = json!([{ "id": "server", "runId": RUN, "kind": "command",
        "label": "Start the preview server", "elapsedMs": 65_000 }]);
    shown.tells(snapshot(runs));
    assert!(shown.reads("Background work, 1"));
    // Its panel was left open.
    assert!(shown.reads("Start the preview server, Command, 1m 5s"));
    shown.waits(1);
    assert!(shown.reads("Start the preview server, Command, 1m 6s"));
    shown.click(&format!("{REPLY}/work//history"));
    shown.click(&row("tools:server"));
    assert!(shown.reads("Left running"));
    let ended = json!({ "revision": 2, "status": "complete", "elapsedMs": 70_000 });
    shown.tells(
        json!({ "kind": "tool", "conversationId": CHAT, "runId": RUN,
        "tool": server(ended) }),
    );
    shown.tells(snapshot(json!([])));
    assert!(!shown.reads("Background work"));
    assert!(shown.reads("Start the preview server, npm run preview, 1m 10s, Completed"));
}

/// A Monitor an earlier reply armed goes on through later ones: the last lists it, where the chat ends.
#[gpui_kit::test]
fn the_latest_reply_lists_what_its_chat_still_runs(cx: &mut TestAppContext) {
    let first = json!({ "id": "before", "runId": "run-before" });
    let mut shown = open(
        vec![
            asked("ask"),
            reply("complete", vec![answer("It watches.")], first),
            asked("again"),
            reply("complete", vec![answer("Done.")], json!({})),
        ],
        cx,
    );
    let runs = json!([{ "id": "watch", "runId": "run-before", "kind": "monitor",
        "label": "PR 5612 activity", "elapsedMs": 60_000 }]);
    shown.tells(snapshot(runs));
    assert!(shown.has(&toggle("background")));
    assert!(!shown.has("before/footer/background-toggle"));
    shown.click(&toggle("background"));
    assert!(shown.reads("PR 5612 activity, Monitor, 1m"));
}

#[gpui_kit::test]
fn a_reply_offers_what_can_be_done_with_it_now(cx: &mut TestAppContext) {
    let mut shown = open(
        vec![
            asked("ask"),
            reply(
                "error",
                vec![answer("I began.")],
                json!({ "error": "The CLI ended." }),
            ),
        ],
        cx,
    );
    assert!(shown.has("reply/actions/fork"));
    assert!(shown.has("reply/actions/retry"), "the last one failed");
    assert!(!shown.has("reply/actions/undo"), "it edited nothing");
}

#[gpui_kit::test]
fn a_reply_that_edited_files_offers_to_take_them_back(cx: &mut TestAppContext) {
    let mut shown = edited(cx);
    assert!(shown.has("reply/actions/undo"));
    assert!(!shown.has("reply/actions/retry"));
}

#[gpui_kit::test]
fn a_compaction_is_one_row_that_says_what_it_left(cx: &mut TestAppContext) {
    let compaction = json!({ "id": "k", "revision": 2, "status": "complete", "trigger": "manual",
        "preTokens": 371_204, "usageRevision": 1 });
    let more = json!({ "compact": true, "durationMs": 41_000, "compactions": [compaction],
        "usage": { "revision": 2, "contextInput": 70_412 } });
    let mut shown = open(vec![asked("ask"), reply("complete", vec![], more)], cx);
    assert!(shown.reads("Group Context compaction"));
    assert!(shown.reads("Context compacted · 371.2K → 70.4K tokens"));
    assert!(!shown.has(&toggle("usage")), "nothing else stands there");
}

/// A reply that took over the process of the one before lists the sub-agents it waits for, whose own
/// reply tells how they get on.
#[gpui_kit::test]
fn a_reply_that_took_another_over_lists_what_it_waits_for(cx: &mut TestAppContext) {
    let agents = json!({ "category": "agent", "name": "Sub-agents", "agents": [
        { "id": "reader", "name": "Read the docs", "status": "running" },
        { "id": "tests", "name": "Run the tests", "status": "complete" }] });
    let first = vec![
        block(call("agents", agents)),
        block(read(
            "within",
            "C:\\studio\\docs.md",
            json!({ "parentId": "reader" }),
        )),
        answer("It reads."),
    ];
    let before = json!({ "id": "before", "runId": "run-before" });
    let takes = json!({ "tookOver": "before" });
    let mut shown = open(
        vec![
            asked("ask"),
            reply("complete", first, before),
            asked("again"),
            reply("running", vec![], takes),
        ],
        cx,
    );
    assert!(shown.has(&toggle("subagents")));
    assert!(!shown.has("before/footer/subagents-toggle"));
    shown.click(&toggle("subagents"));
    assert!(shown.reads("Button Read the docs, Reading docs.md, 1 call"));
    assert!(!shown.reads("Button Run the tests"));
    // Their own reply reads them as at work still.
    shown.click("before/work//history");
    shown.click("before/work//tools:agents/row");
    assert!(shown.reads("Button Read the docs, Running"));
    assert!(shown.reads("Button Run the tests, Completed"));
}

/// What the sidebar's row asks: how many of a chat's Monitors watch, or that its agent acts on one.
#[gpui_kit::test]
fn monitors_are_told_apart_from_the_turns_they_begin(cx: &mut TestAppContext) {
    let shown = open(
        vec![
            asked("ask"),
            reply("complete", vec![answer("It watches.")], json!({})),
        ],
        cx,
    );
    let mut monitors = |payload: Value| {
        shown.cx.update(|_, cx| {
            let client = cx.model().client.clone();
            client.tell("studio-background-work", &payload, cx);
        });
        settle(shown.cx);
        shown.cx.update(|_, cx| {
            let monitors = crate::work::monitors(CHAT, cx);
            (monitors.running, monitors.acting)
        })
    };
    let run = |id: &str, kind: &str| json!({ "id": id, "runId": RUN, "kind": kind, "label": id, "elapsedMs": 1000 });
    let watching = json!([
        run("ci", "monitor"),
        run("logs", "monitor"),
        run("server", "command")
    ]);
    assert_eq!(monitors(snapshot(watching)), (2, false));
    let mut acts = snapshot(json!([run("server", "command")]));
    acts["monitored"] = json!(true);
    assert_eq!(monitors(acts), (0, true));
    assert_eq!(monitors(snapshot(json!([]))), (0, false));
}
