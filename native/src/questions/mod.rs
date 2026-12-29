//! What a reply asks its user (docs/MIGRATION-2.0.md, ticket 10): questions, the forms of MCP servers,
//! and the plans it proposes. What waits stands at the end of the reply, and what was answered where it
//! was asked (`chat::story`). What the user began to answer stays in the window's memory while its chat
//! is left (`model::recall`), until it is sent. The message box answers what waits too (`waiting`).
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
    kit::El,
    model::{
        ActivityStatus, Chat, Elicitation, HasModel, Message, Question, QuestionAnswer,
        QuestionDraft, QuestionItem, recall::recall,
    },
    stops,
};
use card::Live;
use elicitation::ElicitationForm;
use form::QuestionForm;
use futures::{FutureExt, future::BoxFuture};
use gpui_kit::{App, Context, Entity, IntoElement, SharedString, Subscription, Window};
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
    /// A stop cut its reply off: the chat goes on with the answer, which no plan takes any more.
    pub cut_off: bool,
    pub send: Option<Send>,
}

impl Asker {
    /// Who asks in the reply `message` of the chat `chat`.
    fn of(of: &Of, message: &Message, cx: &App) -> Self {
        let settings = message.settings.as_deref();
        let connection = match settings {
            Some(settings) => settings.connection_id.clone(),
            None => of.chat.read(cx).settings.connection_id.clone(),
        };
        let cut_off = !of.read_only && stops::asks_again(of, cx);
        Self {
            chat: of.chat_id.clone(),
            run: message.run_id.clone(),
            connection,
            running: message.is_running() || cut_off,
            cut_off,
            send: cut_off.then(|| stops::answers(of.chat_id.clone(), of.message.clone())),
        }
    }

    fn is_waited_for(&self, request: &Question) -> bool {
        let takes = !self.cut_off || request.plan_approval.is_none();
        let waits = self.running && request.status == "pending" && takes;
        waits && (self.run.is_some() || self.send.is_some())
    }

