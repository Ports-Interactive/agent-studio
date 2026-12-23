//! What a user does with the questions, forms and plans of a reply, in a window that is never shown
//! (tests/questions.spec.ts, elicitations.spec.ts and plan-mode.spec.ts).
use super::*;
use crate::{
    model::{Chat, Event, Model, Status, staged::Staged},
    testing::{choose_all, click, focused, keys, place, reads, settle, stage},
    text::links,
};
use gpui_kit::{Entity, ParentElement, Styled, TestAppContext, VisualTestContext};
use serde_json::value::RawValue;
use std::cell::{Cell, RefCell};

const RUN: &str = "00000000-0000-4000-8000-000000000001";
const ASKED: &str = "00000000-0000-4000-8000-0000000000a1";

/// A window on what the reply of a chat asks, which stands alone in it.
struct Window_<'a> {
    staged: Staged,
    /// Whether the window shows the chat, rather than another or a page.
    shows: Rc<Cell<bool>>,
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
    let shows = Rc::new(Cell::new(true));
    let shown = shows.clone();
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
        let pieces = pieces(&of, cx);
        let drawn: Vec<_> = pieces
            .iter()
            .map(|piece| (piece.draw)(window, cx))
            .collect();
        div().w(px(600.)).children(drawn).into_any_element()
    });
    Window_ { staged, shows, cx }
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

#[gpui_kit::test]
fn questions_are_answered_one_after_another(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    window.is_read("Question 1 of 3");
    window.is_read("Choose one.");
    assert!(!window.has("back"));
    window.click("option-1");
    window.click("option-0");
    window.is_read("Question 1: Format, answered");
    // The next one has the keyboard, whose question is read.
    window.click("send");
    window.is_read("Question 2 of 3");
    window.is_read("Choose any that apply.");
    assert!(window.answers().is_empty(), "going on sends nothing");
    window.click("option-0");
    window.click("option-1");
    window.click("text");
    window.cx.simulate_input("Closing thoughts");
    settle(window.cx);
    window.click("send");
    window.is_read("Question 3 of 3");
    window.is_read("Answer all questions to send.");
    window.click("send");
    assert!(
        window.answers().is_empty(),
        "nothing goes without every answer"
    );
    window.click("text");
    window
        .cx
        .simulate_input("Keep literal <script> and $(text)");
    // Enter writes a line there, and neither goes on nor sends.
    keys("enter", window.cx);
    window.cx.simulate_input("Second line");
    settle(window.cx);
    window.is_read("Question 3 of 3");
    // Back through what was answered, which is as it was left.
    window.click("back");
    window.click("back");
    window.is_read("Question 1 of 3");
    window.click("text");
    window.cx.simulate_input("Custom format");
    settle(window.cx);
    window.is_read("Question 1: Format, answered");
    window.click("option-1");
    window.click("step-3");

    window
        .staged
        .answers("answer_question", |_| Err("Computer offline.".into()));
    window.click("send");
    window.is_read("Computer offline.");
    window
        .staged
        .answers("answer_question", |_| Ok(Value::Null));
    window.click("send");
    assert!(place(&format!("question/{ASKED}"), window.cx).is_none());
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
    // It stays away, whichever way the reply goes on.
    window.leaves_and_returns();
    assert!(!window.has("send"));
    window.ends("complete");
    assert!(!window.reads("Questions no longer awaiting answers"));
}

#[gpui_kit::test]
fn the_keyboard_answers_a_question(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    let on = |part: &str| Some(format!("question/{ASKED}/{part}"));
    // Tab goes past the steps to the choice, which the arrows change.
    keys("tab tab tab tab", window.cx);
    assert_eq!(focused(window.cx), on("option-0"));
    keys("space down", window.cx);
    assert_eq!(focused(window.cx), on("option-1"));
    // Enter goes on, as it does in a page's form, to the next question's own words.
    keys("enter", window.cx);
    window.is_read("Question 2 of 3");
    assert_eq!(focused(window.cx), on("legend"));
    keys("tab space tab space", window.cx);
    // A number chooses its option, or lets go of it, wherever nothing is typed.
    keys("1", window.cx);
    window.click("send");
    keys("tab", window.cx);
    window.cx.simulate_input("1 more");
    settle(window.cx);
    window.click("send");
    let answer = window.answers().remove(0)["answer"]["answers"].clone();
    assert_eq!(
        answer,
        json!([
            { "id": "format", "values": ["Detailed"] },
            { "id": "sections", "values": ["Examples"] },
            { "id": "__proto__", "values": ["1 more"] },
        ])
    );
}

