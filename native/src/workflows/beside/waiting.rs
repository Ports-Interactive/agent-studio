//! What a run waits for the user to answer: its own questions and approvals, and those the chats of its
//! agents wait on, answered right there.
use super::Side;
use crate::{
    kit::{Child, El, el, go, ib, rich},
    model::{
        Elicitation, HasModel, Message, Question, QuestionAnswer, QuestionItem, QuestionOption,
    },
    questions::{self, Asker, Send},
    workflows::going,
};
use agent_studio_core::workflows::model::{
    AgentStatus, Answer, Question as Asked, QuestionStatus, Run,
};
use futures::{FutureExt, channel::oneshot};
use gpui_kit::{App, Context, Entity, SharedString, Window};
use std::rc::Rc;

/// The approval being answered, and why the last could not be. The answer may come once its reader is elsewhere.
#[derive(Default)]
pub struct Deciding {
    question: Option<SharedString>,
    error: Option<SharedString>,
}

/// What an agent of the run waits on in its own chat.
struct Asking {
    title: SharedString,
    asker: Asker,
    questions: Vec<Question>,
    forms: Vec<Elicitation>,
}

/// A question of the run as the questions' own cards read one (`questionRequest`).
fn request(asked: &Asked) -> Question {
    let shared = |text: &str| SharedString::from(text.to_owned());
    let (revision, status) = match asked.status {
        QuestionStatus::Pending => (1, "pending"),
        QuestionStatus::Answered => (2, "answered"),
        QuestionStatus::Cancelled => (3, "cancelled"),
    };
    let questions = asked.questions.iter().map(|asked| QuestionItem {
        id: shared(&asked.id),
        header: shared(&asked.header),
        question: shared(&asked.question),
        options: asked
            .options
            .iter()
            .map(|option| QuestionOption {
                label: shared(&option.label),
                description: shared(&option.description),
            })
            .collect(),
        multi_select: asked.multi_select,
    });
    Question {
        id: shared(&asked.id),
        revision,
        status: status.into(),
        questions: questions.collect(),
        ..Question::default()
    }
}

/// Takes an answer to the run, whose driver goes on with it.
fn sends(run: &SharedString) -> Send {
    let run = run.clone();
    Rc::new(move |answer: QuestionAnswer, cx: &mut App| {
        let answers = answer.answers.iter().map(|answer| Answer {
            id: answer.id.to_string(),
            values: answer.values.iter().map(ToString::to_string).collect(),
        });
        let answers = answers.collect();
        let flows = cx.model().flows.clone();
        let taken = flows.update(cx, |flows, cx| {
            flows.answer(&run, &answer.request_id, answers, answer.skipped, cx)
        });
        let (tells, told) = oneshot::channel();
        cx.spawn(async move |_| {
            let _ = tells.send(taken.await);
        })
        .detach();
        told.map(|told| told.unwrap_or_else(|_| Err("The answer was not taken.".into())))
            .boxed()
    })
}

/// What the chats of the run's agents wait on, from their running replies.
fn asking(run: &Run, cx: &App) -> Vec<Asking> {
    let at_work = run
        .agents
        .iter()
        .filter(|agent| matches!(agent.status, AgentStatus::Running | AgentStatus::Waiting));
    let found = at_work.filter_map(|agent| {
        let chat = agent.conversation_id.as_str();
        let own = cx.model().workspace.read(cx).row(chat)?;
        let own = own.settings.connection_id.clone();
        let read = |message: &Message| {
            if !message.is_reply() || !message.is_running() {
                return None;
            }
            let questions = message.questions.iter();
            let questions: Vec<Question> = questions
                .filter(|question| question.status == "pending")
                .cloned()
                .collect();
            let forms = message.elicitations.iter();
            let forms: Vec<Elicitation> = forms
                .filter(|form| form.status == "pending")
                .cloned()
                .collect();
            if questions.is_empty() && forms.is_empty() {
                return None;
            }
            let settings = message.settings.as_deref();
            let connection = settings.and_then(|settings| settings.connection_id.clone());
            Some(Asking {
                title: agent.title.clone().into(),
                asker: Asker {
                    chat: chat.to_owned().into(),
                    run: message.run_id.clone(),
                    connection: connection.or_else(|| own.clone()),
                    running: true,
                    cut_off: false,
                    send: None,
                },
                questions,
                forms,
            })
        };
        newest(chat, read, cx).flatten()
    });
    found.collect()
}

/// What `read` finds in the newest message of the chat `chat`.
fn newest<T>(chat: &str, read: impl Fn(&Message) -> T, cx: &App) -> Option<T> {
    let workspace = cx.model().workspace.read(cx);
    if let Some(held) = workspace.held(chat)
        && let Some(message) = held.read(cx).messages.last()
    {
        return Some(read(message));
    }
    workspace.row(chat)?.last().map(read)
}

