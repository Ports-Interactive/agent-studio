//! What a reply opens beside its chat by itself, in the whole window.
use super::{chat, chats_of, go, on, open};
use crate::{
    composer, look,
    model::{Place, staged::Staged},
    panels::SidePanels,
    testing::{click, place, settle},
    web::{Told, tests::Browsing},
};
use gpui_kit::{TestAppContext, VisualTestContext};
use serde_json::{Value, json};

const RUN: &str = "at-work";
/// The run of a chat that the busy one has work with it.
const HELPS: &str = "helps-out";

fn busy() -> Place {
    Place::Chat("busy".into())
}

/// The window at `shown`, with two chats whose replies run.
fn working(shown: Place, cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    let runs = |id: &str, run: &str| {
        let mut own = chat(id, "14:00", json!({}));
        let reply = &mut own["messages"][1];
        (reply["status"], reply["runId"]) = ("running".into(), run.into());
        (own, json!({ "runId": run, "conversationId": id }))
    };
    let (chats, live): (Vec<_>, Vec<_>) = [runs("busy", RUN), runs("helper", HELPS)]
        .into_iter()
        .unzip();
    let more = json!({ "answers": { "live_runs": live } });
    open(chats_of(chats, more), shown, cx)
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

/// A page on claude.ai that stands in a tab of its own loads again there, whichever chat publishes it.
#[gpui_kit::test]
fn one_in_a_tab_of_its_own_loads_again_as_it_is_published(cx: &mut TestAppContext) {
    let (staged, cx) = working(busy(), cx);
    let browsing = cx.update(|_, cx| {
        SidePanels::of(cx).update(cx, |sides, _| sides.shows_sites = true);
        Browsing::stand_in(cx)
    });
    let id = "00000000-0000-4000-8000-000000000001";
    let address = format!("https://claude.ai/code/artifact/{id}");
    let publishes = |run: &str, version: u64, cx: &mut VisualTestContext| {
        let page = json!({ "id": id, "revision": version, "title": "Report", "url": address });
        let told = json!({ "kind": "publishedartifact", "open": true, "publishedArtifact": page });
        staged.says(run, vec![told]);
        settle(cx);
    };
    publishes(RUN, 1, cx);
    let web = browsing.of(&address);
    web.say(Told::Shown, cx);
    click("page/tab", cx);
    assert!(place("page/in", cx).is_some() && place("panel", cx).is_none());
    publishes(HELPS, 1, cx);
    assert_eq!(web.heard("load again").len(), 1);
    publishes(RUN, 2, cx);
    assert_eq!(web.heard("load again").len(), 2);
    assert_eq!(browsing.count(), 1);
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
