//! What a frame of the whole window draws anew: what changed and nothing else (`ui::kept`,
//! docs/PERFORMANCE.md). It counts the parts drawn rather than the time they take, so it tells the same
//! on a busy computer. scripts/native-speed.mjs tells the time.
use crate::{
    format, frame,
    identity::VERSION,
    kit::el,
    look::{self, HasLook},
    model::{HasModel, How, Model, Place, Reading, staged::Staged},
    settings::Played,
    shell::Shell,
    testing::{button, place, settle, shapes, stage},
    ui::{self, Measures, drawn, icon, kept, made_of, measured, scroll_box, sliding_but_for},
    usage,
};
use gpui_kit::{
    App, AppContext as _, IntoElement as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement as _, PathBuilder, Pixels, Point, ScrollDelta, ScrollEvent, ScrollHandle,
    Styled as _, TestAppContext, VisualTestContext, Window, WindowControlArea, base::Root, black,
    canvas, div, point, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    time::Duration,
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

/// A workspace the pictures of the window are of, by its name there.
fn sample(name: &str) -> Value {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/pictures/workspaces");
    let text = std::fs::read_to_string(format!("{folder}/{name}.json")).unwrap();
    serde_json::from_str(&text.replace("$version", VERSION)).unwrap()
}

/// Turns the wheel at the side of a page, where nothing answers the pointer, a frame after another as
/// it glides, and answers what those frames drew.
fn scrolled(by: f32, cx: &mut VisualTestContext) -> BTreeMap<String, usize> {
    let beside = point(px(296.), px(500.));
    cx.simulate_mouse_move(beside, None, Modifiers::default());
    frames(cx);
    drawn();
    turned(beside, by, cx)
}

/// Turns it once by so many pixels.
fn turned_once(at: Point<Pixels>, by: f32, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
        ..ScrollEvent::default()
    });
    cx.run_until_parked();
}

/// The same with the pointer `at` that place already.
fn turned(at: Point<Pixels>, by: f32, cx: &mut VisualTestContext) -> BTreeMap<String, usize> {
    for _ in 0..12 {
        cx.simulate_event(ScrollEvent {
            position: at,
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
    let (staged, cx) = over(sample("world"), Place::Now, cx);
    staged.answers("manage_context_files", |_| Ok(usage::many_files(300)));
    let pages = [
        ("now", "now"),
        ("usage/limits", "usage/limits"),
        ("usage/costs", "costs"),
        ("usage/context", "usage/context"),
        ("settings/accounts", "settings"),
    ];
    for (page, holds) in pages {
        cx.update(|_, cx| match page.split_once('/') {
            Some(("settings", page)) => frame::go_setting(page, cx),
            Some((_, page)) => frame::go_usage(page, cx),
            None => {}
        });
        settle(cx);
        frames(cx);
        // Never as far as an end, where it would come to rest and be drawn anew.
        for by in [31., -29., 23.] {
            let drew = scrolled(by, cx);
            // The page itself, around its parts.
            assert!(drew[holds] >= 10, "{page} by {by}: {drew:?}");
            let around = |name: &str| {
                let page = [holds, "usage", "tabs"].contains(&name) || AROUND.contains(&name);
                page || name.starts_with("sidebar/")
            };
            // Those that come into sight are drawn then, two of a page's at most, and the one that
            // tells how long chats have worked goes on by the second.
            let parts: Vec<_> = drew
                .iter()
                .filter(|own| !around(own.0) && *own.1 > 2)
                .collect();
            assert!(parts.is_empty(), "{page} by {by}: {drew:?}");
        }
    }
}

/// So do the tabs above, of which only what counts those out of sight is drawn as that goes by.
#[gpui_kit::test]
fn scrolling_the_tabs_draws_none_of_them(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Now, cx);
    cx.update(|_, cx| {
        let model = cx.model().clone();
        let chats = model.workspace.read(cx).rows().map(|row| row.id.clone());
        let chats: Vec<_> = chats.take(24).collect();
        model.nav.update(cx, |nav, cx| {
            for chat in chats {
                nav.go_as(Place::Chat(chat), How { apart: true }, cx);
            }
            nav.go(Place::Now, cx);
        });
    });
    settle(cx);
    // On what counts them the pointer comes to none of them, which would light up.
    let over = place("tabs-after", cx).expect("a count").center();
    for by in [31., -29., 23.] {
        cx.simulate_mouse_move(over, None, Modifiers::default());
        frames(cx);
        drawn();
        let drew = turned(over, by, cx);
        assert!(drew["tabs"] >= 10, "by {by}: {drew:?}");
        let parts = drew.iter().filter(|own| own.0.contains('/') && *own.1 > 2);
        assert_eq!(parts.count(), 0, "by {by}: {drew:?}");
    }
}

/// One that is half beneath a count glides from there as it is pressed, and gets there though it is pressed once
/// more on its way, which holds the strip.
#[gpui_kit::test]
fn a_tab_that_is_pressed_twice_comes_into_sight(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Now, cx);
    let at = cx.update(|_, cx| {
        let model = cx.model().clone();
        let chats = model.workspace.read(cx).rows().map(|row| row.id.clone());
        let chats: Vec<_> = chats.take(24).collect();
        model.nav.update(cx, |nav, cx| {
            for chat in chats.clone() {
                nav.go_as(Place::Chat(chat), How { apart: true }, cx);
            }
            nav.go(Place::Chat(chats[11].clone()), cx);
            nav.tab()
        })
    });
    settle(cx);
    let lies = |cx: &mut VisualTestContext| {
        let [own, strip] = [format!("tab-{at}"), "tabs-strip".into()].map(|name| place(&name, cx));
        (own.unwrap(), own.unwrap().left() - strip.unwrap().left())
    };
    // So much lies beneath what counts those to the left, and some of it more.
    let covers = px(72.);
    let (own, left) = lies(cx);
    let by = (left - covers + px(48.)).as_f32();
    turned_once(own.center(), by, cx);
    settle(cx);
    let (own, left) = lies(cx);
    assert!((left - (covers - px(48.))).abs() < px(1.), "{left:?}");
    let press = point(own.left() + px(80.), own.center().y);
    cx.simulate_mouse_move(press, None, Modifiers::default());
    cx.simulate_click(press, Modifiers::default());
    cx.executor().advance_clock(Duration::from_millis(30));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let on_its_way = lies(cx).1;
    assert!(on_its_way < covers - px(2.), "{on_its_way:?}");
    let twice = MouseDownEvent {
        position: press,
        button: MouseButton::Left,
        click_count: 2,
        ..MouseDownEvent::default()
    };
    cx.simulate_event(twice);
    cx.simulate_event(MouseUpEvent {
        position: press,
        button: MouseButton::Left,
        click_count: 2,
        ..MouseUpEvent::default()
    });
    settle(cx);
    assert!((lies(cx).1 - covers).abs() < px(1.), "{:?}", lies(cx).1);
}

/// Assistive technology is told where everything is, so nothing slides while it listens, and nothing
/// is drawn beyond what shows either.
#[gpui_kit::test]
fn what_is_read_aloud_is_drawn_where_it_shows(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Usage, cx);
    cx.update(|_, cx| frame::go_usage("costs", cx));
    settle(cx);
    // How much the frame draws, in sight or not.
    let draws = |cx: &mut VisualTestContext| {
        scrolled(40., cx);
        cx.update(|window, _| window.rendered_scene().len())
    };
    let whole = draws(cx);
    cx.simulate_accessibility_activation();
    settle(cx);
    let in_sight = draws(cx);
    assert!(in_sight * 5 < whole * 4, "{in_sight} of {whole}");
}

