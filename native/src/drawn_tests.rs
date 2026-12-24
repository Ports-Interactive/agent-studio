//! What a frame of the whole window draws anew: what changed and nothing else (`ui::kept`,
//! docs/PERFORMANCE.md). It counts the parts drawn rather than the time they take, so it tells the same
//! on a busy computer. scripts/native-speed.mjs tells the time.
use crate::{
    format,
    identity::VERSION,
    look::{self, HasLook},
    model::{HasModel, Model, Place, Reading, staged::Staged},
    settings::Played,
    shell::Shell,
    testing::{place, settle, shapes, stage},
    ui::{
        self, Button, Measures, TITLE_BAR, drawn, icon, kept, measured, scroll_box, sliding,
        spinner,
    },
};
use gpui_kit::{
    App, AppContext as _, IntoElement as _, Modifiers, ParentElement as _, PathBuilder,
    ScrollDelta, ScrollEvent, ScrollHandle, Styled as _, TestAppContext, VisualTestContext, Window,
    base::Root, black, canvas, div, point, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const NOW: &str = "2026-12-22T15:00:00.000Z";

fn message(id: &str, role: &str, text: String) -> Value {
    json!({
        "id": id, "role": role, "status": "complete", "createdAt": "2026-12-22T09:00:00.000Z",
        "runId": format!("run-{id}"), "modelName": "Opus 5.6",
        "settings": { "provider": "claude", "model": "opus", "connectionId": "mine" },
        "blocks": [{ "type": "markdown", "text": text }],
    })
}

/// A chat of so many questions with their answers.
fn chat(id: &str, turns: usize) -> Value {
    let turn = |at: usize| {
        let answer = "It goes on for some lines. ".repeat(12);
        [
            message(&format!("{id}-u{at}"), "user", format!("Question {at}")),
            message(&format!("{id}-a{at}"), "assistant", answer),
        ]
    };
    json!({
        "id": id, "title": format!("Chat {id}"), "titleStatus": "generated",
        "settings": { "provider": "claude", "model": "opus", "connectionId": "mine" },
        "createdAt": "2026-12-22T09:00:00.000Z", "updatedAt": "2026-12-22T09:00:00.000Z",
        "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\Projects\\studio" },
        "messages": (0..turns).flat_map(turn).collect::<Vec<_>>(),
    })
}

/// The whole window over thirty chats, the first of them long, open and answered now by `run`.
fn open(cx: &mut TestAppContext) -> (Staged, &mut VisualTestContext) {
    format::set_locale("en-US");
    let mut chats: Vec<Value> = (0..30).map(|at| chat(&format!("c{at}"), 2)).collect();
    chats[0] = chat("c0", 30);
    let mut reply = message("now", "assistant", "So far".into());
    reply["status"] = "running".into();
    reply["runId"] = "run".into();
    chats[0]["messages"].as_array_mut().unwrap().push(reply);
    let workspace = json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "win", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "me", "name": "Personal", "provider": "claude",
                "purpose": "personal" }],
            "connections": [{ "id": "mine", "environmentId": "win", "accountId": "me",
                "profile": "existing" }],
        },
        "accounts": { "statuses": { "mine": { "id": "claude", "installed": true,
            "version": "2.1.400", "auth": "ready", "detail": "Signed in", "location": "Windows" } } },
        "conversations": chats,
        "answers": { "live_runs": [{ "runId": "run", "conversationId": "c0" }] },
    });
    let (staged, cx) = over(workspace, Place::Chat("c0".into()), cx);
    let whole = cx.update(|_, cx| {
        let chat = cx.model().workspace.read(cx).held("c0").unwrap();
        chat.read(cx).reading == Reading::Whole
    });
    assert!(whole);
    // Nothing moves any more.
    frames(cx);
    drawn();
    (staged, cx)
}

/// The whole window over `workspace`, showing `place`.
fn over(
    workspace: Value,
    place: Place,
    cx: &mut TestAppContext,
) -> (Staged, &mut VisualTestContext) {
    format::set_locale("en-US");
    let staged = cx.update(|cx| {
        look::init(&BTreeMap::new(), None, cx);
        ui::init(cx);
        cx.set_global(Measures::default());
        Played::stand_in(&workspace["answers"], cx);
        let staged = Model::stage(workspace, format::parse(NOW).unwrap(), cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(place, cx));
        staged
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(window, cx));
        Root::new(shell, window, cx)
    });
    cx.simulate_resize(size(px(1380.), px(900.)));
    cx.update(|window, _| window.activate_window());
    settle(cx);
    (staged, cx)
}

