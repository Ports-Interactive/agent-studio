//! Work history and what calls returned: read from the computer that ran them as a call opens, once
//! (tests/tool-output.spec.ts, tests/work-history.spec.ts).
use super::*;
use crate::{
    testing::{focused, keys},
    text::links,
};
use std::cell::Cell;

const HISTORY: &str = "reply/work//history";

/// What a computer answers of a call it ran.
fn output(stdout: &str) -> Value {
    json!({ "truncated": false, "images": [], "imagesOmitted": 0,
        "stdout": { "text": stdout, "bytes": stdout.len(), "complete": true },
        "stderr": { "text": "", "bytes": 0, "complete": true } })
}

/// A command that ended, whose output its computer keeps.
fn ran(id: &str, revision: u64) -> Value {
    let kept = json!({ "status": "complete", "revision": revision,
        "output": { "lines": 2, "bytes": 30, "exitCode": 0 } });
    command(id, "git status --short", kept)
}

fn ended(cx: &mut TestAppContext) -> Shown<'_> {
    let blocks = vec![
        json!({ "type": "activity", "text": "I will read the source.",
            "progress": { "id": "plan", "revision": 1 } }),
        block(read("one", "C:\\studio\\app.ts", done(1))),
        block(ran("git", 1)),
        answer("The source is fine."),
    ];
    open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx)
}

#[gpui_kit::test]
fn work_history_opens_step_by_step_and_is_found_as_it_was_left(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    shown.app.answers("read_tool_output", |_| {
        Ok(output(" M src/app.ts\n?? new.ts"))
    });
    assert_eq!(shown.rows(), ["Work history"]);
    shown.click(HISTORY);
    assert_eq!(
        shown.rows(),
        [
            "Work history",
            "Read 1 file and ran 1 command",
            "Collapse Work history"
        ]
    );
    shown.click(&row("tools:one"));
    assert_eq!(
        shown.rows()[2..4],
        ["Read, app.ts, Completed", "git status --short, Completed"]
    );
    shown.click(&row("tool:git"));
    let open = [
        "Region Command",
        "Region Output",
        "2 lines",
        "Exit code 0",
        "?? new.ts",
    ];
    for part in open {
        assert!(shown.reads(part), "{part}");
    }
    // Another chat and back: all of it is as it was, and nothing is read again.
    shown.go("other");
    shown.go(CHAT);
    for part in open {
        assert!(shown.reads(part), "{part}");
    }
    assert_eq!(shown.app.asked("read_tool_output").len(), 1);
    // Its end closes it, and opening it again finds what was open in it.
    shown.click("reply/work//collapse");
    assert_eq!(shown.rows(), ["Work history"]);
    shown.click(HISTORY);
    assert!(shown.reads("Region Output"));
}

#[gpui_kit::test]
fn the_keyboard_comes_to_a_command_and_its_output_to_scroll_them(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    let long = "a line\n".repeat(200);
    shown
        .app
        .answers("read_tool_output", move |_| Ok(output(&long)));
    shown.click(HISTORY);
    shown.click(&row("tools:one"));
    shown.click(&row("tool:git"));
    let mut stops = Vec::new();
    for _ in 0..5 {
        keys("tab", shown.cx);
        let stop = focused(shown.cx).unwrap_or_default();
        stops.push(stop.rsplit('/').next().unwrap_or_default().to_owned());
    }
    assert_eq!(
        stops,
        ["copy-command", "command", "expand", "copy-output", "stdout"]
    );
    for region in ["Region Command text", "Region Output text"] {
        assert!(shown.reads(region), "{region}");
    }
}

