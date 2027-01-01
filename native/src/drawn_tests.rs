//! What a frame of the whole window draws anew: what changed and nothing else (`ui::kept`,
//! docs/standards/performance.md). It counts the parts drawn rather than the time they take, so it
//! tells the same on a busy computer. scripts/native-speed.mjs tells the time.
use crate::{
    format, frame,
    identity::VERSION,
    kit::el,
    look::{self, HasLook},
    model::{HasModel, How, Model, Place, Reading, staged::Staged},
    settings::Played,
    shell::Shell,
    testing::{
        button, node_called, place, presses_aloud, presses_node, settle, shapes, stage, times_told,
        told_at,
    },
    ui::{
        self, Measures, drawn, icon, kept, made_of, measured, scroll_box, sliding_but_for,
        sliding_up_to,
    },
    usage,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Entity, IntoElement as _, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, ParentElement as _, PathBuilder, Pixels, Point, ScrollDelta,
    ScrollEvent, ScrollHandle, Styled as _, TestAppContext, VisualTestContext, Window,
    WindowControlArea, base::Root, black, canvas, div, point, px, size,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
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
        ("usage/time", "usage/time"),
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
                page || name.starts_with("sidebar")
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
                nav.go_as(Place::Chat(chat), How::Apart, cx);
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
                nav.go_as(Place::Chat(chat), How::Apart, cx);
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

/// Once something asked for what assistive technology reads, a window is told of for as long as it is there: that
/// has nothing drawn again as the wheel turns, and all of it is told where it came to once that rests.
#[gpui_kit::test]
fn what_is_read_aloud_slides_and_is_told_where_it_came_to(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Usage, cx);
    cx.update(|_, cx| frame::go_usage("costs", cx));
    settle(cx);
    let beside = point(px(296.), px(500.));
    let next = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(5));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    };
    // The parts drawn while the wheel turns, a frame after another.
    let turns = |cx: &mut VisualTestContext| {
        frames(cx);
        drawn();
        for _ in 0..8 {
            turned_once(beside, 24., cx);
            next(cx);
        }
        counts()
    };
    let unheard = turns(cx);
    cx.simulate_accessibility_activation();
    settle(cx);
    let was = told_at(cx);
    assert_eq!(turns(cx), unheard);
    assert_eq!(told_at(cx), was, "nobody is told while it moves");
    frames(cx);
    let came = told_at(cx);
    let moved = |(line, at): &&(String, Vec<i64>)| !was.contains(&(line.clone(), at.clone()));
    assert!(came.iter().filter(moved).count() > 20, "{came:#?}");
    // As one drawn there from the first tells it.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let whole = told_at(cx);
    let near = |a: &[i64], b: &[i64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1);
    assert_eq!(whole.len(), came.len());
    for (is, was) in came.iter().zip(&whole) {
        assert!(is.0 == was.0 && near(&is.1, &was.1), "{is:?} for {was:?}");
    }
}