/// Turns the wheel at the side of a page, where nothing answers the pointer, a frame after another as
/// it glides, and answers what those frames drew.
fn scrolled(by: f32, cx: &mut VisualTestContext) -> BTreeMap<String, usize> {
    let beside = point(px(256.), px(500.));
    cx.simulate_mouse_move(beside, None, Modifiers::default());
    frames(cx);
    drawn();
    for _ in 0..12 {
        cx.simulate_event(ScrollEvent {
            position: beside,
            delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    counts()
}

/// A page that scrolls moves its parts as they were drawn, whatever shows on it.
#[gpui_kit::test]
fn scrolling_a_page_draws_none_of_its_parts(cx: &mut TestAppContext) {
    let full = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces/full.json");
    let full = std::fs::read_to_string(full)
        .unwrap()
        .replace("$version", VERSION);
    let (_, cx) = over(serde_json::from_str(&full).unwrap(), Place::Connections, cx);
    let pages = [
        (Place::Connections, "connections"),
        (Place::Settings, "settings"),
        (Place::Costs, "costs"),
    ];
    for (page, holds) in pages {
        cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(page.clone(), cx));
        });
        settle(cx);
        frames(cx);
        // Never as far as an end, where it would come to rest and be drawn anew.
        for by in [31., -29., 23.] {
            let mut drew = scrolled(by, cx);
            // The sample of Settings lies on whole pixels from where it begins to stay in sight.
            let sample = drew.remove("appearance/sample").unwrap_or(0);
            assert!(sample <= 1, "it was drawn {sample} times");
            // The page itself, around its parts.
            assert!(drew[holds] >= 10, "{page:?} by {by}: {drew:?}");
            let around = |name: &str| name == holds || AROUND.contains(&name);
            let parts: Vec<_> = drew.keys().filter(|name| !around(name)).collect();
            assert!(parts.is_empty(), "{page:?} by {by}: {drew:?}");
        }
    }
}

/// Assistive technology is told where everything is, so nothing slides while it listens, and nothing
/// is drawn beyond what shows either.
#[gpui_kit::test]
fn what_is_read_aloud_is_drawn_where_it_shows(cx: &mut TestAppContext) {
    let full = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces/full.json");
    let full = std::fs::read_to_string(full)
        .unwrap()
        .replace("$version", VERSION);
    let (_, cx) = over(serde_json::from_str(&full).unwrap(), Place::Connections, cx);
    // How much the frame draws, in sight or not.
    let draws = |cx: &mut VisualTestContext| {
        scrolled(40., cx);
        cx.update(|window, _| window.rendered_scene().len())
    };
    let whole = draws(cx);
    cx.simulate_accessibility_activation();
    settle(cx);
    let in_sight = draws(cx);
    assert!(in_sight * 3 < whole * 2, "{in_sight} of {whole}");
}

