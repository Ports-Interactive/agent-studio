//! What a reply asks its user, in each state: questions that wait, are written and wait no more, the
//! plans that wait for a decision, and what MCP servers ask for.
use super::{NOW, at};
use agent_studio_native::{
    chat::{Of, collapsed},
    model::{HasModel, Model},
    questions,
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use serde_json::{Value, json};

const RUN: &str = "00000000-0000-4000-8000-000000000001";
/// The requests that can be answered, by ids as the page's own rules ask for.
const ONE: &str = "00000000-0000-4000-8000-0000000000a1";
const MANY: &str = "00000000-0000-4000-8000-0000000000a2";

/// Where each reply of a scene stands, and how wide the room it has is.
type Places = &'static [(&'static str, f32, f32, f32)];

/// A chat of its own for each reply, whose answers reach nobody.
fn stage(replies: &[(&'static str, Value)], answers: Value, cx: &mut App) {
    let chats: Vec<Value> = replies
        .iter()
        .map(|(name, reply)| {
            let mut message = json!({
                "id": name, "role": "assistant", "status": "running", "runId": RUN, "blocks": [],
                "createdAt": "2026-12-22T14:59:00.000Z",
            });
            let more = reply.as_object().cloned().unwrap_or_default();
            message.as_object_mut().unwrap().extend(more);
            json!({
                "id": name, "title": name, "messages": [message],
                "settings": { "provider": "codex", "connectionId": "account" },
            })
        })
        .collect();
    let workspace = json!({
        "installation": { "id": "here", "computerId": "pc", "name": "Desktop",
            "platform": "windows" },
        "fleet": {
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [{ "id": "here", "computerId": "pc", "name": "Windows",
                "platform": "windows" }],
            "accounts": [{ "id": "a", "name": "Codex", "provider": "codex",
                "purpose": "personal" }],
            "connections": [{ "id": "account", "environmentId": "here", "accountId": "a",
                "profile": "existing" }],
        },
        "accounts": { "statuses": { "account": { "installed": true, "auth": "ready" } } },
        "conversations": chats,
    });
    let staged = Model::stage(workspace, NOW, cx);
    let offline = || Err("Computer offline. Try again.".to_owned());
    staged.answers("answer_question", move |_| offline());
    staged.answers(
        "manage_elicitation",
        move |asked| match asked["input"]["action"].is_string() {
            true => offline(),
            false => Ok(answers[asked["input"]["requestId"].as_str().unwrap_or("")].clone()),
        },
    );
}

/// The pieces of each reply, one under another where the page has its component.
fn draw(places: Places, window: &mut Window, cx: &mut App) -> AnyElement {
    let columns: Vec<AnyElement> = places
        .iter()
        .map(|(chat, left, top, width)| {
            let workspace = cx.model().workspace.clone();
            let held = workspace.update(cx, |workspace, cx| workspace.hold(chat, cx));
            let of = Of {
                chat: held.expect("the scene has it"),
                chat_id: SharedString::from(*chat),
                message: SharedString::from(*chat),
                last: true,
                read_only: false,
            };
            let pieces = collapsed(questions::pieces(&of, cx));
            let pieces: Vec<_> = pieces.iter().map(|p| (p.draw)(window, cx)).collect();
            at(*left, *top)
                .w(px(*width))
                .children(pieces)
                .into_any_element()
        })
        .collect();
    div().children(columns).into_any_element()
}

fn request(id: &str, questions: Value) -> Value {
    json!({ "questions": [
        { "id": id, "revision": 1, "status": "pending", "questions": questions },
    ] })
}

pub fn open(cx: &mut App) {
    let option =
        |label: &str, description: &str| json!({ "label": label, "description": description });
    let one = json!([{
        "id": "format", "header": "Format", "question": "How should the report read?",
        "multiSelect": false,
        "options": [
            option("Brief", "A short summary of what changed, for a release note."),
            option("Detailed", "Every step with its reasons, the files it touched and what was \
                checked, so that somebody who was not there can follow it."),
            option("As the last one", ""),
        ],
    }]);
    let many = json!([
        { "id": "format", "header": "Format", "question": "Choose a format", "multiSelect": false,
            "options": [option("Brief", "A short summary")] },
        { "id": "sections", "header": "Sections", "question": "Which sections?",
            "multiSelect": true,
            "options": [option("Intro", "Opening context"),
                option("Examples", "Concrete examples")] },
        { "id": "notes", "header": "Notes", "question": "Any extra notes?", "multiSelect": false,
            "options": [] },
    ]);
    let mut closed = request("closed", many.clone());
    closed["status"] = "complete".into();
    let replies = [
        ("one", request(ONE, one)),
        ("many", request(MANY, many)),
        ("writing", json!({})),
        ("empty", json!({})),
        ("closed", closed),
    ];
    stage(&replies, Value::Null, cx);
    let drafts = [
        (
            "writing",
            json!([{ "header": "Theme", "question": "Which theme do you prefer?",
            "multiSelect": false, "options": [option("Dark", "Easy on the eyes")] }]),
        ),
        ("empty", json!([])),
    ];
    for (chat, questions) in drafts {
        let workspace = cx.model().workspace.clone();
        let held = workspace.update(cx, |workspace, cx| workspace.hold(chat, cx));
        let draft = json!({ "id": chat, "revision": 1, "questions": questions });
        let draft = serde_json::from_value(draft).expect("a draft");
        held.expect("the scene has it").update(cx, |chat, _| {
            chat.question_drafts.insert(RUN.into(), vec![draft]);
        });
    }
}

pub fn draw_questions(window: &mut Window, cx: &mut App) -> AnyElement {
    let places: Places = &[
        ("one", 24., 0., 560.),
        ("many", 612., 0., 560.),
        ("writing", 24., 500., 560.),
        ("empty", 612., 560., 560.),
        ("closed", 24., 830., 560.),
    ];
    draw(places, window, cx)
}

const PLAN: &str = "Add a greeting to the start page, and check it in both themes.";

pub fn open_plans(cx: &mut App) {
    let asked = |id: &str, action: &str, more: Value| {
        let mut request = json!({
            "id": id, "revision": 1, "status": "pending", "planApproval": { "action": action },
            "questions": [{ "id": "approval", "header": "Plan mode", "question": "Approve?",
                "multiSelect": false, "options": [] }],
        });
        if action == "exit" {
            request["planApproval"]["text"] = PLAN.into();
        }
        let more = more.as_object().cloned().unwrap_or_default();
        request.as_object_mut().unwrap().extend(more);
        json!({ "questions": [request] })
    };
    let decided = |id: &str, value: &str| {
        json!({ "status": "answered", "response": { "requestId": id, "skipped": false,
            "answers": [{ "id": "approval", "values": [value] }] } })
    };
    let over = |mut reply: Value| {
        reply["status"] = "complete".into();
        reply
    };
    let proposes = |complete: bool, truncated: bool| {
        json!({ "proposedPlans": [{ "id": "p", "revision": 1, "text": PLAN,
            "complete": complete, "truncated": truncated }] })
    };
    let mut finished = over(proposes(true, false));
    finished["settings"] = json!({ "provider": "codex", "planMode": true,
        "connectionId": "account" });
    let replies = [
        ("enter", asked("enter", "enter", json!({}))),
        ("exit", asked("exit", "exit", json!({}))),
        (
            "approved",
            asked("approved", "exit", decided("approved", "Approve")),
        ),
        (
            "declined",
            over(asked("declined", "enter", decided("declined", "Decline"))),
        ),
        ("gone", over(asked("gone", "enter", json!({})))),
        ("drafting", proposes(false, false)),
        ("finished", finished),
        ("stopped", over(proposes(false, true))),
    ];
    stage(&replies, Value::Null, cx);
}

pub fn draw_plans(window: &mut Window, cx: &mut App) -> AnyElement {
    let places: Places = &[
        ("enter", 24., 0., 560.),
        ("exit", 24., 150., 560.),
        ("approved", 24., 400., 560.),
        ("declined", 24., 580., 560.),
        ("gone", 612., 580., 560.),
        ("drafting", 612., 0., 560.),
        ("finished", 612., 150., 560.),
        ("stopped", 612., 400., 560.),
    ];
    draw(places, window, cx)
}

pub fn open_requests(cx: &mut App) {
    let of = |id: u8| format!("00000000-0000-4000-8000-0000000000b{id}");
    let receipt = |id: u8, mode: &str| {
        json!({ "id": of(id), "runId": RUN, "revision": 1, "status": "pending", "mode": mode,
            "serverName": "Booking server" })
    };
    let field = |key: &str, kind: &str, more: Value| {
        let mut field = json!({ "key": key, "title": key, "description": "", "kind": kind,
            "required": true, "options": [] });
        let more = more.as_object().cloned().unwrap_or_default();
        field.as_object_mut().unwrap().extend(more);
        field
    };
    let choice = |value: &str, label: &str| json!({ "value": value, "label": label });
    let fields = json!([
        field("Name", "string", json!({ "minLength": 2 })),
        field(
            "Guests",
            "integer",
            json!({ "minimum": 1, "maximum": 6, "default": 2 })
        ),
        field("Window seat", "boolean", json!({})),
        field(
            "Meal",
            "string",
            json!({
                "description": "Served an hour after the start.", "default": "veg",
                "options": [choice("veg", "Vegetarian"), choice("standard", "Standard")],
            })
        ),
        field(
            "Extras",
            "array",
            json!({
                "required": false, "default": ["tea"],
                "options": [choice("tea", "Tea"), choice("water", "Water")],
            })
        ),
        field(
            "Code",
            "string",
            json!({ "required": false, "pattern": "^[A-Z]{3}$" })
        ),
    ]);
    let request = |id: u8, mode: &str, fields: Value, url: Value| {
        let mut request = receipt(id, mode);
        request["message"] = "Confirm your booking details.".into();
        request["fields"] = fields;
        request["url"] = url;
        request
    };
    let page = "https://example.com/booking?nonce=8f14e45fceea167a5a36dedd4bea2543";
    let answers = json!({
        of(1): request(1, "form", fields, Value::Null),
        of(2): request(2, "url", json!([]), page.into()),
    });
    let mut accepted = receipt(4, "form");
    accepted["status"] = "accepted".into();
    let asks = |receipt: Value| json!({ "elicitations": [receipt] });
    let mut closed = asks(receipt(5, "form"));
    closed["status"] = "complete".into();
    let replies = [
        ("form", asks(receipt(1, "form"))),
        ("url", asks(receipt(2, "url"))),
        ("lost", asks(receipt(3, "form"))),
        ("accepted", asks(accepted)),
        ("closed", closed),
    ];
    stage(&replies, answers, cx);
}

pub fn draw_requests(window: &mut Window, cx: &mut App) -> AnyElement {
    let places: Places = &[
        ("form", 24., 0., 560.),
        ("url", 612., 0., 560.),
        ("lost", 612., 300., 560.),
        ("accepted", 612., 480., 560.),
        ("closed", 612., 520., 560.),
    ];
    draw(places, window, cx)
}