/// What a reader of the window presses is where it came to, though that slid there.
#[gpui_kit::test]
fn what_slid_is_pressed_where_it_is(cx: &mut TestAppContext) {
    let (scroll, pressed) = (ScrollHandle::new(), Rc::new(RefCell::new(Vec::new())));
    let (handle, presses) = (scroll.clone(), pressed.clone());
    let (view, cx) = stage(cx, move |window, cx| {
        let parts = (0..12usize).map(|at| {
            let presses = presses.clone();
            let draw = move |window: &mut Window, cx: &mut App| {
                let presses = presses.clone();
                let draw = move |_: &mut Window, _: &mut App| {
                    let presses = presses.clone();
                    let named = button(("press", at), format!("Press {at}"));
                    let named = named.press(move |_, _, _| presses.borrow_mut().push(at));
                    named.into_any_element()
                };
                // Every other one is within a part of its own, which moves with the one around it.
                let own = match at % 2 {
                    0 => draw(window, cx),
                    _ => kept("within", ("within", at), px(400.), (), draw, window, cx),
                };
                div().h(px(90.)).child(own).into_any_element()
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
    cx.simulate_accessibility_activation();
    settle(cx);
    let at = |name: &str, cx: &mut VisualTestContext| {
        let told = told_at(cx).into_iter();
        let mut named = told.filter(|(line, _)| line == name);
        named.next().map(|(_, at)| at)
    };
    let before = at("Button Press 5", cx).unwrap();
    let scale = cx.update(|window, _| window.scale_factor());
    drawn();
    scroll.set_offset(point(px(0.), px(-300. / scale)));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(drawn().get("part"), None);
    let after = at("Button Press 5", cx).unwrap();
    assert_eq!(after[1], before[1] - 300);
    presses_aloud("Press 5", cx);
    assert_eq!(pressed.take(), [5]);
    settle(cx);
    // Its user goes on, of which nobody is told yet: another one lies there by now.
    let before = at("Button Press 5", cx).unwrap();
    turned_once(point(px(100.), px(100.)), 90., cx);
    assert_eq!(at("Button Press 5", cx).unwrap(), before);
    presses_aloud("Press 5", cx);
    assert_eq!(pressed.take(), [5]);
    let after = at("Button Press 5", cx).unwrap();
    assert_eq!(after[1], before[1] - (90. * scale) as i64);
    // Those that slid out of sight, where the pointer reaches nothing, by itself or with what is around it.
    for (own, name) in [(4, "Button Press 4"), (5, "Button Press 5")] {
        scroll.set_offset(point(px(0.), px(-(own as f32) * 90.)));
        view.update(cx, |_, cx| cx.notify());
        settle(cx);
        drawn();
        scroll.set_offset(point(px(0.), px(-(own as f32) * 90. - 80.)));
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(drawn().get("part"), None);
        assert!(at(name, cx).unwrap()[3] < 0);
        presses_aloud(name.strip_prefix("Button ").unwrap(), cx);
        assert_eq!(pressed.take(), [own]);
    }
}

/// What assistive technology presses amid a glide has it told of the window as that is then, and not with every frame
/// from there on.
#[gpui_kit::test]
fn a_press_aloud_amid_a_glide_is_told_of_once(cx: &mut TestAppContext) {
    let (glides, pressed) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(0)));
    let (goes, presses) = (glides.clone(), pressed.clone());
    let (view, cx) = stage(cx, move |window, _| {
        if goes.get() {
            window.request_animation_frame();
        }
        let presses = presses.clone();
        let named = button("press", "Press").press(move |_, _, _| presses.set(presses.get() + 1));
        named.into_any_element()
    });
    cx.simulate_accessibility_activation();
    settle(cx);
    let next = |cx: &mut VisualTestContext| {
        for _ in 0..20 {
            cx.executor().advance_clock(Duration::from_millis(5));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
    };
    glides.set(true);
    view.update(cx, |_, cx| cx.notify());
    turned_once(point(px(400.), px(300.)), 3., cx);
    let before = times_told(cx);
    next(cx);
    assert_eq!(times_told(cx), before, "it glides");
    presses_aloud("Press", cx);
    assert_eq!(pressed.get(), 1);
    assert!(times_told(cx) > before);
    next(cx);
    let told = times_told(cx) - before;
    assert!(told <= 3, "{told} times");
}

/// What it knows a button as may be something else by the time assistive technology presses that, as the one that
/// stops a reply and sends a message: then nothing is pressed, and it hears of the other.
#[gpui_kit::test]
fn what_is_something_else_by_now_is_not_pressed(cx: &mut TestAppContext) {
    let (name, pressed) = (cx.new(|_| "Stop"), Rc::new(RefCell::new(Vec::new())));
    let (called, presses) = (name.clone(), pressed.clone());
    let (_, cx) = stage(cx, move |_, cx| {
        let (is, presses) = (*called.read(cx), presses.clone());
        let named = button("send", is).press(move |_, _, _| presses.borrow_mut().push(is));
        named.into_any_element()
    });
    cx.simulate_accessibility_activation();
    settle(cx);
    turned_once(point(px(400.), px(300.)), 3., cx);
    name.update(cx, |name, cx| {
        *name = "Send";
        cx.notify();
    });
    cx.run_until_parked();
    // However often: it hears of the other as the next frame shows.
    let node = node_called("Stop", cx);
    for _ in 0..2 {
        presses_node(node, cx);
        assert!(pressed.take().is_empty());
    }
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(node_called("Send", cx), node);
    presses_node(node, cx);
    assert_eq!(pressed.take(), ["Send"]);
}

/// Has a thing change by itself, as a chat elsewhere does.
fn changes(news: &Entity<usize>, cx: &mut VisualTestContext) {
    news.update(cx, |news, cx| {
        *news += 1;
        cx.notify();
    });
    cx.run_until_parked();
}

/// A button that says how often `news` changed, `high` by that, and takes so many milliseconds to make.
fn says(
    at: usize,
    news: &Entity<usize>,
    (high, takes): (fn(usize) -> f32, u64),
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    let news = news.clone();
    move |_, cx| {
        std::thread::sleep(Duration::from_millis(takes));
        let says = *news.read(cx);
        let named = button(("says", at), format!("The {at} says {says}"));
        div().h(px(high(says))).child(named).into_any_element()
    }
}

/// What the buttons of `says` say in the window, and what assistive technology was told of them, each with how far its
/// top lies below the first one's in the display's pixels.
fn says_and_told(cx: &mut VisualTestContext) -> [Vec<(String, i64)>; 2] {
    let scale = cx.update(|window, _| window.scale_factor());
    let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
    let drawn = texts.map(|(text, at)| (text.to_string(), (at.top().as_f32() * scale) as i64));
    let told = told_at(cx).into_iter();
    let told = told.filter_map(|(line, at)| {
        let (_, text) = line.split_once(' ')?;
        Some((text.to_owned(), at[1]))
    });
    [drawn.collect::<Vec<_>>(), told.collect()].map(|mut all| {
        all.retain(|(text, _)| text.contains(" says "));
        let first = all.first().map_or(0, |(_, at)| *at);
        all.iter_mut().for_each(|(_, at)| *at -= first);
        all
    })
}

/// Whoever goes on turning the wheel keeps assistive technology waiting for two seconds and a few frames. What was
/// drawn meanwhile is drawn again for it a little with each frame, parts within others too, and it is told once that
/// is all of it, whatever else changes on the way, and however often a frame is drawn before it shows.
#[gpui_kit::test]
fn a_window_that_never_rests_is_told_whole(cx: &mut TestAppContext) {
    const ALL: usize = 6;
    let [news, others, stays] = [(); 3].map(|()| cx.new(|_| 0usize));
    let told_of = [news.clone(), others.clone(), stays];
    cx.update(|cx| {
        cx.tell_as_news(&news);
        cx.tell_as_news(&others);
    });
    let (view, cx) = stage(cx, move |window, cx| {
        let [news, others, stays] = told_of.clone();
        // Two of them take longer than a frame has for all.
        let first = says(0, &others, (|_| 40., 6));
        let around = move |window: &mut Window, cx: &mut App| {
            let within = [
                (&news, 6),
                (&stays, 2),
                (&news, 2),
                (&others, 2),
                (&stays, 2),
            ];
            let parts = within.into_iter().enumerate().map(|(at, (of, takes))| {
                let draw = says(at + 1, of, (|_| 40., takes));
                kept("within", ("within", at), px(300.), (), draw, window, cx)
            });
            let parts: Vec<_> = parts.collect();
            div().flex().flex_col().children(parts).into_any_element()
        };
        let parts = [
            kept("first", "first", px(300.), (), first, window, cx),
            kept("around", "around", px(300.), (), around, window, cx),
        ];
        div().flex().flex_col().children(parts).into_any_element()
    });
    cx.simulate_accessibility_activation();
    settle(cx);
    let (mut last, mut told) = (times_told(cx), vec![0]);
    let mut looks = |frame: usize, cx: &mut VisualTestContext| {
        if times_told(cx) != last {
            last = times_told(cx);
            let [drawn, heard] = says_and_told(cx);
            assert_eq!(drawn.len(), ALL);
            assert_eq!(heard, drawn, "after {frame} frames");
            told.push(frame * 5);
        }
    };
    // Six and a half seconds of it.
    for frame in 1..1300 {
        match frame % 80 {
            0 => changes(&news, cx),
            40 => changes(&others, cx),
            _ => {}
        }
        looks(frame, cx);
        turned_once(point(px(400.), px(300.)), 3., cx);
        looks(frame, cx);
        cx.executor().advance_clock(Duration::from_millis(5));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        looks(frame, cx);
        // Once more before it shows, as for what is found out as a frame is laid out.
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        looks(frame, cx);
    }
    // It may be told of one frame as often as that is drawn.
    told.dedup_by(|late, early| *late - *early < 10);
    let waits: Vec<usize> = told.windows(2).map(|two| two[1] - two[0]).collect();
    assert_eq!(waits.len(), 3, "at {told:?} ms");
    assert!(
        waits.iter().all(|wait| (1950..2200).contains(wait)),
        "{waits:?} ms"
    );
}

/// What waits for its turn and has to be drawn before it, for where it lies by now, comes out as high as what it
/// shows, and not as it was. Assistive technology is told of all of them where they come to lie, and not of how they
/// lay before the frame was drawn once more for that.
#[gpui_kit::test]
fn what_waits_never_keeps_a_height_it_had(cx: &mut TestAppContext) {
    const PARTS: usize = 8;
    fn high(says: usize) -> f32 {
        40. + 7. * says as f32
    }
    let news = cx.new(|_| 0usize);
    let told = news.clone();
    cx.update(|cx| cx.tell_as_news(&news));
    let (_, cx) = stage(cx, move |window, cx| {
        let parts = (0..PARTS).map(|at| {
            let draw = says(at, &told, (high, 2));
            kept("news", ("news", at), px(300.), (), draw, window, cx)
        });
        let parts: Vec<_> = parts.collect();
        let end = div().child("The end says nothing");
        let all = div().flex().flex_col().children(parts).child(end);
        all.into_any_element()
    });
    cx.simulate_accessibility_activation();
    settle(cx);
    let turns = |after: u64, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(after));
        turned_once(point(px(400.), px(300.)), 3., cx);
    };
    for round in 1..4 {
        // They change just as it is time to tell of the window, though the wheel turned a moment ago.
        for _ in 0..19 {
            turns(100, cx);
        }
        turns(60, cx);
        let before = times_told(cx);
        cx.executor().advance_clock(Duration::from_millis(60));
        drawn();
        changes(&news, cx);
        let drew = drawn()["news"];
        assert!(drew > PARTS, "some of them waited, of {drew}");
        assert!(times_told(cx) > before);
        let [lie, heard] = says_and_told(cx);
        assert_eq!(lie.len(), PARTS + 1);
        let scale = cx.update(|window, _| window.scale_factor());
        for (at, (text, top)) in lie.iter().enumerate() {
            assert!(at == PARTS || text.ends_with(&format!(" says {round}")));
            assert_eq!(*top, (high(round) * scale) as i64 * at as i64, "{lie:?}");
        }
        assert_eq!(heard, lie[..PARTS]);
        settle(cx);
    }
}

/// What goes on by itself elsewhere is drawn a little at a time while something moves, all of it before long, and at
/// once where nothing does.
#[gpui_kit::test]
fn news_waits_its_turn_while_something_moves(cx: &mut TestAppContext) {
    const PARTS: usize = 12;
    let news = cx.new(|_| 0usize);
    let told = news.clone();
    cx.update(|cx| cx.tell_as_news(&news));
    let (_, cx) = stage(cx, move |window, cx| {
        let parts = (0..PARTS).map(|at| {
            let news = told.clone();
            let draw = move |_: &mut Window, cx: &mut App| {
                // About as long as a part of the window takes: a few of them are more than a frame has room for.
                std::thread::sleep(Duration::from_millis(2));
                let says = format!("The {at} says {}", news.read(cx));
                div().h(px(20.)).child(says).into_any_element()
            };
            kept("news", ("news", at), px(300.), (), draw, window, cx)
        });
        let parts: Vec<_> = parts.collect();
        div().flex().flex_col().children(parts).into_any_element()
    });
    settle(cx);
    drawn();
    let tells = |cx: &mut VisualTestContext| {
        news.update(cx, |news, cx| {
            *news += 1;
            cx.notify();
        });
        cx.run_until_parked();
        drawn().get("news").copied().unwrap_or(0)
    };
    let says = |cx: &mut VisualTestContext, last: &str| {
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        texts.filter(|(text, _)| text.ends_with(last)).count()
    };
    assert_eq!(tells(cx), PARTS, "nothing moves");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    turned_once(point(px(400.), px(300.)), 24., cx);
    drawn();
    let mut count = tells(cx);
    assert!((1..PARTS / 2).contains(&count), "{count} at once");
    assert_eq!(says(cx, "says 2"), count);
    for _ in 0..PARTS {
        cx.executor().advance_clock(Duration::from_millis(4));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let now = drawn().get("news").copied().unwrap_or(0);
        assert!(now < PARTS / 2, "{now} at once");
        count += now;
    }
    assert_eq!((count, says(cx, "says 2")), (PARTS, PARTS), "each once");
    // It rested by the next.
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(tells(cx), PARTS);
}

/// A part that is made again to the same is neither laid out nor painted for it, however often what it reads tells
/// that it changed, and goes on hearing of that.
#[gpui_kit::test]
fn a_part_that_shows_the_same_stays_as_it_was_drawn(cx: &mut TestAppContext) {
    let news = cx.new(|_| 0u64);
    let painted = Rc::new(Cell::new(0));
    let (told, paints) = (news.clone(), painted.clone());
    let (_, cx) = stage(cx, move |window, cx| {
        let (news, paints) = (told.clone(), paints.clone());
        let draw = move |window: &mut Window, cx: &mut App| {
            let tens = *news.read(cx) / 10;
            window.tell_shown(tens);
            let paints = paints.clone();
            let pen = canvas(|_, _, _| {}, move |_, _, _, _| paints.set(paints.get() + 1));
            let says = div().child(format!("{tens} tens")).child(pen.size_4());
            says.into_any_element()
        };
        kept("tens", "tens", px(300.), (), draw, window, cx)
    });
    settle(cx);
    for (at, shows) in [(1, "0 tens"), (9, "0 tens"), (10, "1 tens"), (11, "1 tens")] {
        let (was, _) = (painted.get(), drawn());
        let before = cx.update(|window, _| window.drawn_texts());
        news.update(cx, |news, cx| {
            *news = at;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            drawn().get("tens"),
            Some(&1),
            "{at}: it is asked what it shows"
        );
        let after = cx.update(|window, _| window.drawn_texts());
        assert!(after.iter().any(|(text, _)| text == shows), "{after:?}");
        assert_eq!(painted.get() > was, before != after, "at {at}");
    }
}

/// One much higher than what shows of it is made anew where it lies, of what is in sight.
#[gpui_kit::test]
fn a_part_slides_up_to_a_height(cx: &mut TestAppContext) {
    let scroll = ScrollHandle::new();
    let handle = scroll.clone();
    let (view, cx) = stage(cx, move |window, cx| {
        let part = |name: &'static str, high: f32, window: &mut Window, cx: &mut App| {
            let draw =
                move |_: &mut Window, _: &mut App| div().h(px(high)).child(name).into_any_element();
            let of = (made_of(()), &[][..]);
            sliding_up_to(name, name, [px(400.), px(300.)], of, draw, window, cx)
        };
        let parts = [
            part("low", 300., window, cx),
            part("high", 301., window, cx),
        ];
        scroll_box("page")
            .track(&handle)
            .h(px(320.))
            .child(div().flex().flex_col().children(parts))
            .into_any_element()
    });
    settle(cx);
    drawn();
    let scale = cx.update(|window, _| window.scale_factor());
    scroll.set_offset(point(px(0.), px(-30. / scale)));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let drew = drawn();
    assert_eq!((drew.get("low"), drew.get("high")), (None, Some(&1)));
}

/// The pictures of the templates of Customize go with their column as they were drawn, and are not drawn anew either
/// once it has come to rest.
#[gpui_kit::test]
fn the_pictures_of_customize_are_moved_as_they_were_drawn(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Now, cx);
    cx.update(|_, cx| frame::customize("window", cx));
    settle(cx);
    let body = place("customize/body", cx).expect("the column");
    // Neither on a template nor on the edge that makes the column wider.
    let beside = point(body.left() + px(11.), body.center().y);
    cx.simulate_mouse_move(beside, None, Modifiers::default());
    settle(cx);
    drawn();
    let first = place("template/window/focus", cx).unwrap();
    let mut own = turned(beside, 30., cx);
    settle(cx);
    own.extend(drawn());
    let now = place("template/window/focus", cx).unwrap();
    assert!(now.top() < first.top() - px(100.), "{first:?} {now:?}");
    assert_eq!(own.get("customize/shot"), None, "{own:?}");
    // And nothing goes on being drawn for that: no frame waits for them.
    let mut frames = 0;
    for _ in 0..40 {
        cx.executor().advance_clock(Duration::from_millis(4));
        frames = cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    assert_eq!(frames, 0);
}

/// Customize takes the place of a message box that has the keyboard, which the window has from the same moment on. Had it
/// that a moment later, all of it would be drawn a second time.
#[gpui_kit::test]
fn customize_is_drawn_once_as_it_comes(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    for _ in 0..2 {
        crate::testing::click("message", cx);
        frames(cx);
        drawn();
        cx.update(|_, cx| frame::customize("row", cx));
        cx.run_until_parked();
        let first = drawn();
        assert!(first["customize/seen"] <= 2, "{first:?}");
        // Less than the second after which its sample goes on.
        for _ in 0..60 {
            cx.executor().advance_clock(Duration::from_millis(5));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        let after = drawn();
        assert_eq!(after.get("customize/seen"), None, "{after:?}");
        // And its keys are heard.
        crate::testing::keys("escape", cx);
        assert!(place("message", cx).is_some());
    }
}

/// The seconds of its samples go on in Customize: they draw the sample, and nothing of what stands around it. Where none
/// shows, or while its column scrolls, they draw nothing.
#[gpui_kit::test]
fn a_second_of_customize_draws_its_sample_alone(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Now, cx);
    let second = |cx: &mut VisualTestContext| {
        drawn();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        let mut own = counts();
        // With each minute the sidebar tells how long something takes.
        let tells = own.keys().any(|name| name.starts_with("sidebar/"));
        let around = |name: &str| name == "settings/list" || name == "sidebar" && !tells;
        own.retain(|name, _| name.starts_with("customize") || around(name));
        own
    };
    cx.update(|_, cx| frame::customize("row", cx));
    settle(cx);
    second(cx);
    let own = second(cx);
    assert_eq!(own.get("customize/seen"), Some(&1), "{own:?}");
    for around in [
        "customize/head",
        "customize/beside",
        "customize/shot",
        "settings/list",
        "sidebar",
    ] {
        assert_eq!(own.get(around), None, "{own:?}");
    }
    let body = place("customize/body", cx).expect("the column").center();
    cx.simulate_event(ScrollEvent {
        position: body,
        delta: ScrollDelta::Pixels(point(px(0.), px(-60.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(second(cx).get("customize/seen"), None);
    assert_eq!(second(cx).get("customize/seen"), Some(&1));
    cx.update(|_, cx| frame::customize("do", cx));
    settle(cx);
    second(cx);
    assert!(second(cx).is_empty());
    // A part by itself has its seconds go on though the window was on its way as it gave way to that, and one that tells
    // no time has nothing of them.
    cx.update(|_, cx| frame::customize("row", cx));
    settle(cx);
    let floor = place("customize/window", cx).expect("the sample").center();
    cx.simulate_event(ScrollEvent {
        position: floor,
        delta: ScrollDelta::Lines(point(0., 3.)),
        ..Default::default()
    });
    crate::testing::click("customize/view/Focused", cx);
    second(cx);
    let goes = |cx: &mut VisualTestContext| {
        second(cx);
        [(); 3].map(|()| second(cx).get("customize/sample").copied())
    };
    assert_eq!(goes(cx), [Some(1); 3]);
    // One whose rows tell of no time any more rests as well, whichever of its ways told of one.
    let set = |path: &str, to: serde_json::Value, cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::look::set(path, to, cx));
        settle(cx);
    };
    set("row.time", json!(false), cx);
    // In a minute, by what tells whole ones alone, as since when others ended: as one of them turns.
    let in_a_minute = |cx: &mut VisualTestContext| {
        second(cx);
        let all = (0..60).filter_map(|_| second(cx).get("customize/sample").copied());
        all.sum::<usize>()
    };
    // As often as one of the four that ended or ask less than an hour ago says another minute.
    let turns = 1..=4;
    assert!(turns.contains(&in_a_minute(cx)));
    for (path, to, tells) in [
        ("row.way.mark", json!(["badge"]), false),
        // What was read has been so for hours and days, by which it is told.
        ("row.way.read", json!(["time"]), false),
        ("row.way.read", json!(["check"]), false),
        // Nor does the order of a list that names no project tell it.
        ("side.group", json!("none"), false),
        ("row.way.mark", json!(["tag"]), true),
    ] {
        set(path, to.clone(), cx);
        let drawn = in_a_minute(cx);
        assert_eq!(turns.contains(&drawn), tells, "{path} {to}: {drawn}");
        assert!(tells || drawn == 0, "{path} {to}: {drawn}");
    }
    for part in ["footer", "tabs"] {
        cx.update(|_, cx| frame::customize(part, cx));
        settle(cx);
        second(cx);
        for _ in 0..3 {
            assert!(second(cx).is_empty(), "{part}");
        }
    }
    // Nor is one drawn that is out of sight, above its choices in a window too low for both.
    set("row.time", json!(true), cx);
    cx.update(|_, cx| frame::customize("row", cx));
    cx.simulate_resize(size(px(336.), px(256.)));
    settle(cx);
    assert_eq!(goes(cx), [Some(1); 3]);
    let down = |by: f32, cx: &mut VisualTestContext| {
        crate::wheel::forget_movement();
        let at = place("customize/both", cx).expect("the sheet").center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_event(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(-by))),
            ..Default::default()
        });
        settle(cx);
    };
    down(400., cx);
    assert_eq!(goes(cx), [None; 3]);
    down(-4000., cx);
    down(-4000., cx);
    assert_eq!(goes(cx), [Some(1); 3]);
}

/// The window of the sample in Customize is drawn once and looked at from anywhere as it was drawn: while it is
/// dragged, and on its way to another size, at which it is drawn as it rests.
#[gpui_kit::test]
fn the_sample_of_customize_is_moved_as_it_was_drawn(cx: &mut TestAppContext) {
    let (_, cx) = over(sample("world"), Place::Now, cx);
    cx.update(|_, cx| frame::customize("row", cx));
    settle(cx);
    let floor = place("customize/window", cx).expect("the sample").center();
    cx.simulate_mouse_move(floor, None, Modifiers::default());
    settle(cx);
    let frames = |count: usize, cx: &mut VisualTestContext| {
        for _ in 0..count {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        let own = counts();
        let of = |name: &str| own.get(name).copied().unwrap_or_default();
        let around = [
            "customize/head",
            "sidebar",
            "settings/list",
            "customize/beside",
        ];
        let around = around.map(of).iter().sum();
        [
            of("customize/scene"),
            of("customize/seen"),
            of("customize/shot"),
            around,
        ]
    };
    // Where a text of it lies, and how high its letters are.
    let shows = |cx: &mut VisualTestContext| {
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let mut own = texts.filter(|(text, at)| text == "tidepool" && at.left() < floor.x);
        own.next().expect("it shows").1
    };
    frames(30, cx);
    let first = shows(cx);
    // Dragged for longer than a second, after which it would be drawn by the time that passed.
    cx.simulate_mouse_down(floor, MouseButton::Left, Modifiers::default());
    // The keyboard goes there with the press, which has all of the window drawn.
    frames(3, cx);
    let mut own = [0; 4];
    for step in 1..=120 {
        let to = floor + point(px(step as f32 / 2.), px(0.));
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
        let more = frames(1, cx);
        own = [0, 1, 2, 3].map(|at| own[at] + more[at]);
    }
    assert!(own[0] >= 100 && own[1..] == [0, 0, 0], "{own:?}");
    let dragged = shows(cx);
    assert_eq!((dragged.left() - first.left()).round(), px(60.));
    cx.simulate_mouse_up(
        floor + point(px(60.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    // The time that passed is told once nobody holds it, and again a second later.
    let ticks = |cx: &mut VisualTestContext| (0..110).any(|_| frames(1, cx)[1] > 0);
    assert!(ticks(cx));
    // Larger by the wheel, it is stretched on its way there, and drawn at that size as it rests.
    cx.simulate_event(ScrollEvent {
        position: floor,
        delta: ScrollDelta::Lines(point(0., 3.)),
        ..Default::default()
    });
    let way = frames(12, cx);
    assert!(way[0] >= 8 && way[1..] == [0, 0, 0], "{way:?}");
    let larger = shows(cx);
    assert!(
        larger.size.height > dragged.size.height * 1.05,
        "{dragged:?} {larger:?}"
    );
    assert_eq!(frames(20, cx)[1..], [1, 0, 0], "it is drawn as it rests");
    assert_eq!(frames(20, cx), [0; 4]);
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
    let has_foot = counts.remove("sidebar/foot").is_some();
    if has_foot && !counts.keys().any(|name| name.starts_with("sidebar/")) {
        counts.remove("sidebar");
    }
    if counts.keys().all(|name| AROUND.contains(&name.as_str())) {
        counts.clear();
    }
    counts
}

/// What was drawn of the window since the last time, each part once.
fn parts() -> BTreeSet<String> {
    counts().into_keys().collect()
}

/// What holds the parts and is drawn with any of them, which costs next to nothing.
const AROUND: [&str; 2] = ["shell", "chat"];

/// These parts with what holds them: the sidebar stays as it was drawn where none of its own is among them.
fn are(names: &[&str]) -> BTreeSet<String> {
    let in_sidebar = names.iter().any(|name| name.starts_with("sidebar/"));
    let names = names.iter().chain(&AROUND).copied();
    let names = names.chain(in_sidebar.then_some("sidebar"));
    names.map(str::to_owned).collect()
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
    let up = |cx: &mut VisualTestContext| {
        cx.simulate_event(ScrollEvent {
            position: messages,
            delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
            ..ScrollEvent::default()
        });
        frames(cx);
    };
    // What leads back to its end comes over the message box as one leaves that.
    up(cx);
    parts();
    up(cx);
    // The line over the message box tells which part of the reply is on screen, where that is another.
    let mut drew = parts();
    drew.remove("strip");
    assert_eq!(drew, are(&["messages", "row"]));
}

/// What a reply shows is moved with it as the chat scrolls, but for a page, which goes by where it lies.
#[gpui_kit::test]
fn a_chat_moves_what_its_replies_show(cx: &mut TestAppContext) {
    let file = |at: usize, name: &str, kind: &str| {
        json!({ "index": at, "name": name, "mediaType": kind, "bytes": 2048, "width": 400,
            "height": 200 })
    };
    let group = |id: String, compare: bool, files: Vec<Value>| {
        json!({ "id": id, "revision": 1, "runId": "run", "toolId": format!("call-{id}"),
            "files": files, "compare": compare })
    };
    let mut shows = chat("c0", 12);
    for (at, message) in shows["messages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        if message["role"] == "assistant" {
            message["laterSentFiles"] = json!([
                group(
                    format!("{at}-a"),
                    false,
                    vec![file(0, "one.png", "image/png")]
                ),
                group(
                    format!("{at}-b"),
                    false,
                    vec![file(1, "of.csv", "text/csv")]
                ),
                group(
                    format!("{at}-c"),
                    false,
                    vec![file(2, "note.md", "text/markdown")]
                ),
                group(
                    format!("{at}-d"),
                    true,
                    vec![file(3, "a.png", "image/png"), file(4, "b.png", "image/png")]
                ),
            ]);
            message["questions"] = json!([{ "id": format!("{at}-q"), "revision": 1,
                "status": "answered", "questions": [{ "id": "a", "question": "Which one?",
                "options": [] }], "response": { "answers": [{ "id": "a", "values": ["This"] }] } }]);
        }
    }
    let workspace = json!({ "version": 3, "conversations": [shows, chat("c1", 1)] });
    let (_, cx) = over(workspace, Place::Chat("c0".into()), cx);
    let messages = place("messages", cx).unwrap().center();
    cx.simulate_mouse_move(messages, None, Modifiers::default());
    turned_once(messages, -300., cx);
    frames(cx);
    drawn();
    for _ in 0..10 {
        turned_once(messages, -16., cx);
        cx.executor().advance_clock(Duration::from_millis(5));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    let counts = drawn();
    assert!(counts["messages"] >= 10, "{counts:?}");
    // Those that came into sight.
    assert!(counts["row"] <= 6, "{counts:?}");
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

/// The page of a sub-agent goes by its own record: what its chat's reply writes meanwhile and what others do draws
/// nothing there, and what it says draws its message alone.
#[gpui_kit::test]
fn a_sub_agents_page_draws_what_it_is_about(cx: &mut TestAppContext) {
    let mut chat = chat("c0", 3);
    let mut reply = message("now", "assistant", "So far".into());
    (reply["status"], reply["runId"]) = ("running".into(), "run".into());
    let agent = |id: &str, said: &str| {
        json!({ "id": id, "agentId": format!("agent-{id}"), "name": id, "status": "running",
            "task": format!("The task of {id}"), "model": "claude-haiku-4-5", "startMs": 10,
            "messages": [{ "id": "m", "text": said, "complete": false, "after": 0 }] })
    };
    let holder = |revision: u64, wind: &str, rocks: &str| {
        json!({ "id": "claude:agents", "name": "Sub-agents", "category": "agent", "revision": revision,
            "status": "running", "facts": [], "sources": [],
            "agents": [agent("wind", wind), agent("rocks", rocks)] })
    };
    let began = json!({ "type": "activity", "text": "", "tool": holder(1, "One", "One") });
    reply["blocks"] = json!([began, { "type": "markdown", "text": "So far" }]);
    chat["messages"].as_array_mut().unwrap().push(reply);
    let workspace = json!({
        "version": 3,
        "installation": { "id": "win", "computerId": "pc", "name": "Desktop", "platform": "windows" },
        "fleet": { "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" }],
            "accounts": [{ "id": "me", "name": "Personal", "provider": "claude", "purpose": "personal" }],
            "connections": [{ "id": "mine", "environmentId": "win", "accountId": "me", "profile": "existing" }] },
        "accounts": { "statuses": { "mine": { "id": "claude", "installed": true, "version": "2.1.400",
            "auth": "ready", "detail": "Signed in", "location": "Windows" } } },
        "conversations": [chat],
        "answers": { "live_runs": [{ "runId": "run", "conversationId": "c0" }] },
    });
    let place = Place::Agent {
        chat: "c0".into(),
        id: "wind".into(),
    };
    let (staged, cx) = over(workspace, place, cx);
    cx.update(|_, cx| look::change(cx, |own| own.panel.open = false));
    let does = |event: Value, cx: &mut VisualTestContext| {
        frames(cx);
        parts();
        staged.says("run", vec![event]);
        cx.run_until_parked();
        counts()
    };
    let says = |text: &str| json!({ "kind": "text", "text": text });
    let tells = |revision, wind: &str, rocks: &str| json!({ "kind": "tool", "tool": holder(revision, wind, rocks) });
    let page = [
        "messages",
        "row",
        "strip",
        "composer",
        "chat/head",
        "chat/whose",
    ];
    for event in [
        says("So far, so good. One more sentence. And"),
        tells(2, "One", "One. Two"),
    ] {
        let drew = does(event.clone(), cx);
        assert!(
            page.iter().all(|own| !drew.contains_key(*own)),
            "{event}: {drew:?}"
        );
    }
    let drew = does(tells(3, "One. Two sentences", "One. Two"), cx);
    assert!(
        drew.contains_key("messages") && drew["row"] <= 4,
        "{drew:?}"
    );
    for own in ["composer", "chat/head", "chat/whose"] {
        assert!(!drew.contains_key(own), "{drew:?}");
    }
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

/// What calls returned arrives one after another as a reader comes by their steps, and each draws its own alone.
#[gpui_kit::test]
fn what_a_call_returned_draws_its_own_step_alone(cx: &mut TestAppContext) {
    let (staged, cx) = open(cx);
    staged.holds("read_tool_output");
    let ran = |at: usize| {
        json!({ "kind": "tool", "tool": {
            "id": format!("call-{at}"), "revision": 1, "category": "tool", "status": "complete",
            "name": "Bash", "operation": "command", "commandRun": true,
            "command": format!("npm run part-{at}"), "detail": format!("Run part {at}"),
            "output": { "lines": 3, "bytes": 60 + at }, "facts": [], "sources": [], "agents": [],
            "elapsedMs": 50, "startMs": at * 25,
        } })
    };
    staged.says("run", (0..8).map(ran).collect());
    for _ in 0..12 {
        frames(cx);
    }
    let waits = staged.asked("read_tool_output").len();
    let mut shown = 0;
    for at in 0..waits {
        parts();
        let text = format!("It ran.\nAll of part {at} is there.\nDone.\n");
        let output = json!({ "truncated": false, "images": [], "imagesOmitted": 0,
            "stdout": { "text": text, "bytes": text.len(), "complete": true },
            "stderr": { "text": "", "bytes": 0, "complete": true } });
        staged.release("read_tool_output", Ok(output));
        cx.run_until_parked();
        let counts = counts();
        let texts = cx.update(|window, _| window.drawn_texts()).into_iter();
        let shows = format!("All of part {at} is there.");
        let drew = counts.get("row").copied().unwrap_or(0);
        // Once more where it comes out as high as it is only then, and never where it is out of sight by now.
        assert_eq!(
            texts.filter(|(text, _)| *text == *shows).count(),
            drew.min(1)
        );
        assert!(drew <= 2, "of {waits}: {counts:?}");
        shown += drew.min(1);
    }
    assert!(shown >= 4, "those in sight were read: {shown} of {waits}");
    settle(cx);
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

/// So it does in the list of where its reader was, however long that is.
#[gpui_kit::test]
fn the_pointer_draws_the_lines_it_passes_over_in_a_list(cx: &mut TestAppContext) {
    let (_, cx) = open(cx);
    let nav = cx.update(|_, cx| cx.model().nav.clone());
    nav.update(cx, |nav, cx| {
        for at in 1..30 {
            nav.go(Place::Chat(format!("c{at}").into()), cx);
        }
    });
    settle(cx);
    let arrow = place("go-back", cx).unwrap().center();
    cx.simulate_mouse_down(arrow, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(arrow, MouseButton::Right, Modifiers::default());
    settle(cx);
    let lines = ["menu/way/2", "menu/way/3"].map(|name| place(name, cx).unwrap().center());
    cx.simulate_mouse_move(lines[0], None, Modifiers::default());
    frames(cx);
    parts();
    cx.simulate_mouse_move(lines[1], None, Modifiers::default());
    frames(cx);
    let counts = counts();
    let names: BTreeSet<String> = counts.keys().cloned().collect();
    assert_eq!(names, are(&["way/line"]));
    // The one it left and the one it came to.
    assert_eq!(counts["way/line"], 2, "{counts:?}");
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
        "sidebar/lights-of",
        "strip",
    ];
    assert_eq!(names, are(&tells));
    assert!(counts["shell"] <= 2, "{counts:?}");
}

/// The prints alone tell how much of a wait is left, which turns with the time, and are drawn for no other second.
#[gpui_kit::test]
fn the_prints_alone_are_drawn_as_a_wait_goes_on(cx: &mut TestAppContext) {
    let (staged, cx) = open(cx);
    cx.update(|_, cx| look::set("side.kind", "rail", cx));
    settle(cx);
    let now = format::parse(NOW).unwrap();
    let draws_them = |second: i64, cx: &mut VisualTestContext| {
        frames(cx);
        parts();
        cx.update(|_, cx| {
            let clock = cx.model().clock.clone();
            clock.update(cx, |clock, cx| clock.put(now + second * 1000, cx));
        });
        frames(cx);
        parts().contains("sidebar")
    };
    assert!(!draws_them(1, cx), "its chat works");
    let rest = json!({ "id": "rest", "revision": 1, "category": "tool", "status": "running",
        "name": "Rest", "operation": "rest", "detail": "See how the build stands", "startMs": 10,
        "until": now + 40_000, "facts": [], "sources": [], "agents": [] });
    staged.says("run", vec![json!({ "kind": "tool", "tool": rest })]);
    assert!(draws_them(2, cx) && draws_them(3, cx), "its chat rests");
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