/// The pointer picks what lies under it in a chart that moved with its page, and what tells of that
/// stays within what scrolls.
#[gpui_kit::test]
fn a_chart_that_slid_is_picked_where_it_lies(cx: &mut TestAppContext) {
    let full = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces/full.json");
    let full = std::fs::read_to_string(full)
        .unwrap()
        .replace("$version", VERSION);
    let (_, cx) = over(serde_json::from_str(&full).unwrap(), Place::Costs, cx);
    frames(cx);
    let hours = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.debug_bounds().get("week").copied())
            .expect("the hours of the week show")
    };
    // Turns the page until the hours lie so far from its top, without its coming to rest.
    let shifts = |to: f32, cx: &mut VisualTestContext| {
        let by = hours(cx).top().as_f32() - to;
        cx.simulate_event(ScrollEvent {
            position: point(px(256.), px(280.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
    };
    // Points at the same hour wherever the page is, and answers what is told of it.
    let told = |cx: &mut VisualTestContext| {
        let hours = hours(cx);
        let at = hours.origin + point(hours.size.width * 0.5, px(4.));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, _| {
            let texts = window.drawn_texts().into_iter();
            texts
                .map(|(text, _)| text)
                .find(|text| text.starts_with("Monday, "))
        })
    };
    // A short window, which can bring them to its top.
    cx.simulate_resize(size(px(1380.), px(300.)));
    settle(cx);
    frames(cx);
    shifts(200., cx);
    frames(cx);
    let first = told(cx);
    assert!(first.is_some());
    cx.simulate_mouse_move(point(px(256.), px(280.)), None, Modifiers::default());
    frames(cx);
    shifts(150., cx);
    assert_eq!(told(cx), first, "the page moved, and the hour with it");
    // It goes on under the pointer, until the hour lies over the window's title.
    let card = cx.update(|window, _| window.debug_bounds()["shown Costs"].top() + px(TITLE_BAR));
    shifts(20., cx);
    cx.update(|window, _| {
        let tip = window.debug_bounds()["tip"];
        let week = window.debug_bounds()["week"];
        assert!(
            tip.top() < card,
            "the tip begins over the title: {tip:?} {card:?} {week:?}"
        );
        let top = card.as_f32() * window.scale_factor();
        let quads = window.rendered_scene().quads.iter();
        let over = quads.filter(|quad| {
            let shows = quad.bounds.intersect(&quad.content_mask.bounds);
            let within = quad.bounds.origin.y.as_f32()
                >= tip.top().as_f32() * window.scale_factor() - 1.
                && quad.bounds.origin.x.as_f32()
                    >= tip.left().as_f32() * window.scale_factor() - 1.
                && quad.bounds.right()
                    <= tip.right().scale(window.scale_factor()) + gpui_kit::ScaledPixels::from(1.);
            within && !shows.is_empty() && shows.origin.y.as_f32() < top - 1.
        });
        assert_eq!(over.count(), 0, "and is cut where the page is");
    });
}

/// What an account's usage says draws that account anew, and none of the others beside it.
#[gpui_kit::test]
fn a_reading_draws_its_account_alone(cx: &mut TestAppContext) {
    let full = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces/full.json");
    let full = std::fs::read_to_string(full)
        .unwrap()
        .replace("$version", VERSION);
    let (_, cx) = over(serde_json::from_str(&full).unwrap(), Place::Connections, cx);
    frames(cx);
    drawn();
    cx.update(|_, cx| {
        let accounts = cx.model().accounts.clone();
        accounts.update(cx, |accounts, cx| {
            let status = accounts.status("connection-3", cx).cloned().unwrap();
            accounts.learn(&"connection-3".into(), status, cx);
        });
    });
    cx.run_until_parked();
    let drew = counts();
    assert_eq!(drew.get("connections/account"), Some(&1), "{drew:?}");
    // What its agent's accounts used together may be another with it.
    assert_eq!(drew.get("connections/agent"), Some(&1), "{drew:?}");
    // A chat that changes is no news here.
    cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |_, cx| cx.notify());
    });
    cx.run_until_parked();
    let drew = counts();
    let page = drew.keys().filter(|name| name.starts_with("connections/"));
    assert_eq!(page.count(), 0, "{drew:?}");
}

