//! What a user sees and does of what uses this computer, over an app a test plays: the checks of 1.x's
//! tests/resources.spec.ts that are the window's own.
use super::*;
use crate::{
    model::{Model, Place, staged::Staged},
    testing::{click, keys, place, reads, settle, stage},
};
use gpui_kit::{
    AnyView, Modifiers, ParentElement, Styled, TestAppContext, VisualTestContext, div, point,
    prelude::*, px, size,
};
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

const SAYS: [&str; 3] = [
    "CPU 23% · Agent Studio 9.1%",
    "Memory 26.0 GB of 64.0 GB · Agent Studio 4.2 GB",
    "GPU 12% · Agent Studio 3.0%",
];

/// A window that holds the meters and what lies over them.
struct Opened<'a> {
    staged: Staged,
    cx: &'a mut VisualTestContext,
}

fn opened<'a>(answer: Value, style: &'static str, cx: &'a mut TestAppContext) -> Opened<'a> {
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
        staged
    });
    let (_, cx) = stage(cx, |_, cx| {
        let meters = match meters(cx) {
            Some(Meters::Bars(row)) => vec![div().w(px(232.)).child(row).into_any_element()],
            Some(Meters::Button(button)) => vec![div().flex().child(button).into_any_element()],
            None => Vec::new(),
        };
        let over: Vec<AnyView> = {
            let over = cx.model().nav.read(cx).over();
            over.map(|(_, view)| view.clone()).collect()
        };
        div()
            .size_full()
            .children(meters)
            .children(over)
            .into_any_element()
    });
    cx.simulate_resize(size(px(1000.), px(1100.)));
    let mut opened = Opened { staged, cx };
    opened.shows_as(style);
    opened
}

impl Opened<'_> {
    /// Shows the meters as Settings → Appearance has them.
    fn shows_as(&mut self, style: &'static str) {
        self.cx.update(|_, cx| {
            let shows = style != "off";
            look::change(cx, |own| {
                own.foot.retain(|piece| piece != "meters");
                if shows {
                    own.foot.push("meters".into());
                }
            });
        });
        settle(self.cx);
    }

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

    /// The names of the table's lines of one kind: its owners, or its programs.
    fn lines(&mut self, programs: bool) -> Vec<String> {
        let read = reads(self.cx);
        let mut lines = Vec::new();
        for (at, line) in read.iter().enumerate() {
            let Some(row) = line.strip_prefix("Row ") else {
                continue;
            };
            let next = read.get(at + 1);
            let owner = next.is_some_and(|next| next.starts_with("Button Programs of"));
            if owner != programs {
                let name = row.split(',').next().unwrap_or(row);
                lines.push(name.to_owned());
            }
        }
        lines
    }

    fn is_open(&mut self) -> bool {
        self.cx
            .update(|_, cx| cx.model().nav.read(cx).is_open("resources"))
    }

    fn passes(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(Duration::from_secs(1));
            settle(self.cx);
        }
    }
}

#[gpui_kit::test]
fn the_meters_show_as_settings_have_them_and_open_who_uses_what(cx: &mut TestAppContext) {
    let mut opened = opened(reading(), "bars", cx);
    let says = format!("Button Resources: {}", SAYS.join("; "));
    opened.reads(&[&says]);
    let wide = place("resources-meters", opened.cx).unwrap().size;
    assert_eq!(wide.width, px(232.), "a row of its own");
    opened.shows_as("compact");
    opened.reads(&[&says]);
    let small = place("resources-meters", opened.cx).unwrap().size;
    assert_eq!((small.width, small.height), (px(34.), px(34.)));
    opened.shows_as("button");
    opened.reads(&["Button Resources"]);
    click("resources-button", opened.cx);
    assert!(opened.is_open());
    keys("escape", opened.cx);
    assert!(!opened.is_open());

    // Off: nothing shows and, once what shows was read for the last time, nothing is read.
    opened.shows_as("off");
    opened.passes(3);
    let asked = opened.staged.asked("resource_usage").len();
    opened.passes(6);
    assert_eq!(opened.staged.asked("resource_usage").len(), asked);
    assert!(
        !reads(opened.cx)
            .iter()
            .any(|line| line.contains("Resources"))
    );
}

