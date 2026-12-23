//! What a user sees and does of what holds this computer, over an app a test plays: the checks of
//! 1.x's tests/reservations.spec.ts that are the window's own.
use super::*;
use crate::{
    chat::{Of, Piece},
    format::{self, Look},
    model::{Model, Place, staged::Staged},
    testing::{click, keys, place, reads, settle, stage},
};
use gpui_kit::{
    AnyView, Modifiers, ParentElement, Styled, TestAppContext, VisualTestContext, div, point,
    prelude::*, px, size,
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

/// A window that holds the gauge, the cards of the reply of `Level art` and what lies over them.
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
        div()
            .size_full()
            .children(button(cx))
            .child(div().w(px(560.)).children(cards))
            .children(over)
            .into_any_element()
    });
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

    fn opens(&mut self) {
        self.cx.update(|_, cx| open(cx));
        settle(self.cx);
    }

    fn is_open(&mut self) -> bool {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).is_open("reservations"))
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
                left.any(|read| read == line),
                "{line:?} is not read after what stands before it in {read:#?}"
            );
        }
    }

    /// Fails if this is read.
    fn never(&mut self, line: &str) {
        let read = reads(self.cx);
        assert!(!read.iter().any(|read| read == line), "{line:?} is read");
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
    format!("{} {}", format::day(at, NOW), format::time(at, Look::Time2))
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
            "slots": 1, "available": 6 * GB,
        },
        "turns": [held, turn("turn-2", "art", NOW - 30_000)],
        "slots": [{ "conversationId": "art", "label": "`Tools/Build.ps1`", "since": NOW - 10_000,
            "why": "slots" }],
    })
}

#[gpui_kit::test]
fn the_window_tells_who_holds_the_computer_and_what_waits(cx: &mut TestAppContext) {
    let mut opened = opened(busy(), Vec::new(), cx);
    opened.reads(&[
        "Button Computer reserved: Benchmark again · Chunk benchmark · Waiting for 1 command and 1 \
         chat to hand over · 1 chat waits · 1 build runs · 1 build waits for a slot · 1 chat waits \
         for a turn",
    ]);
    click("reservations-gauge", opened.cx);
    opened.reads(&[
        "Region The computer",
        "Heading The computer",
        "Label Waiting to start",
        "Label Reserved by Chunk benchmark",
        "Label Reserved for 5.0s",
        "Button Open chat",
        "Label Benchmark again",
        "Label Other chats' new commands and tool calls wait. It measures once the work below ends.",
        "Heading Its measurement waits for",
        "ListItem Level art npm test 5s",
        "Button Open Level art",
        "ListItem Level art Asked to hand over what it holds",
        "Heading Waiting for it · 1",
        "ListItem Physics tuning Run the physics tests npm test -- physics 4s",
        "Region Builds and runs",
        "Heading Builds and runs · 1 build at once · 6.0 GB free",
        "Heading Running · 2",
        "ListItem Chunk benchmark Build the editor Tools/Build.ps1 -Editor 12 GB 2m 0s",
        "ListItem A build of yours: cl.exe with 6 compilers",
        "Heading Waiting · 1",
        "ListItem Level art Tools/Build.ps1 One build runs at a time here 10s",
        "Region Landing of github.com/simpx-tech/bluevox",
        "Label Held",
        "Label By Chunk benchmark",
        "Label Held for 1m 0s",
        "Label Final pipeline and push",
        "Heading Waiting for it · 1",
        "ListItem Level art Final pipeline and push 30s",
    ]);
    opened.never("Label No reservations yet.");
}

