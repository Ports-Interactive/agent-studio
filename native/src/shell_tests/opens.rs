//! What a reply opens beside its chat by itself, in the whole window.
use super::{chat, chats_of, go, on, open};
use crate::{
    composer, look,
    model::{Place, staged::Staged},
    testing::{click, place, settle},
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const RUN: &str = "at-work";

fn busy() -> Place {
    Place::Chat("busy".into())
}

/// The window at `shown`, with a chat whose reply runs.
fn working(shown: Place, cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let mut busy = chat("busy", "14:00", json!({}));
    let reply = &mut busy["messages"][1];
    (reply["status"], reply["runId"]) = ("running".into(), RUN.into());
    let more = json!({ "answers": { "live_runs": [{ "runId": RUN, "conversationId": "busy" }] } });
    open(chats_of(vec![busy], more), shown, cx)
}

/// The reply makes its page, or changes it.
fn makes(version: u64, staged: &Staged, cx: &mut VisualTestContext) {
    let page = json!({ "id": "notes", "revision": version, "title": format!("Notes {version}"),
        "language": "html", "source": "<h1>Notes</h1>" });
    let told: Value = json!({ "kind": "artifact", "artifact": page });
    staged.says(RUN, vec![told]);
    settle(cx);
}

/// Whether the page stands in the side panel, as it is at `version`.
fn shows(version: u64, cx: &mut VisualTestContext) -> bool {
    let Some(panel) = place("panel", cx) else {
        return false;
    };
    let named = format!("Notes {version}");
    let texts = cx.update(|window, _| window.drawn_texts());
    let mut inside = texts.iter().filter(|(_, at)| panel.contains(&at.center()));
    inside.any(|(text, _)| **text == *named)
}

/// The first one opens as well where the window has shown no side panel yet: its chat was never open, and
/// panels are closed until something opens in them.
#[gpui_kit::test]
fn the_first_one_opens_in_a_window_that_had_no_panel(cx: &mut TestAppContext) {
    let (staged, cx) = working(Place::Settings, cx);
    cx.update(|_, cx| look::change(cx, |own| own.panel.open = false));
    makes(1, &staged, cx);
    cx.update(|_, cx| go(busy(), cx));
    settle(cx);
    assert!(shows(1, cx));
}

/// One that opens again beside whoever writes leaves the keyboard in their message, letter for letter.
#[gpui_kit::test]
fn it_opens_again_beside_who_writes(cx: &mut TestAppContext) {
    let (staged, cx) = working(busy(), cx);
    makes(1, &staged, cx);
    assert!(shows(1, cx));
    click("panel/close", cx);
    assert!(place("panel", cx).is_none());
    click("message", cx);
    cx.simulate_input("Make it ");
    makes(2, &staged, cx);
    assert!(shows(2, cx));
    assert_eq!(on(cx).as_deref(), Some("MultilineTextInput Message"));
    cx.simulate_input("blue");
    assert_eq!(cx.update(|_, cx| composer::text(cx)), "Make it blue");
}
