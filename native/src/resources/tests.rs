//! What a user sees and does of what uses this computer, over an app a test plays: the checks of 1.x's
//! tests/resources.spec.ts that are the window's own, on the page Usage has for this computer.
use super::meters;
use crate::{
    frame,
    look::arranged::Meters,
    model::{HasModel, Model, Place, staged::Staged},
    testing::{click, reads, settle, silent, stage_page},
    usage,
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};
use std::time::Duration;

const NOW: i64 = 1_800_000_000_000;
const GB: f64 = (1 << 30) as f64;
const MB: f64 = (1 << 20) as f64;

/// What the app reads of a computer on which the chat `art` works.
fn reading() -> Value {
    let program = |name: &str, cpu: f64, memory: f64, processes: u32| {
        json!({ "name": name, "processes": processes, "cpu": cpu, "memory": memory, "gpu": 0,
            "gpuMemory": 0 })
    };
    let owner = |owner: Value, studio: bool, processes: u32, uses: [f64; 5], programs: Value| {
        json!({ "owner": owner, "studio": studio, "processes": processes, "cpu": uses[0],
            "memory": uses[1], "gpu": uses[2], "gpuMemory": uses[3], "ended": uses[4],
            "programs": programs })
    };
    let mut editor = program("UnrealEditor.exe", 6., 2.5 * GB, 1);
    editor["gpu"] = json!(2.5);
    editor["gpuMemory"] = json!(1.5 * GB);
    let mut ubuntu = program("Ubuntu", 0.4, 100. * MB, 12);
    ubuntu["distribution"] = json!("Ubuntu");
    let yours = (0..10).map(|at| {
        let name = format!("program-{at}.exe");
        program(
            &name,
            f64::from(10 - at),
            f64::from(at + 1) * GB,
            at as u32 + 1,
        )
    });
    let point = |at: i64, uses: [f64; 6]| {
        json!([
            at,
            uses[0],
            uses[1],
            uses[2] * GB,
            uses[3] * GB,
            uses[4],
            uses[5]
        ])
    };
    json!({
        "at": NOW, "cores": 32,
        "cpu": { "total": 23.4, "studio": 9.1 },
        "memory": { "total": 64. * GB, "used": 26. * GB, "studio": 4.2 * GB },
        "gpu": { "total": 12, "studio": 3 },
        "history": [
            point(NOW - 4000, [20., 8., 25., 4., 10., 2.]),
            point(NOW - 2000, [30., 9., 26., 4.1, 11., 3.]),
            point(NOW, [23.4, 9.1, 26., 4.2, 12., 3.]),
        ],
        "details": {
            "owners": [
                owner(json!("app"), true, 9, [1.1, 1.2 * GB, 0.5, 300. * MB, 0.], json!([
                    program("msedgewebview2.exe", 0.8, 900. * MB, 8),
                    program("agent-studio.exe", 0.3, 300. * MB, 1),
                ])),
                owner(json!({ "chat": "art" }), true, 3, [8., 3. * GB, 2.5, 1.5 * GB, 1.2], json!([
                    editor, program("claude.exe", 0.8, 500. * MB, 2), ubuntu,
                ])),
                owner(json!("user"), false, 120, [12., 18. * GB, 9., 3. * GB, 0.],
                    yours.collect()),
                owner(json!("system"), false, 150, [3., 2. * GB, 0., 0., 0.], json!([
                    program("svchost.exe", 2., GB, 80), program("System", 1., 12. * MB, 1),
                ])),
                owner(json!({ "session": "codex" }), false, 6, [0.2, 25. * GB, 0., 0., 0.],
                    json!([program("codex.exe", 0.2, 25. * GB, 6)])),
            ],
            "adapters": [{
                "name": "NVIDIA GeForce RTX 5080", "utilization": 12, "studio": 3,
                "engines": [
                    { "kind": "3D", "utilization": 12 },
                    { "kind": "VideoDecode", "utilization": 1.5 },
                    { "kind": "Copy", "utilization": 0 },
                ],
                "memoryUsed": 6. * GB, "memoryTotal": 16. * GB, "studioMemory": 1.8 * GB,
            }],
        },
    })
}

/// The page of this computer, which the app reads so.
struct Opened<'a> {
    staged: Staged,
    cx: &'a mut VisualTestContext,
}

fn opened(answer: Value, cx: &mut TestAppContext) -> Opened<'_> {
    let staged = cx.update(|cx| {
        let settings = json!({ "provider": "claude", "model": "", "reasoning": "",
            "instructions": "" });
        let workspace = json!({
            "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
                "platform": "windows" },
            "conversations": [{ "id": "art", "title": "Level art", "archived": true,
                "settings": settings, "messages": [] }],
        });
        let staged = Model::stage(workspace, NOW, cx);
        staged.answers("resource_usage", move |_| Ok(answer.clone()));
        staged.answers("pc_history", |_| Ok(json!([])));
        frame::go_usage("computer", cx);
        staged
    });
    let cx = stage_page(cx, usage::page);
    let mut opened = Opened { staged, cx };
    opened.passes(3);
    opened
}

