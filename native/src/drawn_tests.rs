//! What a frame of the whole window draws anew: what changed and nothing else (`ui::kept`,
//! docs/PERFORMANCE.md). It counts the parts drawn rather than the time they take, so it tells the same
//! on a busy computer. scripts/native-speed.mjs tells the time.
use crate::{
    format, look,
    model::{HasModel, Model, Place, Reading, staged::Staged},
    shell::Shell,
    testing::{place, settle, stage},
    ui::{self, Measures, drawn, kept, measured},
};
use gpui_kit::{
    App, AppContext as _, IntoElement as _, Modifiers, ParentElement as _, ScrollDelta,
    ScrollEvent, Styled as _, TestAppContext, VisualTestContext, Window, base::Root, div, point,
    px, size,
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
    });
    let staged = cx.update(|cx| {
        look::init(&BTreeMap::new(), None, cx);
        ui::init(cx);
        cx.set_global(Measures::default());
        let staged = Model::stage(workspace, format::parse(NOW).unwrap(), cx);
        staged.answers("live_runs", |_| {
            Ok(json!([{ "runId": "run", "conversationId": "c0" }]))
        });
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(Place::Chat("c0".into()), cx));
        staged
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(window, cx));
        Root::new(shell, window, cx)
    });
    cx.simulate_resize(size(px(1380.), px(900.)));
    cx.update(|window, _| window.activate_window());
    settle(cx);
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
