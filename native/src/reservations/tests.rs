//! What a user sees and does of what holds this computer, over an app a test plays: the checks of
//! 1.x's tests/reservations.spec.ts that are the window's own.
use super::*;
use crate::{
    chat::{Of, Piece},
    format::{self, Look},
    kit,
    model::{Model, Place, staged::Staged},
    testing::{click, keys, place, reads, settle, silent, stage, stage_page, told_now},
    usage,
};
use gpui_kit::{
    AnyElement, AnyView, ParentElement, Styled, TestAppContext, VisualTestContext, div, prelude::*,
    px,
};
use serde_json::{Value, json};

const NOW: i64 = 1_800_000_000_000;
/// When the measurements its history holds were asked for.
const THEN: i64 = NOW - 6 * 3_600_000;
const GB: i64 = 1 << 30;

fn workspace() -> Value {
    let chat = |id: &str, title: &str| {
        json!({
            "id": id, "title": title,
            "settings": { "provider": "claude", "model": "opus", "reasoning": "",
                "instructions": "" },
            "messages": [
                { "id": format!("{id}-asked"), "role": "user", "blocks": [], "status": "complete" },
                { "id": format!("{id}-reply"), "role": "assistant", "status": "running",
                    "runId": format!("{id}-run"),
                    "blocks": [{ "type": "activity", "text": "", "tool": {
                        "id": "wait", "category": "tool", "name": "Wait for the computer",
                        "status": "running", "operation": "pcWait" } }] },
            ],
        })
    };
    json!({ "conversations": [
        chat("bench", "Chunk benchmark"), chat("art", "Level art"),
        chat("physics", "Physics tuning"),
    ] })
}

/// The page of this computer, or a window with the cards of the reply of `Level art`.
struct Opened<'a> {
    staged: Staged,
    cx: &'a mut VisualTestContext,
}

fn of(cx: &mut App) -> Option<Of> {
    let workspace = cx.model().workspace.clone();
    let chat = workspace.update(cx, |workspace, cx| workspace.hold("art", cx))?;
    Some(Of {
        chat,
        chat_id: "art".into(),
        message: "art-reply".into(),
        last: true,
        read_only: false,
    })
}

fn opened<'a>(state: Value, history: Vec<Value>, cx: &'a mut TestAppContext) -> Opened<'a> {
    let staged = cx.update(|cx| Model::stage(workspace(), NOW, cx));
    keeps(&staged, history);
    let mut reply = None;
    let (_, cx) = stage(cx, move |window, cx| {
        let reply = reply.get_or_insert_with(|| of(cx).expect("the chat is there"));
        let cards: Vec<Piece> = pieces(reply, cx);
        let cards: Vec<AnyElement> = cards.iter().map(|card| (card.draw)(window, cx)).collect();
        let over: Vec<AnyView> = {
            let over = cx.model().nav.read(cx).over();
            over.map(|(_, view)| view.clone()).collect()
        };
        let page = kit::page(cx).put(div().w(px(560.)).children(cards));
        over.into_iter()
            .fold(page, |page, view| page.put(view))
            .into_any_element()
    });
    let mut opened = Opened { staged, cx };
    opened.tells(state);
    opened
}

/// The page Usage has for this computer, whose app tells so of it.
fn page(state: Value, history: Vec<Value>, cx: &mut TestAppContext) -> Opened<'_> {
    let staged = cx.update(|cx| {
        let staged = Model::stage(workspace(), NOW, cx);
        open(cx);
        staged
    });
    keeps(&staged, history);
    let cx = stage_page(cx, usage::page);
    let mut opened = Opened { staged, cx };
    opened.tells(state);
    opened
}

/// Has the app keep these lines of history from now on.
fn keeps(staged: &Staged, history: Vec<Value>) {
    staged.answers("pc_history", move |_| Ok(Value::from(history.clone())));
}

