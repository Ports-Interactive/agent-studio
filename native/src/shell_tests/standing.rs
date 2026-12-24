//! What was there before while the place that is gone to is still read (`shell/shown.rs`): it stays
//! whole, web pages and all, answers no press, and finishes fading in.
use super::{
    chat, chats_of, go, open,
    swaps::{Tour, frame, frames},
    workspace,
};
use crate::{
    model::{HasModel, Place, staged::Staged},
    panels::{self, Beside},
    testing::{place, settle},
    usage,
};
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, WindowVisibility};
use serde_json::{Value, json};
use std::time::Duration;

/// A chat whose last reply has `more` beside its words.
fn replied(id: &str, more: Value) -> Value {
    let mut chat = chat(id, "09:00", json!({}));
    let more = more.as_object().cloned().unwrap_or_default();
    chat["messages"][1].as_object_mut().unwrap().extend(more);
    chat
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

/// Goes to each of the plain chats `names`, so that the window holds none of those before them whole.
fn passes_by(names: &[&str], cx: &mut VisualTestContext) {
    for name in names {
        cx.update(|_, cx| go(at(name), cx));
        settle(cx);
    }
}

const PLAIN: [&str; 6] = ["one", "two", "three", "four", "five", "six"];

fn plain() -> Vec<Value> {
    PLAIN.map(|id| chat(id, "08:00", json!({}))).into()
}

/// Goes from what shows to the chat `id`, which is read only a while later, and stays a moment on the
/// way.
fn waits_for(id: &str, tour: &mut Tour, staged: &Staged) {
    staged.holds("adopt_chats");
    tour.does(&format!("{id} is read"), |cx| {
        cx.update(|_, cx| go(at(id), cx));
        for _ in 0..30 {
            frame(cx);
        }
        staged.goes_on("adopt_chats");
    });
}

/// The chat that stands holds its files itself, and the shelf that outlives it lets go of them once
/// another shows (`viewers/shelf.rs`).
#[gpui_kit::test]
fn a_file_shows_until_the_next_place_does(cx: &mut TestAppContext) {
    let files = json!({ "laterSentFiles": [{ "id": "shown", "revision": 1, "runId": "drawn-run",
        "toolId": "call", "files": [
            { "index": 0, "name": "harbour.mp4", "mediaType": "video/mp4", "bytes": 2048,
                "width": 640, "height": 200 },
            { "index": 0, "name": "harbour.glb", "mediaType": "model/gltf-binary", "bytes": 2048 },
        ] }] });
    let mut chats = plain();
    chats.push(replied("drawn", files));
    let (staged, cx) = open(chats_of(chats, json!({})), at("one"), cx);
    let mut tour = Tour::new(cx);
    passes_by(&["drawn"], tour.cx);
    tour.browsing.load(tour.cx);
    assert_eq!(tour.browsing.shown().len(), 2);
    waits_for("two", &mut tour, &staged);
    // It went with its chat then.
    assert!(
        tour.browsing.shown().is_empty(),
        "{:?}",
        tour.browsing.shown()
    );
    tour.ends();
}

/// A screen is a page of the window's own, which holds what it shows.
#[gpui_kit::test]
fn a_screen_shows_until_the_next_place_does(cx: &mut TestAppContext) {
    let screens = workspace("screens");
    let of = |id: &Value, part: &str| id[part].as_str().unwrap().to_owned();
    let screen = &screens["answers"]["manage_screen"];
    let screen = Place::Screen {
        environment: of(screen, "environmentId").into(),
        id: of(screen, "id").into(),
    };
    let chat = of(&screens["conversations"][0], "id");
    let (staged, cx) = open(screens, Place::NewChat, cx);
    let mut tour = Tour::new(cx);
    // As the app does before it has a window.
    tour.cx.update(|window, cx| {
        crate::screens::begin(cx);
        window.refresh();
    });
    settle(tour.cx);
    tour.cx.update(|_, cx| go(screen, cx));
    settle(tour.cx);
    tour.browsing.load(tour.cx);
    assert_eq!(tour.browsing.shown().len(), 1);
    waits_for(&chat, &mut tour, &staged);
    tour.faults.retain(|fault| fault.contains("went blank"));
    tour.ends();
}

/// A page is as it was left once one comes back to it from a chat, and looks after nothing meanwhile.
#[gpui_kit::test]
fn a_page_rests_while_another_place_shows(cx: &mut TestAppContext) {
    let two = json!({
        "accounts": [
            { "id": "me", "name": "Personal", "provider": "claude", "purpose": "personal" },
            { "id": "it", "name": "Work", "provider": "claude", "purpose": "work" },
        ],
        "connections": [
            { "id": "mine", "environmentId": "win", "accountId": "me", "profile": "existing" },
            { "id": "its", "environmentId": "win", "accountId": "it", "profile": "isolated" },
        ],
    });
    let mut whole = chats_of(
        plain(),
        json!({ "preferences": { "balanceAccounts": true } }),
    );
    whole["fleet"]
        .as_object_mut()
        .unwrap()
        .extend(two.as_object().unwrap().clone());
    whole["accounts"]["statuses"]["its"] = whole["accounts"]["statuses"]["mine"].clone();
    let (staged, cx) = open(whole, at("one"), cx);
    let minutes = |cx: &mut VisualTestContext| {
        for _ in 0..12 {
            cx.executor().advance_clock(Duration::from_secs(15));
            cx.run_until_parked();
        }
    };
    let reads = |id: &str| {
        let asked = staged.asked("read_usage").into_iter();
        asked.filter(|asked| asked["connectionId"] == id).count()
    };
    let is_reported = |cx: &mut VisualTestContext| cx.update(|_, cx| usage::is_reported(cx));

    // The report is worked out while it shows in a window one can see.
    cx.update(|_, cx| go(Place::Costs, cx));
    settle(cx);
    assert!(is_reported(cx));
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    minutes(cx);
    assert!(!is_reported(cx), "nobody sees it");
    cx.simulate_visibility_change(WindowVisibility::Visible);
    settle(cx);
    assert!(is_reported(cx));
    cx.update(|_, cx| go(at("one"), cx));
    settle(cx);
    assert!(!is_reported(cx), "a chat shows");
    // It shows at once what it showed, and goes on.
    let mut tour = Tour::new(cx);
    tour.goes(&Place::Costs);
    assert!(is_reported(tour.cx));
    tour.ends();

    // Connections reads what the accounts used as their CLIs were looked at.
    let looks = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let clis = cx.model().clis.clone();
            clis.update(cx, |clis, cx| clis.refresh(cx));
        });
        settle(cx);
    };
    cx.update(|_, cx| go(Place::Connections, cx));
    settle(cx);
    let before = reads("its");
    looks(cx);
    assert!(reads("its") > before, "it shows");
    cx.update(|_, cx| go(at("one"), cx));
    settle(cx);
    let before = reads("its");
    looks(cx);
    assert_eq!(reads("its"), before, "a chat of another account shows");

    // Settings reads it each minute.
    cx.update(|_, cx| go(Place::Settings, cx));
    settle(cx);
    let before = reads("its");
    minutes(cx);
    assert!(reads("its") > before, "it shows");
    cx.update(|_, cx| go(at("one"), cx));
    settle(cx);
    let (before, notified) = (
        reads("its"),
        staged.asked("desktop_notification_settings").len(),
    );
    minutes(cx);
    assert_eq!(reads("its"), before, "a chat of another account shows");
    let asked = staged.asked("desktop_notification_settings").len();
    assert_eq!(asked, notified);
    cx.update(|_, cx| go(Place::Settings, cx));
    settle(cx);
    assert!(reads("its") > before, "it shows again");
}

