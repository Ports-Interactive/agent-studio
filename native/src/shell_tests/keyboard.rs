//! The way of the keyboard through the window: every control is on it, in the order they read, and
//! says to assistive technology what it is and what it is called.
use super::{chat, chats_of, open, scene};
use crate::{
    identity::VERSION,
    look::{self, appearance},
    model::Place,
    testing::{self, keys, place, settle},
    ui::Measures,
};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

/// The saved workflow of the pictures that has every kind of step.
const WORKFLOW: &str = "workflow:6a097e88-2598-4aca-8643-94cc05aa806a";

/// Whether the control with the keyboard shows, where it draws a ring by which that is known.
fn shows(cx: &mut VisualTestContext) -> bool {
    place("", cx);
    cx.update(|window, cx| {
        let drawn = cx.global::<Measures>().0.iter();
        let mut ringed = drawn.filter(|(name, _)| name.starts_with("focus on "));
        let room = window.viewport_size();
        ringed.all(|(_, bounds)| {
            let middle = bounds.center();
            (px(0.)..room.width).contains(&middle.x) && (px(0.)..room.height).contains(&middle.y)
        })
    })
}

/// Goes through the window with Tab, and tells each control it comes to until it comes back to the
/// first. What says nothing of itself is told as nothing, and what is out of sight as that.
fn walk(cx: &mut VisualTestContext) -> Vec<Option<String>> {
    let mut way = Vec::new();
    let mut seen = BTreeSet::new();
    for _ in 0..600 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        let unseen = if shows(cx) { "" } else { " (out of sight)" };
        let tree = super::tree(cx);
        let at = tree["gpui_focus"].as_str().map(|at| {
            let node = &tree["nodes"][at];
            (node["accesskit_id"].to_string(), node["aria"].clone())
        });
        let Some((id, aria)) = at else {
            way.push(None);
            continue;
        };
        if !seen.insert(id) {
            return way;
        }
        let role = aria["role"].as_str().unwrap_or_default();
        let name = aria["label"].as_str().unwrap_or_default();
        way.push(Some(format!("{role} {name}{unseen}")));
    }
    panic!("the keyboard never comes back: {way:#?}");
}

/// The least a window is that a picture shows, unless it says otherwise.
const LEAST: [f64; 2] = [1200., 720.];

/// A picture of a whole window: what it is over, how that looks, and what was done in it before.
struct Shot {
    name: String,
    app: String,
    place: Option<String>,
    size: [f32; 2],
    look: BTreeMap<String, String>,
    /// Each names what is done and what with, and may say how far.
    steps: Vec<([String; 2], f32)>,
}

/// The one that opens a picture of the samples, which the picture checks alone make.
const OF_SAMPLES: &str = "whole-image";

/// The pictures of whole windows.
fn shots() -> Vec<Shot> {
    let folder = format!("{}/scenes", super::PICTURES);
    let files = std::fs::read_dir(folder).unwrap();
    let files = files.map(|file| file.unwrap().path());
    // Some scenes are written by a script that lies beside them.
    let files = files.filter(|file| file.extension().is_some_and(|kind| kind == "json"));
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut shots = Vec::new();
    for file in files {
        let scenes = std::fs::read_to_string(file).unwrap();
        let scenes = scenes.replace("$version", VERSION);
        let scenes: Value = serde_json::from_str(&scenes).unwrap();
        for (scene, of) in scenes.as_object().unwrap() {
            let Some(app) = of["app"].as_str().filter(|_| scene != OF_SAMPLES) else {
                continue;
            };
            let size = [0, 1].map(|axis| {
                let own = of["window"][axis].as_f64();
                let shown = of["size"][axis].as_f64().unwrap();
                own.unwrap_or(shown.max(LEAST[axis])) as f32
            });
            let look = of["look"].is_object().then(|| of["look"].to_string());
            let look = look.map(|look| (appearance::SETTINGS.to_owned(), look));
            let look = BTreeMap::from_iter(look);
            for (shot, steps) in of["shots"].as_object().unwrap() {
                let steps = steps.as_array().unwrap().iter();
                shots.push(Shot {
                    name: format!("{scene}.{shot}"),
                    app: app.to_owned(),
                    place: of["place"].as_str().map(str::to_owned),
                    size,
                    look: look.clone(),
                    steps: steps
                        .map(|step| {
                            let far = step[2].as_f64().unwrap_or_default();
                            ([0, 1].map(|at| text(&step[at])), far as f32)
                        })
                        .collect(),
                });
            }
        }
    }
    shots
}

