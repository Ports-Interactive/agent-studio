//! What one does in the chat: reading it while it grows, going back to it, and what its toolbar and
//! its dialogs choose.
mod ahead;
mod drops;
mod ends;
mod engine;
mod find;
mod folders;
mod offers;
mod page;
mod pressed;
mod returns;
mod sent;
mod who;

use super::{ChatPage, column::Handle};
use crate::{
    format::{self, Millis},
    model::{HasModel, Letter, Model, Place, staged::Staged, user_message},
    testing::{
        choose, choose_all, click, focused, keys, place, places, reads, settle, stage, turn, wheel,
    },
    ui::typing,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, IntoElement, Modifiers, MouseButton, ParentElement, Pixels,
    ScrollDelta, ScrollEvent, SharedString, Styled, TestAppContext, VisualTestContext, div, point,
    px,
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc, time::Duration};

fn now() -> Millis {
    format::parse("2026-12-22T12:00:00.000Z").unwrap()
}

/// A message of a chat, written in the morning.
fn message(id: &str, role: &str, text: &str, more: Value) -> Value {
    let mut message = json!({
        "id": id, "role": role, "status": "complete",
        "createdAt": "2026-12-22T09:00:00.000Z",
        "blocks": [{ "type": "markdown", "text": text }],
    });
    if role == "assistant" {
        message["runId"] = format!("run-{id}").into();
        message["settings"] = json!({ "provider": "claude", "model": "opus" });
    }
    let more = more.as_object().cloned().unwrap_or_default();
    message.as_object_mut().unwrap().extend(more);
    message
}

/// A chat of `turns` questions with their answers.
fn long(id: &str, turns: usize) -> Value {
    let turn = |at: usize| {
        let answer = format!(
            "Answer {at}\n\n{}",
            "It goes on for some lines. ".repeat(12)
        );
        [
            message(
                &format!("{id}-u{at}"),
                "user",
                &format!("Question {at}"),
                json!({}),
            ),
            message(&format!("{id}-a{at}"), "assistant", &answer, json!({})),
        ]
    };
    let messages: Vec<Value> = (0..turns).flat_map(turn).collect();
    json!({
        "id": id, "title": id, "settings": { "provider": "claude", "model": "opus" },
        "createdAt": "2026-12-22T09:00:00.000Z", "updatedAt": "2026-12-22T09:00:00.000Z",
        "messages": messages,
    })
}

/// The window's chat over a workspace, going to `to`.
struct Shown<'a> {
    app: Staged,
    page: Entity<ChatPage>,
    cx: &'a mut VisualTestContext,
}

fn open(workspace: Value, to: Place, cx: &mut TestAppContext) -> Shown<'_> {
    let app = cx.update(|cx| {
        format::set_locale("en-US");
        let app = Model::stage(workspace, now(), cx);
        let nav = cx.model().nav.clone();
        nav.update(cx, |nav, cx| nav.go(to, cx));
        app
    });
    let made: Rc<RefCell<Option<Entity<ChatPage>>>> = Rc::default();
    let page = made.clone();
    let (_, cx) = stage(cx, move |window, cx| {
        let page = page
            .borrow_mut()
            .get_or_insert_with(|| cx.new(|cx| ChatPage::new(window, cx)))
            .clone();
        let over = cx.model().nav.read(cx).over();
        let over: Vec<_> = over.map(|(_, view)| view.clone()).collect();
        let chat = div().flex().flex_col().size_full().child(page);
        let root = crate::kit::page(cx).put(chat);
        let root = over.into_iter().fold(root, |root, view| root.put(view));
        root.into_any_element()
    });
    settle(cx);
    let page = made.borrow().clone().expect("it was drawn");
    Shown { app, page, cx }
}

impl Shown<'_> {
    fn go(&mut self, to: Place) {
        self.cx.update(|_, cx| {
            let nav = cx.model().nav.clone();
            nav.update(cx, |nav, cx| nav.go(to, cx));
        });
        settle(self.cx);
    }

    fn column(&mut self) -> Handle {
        self.page.read_with(self.cx, |page, cx| {
            let messages = page.messages.as_ref().expect("a chat shows");
            messages.read(cx).handle().clone()
        })
    }

    /// The rows on screen, by their names, with where each begins below the top of the view.
    fn rows(&mut self) -> Vec<(SharedString, f64)> {
        self.column().with(|column| {
            let shown = column.shown().iter();
            let named = shown.map(|(at, y)| (column.piece(*at).key.clone(), *y));
            named.collect()
        })
    }

    fn row(&mut self, name: &str) -> Option<f64> {
        let rows = self.rows();
        rows.into_iter()
            .find(|(key, _)| key == name)
            .map(|(_, y)| y)
    }

    /// Turns the wheel over the messages by so many pixels, down where that is more than nothing.
    fn wheel(&mut self, by: f32) {
        wheel("chat", by, self.cx);
    }
}

