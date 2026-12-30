//! What the chat does and has done: its instruments, what it started, its time, its changes.
use super::*;
use crate::{
    panel::when,
    testing::{described, presses_aloud, told_now, wheel},
};

fn agents() -> Value {
    json!([
        { "id": "gaps", "name": "Gaps in the wind", "status": "complete", "model": "haiku",
            "task": "Find the harbours without wind.", "startMs": 1000, "elapsedMs": 46_000,
            "result": "**Two** harbours have no wind at night." },
        { "id": "phone", "name": "The page on a phone", "status": "error",
            "task": "Take pictures.", "startMs": 1000, "elapsedMs": 20_000 },
    ])
}

fn holder(agents: Value, status: &str) -> Value {
    json!({ "type": "activity", "text": "Sub-agents", "tool": {
        "id": "claude:agents", "name": "Sub-agents", "category": "agent", "revision": 1,
        "status": status, "agents": agents } })
}

/// The lines of a file from its first on, those of one that is new after none.
fn hunk(lines: &[&str]) -> Value {
    let count = |sign: char| lines.iter().filter(|line| !line.starts_with(sign)).count();
    json!({ "oldStart": count('+').min(1), "oldLines": count('+'), "newStart": 1,
        "newLines": count('-'), "lines": lines })
}

fn edits(files: &[(&str, &str, &[&str])]) -> Value {
    let files: Vec<Value> = files
        .iter()
        .map(|(path, kind, lines)| {
            json!({ "path": format!("{FOLDER}\\{path}"), "kind": kind, "hunks": [hunk(lines)] })
        })
        .collect();
    json!({ "revision": 1, "edits": [{ "id": "edit", "files": files }] })
}

/// Two replies, each with what it changed, the last with a plan and the sub-agents it ran.
fn worked() -> Value {
    json!([
        reply(
            "one",
            json!({
                "createdAt": "2026-12-22T12:00:00.000Z", "durationMs": 120_000,
                "fileChanges": edits(&[("src\\tide.ts", "modified", &[" a", "-b", "+c"])]),
                "usage": { "revision": 1, "scope": "reply", "costUsd": 1.5, "costFrom": 0,
                    "input": 90_000, "contextInput": 40_000,
                    "contextWindow": 200_000 },
                "timeSpent": { "version": 1, "revision": 1, "runId": "run-one",
                    "spent": { "thinking": 80_000, "commands": 40_000 } },
            })
        ),
        reply(
            "two",
            json!({
                "blocks": [holder(agents(), "complete"), { "type": "markdown", "text": "Done." }],
                "plan": { "revision": 1, "steps": [
                    { "id": "1", "title": "Draw the wind", "status": "complete" },
                    { "id": "2", "title": "Mend the tests", "status": "pending" },
                ] },
                "fileChanges": edits(&[
                    ("src\\wind.ts", "added", &["+one", "+two"]),
                    ("readme.md", "modified", &[" x", "+y"]),
                ]),
                "usage": { "revision": 1, "scope": "reply", "costUsd": 0.5, "costFrom": 0,
                    "input": 90_000, "contextInput": 100_000,
                    "contextWindow": 200_000 },
                "timeSpent": { "version": 1, "revision": 1, "runId": "run-two",
                    "spent": { "thinking": 30_000, "commands": 30_000 },
                    "timeline": { "kinds": ["thinking", "commands"], "runs": [0, 30_000, 1, 30_000] } },
            })
        ),
    ])
}

#[gpui_kit::test]
fn its_instruments_sum_the_chat_up_and_lead_on(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    for text in [
        "50%",
        "100K of 200K",
        "3m",
        "$2.00",
        "+4",
        "3 files",
        "Draw the wind",
    ] {
        desk.is_seen(text);
    }
    desk.is_told("the work of a chat");
    desk.click("tile/time");
    desk.is_seen("This chat");
    desk.is_told("tile/time");
    desk.click("panel/back");
    // What fills its context has a tab of its own.
    desk.click("tile/context");
    assert_eq!(desk.at(), (Tab::Context, None));
    desk.is_seen("Compact now");
    desk.is_told("tile/context");
    desk.click("tab/Work");
    desk.click("tile/changes");
    assert_eq!(desk.at(), (Tab::Changes, None));
    // The tabs say how much they hold.
    desk.is_read("Changes 3");
}

/// What goes on in the chat, and in every other, has the panel made again, of which only what shows otherwise is drawn.
#[gpui_kit::test]
fn what_changes_draws_its_own_part_of_the_panel_alone(cx: &mut TestAppContext) {
    let mut replies = worked();
    let runs = json!({ "createdAt": "2026-12-22T14:59:30.000Z", "status": "running",
        "durationMs": null, "blocks": [] });
    replies.as_array_mut().unwrap().push(reply("three", runs));
    let desk = open(replies, cx);
    let cx = desk.cx;
    let drew = |change: fn(&mut App), cx: &mut VisualTestContext| {
        crate::ui::drawn();
        cx.update(|_, cx| change(cx));
        cx.run_until_parked();
        let drew = crate::ui::drawn();
        assert!(drew.contains_key("panel"), "{drew:?}");
        drew.get("panel/part").copied().unwrap_or(0)
    };
    let news = |cx: &mut App| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |_, cx| cx.notify());
    };
    assert_eq!(drew(news, cx), 0);
    let second = |cx: &mut App| {
        let clock = cx.model().clock.clone();
        clock.update(cx, |clock, cx| clock.put(NOW + 1000, cx));
    };
    let parts = drew(second, cx);
    assert!(
        (1..3).contains(&parts),
        "what it does now, and its time: {parts}"
    );
    settle(cx);
}

