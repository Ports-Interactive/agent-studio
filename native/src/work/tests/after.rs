//! The lines under a reply: how long it took and what it changed, which open the side panel, what can be
//! done with it, and the skills and memories it used by name.
use super::*;
use crate::{frame, look::arranged::Tab};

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
        shown.reads("size +1 −1"),
        "a memory is no file of the project"
    );
    shown.is_read("Plan 2/2");
    assert!(shown.reads("1 file +1 −1"), "that of the reply before");
    for part in [
        "time",
        "files",
        "wrote/size",
        "plan",
        "copy",
        "fork",
        "undo",
    ] {
        assert!(shown.has(&format!("{REPLY}/after/{part}")), "{part}");
    }
    assert!(!shown.has(&format!("{REPLY}/after/retry")), "it went well");
}

const MEMORY: &str = "C:\\Users\\me\\.claude\\projects\\C--studio\\memory";

/// Six memories opened, of which the reply wrote none.
fn opened() -> Vec<Value> {
    let one = |at: u64| {
        let more = with(done(1), json!({ "startMs": at * 1000 }));
        block(read(
            &format!("r{at}"),
            &format!("{MEMORY}\\note-{at}.md"),
            more,
        ))
    };
    (0..6).map(one).chain([answer("Read.")]).collect()
}

fn memory_at(of: &Value) -> frame::At {
    frame::At::of(
        "memory",
        format!("{REPLY}/{MEMORY}\\{}.md", of.as_str().unwrap()),
    )
}

/// What the side panel of the chat has open.
fn panel(shown: &mut Shown) -> (Tab, Option<frame::At>) {
    shown.cx.update(|_, cx| {
        let panel = cx.model().frame.read(cx).panel(CHAT, cx);
        (panel.tab, panel.at)
    })
}

#[gpui_kit::test]
fn a_reply_that_only_opened_memories_counts_them_in_its_line(cx: &mut TestAppContext) {
    let took = json!({ "durationMs": 65_000 });
    let mut shown = open(vec![asked("ask"), reply("complete", opened(), took)], cx);
    shown.is_read("6 memories read");
    assert!(!shown.has(&format!("{REPLY}/knew")), "nothing is named");
    shown.click(&format!("{REPLY}/after/read"));
    let at = frame::At::of("reply", REPLY);
    assert_eq!(panel(&mut shown), (Tab::Context, Some(at)));
}

#[gpui_kit::test]
fn the_skills_and_memories_it_used_stand_below_by_name(cx: &mut TestAppContext) {
    let skill = json!({ "category": "skill", "name": "Skill: draw", "startMs": 6_000 });
    let mut blocks = vec![block(call("s", with(done(1), skill)))];
    blocks.extend(opened());
    let edits = (0..6).map(|at| {
        let path = format!("{MEMORY}\\kept-{at}.md");
        edit(&format!("m{at}"), &path, ["-old", "+new"])
    });
    let list = edit("list", &format!("{MEMORY}\\MEMORY.md"), ["-a", "+b"]);
    let edits: Vec<Value> = edits.chain([list]).collect();
    let changes = json!({ "fileChanges": { "revision": 1, "edits": edits }, "durationMs": 65_000 });
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, changes)], cx);
    shown.is_read("draw");
    for at in 0..4 {
        shown.is_read(&format!("kept-{at} +1 −1"));
    }
    // The line says a few of them by name and how many more there are, and counts what was only read.
    shown.is_read("2 more");
    shown.is_read("6 memories read");
    assert!(!shown.reads("MEMORY.md"), "the list of them is none");
    // Each name leads to what it is of.
    let skill = frame::At::of("skill", format!("{REPLY}/draw"));
    for (part, at) in [
        ("skill/draw", skill),
        ("wrote/kept-1", memory_at(&json!("kept-1"))),
        ("read", frame::At::of("reply", REPLY)),
        ("wrote", frame::At::of("reply", REPLY)),
    ] {
        shown.click(&format!("{REPLY}/after/{part}"));
        assert_eq!(panel(&mut shown), (Tab::Context, Some(at)), "{part}");
        // What opens lies where the chat is.
        shown
            .cx
            .update(|_, cx| frame::show_in_panel(Tab::Context, None, cx));
        settle(shown.cx);
    }
}

#[gpui_kit::test]
fn a_reply_that_brought_only_the_list_up_to_date_names_that(cx: &mut TestAppContext) {
    let list = edit("list", &format!("{MEMORY}\\MEMORY.md"), ["-a", "+b"]);
    let changes = json!({ "fileChanges": { "revision": 1, "edits": [list] } });
    let mut shown = open(
        vec![
            asked("ask"),
            reply("complete", vec![answer("Done.")], changes),
        ],
        cx,
    );
    shown.is_read("MEMORY.md +1 −1");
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
