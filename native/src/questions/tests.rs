//! What a user does with the questions, forms and plans of a reply, in a window that is never shown
//! (tests/questions.spec.ts, elicitations.spec.ts and plan-mode.spec.ts).
use super::*;
use crate::{
    model::{Chat, Event, Model, Status, staged::Staged},
    testing::{choose_all, click, focused, keys, place, reads, settle, stage},
    text::links,
};
use gpui_kit::{Entity, ParentElement, Styled, TestAppContext, VisualTestContext, div, px};
use serde_json::value::RawValue;
use std::cell::{Cell, RefCell};

const RUN: &str = "00000000-0000-4000-8000-000000000001";
const ASKED: &str = "00000000-0000-4000-8000-0000000000a1";

/// A window on what the reply of a chat asks, which stands alone in it.
struct Window_<'a> {
    staged: Staged,
    /// Whether the window shows the chat, rather than another or a page.
    shows: Rc<Cell<bool>>,
    /// How wide the reply stands in it.
    wide: Rc<Cell<f32>>,
    cx: &'a mut VisualTestContext,
}

/// The window of a chat whose reply runs, `more` of which is its own.
fn open(more: Value, cx: &mut TestAppContext) -> Window_<'_> {
    let mut reply = json!({
        "id": "reply", "role": "assistant", "status": "running", "runId": RUN, "blocks": [],
        "createdAt": "2026-12-22T14:59:00.000Z",
    });
    let more = more.as_object().cloned().unwrap_or_default();
    reply.as_object_mut().unwrap().extend(more);
    let place = |id: &str, platform: &str| json!({ "id": id, "computerId": id, "name": id, "platform": platform });
    let account = |id: &str, place: &str| json!({ "id": id, "environmentId": place, "accountId": "a", "profile": "existing" });
    let ready = json!({ "installed": true, "auth": "ready" });
    let workspace = json!({
        "installation": { "id": "here", "computerId": "here", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "here", "name": "Desktop" }, { "id": "vps", "name": "VPS" }],
            "environments": [place("here", "windows"), place("vps", "linux")],
            "accounts": [{ "id": "a", "name": "Codex", "provider": "codex",
                "purpose": "personal" }],
            "connections": [account("own", "here"), account("far", "vps")],
        },
        "accounts": { "statuses": { "own": ready } },
        "conversations": [{
            "id": "chat", "title": "A chat", "messages": [reply],
            "settings": { "provider": "codex", "connectionId": "own" },
        }],
    });
    let staged = cx.update(|cx| Model::stage(workspace, 1_797_951_600_000, cx));
    staged.answers("answer_question", |_| Ok(Value::Null));
    let (shows, wide) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(600.)));
    let (shown, room) = (shows.clone(), wide.clone());
    let (_, cx) = stage(cx, move |window, cx| {
        if !shown.get() {
            return div().into_any_element();
        }
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold("chat", cx));
        let of = Of {
            chat: held.expect("the workspace has it"),
            chat_id: "chat".into(),
            message: "reply".into(),
            last: true,
            read_only: false,
        };
        let asked = asked(&of, cx).into_iter().map(|asked| asked.card);
        let pieces: Vec<Piece> = asked.chain(others(&of, cx)).collect();
        let drawn = pieces.iter().map(|piece| (piece.draw)(window, cx));
        let drawn: Vec<_> = drawn.collect();
        let page = crate::kit::page(cx);
        page.put(div().w(px(room.get())).children(drawn))
            .into_any_element()
    });
    Window_ {
        staged,
        shows,
        wide,
        cx,
    }
}