#[gpui_kit::test]
fn a_result_is_read_once_its_call_ended_and_once_alone(cx: &mut TestAppContext) {
    let mut shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    let runs = command("git", "git status --short", json!({}));
    shown
        .app
        .answers("read_tool_output", |_| Ok(output(" M src/app.ts")));
    shown.says(vec![tool(runs)]);
    shown.click(&row("tool:git"));
    assert!(shown.reads("The output appears when the command finishes."));
    assert!(shown.app.asked("read_tool_output").is_empty());
    // It ends while it is open.
    shown.says(vec![tool(ran("git", 2))]);
    assert!(shown.reads(" M src/app.ts"));
    let asked = shown.app.asked("read_tool_output");
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&asked[0]["runId"], &asked[0]["toolId"]),
        (&json!(RUN), &json!("git"))
    );
    assert_eq!(asked[0]["connectionId"], "c1");
    // Closing it, opening it again and a later word of it ask nothing.
    shown.click(&row("tool:git"));
    shown.click(&row("tool:git"));
    shown.says(vec![tool(ran("git", 3))]);
    assert!(shown.reads(" M src/app.ts"));
    assert_eq!(shown.app.asked("read_tool_output").len(), 1);
}

#[gpui_kit::test]
fn a_result_that_cannot_be_read_says_why_and_is_asked_for_again(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    let gone = "This result was not kept on the computer that ran it.";
    shown
        .app
        .answers("read_tool_output", move |_| Err(gone.into()));
    shown.click(HISTORY);
    shown.click(&row("tools:one"));
    shown.click(&row("tool:git"));
    assert!(shown.reads(&format!("Alert {gone}")));
    shown
        .app
        .answers("read_tool_output", |_| Ok(output("found")));
    shown.click("reply/work//result:git/retry");
    assert!(shown.reads("found"));
    assert!(!shown.reads(gone));
}

/// Why a result could not be read may have passed by the time its call is opened again, or its chat
/// shows again.
#[gpui_kit::test]
fn a_result_that_failed_is_asked_for_as_its_call_opens_again(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    shown
        .app
        .answers("read_tool_output", |_| Err("Computer offline.".into()));
    shown.click(HISTORY);
    shown.click(&row("tools:one"));
    shown.click(&row("tool:git"));
    assert!(shown.reads("Alert Computer offline."));
    shown.click(&row("tool:git"));
    shown.click(&row("tool:git"));
    assert_eq!(shown.app.asked("read_tool_output").len(), 2);
    assert!(shown.reads("Alert Computer offline."));
    shown
        .app
        .answers("read_tool_output", |_| Ok(output("found")));
    shown.go("other");
    shown.go(CHAT);
    assert!(shown.reads("found"));
    assert_eq!(shown.app.asked("read_tool_output").len(), 3);
}

#[gpui_kit::test]
fn a_source_that_cannot_be_opened_is_told_under_the_work_until_one_is(cx: &mut TestAppContext) {
    let found = json!([{ "title": "GPUI", "url": "https://gpui.rs/" },
        { "title": "Its login", "url": "https://user:secret@gpui.rs/" }]);
    let search = json!({ "category": "search", "name": "Web search", "query": "gpui",
        "status": "complete", "sources": found });
    let blocks = vec![block(call("web", search)), answer("Found it.")];
    let mut shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    let (pages, fails): (Rc<RefCell<Vec<String>>>, _) = (Rc::default(), Rc::new(Cell::new(true)));
    let (opened, failing) = (pages.clone(), fails.clone());
    let opener = links::Opener(Rc::new(move |page: &str| {
        opened.borrow_mut().push(page.to_owned());
        match failing.get() {
            true => Err("No browser.".to_owned()),
            false => Ok(()),
        }
    }));
    shown.cx.update(|_, cx| cx.set_global(opener));
    shown.click(HISTORY);
    shown.click(&row("tools:web"));
    shown.click(&row("tool:web"));
    // An address with a login in it is not offered.
    assert!(shown.reads("Link GPUI") && !shown.reads("Its login"));
    let told = "Alert Could not open this source.";
    assert!(!shown.reads(told));
    shown.click("reply/work//tool:web/source-0");
    assert_eq!(*pages.borrow(), ["https://gpui.rs/"]);
    assert!(shown.reads(told));
    // Closed Work history still tells it.
    shown.click("reply/work//collapse");
    assert!(shown.reads(told));
    shown.click(HISTORY);
    fails.set(false);
    shown.click("reply/work//tool:web/source-0");
    assert!(!shown.reads(told));
}