/// Lets the window draw what asks for it.
fn frames(cx: &mut VisualTestContext) {
    for _ in 0..30 {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(20));
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

/// How often each part was drawn since the last time. What the computer uses is read anew every two
/// seconds of the test's own clock, whatever it does meanwhile.
fn counts() -> BTreeMap<String, usize> {
    let mut counts = drawn();
    counts.remove("sidebar/foot");
    if counts.keys().all(|name| AROUND.contains(&name.as_str())) {
        counts.clear();
    }
    counts
}

/// What was drawn of the window since the last time, each part once.
fn parts() -> BTreeSet<String> {
    counts().into_keys().collect()
}

/// What holds the parts, drawn with each frame that draws any, which costs next to nothing.
const AROUND: [&str; 3] = ["shell", "sidebar", "chat"];

fn are(names: &[&str]) -> BTreeSet<String> {
    names
        .iter()
        .chain(&AROUND)
        .map(|name| (*name).to_owned())
        .collect()
}

#[gpui_kit::test]
fn typing_draws_the_composer_alone(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let field = place("message", cx).unwrap();
    cx.simulate_click(field.center(), Modifiers::default());
    settle(cx);
    cx.simulate_input("Go");
    frames(cx);
    parts();
    cx.simulate_input("o");
    cx.run_until_parked();
    assert_eq!(parts(), are(&["composer"]));
}

#[gpui_kit::test]
fn scrolling_the_chat_draws_its_messages_alone(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let messages = place("messages", cx).unwrap().center();
    cx.simulate_mouse_move(messages, None, Modifiers::default());
    frames(cx);
    parts();
    cx.simulate_event(ScrollEvent {
        position: messages,
        delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
        ..ScrollEvent::default()
    });
    frames(cx);
    assert_eq!(parts(), are(&["messages", "row"]));
}

#[gpui_kit::test]
fn what_a_reply_writes_draws_its_message_alone(cx: &mut TestAppContext) {
    let (staged, cx) = open(cx);
    let says = |text: &str| staged.says("run", vec![json!({ "kind": "text", "text": text })]);
    says("So far, so good. One word");
    frames(cx);
    parts();
    says("So far, so good. One word more");
    cx.run_until_parked();
    let counts = counts();
    assert_eq!(
        counts.keys().cloned().collect::<BTreeSet<_>>(),
        are(&["messages", "row", "chat/usage"])
    );
    assert!(
        counts["row"] <= 4,
        "only of the reply that writes: {counts:?}"
    );
}

#[gpui_kit::test]
fn the_pointer_draws_what_it_passes_over(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let messages = place("messages", cx).unwrap().center();
    let row = place("chat:c0", cx).unwrap().center();
    cx.simulate_mouse_move(row, None, Modifiers::default());
    frames(cx);
    parts();
    cx.simulate_mouse_move(row + point(px(0.), px(34.)), None, Modifiers::default());
    frames(cx);
    let counts = counts();
    let names: BTreeSet<String> = counts.keys().cloned().collect();
    assert_eq!(names, are(&["sidebar/list", "sidebar/line"]));
    // The one it left and the one it came to, while they fade.
    let most = 2 * counts["sidebar/list"];
    assert!(counts["sidebar/line"] <= most, "{counts:?}");
    cx.simulate_mouse_move(messages, None, Modifiers::default());
    frames(cx);
    parts();
    // Over words, which answer it with nothing but another cursor.
    cx.simulate_mouse_move(messages + point(px(3.), px(3.)), None, Modifiers::default());
    frames(cx);
    assert_eq!(parts(), BTreeSet::new());
}

/// While a reply runs and nobody does anything, the window draws what tells the time once a second.
#[gpui_kit::test]
fn a_window_at_rest_draws_nothing_but_the_time(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    for _ in 0..3 {
        frames(cx);
        assert_eq!(parts(), BTreeSet::new());
    }
    cx.update(|_, cx| {
        let clock = cx.model().clock.clone();
        clock.update(cx, |clock, cx| {
            clock.put(format::parse(NOW).unwrap() + 1000, cx);
        });
    });
    frames(cx);
    let counts = counts();
    let names: BTreeSet<String> = counts.keys().cloned().collect();
    let tells = [
        "messages",
        "row",
        "sidebar/list",
        "sidebar/line",
        "sidebar/top",
    ];
    assert_eq!(names, are(&tells));
    assert!(counts["shell"] <= 2, "{counts:?}");
}

/// A part that is kept is laid out by itself, where a flex box would be as wide as what it holds,
/// and its margins would be nobody's.
#[gpui_kit::test]
fn a_kept_part_lies_as_it_would_in_a_column(cx: &mut TestAppContext) {
    let down = Rc::new(Cell::new(0.));
    let moved = down.clone();
    let (view, cx) = stage(cx, move |window, cx| {
        let draw = |_: &mut Window, _: &mut App| {
            let row = div().flex().my(px(8.)).child(div().size(px(20.)));
            measured("within", row).into_any_element()
        };
        let part = kept("part", "part", px(300.), (), draw, window, cx);
        div()
            .pt(px(moved.get()))
            .flex()
            .flex_col()
            .child(part)
            .child(measured("after", div().h(px(10.))))
            .into_any_element()
    });
    let mut top = 0.;
    for by in [0., 0., 40.] {
        down.set(by);
        // The part stays as it was, and is laid out anew only where it lies elsewhere.
        view.update(cx, |_, cx| cx.notify());
        settle(cx);
        let (within, after) = (place("within", cx).unwrap(), place("after", cx).unwrap());
        assert_eq!(within.size, size(px(300.), px(20.)));
        assert_eq!(after.top() - within.bottom(), px(8.));
        if by > 0. {
            assert_eq!(f32::from(within.top()) - top, by);
        }
        top = within.top().into();
    }
}

/// The paths the last frame shows, each with where its curves and its clip are, to a hundredth of the
/// display's pixels: they are laid out where they lie, and a hair differs with that.
fn paths(window: &Window) -> Vec<String> {
    let near = |at: f32| (at * 100.).round() as i64;
    let paths = window.rendered_scene().paths.iter().map(|path| {
        let (mut paints, mut curves, mut tiles) = Default::default();
        path.append_to(&mut paints, &mut curves, &mut tiles);
        let mask = paints[0].content_mask.bounds;
        let clip = [mask.left(), mask.top(), mask.right(), mask.bottom()].map(|it| near(it.0));
        let curves: Vec<_> = curves
            .iter()
            .map(|curve| [curve.p0.x, curve.p0.y, curve.p1.x, curve.p1.y].map(near))
            .collect();
        format!("{clip:?} {curves:?}")
    });
    paths.collect()
}

/// A page that scrolls moves its parts as they were drawn: none is drawn again, and what shows is what
/// drawing them there would, whatever is in them.
#[gpui_kit::test]
fn a_part_that_slides_is_as_drawn_where_it_lies(cx: &mut TestAppContext) {
    let (scroll, pressed) = (ScrollHandle::new(), Rc::new(Cell::new(0usize)));
    let (handle, presses) = (scroll.clone(), pressed.clone());
    let (view, cx) = stage(cx, move |window, cx| {
        let parts = (0..12usize).map(|at| {
            let presses = presses.clone();
            let draw = move |_: &mut Window, cx: &mut App| {
                let look = cx.look();
                let presses = presses.clone();
                let pen = canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        let mut path = PathBuilder::fill();
                        path.move_to(bounds.origin);
                        path.curve_to(bounds.bottom_right(), bounds.top_right());
                        path.close();
                        window.paint_path(path.build().unwrap(), black());
                    },
                );
                // Longer than the box that cuts it.
                let long = div()
                    .w(px(500.))
                    .child("It goes on beyond its box ".repeat(6));
                let button = Button::new(("press", at), format!("Press {at}"))
                    .on_click(move |_, _, _| presses.set(at + 1));
                div()
                    .my(px(6.))
                    .p(px(10.))
                    .border_1()
                    .border_color(look.border)
                    .rounded(look.radius_xl)
                    .shadow(look.shadow_md.clone())
                    .overflow_hidden()
                    .child(div().w(px(180.)).overflow_hidden().child(long))
                    .child(icon("refresh-cw", 15.))
                    .child(spinner(12., look.text, cx))
                    .child(div().size(px(40.)).child(pen.size_full()))
                    .child(measured(format!("button {at}"), button))
                    .into_any_element()
            };
            sliding("part", ("part", at), px(400.), (), draw, window, cx)
        });
        let parts: Vec<_> = parts.collect();
        scroll_box("page")
            .track(&handle)
            .h(px(320.))
            .child(div().flex().flex_col().children(parts))
            .into_any_element()
    });
    settle(cx);
    drawn();
    let show = |cx: &mut VisualTestContext| {
        cx.update(|window, _| (shapes(window), paths(window), window.debug_bounds().clone()))
    };
    // The display's pixels: 41 is no whole number of those of a page at 150%.
    let scale = cx.update(|window, _| window.scale_factor());
    for past in [40., 41., 700., 1300., 333., 0.] {
        scroll.set_offset(point(px(0.), px(-past / scale)));
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let slid = show(cx);
        assert_eq!(drawn().get("part"), None, "{past} pixels down");
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let whole = show(cx);
        assert!(drawn()["part"] >= 12);
        let beyond = |these: &[String], others: &[String]| -> Vec<String> {
            let these = these.iter().filter(|line| !others.contains(line));
            these.cloned().collect()
        };
        for (slid, whole) in [(&slid.0, &whole.0), (&slid.1, &whole.1)] {
            let (more, less) = (beyond(slid, whole), beyond(whole, slid));
            let same = slid.len() == whole.len() && more.is_empty() && less.is_empty();
            assert!(same, "{past} pixels down, {more:#?} for {less:#?}");
        }
        for (name, place) in &whole.2 {
            let near = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b).abs() < px(0.01);
            let slid = slid.2[name];
            let same = near(slid.left(), place.left()) && near(slid.top(), place.top());
            assert!(same, "{name}: {slid:?} for {place:?}, {past} pixels down");
        }
    }
    // A press finds a button where it came to, though nothing was drawn there yet.
    scroll.set_offset(point(px(0.), px(-600. / scale)));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let shown = scroll.bounds();
    let at = (0..12usize).find_map(|at| {
        let place = cx.update(|window, _| window.debug_bounds()[&format!("button {at}")]);
        shown
            .contains(&place.center())
            .then_some((at, place.center()))
    });
    let (at, place) = at.expect("a button shows");
    cx.simulate_click(place, Modifiers::default());
    assert_eq!(pressed.get(), at + 1);
    // Once it rests, what is in sight knows where it is.
    drawn();
    scroll.set_offset(point(px(0.), px(-900. / scale)));
    view.update(cx, |_, cx| cx.notify());
    frames(cx);
    let again = drawn().get("part").copied().unwrap_or(0);
    assert!((1..8).contains(&again), "{again} were drawn again at rest");
}