#[gpui_kit::test]
fn each_measurement_it_kept_opens_and_tells_why_it_waited(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), history(), cx);
    opened.opens();
    let (first, second) = (when(THEN + 60_000), when(THEN));
    let row = |purpose: &str, when: &str, ends: &str| {
        format!("Button {purpose} · Chunk benchmark · {when} {ends}")
    };
    let turn = when(THEN + 100_000);
    opened.reads(&[
        "ListItem Measurements 2 20.8s measuring",
        "ListItem Ran beside other work 1 of 2",
        "ListItem Waited to start 39.1s",
        "ListItem Other chats waited 19.4s 2 commands",
        "Heading History",
        &row("Benchmark of chunk meshing", &first, "30.0s 40%"),
        &row("Profile the build", &second, "30.0s"),
        "Heading Turns",
        &format!(
            "ListItem Landing of github.com/simpx-tech/bluevox Level art · Merge and push · {turn} \
             · held 55.0s · waited 5.0s"
        ),
    ]);

    // One: why it waited, who handed over, what was stopped, how busy it all was.
    click("record-0", opened.cx);
    opened.reads(&[
        "Button All",
        "Button Earlier reservation",
        "Label 2 of 2",
        "Button Later reservation",
        "Label Benchmark of chunk meshing",
        &format!("Label Chunk benchmark · {first} · Released"),
        "Button Open chat",
        "ListItem Waited to start 9.1s",
        "ListItem Measuring 20.8s",
        "ListItem Other chats waited 19.4s 1 chat · 2 commands",
        "ListItem Other programs' CPU 40% 52% at most",
        "ListItem Measurement Ran beside other work",
        "Heading Ran beside it",
        "ListItem Level art · Level step 3 npm test 3.0s",
        "ListItem Claude Code outside Agent Studio · cl.exe 8.0s 41%",
        "Heading Before it opened",
        "ListItem Level art · handing over 6.3s",
        "ListItem Level art · Level step 2 Start-Sleep -Seconds 15 4.7s",
        "Heading Hand-overs",
        "ListItem Level art Handed over after 6.3s · read after 1.9s · UnrealEditor.exe closed",
        "Heading Stopped",
        "ListItem Another chat node.exe ended, background work stopped",
        "Heading Held until it ended",
        "ListItem Level art ShaderCompileWorker.exe ×3",
        "Heading While it was open",
        "ListItem CPU 42% · 55% at most",
        "ListItem This chat 2.8% · with WSL",
        "ListItem Everything else 40% · 52% at most",
        "ListItem Memory 33 GB of 64 GB",
        "ListItem cl.exe ×2 · Yours 5.1% · 21% 2.0 GB",
        "ListItem UnrealEditor.exe · Level art 2.0% · 4.0% 14 GB",
        "ListItem vmmemWSL · WSL 1.0% · 3.0% 6.0 GB",
        "Heading Other chats' idle work",
        "ListItem Level art python3 watch-pr-comments.py 5201 · 12.0s",
        "Heading Why other chats waited",
        "ListItem Level art · handing over 5.0s",
    ]);

    // The one before, which never opened, and back to all.
    click("earlier", opened.cx);
    opened.reads(&[
        "Label 1 of 2",
        "Label Profile the build",
        &format!("Label Chunk benchmark · {second} · Its reply ended"),
        "ListItem Measuring Never opened",
        "ListItem Level art · cargo build 30.0s",
    ]);
    opened.never("Heading While it was open");
    click("all", opened.cx);
    opened.reads(&["Heading History"]);
}

#[gpui_kit::test]
fn one_that_ends_joins_the_history(cx: &mut TestAppContext) {
    let mut opened = opened(busy(), history(), cx);
    opened.opens();
    let asked = opened.staged.asked("pc_history").len();
    let mut again = measured();
    again["id"] = json!("pc-3");
    again["purpose"] = json!("Benchmark again");
    again["askedAt"] = json!(THEN + 120_000);
    again["endedAt"] = json!(THEN + 150_000);
    keeps(&opened.staged, [history(), vec![again]].concat());
    opened.tells(json!({ "reservations": [] }));
    assert_eq!(opened.staged.asked("pc_history").len(), asked + 1);
    let first = format!(
        "Button Benchmark again · Chunk benchmark · {} 30.0s 40%",
        when(THEN + 120_000)
    );
    opened.reads(&[
        "Button Reservations",
        "ListItem Measurements 3 41.7s measuring",
        &first,
    ]);
    opened.never("Region The computer");
    // Nothing ended since: nothing is read again.
    opened.tells(json!({ "reservations": [], "waiting": ["art"] }));
    assert_eq!(opened.staged.asked("pc_history").len(), asked + 1);
}

#[gpui_kit::test]
fn a_chat_it_names_opens_in_its_place(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), history(), cx);
    opened.opens();
    click("record-0", opened.cx);
    let open = opened.named("/open");
    click(&open, opened.cx);
    assert!(!opened.is_open());
    assert_eq!(opened.place(), Place::Chat("bench".into()));
}

#[gpui_kit::test]
fn escape_its_button_and_a_press_beside_it_close_it(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), Vec::new(), cx);
    click("reservations-gauge", opened.cx);
    assert!(opened.is_open());
    opened.reads(&["Label No reservations yet."]);
    keys("escape", opened.cx);
    assert!(!opened.is_open());
    click("reservations-gauge", opened.cx);
    let press = |cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(3.), px(690.)), Modifiers::default());
        settle(cx);
    };
    press(opened.cx);
    assert!(!opened.is_open());
    click("reservations-gauge", opened.cx);
    click("reservations/close", opened.cx);
    assert!(!opened.is_open());
}