/// Older chats name what they changed without its lines: their number says so, where +0 said that nothing came.
#[test]
fn changed_files_without_counted_lines_are_told_by_their_number() {
    let named = |files: &[&str]| {
        let changed = edits(
            &files
                .iter()
                .map(|file| (*file, "modified", &[][..]))
                .collect::<Vec<_>>(),
        );
        json!([reply("one", json!({ "fileChanges": changed }))])
    };
    for (files, told) in [
        (&["index.html"][..], "Changes 1 file"),
        (&["index.html", "app.js"], "Changes 2 files"),
    ] {
        open(named(files), &mut TestAppContext::single()).is_read(told);
    }
}

/// What it started stands in two lists, of which each opens.
#[gpui_kit::test]
fn a_sub_agent_opens_from_what_the_chat_started(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.is_seen("Finished");
    // The first words of what it found, without its marks.
    desk.is_seen("Gaps in the wind, Two harbours have no wind at night., 9 min");
    desk.is_seen("The page on a phone, Failed, 10 min");
    desk.click("crew/agent:gaps");
    let place = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    let (chat, id) = ("first".into(), "gaps".into());
    assert_eq!(place, Place::Agent { chat, id });
    // The panel stays its chat's, and marks the one that shows.
    desk.is_seen("Gaps in the wind, Two harbours have no wind at night., 9 min");
    desk.is_told("the work of the chat of a sub-agent that shows");
}

/// A command left running is ended alone.
#[gpui_kit::test]
fn one_thing_that_goes_on_is_ended_alone(cx: &mut TestAppContext) {
    let serves = json!({ "type": "activity", "text": "", "tool": {
        "id": "claude:serve", "name": "Bash", "category": "tool", "revision": 1, "status": "running",
        "background": true, "detail": "Preview server", "startMs": 0, "elapsedMs": 4000 } });
    let running = reply(
        "one",
        json!({ "status": "running", "durationMs": null,
        "blocks": [serves] }),
    );
    let mut desk = open(json!([running]), cx);
    let asked = |desk: &Desk| -> Vec<Value> {
        let all = desk.staged.asked("stop_background_work").into_iter();
        all.map(|asked| asked["id"].clone()).collect()
    };
    let ended = |_: &Value| Err("It no longer runs.".to_owned());
    desk.staged.answers("stop_background_work", ended);
    desk.is_seen("Preview server");
    desk.click("aside/claude:serve/stop");
    assert_eq!(asked(&desk), ["claude:serve"]);
    assert_eq!(told_now(desk.cx).as_deref(), Some("It no longer runs."));
}

/// A workflow of Claude Code's own stands among them, and opens with its phases and agents.
#[gpui_kit::test]
fn a_workflow_of_claude_codes_opens_from_the_work(cx: &mut TestAppContext) {
    let agent = |index: u64, phase: u64, status: &str, result: &str| {
        json!({ "index": index, "id": format!("a{index}"), "label": format!("Finder {index}"),
            "phaseIndex": phase, "model": "haiku", "status": status, "tokens": 1200,
            "durationMs": 9000, "result": result })
    };
    let run = json!({ "id": "w1", "taskId": "t", "runId": "r", "name": "Review the changes",
        "status": "complete", "description": "Looks at each file.", "scriptPath": "C:/flow.js",
        "error": "", "phases": [{ "index": 1, "title": "Find" }, { "index": 2, "title": "Check" }],
        "agents": [agent(1, 1, "complete", "Two **findings**."), agent(2, 2, "error", "")],
        "tokens": 2400, "durationMs": 20_000 });
    let flows = json!({ "revision": 1, "runs": [run] });
    let mut desk = open(
        json!([reply("one", json!({ "nativeWorkflows": flows }))]),
        cx,
    );
    desk.is_seen("Review the changes, Complete, 1 of 2 agents, 10 min");
    desk.click("crew/native:one:w1");
    assert_eq!(desk.at(), (Tab::Work, Some(At::of("native", "one/w1"))));
    for text in [
        "Looks at each file.",
        "Find",
        "Check",
        "Finder 2, Failed",
        "C:/flow.js",
    ] {
        desk.is_seen(text);
    }
    desk.click("native/1");
    desk.is_seen("findings");
    desk.is_told("a workflow with an agent open");
}