/// As many frames as a display of 240 Hz shows in half a second.
fn quick_frames(cx: &mut VisualTestContext) {
    for _ in 0..120 {
        cx.executor().advance_clock(Duration::from_micros(4167));
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_notch_of_the_wheel_leaves_the_end_and_more_come_back(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let column = shown.column();
    let turn = |lines: f32, cx: &mut VisualTestContext| {
        let position = place("chat", cx).expect("the chat").center();
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., lines)),
            ..ScrollEvent::default()
        });
        quick_frames(cx);
    };
    turn(3., shown.cx);
    assert!(!column.with(|column| column.is_at_its_end()));
    turn(-9., shown.cx);
    assert!(column.with(|column| column.is_at_its_end()));
}

#[gpui_kit::test]
fn the_middle_button_leaves_the_end_and_comes_back_to_it(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let (at, none) = (shown.place("chat").unwrap().center(), Modifiers::default());
    shown.cx.simulate_mouse_down(at, MouseButton::Middle, none);
    shown.cx.simulate_mouse_up(at, MouseButton::Middle, none);
    let goes = |by: f32, shown: &mut Shown| {
        let to = at + point(px(0.), px(by));
        shown.cx.simulate_mouse_move(to, None, none);
        settle(shown.cx);
    };
    goes(-80., &mut shown);
    assert!(!shown.follows());
    goes(300., &mut shown);
    assert!(shown.follows());
    keys("escape", shown.cx);
    goes(-80., &mut shown);
    assert!(shown.follows(), "it ended");
}

#[gpui_kit::test]
fn a_bubble_is_as_wide_as_its_words(cx: &mut TestAppContext) {
    let mut chat = long("one", 1);
    chat["messages"][0] = message("said", "user", "Which one?", json!({}));
    let workspace = json!({ "conversations": [chat] });
    let shown = open(workspace, Place::Chat("one".into()), cx);
    let bubble = place("said/mine/words/bubble", shown.cx)
        .expect("the bubble")
        .size;
    assert!(bubble.width < px(140.), "{bubble:?}");
}

#[gpui_kit::test]
fn a_chat_opens_at_its_end_and_goes_back_to_where_it_was_read(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30), long("two", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    assert!(shown.column().with(|column| column.is_at_its_end()));
    assert!(shown.row("one-a29/who").is_some(), "{:?}", shown.rows());
    shown.wheel(-900.);
    let read = shown.rows()[0].clone();
    assert!(!shown.column().with(|column| column.is_at_its_end()));
    shown.go(Place::Chat("two".into()));
    assert!(shown.column().with(|column| column.is_at_its_end()));
    shown.go(Place::Chat("one".into()));
    assert_eq!(shown.rows()[0], read);
}

impl Shown<'_> {
    fn model(&mut self) -> Model {
        self.cx.update(|_, cx| cx.model().clone())
    }

    fn follows(&mut self) -> bool {
        self.column().with(|column| column.is_at_its_end())
    }

    /// Sends a message in the chat `id`, and answers the run of its reply once the app has both.
    fn send(&mut self, id: &str, text: &str) -> String {
        let (model, id) = (self.model(), SharedString::from(id.to_owned()));
        let letter = Letter {
            message: Some(Value::Object(user_message(text))),
            model_name: "Opus 5.6".into(),
            ..Letter::default()
        };
        model.replies.update(self.cx, |replies, cx| {
            replies.send(&id, letter, cx).detach();
        });
        self.cx.run_until_parked();
        let chat = self.app.chat(&id).expect("the app has the chat");
        let reply = chat["messages"].as_array().unwrap().last().unwrap();
        reply["runId"].as_str().expect("its reply runs").to_owned()
    }

    /// The reply of `run` has written `text` by now.
    fn writes(&mut self, run: &str, text: &str) {
        let written = json!({ "kind": "text", "text": text });
        self.app.says(run, vec![written]);
        settle(self.cx);
    }

    fn place(&mut self, name: &str) -> Option<Bounds<Pixels>> {
        place(name, self.cx)
    }
}