impl Opened<'_> {
    #[track_caller]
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

    /// The names of those that use the computer, as they are listed.
    fn owners(&mut self) -> Vec<String> {
        let read = reads(self.cx).into_iter();
        let rows = read.filter(|line| line.contains(", CPU ") && line.contains(", Graphics "));
        rows.map(|line| {
            let name = line.split(", CPU ").next().unwrap_or_default();
            name.trim_start_matches("Button ").to_owned()
        })
        .collect()
    }

    fn passes(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(Duration::from_secs(1));
            settle(self.cx);
        }
    }

    fn asked(&self) -> Vec<Value> {
        self.staged.asked("resource_usage")
    }
}

#[gpui_kit::test]
fn the_page_tells_what_the_computer_is_at_and_who_uses_it(cx: &mut TestAppContext) {
    let mut opened = opened(reading(), cx);
    opened.reads(&[
        "Group CPU 23%. Agent Studio 9.1%, everything else 14%. At most 30% in the last 10 minutes",
        "Group Memory 26 of 64 GB. Agent Studio 4.2 GB, everything else 21.8 GB.",
        "Group Graphics 12%.",
        "Programs",
        "NVIDIA GeForce RTX 5080",
        "Agent Studio 3.0%, 6.0 GB of 16.0 GB of memory, 1.8 GB of it Agent Studio’s, 3D 12%, \
         Video decode 1.5%",
    ]);
    assert!(
        !reads(opened.cx).iter().any(|line| line.contains("Copy")),
        "it does nothing"
    );
    assert_eq!(silent(opened.cx), Vec::<String>::new());
    // Whoever takes the most leads, by the column that is chosen.
    let by_cpu = [
        "Your programs",
        "Level art",
        "System",
        "Agent Studio",
        "Codex outside Agent Studio",
    ];
    assert_eq!(opened.owners(), by_cpu);
    click("uses/by Memory", opened.cx);
    let by_memory = [
        "Codex outside Agent Studio",
        "Your programs",
        "Level art",
        "System",
        "Agent Studio",
    ];
    assert_eq!(opened.owners(), by_memory);

    // A press shows the programs of whoever is no chat, the first of a long list until all are asked for.
    let program = |at: usize, opened: &mut Opened| {
        let name = format!("program-{at}.exe");
        reads(opened.cx).iter().any(|line| line.contains(&name))
    };
    assert!(!program(9, &mut opened));
    click("uses/user", opened.cx);
    assert!(program(9, &mut opened) && !program(0, &mut opened));
    opened.reads(&["program-9.exe ×10", "Show all 10"]);
    click("uses/user/more", opened.cx);
    assert!(program(0, &mut opened));
    click("uses/user", opened.cx);
    assert!(!program(9, &mut opened));
}

#[gpui_kit::test]
fn a_chat_opens_from_its_row(cx: &mut TestAppContext) {
    let opened = opened(reading(), cx);
    click("uses/chat:art", opened.cx);
    let shown = opened
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(shown, Place::Chat("art".into()));
}

#[gpui_kit::test]
fn who_uses_what_is_asked_for_only_while_the_page_shows(cx: &mut TestAppContext) {
    let mut opened = opened(reading(), cx);
    let last = opened.asked().last().cloned();
    assert_eq!(last, Some(json!({ "history": false, "details": true })));
    // Another page of Usage reads no computer.
    click("tab/Limits", opened.cx);
    opened.passes(3);
    let asked = opened.asked().len();
    opened.passes(6);
    assert_eq!(opened.asked().len(), asked);
    click("tab/Computer", opened.cx);
    opened.passes(3);
    assert!(opened.asked().len() > asked);
}

#[gpui_kit::test]
fn the_meters_in_full_have_their_room_before_the_chats_are_there(cx: &mut TestAppContext) {
    let there = cx.update(|cx| {
        let client = Staged::new(Value::Null).client(cx);
        let model = Model::new(client, Default::default(), cx);
        cx.set_global(model);
        [Meters::Full, Meters::Compact].map(|how| meters(how, cx).is_some())
    });
    assert_eq!(there, [cfg!(not(target_os = "macos")), false]);
}

#[gpui_kit::test]
fn a_computer_that_cannot_be_read_says_so(cx: &mut TestAppContext) {
    let mut opened = opened(Value::Null, cx);
    opened.reads(&["Reads this computer…"]);
    // One whose GPU cannot be read shows its CPU and memory.
    let mut rest = reading();
    rest.as_object_mut().unwrap().remove("gpu");
    opened
        .staged
        .answers("resource_usage", move |_| Ok(rest.clone()));
    opened.passes(4);
    opened.reads(&["Group CPU 23%", "Group Memory"]);
    assert!(
        !reads(opened.cx)
            .iter()
            .any(|line| line.starts_with("Group Graphics"))
    );
}
