//! The questions of one request, all of them in one card (docs/REVAMP.md, Chat). What is pressed is only
//! marked: any of it can be changed until Send, and nothing in the card moves. While its agent still
//! writes a question the same card shows it, which answers nothing yet, so that it stays in place once
//! it can be answered. Answered, it is a line for each question.
use super::{Asker, answers::Begun, form::QuestionForm};
use crate::{
    kit::{Child, El, Press, el, go, typed_area},
    look::{HasLook, arranged::Answers},
    model::{Question, QuestionAnswer, QuestionItem},
};
use gpui_kit::{App, Entity, Window, base::input::Enter, prelude::*, px};
use std::rc::Rc;

/// How high the user's own words grow before they scroll.
const MOST: f32 = 180.;

/// A question that can be answered: who asked, the request, and how far its answer is.
#[derive(Clone)]
pub(super) struct Live {
    pub asker: Asker,
    pub request: Rc<Question>,
    pub form: Entity<QuestionForm>,
}

impl Live {
    /// Marks the option at `option` of the question at `at`, or lets go of it, as a press of it does.
    pub fn press(&self, at: usize, option: usize, window: &mut Window, cx: &mut App) {
        let Some(question) = self.request.questions.get(at) else {
            return;
        };
        let Some(label) = question
            .options
            .get(option)
            .map(|option| option.label.clone())
        else {
            return;
        };
        let once = cx.own().acts.answers == Answers::Once && !question.multi_select;
        let ready = self.form.update(cx, |form, cx| {
            let on = !form.begun.is_chosen(question, &label);
            form.choose(&self.request, at, &label, on, window, cx);
            form.begun.answers_all(&self.request)
        });
        match once && ready {
            true => self.send(cx),
            // The cursor stands in the message box after a press, so that Enter sends and does not press
            // the same choice again.
            false if self.asker.send.is_none() => crate::composer::focus(cx),
            false => {}
        }
    }

    /// Sends the answers once each question has one.
    pub fn send(&self, cx: &mut App) {
        self.form.update(cx, |form, cx| {
            if form.begun.answers_all(&self.request) {
                let answer = form.begun.answer(&self.request);
                form.send(&self.asker, answer, cx);
            }
        });
    }

    /// Leaves what has no answer yet to the agent.
    fn leave(&self, cx: &mut App) {
        self.form.update(cx, |form, cx| {
            let answer = form.begun.left(&self.request);
            form.send(&self.asker, answer, cx);
        });
    }
}

/// The questions of `request` as they wait for the user, or as they no longer do.
pub fn draw(
    asker: &Asker,
    request: &Question,
    form: &Entity<QuestionForm>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let sent = form.read(cx).sent();
    if sent.is_some() || !asker.is_waited_for(request) {
        return over(request, sent);
    }
    let live = Live {
        asker: asker.clone(),
        request: Rc::new(request.clone()),
        form: form.clone(),
    };
    open(request, Some(&live), window, cx)
}

/// A question its agent is still writing.
pub fn draw_writing(request: &Question, window: &mut Window, cx: &mut App) -> El {
    open(request, None, window, cx)
}

/// What was asked, and what was answered: `sent` as long as the request does not say so itself.
pub fn over(request: &Question, sent: Option<&QuestionAnswer>) -> El {
    let response = request.response.as_ref().or(sent);
    let said = |question: &QuestionItem| -> String {
        let Some(response) = response else {
            return match &*request.status {
                "answered" => "Answered".into(),
                _ => "No answer".into(),
            };
        };
        let answer = response
            .answers
            .iter()
            .find(|answer| answer.id == question.id);
        match answer.filter(|_| !response.skipped) {
            Some(answer) => {
                let values: Vec<&str> = answer.values.iter().map(|value| &**value).collect();
                values.join(", ")
            }
            None => "Skipped".into(),
        }
    };
    el("div.answered")
        .key(super::name("question", &request.id))
        .children(request.questions.iter().map(|question| {
            el("p")
                .child(el("small").child(question.question.clone()))
                .child(el("b").child(said(question)))
        }))
}

