//! What a reply asks its user (docs/MIGRATION-2.0.md, ticket 10): questions, the forms of MCP servers,
//! and the plans it proposes. Each stands under the reply's answer as a card of its own, and what the
//! user began to answer stays in the window's memory while its chat is left
//! (`model::recall`), until it is sent.
mod answers;
mod card;
mod elicitation;
mod form;
mod plans;
mod request;
#[cfg(test)]
mod tests;

use crate::{
    chat::{Of, Piece},
    look::HasLook,
    model::{
        ActivityStatus, Elicitation, HasModel, Message, Question, QuestionAnswer, QuestionDraft,
        QuestionItem, recall::recall,
    },
};
use elicitation::ElicitationForm;
use form::QuestionForm;
use futures::{FutureExt, future::BoxFuture};
use gpui_kit::{
    AnyElement, App, BoxShadow, Entity, Hsla, IntoElement, Pixels, SharedString, Window, div,
    point, px,
};
use plans::Decision;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

/// Takes an answer elsewhere than to the reply that asked, as the questions of a workflow's run do.
pub type Send = Rc<dyn Fn(QuestionAnswer, &mut App) -> BoxFuture<'static, Result<(), String>>>;

/// Who asks: the reply whose computer hears the answer, or whoever takes it with `send`.
#[derive(Clone)]
pub struct Asker {
    /// The chat that keeps an answer begun.
    pub chat: SharedString,
    pub run: Option<SharedString>,
    /// The account the reply runs on, whose computer hears the answer.
    pub connection: Option<SharedString>,
    /// Somebody still waits for the answer.
    pub running: bool,
    pub send: Option<Send>,
    /// The size of the text around the card, on whose lines parts of it stand: a chat's own is
    /// `text_md`.
    pub around: Pixels,
}

impl Asker {
    /// Who asks in the reply `message` of the chat `chat`.
    fn of(of: &Of, message: &Message, cx: &App) -> Self {
        let settings = message.settings.as_deref();
        let connection = match settings {
            Some(settings) => settings.connection_id.clone(),
            None => of.chat.read(cx).settings.connection_id.clone(),
        };
        Self {
            chat: of.chat_id.clone(),
            run: message.run_id.clone(),
            connection,
            running: message.is_running(),
            send: None,
            around: cx.look().text_md,
        }
    }

    fn is_waited_for(&self, request: &Question) -> bool {
        self.running && request.status == "pending" && (self.run.is_some() || self.send.is_some())
    }

    fn is_same(&self, other: &Self) -> bool {
        (&self.run, &self.connection, self.running)
            == (&other.run, &other.connection, other.running)
    }

    /// Makes the call `name` on the computer that runs the reply, with `value` under `named`.
    fn call<T: DeserializeOwned + std::marker::Send + 'static>(
        &self,
        name: &str,
        named: &str,
        value: Value,
        cx: &App,
    ) -> BoxFuture<'static, Result<T, String>> {
        let model = cx.model();
        let host = model.workspace.read(cx).host_of(self.connection.as_deref());
        let mut arguments = json!({ "runId": self.run, named: value });
        if let Some(connection) = &self.connection {
            arguments["connectionId"] = connection.to_string().into();
        }
        model.client.at(&host, name, arguments)
    }

    fn deliver(
        &self,
        answer: QuestionAnswer,
        cx: &mut App,
    ) -> BoxFuture<'static, Result<(), String>> {
        if let Some(send) = self.send.clone() {
            return send(answer, cx);
        }
        let answer = serde_json::to_value(answer).unwrap_or_default();
        let sent = self.call::<serde::de::IgnoredAny>("answer_question", "answer", answer, cx);
        async move { sent.await.map(|_| ()) }.boxed()
    }
}

/// What a card is called among the elements of the window.
fn name(kind: &str, id: &str) -> SharedString {
    format!("{kind}/{id}").into()
}

/// A shadow that only spreads around what casts it: `0 0 0 4px` in CSS.
fn spread(color: Hsla, by: Pixels) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: by,
        inset: false,
    }
}

/// One number for everything `parts` says.
fn version(parts: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    parts.hash(&mut hash);
    hash.finish()
}

