//! What the chats of runs said that the window does not hold: a step names the reply it hands on, and of
//! a chat that is not held whole the lists know only the newest message. Each such chat is read once,
//! one after another as something shows it, and only what is shown of it is kept.
use crate::model::{Chat, HasModel, Message, Role, chat::Reading};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Subscription};
use std::{cell::RefCell, collections::HashMap};

/// What something shows of a chat.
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
type Named = (SharedString, Part);

struct Said {
    /// None where the chat holds no such message, or could not be read.
    text: Option<SharedString>,
    /// When the chat had last changed as it was read.
    updated: SharedString,
}

#[derive(Default)]
pub struct Replies {
    known: HashMap<Named, Said>,
    waiting: Vec<Named>,
    reading: Option<(Entity<Chat>, Subscription)>,
    /// Counts what came.
    came: u64,
}

struct Shared(Entity<Replies>);

impl Global for Shared {}

thread_local! {
    /// What was asked for and is not known, until someone fetches it.
    static WANTED: RefCell<Vec<Named>> = const { RefCell::new(Vec::new()) };
}

/// What the window read of the chats of runs, which tells as more of it comes.
pub fn replies(cx: &mut App) -> Entity<Replies> {
    if !cx.has_global::<Shared>() {
        let replies = cx.new(|_| Replies::default());
        cx.set_global(Shared(replies));
    }
    cx.global::<Shared>().0.clone()
}

/// A number that changes as more of them comes.
pub fn came(cx: &App) -> u64 {
    cx.try_global::<Shared>()
        .map_or(0, |shared| shared.0.read(cx).came)
}

/// What `part` of the chat `chat` says. One the window does not hold is asked for, and read once
/// someone fetches what was (`fetch`).
pub fn said(chat: &str, part: Part, cx: &App) -> Option<String> {
    let workspace = cx.model().workspace.read(cx);
    if let Some(held) = workspace.held(chat) {
        let held = held.read(cx);
        if let Some(message) = part.of(&held.messages) {
            return Some(message.text());
        }
        if held.reading == Reading::Whole {
            return None;
        }
    }
    let row = workspace.row(chat)?;
    if let Some(last) = row.last()
        && matches!(&part, Part::Reply(id) if last.id == *id)
    {
        return Some(last.text());
    }
    let named = (row.id.clone(), part);
    let replies = cx.try_global::<Shared>().map(|shared| shared.0.read(cx));
    let known = replies.and_then(|replies| replies.known.get(&named));
    if known.is_none_or(|known| known.updated != row.updated_at) {
        WANTED.with_borrow_mut(|wanted| wanted.push(named));
    }
    known?.text.as_ref().map(ToString::to_string)
}

/// Reads what was asked for and nothing knows yet.
pub fn fetch(cx: &mut App) {
    let wanted = WANTED.take();
    if !wanted.is_empty() {
        replies(cx).update(cx, |replies, cx| replies.look_up(wanted, cx));
    }
}

impl Replies {
    fn look_up(&mut self, wanted: Vec<Named>, cx: &mut Context<Self>) {
        for named in wanted {
            if !self.waiting.contains(&named) {
                self.waiting.push(named);
            }
        }
        if self.reading.is_none() {
            self.read_next(cx);
        }
    }

    fn read_next(&mut self, cx: &mut Context<Self>) {
        while let Some((id, _)) = self.waiting.first() {
            let id = id.clone();
            let workspace = cx.model().workspace.clone();
            let Some(chat) = workspace.update(cx, |workspace, cx| workspace.hold(&id, cx)) else {
                self.waiting.retain(|(chat, _)| *chat != id);
                continue;
            };
            let hears = cx.observe(&chat, |replies, chat, cx| replies.take(&chat, cx));
            self.reading = Some((chat, hears));
            return;
        }
    }

    /// Keeps what was wanted of the chat being read, once that was.
    fn take(&mut self, chat: &Entity<Chat>, cx: &mut Context<Self>) {
        let chat = chat.read(cx);
        if chat.reading == Reading::Reading {
            return;
        }
        let (own, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(id, _)| *id == chat.id);
        self.waiting = others;
        for (id, part) in own {
            let said = Said {
                text: part.of(&chat.messages).map(|message| message.text().into()),
                updated: chat.updated_at.clone(),
            };
            self.known.insert((id, part), said);
        }
        self.came += 1;
        self.reading = None;
        self.read_next(cx);
        cx.notify();
    }
}