impl Opened<'_> {
    /// The app tells how the computer stands.
    fn tells(&mut self, state: Value) {
        self.cx
            .update(|_, cx| cx.model().client.clone().tell("studio-pc", &state, cx));
        settle(self.cx);
    }

    /// The control whose name ends so.
    fn named(&mut self, end: &str) -> String {
        place("", self.cx);
        self.cx.update(|_, cx| {
            let measures = &cx.global::<crate::ui::Measures>().0;
            let mut names = measures.keys().filter(|name| name.ends_with(end));
            let found = names.next().map(ToString::to_string);
            found.unwrap_or_else(|| panic!("no {end} in {:#?}", measures.keys()))
        })
    }

    /// Where the window went.
    fn place(&mut self) -> Place {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).place().clone())
    }

    /// Fails unless these are read, in this order.
    fn reads(&mut self, expected: &[&str]) {
        let read = reads(self.cx);
        let mut left = read.iter();
        for line in expected {
            assert!(
                left.any(|read| read.contains(line)),
                "{line:?} is not read after what stands before it in {read:#?}"
            );
        }
    }

    /// Fails if this is read.
    fn never(&mut self, line: &str) {
        let read = reads(self.cx);
        assert!(
            !read.iter().any(|read| read.contains(line)),
            "{line:?} is read"
        );
    }

    /// What `of` answers of the running reply.
    fn reply<T>(&mut self, of_it: impl FnOnce(&Of, &mut App) -> T) -> T {
        self.cx.update(|_, cx| {
            let of = of(cx).expect("the chat is there");
            of_it(&of, cx)
        })
    }

    fn cards(&mut self) -> Vec<String> {
        let pieces = self.reply(pieces);
        pieces.iter().map(|piece| piece.key.to_string()).collect()
    }
}

/// How the window writes the time a measurement was asked for.
fn when(at: i64) -> String {
    format!(
        "{} {}",
        format::day(at, NOW),
        format::time(at, Look::Time24)
    )
}

fn measured() -> Value {
    json!({
        "id": "pc-2", "conversationId": "bench", "purpose": "Benchmark of chunk meshing",
        "minutes": 2, "askedAt": THEN + 60_000, "openedAt": THEN + 69_114,
        "endedAt": THEN + 90_000, "endedBy": "release", "waitedMs": 9114, "windowMs": 20_847,
        "lullMs": 4000, "contaminated": true,
        "ranBeside": [
            { "conversationId": "art", "label": "Level step 3 `npm test`", "ms": 3000 },
            { "owner": { "session": "claude-cli" }, "name": "cl.exe", "ms": 8000,
                "cpuAverage": 41, "cpuPeak": 60 },
        ],
        "blockers": [
            { "conversationId": "art", "label": "handing over", "ms": 6344 },
            { "conversationId": "art", "label": "Level step 2 `Start-Sleep -Seconds 15`",
                "ms": 4654 },
        ],
        "others": [],
        "idle": [{ "conversationId": "art", "label": "`python3 watch-pr-comments.py 5201`",
            "ms": 12_000 }],
        "held": { "chats": 1, "ms": 19_400, "refused": 2,
            "causes": [{ "conversationId": "art", "label": "handing over", "ms": 5000 }] },
        "asks": [{ "conversationId": "art", "readMs": 1887, "endedMs": 6344,
            "ended": "handed over",
            "programs": [{ "name": "UnrealEditor.exe", "outcome": "closed" }] }],
        "stopped": [{ "by": "bench", "conversationId": "gone", "background": true,
            "programs": [{ "name": "node.exe", "outcome": "ended" }] }],
        "frozen": [{ "conversationId": "art", "name": "ShaderCompileWorker.exe",
            "processes": 3 }],
        "machine": {
            "samples": 10, "cpuAverage": 42.3, "cpuPeak": 55, "holderAverage": 2.8,
            "insideWsl": true, "othersAverage": 39.5, "othersPeak": 52, "memoryTotal": 64 * GB,
            "memoryUsedPeak": 33 * GB, "memoryAvailableLeast": 24 * GB,
            "programs": [
                { "name": "cl.exe", "owner": "user", "processes": 2, "cpuAverage": 5.1,
                    "cpuPeak": 21, "memoryPeak": 2 * GB },
                { "name": "UnrealEditor.exe", "owner": { "chat": "art" }, "processes": 1,
                    "cpuAverage": 2, "cpuPeak": 4, "memoryPeak": 14 * GB },
                { "name": "vmmemWSL", "owner": "wsl", "processes": 1, "cpuAverage": 1,
                    "cpuPeak": 3, "memoryPeak": 6 * GB },
            ],
        },
    })
}