/// What a reply brings shows by itself only while its reader is at the chat's end, and going down
/// there has them follow it again.
#[gpui_kit::test]
fn a_running_reply_is_followed_from_the_end_alone(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 20)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let run = shown.send("one", "Go on");
    let grown = |lines: usize| "It goes on for some lines. ".repeat(lines);
    shown.writes(&run, &grown(40));
    assert!(shown.follows());
    let end = shown.rows();
    shown.writes(&run, &grown(80));
    assert!(shown.follows());
    assert_ne!(shown.rows(), end, "it moved on");
    // A small step up is a place to read at, while what stands below goes on down.
    shown.wheel(-30.);
    let read = shown.rows()[0].clone();
    assert!(!shown.follows());
    shown.writes(&run, &grown(160));
    assert_eq!(shown.rows()[0], read, "what is read stays");
    assert!(!shown.follows());
    shown.wheel(4000.);
    assert!(shown.follows());
    shown.writes(&run, &grown(200));
    assert!(shown.follows(), "going down to the end follows it again");
}

/// However many notches the wheel turns at once, the chat goes as far, through messages nobody knew
/// the height of.
#[gpui_kit::test]
fn a_fast_turn_of_the_wheel_goes_as_far_as_it_turned(cx: &mut TestAppContext) {
    // Many short lines, which are higher than as many words are guessed to be.
    let tall = |id: &str| {
        let text = "Yes.\n\n".repeat(60);
        let messages =
            (0..4).map(|at| message(&format!("{id}-{at}"), "assistant", &text, json!({})));
        json!({
            "id": id, "title": id, "settings": { "provider": "claude", "model": "opus" },
            "createdAt": "2026-12-22T09:00:00.000Z", "updatedAt": "2026-12-22T09:00:00.000Z",
            "messages": messages.collect::<Vec<_>>(),
        })
    };
    let workspace = json!({ "conversations": [tall("up"), tall("down")] });
    let mut shown = open(workspace, Place::Chat("up".into()), cx);
    // The same rows, each within a pixel of where the others have it.
    let alike = |some: &[(SharedString, f64)], others: &[(SharedString, f64)]| {
        let close = |(one, other): (&(SharedString, f64), &(SharedString, f64))| {
            one.0 == other.0 && (one.1 - other.1).abs() < 1.
        };
        let all = some.len() == others.len() && some.iter().zip(others).all(close);
        assert!(all, "{some:#?}\n{others:#?}");
    };
    turn("chat", -20., shown.cx);
    let fast = shown.rows();
    // Once more, a notch at a time over what was seen.
    shown.wheel(40_000.);
    assert!(shown.follows());
    for _ in 0..20 {
        turn("chat", -1., shown.cx);
    }
    alike(&fast, &shown.rows());

    shown.go(Place::Chat("down".into()));
    let from_beginning = |shown: &mut Shown| {
        shown.column().with(|column| {
            column.turns_up();
            column.scroll_to(0.);
        });
        // Moved by hand, of which nothing hears.
        shown.cx.update(|window, _| window.refresh());
        settle(shown.cx);
    };
    from_beginning(&mut shown);
    turn("chat", 20., shown.cx);
    assert!(!shown.follows());
    let fast = shown.rows();
    from_beginning(&mut shown);
    for _ in 0..20 {
        turn("chat", 1., shown.cx);
    }
    alike(&fast, &shown.rows());
}

/// What is chosen goes across messages, those far out of sight among them, and copies in the order it
/// is read.
#[gpui_kit::test]
fn a_whole_chat_is_chosen_and_copied(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let drawn = shown.rows().len();
    let answer = shown.place("prose").expect("an answer's text");
    // Beside the text of a message as well as on it.
    let beside = point(answer.right() + px(4.), answer.center().y);
    shown.cx.simulate_click(beside, Modifiers::default());
    settle(shown.cx);
    choose_all(shown.cx);
    let copies = match cfg!(target_os = "macos") {
        true => "cmd-c",
        false => "ctrl-c",
    };
    keys(copies, shown.cx);
    // What is out of sight is gathered for three milliseconds of each frame, and so over more frames the
    // busier the computer is.
    let copied = (0..50).find_map(|_| {
        settle(shown.cx);
        let copied = shown.cx.read_from_clipboard();
        copied.and_then(|item| item.text())
    });
    let copied = copied.expect("something was copied");
    let mut from = 0;
    for turn in 0..30 {
        for said in ["Question", "Answer"] {
            let said = format!("{said} {turn}\n");
            let at = copied[from..].find(&said);
            from += at.unwrap_or_else(|| panic!("no {said:?} after {from} in {copied:?}"));
        }
    }
    assert!(shown.follows());
    assert!(drawn < 30, "{drawn}");
}

