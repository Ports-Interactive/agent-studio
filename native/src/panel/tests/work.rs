//! What the chat does and has done: its instruments, what it started, its time, its changes.
use super::*;
use crate::testing::wheel;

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

fn hunk(lines: &[&str]) -> Value {
    let count = |sign: char| lines.iter().filter(|line| !line.starts_with(sign)).count();
    json!({ "oldStart": 10, "oldLines": count('+'), "newStart": 10, "newLines": count('-'),
        "lines": lines })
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
        reply("one", json!({
            "createdAt": "2026-12-22T12:00:00.000Z", "durationMs": 120_000,
            "fileChanges": edits(&[("src\\tide.ts", "modified", &[" a", "-b", "+c"])]),
            "usage": { "costUsd": 1.5, "costFrom": 0, "contextInput": 40_000,
                "contextWindow": 200_000 },
            "timeSpent": { "version": 1, "revision": 1, "runId": "run-one",
                "spent": { "thinking": 80_000, "commands": 40_000 } },
        })),
        reply("two", json!({
            "blocks": [holder(agents(), "complete"), { "type": "markdown", "text": "Done." }],
            "plan": { "revision": 1, "steps": [
                { "id": "1", "title": "Draw the wind", "status": "complete" },
                { "id": "2", "title": "Mend the tests", "status": "pending" },
            ] },
            "fileChanges": edits(&[
                ("src\\wind.ts", "added", &["+one", "+two"]),
                ("readme.md", "modified", &[" x", "+y"]),
            ]),
            "usage": { "costUsd": 0.5, "costFrom": 0, "contextInput": 100_000,
                "contextWindow": 200_000 },
            "timeSpent": { "version": 1, "revision": 1, "runId": "run-two",
                "spent": { "thinking": 30_000, "commands": 30_000 },
                "timeline": { "kinds": ["thinking", "commands"], "runs": [0, 30_000, 1, 30_000] } },
        })),
    ])
}

#[gpui_kit::test]
fn its_instruments_sum_the_chat_up_and_lead_on(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    for text in ["50%", "100K of 200K", "3m", "$2.00", "+4", "3 files", "Draw the wind"] {
        desk.is_seen(text);
    }
    desk.is_told("the work of a chat");
    for (tile, inside) in [("tile/time", "This chat"), ("tile/context", "Compact now")] {
        desk.click(tile);
        desk.is_seen(inside);
        desk.is_told(tile);
        desk.click("panel/back");
    }
    desk.click("tile/changes");
    assert_eq!(desk.at(), (Tab::Changes, None));
    // The tabs say how much they hold.
    desk.is_read("Changes 3");
}