/// Many of them show a few until all are asked for, and then they can be searched.
#[gpui_kit::test]
fn what_finished_is_found_among_many(cx: &mut TestAppContext) {
    let many: Vec<Value> = (0..9)
        .map(|at| {
            json!({ "id": format!("a{at}"), "name": format!("Helper {at}"), "status": "complete",
                "startMs": at * 1000, "elapsedMs": 2000, "result": format!("Found {at}.") })
        })
        .collect();
    let messages = json!([reply(
        "one",
        json!({ "blocks": [holder(many.into(), "complete")] })
    )]);
    let mut desk = open(messages, cx);
    let shown = |desk: &mut Desk| {
        (0..9)
            .filter(|at| desk.is_shown(&format!("crew/agent:a{at}")))
            .count()
    };
    assert_eq!(shown(&mut desk), 4);
    desk.is_seen("Show 5 more");
    desk.click("crew/more");
    assert_eq!(shown(&mut desk), 9);
    keys("tab", desk.cx);
    let finds = place("crew/find", desk.cx).expect("they can be searched");
    desk.cx.simulate_click(finds.center(), Modifiers::default());
    desk.cx.simulate_input("found 7");
    settle(desk.cx);
    assert_eq!(shown(&mut desk), 1);
    desk.cx.simulate_input("0");
    settle(desk.cx);
    desk.is_seen("Nothing found.");
    desk.click("crew/more");
    assert_eq!(shown(&mut desk), 4);
}

/// The changes of the last reply, those of another one, and of all of the chat.
#[gpui_kit::test]
fn what_changed_is_of_one_reply_or_of_the_chat(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.click("tab/Changes");
    assert!(desk.is_shown("file/src/wind.ts") && desk.is_shown("file/readme.md"));
    assert!(!desk.is_shown("file/src/tide.ts"));
    // The first of them shows its lines, the others once they are asked for.
    desk.is_seen("+2");
    desk.is_seen("readme.md:  x\n+y");
    desk.click("file/src/wind.ts");
    desk.is_seen("wind.ts: ");
    desk.is_told("two files with their lines");
    desk.click("tab/Whole chat");
    assert!(desk.is_shown("file/src/tide.ts"));
    desk.click("tab/This reply");
    assert!(!desk.is_shown("file/src/tide.ts"));
    // The foot of an earlier reply leads to its own.
    desk.cx.update(|_, cx| {
        let at = At::of("reply", "one");
        crate::frame::show_in_panel(Tab::Changes, Some(at), cx);
    });
    settle(desk.cx);
    assert!(desk.is_shown("file/src/tide.ts") && !desk.is_shown("file/src/wind.ts"));
    desk.click("tab/Whole chat");
    assert!(desk.is_shown("file/src/tide.ts") && desk.is_shown("file/src/wind.ts"));
}

/// A file whose edits are undone is told so, counts for nothing, and is there to open no more.
#[gpui_kit::test]
fn undone_files_are_told_and_counted_apart(cx: &mut TestAppContext) {
    let mut messages = worked();
    messages[1]["undoneEdits"] = json!({ "revision": 1, "files": ["src\\wind.ts"] });
    let mut desk = open(messages, cx);
    desk.is_seen("+2");
    desk.click("tab/Changes");
    let told = |desk: &mut Desk, file: &str| {
        let read = crate::testing::reads(desk.cx);
        let lines = read
            .into_iter()
            .filter(|line| line.contains(&format!("Button {file}")));
        lines.collect::<Vec<_>>()
    };
    assert_eq!(
        told(&mut desk, "wind.ts"),
        ["Button wind.ts, New, Undone, +2"]
    );
    assert_eq!(told(&mut desk, "readme.md"), ["Button readme.md, +1"]);
    assert!(desk.is_shown("file/readme.md/whole") && !desk.is_shown("file/src/wind.ts/whole"));
    desk.is_seen("+1");
    assert!(desk.is_shown("changes/undo"));
    desk.click("tab/Whole chat");
    assert_eq!(
        told(&mut desk, "wind.ts"),
        ["Button wind.ts, New, Undone, +2"]
    );
    assert!(desk.is_shown("file/src/tide.ts/whole"));
}

#[gpui_kit::test]
fn edits_are_undone_and_a_pull_request_asked_for(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.click("tab/Changes");
    desk.click("changes/undo");
    let asks = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).over().count());
    assert_eq!(asks, 1, "it asks before anything is undone");
    keys("escape", desk.cx);
    desk.click("changes/pull");
    desk.cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held("first").unwrap();
        let chat = chat.read(cx);
        let asked = chat
            .messages
            .iter()
            .rev()
            .find(|message| !message.is_reply())
            .unwrap();
        assert_eq!(asked.text(), "Open a pull request with these changes.");
    });
    // Neither can be done while a reply runs.
    let undo = place("changes/undo", desk.cx);
    if undo.is_some() {
        assert!(
            crate::testing::disabled(desk.cx)
                .iter()
                .any(|line| line.ends_with("Undo edits"))
        );
    }
}

/// What a chat that a workflow's run started changed is there to be read, and not to be undone.
#[gpui_kit::test]
fn what_a_run_started_changed_is_read_and_not_undone(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.click("tab/Changes");
    assert!(desk.is_shown("changes/undo") && desk.is_shown("changes/pull"));
    desk.is_of_a_run("first");
    assert!(!desk.is_shown("changes/undo") && !desk.is_shown("changes/pull"));
    assert!(desk.is_shown("file/src/wind.ts") && desk.is_shown("file/src/wind.ts/whole"));
}

