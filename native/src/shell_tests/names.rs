//! What stands beside a name, as how long something took: it is drawn as beside a short one however long the
//! name is, which gives way to it. A window with short names and the same with long ones are held to each other.
use super::{chat, chats_of, go, open};
use crate::{
    kit::{self, el},
    look::{self, HasLook},
    model::Place,
    testing::{click, place, settle, stage},
};
use gpui_kit::{Bounds, IntoElement, Pixels, TestAppContext, VisualTestContext, point, px, size};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const RUN: &str = "busy-run";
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
    let bad = json!({ "status": "error", "elapsedMs": 3_111_000,
        "output": { "lines": 1, "bytes": 4, "exitCode": 1 } });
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
    let does = ran("does", 0, name, json!({ "status": "running" }));
    helper["messages"][1] = with(
        helper["messages"][1].take(),
        json!({ "status": "running", "durationMs": null, "blocks": [does] }),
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

/// Whether `text` gives way to a long name as well: what some work came to, how it did against the last time, who helps
/// with it, and the project of a chat in its head.
fn gives_way(text: &str) -> bool {
    text.contains(" and ") || text.ends_with(" than last time") || {
        ["Edited 1 file", "as fast as last time", "2 agents", "atlas"].contains(&text)
    }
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

/// What a window shows at one moment.
struct Shown {
    called: String,
    /// What it draws but for its names, by its words, with how wide and how high it is each time it is there.
    beside: BTreeMap<String, Vec<[f32; 2]>>,
    /// The same of the messages alone, in order, but for what gives way. Some times go on meanwhile: that there is one
    /// is all this says of them.
    words: Vec<String>,
    /// What is not as it should be: a time that leaves the part of the window it is in, or that another text lies on, a
    /// word that is broken, and what leaves the card of a chat.
    wrong: Vec<String>,
}

impl Shown {
    /// What shows now, in letters `letters` high.
    fn of(called: impl Into<String>, letters: f32, cx: &mut VisualTestContext) -> Self {
        let mut at = |name: &str| place(name, cx);
        let chat = at("message-box").expect("the chat");
        let messages = at("messages/box").expect("its messages");
        let card = at("busy-said/started/helper").expect("the chat it started");
        let panel = at("panel");
        let texts = cx.update(|window, _| window.drawn_texts());
        let mut shown = Self {
            called: called.into(),
            beside: BTreeMap::new(),
            words: Vec::new(),
            wrong: Vec::new(),
        };
        for (nth, (text, at)) in texts.iter().enumerate() {
            let end = card.bottom_right() + point(px(0.5), px(0.5));
            let leaves = at.right() > end.x || at.bottom() > end.y;
            if card.contains(&at.center()) && leaves {
                shown
                    .wrong
                    .push(format!("{text} at {at:?} leaves {card:?}"));
            }
            // What was cut is what gave way.
            if !text.contains(NAMED) && !text.contains('…') {
                let size = [at.size.width.as_f32(), at.size.height.as_f32()];
                shown.beside.entry(text.clone()).or_default().push(size);
                if messages.contains(&at.center()) && !gives_way(text) {
                    let word = if is_time(text) { "a time" } else { text };
                    shown.words.push(word.to_owned());
                    let is_word = text.chars().all(char::is_alphabetic);
                    if is_word && at.size.height > px(2.2 * letters) {
                        shown.wrong.push(format!("{text} is broken at {at:?}"));
                    }
                }
            }
            if !is_time(text) {
                continue;
            }
            let end = match panel {
                Some(panel) if at.left() >= panel.left() => panel.right(),
                _ if at.left() < chat.left() => chat.left(),
                _ => chat.right(),
            };
            let others = texts.iter().enumerate().filter(|(other, _)| *other != nth);
            let mut on = others.map(|(_, own)| own).filter(|own| lie_on(at, &own.1));
            let on = on.next();
            if at.right() > end + px(0.5) || on.is_some() {
                let own = format!("{text} at {at:?} ends at {end}, with {on:?} on it");
                shown.wrong.push(own);
            }
        }
        shown.words.sort();
        shown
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
    // Its entries are there at once whenever they show another way.
    cx.update(|_, cx| look::set("do.pace", "live", cx));
    cx.update(|_, cx| go(Place::Chat("busy".into()), cx));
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
    // As narrow as a chat gets, when it was gives way to who answers.
    let side = cx.update(|_, cx| cx.own().side.width);
    cx.update(|_, cx| look::set("side.width", 440., cx));
    is_wide(900., cx);
    let who = place("busy-said/who", cx).expect("who answers");
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let texts: Vec<_> = texts.filter(|(_, at)| who.contains(&at.center())).collect();
    assert_eq!(texts[0].0, "Opus 5.6", "{texts:?}");
    cx.update(|_, cx| look::set("side.width", side, cx));
    cx.update(|_, cx| look::set("text", 13., cx));
    cx.update(|_, cx| look::set("chat.work", "read", cx));
    cx.update(|_, cx| look::set("do.pace", "calm", cx));
    is_wide(1200., cx);
    // What comes shows at the end of the work until its own line does.
    let search = json!({ "category": "search", "name": "Search the web", "query": name,
        "status": "running" });
    let came = call("came", 6_100_000, search);
    staged.says(RUN, vec![json!({ "kind": "tool", "tool": came["tool"] })]);
    settle(cx);
    all.push(Shown::of("what came just now", 13., cx));
    click("tab/Details", cx);
    all.push(Shown::of("Details", 13., cx));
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
    all.push(Shown::of("Time and cost", 13., cx));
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
        let way = own.called.split(',').next().unwrap_or_default();
        let first = all[0]
            .iter()
            .find(|other| other.called.starts_with(&format!("{way},")));
        if let Some(first) = first.filter(|first| first.words != own.words) {
            let (here, there) = (&own.words, &first.words);
            wrong.push(format!("{}: {here:?} for {there:?}", own.called));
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
                let differs = |size: &&[f32; 2]| !as_short.iter().any(|one| is_same(one, *size));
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
    let steps = ["33m 51s", "49m 46s", "30m 00s", "2m 05s", "failed"];
    has("read, 1500 wide", &steps);
    has("read, 1500 wide", &["49m 46s slower than last time"]);
    has("steps, 1000 wide", &["Running", "2h 0m", "30m 00s"]);
    has("all, 1000 wide", &["Edited", "Ran", "Running", "2m 05s"]);
    has("what came", &["Searching the web for"]);
    let labels = ["Computer", "Branch", "Worktree", "Account", "Started by"];
    has("Details", &labels);
    has("Time and cost", &["33m 51s", "Longest calls"]);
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
        (WHY, COMMAND),
        (FILE, FOLDERS),
        (TITLE, "atlas"),
        ("atlas", BRANCH),
    ];
    // How often each is whole beside what is cut, and how often it is cut itself.
    let mut times = [[0; 2]; 5];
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

/// Where a number leaves its label little room, both are broken between their words alone.
#[gpui_kit::test]
fn a_label_and_its_number_keep_their_words(cx: &mut TestAppContext) {
    let (_, cx) = stage(cx, |_, cx| {
        let label = el("dt").child("Account credit balance");
        let number = el("dd.nums").child("-123.456789 credits");
        let list = el("dl").style("width:170px");
        let list = list.child(el("div").child(label).child(number));
        kit::page(cx).child(list).into_any_element()
    });
    let texts = cx.update(|window, _| window.drawn_texts());
    let of = |begins: &str| {
        let own = texts.iter().find(|(text, _)| text.starts_with(begins));
        own.unwrap_or_else(|| panic!("no {begins}: {texts:?}")).1
    };
    let (label, number) = (of("Account"), of("-123"));
    // So wide are the longest words of the two, in letters that are all alike.
    let letter = 13. * 0.6;
    assert!(label.size.width >= px(7. * letter - 0.1), "{label:?}");
    assert!(number.size.width >= px(11. * letter - 0.1), "{number:?}");
    assert!(label.right() <= number.left() && number.right() <= px(170.5));
}
