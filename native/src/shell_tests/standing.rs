//! What was there before while the place that is gone to is still read (`shell/shown.rs`): it stays
//! whole, web pages and all, answers no press, and finishes fading in.
use super::{
    chat, chats_of, go, open,
    swaps::{Tour, frame, frames},
    workspace,
};
use crate::{
    frame, look,
    model::{HasModel, How, Place, staged::Staged},
    panels::{self, Beside},
    testing::{place, presses_aloud, settle, times_told, told},
    usage,
    window::draws_news_in_turns,
};
use gpui_kit::{
    Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, WindowVisibility,
    point, px, size,
};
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

/// Whoever listens hears of the next chat as soon as that shows, though the wheel goes on turning, and of nothing in
/// between: one that was scrolled a moment before stands as any does, and what they knew of it presses nothing by then.
#[gpui_kit::test]
fn a_chat_that_only_stands_there_is_told_of_no_more(cx: &mut TestAppContext) {
    let answer = vec!["It goes on for some lines. ".repeat(12); 30].join("\n\n");
    let long = json!({ "blocks": [{ "type": "markdown", "text": answer }] });
    let mut chats = plain();
    chats.push(replied("drawn", long));
    let (staged, cx) = open(chats_of(chats, json!({})), at("one"), cx);
    cx.update(|_, cx| draws_news_in_turns(cx));
    let mut tour = Tour::new(cx);
    passes_by(&PLAIN, tour.cx);
    // The last of these keeps the tab it is in.
    let nav = tour.cx.update(|_, cx| cx.model().nav.clone());
    let apart = How::Apart;
    nav.update(tour.cx, |nav, cx| nav.go_as(at("one"), apart, cx));
    passes_by(&["drawn"], tour.cx);
    let turns = |wheel: bool, times: usize, cx: &mut VisualTestContext| {
        for _ in 0..times {
            if wheel {
                cx.simulate_event(ScrollEvent {
                    position: point(px(700.), px(450.)),
                    delta: ScrollDelta::Pixels(point(px(0.), px(40.))),
                    ..ScrollEvent::default()
                });
            }
            frame(cx);
        }
    };
    let shows =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.model().nav.read(cx).place().clone());
    // From one that is scrolled all the while, of which nobody was told since, and from one that rests.
    for (wheel, from, next) in [(true, "Drawn", "two"), (false, "Two", "three")] {
        turns(wheel, 1, tour.cx);
        let before = times_told(tour.cx);
        turns(wheel, 12, tour.cx);
        assert_eq!(times_told(tour.cx), before, "{from} shows");
        staged.holds("adopt_chats");
        tour.does(&format!("{next} is read"), |cx| {
            cx.update(|_, cx| go(at(next), cx));
            turns(wheel, 20, cx);
            assert_eq!(times_told(cx), before, "{from} only stands there");
            if !wheel {
                // Which is what closes the next one's tab by now.
                presses_aloud(&format!("Close {from}"), cx);
                assert_eq!(shows(cx), at(next));
                // What is there still, and the same, is pressed all the while.
                let tabs =
                    |cx: &mut VisualTestContext| nav.read_with(cx, |nav, _| nav.tabs().len());
                assert_eq!(tabs(cx), 2);
                presses_aloud("Close Six", cx);
                assert_eq!((tabs(cx), shows(cx)), (1, at(next)));
                assert_eq!(times_told(cx), before);
            }
            staged.goes_on("adopt_chats");
            turns(wheel, 3, cx);
            let lines = told(cx);
            let tab = format!("Tab {}{}", next[..1].to_uppercase(), &next[1..]);
            assert!(lines.contains(&tab), "{lines:#?}");
            assert!(!lines.iter().any(|line| line.contains("goes on for some")));
        });
        settle(tour.cx);
    }
    // One press after another has it drawn between two frames.
    let drawn = "three is read, 1 in all:\n    a frame was drawn 3 times before it showed";
    tour.faults.retain(|fault| fault != drawn);
    // Nor of one that has to be drawn anew, for the room it has.
    let before = times_told(tour.cx);
    staged.holds("adopt_chats");
    tour.cx.update(|_, cx| go(at("four"), cx));
    turns(false, 5, tour.cx);
    tour.cx.simulate_resize(size(px(1200.), px(860.)));
    turns(false, 5, tour.cx);
    assert_eq!(times_told(tour.cx), before);
    staged.goes_on("adopt_chats");
    turns(false, 3, tour.cx);
    assert!(told(tour.cx).contains(&"Tab Four".into()));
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

