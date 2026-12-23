//! How far the user is with the questions of one request, which outlives the card that shows them
//! (card.rs) while its chat is left: what they chose and wrote, the question they are on, and
//! whether their answer went.
use super::{Asker, answers::Begun};
use crate::model::{Question, QuestionAnswer, QuestionItem};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, Focusable, SharedString,
    Subscription, Window,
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
pub struct QuestionForm {
    pub(super) begun: Begun,
    /// The question shown, by its place.
    pub(super) step: usize,
    fields: HashMap<SharedString, Written>,
    /// Has the keyboard once another question is gone to.
    pub(super) heading: FocusHandle,
    pub(super) busy: bool,
    sent: bool,
    pub(super) error: SharedString,
    /// The questions that can no longer be answered are folded away.
    pub(super) folded: bool,
    changes: u64,
}

impl QuestionForm {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            begun: Begun::default(),
            step: 0,
            fields: HashMap::new(),
            heading: cx.focus_handle(),
            busy: false,
            sent: false,
            error: SharedString::default(),
            folded: false,
            changes: 0,
        }
    }

    /// Whether its answer went, which hides the card until the request says so itself.
    pub fn is_sent(&self) -> bool {
        self.sent
    }

    /// A number that changes with what the card shows.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.changes += 1;
        cx.notify();
    }

    /// Where the user's own words for `question` are written.
    pub(super) fn field(
        &mut self,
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
        let heard = cx.subscribe_in(&input, window, move |form, input, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                form.begun.write(&of, input.read(cx).value());
                form.changed(cx);
            }
        });
        let written = Written {
            input: input.clone(),
            window: here,
            _heard: heard,
        };
        self.fields.insert(question.id.clone(), written);
        input
    }

    /// Whether words are typed for `question` now.
    pub(super) fn is_written(&self, question: &QuestionItem, window: &Window, cx: &App) -> bool {
        let written = self.fields.get(&question.id);
        written.is_some_and(|written| written.input.focus_handle(cx).is_focused(window))
    }

    pub(super) fn choose(
        &mut self,
        question: &QuestionItem,
        label: &SharedString,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begun.choose(question, label, on);
        if !question.multi_select
            && let Some(written) = self.fields.get(&question.id)
        {
            let input = written.input.clone();
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.changed(cx);
    }

    /// Goes to the question at `to`, whose text then has the keyboard.
    pub(super) fn go(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.step = to;
        self.heading.focus(window, cx);
        self.changed(cx);
    }

    /// What Enter and the main button do: the next question, or all the answers sent.
    pub(super) fn go_on(
        &mut self,
        asker: &Asker,
        request: &Question,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.step + 1 < request.questions.len() {
            self.go(self.step + 1, window, cx);
        } else if self.begun.answers_all(request) {
            let answer = self.begun.answer(request);
            self.send(asker, answer, cx);
        }
    }

    pub(super) fn send(&mut self, asker: &Asker, answer: QuestionAnswer, cx: &mut Context<Self>) {
        if self.busy || self.sent {
            return;
        }
        self.busy = true;
        self.error = SharedString::default();
        self.changed(cx);
        let sent = asker.deliver(answer, cx);
        cx.spawn(async move |form, cx| {
            let sent = sent.await;
            let _ = form.update(cx, |form, cx| {
                form.busy = false;
                match sent {
                    Ok(()) => {
                        form.sent = true;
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
