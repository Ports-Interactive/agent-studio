//! What stands beside a name, as how long something took: it is drawn as beside a short one however long the
//! name is, which gives way to it. A window with short names and the same with long ones are held to each other.
use super::{chat, chats_of, open};
use crate::{
    look,
    model::Place,
    testing::{click, place, settle},
};
use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const RUN: &str = "busy-run";
/// What every name has in it, by which what is drawn of one is told from what stands beside it.
const NAMED: &str = "Wind";
/// A name as the samples of the design have them, and one that no line has room for, as agents call the steps of
/// their plans.
const NAMES: [&str; 2] = [
    NAMED,
    "Wind of every station by the hour, with its gaps, its gusts and its nights, wherever a reading is missing, \
     whoever asks for it and whatever shows it",
];

/// `fields` with `more` over them.
fn with(mut fields: Value, more: Value) -> Value {
    let more = more.as_object().cloned().unwrap_or_default();
    fields.as_object_mut().unwrap().extend(more);
    fields
}

/// A call that began `from` milliseconds into the reply and took two minutes.
fn call(id: &str, from: u64, more: Value) -> Value {
    let tool = json!({ "id": id, "revision": 1, "category": "tool", "name": "Tool",
        "status": "complete", "startMs": from, "elapsedMs": 125_000,
        "facts": [], "sources": [], "agents": [] });
    json!({ "type": "activity", "text": "", "tool": with(tool, more) })
}

fn ran(id: &str, from: u64, command: &str, more: Value) -> Value {
    let run = json!({ "name": "Bash", "operation": "command", "commandRun": true,
        "command": command, "shell": "bash" });
    call(id, from, with(run, more))
}

fn edited(id: &str, from: u64, path: &str) -> Value {
    call(
        id,
        from,
        json!({ "name": "Edit", "operation": "edit", "path": path }),
    )
}

/// Chats in which everything is called `name`: the steps of a plan and what was done for them, the agents that help
/// with it, a chat and a run they started, and the computer, the account and the branch they work with.
fn workspace(name: &str) -> Value {
    let path = format!("C:\\atlas\\{name}\\{name}.rs");
    // Of three steps the last is worked at.
    let steps = [0, 2_031_000, 5_017_000];
    let timed = steps.map(|at| json!({ "at": at, "title": name }));
    let planned = ["complete", "complete", "running"].into_iter().enumerate();
    let planned: Vec<Value> = planned
        .map(|(at, status)| json!({ "id": format!("{at}"), "title": name, "status": status }))
        .collect();
    let mut blocks: Vec<Value> = Vec::new();
    for (at, from) in steps.into_iter().enumerate() {
        blocks.push(edited(&format!("edit-{at}"), from, &path));
        blocks.push(ran(&format!("ran-{at}"), from + 130_000, name, json!({})));
    }
    let bad = json!({ "status": "error", "output": { "lines": 1, "bytes": 4, "exitCode": 1 } });
    for (id, more) in [("read", json!({})), ("lost", bad.clone())] {
        let read = json!({ "name": "Read", "operation": "read", "path": path });
        blocks.push(call(id, 5_200_000, with(read, more)));
    }
    let why = json!({ "detail": name });
    blocks.push(ran("why", 5_300_000, name, why));
    blocks.push(ran("bad", 5_500_000, name, bad));
    let helps = json!({ "id": "helper-agent", "name": name, "status": "running", "messages": [
        { "id": "m", "text": "Reads it", "complete": true, "after": 0 }] });
    let started = json!({ "category": "agent", "name": "Sub-agents", "status": "running",
        "agents": [helps] });
    blocks.push(call("agents", 5_700_000, started));
    let now = json!({ "status": "running" });
    blocks.push(ran("now", 5_900_000, name, now));
    let hunk = json!({ "oldStart": 1, "oldLines": 1, "newStart": 1, "newLines": 2,
        "lines": ["-one", "+one", "+two"] });
    let edits: Vec<Value> = (0..steps.len())
        .map(|at| {
            json!({ "id": format!("edit-{at}"), "files": [
                { "path": path, "kind": "modified", "hunks": [hunk] }] })
        })
        .collect();
    let mut busy = chat(
        "busy",
        "13:00",
        json!({ "title": name, "worktree": { "branch": name, "folder": "C:\\worktrees\\atlas" },
            "startedBy": { "chatId": "first", "runId": "first-run" } }),
    );
    busy["messages"][1] = with(
        busy["messages"][1].take(),
        json!({ "status": "running", "runId": RUN, "durationMs": null, "blocks": blocks,
            "plan": { "revision": 1, "steps": planned },
            "fileChanges": { "revision": 1, "edits": edits },
            "timeSpent": { "version": 1, "revision": 1, "runId": RUN,
                "spent": { "thinking": 100_000, "commands": 6_000_000 },
                "timeline": { "kinds": ["thinking", "commands"],
                    "runs": [0, 100_000, 1, 6_000_000] },
                "steps": timed } }),
    );
    // Only what a reply did that ended is counted among the longest.
    let mut before = chat("before", "12:40", json!({}));
    before["messages"][1] = with(
        before["messages"][1].take(),
        json!({ "durationMs": 130_000, "blocks": [ran("before", 0, name, json!({}))],
            "timeSpent": { "version": 1, "revision": 1, "runId": "before-run",
                "spent": { "commands": 130_000 },
                "timeline": { "kinds": ["commands"], "runs": [0, 130_000] } } }),
    );
    let mut messages = before["messages"].take().as_array().cloned().unwrap();
    messages.extend(busy["messages"].take().as_array().cloned().unwrap());
    busy["messages"] = messages.into();
    let mut helper = chat(
        "helper",
        "14:30",
        json!({ "title": name, "startedBy": { "chatId": "busy", "runId": RUN } }),
    );
    helper["messages"][1] = with(
        helper["messages"][1].take(),
        json!({ "status": "running", "durationMs": null, "blocks": [] }),
    );
    let first = chat("first", "12:00", json!({ "title": name }));
    let live = [(RUN, "busy"), ("helper-run", "helper")]
        .map(|(run, chat)| json!({ "runId": run, "conversationId": chat }));
    let mut workspace = chats_of(
        vec![busy, helper, first],
        json!({ "answers": { "live_runs": live, "manage_pulls": { "branch": name, "pulls": [] } } }),
    );
    let fleet = &mut workspace["fleet"];
    fleet["computers"][0]["name"] = name.into();
    fleet["accounts"][0]["name"] = name.into();
    workspace
}