/// A file whole, with what the chat changed in it, and the map of the project.
#[gpui_kit::test]
fn a_file_opens_whole_from_its_lines_and_from_the_map(cx: &mut TestAppContext) {
    let chats = vec![chat("first", "First", worked())];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let answers = |staged: &Staged| {
        staged.answers("read_project", |asked| {
            Ok(match asked["request"]["op"].as_str() {
                Some("list") => json!([["src/wind.ts", 40], ["src/tide.ts", 20], ["readme.md", 9]]),
                _ => json!(
                    (0..60)
                        .map(|at| format!("line {at}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
            })
        });
    };
    let mut desk = open_with(workspace(chats, json!({})), "first", answers, nothing, cx);
    desk.click("tab/Changes");
    desk.click("file/src/wind.ts/whole");
    assert_eq!(
        desk.at(),
        (Tab::Changes, Some(At::of("file", "src/wind.ts")))
    );
    let asked = desk.asked("read_project");
    assert_eq!(
        asked["request"],
        json!({ "op": "read", "path": FOLDER, "file": "src/wind.ts" })
    );
    desk.is_seen("60 lines");
    desk.is_told("a whole file");
    desk.click("panel/back");
    desk.click("changes/map");
    desk.is_told("the map");
    desk.click("map/src/tide.ts");
    assert_eq!(
        desk.at(),
        (Tab::Changes, Some(At::of("file", "src/tide.ts")))
    );
    desk.click("panel/back");
    desk.click("tab/List");
    assert!(desk.is_shown("file/src/wind.ts"));
}

/// The time of the chat and of its last reply, from which one goes to those before.
#[gpui_kit::test]
fn the_time_of_a_reply_leads_to_the_ones_beside_it(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.click("tile/time");
    desk.is_seen("Reply 2 of 2");
    desk.click("time/Before");
    desk.is_seen("Reply 1 of 2");
    // The foot of a reply shows its own.
    desk.cx.update(|_, cx| {
        let at = At::of("time", "two");
        crate::frame::show_in_panel(Tab::Work, Some(at), cx);
    });
    settle(desk.cx);
    desk.is_seen("Reply 2 of 2");
    desk.click("time/copy");
    let copied = desk
        .cx
        .read_from_clipboard()
        .and_then(|own| own.text())
        .unwrap_or_default();
    assert!(copied.contains("First"), "{copied}");
    desk.click("time/all-chats");
    let place = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Usage);
}

/// It opens at the last reply, which one that only compacted the chat is not. That stands after it, with its own time.
#[gpui_kit::test]
fn the_time_of_a_compacted_chat_opens_at_the_reply_before_that(cx: &mut TestAppContext) {
    let compacts = |id: &str| {
        let compaction =
            json!({ "id": "k", "revision": 1, "status": "complete", "trigger": "manual" });
        let more = json!({ "compact": true, "idleCompact": true, "durationMs": 76_000,
            "blocks": [], "compactions": [compaction] });
        reply(id, more)
    };
    let mut messages = worked();
    messages.as_array_mut().unwrap().push(compacts("compacts"));
    let mut desk = open(messages, cx);
    desk.click("tile/time");
    desk.is_seen("Reply 2 of 3");
    desk.is_seen("1m 00s in all");
    desk.click("time/Next");
    desk.is_seen("Reply 3 of 3");
    desk.is_seen("1m 16s in all");
    desk.click("time/Before");
    desk.is_seen("Reply 2 of 3");
    // One that is asked for shows.
    desk.cx.update(|_, cx| {
        let at = At::of("time", "compacts");
        crate::frame::show_in_panel(Tab::Work, Some(at), cx);
    });
    settle(desk.cx);
    desk.is_seen("Reply 3 of 3");
    // Where there is no other, its is what there is.
    let mut desk = open(json!([compacts("alone")]), cx);
    desk.click("tile/time");
    desk.is_seen("Reply 1 of 1");
    desk.is_seen("1m 16s in all");
}

/// What Codex's replies cost is worked out from their credits, as the report of costs has it, and a chat
/// that nothing is known of says nothing.
#[gpui_kit::test]
fn the_cost_of_a_codex_chat_comes_of_its_credits(cx: &mut TestAppContext) {
    let settings = json!({ "provider": "codex", "model": "gpt-6.3-astra", "connectionId": "own",
        "reasoning": "", "instructions": "" });
    let of = |usage: Value| {
        let own = json!({ "settings": settings.clone(), "usage": usage });
        let mut own = chat("first", "First", json!([reply("one", own)]));
        own["settings"] = settings.clone();
        workspace(vec![own], json!({}))
    };
    let costs = |desk: &mut Desk| {
        let seen = desk.sees();
        seen.into_iter()
            .filter(|line| line.contains('$'))
            .collect::<Vec<_>>()
    };
    let nothing = || -> Rc<Main> { Rc::new(|_, _, _| Vec::new()) };
    let spent = of(json!({ "scope": "reply", "replyCredits": 50 }));
    let mut desk = open_with(spent, "first", |_| {}, nothing(), cx);
    desk.is_seen("~$2.00");
    desk.click("tile/time");
    desk.is_told("where its time went");
    let told = costs(&mut desk);
    assert!(told.iter().all(|line| line.contains("~$2.00")), "{told:#?}");
    let mut desk = open_with(of(json!({})), "first", |_| {}, nothing(), cx);
    assert_eq!(costs(&mut desk), Vec::<String>::new());
}

/// A tab comes back where it was scrolled to, and another begins at its own top.
#[gpui_kit::test]
fn each_tab_keeps_its_place(cx: &mut TestAppContext) {
    let files: Vec<(String, Vec<String>)> = (0..60)
        .map(|at| (format!("src\\part-{at}.ts"), vec![format!("+line {at}")]))
        .collect();
    let files: Vec<Value> = files
        .iter()
        .map(|(path, lines)| {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            json!({ "path": format!("{FOLDER}\\{path}"), "kind": "added",
                "hunks": [hunk(&lines)] })
        })
        .collect();
    let changes = json!({ "revision": 1, "edits": [{ "id": "edit", "files": files }] });
    let mut desk = open(json!([reply("one", json!({ "fileChanges": changes }))]), cx);
    desk.click("tab/Changes");
    let top = |desk: &mut Desk| place("file/src/part-0.ts", desk.cx).map(|own| own.top());
    let before = top(&mut desk).unwrap();
    wheel("panel/in", 300., desk.cx);
    let left = top(&mut desk).unwrap();
    assert!(left < before);
    desk.click("tab/Work");
    desk.click("tab/Changes");
    assert_eq!(top(&mut desk), Some(left));
    desk.goes_to("second");
    desk.goes_to("first");
    assert_eq!(top(&mut desk), Some(left));
}

/// Three replies of a chat, each to a question, the first with a plan its agent explained, which left a
/// step undone, and with the time of its steps and of its notes.
fn planned() -> Value {
    let asks = |id: &str, text: &str| {
        json!({ "id": id, "role": "user", "status": "complete",
            "createdAt": "2026-12-22T11:00:00.000Z",
            "blocks": [{ "type": "markdown", "text": text }] })
    };
    let note = |id: &str, text: &str| json!({ "type": "activity", "text": text, "progress": { "id": id, "revision": 1 } });
    json!([
        asks("a", "**Draw** the wind\n\nUnder the tide."),
        reply(
            "one",
            json!({
                "createdAt": "2026-12-22T12:00:00.000Z", "durationMs": 120_000,
                "blocks": [note("n1", "First the wind."), note("n2", "Then the tests."),
                    { "type": "markdown", "text": "Done." }],
                "plan": { "revision": 1, "explanation": "The wind comes first.", "steps": [
                    { "id": "1", "title": "Draw the wind", "status": "complete" },
                    { "id": "2", "title": "Mend the tests", "status": "running" },
                    { "id": "3", "title": "Show it", "status": "error" },
                ] },
                "timeSpent": { "version": 1, "revision": 1, "runId": "run-one",
                    "spent": { "thinking": 80_000, "commands": 40_000 },
                    "timeline": { "kinds": ["thinking", "commands"], "runs": [0, 80_000, 1, 40_000] },
                    "steps": [{ "at": 0, "title": "Draw the wind" }, { "at": 70_000, "title": "Mend the tests" }],
                    "notes": [{ "at": 0, "id": "n1" }, { "at": 50_000, "id": "n2" }] },
            })
        ),
        asks("b", "And the map?"),
        reply("two", json!({ "durationMs": 60_000 })),
        asks("c", "Thanks."),
        reply("three", json!({ "durationMs": 30_000 })),
    ])
}

fn copied(desk: &mut Desk) -> String {
    let copied = desk.cx.read_from_clipboard();
    copied.and_then(|own| own.text()).unwrap_or_default()
}

/// The foot of a reply shows its own plan, however old it is, with how its steps came out and what its
/// agent wrote of it.
#[gpui_kit::test]
fn an_older_reply_shows_its_own_plan(cx: &mut TestAppContext) {
    let mut desk = open(planned(), cx);
    // The last two replies have none.
    let tells = |desk: &mut Desk, text: &str| desk.sees().iter().any(|own| own.contains(text));
    assert!(!tells(&mut desk, "Mend the tests"));
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Work, Some(At::of("plan", "one")), cx);
    });
    settle(desk.cx);
    desk.is_seen("The wind comes first.");
    for step in ["Draw the wind", "Not confirmed complete", "Failed"] {
        desk.is_seen(step);
    }
    // What its mark tells is told aloud too.
    desk.is_read("Draw the wind, Complete");
    desk.is_told("the plan of a reply");
    desk.click("panel/back");
    assert_eq!(desk.at(), (Tab::Work, None));
}