impl Window_<'_> {
    fn chat(&mut self) -> Entity<Chat> {
        self.cx.update(|_, cx| {
            let workspace = cx.model().workspace.clone();
            workspace.update(cx, |workspace, cx| workspace.hold("chat", cx).unwrap())
        })
    }

    fn change(&mut self, change: impl FnOnce(&mut Chat)) {
        let chat = self.chat();
        self.cx.update(|_, cx| {
            chat.update(cx, |chat, cx| {
                change(chat);
                cx.notify();
            })
        });
        settle(self.cx);
    }

    /// The reply reports `event`.
    fn says(&mut self, event: Value) {
        let raw = RawValue::from_string(event.to_string()).unwrap();
        let event = Event::read(&raw).expect("an event the window knows");
        self.change(|chat| {
            chat.hear(RUN, vec![event]);
        });
    }

    fn asks(&mut self, questions: Value) {
        self.says(json!({ "kind": "question", "question": {
            "id": ASKED, "revision": 1, "status": "pending", "questions": questions,
        } }));
    }

    fn ends(&mut self, status: &str) {
        self.change(|chat| chat.end(RUN, Ok(status.into()), 0.));
    }

    fn click(&mut self, part: &str) {
        click(&format!("question/{ASKED}/{part}"), self.cx);
    }

    fn has(&mut self, part: &str) -> bool {
        place(&format!("question/{ASKED}/{part}"), self.cx).is_some()
    }

    /// Whether something reads as `text`, whole.
    fn reads(&mut self, text: &str) -> bool {
        let lines = reads(self.cx);
        lines.iter().any(|line| {
            let words = line.split_once(' ').map(|(_, words)| words);
            words == Some(text)
        })
    }

    #[track_caller]
    fn is_read(&mut self, text: &str) {
        if !self.reads(text) {
            panic!("nothing reads {text}: {:#?}", reads(self.cx));
        }
    }

    /// Goes elsewhere in the window, and back to the chat.
    fn leaves_and_returns(&mut self) {
        for shown in [false, true] {
            self.shows.set(shown);
            settle(self.cx);
        }
    }

    /// What the message box is told of what waits.
    fn waiting<R>(&mut self, ask: impl FnOnce(&Waiting, &mut Window, &mut App) -> R) -> Option<R> {
        let chat = self.chat();
        let told = self.cx.update(|window, cx| {
            let waiting = waiting(&chat, &"chat".into(), cx)?;
            Some(ask(&waiting, window, cx))
        });
        settle(self.cx);
        told
    }

    fn answers(&self) -> Vec<Value> {
        self.staged.asked("answer_question")
    }
}

fn option(label: &str) -> Value {
    json!({ "label": label, "description": "" })
}

fn three_questions() -> Value {
    json!([
        { "id": "format", "header": "Format", "question": "Choose a format", "multiSelect": false,
            "options": [option("Brief"), option("Detailed")] },
        { "id": "sections", "header": "Sections", "question": "Which sections?",
            "multiSelect": true, "options": [option("Intro"), option("Examples")] },
        { "id": "__proto__", "header": "Notes", "question": "Any extra notes?",
            "multiSelect": false, "options": [] },
    ])
}

/// The values an answer was sent with, a question after the other.
fn values(answer: &Value) -> Vec<Value> {
    let answers = answer["answer"]["answers"].as_array().unwrap().iter();
    answers.map(|own| own["values"].clone()).collect()
}

#[gpui_kit::test]
fn questions_are_answered_together_and_nothing_goes_before_send(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    window.is_read("Choose a format");
    window.is_read("Which sections?");
    window.is_read("0 of 3 answered");
    // One of a question that takes one answer stands for the others, and is let go of again.
    window.click("option-1");
    window.click("option-0");
    window.click("option-0");
    window.is_read("0 of 3 answered");
    window.click("option-0");
    window.click("1/option-0");
    window.click("1/option-1");
    window.click("1/text");
    window.cx.simulate_input("Closing thoughts");
    settle(window.cx);
    window.is_read("2 of 3 answered");
    window.click("send");
    assert!(
        window.answers().is_empty(),
        "nothing goes without every answer"
    );
    window.click("2/text");
    window
        .cx
        .simulate_input("Keep literal <script> and $(text)");
    // Enter sends there, once all have an answer, and with Shift it begins another line.
    keys("shift-enter", window.cx);
    window.cx.simulate_input("Second line");
    settle(window.cx);
    assert!(
        !window.reads("3 of 3 answered"),
        "that is told by Send alone"
    );
    // An answer can be another until then.
    window.click("text");
    window.cx.simulate_input("Custom format");
    settle(window.cx);
    window.click("option-1");
    window
        .staged
        .answers("answer_question", |_| Err("Computer offline.".into()));
    window.click("send");
    window.is_read("Computer offline.");
    window
        .staged
        .answers("answer_question", |_| Ok(Value::Null));
    window.click("2/text");
    keys("enter", window.cx);
    let sent = window.answers();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[1],
        json!({ "runId": RUN, "connectionId": "own", "answer": {
            "requestId": ASKED, "skipped": false, "answers": [
                { "id": "format", "values": ["Detailed"] },
                { "id": "sections", "values": ["Intro", "Examples", "Closing thoughts"] },
                { "id": "__proto__",
                    "values": ["Keep literal <script> and $(text)\nSecond line"] },
            ],
        } })
    );
    // From then on it says what was answered, whichever way the reply goes on.
    for ended in [false, true] {
        if ended {
            window.ends("complete");
        }
        assert!(!window.has("send"));
        window.is_read("Intro, Examples, Closing thoughts");
    }
}