/// Does what was done before a picture: `what` on what `on` names, `far` where that says.
fn act([what, on]: [&str; 2], far: f32, cx: &mut VisualTestContext) {
    let none = Modifiers::default();
    match what {
        "click" => testing::click(on, cx),
        "wheel" => testing::turn(on, far, cx),
        "menu" | "middle" | "hover" | "press" => {
            let at = place(on, cx).unwrap_or_else(|| panic!("there is no {on}"));
            cx.simulate_mouse_move(at.center(), None, none);
            let button = match what {
                "menu" => Some(MouseButton::Right),
                "middle" => Some(MouseButton::Middle),
                _ => None,
            };
            if let Some(button) = button {
                cx.simulate_mouse_down(at.center(), button, none);
                cx.simulate_mouse_up(at.center(), button, none);
            }
            settle(cx);
        }
        "key" => {
            let key = on.replace("Arrow", "").replace('+', "-");
            keys(&key.to_lowercase(), cx);
        }
        "type" => {
            cx.simulate_input(on);
            settle(cx);
        }
        _ => {}
    }
}

/// Goes through what a window of the pictures shows, in an app of its own.
fn walked(app: &str, place: Option<&str>) -> Vec<Option<String>> {
    let mut cx = TestAppContext::single();
    let (_, cx) = scene(app, place, &mut cx);
    walk(cx)
}

/// Fails where the keyboard comes to something that has no role or no name.
fn says_what_it_is(app: &str, place: Option<&str>) {
    let way = walked(app, place);
    for (at, control) in way.iter().enumerate() {
        let before = at.checked_sub(1).and_then(|at| way[at].clone());
        let control = control.as_deref().unwrap_or_default();
        let named = control
            .split_once(' ')
            .is_some_and(|(role, name)| !role.is_empty() && !name.is_empty());
        assert!(named, "{app}: \"{control}\" after {before:?} says nothing");
        assert!(
            !control.ends_with("(out of sight)"),
            "{app}: {control}, after {before:?}"
        );
    }
}

#[test]
fn every_control_of_a_chat_says_what_it_is() {
    says_what_it_is("work", Some("00000000-0000-4000-8000-000000000502"));
}

#[test]
fn every_control_of_a_new_chat_says_what_it_is() {
    says_what_it_is("composer", None);
}

/// The pages the design's sample world shows.
const PAGES: [&str; 12] = [
    "now",
    "usage/limits",
    "usage/costs",
    "usage/time",
    "usage/computer",
    "settings/accounts",
    "settings/agents",
    "settings/look",
    "settings/alerts",
    "settings/computer",
    "settings/data",
    "settings/about",
];

#[test]
fn every_control_of_the_pages_says_what_it_is() {
    for page in PAGES {
        says_what_it_is("world", Some(page));
    }
}

#[test]
fn every_control_of_screens_says_what_it_is() {
    says_what_it_is("screens", None);
}

/// A chat's name in a card may break over two of its lines, and stays one control.
#[gpui_kit::test]
fn the_keyboard_comes_to_a_name_once_however_many_lines_it_takes(cx: &mut TestAppContext) {
    let chat = "00000000-0000-4000-8000-000000000001";
    let (_, cx) = scene("sidebar-measuring", Some(chat), cx);
    // As narrow as the sidebar is by itself.
    cx.simulate_resize(size(px(260.), px(720.)));
    settle(cx);
    // GPUI holds a frame to one control with the keyboard.
    assert!(walk(cx).iter().all(Option::is_some));
}

#[test]
fn every_control_of_a_workflow_says_what_it_is() {
    says_what_it_is("workflows", Some(WORKFLOW));
}