/// A way back to the latest messages is offered once they lie more than a few lines below.
#[gpui_kit::test]
fn jump_to_latest_goes_to_the_end_and_follows_it(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let button = "jump-to-latest";
    assert!(shown.place(button).is_none());
    shown.wheel(-50.);
    assert!(
        shown.place(button).is_none(),
        "the end is a few lines below"
    );
    shown.wheel(-900.);
    click(button, shown.cx);
    assert!(shown.follows() && shown.place(button).is_none());
    // From the keyboard, which goes on in the composer.
    shown.wheel(-900.);
    assert!(shown.place(button).is_some());
    while focused(shown.cx).as_deref() != Some(button) {
        keys("tab", shown.cx);
    }
    keys("enter", shown.cx);
    assert!(shown.follows());
    assert!(shown.cx.update(|window, _| typing(window)));
}

/// Whoever asks for a reply is shown where it begins, also one that did nothing but say something.
#[gpui_kit::test]
fn a_reply_is_gone_to_by_itself(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let chat = shown.model().workspace;
    let chat = shown.cx.update(|_, cx| chat.read(cx).held("one"));
    let chat = chat.expect("it shows");
    for (at, name) in [(3, "one-a3"), (20, "one-a20")] {
        let of = super::Of {
            chat: chat.clone(),
            chat_id: "one".into(),
            message: name.into(),
            last: false,
            read_only: false,
        };
        shown.cx.update(|_, cx| super::go_to_reply(&of, cx));
        settle(shown.cx);
        let read = reads(shown.cx);
        let is_there = |text: &str| read.iter().any(|line| line.contains(text));
        assert!(is_there(&format!("Answer {at}")), "{read:#?}");
        assert!(!is_there(&format!("Answer {}", at + 9)) && !shown.follows());
    }
}

/// Each step has the pointer over something else, which shows what can be done with it although the pointer
/// stays, whatever else is drawn meanwhile.
#[gpui_kit::test]
fn what_comes_under_a_still_pointer_shows_so(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    for _ in 0..12 {
        shown.wheel(-17.);
    }
}

/// A message sent glides into view, from wherever its reader was.
#[gpui_kit::test]
fn a_message_sent_from_the_end_glides_into_view(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let run = shown.send("one", "Go on");
    let glides = shown.column().with(|column| column.is_moving());
    assert!(glides, "it is on its way");
    settle(shown.cx);
    let ended = shown.column().with(|column| column.is_moving());
    assert!(!ended && shown.follows());
    shown.app.ends(&run, "complete");
    settle(shown.cx);
    shown.wheel(-900.);
    assert!(!shown.follows());
    shown.send("one", "And on");
    settle(shown.cx);
    assert!(shown.follows());
}