/// Send stands at the end of the card, how far it is beside it, and what leaves it to the agent at the beginning,
/// however narrow the card is.
#[gpui_kit::test]
fn send_stands_at_the_end_of_the_card(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    window.click("option-0");
    window.is_read("1 of 3 answered");
    window.is_read("Decide the rest yourself");
    let mut lines = Vec::new();
    for wide in (200_u16..=600).step_by(20) {
        window.wide.set(wide.into());
        let parts = ["option-0", "leave", "sends", "send"];
        let [option, leave, sends, send] = parts.map(|part| {
            let part = format!("question/{ASKED}/{part}");
            place(&part, window.cx).expect("it shows")
        });
        assert_eq!(leave.left(), option.left(), "{wide} wide");
        assert_eq!(send.right(), option.right(), "{wide} wide");
        // How far it is goes with it.
        assert_eq!(sends.right(), send.right(), "{wide} wide");
        assert!(sends.left() < send.left(), "{wide} wide");
        lines.push(leave.bottom() > send.top());
    }
    lines.dedup();
    assert_eq!(lines, [false, true], "two lines, then one");
}

#[gpui_kit::test]
fn the_keyboard_answers_a_question(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    let on = |part: &str| Some(format!("question/{ASKED}/{part}"));
    keys("tab", window.cx);
    assert_eq!(focused(window.cx), on("option-0"));
    keys("tab space", window.cx);
    keys("tab tab space tab space tab", window.cx);
    window.cx.simulate_input("1 more");
    settle(window.cx);
    window.is_read("2 of 3 answered");
    keys("tab", window.cx);
    window.cx.simulate_input("None");
    keys("enter", window.cx);
    let answer = window.answers().remove(0);
    let expected = [
        json!(["Detailed"]),
        json!(["Intro", "Examples", "1 more"]),
        json!(["None"]),
    ];
    assert_eq!(values(&answer), expected);
}

#[gpui_kit::test]
fn the_message_box_answers_what_waits(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    assert!(window.waiting(|_, _, _| ()).is_none());
    window.asks(three_questions());
    let digit = |digit: usize| {
        move |waiting: &Waiting, window: &mut Window, cx: &mut App| waiting.digit(digit, window, cx)
    };
    // The numbers choose in the first question without an answer, and go on to the next by themselves.
    assert_eq!(window.waiting(digit(3)), Some(false));
    assert_eq!(window.waiting(digit(2)), Some(true));
    assert_eq!(window.waiting(digit(1)), Some(true));
    window.is_read("2 of 3 answered");
    // Nothing goes before all have one: Enter goes on to what is open, which has no options.
    assert_eq!(
        window.waiting(|waiting, _, cx| waiting.enter(cx)),
        Some(true)
    );
    assert_eq!(window.waiting(digit(1)), Some(false));
    assert!(window.answers().is_empty());
    // Words written there answer what is open, and leave the rest as it is.
    window.waiting(|waiting, _, cx| waiting.says(" Be brief. ", cx));
    let answer = window.answers().remove(0);
    let expected = [json!(["Detailed"]), json!(["Intro"]), json!(["Be brief."])];
    assert_eq!(values(&answer), expected);
    assert!(window.waiting(|_, _, _| ()).is_none(), "it is answered");
}

#[gpui_kit::test]
fn an_answer_can_go_as_it_is_pressed(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window
        .cx
        .update(|_, cx| crate::look::set("do.answers", "once", cx));
    let two: Vec<Value> = three_questions().as_array().unwrap()[..2].to_vec();
    window.asks(two.into());
    window.click("option-1");
    assert!(window.answers().is_empty(), "another has no answer yet");
    // One that takes several waits for Send.
    window.click("1/option-0");
    assert!(window.answers().is_empty());
    window.click("option-0");
    let expected = [json!(["Brief"]), json!(["Intro"])];
    assert_eq!(values(&window.answers()[0]), expected);
}