/// What a window draws but for its names, by its words, with how wide and how high it is each time it is there.
type Beside = BTreeMap<String, Vec<[f32; 2]>>;

/// What gives way to a long name as well: what a step came to, who helps with it, and the project of a chat in its
/// head.
const GIVE_WAY: [&str; 4] = [
    "Edited 1 file and ran 1 command",
    "Edited 1 file",
    "2 agents",
    "atlas",
];

fn beside(cx: &mut VisualTestContext) -> Beside {
    let mut beside = Beside::new();
    for (text, at) in cx.update(|window, _| window.drawn_texts()) {
        // What was cut is what gave way.
        if !text.contains(NAMED) && !text.contains('…') {
            let size = [at.size.width.as_f32(), at.size.height.as_f32()];
            beside.entry(text).or_default().push(size);
        }
    }
    beside
}

/// What the window draws beside names called `name`, wherever it shows what a chat does and with every way to show
/// its work, from as wide as most to as narrow as one half of a small screen.
fn drawn(name: &str) -> Vec<(String, Beside)> {
    let mut cx = TestAppContext::single();
    let (staged, cx) = open(workspace(name), Place::Chat("busy".into()), &mut cx);
    let mut all = Vec::new();
    // As high as all there is of it, and each file that was read by itself.
    let is_wide = |wide: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(size(px(wide), px(2600.)));
        settle(cx);
    };
    is_wide(1200., cx);
    click("busy-said/work//looks:read", cx);
    for wide in [1500., 1000., 680.] {
        is_wide(wide, cx);
        for work in ["read", "steps", "all"] {
            cx.update(|_, cx| look::set("chat.work", work, cx));
            settle(cx);
            all.push((format!("{work}, {wide} wide"), beside(cx)));
        }
    }
    is_wide(1200., cx);
    cx.update(|_, cx| look::set("chat.work", "read", cx));
    // What comes shows at the end of the work until its own line does.
    let search = json!({ "category": "search", "name": "Search the web", "query": name,
        "status": "running" });
    let came = call("came", 6_100_000, search);
    staged.says(RUN, vec![json!({ "kind": "tool", "tool": came["tool"] })]);
    settle(cx);
    all.push(("what came just now".into(), beside(cx)));
    click("tab/Details", cx);
    all.push(("Details".into(), beside(cx)));
    let panel = place("panel", cx).unwrap();
    for link in ["worktree", "account", "started-by"] {
        let link = place(&format!("details/{link}"), cx).unwrap();
        assert!(link.right() <= panel.right(), "{link:?} leaves {panel:?}");
    }
    click("tab/Work", cx);
    click("tile/time", cx);
    for more in ["chat", "reply"] {
        click(&format!("time/more/{more}"), cx);
    }
    all.push(("Time and cost".into(), beside(cx)));
    all
}