/// A page that was kept is shown on another of its pages only once that has what it shows, as one that is made is.
#[gpui_kit::test]
fn a_kept_page_opens_whole_on_another_of_its_pages(cx: &mut TestAppContext) {
    let answers = json!({ "desktop_notification_settings": { "enabled": true, "sound": true } });
    let (staged, cx) = open(
        chats_of(plain(), json!({ "answers": answers })),
        at("one"),
        cx,
    );
    cx.update(|_, cx| frame::go_setting("accounts", cx));
    settle(cx);
    cx.update(|_, cx| frame::go_usage("limits", cx));
    settle(cx);
    staged.holds("desktop_notification_settings");
    cx.update(|_, cx| frame::go_setting("alerts", cx));
    cx.run_until_parked();
    // The list stands at the side at once, and the page before it in its place until then.
    let shows = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| *cx.model().nav.read(cx).on_screen() == Place::Settings)
    };
    assert!(!shows(cx), "it shows before it has all");
    let known = json!({ "enabled": true, "sound": true });
    staged.release("desktop_notification_settings", Ok(known));
    cx.run_until_parked();
    assert!(shows(cx) && place("chime", cx).is_some());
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
    cx.update(|_, cx| crate::frame::go_usage("costs", cx));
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
    tour.goes(&Place::Usage);
    assert!(is_reported(tour.cx));
    tour.ends();

    // Limits reads what the accounts used each minute, and Alerts how those are told.
    cx.update(|_, cx| frame::go_usage("limits", cx));
    settle(cx);
    let before = reads("its");
    minutes(cx);
    assert!(reads("its") > before, "it shows");
    cx.update(|_, cx| frame::go_setting("alerts", cx));
    settle(cx);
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
    cx.update(|_, cx| frame::go_usage("limits", cx));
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
    // As on Windows, whose window alone has claude.ai's pages in it yet.
    cx.update(|_, cx| panels::SidePanels::of(cx).update(cx, |sides, _| sides.shows_sites = true));
    let mut tour = Tour::new(cx);
    for (chat, id) in [("notes", ids[1]), ("report", ids[0])] {
        passes_by(&PLAIN, tour.cx);
        passes_by(&[chat], tour.cx);
        let what = Beside::Page {
            message: format!("{chat}-said").into(),
            id: id.into(),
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

/// The side panel stands with the chat it is of, as wide as it is there, or closed: the chat would lie in
/// another room, and what stands is as it was drawn. The next chat has its own from its first frame.
#[gpui_kit::test]
fn what_is_beside_a_chat_stands_with_it(cx: &mut TestAppContext) {
    let page = json!({ "artifacts": [{ "id": "page", "revision": 1, "title": "Page",
        "language": "html", "source": "<h1>Tides</h1>" }] });
    let chats = ["drawn", "told", "alone"].map(|id| replied(id, page.clone()));
    let chats = plain().into_iter().chain(chats).collect();
    let (staged, cx) = open(chats_of(chats, json!({})), at("one"), cx);
    cx.simulate_resize(size(px(1600.), px(900.)));
    cx.update(|_, cx| {
        look::change(cx, |own| {
            (own.panel.width, own.panel.made.width) = (320., 620.);
        });
        let frame = cx.model().frame.clone();
        frame.update(cx, |frame, cx| {
            frame.change_panel("alone", |panel| panel.open = false, cx);
        });
    });
    let mut tour = Tour::new(cx);
    passes_by(&["drawn"], tour.cx);
    tour.cx.update(|_, cx| {
        let what = Beside::Artifact {
            message: "drawn-said".into(),
            id: "page".into(),
        };
        panels::open(&"drawn".into(), what, cx);
    });
    settle(tour.cx);
    tour.browsing.load(tour.cx);
    let wide = |cx: &mut VisualTestContext| place("panel", cx).map(|panel| panel.size.width);
    let sizes = [("drawn", Some(620.)), ("told", Some(320.)), ("alone", None)];
    for (from, _) in sizes {
        for (to, own) in sizes.into_iter().filter(|(to, _)| *to != from) {
            // The window holds the chat it goes to no longer.
            passes_by(&PLAIN, tour.cx);
            passes_by(&[from], tour.cx);
            waits_for(to, &mut tour, &staged);
            assert_eq!(wide(tour.cx), own.map(px), "{to}");
        }
    }
    tour.ends();
}

/// A page in a tab of its own keeps the chat it is of. Nobody else does once some others were shown, and it was read anew
/// at each drawing then, for which its coming had the page drawn again, without end.
#[gpui_kit::test]
fn a_page_in_a_tab_of_its_own_keeps_its_chat(cx: &mut TestAppContext) {
    let page = json!({ "artifacts": [{ "id": "page", "revision": 1, "title": "Page",
        "language": "html", "source": "<h1>Tides</h1>" }] });
    let chats = plain().into_iter().chain([replied("drawn", page)]);
    let (_, cx) = open(chats_of(chats.collect(), json!({})), at("one"), cx);
    let result = Place::Result {
        chat: "drawn".into(),
        id: "made/drawn-said/page".into(),
    };
    cx.update(|_, cx| go(result, cx));
    settle(cx);
    assert!(place("page/in", cx).is_some(), "it is there");
    let held = cx.update(|_, cx| cx.model().workspace.read(cx).held("drawn"));
    assert!(held.is_some());
}

/// It is not drawn again meanwhile: its chat may be gone by then, as one another device deleted.
#[gpui_kit::test]
fn the_panel_of_a_chat_that_goes_shows_until_the_next_one_does(cx: &mut TestAppContext) {
    let (staged, cx) = open(chats_of(plain(), json!({})), at("one"), cx);
    passes_by(&PLAIN, cx);
    // Only what is drawn anew tells where it lies.
    let panel = place("panel", cx).expect("it has a panel");
    let says = |cx: &mut VisualTestContext| {
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let texts = texts.filter(|(_, place)| panel.contains(&place.center()));
        texts
            .map(|(text, _)| text.to_string())
            .collect::<Vec<String>>()
    };
    let before = says(cx);
    assert!(
        before.len() > 4,
        "its tabs, and what one of them says: {before:?}"
    );
    staged.holds("adopt_chats");
    cx.update(|_, cx| {
        go(at("one"), cx);
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| {
            workspace.remove_chats(&["six".into()], cx);
        });
    });
    for _ in 0..10 {
        frame(cx);
    }
    let is_there = cx.update(|_, cx| cx.model().workspace.read(cx).row("six").is_some());
    assert!(!is_there, "it is gone");
    assert_eq!(says(cx), before);
    staged.goes_on("adopt_chats");
    settle(cx);
    assert!(place("panel", cx).is_some());
}

/// A press on the panel that still stands does nothing to the next chat's.
#[gpui_kit::test]
fn a_panel_that_stands_answers_no_press(cx: &mut TestAppContext) {
    let (staged, cx) = open(chats_of(plain(), json!({})), at("one"), cx);
    passes_by(&PLAIN, cx);
    let close = place("panel/close", cx).expect("the panel stands").center();
    staged.holds("adopt_chats");
    cx.update(|_, cx| go(at("one"), cx));
    frame(cx);
    cx.simulate_mouse_move(close, None, Modifiers::default());
    cx.simulate_click(close, Modifiers::default());
    cx.run_until_parked();
    staged.goes_on("adopt_chats");
    frames(cx);
    assert!(place("panel", cx).is_some(), "nobody closed it");
    cx.simulate_click(close, Modifiers::default());
    settle(cx);
    assert!(place("panel", cx).is_none(), "the same press closes it now");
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
    // How much of the card shows: what else fades is smaller, and the side panel stands beside a chat.
    let faded = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            let wide = window.viewport_size().width.as_f32() * window.scale_factor() / 3.;
            let groups = window.rendered_scene().group_opacities.iter();
            let groups = groups.filter(|edge| edge.bounds.size.width.as_f32() > wide);
            groups.filter_map(|edge| edge.opacity).fold(1., f32::min)
        })
    };
    // From a page to a chat, and on to another before that has come all the way.
    for from in [Place::Settings, at("six")] {
        cx.update(|_, cx| go(Place::Usage, cx));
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