/// A chat is read aloud in its order: whose each message is and when, its words, and how a reply ended
/// or what it does now.
#[gpui_kit::test]
fn a_chat_is_read_to_who_cannot_see_it(cx: &mut TestAppContext) {
    let ended = json!({ "modelName": "Opus 5.6", "status": "error", "error": "The CLI ended." });
    let mut chat = long("one", 0);
    chat["messages"] = json!([
        message("u", "user", "Which tests fail?", json!({})),
        message("a", "assistant", "Two of them.", ended),
    ]);
    let workspace = json!({ "conversations": [chat] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let at = super::days::clock("2026-12-22T09:00:00.000Z").unwrap();
    let read = reads(shown.cx);
    let mut left = read.iter();
    for line in [
        format!("Article You, {at}"),
        "Label Which tests fail?".into(),
        format!("Heading Opus 5.6, {at}"),
        "Label Two of them.".into(),
        "Label The CLI ended.".into(),
    ] {
        assert!(left.any(|read| *read == line), "{line} in {read:#?}");
    }
    shown.send("one", "Go on");
    settle(shown.cx);
    let read = reads(shown.cx);
    assert!(
        read.iter().any(|line| line.starts_with("Status Thinking")),
        "{read:#?}"
    );
}

/// An alert opens its chat at its end, wherever that was read.
#[gpui_kit::test]
fn a_chat_whose_place_is_forgotten_opens_at_its_end(cx: &mut TestAppContext) {
    let workspace = json!({ "conversations": [long("one", 30), long("two", 3)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    shown.wheel(-900.);
    shown.go(Place::Chat("two".into()));
    shown.cx.update(|_, cx| super::forget_place("one", cx));
    shown.go(Place::Chat("one".into()));
    assert!(shown.follows());
    // The one that shows stays where it is.
    shown.wheel(-900.);
    let read = shown.rows();
    shown.cx.update(|_, cx| super::forget_place("one", cx));
    settle(shown.cx);
    assert_eq!(shown.rows(), read);
}

/// What is made of a chat's replies, their work among it, goes with the chat once others were shown
/// since: held for longer, every chat ever opened would stay whole.
#[gpui_kit::test]
fn a_chat_that_shows_no_longer_is_let_go(cx: &mut TestAppContext) {
    let chats = (0..12).map(|at| {
        let mut chat = long(&format!("chat-{at}"), 2);
        let calls = (0..3).map(|call| {
            json!({ "type": "activity", "text": "Bash", "tool": { "id": format!("t{call}"),
                "revision": 1, "category": "tool", "name": "Bash", "status": "complete",
                "operation": "command", "detail": "npm run check" } })
        });
        let messages = chat["messages"].as_array_mut().unwrap();
        let last = messages.last_mut().unwrap();
        let blocks = last["blocks"].as_array_mut().unwrap();
        blocks.splice(0..0, calls);
        chat
    });
    let workspace = json!({ "conversations": chats.collect::<Vec<_>>() });
    let mut shown = open(workspace, Place::Chat("chat-0".into()), cx);
    for at in 1..12 {
        shown.go(Place::Chat(format!("chat-{at}").into()));
    }
    shown.go(Place::NewChat);
    let held =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.model().workspace.read(cx).held_count());
    assert!(held(shown.cx) <= 5, "{} are held", held(shown.cx));
}

/// The workspace of the chat's pictures, which has a computer with an account of each agent and two
/// of Claude's.
fn pictured() -> Value {
    serde_json::from_str(include_str!("../../pictures/workspaces/chat.json")).unwrap()
}

/// An id of that workspace.
fn id(number: u32) -> String {
    format!("00000000-0000-4000-8000-{number:012}")
}

impl Shown<'_> {
    /// The settings the next message goes with, and where.
    fn next(&mut self) -> (Value, String) {
        let model = self.model();
        model.next.read_with(self.cx, |next, cx| {
            let settings = serde_json::to_value(next.settings(cx)).unwrap();
            let folder = next.location(cx).map(|location| location.path.to_string());
            (settings, folder.unwrap_or_default())
        })
    }
}

/// The reply `run` of the chat `chat` runs, as this app tells it.
fn live(run: &str, chat: &str) -> Value {
    json!([{ "runId": run, "conversationId": chat, "job": false, "ended": false, "seq": 0 }])
}

/// The card of a chat an agent started opens it while the reply that did runs, and its line over the
/// toolbar leads back.
#[gpui_kit::test]
fn a_started_chat_and_the_one_that_started_it_lead_to_each_other(cx: &mut TestAppContext) {
    let mut workspace = pictured();
    let chats = workspace["conversations"].as_array_mut().unwrap();
    let starter = chats.iter_mut().find(|chat| chat["id"] == id(211));
    starter.unwrap()["messages"][1]["status"] = "running".into();
    workspace["answers"]["live_runs"] = live(&id(4002), &id(211));
    let mut shown = open(workspace, Place::Chat(id(211).into()), cx);
    click(&format!("{}/started/{}", id(4001), id(212)), shown.cx);
    fn place(shown: &mut Shown<'_>) -> Place {
        let model = shown.model();
        model.nav.read_with(shown.cx, |nav, _| nav.place().clone())
    }
    assert_eq!(place(&mut shown), Place::Chat(id(212).into()));
    click("whose/back", shown.cx);
    assert_eq!(place(&mut shown), Place::Chat(id(211).into()));
}

/// The chats a reply started have their cards while it runs. Once it ended its work alone says that it
/// started them, one that still works among them.
#[gpui_kit::test]
fn a_reply_that_ended_shows_no_cards_of_the_chats_it_started(cx: &mut TestAppContext) {
    // As the core records the call (`chat_tool` in its activity.rs).
    let starts = |at: usize| {
        json!({ "type": "activity", "text": "Start a chat", "tool": {
            "id": format!("start-{at}"), "revision": 1, "category": "tool", "name": "Start a chat",
            "operation": "chat", "status": "complete", "detail": format!("helper-{at}"),
            "facts": [], "sources": [], "agents": [] } })
    };
    let mut blocks: Vec<Value> = (0..3).map(starts).collect();
    blocks.push(json!({ "type": "markdown", "text": "All are looked at." }));
    let running = json!({ "status": "running", "runId": "asked", "blocks": blocks });
    let mut one = long("one", 1);
    one["messages"][1] = message("a", "assistant", "", running);
    let helper = |(at, status): (usize, &str)| {
        let mut own = long(&format!("helper-{at}"), 1);
        own["createdAt"] = json!(format!("2026-12-22T09:0{at}:00.000Z"));
        own["startedBy"] = json!({ "chatId": "one", "runId": "asked" });
        own["messages"][1]["status"] = status.into();
        own
    };
    let helpers = ["complete", "running", "error"].into_iter().enumerate();
    let chats = std::iter::once(one).chain(helpers.map(helper));
    let workspace = json!({ "conversations": chats.collect::<Vec<_>>(),
        "answers": { "live_runs": live("asked", "one") } });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    let cards = |shown: &mut Shown<'_>| {
        let name = |at: usize| format!("a/started/helper-{at}");
        (0..3)
            .filter(|at| shown.place(&name(*at)).is_some())
            .collect::<Vec<_>>()
    };
    let says = |shown: &mut Shown<'_>, words: &str| {
        let read = reads(shown.cx);
        read.iter().any(|line| line.contains(words))
    };
    assert_eq!(cards(&mut shown), [0, 1, 2]);
    shown.app.ends("asked", "complete");
    settle(shown.cx);
    assert!(says(&mut shown, "All are looked at."));
    assert_eq!(cards(&mut shown), [0; 0]);
    assert!(!says(&mut shown, "helper-"));
    // Nor where it had them, once that is opened.
    click("a/work//history", shown.cx);
    for at in 0..3 {
        let line = format!("Started the chat helper-{at}");
        assert!(says(&mut shown, &line), "{:#?}", reads(shown.cx));
    }
    assert_eq!(cards(&mut shown), [0; 0]);
    // Nor in a chat that shows no work at all.
    let hide = |cx: &mut gpui_kit::App| crate::look::set("chat.work", "line", cx);
    shown.cx.update(|_, cx| hide(cx));
    settle(shown.cx);
    assert!(says(&mut shown, "All are looked at."));
    assert_eq!(cards(&mut shown), [0; 0]);
}

/// A chat the app cannot read says why, and is read again when asked.
#[gpui_kit::test]
fn a_chat_that_could_not_be_read_is_read_again(cx: &mut TestAppContext) {
    // More than the window keeps whole, of which the last is not.
    let chats: Vec<Value> = (0..40).map(|at| long(&format!("chat-{at}"), 3)).collect();
    let workspace = json!({ "conversations": chats });
    let mut shown = open(workspace, Place::Chat("chat-0".into()), cx);
    let last = shown.app.chat("chat-39").unwrap();
    shown
        .app
        .answers("adopt_chats", |_| Err("The disk is gone.".into()));
    shown.go(Place::Chat("chat-39".into()));
    assert!(shown.place("read-again").is_some());
    shown.app.answers("adopt_chats", move |_| {
        Ok(json!({ "chats": [{ "id": "chat-39", "file": "f", "chat": last, "kept": [] }] }))
    });
    click("read-again", shown.cx);
    assert!(shown.row("chat-39-a2/who").is_some());
}

/// Keys that scroll do so with the keyboard nowhere too, and a field keeps those that are its own.
#[gpui_kit::test]
fn keys_scroll_the_chat_from_anywhere_but_a_field(cx: &mut TestAppContext) {
    use gpui_kit::{Keystroke, OperatingSystem};
    let workspace = json!({ "conversations": [long("one", 30)] });
    let mut shown = open(workspace, Place::Chat("one".into()), cx);
    fn press(key: &str, shown: &mut Shown<'_>) {
        let key = Keystroke::parse_with_os(key, OperatingSystem::Windows).unwrap();
        let page = shown.page.clone();
        shown.cx.update(|window, cx| {
            page.update(cx, |page, cx| page.take_key(&key, window, cx));
        });
        settle(shown.cx);
    }
    press("pageup", &mut shown);
    assert!(!shown.follows());
    keys("end", shown.cx);
    assert!(shown.follows(), "the chat has the keyboard now");
    press("a", &mut shown);
    assert!(shown.follows());
}