#[gpui_kit::test]
fn the_keyboard_goes_through_the_window_as_it_reads(cx: &mut TestAppContext) {
    let chats = vec![chat("one", "14:00", json!({}))];
    let (_, cx) = open(chats_of(chats, json!({})), Place::Chat("one".into()), cx);
    let way = walk(cx).into_iter().flatten().collect::<Vec<_>>();
    let expected = [
        "Button Back to conversation",
        "Tab Agent",
        "Button New conversation",
        "SearchInput Search conversations",
        "Tab Active 1",
        "Button One",
        "Button Move One to history",
        "Button Cost report",
        "Button Connections",
        "Button Settings",
        "Splitter Resize sidebar",
        "Button Minimize window",
        "Button Maximize window",
        "Button Close window",
        "Button Move to history",
        "Button Chat instructions",
        "Button Rewind here",
        "Button Fork from here",
        "MultilineTextInput Message",
        "ComboBox Mode",
        "ComboBox Model",
        "ComboBox Reasoning",
    ];
    let mut on = way.iter();
    for next in expected {
        assert!(
            on.any(|control| control == next),
            "{next} is not where it belongs: {way:#?}"
        );
    }
    // And back.
    testing::click("message", cx);
    keys("shift-tab", cx);
    assert_eq!(super::on(cx).as_deref(), Some("Button Fork from here"));
}

/// Every control of a window can be used or says that it cannot: those of a chat that keeps its
/// computer, folder and agent, whose message has yet to be written, and of a page of buttons.
#[test]
fn every_control_is_used_or_says_that_it_cannot() {
    let work = Some("00000000-0000-4000-8000-000000000502");
    let windows = [
        ("work", work),
        ("composer", None),
        ("screens", None),
        ("workflows", Some(WORKFLOW)),
    ];
    for (app, place) in windows.into_iter().chain(PAGES.map(|page| ("world", Some(page)))) {
        let mut cx = TestAppContext::single();
        let (_, cx) = scene(app, place, &mut cx);
        assert_eq!(testing::dead(cx), [""; 0], "{app}");
        if app == "work" {
            let off = testing::disabled(cx);
            for name in ["ComboBox Computer", "ComboBox Folder", "Button Send"] {
                assert!(
                    off.iter().any(|line| line.starts_with(name)),
                    "{name} in {off:#?}"
                );
            }
        }
    }
}

/// Writes down what a picture's window reads aloud, and where the keyboard goes in it.
fn read_aloud(shot: &Shot, into: &str) {
    let mut cx = TestAppContext::single();
    let (_, cx) = scene(&shot.app, shot.place.as_deref(), &mut cx);
    let [wide, high] = shot.size;
    if !shot.look.is_empty() {
        cx.update(|_, cx| look::init(&shot.look, None, cx));
    }
    cx.simulate_resize(size(px(wide), px(high)));
    settle(cx);
    for ([what, on], far) in &shot.steps {
        act([what, on], *far, cx);
    }
    let read = testing::told(cx).join("\n");
    let dead = testing::dead(cx);
    let tree = super::tree(cx);
    let way = walk(cx).into_iter();
    let way: Vec<String> = way.map(|at| at.unwrap_or("(nothing)".into())).collect();
    let text = format!("The keyboard:\n{}\n\nRead:\n{read}\n", way.join("\n"));
    let name = &shot.name;
    std::fs::write(format!("{into}/{name}.txt"), text).unwrap();
    std::fs::write(format!("{into}/{name}.json"), tree.to_string()).unwrap();
    assert!(
        dead.is_empty(),
        "{name}: these can neither be used nor say so: {dead:#?}"
    );
}

#[test]
#[ignore = "writes down what is read in every window the pictures show, for whoever looks at it"]
fn every_window_read_aloud() {
    let into = std::env::var("ALOUD").expect("ALOUD names a folder");
    let shots = shots();
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let reads = || {
        while let Some(shot) = shots.get(next.fetch_add(1, Ordering::Relaxed)) {
            let read = catch_unwind(AssertUnwindSafe(|| read_aloud(shot, &into)));
            println!(
                "{}{}",
                shot.name,
                if read.is_err() { " failed" } else { "" }
            );
            if read.is_err() {
                failed.lock().unwrap().push(shot.name.clone());
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..8 {
            // As much room as the window's own thread has.
            let thread = std::thread::Builder::new().stack_size(8 << 20);
            thread.spawn_scoped(scope, reads).unwrap();
        }
    });
    assert_eq!(failed.into_inner().unwrap(), [""; 0]);
}