/// Every reply is there to choose from, by what was asked, and each can be copied by itself.
#[gpui_kit::test]
fn the_replies_of_a_chat_are_listed_by_their_time(cx: &mut TestAppContext) {
    let mut desk = open(planned(), cx);
    desk.click("tile/time");
    desk.is_seen("Reply 3 of 3");
    desk.click("time/Before");
    desk.is_seen("The chat up to here: 3m 00s");
    desk.click("time/replies");
    desk.is_read("Draw the wind, 2m 00s");
    desk.is_read("And the map?, 1m 00s");
    desk.is_told("the replies to choose from");
    desk.click("time/reply/one");
    desk.is_seen("Reply 1 of 3");
    assert!(!desk.is_shown("time/reply/two"), "the list is closed again");
    // Of the first reply that is no more than the reply itself.
    assert!(!desk.sees().iter().any(|text| text.contains("up to here")));
    desk.click("time/copy-reply");
    let own = copied(&mut desk);
    assert!(own.contains("This reply, 2m 0s"), "{own}");
    let others = own.contains("And the map?");
    assert!(own.contains("Mend the tests") && !others, "{own}");
}

/// Of a reply with a plan the time is told by its steps, or by what was said on the way.
#[gpui_kit::test]
fn the_steps_of_a_reply_are_told_by_its_plan_or_its_notes(cx: &mut TestAppContext) {
    let mut desk = open(planned(), cx);
    desk.cx.update(|_, cx| {
        crate::frame::show_in_panel(Tab::Work, Some(At::of("time", "one")), cx);
    });
    settle(desk.cx);
    desk.click("time/more/reply");
    desk.click("tab/Notes");
    desk.is_seen("First the wind.");
    desk.is_told("the notes of a reply");
    desk.click("tab/Plan");
    let notes = desk
        .sees()
        .iter()
        .any(|text| text.contains("First the wind."));
    assert!(!notes);
}