/// What a page shows of the accounts is drawn anew as they change, and not as chats do, which is all
/// the time.
#[gpui_kit::test]
fn a_chat_that_changes_draws_nothing_of_the_accounts(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Settings, cx);
    for (page, part) in [
        ("accounts", "settings/accounts"),
        ("limits", "usage/limits/agent"),
    ] {
        cx.update(|_, cx| match page {
            "limits" => frame::go_usage(page, cx),
            page => frame::go_setting(page, cx),
        });
        settle(cx);
        frames(cx);
        drawn();
        cx.update(|_, cx| {
            let accounts = cx.model().accounts.clone();
            accounts.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        let drew = counts();
        assert!(drew.contains_key(part), "{page}: {drew:?}");
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        let drew = counts();
        assert_eq!(drew.get(part), None, "{page}: {drew:?}");
    }
}

/// The system moves the window by the free part of its head, and takes its buttons for the caption's, also in
/// a frame that took the head over from the one before it.
#[gpui_kit::test]
fn the_head_stays_the_windows_caption_as_something_else_is_drawn(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::NewChat, cx);
    let new = place("new-tab", cx).expect("new-tab");
    let free = new.center() + point(new.size.width * 2., px(0.));
    let mut areas = vec![(free, WindowControlArea::Drag)];
    // On a Mac the system draws them, and takes their presses itself.
    if cfg!(not(target_os = "macos")) {
        for (name, area) in [
            ("minimize", WindowControlArea::Min),
            ("maximize", WindowControlArea::Max),
        ] {
            areas.push((place(name, cx).expect(name).center(), area));
        }
    }
    for (at, area) in areas {
        cx.simulate_mouse_move(at, None, Modifiers::default());
        frames(cx);
        drawn();
        cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        assert!(!counts().is_empty(), "nothing was drawn");
        let is = cx.update(|window, _| window.hovered_window_control());
        assert_eq!(is, Some(area));
    }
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
    // The line over the message box tells which part of the reply is on screen.
    assert_eq!(parts(), are(&["messages", "row", "strip"]));
}

