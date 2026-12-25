//! How far the user is with the questions of one request, which outlives the card that shows them
//! (card.rs) while its chat is left: what they chose and wrote, the question the numbers choose in, and
//! whether their answer went.
use super::{Asker, answers::Begun};
use crate::model::{Question, QuestionAnswer, QuestionItem};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Context, Entity, SharedString, Subscription, Window,
    base::input::{InputEvent, TextareaState},
};
use std::collections::HashMap;

/// Where the user's own words for a question are written, in the window that shows it.
struct Written {
    input: Entity<TextareaState>,
    window: AnyWindowHandle,
    _heard: Subscription,
}

/// How far the user is with a request, which outlives the card while its chat is left.
#[derive(Default)]
pub struct QuestionForm {
    pub(super) begun: Begun,
    /// The question the numbers choose in, by its place.
    pub(super) at: usize,
    fields: HashMap<SharedString, Written>,
    pub(super) busy: bool,
    /// What went, which shows until the request says so itself.
    sent: Option<QuestionAnswer>,
    pub(super) error: SharedString,
    changes: u64,
}

impl QuestionForm {
    pub(super) fn sent(&self) -> Option<&QuestionAnswer> {
        self.sent.as_ref()
    }

    /// A number that changes with what the card shows.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        cx.notify();
    }

    /// Where the user's own words for `question`, which is at `at`, are written.
    pub(super) fn field(
        &mut self,
        at: usize,
        question: &QuestionItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextareaState> {
        let here = window.window_handle();
        if let Some(written) = self.fields.get(&question.id)
            && written.window == here
        {
            return written.input.clone();
        }
        let begun = self.begun.own(&question.id);
        let input = cx.new(|cx| TextareaState::new(window, cx).default_value(begun));
        let of = question.clone();
        let heard = cx.subscribe_in(
            &input,
            window,
            move |form, input, event, _, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value();
                    if form.begun.own(&of.id) != text {
                        form.begun.write(&of, text);
                        form.at = at;
                        form.changed(cx);
                    }
                }
                InputEvent::Focus if form.at != at => {
                    form.at = at;
                    form.changed(cx);
                }
                _ => {}
            },
        );
        let written = Written {
            input: input.clone(),
            window: here,
            _heard: heard,
        };
        self.fields.insert(question.id.clone(), written);
        input
    }

    /// Chooses the option `label` of the question at `at`, or lets go of it, and goes on to the first
    /// question without an answer where one answer was asked for.
    pub(super) fn choose(
        &mut self,
        request: &Question,
        at: usize,
        label: &SharedString,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(question) = request.questions.get(at).filter(|_| !self.busy) else {
            return;
        };
        self.begun.choose(question, label, on);
        self.at = at;
        if !question.multi_select {
            if let Some(written) = self.fields.get(&question.id) {
                let input = written.input.clone();
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.goes_on(request);
        }
        self.changed(cx);
    }

    /// The numbers choose in the first question without an answer.
    pub(super) fn goes_on(&mut self, request: &Question) {
        let open = request
            .questions
            .iter()
            .position(|own| !self.begun.answers(own));
        self.at = open.unwrap_or(self.at);
    }

    pub(super) fn send(&mut self, asker: &Asker, answer: QuestionAnswer, cx: &mut Context<Self>) {
        if self.busy || self.sent.is_some() {
            return;
        }
        self.busy = true;
        self.error = SharedString::default();
        self.changed(cx);
        let sent = asker.deliver(answer.clone(), cx);
        cx.spawn(async move |form, cx| {
            let sent = sent.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match sent {
                    Ok(()) => {
                        form.sent = Some(answer);
                        form.begun = Begun::default();
                        form.fields.clear();
                    }
                    Err(error) => form.error = error.into(),
                }
                form.changed(cx);
            });
        })
        .detach();
    }
}