/// A call of a reply that is about a message: one its agent sent to `with`, or one that came from there while it
/// worked, whose record had no time up to 2.0.3.
fn mailed(id: &str, operation: &str, with: &str, text: &str, more: Value) -> Value {
    let mut tool = json!({ "id": id, "name": "Message", "category": "tool", "revision": 1,
        "status": "complete", "operation": operation, "detail": with,
        "facts": [{ "label": "Message", "value": text }] });
    let more = more.as_object().cloned().unwrap_or_default();
    tool.as_object_mut().unwrap().extend(more);
    json!({ "type": "activity", "text": "", "tool": tool })
}

const MINUTE: i64 = 60_000;
const NOON: &str = "2026-12-22T12:00:00.000Z";

/// The clock so many minutes past noon.
fn past_noon(minutes: i64) -> String {
    when(
        crate::format::parse(NOON).unwrap() + minutes * MINUTE,
        super::NOW,
    )
}

/// A command that ran for two minutes, from so many minutes into its reply on.
fn ran(id: &str, at: i64) -> Value {
    json!({ "type": "activity", "text": "", "tool": { "id": id, "name": "Bash", "category": "tool",
        "revision": 1, "status": "complete", "command": "npm test", "startMs": at * MINUTE,
        "elapsedMs": 2 * MINUTE } })
}

/// The window over a chat with these messages, and the one that reviews the wind.
fn beside_the_review(messages: Value, cx: &mut TestAppContext) -> Desk<'_> {
    let chats = vec![
        chat("first", "First", messages),
        chat("reviewer-of-the-wind", "Review the wind", json!([])),
    ];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    open_with(workspace(chats, json!({})), "first", |_| {}, nothing, cx)
}

/// The names of the messages the panel lists.
fn listed(desk: &mut Desk) -> Vec<String> {
    let listed = crate::testing::places("mail/", desk.cx).into_iter();
    let mut listed: Vec<String> = listed.map(|(name, _)| name).collect();
    listed.sort_unstable();
    listed
}

/// The picture a row begins with, by where it lies among those the window drew.
fn mark_of(row: &str, desk: &mut Desk) -> String {
    let row = place(row, desk.cx).unwrap_or_else(|| panic!("there is no {row}"));
    desk.cx.update(|window, _| {
        let scale = window.scale_factor();
        let mut signs = window.rendered_scene().monochrome_sprites.iter();
        let sign = signs.find(|sign| {
            let at = sign.bounds.center().map(|at| px(at.as_f32() / scale));
            row.contains(&at) && at.x < row.left() + px(30.)
        });
        format!("{:?}", sign.expect("it begins with a mark").tile)
    })
}

/// What was sent and what came stand in one list, the newest first, each with the mark of its way. What Agent Studio
/// told the agent is of no chat, and what was refused was never sent.
#[gpui_kit::test]
fn messages_sent_and_received_are_told_apart(cx: &mut TestAppContext) {
    let at = |at: i64| json!({ "startMs": at * MINUTE });
    let held = json!({ "startMs": 2 * MINUTE, "elapsedMs": 18 * MINUTE });
    let refused = json!({ "status": "error", "startMs": 25 * MINUTE });
    let review = "the chat \"Review of the wind\" (id reviewer)";
    let worked = reply(
        "one",
        json!({ "createdAt": NOON, "durationMs": 60 * MINUTE, "blocks": [
            // Written before the other came, and held back until the command before it was done.
            ran("a", 1),
            mailed("sent", "sendMessage", "reviewer", "Thanks, **mended**.", held),
            mailed("came", "receivedMessage", review, "`windAt` is off.", at(8)),
            ran("b", 10),
            mailed("refused", "sendMessage", "reviewer", "Are you there?", refused),
            mailed("own", "receivedMessage", "Agent Studio", "Your turn has come.", at(26)),
            mailed("last", "receivedMessage", "the Claude session \"notes\"", "Bye.", at(28)),
            ran("c", 30),
        ] }),
    );
    let mut desk = beside_the_review(json!([worked]), cx);
    for (name, says, minute) in [
        ("notes", "Bye.", 28),
        ("Review the wind", "Thanks, mended.", 20),
        ("Review the wind", "windAt is off.", 8),
    ] {
        desk.is_read(&format!("{name} {says} {}", past_noon(minute)));
    }
    let rows = ["mail/one/last", "mail/one/sent", "mail/one/came"];
    let tops = rows.map(|row| place(row, desk.cx).expect(row).top());
    assert!(tops.is_sorted(), "the newest comes first: {tops:?}");
    assert_eq!(listed(&mut desk).len(), 3);
    let [last, sent, came] = rows.map(|row| mark_of(row, &mut desk));
    assert_eq!(last, came);
    assert_ne!(sent, came);
    let ways = described(desk.cx).into_iter();
    let ways = ways.filter(|own| own == "Sent" || own == "Received");
    assert_eq!(ways.collect::<Vec<_>>(), ["Received", "Sent", "Received"]);
    desk.is_told("messages with other chats");
    desk.click("mail/one/came");
    let place = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Chat("reviewer-of-the-wind".into()));
}

