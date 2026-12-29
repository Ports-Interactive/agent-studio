//! How large the side panel is with what a reply made in it, which is apart from how large it is with all else.
use super::*;
use crate::{
    look::arranged::PanelAt,
    panel::tests::{reply, wide},
    testing::{place, reads},
};
use gpui_kit::{Modifiers, MouseButton, point, px};

/// How high the panel is.
fn high(window: &mut Desk) -> f32 {
    let panel = place("panel", window.cx).expect("the panel stands");
    panel.size.height.as_f32()
}

fn counter() -> Beside {
    Beside::Artifact {
        message: "one".into(),
        id: "counter".into(),
    }
}

/// A reply that made a page, a visual and a file, after one that had two sub-agents work.
fn made() -> Value {
    let file = json!({ "index": 0, "name": "notes.md", "mediaType": "text/markdown", "bytes": 12 });
    let one = json!({
        "artifacts": [show_("counter", 1, "Counter")["artifact"]],
        "visualizations": [{ "id": "chart", "revision": 1, "title": "Chart", "source": "<p>1</p>" }],
        "laterSentFiles": [{ "id": "notes", "revision": 1, "runId": "run-one", "toolId": "call",
            "files": [file] }],
    });
    let mut messages = reader::agents();
    messages.as_array_mut().unwrap().push(reply("one", one));
    messages
}

/// The edge of an artifact makes that wider alone, and the edge of the panel all else in it.
#[gpui_kit::test]
fn an_artifact_has_a_width_of_its_own(cx: &mut TestAppContext) {
    let mut window = open(made(), cx);
    let first = wide(&mut window);
    window.opens(counter());
    assert_eq!(wide(&mut window), first, "until one of them gets another");
    window.drags("grip/artifact", [-200., 0.]);
    assert_eq!(wide(&mut window), first + 200.);
    window.click("panel/back");
    assert_eq!(wide(&mut window), first);
    window.drags("grip/side panel", [60., 0.]);
    assert_eq!(wide(&mut window), first - 60.);
    // Each is as it was left, in another chat as well.
    window.opens(counter());
    assert_eq!(wide(&mut window), first + 200.);
    window.goes_to("second");
    assert_eq!(wide(&mut window), first - 60.);
    window.goes_to("first");
    assert_eq!(wide(&mut window), first + 200.);
    // Undo takes back the one that was dragged last, and then the other.
    let lines = reads(window.cx);
    let named = lines
        .iter()
        .any(|line| line.contains("Width of the artifact"));
    assert!(named, "its edge says what it is of: {lines:#?}");
    for (tab, own) in [(first, first + 200.), (first, first)] {
        window.cx.update(|_, cx| crate::look::undo(cx));
        settle(window.cx);
        assert_eq!(wide(&mut window), own);
        window.goes_to("second");
        assert_eq!(wide(&mut window), tab);
        window.goes_to("first");
    }
}

/// Pulled in far enough the edge of an artifact closes the panel, which is as wide as before once it opens again.
#[gpui_kit::test]
fn the_edge_of_an_artifact_closes_the_panel_too(cx: &mut TestAppContext) {
    let mut window = open(made(), cx);
    window.arranges(|own| (own.panel.width, own.panel.made.width) = (300., 600.));
    window.opens(counter());
    window.drags("grip/artifact", [450., 0.]);
    assert!(!window.is_shown("panel") && !window.is_shown("grip/artifact"));
    window
        .cx
        .update(|window, cx| crate::frame::toggle_panel(window, cx));
    settle(window.cx);
    window.shows("Counter");
    window.click("panel/back");
    assert_eq!(wide(&mut window), 300.);
}

/// All that a reply made is as wide as an artifact, and all that tells of the chat as its tabs.
#[gpui_kit::test]
fn what_tells_of_a_chat_is_as_wide_as_its_tabs(cx: &mut TestAppContext) {
    let mut window = open(made(), cx);
    // As wide as all of its tabs show in.
    window.arranges(|own| (own.panel.width, own.panel.made.width) = (420., 700.));
    let visual = Beside::Visual {
        message: "one".into(),
        id: "chart".into(),
    };
    let file = Beside::File {
        message: "one".into(),
        group: "notes".into(),
        place: 0,
    };
    for what in [counter(), visual, file] {
        window.opens(what.clone());
        assert_eq!(wide(&mut window), 700., "{what:?}");
    }
    window.opens(reader::agent("reader"));
    assert_eq!(wide(&mut window), 420., "a sub-agent");
    window.click("panel/back");
    for tab in ["Work", "Changes", "Context", "Results", "Details"] {
        window.click(&format!("tab/{tab}"));
        assert_eq!(wide(&mut window), 420., "{tab}");
    }
    window.click("tab/Work");
    window.click("tile/time");
    assert_eq!(wide(&mut window), 420., "the time");
}

/// Below the page each has a height of its own.
#[gpui_kit::test]
fn an_artifact_has_a_height_of_its_own_below_the_page(cx: &mut TestAppContext) {
    let mut window = open(made(), cx);
    window.arranges(|own| own.panel.at = PanelAt::Bottom);
    let first = high(&mut window);
    window.opens(counter());
    window.drags("grip/artifact", [0., -120.]);
    assert_eq!(high(&mut window), first + 120.);
    window.click("panel/back");
    assert_eq!(high(&mut window), first);
    window.drags("grip/side panel", [0., 40.]);
    assert_eq!(high(&mut window), first - 40.);
    window.opens(counter());
    assert_eq!(high(&mut window), first + 120.);
}

/// Where all chats have the one panel, the artifact of one leaves another its tab, as wide as tabs are.
#[gpui_kit::test]
fn one_panel_for_all_chats_is_as_wide_as_what_it_shows(cx: &mut TestAppContext) {
    let mut window = open(made(), cx);
    window.arranges(|own| {
        own.acts.panel = PanelOf::All;
        (own.panel.width, own.panel.made.width) = (350., 700.);
    });
    window.opens(counter());
    assert_eq!(wide(&mut window), 700.);
    window.goes_to("second");
    window.shows(None);
    window.is_seen("Nothing made yet.");
    assert_eq!(wide(&mut window), 350.);
    window.goes_to("first");
    window.shows("Counter");
    assert_eq!(wide(&mut window), 700.);
}

/// One that opens by itself while its reader drags the edge of the panel is as wide as it was made.
#[gpui_kit::test]
fn an_edge_that_is_held_sizes_no_artifact_that_opens_meanwhile(cx: &mut TestAppContext) {
    let mut window = open(json!([]), cx);
    window.arranges(|own| (own.panel.width, own.panel.made.width) = (350., 700.));
    let run = window.ask("first");
    let edge = place("grip/side panel", window.cx).unwrap().center();
    let none = Modifiers::default();
    let drags = |window: &mut Desk, by: f32| {
        let to = edge + point(px(by), px(0.));
        window
            .cx
            .simulate_mouse_move(to, Some(MouseButton::Left), none);
        settle(window.cx);
    };
    window.cx.simulate_mouse_move(edge, None, none);
    window.cx.simulate_mouse_down(edge, MouseButton::Left, none);
    settle(window.cx);
    drags(&mut window, -30.);
    assert_eq!(wide(&mut window), 380.);
    window.says(&run, vec![show_("counter", 1, "Counter")]);
    window.shows("Counter");
    drags(&mut window, -90.);
    assert_eq!(wide(&mut window), 700.);
    window.cx.simulate_mouse_up(edge, MouseButton::Left, none);
    settle(window.cx);
    window.click("panel/back");
    assert_eq!(wide(&mut window), 380.);
}
