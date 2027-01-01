//! What stands beside a name, as how long something took: it is drawn as beside a short one however long the
//! name is, which gives way to it. A window with short names and the same with long ones are held to each other.
use super::{chat, chats_of, go, open};
use crate::{
    format, frame,
    kit::{self, el},
    look::{self, HasLook, arranged::Tab},
    model::Place,
    testing::{click, keys, place, settle, stage},
};
use gpui_kit::{Bounds, IntoElement, Pixels, TestAppContext, VisualTestContext, point, px, size};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const RUN: &str = "busy-run";
const KEPT: &str = "C:\\Users\\me\\.claude\\projects\\C--studio\\memory";
/// What every name has in it, by which what is drawn of one is told from what stands beside it.
const NAMED: &str = "Wind";
/// A name as the samples of the design have them, one that no line has room for, as agents call the steps of their
/// plans, and one of a single word.
const NAMES: [&str; 3] = [
    NAMED,
    "Wind of every station by the hour, with its gaps, its gusts and its nights, wherever a reading is missing, \
     whoever asks for it and whatever shows it",
    "WindOfEveryStationByTheHourWithItsGapsItsGustsAndItsNightsWhereverAReadingIsMissingAndWhoeverAsksForIt",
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
/// with it, the chats and the run they started, and the computer, the account and the branch they work with.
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
    let bad = json!({ "status": "error", "elapsedMs": 3_111_000,
        "output": { "lines": 1, "bytes": 4, "exitCode": 1 } });
    for (id, more) in [("read", json!({})), ("lost", bad.clone())] {
        let read = json!({ "name": "Read", "operation": "read", "path": path });
        blocks.push(call(id, 5_200_000, with(read, more)));
    }
    let part = json!({ "name": "Read", "operation": "read", "path": path,
        "facts": [{ "label": "Start line", "value": "1254" }], "output": { "lines": 102, "bytes": 9_000 } });
    blocks.push(ran("between", 5_210_000, name, json!({})));
    blocks.push(call("part", 5_220_000, part));
    blocks.push(ran("beside", 5_230_000, name, json!({})));
    let found = json!({ "name": "Grep", "operation": "grep", "query": name,
        "output": { "lines": 1_288, "bytes": 90_000 } });
    blocks.push(call("found", 5_240_000, found));
    let why = json!({ "detail": name });
    blocks.push(ran("why", 5_300_000, name, why.clone()));
    blocks.push(ran("bad", 5_500_000, name, bad.clone()));
    blocks.push(ran("worse", 5_600_000, name, with(why, bad)));
    let helps = json!({ "id": "helper-agent", "name": name, "status": "running", "messages": [
        { "id": "m", "text": "Reads it", "complete": true, "after": 0 }] });
    let started = json!({ "category": "agent", "name": "Sub-agents", "status": "running",
        "agents": [helps] });
    blocks.push(call("agents", 5_700_000, started));
    let runs = json!({ "name": "mcp__agent_studio__workflow_run" });
    blocks.push(call("runs", 5_800_000, runs));
    let now = json!({ "status": "running" });
    blocks.push(ran("now", 5_900_000, name, now));
    // So many lines that they and the time have no room beside one another in a narrow chat.
    let lines = ["-one"; 1234].into_iter().chain(["+one"; 1234]);
    let lines: Vec<_> = lines.collect();
    let hunk =
        json!({ "oldStart": 1, "oldLines": 1234, "newStart": 1, "newLines": 1234, "lines": lines });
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
            "memory": { "version": 1, "revision": 1, "runId": RUN, "wrote": [], "given": [
                { "path": format!("{KEPT}\\{name}.md"), "kind": "AutoMem", "tokens": 1_300 },
                { "path": format!("C:\\{name}\\CLAUDE.md"), "kind": "Project", "tokens": 5_600 }] },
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
    let does = ran("does", 0, name, json!({ "status": "running" }));
    helper["messages"][1] = with(
        helper["messages"][1].take(),
        json!({ "status": "running", "durationMs": null, "blocks": [does] }),
    );
    let done = chat(
        "done",
        "14:20",
        json!({ "title": name, "startedBy": { "chatId": "busy", "runId": RUN } }),
    );
    let run = json!({ "id": "flow", "kind": "run", "revision": 1, "mode": "static", "caller": "busy",
        "title": name, "status": "running", "detail": "Step 2 of 5",
        "createdAt": "2026-12-22T14:10:00.000Z", "updatedAt": "2026-12-22T14:10:00.000Z" });
    let state = json!({ "mode": "local", "standIn": false, "revision": 1, "error": "" });
    let flows = json!({ "revision": 1, "now": 0, "docs": [run], "removed": [], "leases": {},
        "store": "local" });
    let first = chat("first", "12:00", json!({ "title": name }));
    // What the context of the busy one held along its two replies, with a command of so long a name in it.
    let held = json!([9_000, 6_900, 0, 1_300, 0, 90_000, 20_000]);
    let part = json!({ "kind": 5, "name": name, "size": 90_000, "count": 3, "at": 100 });
    let along = json!({ "requests": 3, "points": [[1, 900, held]], "cuts": [] });
    let record = json!({ "window": 1_000_000, "replies": [along, along],
        "one": { "begins": [], "before": [[0, held]], "parts": [part] } });
    let live = [(RUN, "busy"), ("helper-run", "helper")]
        .map(|(run, chat)| json!({ "runId": run, "conversationId": chat }));
    let mut workspace = chats_of(
        vec![busy, helper, done, first],
        json!({ "answers": { "live_runs": live, "workflows_state": state, "workflow_store": flows,
            "manage_pulls": { "branch": name, "pulls": [] },
            "manage_memories": [{}, {}, {}, {}], "manage_context_files": record } }),
    );
    let fleet = &mut workspace["fleet"];
    fleet["computers"][0]["name"] = name.into();
    fleet["accounts"][0]["name"] = name.into();
    workspace
}