#[gpui_kit::test]
fn what_a_reply_writes_draws_its_message_alone(cx: &mut TestAppContext) {
    let (staged, cx) = open(cx);
    let says = |text: &str| staged.says("run", vec![json!({ "kind": "text", "text": text })]);
    says("So far, so good. One");
    frames(cx);
    parts();
    says("So far, so good. One more sentence. And");
    cx.run_until_parked();
    let counts = counts();
    assert_eq!(
        counts.keys().cloned().collect::<BTreeSet<_>>(),
        are(&["messages", "row", "strip"])
    );
    assert!(
        counts["row"] <= 4,
        "only of the reply that writes: {counts:?}"
    );
}

#[gpui_kit::test]
fn a_call_draws_its_own_line_alone(cx: &mut TestAppContext) {
    let (staged, cx) = open(cx);
    let call = |at: usize, status: &str| {
        json!({ "kind": "tool", "tool": {
            "id": format!("call-{at}"), "revision": if status == "running" { 1 } else { 2 },
            "category": "tool", "status": status, "name": "Bash", "operation": "command",
            "commandRun": true, "detail": format!("Run the tests of module {at}"),
            "facts": [], "sources": [], "agents": [], "elapsedMs": 50, "startMs": at * 25,
        } })
    };
    for at in 0..12 {
        let ended = (at > 0).then(|| call(at - 1, "complete"));
        staged.says(
            "run",
            [call(at, "running")].into_iter().chain(ended).collect(),
        );
        frames(cx);
    }
    parts();
    staged.says("run", vec![call(12, "running"), call(11, "complete")]);
    cx.run_until_parked();
    let counts = counts();
    assert!(counts["row"] <= 4, "only what it is about: {counts:?}");
}

/// Rows that come for the first time are drawn with the room they have, not without it and then again.
#[gpui_kit::test]
fn a_chat_that_opens_draws_each_of_its_rows_once(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let nav = cx.update(|_, cx| cx.model().nav.clone());
    for to in ["c1", "c2"] {
        nav.update(cx, |nav, cx| nav.go(Place::Chat(to.into()), cx));
        cx.run_until_parked();
        let counts = counts();
        assert!(counts["row"] <= 8, "it has eight of them: {counts:?}");
        for part in ["chat/head", "composer", "panel", "sidebar/list"] {
            assert_eq!(counts[part], 1, "{part} of {counts:?}");
        }
    }
    frames(cx);
    parts();
    frames(cx);
    assert_eq!(parts(), BTreeSet::new(), "and then lies still");
}

#[gpui_kit::test]
fn an_edge_that_is_dragged_draws_what_it_gives_room(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    cx.update(|_, cx| look::set("panel.width", 440., cx));
    frames(cx);
    parts();
    cx.update(|_, cx| look::set("panel.width", 460., cx));
    cx.run_until_parked();
    let counts = counts();
    let sidebar = counts.keys().any(|part| part.starts_with("sidebar/"));
    assert!(counts.contains_key("panel") && !sidebar, "{counts:?}");
}

/// A box that holds others follows the pointer for no rule of something else (`Asked`): all in it would be
/// drawn again as the pointer comes to it, and as it comes under a pointer that rests.
#[gpui_kit::test]
fn the_pointer_goes_from_part_to_part_and_draws_neither(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    // Looked up first: that alone has the window drawn whole.
    let parts_of = [
        "messages",
        "panel",
        "messages",
        "sidebar",
        "chat/head",
        "messages",
    ];
    let corners = parts_of.map(|part| place(part, cx).unwrap().origin + point(px(2.), px(2.)));
    cx.simulate_mouse_move(corners[0], None, Modifiers::default());
    frames(cx);
    parts();
    for (part, corner) in parts_of.into_iter().zip(corners).skip(1) {
        cx.simulate_mouse_move(corner, None, Modifiers::default());
        cx.run_until_parked();
        let drawn = parts();
        for whole in ["chat/head", "composer", "panel", "sidebar/top", "tabs"] {
            assert!(!drawn.contains(whole), "over {part}: {drawn:?}");
        }
    }
}

#[gpui_kit::test]
fn the_pointer_draws_what_it_passes_over(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let messages = place("messages", cx).unwrap();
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
    // Over the words of an answer, which answer it with nothing but another cursor.
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let mut lines = texts.filter(|(text, _)| text.starts_with("It goes on"));
    let words = lines.find(|(_, at)| messages.contains(&at.center()));
    let words = words.unwrap().1.center();
    cx.simulate_mouse_move(words, None, Modifiers::default());
    frames(cx);
    parts();
    cx.simulate_mouse_move(words + point(px(3.), px(3.)), None, Modifiers::default());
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
        "panel",
        "row",
        "sidebar/list",
        "sidebar/line",
        "strip",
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
                let named = button(("press", at), format!("Press {at}"));
                let button = named.press(move |_, _, _| presses.set(at + 1));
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
                    .child(el("i.light.work"))
                    .child(div().size(px(40.)).child(pen.size_full()))
                    .child(measured(format!("button {at}"), button))
                    .into_any_element()
            };
            let of = (made_of(()), &[][..]);
            sliding_but_for("part", ("part", at), px(400.), of, draw, window, cx)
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