/// Reported on 2026-12-27: "I noticed these cases where the time doesn't has space on the right and it gets
/// stretched". The name of a step kept all of its width, and the time beside it was broken into its letters.
#[test]
fn what_stands_beside_a_name_is_the_same_however_long_that_is() {
    let [short, long] = NAMES.map(drawn);
    let mut wrong = Vec::new();
    for ((place, short), (_, long)) in short.iter().zip(&long) {
        for (text, own) in long {
            let Some(as_short) = short.get(text) else {
                continue;
            };
            let is_same = |one: &[f32; 2], other: &[f32; 2]| {
                (one[0] - other[0]).abs() < 0.1 && (one[1] - other[1]).abs() < 0.1
            };
            for size in own {
                if !as_short.iter().any(|one| is_same(one, size)) {
                    wrong.push(format!("{place}: {text} is {size:?}, and was {as_short:?}"));
                }
            }
        }
        for (text, own) in short
            .iter()
            .filter(|(text, _)| !GIVE_WAY.contains(&&***text))
        {
            let now = long.get(text).map_or(0, Vec::len);
            if now < own.len() {
                wrong.push(format!(
                    "{place}: {text} is there {now} times, and was {}",
                    own.len()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // What this is about is there.
    for (place, texts) in [
        (
            0,
            &["33m 51s", "49m 46s", "30m 00s", "2m 05s", "failed"][..],
        ),
        (1, &["Running", "2h 0m", "30m 00s"]),
        (2, &["Edited", "Ran", "Running", "2m 05s"]),
        (9, &["Searching the web for", "18m 20s"]),
        (
            10,
            &["Computer", "Branch", "Worktree", "Account", "Started by"],
        ),
        (11, &["33m 51s", "Longest calls"]),
    ] {
        let (name, own) = &short[place];
        for text in texts {
            assert!(
                own.contains_key(*text),
                "{name} has no {text}: {:?}",
                own.keys()
            );
        }
    }
}

/// What shows of `whole` where `drawn` is all or the beginning of it, which says so by its end.
fn shows(drawn: &str, whole: &str) -> bool {
    let kept = drawn.trim_end_matches('…');
    !kept.is_empty() && whole.starts_with(kept)
}

/// A name lost its last letters though a command beside it had all the room it takes: it was a hair short of its
/// width, by what it had to give way beside something ten thousand times as ready to.
#[test]
fn a_name_is_cut_only_once_what_gives_way_before_it_is_gone() {
    const STEP: &str = "Draw the wind under the tide at each station";
    const WHY: &str = "Read how the chart is drawn, and by which scale";
    const COMMAND: &str = "node scripts/readings.mjs --stations all --hours 168 --with-gaps";
    const FILE: &str = "TheWindUnderTheTideOfEveryStation.svelte";
    const FOLDERS: &str = "src/charts-by-the-hour-with-gaps/";
    let path = format!("C:\\atlas\\src\\charts-by-the-hour-with-gaps\\{FILE}");
    let mut busy = chat("busy", "13:00", json!({}));
    busy["messages"][1] = with(
        busy["messages"][1].take(),
        json!({ "status": "running", "runId": RUN, "durationMs": null,
            "blocks": [
                edited("done", 0, &path),
                ran("ended", 200_000, COMMAND, json!({})),
                edited("edit", 5_100_000, &path),
                ran("why", 5_300_000, COMMAND, json!({ "detail": WHY })),
            ],
            "timeSpent": { "version": 1, "revision": 1, "runId": RUN, "spent": { "commands": 6_000_000 },
                "timeline": { "kinds": ["commands"], "runs": [0, 6_000_000] },
                "steps": [{ "at": 0, "title": STEP }, { "at": 5_017_000, "title": "Now" }] } }),
    );
    let live = json!({ "answers": { "live_runs": [{ "runId": RUN, "conversationId": "busy" }] } });
    let mut cx = TestAppContext::single();
    let (_, cx) = open(
        chats_of(vec![busy], live),
        Place::Chat("busy".into()),
        &mut cx,
    );
    cx.update(|_, cx| look::change(cx, |own| own.panel.open = false));
    let sum = "Edited 1 file and ran 1 command";
    let pairs = [(STEP, sum), (WHY, COMMAND), (FILE, FOLDERS)];
    // How often each is whole beside what is cut, and how often it is cut itself.
    let mut times = [[0; 2]; 3];
    for wide in (640..1300).step_by(7) {
        cx.simulate_resize(size(px(wide as f32), px(1200.)));
        settle(cx);
        let drawn = cx.update(|window, _| window.drawn_texts());
        for ((name, first), times) in pairs.into_iter().zip(&mut times) {
            for (own, at) in drawn.iter().filter(|(text, _)| shows(text, name)) {
                let on_its_line = drawn.iter().filter(|(_, other)| {
                    let apart = other.center().y - at.center().y;
                    apart.abs() < px(5.)
                });
                let mut beside = on_its_line
                    .map(|(text, _)| text)
                    .filter(|text| shows(text, first));
                let (whole, beside) = (own == name, beside.next());
                assert!(
                    whole || beside.is_none(),
                    "{name} is cut, {wide} wide, beside {beside:?}"
                );
                times[0] += usize::from(whole && beside.is_some_and(|text| text != first));
                times[1] += usize::from(!whole);
            }
        }
    }
    assert!(times.iter().flatten().all(|times| *times > 0), "{times:?}");
}