#[gpui_kit::test]
fn a_page_beside_the_chat_shows_until_the_next_place_does(cx: &mut TestAppContext) {
    let page = |id: &str| {
        json!({ "id": id, "revision": 1, "title": id,
            "url": format!("https://claude.ai/code/artifact/{id}") })
    };
    let ids = [
        "00000000-0000-4000-8000-000000000001",
        "00000000-0000-4000-8000-000000000002",
    ];
    let mut chats = plain();
    for (chat, id) in ["report", "notes"].iter().zip(ids) {
        chats.push(replied(chat, json!({ "publishedArtifacts": [page(id)] })));
    }
    let (staged, cx) = open(chats_of(chats, json!({})), at("one"), cx);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1500.), gpui_kit::px(900.)));
    let mut tour = Tour::new(cx);
    for (chat, id) in [("notes", ids[1]), ("report", ids[0])] {
        passes_by(&PLAIN, tour.cx);
        passes_by(&[chat], tour.cx);
        let what = Beside::Page {
            message: format!("{chat}-said").into(),
            page: serde_json::from_value(page(id)).unwrap(),
        };
        tour.cx
            .update(|_, cx| panels::open(&chat.to_owned().into(), what, cx));
        settle(tour.cx);
        tour.browsing.load(tour.cx);
    }
    // Of one account's pages the one that shows is loaded.
    let address = |id: &str| format!("https://claude.ai/code/artifact/{id}");
    assert_eq!(tour.browsing.shown(), [address(ids[0])]);
    waits_for("notes", &mut tour, &staged);
    assert_eq!(tour.browsing.shown(), [address(ids[1])]);
    tour.faults.retain(|fault| fault.contains("went blank"));
    tour.ends();
}