/// The card, which answers nothing without a `live` one behind it.
fn open(request: &Question, live: Option<&Live>, window: &mut Window, cx: &mut App) -> El {
    let count = request.questions.len();
    let form = live.map(|live| live.form.read(cx));
    let at = form.map_or(0, |form| form.at.min(count.saturating_sub(1)));
    let busy = form.is_some_and(|form| form.busy);
    let error = form.map(|form| form.error.clone()).unwrap_or_default();
    let begun = form.map(|form| form.begun.clone()).unwrap_or_default();
    let ready = live.is_some() && begun.answers_all(request);
    let answered = request
        .questions
        .iter()
        .filter(|own| begun.answers(own))
        .count();
    let id = super::name("question", &request.id);
    let part = |name: &str| format!("{id}/{name}");

    let mut asked: Vec<El> = Vec::with_capacity(count);
    for (place, question) in request.questions.iter().enumerate() {
        let now = place == at;
        asked.push(ask(
            &id,
            place,
            question,
            &begun,
            [now, busy],
            live,
            window,
            cx,
        ));
    }
    let send = go(if busy { "Sending…" } else { "Send" })
        .key(part("send"))
        .disabled(!ready || busy)
        .press_if(
            live.cloned()
                .map(|live| move |_: &Press, _: &mut Window, cx: &mut App| live.send(cx)),
        );
    let told = match live {
        None => Some("Writing…".to_owned()),
        Some(_) if count > 1 && !ready => Some(format!("{answered} of {count} answered")),
        Some(_) => None,
    };
    let leaves = match answered > 0 && !ready {
        true => "Decide the rest yourself",
        false => "Decide yourself",
    };
    let leave = el("button.quiet")
        .key(part("leave"))
        .disabled(busy || live.is_none())
        .child(leaves)
        .press_if(
            live.cloned()
                .map(|live| move |_: &Press, _: &mut Window, cx: &mut App| live.leave(cx)),
        );
    el("div.ask")
        .key(id.clone())
        .attr("data-ask", "")
        .class_if(count > 1, "several")
        .role("region")
        .says("Agent questions")
        .children(asked)
        .children((!error.is_empty()).then(|| {
            el("p.aside.is-bad")
                .key(part("error"))
                .role("alert")
                .says(error.clone())
                .child(error)
        }))
        .child(
            el("div.acts").child(leave).child(
                el("span.sends")
                    .key(part("sends"))
                    .children(told.map(|told| el("small").child(told)))
                    .child(send),
            ),
        )
}

/// One question with its options and the room for the user's own words. `now` is the one the numbers
/// choose in.
#[allow(
    clippy::too_many_arguments,
    reason = "each says one thing of the question"
)]
fn ask(
    id: &str,
    at: usize,
    question: &QuestionItem,
    begun: &Begun,
    [now, busy]: [bool; 2],
    live: Option<&Live>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let several = question.multi_select;
    let digits = cx.own().acts.digits;
    let part = |name: String| match at {
        0 => format!("{id}/{name}"),
        _ => format!("{id}/{at}/{name}"),
    };
    let options = question.options.iter().enumerate().map(|(number, option)| {
        let on = begun.is_chosen(question, &option.label);
        let described =
            (!option.description.is_empty()).then(|| el("small").child(option.description.clone()));
        let presses = live.filter(|_| !busy).cloned();
        let says = match option.description.is_empty() {
            true => option.label.to_string(),
            false => format!("{}, {}", option.label, option.description),
        };
        el("button")
            .key(part(format!("option-{number}")))
            .role(if several { "checkbox" } else { "radio" })
            .ticked(on)
            .says(says)
            .class_if(on, "on")
            .child(el("i.tick").class_if(several, "box"))
            .child(el("span").child(option.label.clone()).children(described))
            .children(digits.then(|| {
                let digit = (number < 9).then(|| (number + 1).to_string());
                el("kbd").class_if(!now, "off_").children(digit)
            }))
            .press_if(presses.map(|live| {
                move |_: &Press, window: &mut Window, cx: &mut App| {
                    live.press(at, number, window, cx);
                }
            }))
    });
    let options: Vec<El> = options.collect();
    let listed = (!options.is_empty()).then(|| {
        el("div.opts")
            .role(if several { "group" } else { "radiogroup" })
            .says(question.question.clone())
            .children(options)
    });
    el("div.asked")
        .key(part("asked".into()))
        .attr_if(now, "data-now")
        .child(
            el("p")
                .role("heading")
                .style("white-space:pre-line")
                .child(question.question.clone()),
        )
        .children(listed)
        .child(own(
            part("text".into()),
            at,
            question,
            busy,
            live,
            window,
            cx,
        ))
}

/// Where the user's own words for `question` are written: Enter sends them, with Shift it begins another
/// line.
fn own(
    key: String,
    at: usize,
    question: &QuestionItem,
    busy: bool,
    live: Option<&Live>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let hint = match question.options.is_empty() {
        true => "Your answer",
        false => "Or in your own words",
    };
    let Some(live) = live else {
        return el("div.field.own")
            .key(key)
            .child(el("span.faint").child(hint));
    };
    let field = live
        .form
        .update(cx, |form, cx| form.field(at, question, window, cx));
    if field.read(cx).presentation().is_disabled() != busy {
        field.update(cx, |field, cx| field.set_disabled(busy, cx));
    }
    let (sends, focuses, composes) = (live.clone(), field.clone(), field.clone());
    let label = format!("Your own answer to: {}", question.question);
    el("div.field.own")
        .key(key)
        .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
            gpui_kit::Focusable::focus_handle(focuses.read(cx), cx).focus(window, cx);
        })
        .capture_action(move |action: &Enter, _, cx| {
            // It ends what a language's own input is writing.
            if action.shift || composes.read(cx).is_composing() {
                return;
            }
            cx.stop_propagation();
            sends.send(cx);
        })
        .child(Child::from(
            typed_area(&field, label)
                .grows(px(MOST))
                .spelled()
                .hint(hint),
        ))
}
