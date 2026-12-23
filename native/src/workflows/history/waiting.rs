//! What a run waits for the user to answer (`.needs-you`): its own questions and approvals, and those
//! the chats of its agents wait on, answered right there.
use super::{History, prose, refused};
use crate::{
    look::HasLook,
    model::{
        Elicitation, HasModel, Message, Question, QuestionAnswer, QuestionItem, QuestionOption,
    },
    questions::{self, Asker, Send},
    ui::{Button, Kind, TextStyles, icon, measured, scroll_box, spoken, spoken_heading},
    workflows::going,
};
use agent_studio_core::workflows::model::{
    AgentStatus, Answer, Question as Asked, QuestionStatus, Run,
};
use futures::{FutureExt, channel::oneshot};
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use std::rc::Rc;

/// The approval being answered, and why the last could not be.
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
    let around = cx.look().text_sm;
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
                    send: None,
                    around,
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

impl History {
    fn decide(&mut self, asked: &Asked, approve: bool, cx: &mut Context<Self>) {
        let Some(buttons) = &asked.confirm else {
            return;
        };
        let said = if approve {
            &buttons.approve
        } else {
            &buttons.reject
        };
        let answers = vec![Answer {
            id: "answer".into(),
            values: vec![said.clone()],
        }];
        self.deciding = Deciding {
            question: Some(asked.id.clone().into()),
            error: None,
        };
        cx.notify();
        let flows = cx.model().flows.clone();
        let taken = flows.update(cx, |flows, cx| {
            flows.answer(&self.id, &asked.id, answers, false, cx)
        });
        cx.spawn(async move |history, cx| {
            let taken = taken.await;
            let _ = history.update(cx, |history, cx| {
                history.deciding = Deciding {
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
fn confirm(
    this: &Entity<History>,
    history: &History,
    asked: &Asked,
    active: bool,
    cx: &App,
) -> AnyElement {
    let look = cx.look();
    let id = SharedString::from(format!("confirm/{}", asked.id));
    let busy = history.deciding.question.as_deref() == Some(asked.id.as_str());
    let first = asked.questions.first();
    let header = first.filter(|first| !first.header.is_empty());
    let header = header.map(|first| {
        let header = SharedString::from(first.header.clone());
        spoken_heading(header.clone()).weight(700.).child(header)
    });
    let question = first.map(|first| SharedString::from(first.question.clone()));
    let question = question.unwrap_or_default();
    let button = |name: &str, approve: bool| {
        let (this, asked) = (this.clone(), asked.clone());
        Button::new(
            SharedString::from(format!("{id}/{approve}")),
            name.to_owned(),
        )
        .disabled(!active || busy)
        .on_click(move |_, _, cx| {
            this.update(cx, |history, cx| history.decide(&asked, approve, cx));
        })
    };
    let buttons = asked.confirm.as_ref().map(|buttons| {
        div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .child(button(&buttons.reject, false))
            .child(button(&buttons.approve, true).kind(Kind::Primary))
    });
    let error = history.deciding.error.clone();
    let error = error.map(|error| refused("error", error, cx));
    div()
        .id(id.clone())
        .role(Role::Group)
        .aria_label("Confirm")
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(8.))
        .p(px(12.))
        .border_1()
        .border_color(look.accent_border)
        .rounded(look.radius_lg)
        .bg(look.accent_soft)
        .children(header)
        .child(prose(&look).child(spoken("asks", question.clone()).child(question)))
        .children(buttons)
        .children(error)
        .into_any_element()
}

/// `card` with the room it keeps above and below itself.
fn apart(card: AnyElement, room: f32) -> AnyElement {
    div()
        .flex_none()
        .my(px(room))
        .child(card)
        .into_any_element()
}

fn question(
    asker: &Asker,
    asked: &Question,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let room = if asked.plan_approval.is_some() {
        14.
    } else {
        16.
    };
    let card = questions::ask(asker, asked, window, cx)?;
    Some(apart(card, room))
}

/// What an agent waits on, under its name and the way to its chat.
fn asks(asking: &Asking, window: &mut Window, cx: &mut App) -> AnyElement {
    let look = cx.look();
    let chat = asking.asker.chat.clone();
    let opens = Button::icon(
        SharedString::from(format!("asks/{chat}")),
        icon("message-square", 14.),
        format!("Open the chat of {}", asking.title),
    )
    .hint("Open chat")
    .on_click(move |_, _, cx| going::open_chat(&chat, cx));
    let head = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_color(look.text_secondary)
        .weight(600.)
        .child(
            spoken_heading(asking.title.clone())
                .min_w(px(0.))
                .child(asking.title.clone()),
        )
        .child(opens);
    let mut cards: Vec<AnyElement> = Vec::new();
    for asked in &asking.questions {
        cards.extend(question(&asking.asker, asked, window, cx));
    }
    for form in &asking.forms {
        let form = questions::elicit(&asking.asker, form, window, cx);
        cards.push(apart(form, 14.));
    }
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(6.))
        .child(head)
        .children(cards)
        .into_any_element()
}

/// Everything that waits for the user, or none.
pub fn waiting(
    this: &Entity<History>,
    history: &History,
    run: &Run,
    window: &mut Window,
    cx: &mut Context<History>,
) -> Option<AnyElement> {
    let look = cx.look();
    let active = run.status.active();
    let asker = Asker {
        chat: history.id.clone(),
        run: None,
        connection: None,
        running: active,
        send: Some(sends(&history.id)),
        around: look.text_sm,
    };
    let mut cards: Vec<AnyElement> = Vec::new();
    for asked in run.questions.iter().filter(|asked| asked.pending()) {
        if asked.confirm.is_some() {
            cards.push(confirm(this, history, asked, active, cx));
        } else {
            cards.extend(question(&asker, &request(asked), window, cx));
        }
    }
    for asking in asking(run, cx) {
        cards.push(asks(&asking, window, cx));
    }
    if cards.is_empty() {
        return None;
    }
    let ground = look.warning_soft.opacity(0.45);
    let content = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(12.))
        .children(cards);
    let whole = div()
        .id("needs-you")
        .role(Role::Region)
        .aria_label("Waiting for you")
        .flex()
        .flex_col()
        .flex_none()
        .max_h(relative(0.55))
        .border_b_1()
        .border_color(look.border)
        .bg(ground)
        .child(
            scroll_box("needs-you-scroll")
                .shows_through()
                .size_full()
                .child(content),
        );
    Some(measured("needs-you", whole).into_any_element())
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