#[gpui_kit::test]
fn a_long_result_unrolls_and_a_shortened_one_is_read_whole(cx: &mut TestAppContext) {
    let mut shown = ended(cx);
    let lines: Vec<String> = (0..80).map(|at| format!("line {at}")).collect();
    let text = lines.join("\n");
    shown.app.answers("read_tool_output", move |asked| {
        let mut output = output(&text);
        output["stdout"]["complete"] = json!(asked["full"] == true);
        output["stdout"]["bytes"] = json!(20_000_000);
        Ok(output)
    });
    shown.click(HISTORY);
    shown.click(&row("tools:one"));
    shown.click(&row("tool:git"));
    let panel = |shown: &mut Shown| {
        let panel = place("reply/work//result:git/panel", shown.cx);
        panel.map_or(0., |panel| panel.size.height.as_f32())
    };
    let short = panel(&mut shown);
    shown.click("reply/work//result:git/expand");
    let place = panel(&mut shown);
    assert!(place == 0. || place > short * 2., "{place} after {short}");
    shown.go("other");
    shown.go(CHAT);
    let lines = shown.lines();
    let whole = "Label Showing the first and last part of 19 MB.";
    assert!(lines.iter().any(|line| line == whole), "{lines:#?}");
    let asked = shown.app.asked("read_tool_output");
    assert_eq!(asked.len(), 1);
    assert_ne!(asked[0]["full"], true);
}

/// What a reader opens or closes stays under their pointer while the reply runs: what the call returned
/// is read first, and comes after the press; and what closes near the end leaves blank space below it.
#[gpui_kit::test]
fn a_call_opens_and_closes_where_it_is(cx: &mut TestAppContext) {
    let mut shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    let tall = |high: Pixels, shown: &mut Shown<'_>| {
        shown.cx.simulate_resize(size(px(900.), high));
        settle(shown.cx);
    };
    // All of the chat fits its view.
    tall(px(900.), &mut shown);
    shown.app.holds("read_tool_output");
    let ended = || json!({ "status": "complete", "output": { "lines": 60, "bytes": 420 } });
    shown.says(vec![
        tool(read("app", "C:\\studio\\app.ts", ended())),
        tool(read("menu", "C:\\studio\\menu.ts", ended())),
        comment("found", "The menu closes too early."),
        tool(command("git", "git status --short", json!({}))),
    ]);
    shown.click(&row("tools:app"));
    let at = |shown: &mut Shown<'_>| place(&row("tool:menu"), shown.cx).map(|row| row.top());
    let before = at(&mut shown);
    assert!(before.is_some(), "it is in sight");
    shown.click(&row("tool:menu"));
    assert!(shown.reads("Loading output…"));
    assert_eq!(at(&mut shown), before, "while it is read");
    let lines = "a line\n".repeat(60);
    shown.app.release("read_tool_output", Ok(output(&lines)));
    settle(shown.cx);
    assert!(!shown.reads("Loading output…"));
    assert_eq!(at(&mut shown), before, "once it is there");
    shown.says(vec![comment("on", "It goes on below, line after line.")]);
    assert_eq!(at(&mut shown), before, "as the reply goes on");
    shown.click(&row("tool:menu"));
    assert_eq!(at(&mut shown), before, "closed");
    // A chat 40 pixels longer than its view, which shows its end.
    let view = place("messages", shown.cx).unwrap().bottom();
    let parts = testing::places(&format!("{REPLY}/"), shown.cx);
    let last = parts.iter().map(|(_, place)| place.bottom()).max();
    tall(px(900.) - (view - last.unwrap()) - px(40.), &mut shown);
    let higher = at(&mut shown);
    assert!(higher < before, "{higher:?} above {before:?}");
    for step in ["opened", "closed", "opened again", "and closed"] {
        shown.click(&row("tool:menu"));
        assert_eq!(at(&mut shown), higher, "{step}");
    }
}