/// What Claude Code's own SendMessage sent another chat is one of them, by the name the core has for that chat and by
/// what its agent summed it up as.
#[gpui_kit::test]
fn what_claude_codes_own_messages_said_is_listed(cx: &mut TestAppContext) {
    let at = |minute: i64, facts: Value| json!({ "startMs": minute * MINUTE, "facts": facts });
    let summed = json!([
        { "label": "Summary", "value": "Take turns on the pipeline" },
        { "label": "Message", "value": "From the chart: may I go first?\nIt takes ten minutes." }
    ]);
    let plain = json!([{ "label": "Message", "value": "\n**Hello** there.\nMore." }]);
    let review = "the chat \"Review of the wind\" (id reviewer)";
    let terminal = "the Claude session \"terminal-07\"";
    let worked = reply(
        "one",
        json!({ "createdAt": NOON, "durationMs": 60 * MINUTE, "blocks": [
            mailed("a", "sendMessage", review, "", at(5, summed)),
            mailed("b", "sendMessage", terminal, "", at(6, plain)),
        ] }),
    );
    let mut desk = beside_the_review(json!([worked]), cx);
    let summed = format!(
        "Review the wind Take turns on the pipeline {}",
        past_noon(5)
    );
    desk.is_read(&summed);
    desk.is_read(&format!("terminal-07 Hello there. {}", past_noon(6)));
    desk.is_told("messages of Claude Code's own");
    desk.click("mail/one/a");
    let place = desk
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Chat("reviewer-of-the-wind".into()));
}

/// Up to 2.0.3 such a record kept whom its call named and what it was about, and it had one as well for what went to the
/// chat's own sub-agents, or came from one, which is no message to a chat. Since then the record of that says so.
#[gpui_kit::test]
fn older_messages_of_claude_codes_own_are_told_from_those_to_its_agents(cx: &mut TestAppContext) {
    let sent = |id: &str, to: &str, about: Value, more: Value| {
        let facts = json!([{ "label": "Recipient", "value": to }, { "label": "Message type", "value": "message" }]);
        let mut own = mailed(
            id,
            "sendMessage",
            "",
            "",
            json!({ "facts": facts, "detail": about }),
        );
        let more = more.as_object().cloned().unwrap();
        own["tool"].as_object_mut().unwrap().extend(more);
        own
    };
    let at = |minute: i64| json!({ "startMs": minute * MINUTE });
    let known =
        json!({ "startMs": 6 * MINUTE, "facts": [{ "label": "Sub-agent", "value": "models-3e" }] });
    let helper = json!([{ "id": "h", "agentId": "a4ab9ea1aa0b68462", "name": "models-3d", "status": "complete" }]);
    let worked = reply(
        "one",
        json!({ "createdAt": NOON, "durationMs": 60 * MINUTE, "blocks": [
            holder(helper, "complete"),
            sent("pipe", r"uds:\\.\pipe\LOCAL\cc-msg-9004", json!("Agree to take turns"), at(1)),
            sent("name", "harbour-c8", Value::Null, at(2)),
            sent("agent", "models-3d", json!("Look again"), at(3)),
            sent("id", "a4ab9ea1aa0b68462", json!("Go on"), at(4)),
            sent("child", "harbour-c8", json!("Hello"), json!({ "startMs": 0, "parentId": "h" })),
            sent("main", "main", json!("Done"), at(5)),
            sent("new", "models-3e", json!("Look there too"), known),
        ] }),
    );
    let mut desk = open(json!([worked]), cx);
    assert_eq!(listed(&mut desk), ["mail/one/name", "mail/one/pipe"]);
    let pipe = format!(
        "Another Claude session Agree to take turns {}",
        past_noon(1)
    );
    desk.is_read(&pipe);
    desk.is_read(&format!("harbour-c8 {}", past_noon(2)));
}

/// One whose record says no time came as its agent went on after it, or as the call before it was done. Of one
/// without either nothing is said.
#[gpui_kit::test]
fn an_older_message_goes_by_the_calls_beside_it(cx: &mut TestAppContext) {
    let review = "the chat \"Review of the wind\" (id reviewer)";
    let came = |id: &str, text: &str| mailed(id, "receivedMessage", review, text, json!({}));
    let worked = |id: &str, blocks: Value| {
        reply(
            id,
            json!({ "createdAt": NOON, "durationMs": 60 * MINUTE, "blocks": blocks }),
        )
    };
    let messages = json!([
        worked("one", json!([came("1", "Alone.")])),
        worked(
            "two",
            json!([
                ran("a", 1),
                came("1", "On the way."),
                ran("b", 10),
                came("2", "At the end.")
            ])
        ),
    ]);
    let mut desk = beside_the_review(messages, cx);
    desk.is_read(&format!("Review the wind At the end. {}", past_noon(12)));
    desk.is_read(&format!("Review the wind On the way. {}", past_noon(10)));
    desk.is_read("Review the wind Alone.");
    // They are numbered anew as the app starts, and each is a row of its own.
    let all = ["mail/one/1", "mail/two/1", "mail/two/2"];
    assert_eq!(listed(&mut desk), all);
}

