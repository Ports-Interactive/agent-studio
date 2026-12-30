//! The way of the keyboard through the window: every control is on it, in the order they read, and
//! says to assistive technology what it is and what it is called.
use super::{chat, chats_of, open, scene};
use crate::{
    model::Place,
    testing::{self, keys, place, settle},
    ui::Measures,
};
use gpui_kit::{TestAppContext, VisualTestContext, px, size};
use serde_json::json;
use std::collections::BTreeSet;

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
pub(super) fn walk(cx: &mut VisualTestContext) -> Vec<Option<String>> {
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
    says_what_it_is("world", None);
}

/// The pages the design's sample world shows.
pub(super) const PAGES: [&str; 13] = [
    "now",
    "usage/limits",
    "usage/costs",
    "usage/time",
    "usage/computer",
    "usage/context",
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
    let chat = "00000000-0000-4000-8000-000000000021";
    let (_, cx) = scene("world", Some(chat), cx);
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
        "Button Now",
        "Button Search or run Ctrl K",
        "Button New chat (Ctrl N)",
        "Button Now, 0 need you, 0 working, 0 waiting, 0 finished",
        "Tab Chats",
        "Button atlas",
        "Button New chat in atlas",
        "Button One",
        "Button Move One to history",
        "Button This computer",
        "Button Usage",
        "Button Settings",
        "Splitter Width of the sidebar",
        "Tab One",
        "Button Close One",
        "Button New tab",
        "Button Minimize window",
        "Button Maximize window",
        "Button Close window",
        "Button atlas",
        "Button One",
        "Button Move to history (Alt H)",
        "Button More",
        "Button Side panel (Ctrl B)",
        "Button Copy",
        "Button Rewind here",
        "Button 1s",
        "Button Copy",
        "Button Fork from here",
        "Button 1s",
        "Button Go to a moment of this reply",
        "MultilineTextInput Message",
        "Button Add",
        "Button Templates",
        "Button Personal, Opus, Default reasoning",
        "Splitter Width of the side panel",
        "Tab Work",
        "Tab Changes",
        "Tab Context",
        "Tab Results",
        "Tab Details",
        "Button Close",
        "Button Context – Not measured yet",
        "Button Limits – Not reported",
        "Button Time 1s",
        "Button Changes 0 No file yet",
    ];
    // A Mac draws the window's own buttons itself, and has other keys there.
    let expected: Vec<_> = match cfg!(target_os = "macos") {
        true => expected
            .iter()
            .filter(|says| !says.ends_with(" window"))
            .map(|says| {
                says.replace("Ctrl ", "\u{2318} ")
                    .replace("Alt ", "\u{2325} ")
            })
            .collect(),
        false => expected.map(str::to_owned).into(),
    };
    assert_eq!(way, expected);
    // It came back to the first, and goes back to the last from there. In the message box the same key
    // has the agent plan first.
    keys("shift-tab", cx);
    assert_eq!(
        super::on(cx).as_deref(),
        expected.last().map(String::as_str)
    );
}

/// Every control of a window can be used or says that it cannot, as Send of a message that has yet to be
/// written.
#[test]
fn every_control_is_used_or_says_that_it_cannot() {
    let work = Some("00000000-0000-4000-8000-000000000502");
    let windows = [
        ("work", work),
        ("world", None),
        ("screens", None),
        ("workflows", Some(WORKFLOW)),
    ];
    for (app, place) in windows
        .into_iter()
        .chain(PAGES.map(|page| ("world", Some(page))))
    {
        let mut cx = TestAppContext::single();
        let (_, cx) = scene(app, place, &mut cx);
        assert_eq!(testing::dead(cx), [""; 0], "{app}");
        if app == "work" {
            let off = testing::disabled(cx);
            assert!(
                off.iter().any(|line| line.starts_with("Button Send")),
                "{off:#?}"
            );
        }
    }
}