#[gpui_kit::test]
fn an_answer_begun_is_there_when_its_chat_is_shown_again(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    let two: Vec<Value> = three_questions().as_array().unwrap()[..2].to_vec();
    window.asks(two.into());
    window.click("option-1");
    window.click("1/option-0");
    window.click("1/text");
    window.cx.simulate_input("Closing thoughts");
    settle(window.cx);
    window.leaves_and_returns();
    // A copy of the reply that came by sync leaves it too.
    window.change(|_| ());
    window.click("send");
    let expected = [json!(["Detailed"]), json!(["Intro", "Closing thoughts"])];
    assert_eq!(values(&window.answers()[0]), expected);
}

#[gpui_kit::test]
fn what_is_left_to_the_agent_says_so_and_what_ends_unanswered_too(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    window.is_read("Decide yourself");
    window.click("option-0");
    window.is_read("Decide the rest yourself");
    window.click("leave");
    let expected = [json!(["Brief"]), json!(["Up to you"]), json!(["Up to you"])];
    assert_eq!(values(&window.answers()[0]), expected);
    assert!(!window.has("send"));
    window.is_read("Up to you");

    let another = "00000000-0000-4000-8000-0000000000a2";
    window.says(json!({ "kind": "question", "question": {
        "id": another, "revision": 1, "status": "pending", "questions": three_questions(),
    } }));
    click(&format!("question/{another}/option-0"), window.cx);
    window.ends("cancelled");
    window.is_read("No answer");
    window.is_read("Which sections?");
    assert!(place(&format!("question/{another}/send"), window.cx).is_none());
    assert_eq!(window.answers().len(), 1);
}

#[gpui_kit::test]
fn a_question_shows_as_it_is_written_and_is_answered_in_place(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    let draft = |revision: u64, question: &str, options: Value| {
        json!({ "kind": "questiondraft", "questionDraft": { "id": "toolu_ask",
            "revision": revision, "questions": [{ "header": "Theme", "question": question,
                "multiSelect": false, "options": options }] } })
    };
    let options = json!([{ "label": "Dark", "description": "Easy on the eyes" }, option("Light")]);
    window.says(
        json!({ "kind": "questiondraft", "questionDraft": { "id": "toolu_ask",
        "revision": 1, "questions": [] } }),
    );
    window.is_read("Writing…");
    window.says(draft(2, "Which theme do", json!([])));
    window.is_read("Which theme do");
    window.says(draft(3, "Which theme do you prefer?", options.clone()));
    // Nothing in it answers yet, by the pointer or the keyboard.
    let card = "question/toolu_ask";
    click(&format!("{card}/option-0"), window.cx);
    click(&format!("{card}/leave"), window.cx);
    assert!(window.answers().is_empty());
    let before = place(card, window.cx).unwrap();
    // The recorded question takes its place, where it stands.
    window.says(
        json!({ "kind": "question", "draft": "toolu_ask", "question": {
        "id": ASKED, "revision": 1, "status": "pending", "questions": [{
            "id": "theme", "header": "Theme", "question": "Which theme do you prefer?",
            "multiSelect": false, "options": options,
        }],
    } }),
    );
    assert!(!window.reads("Writing…"));
    assert!(place(card, window.cx).is_none());
    assert_eq!(place(&format!("question/{ASKED}"), window.cx), Some(before));
    window.click("option-0");
    window.click("send");
    assert_eq!(
        window.answers()[0]["answer"]["answers"][0]["values"],
        json!(["Dark"])
    );
    // A late draft of the recorded call never brings it back.
    window.says(draft(9, "A stale draft", json!([])));
    assert!(!window.reads("A stale draft"));
}

#[gpui_kit::test]
fn an_answer_goes_to_the_computer_that_asked(cx: &mut TestAppContext) {
    let mut window = open(
        json!({ "settings": { "provider": "codex", "connectionId": "far" } }),
        cx,
    );
    window.staged.answers("ask_computer", |_| Ok(Value::Null));
    window.asks(
        json!([{ "id": "color", "header": "Color", "question": "Which color?",
        "multiSelect": false, "options": [option("Blue")] }]),
    );
    window.click("option-0");
    window.click("send");
    assert!(window.answers().is_empty());
    assert_eq!(
        window.staged.asked("ask_computer"),
        [json!({ "computer": "vps", "method": "answer", "args": {
            "runId": RUN, "connectionId": "far", "answer": { "requestId": ASKED, "skipped": false,
                "answers": [{ "id": "color", "values": ["Blue"] }] },
        } })]
    );
}