/// Whether `text` gives way to a long name as well: what some work came to, how it did against the last time, who helps
/// with it, and the project of a chat in its head.
fn gives_way(text: &str) -> bool {
    text.contains(" and ") || text.ends_with(" than last time") || {
        ["Edited 1 file", "as fast as last time", "2 agents", "atlas"].contains(&text)
    }
}

/// What `Shown::words` has for each time.
const TIME: &str = "a time";

/// Whether a chat too narrow for the rest still has `word` whole: a time, and a command's own word.
fn stays(word: &str) -> bool {
    [TIME, "Ran"].contains(&word)
}

/// Whether `text` says how long something took.
fn is_time(text: &str) -> bool {
    let is_part = |part: &str| {
        let count = part.trim_end_matches(['h', 'm', 's']);
        count.len() + 1 == part.len() && count.bytes().all(|own| own.is_ascii_digit())
    };
    !text.is_empty() && text.split(' ').all(is_part)
}

/// Whether two texts lie on one another.
fn lie_on(one: &Bounds<Pixels>, other: &Bounds<Pixels>) -> bool {
    let wide = one.right().min(other.right()) - one.left().max(other.left());
    let high = one.bottom().min(other.bottom()) - one.top().max(other.top());
    wide > px(1.) && high > px(4.)
}

/// The cards of what the reply started, a chat at work, one that is done and a run, each with how many texts it has: what
/// it is called, how it stands and, of the first, for how long.
const CARDS: [(&str, usize); 3] = [("helper", 3), ("done", 2), ("flow", 2)];

/// What a window shows at one moment.
struct Shown {
    called: String,
    /// What it draws but for its names, by its words, with how wide and how high it is each time it is there.
    beside: BTreeMap<String, Vec<[f32; 2]>>,
    /// The same of the messages alone, in order, but for what gives way. Some times go on meanwhile: that there is one
    /// is all this says of them.
    words: Vec<String>,
    /// What is not as it should be: a time that leaves the part of the window it is in, or that another text lies on, a
    /// word or a time that is broken, a text that ends in the middle of a letter, and what leaves a card or is not on it.
    wrong: Vec<String>,
    is_narrow: bool,
}