/// Each edit changes what the rows of calls are drawn from; only their reader opens and closes them.
#[gpui_kit::test]
fn what_a_reader_opened_stays_as_the_reply_goes_on(cx: &mut TestAppContext) {
    let mut shown = open(vec![asked("ask"), reply("running", vec![], json!({}))], cx);
    let facts = json!({ "status": "complete", "facts": [{ "label": "Lines read", "value": "8" }] });
    shown.says(vec![
        tool(read("app", "C:\\studio\\app.ts", facts.clone())),
        tool(read("menu", "C:\\studio\\menu.ts", facts)),
        comment("found", "The menu closes too early."),
    ]);
    shown.click(&row("tools:app"));
    shown.click(&row("tool:app"));
    assert!(shown.reads("Lines read"));
    let edits = |count: usize| {
        let edits: Vec<Value> = (0..count)
            .map(|at| {
                json!({ "id": format!("edit-{at}"), "files": [{ "path": format!("C:\\studio\\{at}.ts"),
                    "kind": "modified", "hunks": [{ "oldStart": 1, "oldLines": 1, "newStart": 1,
                        "newLines": 1, "lines": ["-a", "+b"] }] }] })
            })
            .collect();
        json!({ "kind": "filechanges", "fileChanges": { "revision": count, "edits": edits } })
    };
    for at in 0..3 {
        let edit = json!({ "name": "Edit", "operation": "edit", "status": "complete",
            "path": format!("C:\\studio\\{at}.ts") });
        shown.says(vec![tool(call(&format!("edit-{at}"), edit)), edits(at + 1)]);
        assert!(shown.reads("Lines read"), "after {at}");
    }
    let last = shown.rows().pop().unwrap();
    assert_eq!(last, "Edited 2.ts Completed");
    // Its diff shows once it is opened, by its own edit.
    shown.click(&row("tool:edit-2"));
    assert!(shown.reads("Region Diff for 2.ts"));
    shown.click(&row("tool:app"));
    assert!(!shown.reads("Lines read"));
}

/// What a sub-agent said and did, as the panel beside the chat shows it, with its calls in groups that
/// open as those of a reply do.
#[gpui_kit::test]
fn a_sub_agent_s_conversation_reads_as_a_reply_s_work(cx: &mut TestAppContext) {
    let agents = json!({ "category": "agent", "name": "Sub-agents", "status": "complete", "agents": [
        { "id": "reader", "name": "Read the docs", "status": "complete", "result": "All is well.",
            "messages": [{ "id": "m1", "text": "I will read them.", "complete": true, "after": 0 }] },
    ] });
    let child = |more| with(json!({ "parentId": "reader", "status": "complete" }), more);
    let blocks = vec![
        block(call("agents", agents)),
        block(read("one", "C:\\studio\\one.md", child(json!({})))),
        block(read("two", "C:\\studio\\two.md", child(json!({})))),
        answer("Done."),
    ];
    let shown = open(vec![asked("ask"), reply("complete", blocks, json!({}))], cx);
    let of = shown.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        let chat = workspace.update(cx, |workspace, cx| workspace.hold(CHAT, cx));
        crate::chat::Of {
            chat: chat.expect("the chat is there"),
            chat_id: CHAT.into(),
            message: REPLY.into(),
            last: true,
            read_only: false,
        }
    });
    let agent = gpui_kit::SharedString::from("reader");
    let (_, cx) = stage(&mut shown.cx.cx, move |window, cx| {
        let pieces = crate::work::conversation(&of, &agent, cx);
        let pieces = pieces.iter().map(|piece| (piece.draw)(window, cx));
        let pieces: Vec<_> = pieces.collect();
        div().flex().flex_col().children(pieces).into_any_element()
    });
    settle(cx);
    let buttons = |cx: &mut VisualTestContext| -> Vec<String> {
        let lines = testing::reads(cx);
        let buttons = lines.iter().filter_map(|line| line.strip_prefix("Button "));
        buttons.map(str::to_owned).collect()
    };
    assert_eq!(buttons(cx), ["Read 2 files"]);
    click("reply/work/agent/reader/tools:one/row", cx);
    assert_eq!(
        buttons(cx),
        [
            "Read 2 files",
            "Read, one.md, Completed",
            "Read, two.md, Completed"
        ]
    );
}