/// What it started stands in two lists, of which each opens.
#[gpui_kit::test]
fn a_sub_agent_opens_from_what_the_chat_started(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.is_seen("Finished");
    // The first words of what it found, without its marks.
    desk.is_read("Gaps in the wind, Two harbours have no wind at night.");
    desk.is_read("The page on a phone, Failed");
    desk.click("crew/agent:two:gaps");
    let (tab, at) = desk.at();
    assert_eq!((tab, at), (Tab::Work, Some(At::of("agent", "two/gaps"))));
    for text in ["Gaps in the wind", "Haiku", "Find the harbours without wind."] {
        desk.is_seen(text);
    }
    desk.is_told("a sub-agent");
    desk.click("panel/back");
    assert_eq!(desk.at().1, None);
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
    let messages = json!([reply("one", json!({ "blocks": [holder(many.into(), "complete")] }))]);
    let mut desk = open(messages, cx);
    let shown = |desk: &mut Desk| {
        (0..9).filter(|at| desk.is_shown(&format!("crew/agent:one:a{at}"))).count()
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
    desk.click("Side panel/Changes");
    assert!(desk.is_shown("file/src/wind.ts") && desk.is_shown("file/readme.md"));
    assert!(!desk.is_shown("file/src/tide.ts"));
    // The first of them shows its lines, the others once they are asked for.
    desk.is_seen("+2");
    desk.click("file/readme.md");
    desk.is_told("two files with their lines");
    desk.click("Which changes/Whole chat");
    assert!(desk.is_shown("file/src/tide.ts"));
    desk.click("Which changes/This reply");
    assert!(!desk.is_shown("file/src/tide.ts"));
    // The foot of an earlier reply leads to its own.
    desk.cx.update(|_, cx| {
        let at = At::of("reply", "one");
        crate::frame::show_in_panel(Tab::Changes, Some(at), cx);
    });
    settle(desk.cx);
    assert!(desk.is_shown("file/src/tide.ts") && !desk.is_shown("file/src/wind.ts"));
    desk.click("Which changes/Whole chat");
    assert!(desk.is_shown("file/src/tide.ts") && desk.is_shown("file/src/wind.ts"));
}

#[gpui_kit::test]
fn edits_are_undone_and_a_pull_request_asked_for(cx: &mut TestAppContext) {
    let mut desk = open(worked(), cx);
    desk.click("Side panel/Changes");
    desk.click("changes/undo");
    let asks = desk.cx.update(|_, cx| cx.model().nav.read(cx).over().count());
    assert_eq!(asks, 1, "it asks before anything is undone");
    keys("escape", desk.cx);
    desk.click("changes/pull");
    desk.cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held("first").unwrap();
        let chat = chat.read(cx);
        let asked = chat.messages.iter().rev().find(|message| !message.is_reply()).unwrap();
        assert_eq!(asked.text(), "Open a pull request with these changes.");
    });
    // Neither can be done while a reply runs.
    let undo = place("changes/undo", desk.cx);
    if undo.is_some() {
        assert!(crate::testing::disabled(desk.cx).iter().any(|line| line.ends_with("Undo edits")));
    }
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
                _ => json!((0..60).map(|at| format!("line {at}")).collect::<Vec<_>>().join("\n")),
            })
        });
    };
    let mut desk = open_with(workspace(chats, json!({})), "first", answers, nothing, cx);
    desk.click("Side panel/Changes");
    desk.click("file/src/wind.ts/whole");
    assert_eq!(desk.at(), (Tab::Changes, Some(At::of("file", "src/wind.ts"))));
    let asked = desk.asked("read_project");
    assert_eq!(asked["request"], json!({ "op": "read", "path": FOLDER, "file": "src/wind.ts" }));
    desk.is_seen("60 lines");
    desk.is_told("a whole file");
    desk.click("panel/back");
    desk.click("changes/map");
    desk.is_told("the map");
    desk.click("map/src/tide.ts");
    assert_eq!(desk.at(), (Tab::Changes, Some(At::of("file", "src/tide.ts"))));
    desk.click("panel/back");
    desk.click("Changes as/List");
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
    let copied = desk.cx.read_from_clipboard().and_then(|own| own.text()).unwrap_or_default();
    assert!(copied.contains("First"), "{copied}");
    desk.click("time/all-chats");
    let place = desk.cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(place, Place::Usage);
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
            json!({ "path": format!("{FOLDER}\\{path}"), "kind": "modified",
                "hunks": [hunk(&lines)] })
        })
        .collect();
    let changes = json!({ "revision": 1, "edits": [{ "id": "edit", "files": files }] });
    let mut desk = open(json!([reply("one", json!({ "fileChanges": changes }))]), cx);
    desk.click("Side panel/Changes");
    let top = |desk: &mut Desk| place("file/src/part-0.ts", desk.cx).map(|own| own.top());
    let before = top(&mut desk).unwrap();
    wheel("panel/in", 300., desk.cx);
    let left = top(&mut desk).unwrap();
    assert!(left < before);
    desk.click("Side panel/Work");
    desk.click("Side panel/Changes");
    assert_eq!(top(&mut desk), Some(left));
    desk.goes_to("second");
    desk.goes_to("first");
    assert_eq!(top(&mut desk), Some(left));
}