impl Shown {
    /// What shows now, in letters `letters` high.
    fn of(called: impl Into<String>, letters: f32, cx: &mut VisualTestContext) -> Self {
        let mut at = |name: &str| place(name, cx);
        let chat = at("message-box").expect("the chat");
        let messages = at("messages/box").expect("its messages");
        let cards = CARDS.map(|(id, _)| {
            at(&format!("busy-said/started/{id}")).unwrap_or_else(|| panic!("no card of {id}"))
        });
        let panel = at("panel");
        let texts = cx.update(|window, _| window.drawn_texts());
        let mut shown = Self {
            called: called.into(),
            beside: BTreeMap::new(),
            words: Vec::new(),
            wrong: Vec::new(),
            is_narrow: false,
        };
        for (nth, (text, at)) in texts.iter().enumerate() {
            let is_line = at.size.height < px(2.2 * letters);
            // All letters are as wide as one another here, and the smallest six tenths as large as the others.
            let least = text.chars().count() as f32 * 0.6 * 0.6 * letters;
            if is_line && !text.contains('…') && at.size.width < px(least - 1.) {
                let own = format!("{text} has less room than it takes: {at:?}");
                shown.wrong.push(own);
            }
            if let Some(card) = cards.iter().find(|card| card.contains(&at.center())) {
                let end = card.bottom_right() + point(px(0.5), px(0.5));
                if at.right() > end.x || at.bottom() > end.y {
                    let own = format!("{text} at {at:?} leaves {card:?}");
                    shown.wrong.push(own);
                }
            }
            // What was cut is what gave way.
            if !text.contains(NAMED) && !text.contains('…') {
                let size = [at.size.width.as_f32(), at.size.height.as_f32()];
                shown.beside.entry(text.clone()).or_default().push(size);
                if messages.contains(&at.center()) && !gives_way(text) {
                    let word = if is_time(text) { TIME } else { text };
                    shown.words.push(word.to_owned());
                    let is_word = text.chars().all(char::is_alphabetic);
                    if is_word && !is_line {
                        shown.wrong.push(format!("{text} is broken at {at:?}"));
                    }
                }
            }
            if !is_time(text) {
                continue;
            }
            // What stands before it on its line ends before it begins.
            if let Some((other, own)) = nth.checked_sub(1).map(|before| &texts[before]) {
                let middle = at.center().y;
                let is_before =
                    own.top() < middle && middle < own.bottom() && own.left() < at.left();
                if is_before && own.right() > at.left() - px(7.) && other != "…" {
                    let own = format!("{other} at {own:?} runs into {text} at {at:?}");
                    shown.wrong.push(own);
                }
            }
            let end = match panel {
                Some(panel) if at.left() >= panel.left() => panel.right(),
                _ if at.left() < chat.left() => chat.left(),
                _ => chat.right(),
            };
            let others = texts.iter().enumerate().filter(|(other, _)| *other != nth);
            let mut on = others.map(|(_, own)| own).filter(|own| lie_on(at, &own.1));
            let on = on.next();
            if at.right() > end + px(0.5) || on.is_some() || !is_line {
                let own = format!("{text} at {at:?} ends at {end}, with {on:?} on it");
                shown.wrong.push(own);
            }
        }
        shown.words.sort();
        for ((id, count), card) in CARDS.into_iter().zip(cards) {
            let held = texts.iter().filter(|(_, at)| card.contains(&at.center()));
            let held: Vec<_> = held.map(|(text, _)| text).collect();
            if held.len() != count {
                shown.wrong.push(format!("the card {id} has {held:?}"));
            }
        }
        shown
    }

    /// What of it is whole in the narrowest chat too.
    fn least(mut self) -> Self {
        self.beside.retain(|text, _| is_time(text) || stays(text));
        self.words.retain(|word| stays(word));
        self.is_narrow = true;
        self
    }
}