#[gpui_kit::test]
fn an_answer_begun_is_there_when_its_chat_is_shown_again(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    let two: Vec<Value> = three_questions().as_array().unwrap()[..2].to_vec();
    window.asks(two.into());
    window.click("option-1");
    window.click("send");
    window.click("option-0");
    window.click("text");
    window.cx.simulate_input("Closing thoughts");
    settle(window.cx);
    window.leaves_and_returns();
    window.is_read("Question 2 of 2");
    // A copy of the reply that came by sync leaves it too.
    window.change(|_| ());
    window.click("send");
    let answer = window.answers().remove(0)["answer"]["answers"].clone();
    assert_eq!(
        answer,
        json!([
            { "id": "format", "values": ["Detailed"] },
            { "id": "sections", "values": ["Intro", "Closing thoughts"] },
        ])
    );
}

#[gpui_kit::test]
fn questions_are_skipped_whole_and_close_with_their_reply(cx: &mut TestAppContext) {
    let mut window = open(json!({}), cx);
    window.asks(three_questions());
    window.click("option-0");
    window.click("skip");
    assert_eq!(
        window.answers()[0]["answer"],
        json!({ "requestId": ASKED, "skipped": true, "answers": [] })
    );
    assert!(!window.has("send"));

    let another = "00000000-0000-4000-8000-0000000000a2";
    window.says(json!({ "kind": "question", "question": {
        "id": another, "revision": 1, "status": "pending", "questions": three_questions(),
    } }));
    click(&format!("question/{another}/option-0"), window.cx);
    window.ends("cancelled");
    window.is_read("Questions no longer awaiting answers");
    window.is_read("Which sections?");
    assert!(place(&format!("question/{another}/send"), window.cx).is_none());
    assert_eq!(window.answers().len(), 1);
    // They fold away, and stay so while the chat is left.
    click(&format!("question/{another}/asked"), window.cx);
    assert!(!window.reads("Which sections?"));
    window.leaves_and_returns();
    assert!(!window.reads("Which sections?"));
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
    window.is_read("Dark, Easy on the eyes");
    // Nothing in it answers yet, by the pointer or the keyboard.
    let card = "question/toolu_ask";
    click(&format!("{card}/option-0"), window.cx);
    click(&format!("{card}/skip"), window.cx);
    keys("tab", window.cx);
    assert_eq!(focused(window.cx), None);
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
    window.press("Seat");
    window.press("Seat/options/false");
    window.press("Meal");
    window.press("Meal/options/veg");
    window.press("Extras/Tea");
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
    window.press("Extras/clear");
    window.leaves_and_returns();
    window.press("Extras/Water");
    window.press("send");
    assert_eq!(
        window.sent(),
        [json!({ "requestId": FORM, "action": "accept", "content": {
            "Name": "Ada", "Guests": 5, "Seat": false, "Meal": "veg", "Extras": ["water"],
        } })]
    );
    window.is_read("Booking server · MCP request response sent");
    window.says(
        json!({ "kind": "elicitation", "elicitation": { "id": FORM, "runId": RUN,
        "revision": 2, "status": "accepted", "mode": "form", "serverName": "Booking server" } }),
    );
    window.is_read("Booking server · MCP request accepted");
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
    window.is_read("Booking server · MCP request cancelled");
    window.ends("cancelled");
    window.is_read("Booking server · MCP request cancelled");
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
    window.press("continue");
    assert!(window.sent().is_empty(), "not before its page was opened");
    assert!(opened.borrow().is_empty());
    // One that did not open was not seen.
    window.press("open");
    window.is_read("Could not open the page. Try again.");
    window.press("continue");
    assert!(window.sent().is_empty());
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
    window.is_read("Plan mode entry approved.");
    window.asks_about_a_plan("exit", "exit");
    window.is_read("Approve this plan and let Claude implement it?");
    window
        .staged
        .answers("answer_question", |_| Err("Computer offline.".into()));
    click("plan/exit/approve", window.cx);
    window.is_read("Computer offline.");
    window
        .staged
        .answers("answer_question", |_| Ok(Value::Null));
    click("plan/exit/decline", window.cx);
    window.is_read("Plan-mode change declined.");
    let decided: Vec<Value> = window
        .answers()
        .iter()
        .map(|sent| sent["answer"]["answers"][0]["values"][0].clone())
        .collect();
    assert_eq!(decided, ["Approve", "Approve", "Decline"]);
    // One nobody decided closes with its reply.
    window.asks_about_a_plan("late", "exit");
    window.ends("cancelled");
    window.is_read("Plan approval is no longer available.");
    assert!(place("plan/late/approve", window.cx).is_none());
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
    window.is_read("Drafting plan…");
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
    window.is_read("Implement this plan?");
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
