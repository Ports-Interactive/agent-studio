//! What the chats of a run said that the window does not hold: an entry names the reply it stands for,
//! and of a chat that is not held whole the lists know only the newest message. Each such chat is read
//! once, one after another as their entries come into view, and only what the history shows of it is
//! kept.
use super::History;
use crate::model::{Chat, HasModel, Message, Role, chat::Reading};
use gpui_kit::{App, Context, Entity, SharedString, Subscription};
use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

/// What an entry shows of a chat.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The answer of a reply, by its id.
    Reply(SharedString),
    /// What a workflow asked of the chat first.
    Task,
}

impl Part {
    fn of<'a>(&self, messages: &'a [Message]) -> Option<&'a Message> {
        messages.iter().find(|message| match self {
            Self::Reply(id) => message.id == *id,
            Self::Task => {
                message.role == Role::User && message.sent_by.as_deref() == Some("workflow")
            }
        })
    }
}

/// A part of a chat, by the chat's id.
pub type Named = (SharedString, Part);

struct Said {
    /// None where the chat holds no such message, or could not be read.
    text: Option<SharedString>,
    /// When the chat had last changed as it was read.
    updated: SharedString,
}

#[derive(Default)]
pub struct Texts {
    known: HashMap<Named, Said>,
    /// What is read next, each with the opened entry that shows it, if one does.
    waiting: Vec<(Named, Option<SharedString>)>,
    reading: Option<(Entity<Chat>, Subscription)>,
    /// Counts what came for entries that are closed, whose rows it changes by itself.
    pub came: u64,
    /// Counts what came for each entry that was open.
    pub arrived: HashMap<SharedString, u64>,
}

/// What is known of a part of a chat now.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Text(String),
    /// It is read first.
    Soon,
    None,
}

/// Reads what entries show, and notes what has to be read for them first.
pub struct Reader<'a> {
    texts: &'a Texts,
    wants: RefCell<Vec<Named>>,
    pub cx: &'a App,
}

impl<'a> Reader<'a> {
    pub fn new(texts: &'a Texts, cx: &'a App) -> Self {
        Self {
            texts,
            wants: RefCell::default(),
            cx,
        }
    }

    /// What has to be read for what was asked of it.
    pub fn wants(self) -> Vec<Named> {
        self.wants.into_inner()
    }

    pub fn text(&self, chat: &str, part: Part) -> Answer {
        let workspace = self.cx.model().workspace.read(self.cx);
        if let Some(held) = workspace.held(chat) {
            let held = held.read(self.cx);
            if let Some(message) = part.of(&held.messages) {
                return Answer::Text(message.text());
            }
            if held.reading == Reading::Whole {
                return Answer::None;
            }
        }
        let Some(row) = workspace.row(chat) else {
            return Answer::None;
        };
        if let Some(last) = row.last()
            && matches!(&part, Part::Reply(id) if last.id == *id)
        {
            return Answer::Text(last.text());
        }
        let named = (row.id.clone(), part);
        let known = self.texts.known.get(&named);
        if known.is_none_or(|known| known.updated != row.updated_at) {
            self.wants.borrow_mut().push(named);
        }
        match known {
            None => Answer::Soon,
            Some(Said { text: None, .. }) => Answer::None,
            Some(Said {
                text: Some(text), ..
            }) => Answer::Text(text.to_string()),
        }
    }

    /// A number that changes with a part of a chat, without writing its text out.
    pub fn mark(&self, chat: &str, part: Part) -> u64 {
        let workspace = self.cx.model().workspace.read(self.cx);
        let mut made = DefaultHasher::new();
        let long = |message: &Message| -> usize { message.answers().map(str::len).sum() };
        let held = workspace.held(chat);
        if let Some(held) = &held {
            let held = held.read(self.cx);
            (held.reading == Reading::Whole).hash(&mut made);
            part.of(&held.messages).map(long).hash(&mut made);
        }
        if let Some(row) = workspace.row(chat) {
            row.updated_at.hash(&mut made);
            row.last()
                .map(|last| (&last.id, long(last)))
                .hash(&mut made);
            let known = self.texts.known.get(&(row.id.clone(), part));
            let known = known.map(|known| (&known.updated, known.text.as_ref().map(|it| it.len())));
            known.hash(&mut made);
        }
        made.finish()
    }
}

impl History {
    /// Reads what an entry needs and nothing knows yet, after what waits already. The one that is
    /// `opened` shows it where its reader is.
    pub(super) fn look_up(
        &mut self,
        wants: Vec<Named>,
        opened: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) {
        for named in wants {
            let waiting = &mut self.texts.waiting;
            match waiting.iter_mut().find(|(known, _)| *known == named) {
                Some((_, known)) => *known = opened.cloned().or(known.take()),
                None => waiting.push((named, opened.cloned())),
            }
        }
        if self.texts.reading.is_none() {
            self.read_next(cx);
        }
    }

    fn read_next(&mut self, cx: &mut Context<Self>) {
        while let Some(((id, _), _)) = self.texts.waiting.first() {
            let id = id.clone();
            let workspace = cx.model().workspace.clone();
            let Some(chat) = workspace.update(cx, |workspace, cx| workspace.hold(&id, cx)) else {
                self.texts.waiting.retain(|((chat, _), _)| *chat != id);
                continue;
            };
            let hears = cx.observe(&chat, |history, chat, cx| history.take_texts(&chat, cx));
            self.texts.reading = Some((chat, hears));
            return;
        }
    }

    /// Keeps what was wanted of the chat being read, once that was.
    fn take_texts(&mut self, chat: &Entity<Chat>, cx: &mut Context<Self>) {
        let chat = chat.read(cx);
        if chat.reading == Reading::Reading {
            return;
        }
        let texts = &mut self.texts;
        let (own, others): (Vec<_>, Vec<_>) = std::mem::take(&mut texts.waiting)
            .into_iter()
            .partition(|((id, _), _)| *id == chat.id);
        texts.waiting = others;
        for ((id, part), opened) in own {
            let said = Said {
                text: part.of(&chat.messages).map(|message| message.text().into()),
                updated: chat.updated_at.clone(),
            };
            texts.known.insert((id, part), said);
            match opened {
                Some(entry) => *texts.arrived.entry(entry).or_default() += 1,
                None => texts.came += 1,
            }
        }
        texts.reading = None;
        self.read_next(cx);
        cx.notify();
    }
}