/// The questions, forms and plans of a reply, under its answer.
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    let Some(message) = of.read(cx).filter(|message| message.is_reply()) else {
        return Vec::new();
    };
    let nothing = message.questions.is_empty()
        && message.proposed_plans.is_empty()
        && message.elicitations.is_empty()
        && !message.is_running();
    if nothing {
        return Vec::new();
    }
    let asker = Asker::of(of, message, cx);
    let running = message.is_running();
    let questions = message.questions.clone();
    let drafts = message.run_id.as_ref().filter(|_| running).map(|run| {
        let drafts = of.chat.read(cx).question_drafts.get(run);
        shown_drafts(drafts.map_or(&[][..], Vec::as_slice), message)
    });
    let plans = message.proposed_plans.clone();
    let receipts = message.elicitations.clone();
    let mut pieces = Vec::new();
    for request in questions {
        pieces.extend(question(of, &asker, request, cx));
    }
    for draft in drafts.into_iter().flatten() {
        let (request, changes) = (draft_request(&draft), draft.revision);
        let key = of.key(format_args!("draft/{}", draft.id));
        let piece = Piece::new(key, changes, move |window, cx| {
            card::draw_writing(&request, window, cx)
        });
        pieces.push(piece.margins(16., 16.));
    }
    for plan in plans {
        let key = of.key(format_args!("proposal/{}", plan.id));
        let changes = version((plan.revision, plan.complete, running));
        let (of, said) = (of.clone(), plan.text.clone());
        let piece = Piece::new(key, changes, move |_, cx| {
            plans::proposed(&of, &plan, running, cx)
        });
        let piece = piece.says(move |cx| vec![plans::said(&said, cx)]);
        pieces.push(piece.margins(14., 14.));
    }
    if plans::is_implementable(of, cx) {
        let reply = of.clone();
        let piece = Piece::new(of.key("implement"), 0, move |_, cx| {
            plans::implement(&reply, cx)
        });
        pieces.push(piece.margins(14., 14.));
    }
    for receipt in receipts {
        let form = elicitation_form(&asker, &receipt, cx);
        let changes = version((form.read(cx).changes(), receipt.revision, running));
        let waits = running && receipt.status == "pending";
        let room = if waits { 14. } else { 8. };
        let key = of.key(format_args!("elicitation/{}", receipt.id));
        let piece = Piece::new(key, changes, move |window, cx| {
            elicitation::draw(&form, window, cx)
        });
        pieces.push(piece.margins(room, room));
    }
    pieces
}

/// Whether the reply `of` is about offers to implement its plan now.
pub fn offers_plan(of: &Of, cx: &App) -> bool {
    plans::is_implementable(of, cx)
}

/// A question of a reply that waits or no longer does, or its request about a plan, whatever became
/// of that.
fn question(of: &Of, asker: &Asker, request: Question, cx: &mut App) -> Option<Piece> {
    let (changes, room) = match &request.plan_approval {
        Some(_) => (decision(asker, &request, cx).read(cx).changes(), 14.),
        None => {
            let form = question_form(asker, &request, cx)?;
            (form.read(cx).changes(), 16.)
        }
    };
    let state = (request.revision, &*request.status, asker.running);
    let changes = version((state, changes));
    let key = of.key(format_args!("question/{}", request.id));
    let asker = asker.clone();
    let plan = request.plan_approval.as_ref();
    let plan = plan.and_then(|approval| approval.text.clone());
    let draw = move |window: &mut Window, cx: &mut App| {
        let drawn = ask(&asker, &request, window, cx);
        drawn.unwrap_or_else(|| div().into_any_element())
    };
    let piece = Piece::new(key, changes, draw).says(move |cx| {
        let plan = plan.iter().map(|plan| plans::said(plan, cx));
        plan.collect()
    });
    Some(piece.margins(room, room))
}

/// The card of a question, or of a request about a plan, for whoever shows one elsewhere than under
/// a reply: none once a question was answered, which its reply goes on from.
pub fn ask(
    asker: &Asker,
    request: &Question,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if let Some(approval) = &request.plan_approval {
        let decision = decision(asker, request, cx);
        return Some(plans::approval(
            asker, request, approval, &decision, window, cx,
        ));
    }
    let form = question_form(asker, request, cx)?;
    Some(card::draw(asker, request, &form, window, cx))
}

/// The card of what an MCP server asks for, as `ask` is of a question.
pub fn elicit(
    asker: &Asker,
    receipt: &Elicitation,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let form = elicitation_form(asker, receipt, cx);
    elicitation::draw(&form, window, cx)
}

/// How far the user is with `request`, or none where it was answered.
fn question_form(asker: &Asker, request: &Question, cx: &mut App) -> Option<Entity<QuestionForm>> {
    if request.status == "answered" {
        return None;
    }
    let scope = name("question", &request.id);
    let form = recall(&asker.chat, scope, cx, QuestionForm::new);
    let sent = form.read(cx).is_sent();
    (!sent).then_some(form)
}

fn decision(asker: &Asker, request: &Question, cx: &mut App) -> Entity<Decision> {
    let scope = name("plan", &request.id);
    recall(&asker.chat, scope, cx, |_| Decision::default())
}

fn elicitation_form(asker: &Asker, receipt: &Elicitation, cx: &mut App) -> Entity<ElicitationForm> {
    let scope = name("elicitation", &receipt.id);
    let form = recall(&asker.chat, scope, cx, |_| {
        ElicitationForm::new(asker, receipt)
    });
    form.update(cx, |form, cx| form.follow(asker, receipt, cx));
    form
}

/// The questions a running reply's agent is still writing, whose call has not ended
/// (`shownQuestionDrafts`).
fn shown_drafts(drafts: &[QuestionDraft], message: &Message) -> Vec<QuestionDraft> {
    let writes = |draft: &&QuestionDraft| {
        let call = format!("claude:{}", draft.id);
        let call = message.tools().find(|tool| tool.id == call);
        draft.closed != Some(true) && call.is_none_or(|call| call.status == ActivityStatus::Running)
    };
    drafts.iter().filter(writes).cloned().collect()
}

/// A draft in the shape of the question it becomes (`draftRequest`).
fn draft_request(draft: &QuestionDraft) -> Question {
    let questions = draft.questions.iter().enumerate();
    let questions = questions.map(|(at, question)| QuestionItem {
        id: format!("q{}", at + 1).into(),
        ..question.clone()
    });
    Question {
        id: draft.id.clone(),
        revision: 1,
        status: "pending".into(),
        questions: questions.collect(),
        ..Question::default()
    }
}