/// The composer is the next chat's already, whose reply a press on what still shows would stop.
#[gpui_kit::test]
fn what_stands_answers_no_press(cx: &mut TestAppContext) {
    let runs = |id: &str| {
        replied(
            id,
            json!({ "status": "running", "blocks": [], "durationMs": null }),
        )
    };
    let mut chats = plain();
    chats.extend([runs("first"), runs("second")]);
    // The window holds a chat whole whose reply it follows: that of the second is nobody's.
    let live = json!([{ "runId": "first-run", "conversationId": "first" }]);
    let more = json!({ "answers": { "live_runs": live } });
    let (staged, cx) = open(chats_of(chats, more), at("first"), cx);
    let stop = place("send", cx).expect("Stop shows").center();
    let stopped = || {
        let asked = ["cancel_run", "end_abandoned_reply"].map(|name| staged.asked(name));
        asked.concat()
    };
    staged.holds("adopt_chats");
    cx.update(|_, cx| go(at("second"), cx));
    frame(cx);
    cx.simulate_mouse_move(stop, None, Modifiers::default());
    cx.simulate_click(stop, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(stopped(), Vec::<Value>::new());
    // Once it shows, the same press stops its reply.
    staged.goes_on("adopt_chats");
    frames(cx);
    cx.simulate_click(stop, Modifiers::default());
    cx.run_until_parked();
    let runs: Vec<Value> = stopped()
        .iter()
        .map(|asked| asked["runId"].clone())
        .collect();
    assert!(
        !runs.is_empty() && runs.iter().all(|run| run == "second-run"),
        "{runs:?}"
    );
}

#[gpui_kit::test]
fn a_place_that_stands_fades_in_to_its_end(cx: &mut TestAppContext) {
    let (staged, cx) = open(chats_of(plain(), json!({})), at("one"), cx);
    passes_by(&["two", "three", "four", "five", "six"], cx);
    // How much of the card shows: what else fades is smaller.
    let faded = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            let half = window.viewport_size().width.as_f32() * window.scale_factor() / 2.;
            let groups = window.rendered_scene().group_opacities.iter();
            let groups = groups.filter(|edge| edge.bounds.size.width.as_f32() > half);
            groups.filter_map(|edge| edge.opacity).fold(1., f32::min)
        })
    };
    // From a page to a chat, and on to another before that has come all the way.
    for from in [Place::Settings, at("six")] {
        cx.update(|_, cx| go(Place::Connections, cx));
        settle(cx);
        cx.update(|_, cx| go(from.clone(), cx));
        for _ in 0..10 {
            frame(cx);
        }
        assert!(faded(cx) < 1., "{from:?} fades in");
        staged.holds("adopt_chats");
        cx.update(|_, cx| go(at("one"), cx));
        for _ in 0..50 {
            frame(cx);
        }
        assert_eq!(faded(cx), 1., "{from:?} stands");
        let shows =
            cx.update(|window, _| window.debug_bounds().keys().cloned().collect::<Vec<_>>());
        assert!(shows.contains(&format!("shown {from:?}")), "{shows:?}");
        staged.goes_on("adopt_chats");
        settle(cx);
        passes_by(&["two", "three", "four", "five", "six"], cx);
    }
}