const FORM: &str = "00000000-0000-4000-8000-0000000000b1";

impl Window_<'_> {
    /// An MCP server asks for `mode`, whose form the app keeps.
    fn is_asked(&mut self, mode: &str) {
        let receipt = json!({ "id": FORM, "runId": RUN, "revision": 1, "status": "pending",
            "mode": mode, "serverName": "Booking server" });
        let mut request = receipt.clone();
        request["message"] = "Confirm your booking details.".into();
        request["url"] = match mode {
            "url" => "https://example.com/booking?nonce=private".into(),
            _ => Value::Null,
        };
        let field = |key: &str, kind: &str, more: Value| {
            let mut field = json!({ "key": key, "title": key, "description": "", "kind": kind,
                "required": true, "options": [] });
            field
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().cloned().unwrap());
            field
        };
        let choice = |value: &str, label: &str| json!({ "value": value, "label": label });
        request["fields"] = match mode {
            "url" => json!([]),
            _ => json!([
                field("Name", "string", json!({ "minLength": 2 })),
                field(
                    "Guests",
                    "integer",
                    json!({ "minimum": 1, "maximum": 6, "default": 2 })
                ),
                field("Seat", "boolean", json!({})),
                field(
                    "Meal",
                    "string",
                    json!({
                        "options": [choice("veg", "Vegetarian"), choice("standard", "Standard")],
                    })
                ),
                field(
                    "Extras",
                    "array",
                    json!({ "required": false,
                    "options": [choice("tea", "Tea"), choice("water", "Water")] })
                ),
            ]),
        };
        self.staged.answers("manage_elicitation", move |asked| {
            let reads = asked["input"].get("action").is_none();
            Ok(if reads { request.clone() } else { Value::Null })
        });
        self.says(json!({ "kind": "elicitation", "elicitation": receipt }));
    }

    fn press(&mut self, part: &str) {
        click(&format!("elicitation/{FORM}/{part}"), self.cx);
    }

    /// What was sent of the form, without its readings.
    fn sent(&self) -> Vec<Value> {
        let asked = self.staged.asked("manage_elicitation").into_iter();
        let inputs = asked.map(|asked| asked["input"].clone());
        inputs
            .filter(|input| input.get("action").is_some())
            .collect()
    }
}

#[gpui_kit::test]
fn an_mcp_form_sends_what_was_entered_as_it_is_typed(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.is_asked("form");
    window.is_read("Confirm your booking details.");
    assert!(window.sent().is_empty(), "nothing goes by itself");
    window.press("send");
    window.is_read("Enter Name.");
    window.press("Name");
    window.cx.simulate_input("A");
    settle(window.cx);
    window.press("Seat/false");
    window.press("Meal/veg");
    window.press("Extras/tea");
    window.press("send");
    window.is_read("Check Name and its input limits.");
    window.press("Name");
    window.cx.simulate_input("da");
    // Its number steps by the arrows and takes nothing else.
    window.press("Guests");
    choose_all(window.cx);
    window.cx.simulate_input("6many");
    keys("up down", window.cx);
    // Left and shown again, everything is as it was, and what is let go stays so.
    window.leaves_and_returns();
    window.press("Extras/tea");
    window.leaves_and_returns();
    window.press("Extras/water");
    window.press("send");
    assert_eq!(
        window.sent(),
        [json!({ "requestId": FORM, "action": "accept", "content": {
            "Name": "Ada", "Guests": 5, "Seat": false, "Meal": "veg", "Extras": ["water"],
        } })]
    );
    window.is_read("Booking server, request answered");
    window.says(
        json!({ "kind": "elicitation", "elicitation": { "id": FORM, "runId": RUN,
        "revision": 2, "status": "accepted", "mode": "form", "serverName": "Booking server" } }),
    );
    window.is_read("Booking server, request accepted");
}