/// One that ended before its window opened, kept before hand-overs were recorded.
fn unopened() -> Value {
    json!({
        "id": "pc-1", "conversationId": "bench", "purpose": "Profile the build", "minutes": null,
        "askedAt": THEN, "openedAt": null, "endedAt": THEN + 30_000, "endedBy": "reply",
        "waitedMs": null, "windowMs": null,
        "blockers": [{ "conversationId": "art", "label": "`cargo build`", "ms": 30_000 }],
        "others": [], "held": { "chats": 0, "ms": 0, "refused": 0, "causes": [] },
        "machine": { "samples": 0, "cpuAverage": 0, "cpuPeak": 0, "holderAverage": 0,
            "othersAverage": 0, "othersPeak": 0, "memoryTotal": 0, "memoryUsedPeak": 0,
            "memoryAvailableLeast": null, "programs": [] },
    })
}

fn landed() -> Value {
    json!({
        "kind": "turn", "id": "turn-0", "conversationId": "art",
        "name": "the landing of github.com/simpx-tech/bluevox", "landing": true,
        "purpose": "Merge and push", "askedAt": THEN + 100_000, "grantedAt": THEN + 105_000,
        "endedAt": THEN + 160_000, "endedBy": "release", "waitedMs": 5000, "heldMs": 55_000,
        "waiting": 0,
    })
}

fn history() -> Vec<Value> {
    vec![
        unopened(),
        measured(),
        landed(),
        json!("a line that is not a record"),
    ]
}

/// A measurement that waits for other work, a build that runs and one that waits, and a landing
/// turn with a chat in line for it.
fn busy() -> Value {
    let turn = |id: &str, chat: &str, asked: i64| {
        json!({ "id": id, "name": "the landing of github.com/simpx-tech/bluevox", "landing": true,
            "conversationId": chat, "purpose": "Final pipeline and push", "askedAt": asked })
    };
    let mut held = turn("turn-1", "bench", NOW - 60_000);
    held["grantedAt"] = json!(NOW - 60_000);
    json!({
        "reservations": [{
            "id": "pc-3", "conversationId": "bench", "purpose": "Benchmark again",
            "phase": "draining", "askedAt": NOW - 5000, "held": 1,
            "waitingFor": [
                { "conversationId": "art", "label": "`npm test`", "since": NOW - 5000 },
                { "conversationId": "art", "label": "handing over", "handOver": true },
            ],
        }],
        "waiting": ["physics"],
        "waits": [{ "conversationId": "physics", "since": NOW - 4000,
            "label": "Run the physics tests `npm test -- physics`" }],
        "works": [{ "conversationId": "bench", "weight": "build", "bytes": 12 * GB,
            "since": NOW - 120_000, "label": "Build the editor `Tools/Build.ps1 -Editor`" }],
        "builds": {
            "running": [
                { "conversationId": "bench",
                    "label": "Build the editor `Tools/Build.ps1 -Editor`" },
                { "label": "A build of yours: cl.exe with 6 compilers" },
            ],
            "available": 6 * GB,
        },
        "turns": [held, turn("turn-2", "art", NOW - 30_000)],
        "slots": [{ "conversationId": "art", "label": "`Tools/Build.ps1`", "since": NOW - 10_000,
            "why": "memory", "need": 9 * GB }],
    })
}

#[gpui_kit::test]
fn the_page_tells_who_holds_the_computer_and_what_waits(cx: &mut TestAppContext) {
    let mut opened = page(busy(), Vec::new(), cx);
    opened.reads(&[
        "Builds, tests and measurements",
        "Benchmark again, Chunk benchmark, other chats’ new commands wait until what they run ends, \
         Waits, 5s",
        "npm test, Level art, the measurement waits for it, Runs, 5s",
        "Level art, asked to hand over what it holds, Runs",
        "Run the physics tests npm test -- physics, Physics tuning, waits for the measurement, 4s",
        "Build the editor Tools/Build.ps1 -Editor, Chunk benchmark, 12 GB set aside, Runs, 2m 00s",
        "A build of yours: cl.exe with 6 compilers",
        "Tools/Build.ps1, Level art",
        "Landing of github.com/simpx-tech/bluevox, Chunk benchmark, Final pipeline and push, Holds it, \
         1m 00s",
    ]);
    opened.never("Nothing runs now.");
    assert_eq!(silent(opened.cx), Vec::<String>::new());
    // A line of a chat opens it.
    click("pc/pc-3", opened.cx);
    assert_eq!(opened.place(), Place::Chat("bench".into()));
}