/// What the window shows with names called `name`, wherever it tells what a chat does and with every way to show its
/// work, from as wide as most to as narrow as one half of a small screen, and with large letters.
fn shown(name: &str) -> Vec<Shown> {
    let mut cx = TestAppContext::single();
    let (staged, cx) = open(workspace(name), Place::NewChat, &mut cx);
    let mut all = Vec::new();
    // As high as all there is of the chat, or what is out of sight folds, and each file that was read by itself.
    let is_wide = |wide: f32, cx: &mut VisualTestContext| {
        cx.simulate_resize(size(px(wide), px(3200.)));
        settle(cx);
    };
    is_wide(1200., cx);
    cx.update(|_, cx| go(Place::Chat("busy".into()), cx));
    settle(cx);
    // What comes shows at the end of the work, until some seconds later its own line does.
    let search = json!({ "category": "search", "name": "Search the web", "query": name,
        "status": "running" });
    let came = call("came", 6_100_000, search);
    staged.says(RUN, vec![json!({ "kind": "tool", "tool": came["tool"] })]);
    settle(cx);
    assert!(place("busy-said/now", cx).is_some());
    all.push(Shown::of("what came just now", 13., cx));
    // From here on each is there at once, whichever way the work shows.
    cx.update(|_, cx| look::set("do.pace", "live", cx));
    settle(cx);
    click("busy-said/work//looks:read", cx);
    for (wide, letters) in [(1500., 13.), (1000., 13.), (680., 13.), (1100., 18.)] {
        cx.update(|_, cx| look::set("text", letters, cx));
        is_wide(wide, cx);
        for work in ["read", "steps", "all"] {
            cx.update(|_, cx| look::set("chat.work", work, cx));
            settle(cx);
            let called = format!("{work}, {wide} wide, {letters} high");
            all.push(Shown::of(called, letters, cx));
        }
    }
    // Chats so narrow that their words end early.
    let side = cx.update(|_, cx| cx.own().side.width);
    for (letters, aside) in [(13., 440.), (18., 400.), (18., 420.)] {
        cx.update(|_, cx| look::set("text", letters, cx));
        cx.update(|_, cx| look::set("side.width", aside, cx));
        is_wide(900., cx);
        for work in ["read", "steps", "all"] {
            cx.update(|_, cx| look::set("chat.work", work, cx));
            settle(cx);
            let called = format!("{work} beside {aside}, {letters} high");
            all.push(Shown::of(called, letters, cx).least());
        }
    }
    // When it was gives way to who answers.
    cx.update(|_, cx| look::set("side.width", 440., cx));
    settle(cx);
    let who = place("busy-said/who", cx).expect("who answers");
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let texts: Vec<_> = texts.filter(|(_, at)| who.contains(&at.center())).collect();
    // Eight letters of 17 pixels.
    let is_whole = texts[0].1.size.width >= px(8. * 17. * 0.6 - 0.1);
    assert!(texts[0].0 == "Opus 5.6" && is_whole, "{texts:?}");
    cx.update(|_, cx| look::set("side.width", side, cx));
    cx.update(|_, cx| look::set("text", 13., cx));
    cx.update(|_, cx| look::set("chat.work", "read", cx));
    is_wide(1200., cx);
    click("tab/Details", cx);
    let mut details = Shown::of("Details", 13., cx);
    let end = place("panel", cx).unwrap().right();
    for link in ["worktree", "account", "started-by"] {
        let at = place(&format!("details/{link}"), cx).unwrap();
        if at.right() > end {
            let own = format!("the link {link} at {at:?} ends beyond {end}");
            details.wrong.push(own);
        }
    }
    all.push(details);
    click("tab/Context", cx);
    click("context/kind/commands", cx);
    all.push(Shown::of("Context", 13., cx));
    click("context/used", cx);
    all.push(Shown::of("Context along the replies", 13., cx));
    click("context/used", cx);
    click("tab/Work", cx);
    click("tile/time", cx);
    for more in ["chat", "reply"] {
        click(&format!("time/more/{more}"), cx);
    }
    let mut time = Shown::of("Time and cost", 13., cx);
    // Each time is on a line of the name it is of, which is drawn right before it.
    let texts = cx.update(|window, _| window.drawn_texts());
    let named = texts
        .windows(2)
        .filter(|pair| pair[0].0.contains(NAMED) && is_time(&pair[1].0));
    let named: Vec<_> = named
        .filter(|pair| pair[1].1.right() > end - px(40.))
        .collect();
    // The longest call, and the three steps.
    assert_eq!(named.len(), 4, "{named:?}");
    for pair in named {
        let ((name, own), (text, at)) = (&pair[0], &pair[1]);
        let middle = at.center().y;
        if middle < own.top() || middle > own.bottom() {
            let own = format!("{text} at {at:?} is not beside {name} at {own:?}");
            time.wrong.push(own);
        }
    }
    all.push(time);
    all
}