/// The row that ends its card begins with Send and has Cancel at its end, however narrow the card is.
#[gpui_kit::test]
fn cancel_stands_at_the_end_of_an_mcp_request(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.is_asked("form");
    let mut lines = Vec::new();
    for wide in (120_u16..=600).step_by(20) {
        window.wide.set(wide.into());
        let [option, send, cancel] = ["Seat/true", "send", "cancel"].map(|part| {
            let part = format!("elicitation/{FORM}/{part}");
            place(&part, window.cx).expect("it shows")
        });
        assert_eq!(send.left(), option.left(), "{wide} wide");
        assert_eq!(cancel.right(), option.right(), "{wide} wide");
        lines.push(send.bottom() > cancel.top());
    }
    lines.dedup();
    assert_eq!(lines, [false, true], "two lines or more, then one");
}

#[gpui_kit::test]
fn an_mcp_request_that_fails_keeps_what_was_entered(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window
        .staged
        .answers("manage_elicitation", |_| Err("Computer offline.".into()));
    window.says(
        json!({ "kind": "elicitation", "elicitation": { "id": FORM, "runId": RUN,
        "revision": 1, "status": "pending", "mode": "form", "serverName": "Booking server" } }),
    );
    window.is_read(
        "Could not load this MCP request. It may have ended, or its computer may be offline.",
    );
    // Drawn again, it does not ask again by itself.
    window.leaves_and_returns();
    assert_eq!(window.staged.asked("manage_elicitation").len(), 1);
    window.is_asked("form");
    window.press("retry");
    window.is_read("Confirm your booking details.");
    window
        .staged
        .answers("manage_elicitation", |_| Err("Try again.".into()));
    window.press("decline");
    window.is_read("Try again.");
    assert!(window.sent()[0].get("content").is_none());
    // Its server lets go of it.
    window.says(
        json!({ "kind": "elicitation", "elicitation": { "id": FORM, "runId": RUN,
        "revision": 2, "status": "cancelled", "mode": "form", "serverName": "Booking server" } }),
    );
    window.is_read("Booking server, request cancelled");
    window.ends("cancelled");
    window.is_read("Booking server, request cancelled");
}

#[gpui_kit::test]
fn an_mcp_page_opens_only_as_asked_and_is_answered_apart(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    let opened: Rc<RefCell<Vec<String>>> = Rc::default();
    let opens = Rc::new(Cell::new(false));
    let (tells, can) = (opened.clone(), opens.clone());
    window.cx.update(|_, cx| {
        cx.set_global(links::Opener(Rc::new(move |address| {
            tells.borrow_mut().push(address.to_owned());
            can.get().then_some(()).ok_or("No browser.".to_owned())
        })));
    });
    window.is_asked("url");
    let goes_on =
        |window: &mut Window_| place(&format!("elicitation/{FORM}/continue"), window.cx).is_some();
    assert!(!goes_on(&mut window), "not before its page was opened");
    assert!(opened.borrow().is_empty());
    // One that did not open was not seen.
    window.press("open");
    window.is_read("Could not open the page. Try again.");
    assert!(!goes_on(&mut window));
    opens.set(true);
    window.press("open");
    assert!(!window.reads("Could not open the page. Try again."));
    let page = "https://example.com/booking?nonce=private";
    assert_eq!(*opened.borrow(), [page, page]);
    assert!(window.sent().is_empty());
    window.leaves_and_returns();
    window.press("continue");
    assert_eq!(
        window.sent(),
        [json!({ "requestId": FORM, "action": "accept" })]
    );
}

impl Window_<'_> {
    fn asks_about_a_plan(&mut self, id: &str, action: &str) {
        let mut approval = json!({ "action": action });
        if action == "exit" {
            approval["text"] = "Add a greeting.".into();
        }
        self.says(json!({ "kind": "question", "question": {
            "id": id, "revision": 1, "status": "pending", "planApproval": approval,
            "questions": [{ "id": "approval", "header": "Plan mode", "question": "Approve?",
                "multiSelect": false, "options": [option("Approve"), option("Decline")] }],
        } }));
    }
}