    fn is_same(&self, other: &Self) -> bool {
        (&self.run, &self.connection, self.running, self.cut_off)
            == (&other.run, &other.connection, other.running, other.cut_off)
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

/// One number for everything `parts` says.
fn version(parts: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    parts.hash(&mut hash);
    hash.finish()
}

/// A question of a reply, or its request about a plan.
pub struct Asked {
    pub card: Piece,
    /// It waits for its user.
    pub waits: bool,
    /// It is about a plan.
    pub plan: bool,
}

/// What the reply `of` asked its user, in that order.
pub fn asked(of: &Of, cx: &mut App) -> Vec<Asked> {
    let Some(message) = of.read(cx).filter(|message| message.is_reply()) else {
        return Vec::new();
    };
    if message.questions.is_empty() {
        return Vec::new();
    }
    let (asker, questions) = (Asker::of(of, message, cx), message.questions.clone());
    let asked = questions.into_iter().map(|request| {
        let plan = request.plan_approval.is_some();
        let waits = asker.is_waited_for(&request);
        let sent = |cx: &mut App| match plan {
            true => decision(&asker, &request, cx).read(cx).is_sent(),
            false => form_of(&asker, &request, cx).read(cx).sent().is_some(),
        };
        Asked {
            waits: waits && !sent(cx),
            plan,
            card: question(of, &asker, request, cx),
        }
    });
    asked.collect()
}

/// What else a reply asks: the questions its agent still writes, the plans it proposes and the forms of
/// MCP servers.
pub fn others(of: &Of, cx: &mut App) -> Vec<Piece> {
    let Some(message) = of.read(cx).filter(|message| message.is_reply()) else {
        return Vec::new();
    };
    let running = message.is_running();
    if message.proposed_plans.is_empty() && message.elicitations.is_empty() && !running {
        return Vec::new();
    }
    let asker = Asker::of(of, message, cx);
    let drafts = message.run_id.as_ref().filter(|_| running).map(|run| {
        let drafts = of.chat.read(cx).question_drafts.get(run);
        shown_drafts(drafts.map_or(&[][..], Vec::as_slice), message)
    });
    let plans = message.proposed_plans.clone();
    let receipts = message.elicitations.clone();
    let mut pieces = Vec::new();
    for draft in drafts.into_iter().flatten() {
        let (request, changes) = (draft_request(&draft), draft.revision);
        let key = of.key(format_args!("draft/{}", draft.id));
        pieces.push(Piece::new(key, changes, move |window, cx| {
            card::draw_writing(&request, window, cx).into_any_element()
        }));
    }
    let (last, asks) = (plans.len(), plans::is_implementable(of, cx));
    for (at, plan) in plans.into_iter().enumerate() {
        let asks = asks && at + 1 == last;
        let key = of.key(format_args!("proposal/{}", plan.id));
        let changes = version((plan.revision, plan.complete, running, asks));
        let (of, said) = (of.clone(), plan.text.clone());
        let piece = Piece::new(key, changes, move |_, _| {
            plans::proposed(&of, &plan, running, asks).into_any_element()
        });
        let piece = piece.says(move |cx| vec![plans::said(&said, cx)]);
        pieces.push(piece.slides());
    }
    for receipt in receipts {
        let form = elicitation_form(&asker, &receipt, cx);
        let changes = version((form.read(cx).changes(), receipt.revision, running));
        let key = of.key(format_args!("elicitation/{}", receipt.id));
        pieces.push(Piece::new(key, changes, move |window, cx| {
            elicitation::draw(&form, window, cx).into_any_element()
        }));
    }
    pieces
}

/// Whether the reply `of` is about offers to implement its plan now.
pub fn offers_plan(of: &Of, cx: &App) -> bool {
    plans::is_implementable(of, cx)
}

/// A question of a reply, or its request about a plan, whatever became of it.
fn question(of: &Of, asker: &Asker, request: Question, cx: &mut App) -> Piece {
    let (changes, plan) = match &request.plan_approval {
        Some(approval) => {
            let decision = decision(asker, &request, cx);
            let shows = plans::shows(asker, &request, &decision, cx);
            let plan = approval.text.clone().filter(|_| shows);
            (decision.read(cx).changes(), plan)
        }
        None if is_open(&request) => (form_of(asker, &request, cx).read(cx).changes(), None),
        None => (0, None),
    };
    // One its user answers here has fields, which know where they lie.
    let has_fields = request.plan_approval.is_none() && is_open(&request);
    let state = (request.revision, &*request.status, asker.running);
    let changes = version((state, changes));
    let key = of.key(format_args!("question/{}", request.id));
    let asker = asker.clone();
    let draw = move |window: &mut Window, cx: &mut App| {
        ask(&asker, &request, window, cx).into_any_element()
    };
    let piece = Piece::new(key, changes, draw).says(move |cx| {
        let plan = plan.iter().map(|plan| plans::said(plan, cx));
        plan.collect()
    });
    match has_fields {
        true => piece,
        false => piece.slides(),
    }
}

/// The card of a question, or of a request about a plan, for whoever shows one elsewhere than under a
/// reply.
pub fn ask(asker: &Asker, request: &Question, window: &mut Window, cx: &mut App) -> El {
    if let Some(approval) = &request.plan_approval {
        let decision = decision(asker, request, cx);
        return plans::approval(asker, request, approval, &decision, cx);
    }
    match is_open(request) {
        true => {
            let form = form_of(asker, request, cx);
            card::draw(asker, request, &form, window, cx)
        }
        false => card::over(request, None),
    }
}

/// Whether nobody answered `request` yet, as far as its reply told.
fn is_open(request: &Question) -> bool {
    request.status == "pending"
}

/// The card of what an MCP server asks for, as `ask` is of a question.
pub fn elicit(asker: &Asker, receipt: &Elicitation, window: &mut Window, cx: &mut App) -> El {
    let form = elicitation_form(asker, receipt, cx);
    elicitation::draw(&form, window, cx)
}

/// What waits for its user in a chat, which the message box answers too.
pub struct Waiting {
    /// Its agent does nothing until then.
    pub blocks: bool,
    what: Waits,
}

#[derive(Clone)]
enum Waits {
    Answer(Live),
    Plan(Asker, SharedString, Entity<Decision>),
}

/// What the running reply of the chat `id` waits for, the latest of it.
pub fn waiting(chat: &Entity<Chat>, id: &SharedString, cx: &mut App) -> Option<Waiting> {
    let message = chat.read(cx).running()?;
    let of = Of {
        chat: chat.clone(),
        chat_id: id.clone(),
        message: message.id.clone(),
        last: true,
        read_only: false,
    };
    let (asker, requests) = (Asker::of(&of, message, cx), message.questions.clone());
    let waits = |request: &&Question| asker.is_waited_for(request);
    let request = requests.iter().rev().find(waits)?;
    let blocks = request.nonblocking != Some(true);
    let what = match &request.plan_approval {
        Some(_) => {
            let decision = decision(&asker, request, cx);
            if decision.read(cx).is_sent() {
                return None;
            }
            Waits::Plan(asker, request.id.clone(), decision)
        }
        None => {
            let form = form_of(&asker, request, cx);
            if form.read(cx).sent().is_some() {
                return None;
            }
            let request = Rc::new(request.clone());
            Waits::Answer(Live {
                asker,
                request,
                form,
            })
        }
    };
    Some(Waiting { blocks, what })
}

impl Waiting {
    /// The request it is.
    pub fn id(&self) -> &SharedString {
        match &self.what {
            Waits::Answer(live) => &live.request.id,
            Waits::Plan(_, request, _) => request,
        }
    }

    /// Hears of everything that changes with it.
    pub fn hears<V: 'static>(
        &self,
        cx: &mut Context<V>,
        heard: impl Fn(&mut V, &mut Context<V>) + 'static,
    ) -> Subscription {
        match &self.what {
            Waits::Answer(live) => cx.observe(&live.form, move |own, _, cx| heard(own, cx)),
            Waits::Plan(_, _, decision) => cx.observe(decision, move |own, _, cx| heard(own, cx)),
        }
    }

    /// Whether an answer is on its way.
    pub fn is_sending(&self, cx: &App) -> bool {
        match &self.what {
            Waits::Answer(live) => live.form.read(cx).busy,
            Waits::Plan(_, _, decision) => decision.read(cx).is_busy(),
        }
    }

    /// Whether one arrived, which the reply has yet to say.
    pub fn is_sent(&self, cx: &App) -> bool {
        match &self.what {
            Waits::Answer(live) => live.form.read(cx).sent().is_some(),
            Waits::Plan(_, _, decision) => decision.read(cx).is_sent(),
        }
    }

    pub fn is_plan(&self) -> bool {
        matches!(self.what, Waits::Plan(..))
    }

    /// Whether the user writes what should change of the plan.
    pub fn is_changing(&self, cx: &App) -> bool {
        match &self.what {
            Waits::Plan(_, _, decision) => decision.read(cx).is_changing(),
            Waits::Answer(_) => false,
        }
    }

    pub fn stop_changing(&self, cx: &mut App) {
        if let Waits::Plan(_, _, decision) = &self.what {
            decision.update(cx, |decision, cx| decision.change(false, cx));
        }
    }

    /// Presses the option with the number `digit`, from 1 on, of the question that is next: false where
    /// there is none.
    pub fn digit(&self, digit: usize, window: &mut Window, cx: &mut App) -> bool {
        let Waits::Answer(live) = &self.what else {
            return false;
        };
        let at = live.form.read(cx).at;
        let options = live
            .request
            .questions
            .get(at)
            .map_or(0, |own| own.options.len());
        let there = self.blocks && (1..=options).contains(&digit);
        if there {
            live.press(at, digit - 1, window, cx);
        }
        there
    }

    /// What Enter does in the message box with nothing in it: it sends the answers, or goes on to the
    /// first question without one. False where it means nothing here.
    pub fn enter(&self, cx: &mut App) -> bool {
        match &self.what {
            Waits::Answer(live) => {
                let begun = live.form.read(cx).begun.clone();
                if begun.answers_all(&live.request) {
                    live.send(cx);
                    return true;
                }
                live.form.update(cx, |form, cx| {
                    form.goes_on(&live.request);
                    form.changed(cx);
                });
                self.blocks
            }
            Waits::Plan(..) if !self.is_changing(cx) => false,
            Waits::Plan(..) => {
                self.says("", cx);
                true
            }
        }
    }

    /// Answers with `words` written in the message box: they answer what has no answer yet, stand beside
    /// the one the user is at, or say what should change of a plan.
    pub fn says(&self, words: &str, cx: &mut App) {
        match &self.what {
            Waits::Answer(live) => live.form.update(cx, |form, cx| {
                let answer = form.begun.with(&live.request, form.at, words.trim());
                form.send(&live.asker, answer, cx);
            }),
            Waits::Plan(asker, request, decision) => decision.update(cx, |decision, cx| {
                decision.send_back(asker, request, words, cx);
            }),
        }
    }
}

/// How far the user is with `request`.
fn form_of(asker: &Asker, request: &Question, cx: &mut App) -> Entity<QuestionForm> {
    let scope = name("question", &request.id);
    recall(&asker.chat, scope, cx, |_| QuestionForm::default())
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
