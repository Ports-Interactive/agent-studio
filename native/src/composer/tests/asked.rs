//! What a reply waits for, answered from the message box.
use super::*;
use crate::look;

/// A chat whose reply asks two questions, or whether its plan is fine.
fn asking(settings: Value, more: Value) -> Value {
    let option = |label: &str| json!({ "label": label, "description": "" });
    let mut request = json!({ "id": "asked", "revision": 1, "status": "pending", "questions": [
        { "id": "map", "header": "Map", "question": "Which map?", "multiSelect": false,
            "options": [option("Coast"), option("Depths")] },
        { "id": "scale", "header": "Scale", "question": "How large?", "multiSelect": false,
            "options": [option("Small"), option("Large")] },
    ] });
    let more = more.as_object().cloned().unwrap_or_default();
    request.as_object_mut().unwrap().extend(more);
    chat(
        ONE,
        "Asks",
        settings,
        json!({ "status": "running", "questions": [request] }),
    )
}

fn at(id: &str) -> Place {
    Place::Chat(id.to_owned().into())
}

fn open_asked(chat: Value, cx: &mut TestAppContext) -> Stand<'_> {
    let answers = |app: &Staged| app.answers("answer_question", |_| Ok(Value::Null));
    let mut stand = open_with(workspace(vec![chat]), at(ONE), answers, cx);
    stand.click("message");
    stand
}

impl Stand<'_> {
    /// What went as an answer: the values of each question.
    fn answered(&self) -> Vec<Value> {
        let asked = self.app.asked("answer_question").into_iter();
        let values = |asked: Value| {
            let answers = asked["answer"]["answers"].as_array().unwrap().iter();
            answers.map(|answer| answer["values"].clone()).collect()
        };
        asked.map(values).collect()
    }

    fn says(&mut self) -> &'static str {
        self.composer
            .read_with(self.cx, |composer, cx| composer.placeholder(cx))
    }
}

#[gpui_kit::test]
fn digits_choose_and_enter_sends_what_was_chosen(cx: &mut TestAppContext) {
    let mut stand = open_asked(asking(claude(), json!({})), cx);
    assert_eq!(stand.says(), "Answer, or write something else");
    // Nothing is chosen yet: it goes on to the first question without an answer.
    stand.press("enter");
    assert!(stand.answered().is_empty());
    stand.press("2");
    assert_eq!(stand.text(), "");
    // There is no third of the next.
    stand.press("3");
    assert_eq!(stand.text(), "3", "it is written like any other");
    stand.press("backspace");
    stand.press("1");
    assert!(stand.answered().is_empty(), "nothing goes before Enter");
    stand.press("enter");
    assert_eq!(stand.answered(), [json!([["Depths"], ["Small"]])]);
    assert!(stand.sent().is_empty() && stand.queued().is_empty());
}

#[gpui_kit::test]
fn digits_are_written_where_its_user_has_it_so(cx: &mut TestAppContext) {
    let mut stand = open_asked(asking(claude(), json!({})), cx);
    stand
        .cx
        .update(|_, cx| look::set("do.digits", json!(false), cx));
    stand.press("2");
    assert_eq!(stand.text(), "2");
}

/// Words answer every question without an answer, and stay in the box until they arrived.
#[gpui_kit::test]
fn words_answer_what_has_no_answer(cx: &mut TestAppContext) {
    let mut stand = open_asked(asking(claude(), json!({})), cx);
    stand.press("1");
    stand.app.holds("answer_question");
    stand.types("As large as the page");
    assert_eq!(stand.button(), ("Send", true));
    assert!(!stand.shows("steer"), "they go nowhere else");
    stand.press("enter");
    assert_eq!(
        stand.answered(),
        [json!([["Coast"], ["As large as the page"]])]
    );
    assert_eq!(
        (stand.button(), stand.text()),
        (("Send", false), "As large as the page".into())
    );
    stand
        .app
        .release("answer_question", Err("The laptop is offline.".into()));
    settle(stand.cx);
    assert_eq!(stand.text(), "As large as the page", "nothing is lost");
    stand.app.lets_go("answer_question");
    stand.press("enter");
    assert_eq!(stand.answered().len(), 2);
    assert_eq!(stand.text(), "");
    assert_eq!(stand.saved(), Vec::<String>::new());
    // It is answered: what is written next waits for the reply again.
    stand.types("And the phone");
    stand.press("enter");
    assert_eq!(
        (stand.answered().len(), stand.queued()),
        (2, vec!["And the phone".to_owned()])
    );
}

#[gpui_kit::test]
fn a_command_stays_one_while_a_reply_asks(cx: &mut TestAppContext) {
    let mut stand = open_asked(asking(claude(), json!({})), cx);
    stand.fill("/fixture:review now");
    stand.press("enter");
    assert!(stand.answered().is_empty());
    assert_eq!(stand.queued(), ["/fixture:review now"]);
    stand.fill("/home/me/maps");
    stand.press("enter");
    assert_eq!(stand.answered().len(), 1, "a path is no command");
}

/// Codex goes on while it asks: words are a message to it, and what was chosen still goes.
#[gpui_kit::test]
fn a_question_that_stops_nothing_leaves_the_box_as_it_is(cx: &mut TestAppContext) {
    let mut stand = open_asked(asking(codex(), json!({ "nonblocking": true })), cx);
    assert_eq!(stand.says(), "Goes out after this reply");
    stand.press("1");
    assert_eq!(stand.text(), "1");
    stand.press("enter");
    assert_eq!(
        (stand.queued(), stand.answered().len()),
        (vec!["1".to_owned()], 0)
    );
}

/// A reply that failed waits for its user as a question does. One that was stopped waits for nothing, and
/// after a usage limit the chat goes on by itself.
#[gpui_kit::test]
fn a_reply_that_failed_asks_for_an_answer(cx: &mut TestAppContext) {
    let ended = |id: &str, more: Value| chat(id, "Ended", claude(), more);
    let chats = vec![
        ended(
            ONE,
            json!({ "status": "error", "error": "The server closed the connection." }),
        ),
        ended(TWO, json!({ "status": "cancelled" })),
        ended(
            "limited",
            json!({ "status": "error", "error": "You've hit your weekly limit.",
                "usageLimit": { "revision": 1, "text": "You've hit your weekly limit." } }),
        ),
        ended("done", json!({})),
    ];
    let mut stand = open_with(workspace(chats), at(ONE), |_| {}, cx);
    assert_eq!(stand.says(), "Answer, or write something else");
    for id in [TWO, "limited", "done"] {
        stand.go(at(id));
        assert_eq!(stand.says(), "Message", "{id}");
    }
}

#[gpui_kit::test]
fn words_say_what_should_change_of_a_plan(cx: &mut TestAppContext) {
    let plan = json!({ "planApproval": { "action": "exit", "text": "# The map\n\n1. Draw it" } });
    let mut stand = open_asked(asking(claude(), plan), cx);
    assert_eq!(stand.says(), "What should change?");
    stand.press("enter");
    assert!(stand.answered().is_empty(), "Enter alone decides nothing");
    stand.types("Draw the coast first");
    stand.press("enter");
    assert_eq!(
        stand.answered(),
        [json!([["Decline", "Draw the coast first"]])]
    );
    assert_eq!(stand.text(), "");
}