#[gpui_kit::test]
fn a_computer_that_cannot_be_read_shows_no_meters(cx: &mut TestAppContext) {
    let mut opened = opened(Value::Null, "bars", cx);
    assert_eq!(
        opened.staged.asked("resource_usage")[0],
        json!({ "history": true, "details": false })
    );
    assert!(
        !reads(opened.cx)
            .iter()
            .any(|line| line.contains("Resources"))
    );
    // One whose GPU cannot be read shows its CPU and memory.
    let mut rest = reading();
    rest.as_object_mut().unwrap().remove("gpu");
    opened
        .staged
        .answers("resource_usage", move |_| Ok(rest.clone()));
    opened.passes(4);
    opened.reads(&[&format!("Button Resources: {}", SAYS[..2].join("; "))]);
}

#[gpui_kit::test]
fn who_uses_what_is_asked_for_only_while_the_window_is_open(cx: &mut TestAppContext) {
    let mut opened = opened(reading(), "bars", cx);
    let last = |opened: &Opened| opened.staged.asked("resource_usage").last().cloned();
    opened.passes(4);
    assert_eq!(
        last(&opened),
        Some(json!({ "history": false, "details": false }))
    );
    click("resources-meters", opened.cx);
    opened.passes(4);
    assert_eq!(
        last(&opened),
        Some(json!({ "history": false, "details": true }))
    );
    keys("escape", opened.cx);
    opened.passes(4);
    assert_eq!(
        last(&opened),
        Some(json!({ "history": false, "details": false }))
    );
}

#[gpui_kit::test]
fn the_window_tells_who_uses_what(cx: &mut TestAppContext) {
    let mut opened = opened(reading(), "bars", cx);
    click("resources-meters", opened.cx);
    opened.passes(3);
    opened.reads(&[
        "Label CPU 23%",
        "Image CPU, last 10 minutes: at most 30%",
        "Label Agent Studio 9.1%",
        "Label Everything else 14%",
        "Label Memory 26.0 GB of 64.0 GB",
        "Label GPU 12%",
        "Heading Agent Studio",
        "Row Level art ×3, CPU 8.0%, Memory 3.0 GB, GPU 2.5%, GPU memory 1.5 GB",
        "Heading Everything else",
        "Heading GPUs",
        "Label NVIDIA GeForce RTX 5080 12%",
        "Label Agent Studio 3.0%",
        "Label Memory 6.0 GB of 16.0 GB",
        "Label Agent Studio's memory 1.8 GB",
        "Label 3D 12%",
        "Label Video decode 1.5%",
    ]);
    assert!(!reads(opened.cx).iter().any(|line| line.contains("Copy")));
    // Agent Studio's chats and the app, then everything else, by CPU.
    let owners = |opened: &mut Opened| opened.lines(false);
    assert_eq!(
        owners(&mut opened),
        [
            "Level art ×3",
            "App ×9",
            "Your programs ×120",
            "System ×150",
            "Codex outside Agent Studio ×6",
        ]
    );

    // A chat's programs, those in WSL marked, and what processes that ended used.
    click("chat:art/programs", opened.cx);
    assert_eq!(
        opened.lines(true),
        [
            "UnrealEditor.exe",
            "claude.exe ×2",
            "Ubuntu WSL ×12",
            "Ended processes"
        ]
    );
    click("chat:art/programs", opened.cx);
    assert_eq!(opened.lines(true), [""; 0]);

    // By another column, which orders the programs too.
    click("sort-1", opened.cx);
    assert_eq!(
        owners(&mut opened),
        [
            "Level art ×3",
            "App ×9",
            "Codex outside Agent Studio ×6",
            "Your programs ×120",
            "System ×150",
        ]
    );
    // A long list of programs shows its first ones, and all on asking.
    click("user/programs", opened.cx);
    let programs = opened.lines(true);
    assert_eq!(
        (programs.len(), programs[0].as_str()),
        (8, "program-9.exe ×10")
    );
    opened.reads(&["Button Show all 10"]);
    click("user/more", opened.cx);
    assert_eq!(opened.lines(true).len(), 10);
    opened.reads(&["Button Show fewer"]);
}

#[gpui_kit::test]
fn a_chat_opens_from_its_row_and_a_press_beside_the_window_closes_it(cx: &mut TestAppContext) {
    let mut opened = opened(reading(), "bars", cx);
    let press = |cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(5.), px(1090.)), Modifiers::default());
        settle(cx);
    };
    click("resources-meters", opened.cx);
    opened.passes(3);
    press(opened.cx);
    assert!(!opened.is_open());
    click("resources-meters", opened.cx);
    opened.passes(3);
    click("chat:art/open", opened.cx);
    assert!(!opened.is_open());
    let shown = opened
        .cx
        .update(|_, cx| cx.model().nav.read(cx).place().clone());
    assert_eq!(shown, Place::Chat("art".into()));
}