#[test]
fn the_page_says_what_memory_is_free_for_more_builds() {
    let says = |available: Value| {
        let mut state = busy();
        state["builds"]["available"] = available;
        super::page::free_for_builds(&serde_json::from_value(state).unwrap())
    };
    assert_eq!(says(json!(6 * GB)).unwrap(), "6.0 GB free for more builds");
    assert_eq!(says(json!(0)).unwrap(), "No memory free for more builds");
    assert_eq!(says(Value::Null), None);
}

#[gpui_kit::test]
fn each_measurement_it_kept_opens_and_tells_why_it_waited(cx: &mut TestAppContext) {
    let mut opened = page(json!({}), history(), cx);
    let (first, second) = (when(THEN + 60_000), when(THEN));
    opened.reads(&[
        &format!("Benchmark of chunk meshing, Chunk benchmark, {first}, other work ran beside it"),
        &format!("Profile the build, Chunk benchmark, {second}, never opened"),
        &format!(
            "Landing of github.com/simpx-tech/bluevox, Level art, Merge and push, {first}, waited 5s, \
             Held, 55s"
        ),
    ]);

    // One: why it waited, who handed over, what was stopped, how busy it all was.
    click("record/0", opened.cx);
    opened.reads(&[
        "Dialog Benchmark of chunk meshing",
        &format!("Chunk benchmark, {first}. Released. Other work ran beside it."),
        "Waited to start",
        "Measured",
        "Other chats waited",
        "Ran beside it",
        "Level art · Level step 3 npm test, 3s",
        "Claude Code outside Agent Studio · cl.exe, 41% of the CPU, 8s",
        "Before it opened",
        "Level art, handing over, 6",
        "Level step 2 Start-Sleep -Seconds 15, Level art, 4",
        "Handed over",
        "UnrealEditor.exe closed",
        "Stopped",
        "Another chat, node.exe ended, background work stopped",
        "Held until it ended",
        "Level art, ShaderCompileWorker.exe ×3",
        "While it was open",
        "CPU, 55% at most, 42%",
        "This chat, with WSL, 2.8%",
        "Everything else, 52% at most, 40%",
        "Memory, of 64 GB, 33 GB",
        "cl.exe ×2, Yours, 21% at most, 2.0 GB of memory, 5.1%",
        "Other chats’ idle work",
        "python3 watch-pr-comments.py 5201, Level art, 12s",
        "Why other chats waited",
        "Level art, handing over, 5s",
    ]);
    assert_eq!(silent(opened.cx), Vec::<String>::new());

    // The one before, which never opened.
    click("earlier", opened.cx);
    opened.reads(&[
        "Dialog Profile the build",
        &format!("Chunk benchmark, {second}. Its reply ended."),
        "Never opened",
        "cargo build, Level art, 30s",
    ]);
    opened.never("While it was open");
    click("earlier", opened.cx);
    opened.reads(&["Dialog Profile the build"]);
    click("later", opened.cx);
    opened.reads(&["Dialog Benchmark of chunk meshing"]);
    keys("escape", opened.cx);
    opened.never("Dialog");
    click("record/0", opened.cx);
    click("record/chat", opened.cx);
    assert_eq!(opened.place(), Place::Chat("bench".into()));
}

#[gpui_kit::test]
fn one_that_ends_joins_the_history(cx: &mut TestAppContext) {
    let mut opened = page(busy(), history(), cx);
    let asked = opened.staged.asked("pc_history").len();
    let mut again = measured();
    again["id"] = json!("pc-3");
    again["purpose"] = json!("Benchmark again");
    again["askedAt"] = json!(THEN + 120_000);
    again["endedAt"] = json!(THEN + 150_000);
    keeps(&opened.staged, [history(), vec![again]].concat());
    opened.tells(json!({ "reservations": [] }));
    assert_eq!(opened.staged.asked("pc_history").len(), asked + 1);
    let last = format!("Benchmark again, Chunk benchmark, {}", when(THEN + 120_000));
    opened.reads(&[&last, "Benchmark of chunk meshing"]);
    opened.never("other chats’ new commands wait");
    // Nothing ended since: nothing is read again.
    opened.tells(json!({ "reservations": [], "waiting": ["art"] }));
    assert_eq!(opened.staged.asked("pc_history").len(), asked + 1);
}