impl Side {
    /// Answers the approval `question` of the run `run`, from its card on the graph or from here.
    pub fn decide(
        &mut self,
        run: &SharedString,
        question: &str,
        yes: bool,
        cx: &mut Context<Self>,
    ) {
        let flows = cx.model().flows.clone();
        let asked = flows.read(cx).doc(run).and_then(|doc| {
            let run = doc.body.run()?;
            run.questions
                .iter()
                .find(|asked| asked.id == question)
                .cloned()
        });
        let Some(buttons) = asked.and_then(|asked| asked.confirm) else {
            return;
        };
        let said = if yes { buttons.approve } else { buttons.reject };
        let answers = vec![Answer {
            id: "answer".into(),
            values: vec![said],
        }];
        let deciding = self.deciding.clone();
        deciding.update(cx, |own, cx| {
            *own = Deciding {
                question: Some(question.to_owned().into()),
                error: None,
            };
            cx.notify();
        });
        let taken = flows.update(cx, |flows, cx| {
            flows.answer(run, question, answers, false, cx)
        });
        cx.spawn(async move |_, cx| {
            let taken = taken.await;
            deciding.update(cx, |own, cx| {
                *own = Deciding {
                    question: None,
                    error: taken.err().map(Into::into),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

/// An approval: what it asks, and its two buttons.
fn confirm(side: &Entity<Side>, run: &SharedString, asked: &Asked, cx: &App) -> El {
    let deciding = side.read(cx).deciding.read(cx);
    let busy = deciding.question.as_deref() == Some(asked.id.as_str());
    let first = asked.questions.first();
    let header = first.filter(|first| !first.header.is_empty());
    let header = header.map(|first| el("b").role("heading").child(first.header.clone()));
    let question = first
        .map(|first| first.question.clone())
        .unwrap_or_default();
    let button = |name: &str, yes: bool| {
        let (side, run, id) = (side.clone(), run.clone(), asked.id.clone());
        let button = if yes {
            go(name.to_owned())
        } else {
            crate::kit::soft(name.to_owned())
        };
        button
            .key(if yes { "yes" } else { "no" })
            .disabled(busy)
            .press(move |_, _, cx| {
                side.update(cx, |side, cx| side.decide(&run, &id, yes, cx));
            })
    };
    let acts = asked.confirm.as_ref().map(|buttons| {
        el("div.acts")
            .child(button(&buttons.approve, true))
            .child(button(&buttons.reject, false))
    });
    let error = deciding.error.clone().map(crate::kit::danger);
    el("div.ask")
        .key(SharedString::from(format!("confirm/{}", asked.id)))
        .role("group")
        .says("Confirm")
        .children(header)
        .child(el("p").children(rich(&question)))
        .children(acts)
        .children(error)
}

/// What an agent waits on, under its name and the way to its chat.
fn asks(asking: &Asking, window: &mut Window, cx: &mut App) -> El {
    let chat = asking.asker.chat.clone();
    let opens = ib(
        "message-circle",
        format!("Open the chat of {}", asking.title),
    )
    .press(move |_, _, cx| going::open_chat(&chat, cx));
    let name = el("b").role("heading").child(asking.title.clone());
    let head = el("div.w-asker")
        .child(name)
        .child(el("span.gap"))
        .child(opens);
    let mut cards: Vec<Child> = Vec::new();
    for asked in &asking.questions {
        let card = questions::ask(&asking.asker, asked, window, cx);
        cards.push(card.into());
    }
    for form in &asking.forms {
        cards.push(questions::elicit(&asking.asker, form, window, cx).into());
    }
    el("div.w-asks")
        .key(SharedString::from(format!("asks/{}", asking.asker.chat)))
        .child(head)
        .children(cards)
}

/// Everything of the run `id` that waits for the user, or none.
pub fn waiting(
    side: &Entity<Side>,
    id: &SharedString,
    run: &Run,
    window: &mut Window,
    cx: &mut App,
) -> Option<El> {
    if !run.status.active() {
        return None;
    }
    let asker = Asker {
        chat: id.clone(),
        run: None,
        connection: None,
        running: true,
        cut_off: false,
        send: Some(sends(id)),
    };
    let mut cards: Vec<Child> = Vec::new();
    for asked in run.questions.iter().filter(|asked| asked.pending()) {
        if asked.confirm.is_some() {
            cards.push(confirm(side, id, asked, cx).into());
        } else {
            let card = questions::ask(&asker, &request(asked), window, cx);
            cards.push(card.into());
        }
    }
    for asking in asking(run, cx) {
        cards.push(asks(&asking, window, cx).into());
    }
    (!cards.is_empty()).then(|| {
        super::parts::plain("waits")
            .role("region")
            .says("Waits for you")
            .children(cards)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_question_of_a_run_reads_as_a_replys() {
        let asked: Asked = serde_json::from_value(json!({
            "id": "q", "revision": 4, "status": "pending", "source": "step",
            "createdAt": "2026-12-22T10:00:00.000Z",
            "questions": [{
                "id": "answer", "header": "Sounds", "question": "Which ones?", "multiSelect": true,
                "options": [{ "label": "Soft", "description": "As now" }],
            }],
        }))
        .unwrap();
        let request = request(&asked);
        assert_eq!((request.revision, &*request.status), (1, "pending"));
        let first = &request.questions[0];
        assert!(first.multi_select);
        assert_eq!(
            (&*first.header, &*first.options[0].description),
            ("Sounds", "As now")
        );
    }
}