/// Of two chats whose ids begin alike it is told by its name alone, and leads to neither.
#[gpui_kit::test]
fn a_message_leads_to_no_other_chat_than_its_own(cx: &mut TestAppContext) {
    let from = "the chat \"Review of the wind\" (id reviewer)";
    let came = mailed("came", "receivedMessage", from, "Done.", json!({}));
    let worked = json!([reply("one", json!({ "blocks": [came] }))]);
    let chats = vec![
        chat("first", "First", worked),
        chat("reviewer-of-the-tide", "Review the tide", json!([])),
        chat("reviewer-of-the-wind", "Review the wind", json!([])),
        // Called as the other's id begins.
        chat("third", "reviewer", json!([])),
    ];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let mut desk = open_with(workspace(chats, json!({})), "first", |_| {}, nothing, cx);
    desk.is_read("Review of the wind Done.");
    let disabled = crate::testing::disabled(desk.cx);
    assert!(
        disabled
            .iter()
            .any(|line| line.contains("Review of the wind")),
        "{disabled:#?}"
    );
}

/// One its agent wrote to by a name leads to the chat that has that name by now, though nothing it shows is another.
#[gpui_kit::test]
fn a_message_leads_to_the_chat_that_has_its_name_now(cx: &mut TestAppContext) {
    let sent = mailed(
        "sent",
        "sendMessage",
        "Review the wind",
        "Go on.",
        json!({}),
    );
    let chats = vec![
        chat(
            "first",
            "First",
            json!([reply("one", json!({ "blocks": [sent] }))]),
        ),
        chat("the-wind", "Review the wind", json!([])),
        chat("the-tide", "Review the tide", json!([])),
    ];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let desk = open_with(workspace(chats, json!({})), "first", |_| {}, nothing, cx);
    let cx = desk.cx;
    let row = "Review the wind Go on.";
    assert!(reads(cx).contains(&format!("Button {row}")));
    let texts = |cx: &mut VisualTestContext| cx.update(|window, _| window.drawn_texts());
    let before = texts(cx);
    // Both are called so for a moment, in which it leads to the first of them.
    for (id, title) in [
        ("the-tide", "Review the wind"),
        ("the-wind", "It was reviewed"),
    ] {
        let renamed = cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, _| {
                workspace.edit_chat(id, move |chat| {
                    chat["title"] = title.into();
                    Ok(())
                })
            })
        });
        drop(renamed);
        cx.run_until_parked();
    }
    assert_eq!(texts(cx), before);
    // The pointer would come to it first, which has it drawn anew.
    presses_aloud(row, cx);
    let place = cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Chat("the-tide".into()));
}

/// A chat hears from others between its replies too: from the one that started it, and from a session of Claude
/// Code's. That those it started ended, or that a limit reset, is nobody's message.
#[gpui_kit::test]
fn a_message_that_had_the_chat_answer_is_listed_as_well(cx: &mut TestAppContext) {
    let wrote = |id: &str, text: &str, by: Value| {
        let mut own = json!({ "id": id, "role": "user", "status": "complete",
            "createdAt": "2026-12-22T14:00:00.000Z",
            "blocks": [{ "type": "markdown", "text": text }] });
        own.as_object_mut()
            .unwrap()
            .extend(by.as_object().cloned().unwrap());
        own
    };
    let starter = json!({ "chatId": "second", "name": "As it was called then" });
    let helper = json!({ "chatId": "helper", "name": "Helper", "result": "complete" });
    let messages = json!([
        wrote(
            "task",
            "Review the wind.",
            json!({ "senders": [starter.clone()] })
        ),
        reply("one", json!({})),
        wrote("ended", "Helper finished.", json!({ "senders": [helper] })),
        reply("two", json!({})),
        wrote(
            "limit",
            "Go on.",
            json!({ "sentBy": "limit", "senders": [starter] })
        ),
        reply("three", json!({})),
        wrote(
            "peer",
            "Hello there.",
            json!({ "fromChat": { "name": "terminal" } })
        ),
        reply("four", json!({})),
        wrote("mine", "Is it done?", json!({})),
    ]);
    let mut first = chat("first", "First", messages);
    first["startedBy"] = json!({ "chatId": "second", "runId": "run" });
    let chats = vec![first, chat("second", "Second", json!([]))];
    let nothing: Rc<Main> = Rc::new(|_, _, _| Vec::new());
    let mut desk = open_with(workspace(chats, json!({})), "first", |_| {}, nothing, cx);
    assert_eq!(listed(&mut desk), ["mail/peer", "mail/task"]);
    desk.is_seen("Second Review the wind.");
    desk.is_seen("terminal Hello there.");
    assert_eq!(
        mark_of("mail/peer", &mut desk),
        mark_of("mail/task", &mut desk)
    );
}
