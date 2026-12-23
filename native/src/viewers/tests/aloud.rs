//! Everything the cards and the viewer write is told to whoever does not see it: what a file is called
//! and is, that it is read or could not be, and what the viewer went on to.
use super::*;
use crate::testing::{reads, silent};

/// What opens the first image of a call.
const LONE: &str = "run/call-a/0/0/open";

#[track_caller]
fn tells(line: &str, cx: &mut VisualTestContext) {
    let told = reads(cx);
    assert!(told.iter().any(|told| told == line), "{line}: {told:#?}");
}

#[track_caller]
fn all_is_told(when: &str, cx: &mut VisualTestContext) {
    let mut silent = silent(cx);
    // Its button is called by what it does.
    silent.retain(|text| text != "1:1");
    assert_eq!(silent, Vec::<String>::new(), "{when}");
}

/// A chat of every kind of file, with captions.
fn files() -> Vec<Value> {
    let mut messages = everything();
    for message in &mut messages {
        for group in message["laterSentFiles"].as_array_mut().unwrap() {
            group["caption"] = "What came of it".into();
        }
    }
    messages.extend(cards::alone("figure.glb", "model/gltf-binary"));
    messages[2]["id"] = "third".into();
    messages
}

#[gpui_kit::test]
fn the_cards_of_files_are_read_aloud_however_they_stand(cx: &mut TestAppContext) {
    let holds = |staged: &Staged| {
        for kind in ["table", "document"] {
            staged.holds(&format!("read_tool_output_{kind}"));
        }
    };
    let (staged, browsing, cx) = show_with(files(), holds, cx);
    cx.simulate_resize(gpui_kit::size(px(900.), px(3000.)));
    settle(cx);
    tells("Status Loading table…", cx);
    tells("Status Loading document…", cx);
    tells("Status Loading model…", cx);
    all_is_told("while files are read", cx);
    for kind in ["table", "document"] {
        staged.release(&format!("read_tool_output_{kind}"), Err("Gone.".into()));
    }
    let model = browsing.of("3D model figure.glb");
    model.load(cx);
    let failed = json!({ "type": "model", "phase": "failed", "message": "No model.", "clips": [] });
    model.say(Told::Said(failed), cx);
    settle(cx);
    tells("Alert Gone.", cx);
    tells("Alert No model.", cx);
    tells("Label Needs a newer Agent Studio", cx);
    all_is_told("once they could not be", cx);
    answer_files(&staged);
    click("retry-table/", "", cx);
    model.say(cards::model_ready(&["Walk"]), cx);
    tells("Label table.csv", cx);
    tells("Label figure.glb", cx);
    all_is_told("once they came", cx);
}

#[gpui_kit::test]
fn the_card_of_a_sound_says_why_it_does_not_play(cx: &mut TestAppContext) {
    let (_, browsing, cx) = show(cards::alone("theme.ogg", "audio/ogg"), cx);
    let page = browsing.of("theme.ogg");
    page.load(cx);
    all_is_told("a sound", cx);
    let failed = json!({
        "type": "media", "time": 0, "length": 0, "playing": false, "muted": false,
        "error": "This file cannot be played here.",
    });
    page.say(Told::Said(failed), cx);
    tells("Alert This file cannot be played here.", cx);
    all_is_told("one that failed", cx);
}

#[gpui_kit::test]
fn the_viewer_says_what_it_went_on_to(cx: &mut TestAppContext) {
    let (staged, _, cx) = show(files(), cx);
    answer_files(&staged);
    click("first/", "run/call-b/0/0/open", cx);
    let heading = |cx: &mut VisualTestContext| {
        let (name, at, count) = shown(cx);
        let told = reads(cx);
        let begins = format!("Status {name}, ");
        let place = format!("{} of {count}", at.unwrap() + 1);
        let line = told.iter().find(|line| line.starts_with(&begins));
        let line = line.unwrap_or_else(|| panic!("{begins}: {told:#?}"));
        assert!(line.contains(&place), "{line} without {place}");
        line.clone()
    };
    let first = heading(cx);
    assert!(first.ends_with("What came of it"), "{first}");
    for _ in 1..shown(cx).2 {
        all_is_told(&heading(cx), cx);
        keys("right", cx);
    }
    all_is_told(&heading(cx), cx);
    assert_ne!(heading(cx), first);
}

#[gpui_kit::test]
fn the_viewer_says_that_an_image_is_read_or_gone(cx: &mut TestAppContext) {
    let holds = |staged: &Staged| staged.holds("read_tool_output_image");
    let messages = vec![reply(
        "only",
        "",
        vec![group("a", vec![image(0, "photo.png")])],
    )];
    let (staged, _, cx) = show_with(messages, holds, cx);
    // Its card says so as well, beneath the viewer.
    let twice = |line: &str, cx: &mut VisualTestContext| {
        let told = reads(cx);
        let count = told.iter().filter(|told| *told == line).count();
        assert_eq!(count, 2, "{line}: {told:#?}");
    };
    tells("Status Loading image…", cx);
    click("only/", LONE, cx);
    assert!(is_open(cx));
    twice("Status Loading image…", cx);
    all_is_told("while it is read", cx);
    staged.release("read_tool_output_image", Err("Gone.".into()));
    settle(cx);
    twice("Alert Gone.", cx);
    all_is_told("once it could not be", cx);
}