#[gpui_kit::test]
fn a_history_that_cannot_be_read_is_said(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), history(), cx);
    opened
        .staged
        .answers("pc_history", |_| Err("The file is locked.".into()));
    opened.opens();
    opened.reads(&["Label The history could not be read."]);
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

    // Another chat reserved the computer: the card takes the row of the call that waits.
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
    assert_eq!(
        opened.reply(|of, cx| takes_row(of, cx)),
        Some("wait".into())
    );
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
        "Group Waiting for the computer",
        "Label Waiting for 30s",
        "Label Another chat reserved the computer to measure: Frame timing",
        "Label Its measurement waits for",
        "ListItem Chunk benchmark Rebuild the candidate Build.ps1 -Candidate 1m 30s",
        "Button Chunk benchmark",
        "Label Waiting to run: Run the tests npm test",
        "Button Reservations",
    ]);

    // Its build waits for a slot, then runs: the card of the wait gives way to the quiet one.
    let label = "Build the candidate `Tools/Build.ps1 -Candidate`";
    opened.tells(json!({
        "slots": [{ "conversationId": "art", "label": label, "since": NOW - 65_000,
            "why": "slots" }],
        "builds": { "running": [{ "label": "A build of yours: cl.exe with 6 compilers" }],
            "slots": 1 },
    }));
    opened.reads(&[
        "Group Waiting for a build slot",
        "Label Waiting for 1m 5s",
        "Label One build runs at a time here",
        "Label Builds running",
        "ListItem A build of yours: cl.exe with 6 compilers",
        "Label Waiting to run: Build the candidate Tools/Build.ps1 -Candidate",
        "Label Place: First",
    ]);
    opened.tells(json!({
        "buildSlots": 4,
        "works": [{ "conversationId": "art", "weight": "build", "label": label, "since": NOW,
            "bytes": 9 * GB, "waitedMs": 21_400 }],
        "slots": [{ "conversationId": "physics", "label": "`Tools/Build.ps1`", "since": NOW,
            "why": "memory", "need": 10 * GB }],
    }));
    assert_eq!(opened.cards(), ["art-reply/under-way"]);
    // The call that waits is no longer of it, and keeps its row.
    assert_eq!(opened.reply(|of, cx| takes_row(of, cx)), None);
    assert_eq!(opened.reply(|of, cx| live_label(of, cx)), None);
    assert_eq!(marks(&mut opened)[0].0, MarkKind::Build);
    opened.reads(&[
        "Group Under way on this computer",
        "Group Building",
        "Label For 0s",
        "Button Reservations",
        "ListItem Build the candidate Tools/Build.ps1 -Candidate",
        "Label Memory: 9.0 GB set aside",
        "Label Build slots: 1 of 4 in use",
        "Label Waited: 21s",
        "Label Waiting for room: Physics tuning",
        "Button Physics tuning",
    ]);

    // Nothing is left of it once it ended.
    opened.tells(json!({}));
    assert_eq!(opened.cards(), [""; 0]);
    assert_eq!(marks(&mut opened), []);
}

#[gpui_kit::test]
fn a_chat_named_in_a_card_opens(cx: &mut TestAppContext) {
    let mut opened = opened(json!({}), Vec::new(), cx);
    opened.tells(json!({
        "works": [{ "conversationId": "art", "weight": "build", "label": "`cargo build`",
            "since": NOW, "waitedMs": 1000 }],
        "slots": [{ "conversationId": "physics", "label": "`Tools/Build.ps1`", "since": NOW,
            "why": "slots" }],
    }));
    let name = opened.named("/physics");
    click(&name, opened.cx);
    assert_eq!(opened.place(), Place::Chat("physics".into()));
}

#[gpui_kit::test]
fn a_long_window_scrolls_and_stays_within_the_app(cx: &mut TestAppContext) {
    let mut opened = opened(busy(), history(), cx);
    opened.opens();
    let window = size(px(900.), px(700.));
    let panel = place("reservations", opened.cx).expect("it is open");
    assert_eq!(panel.size.height, window.height * 0.92);
    assert!(panel.left() >= px(17.) && panel.right() <= window.width - px(17.));
}