#[gpui_kit::test]
fn nothing_kept_and_a_history_that_cannot_be_read_are_said(cx: &mut TestAppContext) {
    let mut opened = page(json!({}), Vec::new(), cx);
    opened.reads(&["Nothing runs now."]);
    opened
        .staged
        .answers("pc_history", |_| Err("The file is locked.".into()));
    opened.tells(busy());
    opened.tells(json!({}));
    opened.reads(&["The history could not be read."]);
}

#[gpui_kit::test]
fn a_running_reply_tells_what_it_waits_for_and_then_what_it_runs(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), Vec::new(), cx);
    assert_eq!(opened.cards(), [""; 0]);
    let marks = |opened: &mut Opened| {
        opened.reply(|_, cx| {
            let marks = marks(&["art"], cx);
            marks
                .into_iter()
                .map(|mark| (mark.kind, mark.title))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(marks(&mut opened), []);

    // Another chat reserved the computer: a card says so of the call that waits.
    let reserved = json!({
        "id": "pc-1", "conversationId": "gone", "purpose": "Frame timing", "phase": "draining",
        "askedAt": NOW, "held": 1,
        "waitingFor": [{ "conversationId": "bench", "since": NOW - 90_000,
            "label": "Rebuild the candidate `Build.ps1 -Candidate`" }],
    });
    opened.tells(json!({
        "reservations": [reserved], "waiting": ["art"],
        "waits": [{ "conversationId": "art", "since": NOW - 30_000,
            "label": "Run the tests `npm test`" }],
    }));
    assert_eq!(opened.cards(), ["art-reply/hold"]);
    let live = opened.reply(|of, cx| live_label(of, cx)).unwrap();
    assert_eq!(
        (live.says.as_ref(), live.sign),
        ("Waiting for the computer", LiveSign::Waits)
    );
    let on_row = marks(&mut opened);
    assert_eq!(on_row[0].0, MarkKind::Waiting);
    assert_eq!(
        on_row[0].1.as_ref(),
        "Waiting for the computer: Another chat reserved it: Frame timing"
    );
    opened.reads(&[
        "Status",
        "Label Waiting for the computer",
        "Label Run the tests npm test",
        "Label Another chat reserved the computer to measure: Frame timing",
        "Label 30s",
        "Button What runs",
    ]);

    // Its build waits for a slot, then runs: the card of the wait gives way to the quiet one.
    let label = "Build the candidate `Tools/Build.ps1 -Candidate`";
    opened.tells(json!({
        "slots": [{ "conversationId": "art", "label": label, "since": NOW - 65_000,
            "why": "processor" }],
        "builds": { "running": [{ "label": "A build of yours: cl.exe with 6 compilers" }] },
    }));
    opened.reads(&[
        "Label Waiting for a build slot",
        "Label Build the candidate Tools/Build.ps1 -Candidate",
        "Label A build of yours: cl.exe with 6 compilers",
        "Label The builds running keep the processor busy",
        "Label 1m 05s",
    ]);
    opened.tells(json!({
        "works": [{ "conversationId": "art", "weight": "build", "label": label, "since": NOW,
            "bytes": 9 * GB, "waitedMs": 21_400 }],
        "slots": [{ "conversationId": "physics", "label": "`Tools/Build.ps1`", "since": NOW,
            "why": "memory", "need": 10 * GB }],
    }));
    // What it builds its step says.
    assert_eq!(opened.cards(), [""; 0]);
    assert_eq!(opened.reply(|of, cx| live_label(of, cx)), None);
    assert_eq!(marks(&mut opened)[0].0, MarkKind::Build);

    // Nothing is left of it once it ended.
    opened.tells(json!({}));
    assert_eq!(opened.cards(), [""; 0]);
    assert_eq!(marks(&mut opened), []);
}

/// What waits for a slot starts at once where its user has it, on its reply and on the page, and says why
/// where it cannot. What a measurement holds is not offered that.
#[gpui_kit::test]
fn a_build_that_waits_can_be_run_now(cx: &mut TestAppContext) {
    let slot = json!({ "id": "slot-7", "conversationId": "art", "label": "`cargo build`",
        "since": NOW - 10_000, "why": "slots" });
    let waits = json!({ "slots": [slot] });
    let mut opened = opened(waits, Vec::new(), cx);
    opened.staged.answers("pc_run_now", |_| Ok(Value::Null));
    let run = opened.named("hold/run");
    click(&run, opened.cx);
    assert_eq!(
        opened.staged.asked("pc_run_now"),
        [json!({ "id": "slot-7" })]
    );
    let measures = json!({ "id": "r", "conversationId": "bench", "purpose": "Frames",
        "phase": "open", "askedAt": NOW - 60_000 });
    opened.tells(json!({ "slots": [slot], "reservations": [measures], "revision": 2 }));
    assert!(
        place(&run, opened.cx).is_none(),
        "it would spoil the measurement"
    );
}

#[gpui_kit::test]
fn the_page_runs_a_build_that_waits(cx: &mut TestAppContext) {
    let slot = json!({ "id": "slot-7", "conversationId": "art", "label": "`cargo build`",
        "since": NOW - 10_000, "why": "slots" });
    let page = page(json!({ "slots": [slot] }), Vec::new(), cx);
    page.staged
        .answers("pc_run_now", |_| Err("It no longer waits.".into()));
    click("pc/slot/0/run", page.cx);
    assert_eq!(page.staged.asked("pc_run_now").len(), 1);
    assert_eq!(told_now(page.cx).as_deref(), Some("It no longer waits."));
}

/// The page tells of every build and test that has a place, once each, whether or not anything waits.
#[gpui_kit::test]
fn the_page_tells_what_runs_though_nothing_waits(cx: &mut TestAppContext) {
    let build = "Build it `cargo build`";
    let running = |chat: &str, label: &str| json!({ "conversationId": chat, "label": label, "since": NOW - 61_000 });
    let page = page(
        json!({
            "works": [{ "conversationId": "art", "weight": "build", "label": build,
                "since": NOW - 61_000 }],
            "heavy": { "most": 8, "running": [running("art", build), running("art", "`vitest`"),
                running("ui", "`ninja`")] },
            "builds": { "running": [
                { "conversationId": "ui", "label": "ninja.exe with 3 compilers", "inHeavy": true },
                { "conversationId": "ui", "label": "cmd.exe with 2 compilers" },
                { "label": "A build of yours: cl.exe with 6 compilers" },
            ] },
        }),
        Vec::new(),
        cx,
    );
    let shown = reads(page.cx);
    let row = |one: &&String| one.starts_with("Button") || one.starts_with("ListItem");
    let rows: Vec<&String> = shown.iter().filter(row).collect();
    let times = |text: &str| rows.iter().filter(|one| one.contains(text)).count();
    assert_eq!((times("cargo build"), times("vitest")), (1, 1), "{rows:?}");
    // By its program, and not by its compilers again, but for those it did not start.
    assert_eq!((times("ninja"), times("compilers")), (1, 2), "{rows:?}");
    assert_eq!(times("1m 01s"), 3, "{rows:?}");
}

/// Each row starts what it shows, also where a chat waits with several, and offers it for nothing that a
/// measurement holds.
#[gpui_kit::test]
fn each_row_that_waits_starts_its_own(cx: &mut TestAppContext) {
    let slot = |id: &str, why: &str| {
        json!({ "id": id, "conversationId": "art", "label": "`cargo build`",
            "since": NOW - 10_000, "why": why })
    };
    let slots = [
        slot("slot-7", "busy"),
        slot("heavy-8", "busy"),
        slot("heavy-9", "computer"),
    ];
    let page = page(json!({ "slots": slots }), Vec::new(), cx);
    page.staged.answers("pc_run_now", |_| Ok(Value::Null));
    click("pc/slot/1/run", page.cx);
    assert_eq!(
        page.staged.asked("pc_run_now"),
        [json!({ "id": "heavy-8" })]
    );
    assert!(place("pc/slot/0/run", page.cx).is_some());
    assert!(place("pc/slot/2/run", page.cx).is_none());
}

#[gpui_kit::test]
fn a_card_leads_to_what_runs_on_this_computer(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), Vec::new(), cx);
    opened.tells(json!({
        "slots": [{ "conversationId": "art", "label": "`Tools/Build.ps1`", "since": NOW,
            "why": "slots" }],
    }));
    let name = opened.named("/what-runs");
    click(&name, opened.cx);
    assert_eq!(opened.place(), Place::Usage);
    let page = opened
        .cx
        .update(|_, cx| cx.model().nav.read(cx).page(&Place::Usage));
    assert_eq!(page, "computer");
}
