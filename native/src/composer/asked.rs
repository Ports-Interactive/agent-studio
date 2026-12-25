//! What a running reply waits for, answered from the message box (`questions::waiting`): the words written
//! there answer it, or say what should change of its plan, a digit presses an option, and Enter in the
//! empty box sends what was chosen.
use super::{drafts::saved::Key, view::Composer};
use crate::{
    look,
    model::Chat,
    questions::{self, Waiting},
};
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Window};
use std::rc::Rc;

/// What its chat waits for.
pub(super) struct Asks {
    waiting: Rc<Waiting>,
    _heard: Subscription,
}

/// Words on their way as an answer, which stay in the box until they arrived.
pub(super) struct Answering {
    waiting: Rc<Waiting>,
    /// Whose draft they are.
    key: Key,
    said: SharedString,
    _heard: Subscription,
}

impl Composer {
    /// Has what `chat` waits for now. Called with everything the chat says, most of which is not about
    /// that.
    pub(super) fn read_asked(&mut self, chat: Option<&Entity<Chat>>, cx: &mut Context<Self>) {
        let asks = |chat: &&Entity<Chat>| {
            let running = chat.read(cx).running();
            running.is_some_and(|reply| !reply.questions.is_empty())
        };
        let id = self.standing.as_ref().filter(|own| !own.read_only);
        let id = id.and_then(|own| own.chat.clone());
        let asked = chat.filter(asks).zip(id);
        let asked = asked.and_then(|(chat, id)| questions::waiting(chat, &id, cx));
        let held = self.asks.as_ref().map(|own| own.waiting.id());
        if held == asked.as_ref().map(Waiting::id) {
            return;
        }
        self.asks = asked.map(|waiting| Asks {
            _heard: waiting.hears(cx, |_, cx| cx.notify()),
            waiting: Rc::new(waiting),
        });
        cx.notify();
    }

    /// What its reply waits for, whether or not that stops it.
    fn asked(&self, cx: &App) -> Option<Rc<Waiting>> {
        let waiting = &self.asks.as_ref()?.waiting;
        (!waiting.is_sent(cx)).then(|| waiting.clone())
    }

    /// What its reply does nothing without.
    pub(super) fn blocked(&self, cx: &App) -> Option<Rc<Waiting>> {
        self.asked(cx).filter(|waiting| waiting.blocks)
    }

    /// Whether what is written answers its reply: a command stays one.
    pub(super) fn answers(&self, cx: &App) -> bool {
        let text = &self.content.text;
        !text.trim().is_empty()
            && self.blocked(cx).is_some()
            && !self.assist.read(cx).names_command(text)
    }

    /// Whether an answer is on its way.
    pub(super) fn is_answering(&self) -> bool {
        self.answering.is_some()
    }

    /// Answers with what is written.
    pub(super) fn answer(&mut self, cx: &mut Context<Self>) {
        let (Some(waiting), Some(key)) = (self.blocked(cx), self.key.clone()) else {
            return;
        };
        if self.is_answering() || waiting.is_sending(cx) {
            return;
        }
        let said = SharedString::from(self.content.text.trim().to_owned());
        self.answering = Some(Answering {
            _heard: waiting.hears(cx, Self::answered),
            waiting: waiting.clone(),
            key,
            said: said.clone(),
        });
        waiting.says(&said, cx);
        cx.notify();
    }

    /// The answer arrived, or stays where it was written with why it did not in the reply's card.
    fn answered(&mut self, cx: &mut Context<Self>) {
        if self
            .answering
            .as_ref()
            .is_none_or(|own| own.waiting.is_sending(cx))
        {
            return;
        }
        cx.notify();
        let Some(own) = self.answering.take().filter(|own| own.waiting.is_sent(cx)) else {
            return;
        };
        self.drafts.update(cx, |drafts, cx| {
            let mut content = drafts.content(&own.key);
            // What was written since stays, and images wait for a message.
            if content.text.trim() == &*own.said {
                content.text = SharedString::default();
                content.mentions.clear();
                content.stale.clear();
                drafts.replace(&own.key, content, cx);
            }
        });
    }

    fn is_blank(&self) -> bool {
        self.content.text.is_empty() && self.content.images.is_empty() && self.reading == 0
    }

    /// Enter in the empty box: sends the answers that were chosen, or goes on to the first question
    /// without one.
    pub(super) fn answers_chosen(&self, cx: &mut Context<Self>) -> bool {
        self.is_blank() && self.asked(cx).is_some_and(|waiting| waiting.enter(cx))
    }

    /// Presses the option a digit in the empty box stands for, where its user has it so.
    pub(super) fn presses_option(
        &self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let digit = key
            .parse::<usize>()
            .ok()
            .filter(|digit| (1..=9).contains(digit));
        let Some(digit) = digit.filter(|_| self.is_blank() && look::acts(cx).digits) else {
            return false;
        };
        self.asked(cx)
            .is_some_and(|waiting| waiting.digit(digit, window, cx))
    }
}