/// Reported on 2026-12-27: "I noticed these cases where the time doesn't has space on the right and it gets
/// stretched". The name of a step kept all of its width, and the time beside it was broken into its letters.
#[test]
fn what_stands_beside_a_name_is_the_same_however_long_that_is() {
    let all = NAMES.map(shown);
    let mut wrong = Vec::new();
    for (name, all) in NAMES.iter().zip(&all) {
        let said = all.iter().flat_map(|own| {
            let own_wrong = own.wrong.iter();
            own_wrong.map(move |text| format!("{:.20}, {}: {text}", name, own.called))
        });
        wrong.extend(said);
    }
    // None is out of sight for want of room, beside a short name either.
    for own in all.iter().flat_map(|all| all.iter()) {
        let work = own.called.split([',', ' ']).next().unwrap_or_default();
        let first = format!("{work}, ");
        let first = all[0].iter().find(|one| one.called.starts_with(&first));
        let Some(first) = first else { continue };
        let mut there = first.words.clone();
        there.retain(|word| !own.is_narrow || stays(word));
        if there != own.words {
            wrong.push(format!("{}: {:?} for {there:?}", own.called, own.words));
        }
    }
    let is_same = |one: &[f32; 2], other: &[f32; 2]| {
        (one[0] - other[0]).abs() < 0.1 && (one[1] - other[1]).abs() < 0.1
    };
    let [short, long @ ..] = &all;
    for long in long {
        for (short, long) in short.iter().zip(long) {
            let place = &short.called;
            for (text, own) in &long.beside {
                let as_short = short.beside.get(text).map_or(&[][..], Vec::as_slice);
                let differs = |size: &&[f32; 2]| !as_short.iter().any(|one| is_same(one, size));
                for size in own.iter().filter(differs).filter(|_| !as_short.is_empty()) {
                    wrong.push(format!("{place}: {text} is {size:?}, and was {as_short:?}"));
                }
            }
            for (text, own) in &short.beside {
                let now = long.beside.get(text).map_or(0, Vec::len);
                if now < own.len() && !gives_way(text) {
                    let was = own.len();
                    wrong.push(format!(
                        "{place}: {text} is there {now} times, and was {was}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // What this is about is there.
    let has = |place: &str, texts: &[&str]| {
        let own = short.iter().find(|own| own.called.starts_with(place));
        let own = &own.unwrap_or_else(|| panic!("there is no {place}")).beside;
        for text in texts {
            let keys = own.keys();
            assert!(own.contains_key(*text), "{place} has no {text}: {keys:?}");
        }
    };
    has("what came", &["Searching the web for"]);
    let steps = ["33m 51s", "49m 46s", "2m 05s", "failed"];
    has("read, 1500 wide", &steps);
    has("read, 1500 wide", &["49m 46s slower than last time"]);
    has("read, 1500 wide", &["Finished", "Step 2 of 5"]);
    has("read, 1500 wide", &["1254–1355", "1,288 places"]);
    has("read beside 440", &["33m 51s", "51m 51s", "2m 05s"]);
    has("steps, 1000 wide", &["Searching the web for"]);
    has("all, 1000 wide", &["Edited", "Ran", "Running", "2m 05s"]);
    let labels = ["Computer", "Branch", "Worktree", "Account", "Started by"];
    has("Details", &labels);
    has("Context", &["Commands", "×3", "90K", "Reply 1", "Reply 2"]);
    has("Context along", &["Given", "1.3K", "5.6K"]);
    has("Time and cost", &["33m 51s", "Longest calls"]);
}

/// What lies right on the page of a sub-agent, by its name there, and what it lies in.
const OF_AGENT: [(&str, &str); 7] = [
    ("whose/before", "chat/whose"),
    ("whose/list", "chat/whose"),
    ("whose/next", "chat/whose"),
    ("plus", "message-box"),
    ("engine", "message-box"),
    ("send", "message-box"),
    ("more", "chat/head"),
];

/// On the page of a sub-agent its own name, that of its chat and what its user wrote give way, and all else there is as
/// beside short ones: what it is, how many work there, what a message waits for, who reads it and the buttons.
#[test]
fn what_a_sub_agents_page_says_is_whole_beside_long_names() {
    let shown = |name: &str| {
        let mut all = workspace(name);
        let busy = &mut all["conversations"][0]["messages"];
        let last = busy.as_array().unwrap().len() - 1;
        let blocks = busy[last]["blocks"].as_array_mut().unwrap();
        let is_holder = |block: &&mut Value| block["tool"]["agents"][0].is_object();
        let holder = blocks.iter_mut().find(is_holder).unwrap();
        holder["tool"]["id"] = "claude:agents".into();
        let told = json!([{ "id": "waits", "text": name }]);
        let agents = holder["tool"]["agents"].as_array_mut().unwrap();
        agents[0]["told"] = told;
        agents[0]["task"] = name.into();
        agents.push(json!({ "id": "over", "name": name, "status": "complete", "task": name,
            "result": name, "startMs": 5_000, "elapsedMs": 4_920_000, "model": "claude-haiku-4-5" }));
        all["queuedMessages"] = json!([{ "id": "queued", "conversationId": "busy", "text": name,
            "from": "win", "at": "2026-12-22T14:40:00.000Z", "about": { "id": "over", "name": name } }]);
        let mut cx = TestAppContext::single();
        let (_, cx) = open(all, Place::NewChat, &mut cx);
        let (mut texts, mut wrong) = (BTreeMap::new(), Vec::new());
        for (wide, letters) in [(1500., 13.), (1000., 13.), (680., 13.), (1100., 18.)] {
            cx.update(|_, cx| look::set("text", letters, cx));
            cx.simulate_resize(size(px(wide), px(1000.)));
            for (id, waits) in [
                ("helper-agent", "told/waits/back"),
                ("over", "with/queued/go"),
            ] {
                let place_of = Place::Agent {
                    chat: "busy".into(),
                    id: id.to_owned().into(),
                };
                cx.update(|_, cx| go(place_of, cx));
                settle(cx);
                let called = format!("{id}, {wide} wide, {letters} high");
                for (own, within) in OF_AGENT.into_iter().chain([(waits, "message-box")]) {
                    let [own, within] = [own, within].map(|name| (name, place(name, cx)));
                    let (Some(at), Some(around)) = (own.1, within.1) else {
                        wrong.push(format!("{called}: there is no {}", own.0));
                        continue;
                    };
                    if at.left() < around.left() || at.right() > around.right() + px(0.5) {
                        wrong.push(format!("{called}: {} at {at:?} leaves {around:?}", own.0));
                    }
                }
                let page = place("chat/head", cx).unwrap();
                let drawn = cx.update(|window, _| window.drawn_texts()).into_iter();
                // The list and the panel beside it say as much elsewhere.
                let drawn = drawn.filter(|(text, at)| {
                    let is_here = at.left() >= page.left() && at.right() <= page.right() + px(0.5);
                    is_here && !text.contains(NAMED) && !text.contains('…')
                });
                for (text, at) in drawn {
                    let size = [at.size.width.as_f32(), at.size.height.as_f32()];
                    let known: &mut Vec<_> = texts.entry((called.clone(), text)).or_default();
                    known.push(size.map(|side| side.round()));
                }
            }
        }
        (texts, wrong)
    };
    let all = NAMES.map(shown);
    for (name, (_, wrong)) in NAMES.iter().zip(&all) {
        assert!(wrong.is_empty(), "{name:.20}: {wrong:#?}");
    }
    let [(short, _), long @ ..] = &all;
    for ((at, text), size) in short.iter().filter(|((_, text), _)| *text != "atlas") {
        for (long, _) in long {
            let own = long.get(&(at.clone(), text.clone()));
            assert_eq!(own, Some(size), "{text} of {at}");
        }
    }
    let has = |text: &str| short.keys().any(|(_, own)| own == text);
    for text in [
        "Sub-agent",
        "After this step",
        "With its chat",
        "1h 22m",
        "1 of 2",
    ] {
        assert!(has(text), "{text} is not there: {:?}", short.keys());
    }
}

/// The name of an account gives way to how its limits stand, which is drawn as beside a short one: beside the chat, where
/// one chooses who answers, and on the page of all accounts.
#[test]
fn how_a_limit_stands_is_whole_beside_long_names() {
    let shown = |name: &str| {
        let at = format::parse("2026-12-22T15:00:00.000Z").unwrap() / 1000;
        // Half-way through each: half of the five hours is expected, and four of the week's days.
        let read = |five: f64, week: f64| {
            let window = |(id, label, minutes, used): (&str, &str, i64, f64)| {
                json!({ "id": id, "label": label, "usedPercent": used, "windowMinutes": minutes,
                    "resetsAt": at + minutes * 30, "model": "" })
            };
            let windows = [
                ("five_hour", "5-hour", 300, five),
                ("seven_day", "Weekly", 10_080, week),
            ];
            json!({ "provider": "claude", "checkedAt": at, "windows": windows.map(window) })
        };
        let mut all = chats_of(vec![chat("first", "12:00", json!({}))], json!({}));
        let account = |id: &str, name: &str| {
            let own = json!({ "id": id, "name": name });
            with(own, json!({ "provider": "claude", "purpose": "personal" }))
        };
        let fleet = &mut all["fleet"];
        fleet["accounts"] = json!([account("me", name), account("spare", &format!("{name} 2"))]);
        let spare = json!({ "id": "other", "environmentId": "win", "accountId": "spare",
            "profile": "isolated" });
        fleet["connections"].as_array_mut().unwrap().push(spare);
        let accounts = &mut all["accounts"];
        accounts["statuses"]["other"] = accounts["statuses"]["mine"].clone();
        accounts["usage"] = json!({ "mine": read(70., 88.), "other": read(10., 34.) });
        let mut cx = TestAppContext::single();
        let (_, cx) = open(all, Place::Chat("first".into()), &mut cx);
        let mut shows = BTreeMap::new();
        for (wide, letters) in [(1500., 13.), (1000., 13.), (1300., 18.)] {
            cx.update(|_, cx| look::set("text", letters, cx));
            cx.simulate_resize(size(px(wide), px(1000.)));
            for place in ["beside the chat", "who answers", "all accounts"] {
                cx.update(|_, cx| match place {
                    "all accounts" => frame::go_usage("limits", cx),
                    _ => go(Place::Chat("first".into()), cx),
                });
                settle(cx);
                match place {
                    "beside the chat" => cx.update(|_, cx| {
                        frame::show_in_panel(Tab::Work, Some(frame::At::new("limits")), cx)
                    }),
                    "who answers" => click("engine", cx),
                    _ => {}
                }
                settle(cx);
                let drawn = cx.update(|window, _| window.drawn_texts()).into_iter();
                let drawn = drawn.filter(|(text, _)| !text.contains(NAMED) && !text.contains('…'));
                for (text, at) in drawn {
                    let known: &mut Vec<_> = shows
                        .entry((format!("{place}, {wide} wide, {letters} high"), text))
                        .or_default();
                    known.push([at.size.width, at.size.height].map(|side| side.as_f32().round()));
                }
                if place == "who answers" {
                    keys("escape", cx);
                }
            }
        }
        shows
    };
    let [short, long @ ..] = NAMES.map(shown);
    for (what, sizes) in &short {
        for long in &long {
            assert_eq!(long.get(what), Some(sizes), "{what:?}");
        }
    }
    let has = |place: &str, text: &str| {
        let mut all = short.keys();
        let is_there = all.any(|(at, own)| at.starts_with(place) && own == text);
        assert!(is_there, "{place} has no {text}: {:?}", short.keys());
    };
    has("beside the chat", "31% over pace");
    has("beside the chat", "57% expected");
    has("beside the chat", "23% under");
    for text in ["20% over", "31% over", "40% under", "23% under"] {
        has("who answers", text);
        has("all accounts", text);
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
    const TITLE: &str = "Read the forecast of the harbour twice a day";
    const BRANCH: &str = "forecast-of-the-harbour-7c0360";
    const STEP: &str = "Draw the wind under the tide at each station";
    const WHY: &str = "Read how the chart is drawn, and by which scale";
    const LESS: &str = "as fast as last time";
    const COMMAND: &str = "node scripts/readings.mjs --stations all --hours 168 --with-gaps";
    const FILE: &str = "TheWindUnderTheTideOfEveryStation.svelte";
    const FOLDERS: &str = "src/charts-by-the-hour-with-gaps/";
    let path = format!("C:\\atlas\\src\\charts-by-the-hour-with-gaps\\{FILE}");
    let tree = json!({ "branch": BRANCH, "folder": "C:\\worktrees\\atlas" });
    let mut busy = chat("busy", "13:00", json!({ "title": TITLE, "worktree": tree }));
    busy["messages"][1] = with(
        busy["messages"][1].take(),
        json!({ "status": "running", "runId": RUN, "durationMs": null,
            "blocks": [
                edited("done", 0, &path),
                ran("ended", 200_000, COMMAND, json!({})),
                edited("edit", 5_100_000, &path),
                ran("why", 5_300_000, COMMAND, json!({ "detail": WHY })),
                ran("quick", 5_500_000, COMMAND, json!({ "detail": WHY, "elapsedMs": 400 })),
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
    let pairs = [
        (STEP, sum),
        (WHY, LESS),
        (LESS, COMMAND),
        (FILE, FOLDERS),
        (TITLE, "atlas"),
        ("atlas", BRANCH),
    ];
    // How often each is whole beside what is cut, and how often it is cut itself.
    let mut times = [[0; 2]; 6];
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
    // One that took no time worth telling says how it did where the others say how long they took.
    let messages = place("messages/box", cx).unwrap();
    let drawn = cx.update(|window, _| window.drawn_texts());
    let ends = |is_one: fn(&str) -> bool| {
        let mut all = drawn
            .iter()
            .filter(|(text, at)| is_one(text) && messages.contains(&at.center()));
        all.next().expect("it is there").1.right()
    };
    let quick = ends(|text| text.ends_with("faster than last time"));
    assert!((quick - ends(is_time)).abs() < px(0.5));
}

/// A number that leaves its label no room stands below that, one that has none itself takes several lines, and nothing is
/// broken within a word.
#[gpui_kit::test]
fn a_number_stands_below_a_label_it_leaves_no_room(cx: &mut TestAppContext) {
    const WIDE: [f32; 3] = [170., 400., 120.];
    let (_, cx) = stage(cx, |_, cx| {
        let lists = WIDE.map(|wide| {
            let label = el("dt").child("Account credit balance");
            let number = el("dd.nums").child("-123.456789 credits");
            let list = el("dl").style(format!("width:{wide}px"));
            list.child(el("div").child(label).child(number))
        });
        kit::page(cx).children(lists).into_any_element()
    });
    let texts = cx.update(|window, _| window.drawn_texts());
    let [label, number, whole, beside, _, long] = [0, 1, 2, 3, 4, 5].map(|at| texts[at].1);
    let line = whole.size.height;
    // In letters that are all alike, `Account credit` is the most a line of 170 pixels has room for.
    assert!(label.size.width >= px(14. * 13. * 0.6 - 0.1) && label.size.height == line * 2.);
    assert!(number.top() >= label.bottom() && number.size.height == line);
    assert!((number.right() - px(WIDE[0])).abs() < px(0.5), "{number:?}");
    assert!(beside.top() == whole.top() && beside.left() > whole.right());
    // `-123.456789`, and `credits` below it.
    assert!(long.size.height == line * 2. && long.right() <= px(WIDE[2] + 0.5));
    assert!(long.size.width >= px(11. * 13. * 0.6 - 0.1), "{long:?}");
}