#[gpui_kit::test]
fn plan_mode_changes_only_as_the_user_decides(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks_about_a_plan("enter", "enter");
    window.is_read("Claude wants to enter plan mode.");
    assert!(window.answers().is_empty());
    click("plan/enter/approve", window.cx);
    window.is_read("Plan mode");
    window.asks_about_a_plan("exit", "exit");
    window
        .staged
        .answers("answer_question", |_| Err("Computer offline.".into()));
    click("plan/exit/approve", window.cx);
    window.is_read("Computer offline.");
    window
        .staged
        .answers("answer_question", |_| Ok(Value::Null));
    click("plan/exit/approve", window.cx);
    window.is_read("Plan approved: add a greeting");
    // Its text is there again as one asks for it.
    assert!(!window.reads("Add a greeting."));
    click("plan/exit/decided", window.cx);
    window.is_read("Add a greeting.");
    let decided: Vec<Value> = window
        .answers()
        .iter()
        .map(|sent| sent["answer"]["answers"][0]["values"].clone())
        .collect();
    assert_eq!(
        decided,
        [json!(["Approve"]), json!(["Approve"]), json!(["Approve"])]
    );
    // One nobody decided closes with its reply.
    window.asks_about_a_plan("late", "exit");
    window.ends("cancelled");
    window.is_read("Plan without an answer: add a greeting");
    assert!(place("plan/late/approve", window.cx).is_none());
}

#[gpui_kit::test]
fn a_plan_goes_back_with_what_is_written_in_the_message_box(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks_about_a_plan("exit", "exit");
    assert_eq!(
        window.waiting(|waiting, _, _| waiting.is_plan()),
        Some(true)
    );
    // An empty box sends nothing by itself.
    assert_eq!(
        window.waiting(|waiting, _, cx| waiting.enter(cx)),
        Some(false)
    );
    click("plan/exit/change", window.cx);
    assert_eq!(
        window.waiting(|waiting, _, cx| waiting.is_changing(cx)),
        Some(true)
    );
    window.waiting(|waiting, _, cx| waiting.stop_changing(cx));
    assert_eq!(
        window.waiting(|waiting, _, cx| waiting.is_changing(cx)),
        Some(false)
    );
    assert!(window.answers().is_empty());
    window.waiting(|waiting, _, cx| waiting.says(" Greet twice. ", cx));
    window.is_read("Plan sent back: add a greeting");
    let sent = &window.answers()[0]["answer"]["answers"][0];
    assert_eq!(sent["values"], json!(["Decline", "Greet twice."]));
}

#[gpui_kit::test]
fn a_finished_codex_plan_offers_to_implement_it(cx: &mut TestAppContext) {
    let settings = json!({ "provider": "codex", "planMode": true, "connectionId": "own" });
    let mut window = open(json!({ "settings": settings }), cx);
    let proposes = |revision: u64, text: &str, complete: bool| {
        json!({ "kind": "proposedplan", "proposedPlan": { "id": "p", "revision": revision,
            "text": text, "complete": complete, "truncated": false } })
    };
    let offer = "implement/reply";
    window.says(proposes(1, "Draft", false));
    window.is_read("Writing…");
    assert!(place(offer, window.cx).is_none());
    window.says(proposes(2, "Add a greeting.", true));
    window.says(proposes(3, "Late draft", false));
    assert!(!window.reads("Late draft"));
    assert!(
        place(offer, window.cx).is_none(),
        "not while its reply runs"
    );
    window.ends("complete");
    // The lists tell whether a reply runs.
    window.cx.update(|_, cx| {
        let workspace = cx.model().workspace.clone();
        workspace.update(cx, |workspace, cx| workspace.refresh("chat", cx));
    });
    settle(window.cx);
    assert!(place(offer, window.cx).is_some());
    // A plan in Build mode, one of Claude's and one cut off offer nothing.
    for (at, change) in [
        |chat: &mut Chat| {
            let settings = chat
                .message_mut("reply")
                .unwrap()
                .settings
                .as_mut()
                .unwrap();
            settings.plan_mode = None;
        },
        |chat: &mut Chat| {
            let settings = chat
                .message_mut("reply")
                .unwrap()
                .settings
                .as_mut()
                .unwrap();
            settings.plan_mode = Some(true);
            settings.provider = crate::model::Provider::Claude;
        },
        |chat: &mut Chat| {
            let message = chat.message_mut("reply").unwrap();
            message.settings.as_mut().unwrap().provider = crate::model::Provider::Codex;
            message.status = Status::Cancelled;
        },
    ]
    .into_iter()
    .enumerate()
    {
        window.change(change);
        assert!(place(offer, window.cx).is_none(), "case {at}");
    }
}
