//! What the window recalls of each chat it showed (src/lib/chat-recall.ts): where its reader was, and
//! what they opened in it, so that a chat shown again looks as it was left. It lives with the app,
//! so a window built again has it too, and goes with its chat; nothing of it is ever saved.
use super::column::{Handle, Place};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString};
use std::collections::{HashMap, HashSet};

/// How often something of a chat changed that is none of its messages.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub struct Changes {
    /// As its reader opened or closed it.
    pub opened: u64,
    /// By itself.
    pub came: u64,
}

/// A chat as its reader saw it last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The last of its replies that had ended by then, and the message that was answered with it.
    pub ended: Option<SharedString>,
    pub asked: Option<SharedString>,
}

#[derive(Default)]
struct Recall {
    place: Option<Place>,
    /// What its reader saw of it last.
    seen: Option<Seen>,
    /// What is open, by its piece's name.
    open: HashSet<SharedString>,
    changes: Changes,
}

#[derive(Default)]
pub struct Recalls {
    chats: HashMap<SharedString, Recall>,
    /// The chat a window shows now, whose place moves with its reader.
    shown: Option<(SharedString, Handle)>,
}

#[derive(Clone)]
struct Kept(Entity<Recalls>);

impl Global for Kept {}

impl Recalls {
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(Kept(recalls)) = cx.try_global::<Kept>() {
            return recalls.clone();
        }
        let recalls = cx.new(|_| Self::default());
        cx.set_global(Kept(recalls.clone()));
        recalls
    }

    /// Where the reader of `chat` was, unless that is its end.
    pub fn place(&self, chat: &str) -> Option<Place> {
        match &self.shown {
            Some((shown, handle)) if shown == chat => handle.with(|column| column.place()),
            _ => self.chats.get(chat)?.place.clone(),
        }
    }

    /// What the reader of `chat` saw of it last, if they did in this window.
    pub fn seen(&self, chat: &str) -> Option<Seen> {
        self.chats.get(chat)?.seen.clone()
    }

    /// The reader of `chat` sees it so now.
    pub fn sees(&mut self, chat: &SharedString, seen: Seen) {
        self.chats.entry(chat.clone()).or_default().seen = Some(seen);
    }

    /// `chat` shows in the column `handle` from now on, and the one before keeps its place.
    pub fn show(&mut self, chat: Option<(SharedString, Handle)>) {
        if let Some((left, handle)) = std::mem::replace(&mut self.shown, chat) {
            let place = handle.with(|column| column.place());
            self.chats.entry(left).or_default().place = place;
        }
    }

    /// `chat` shows from where its message `message` begins as it is next opened, or at once where the
    /// window holds it.
    pub fn leads(&mut self, chat: &SharedString, message: &SharedString, cx: &mut Context<Self>) {
        let place = Place::start_of(message.clone());
        match &self.shown {
            Some((shown, handle)) if shown == chat => handle.with(|column| column.go_back(place)),
            _ => self.chats.entry(chat.clone()).or_default().place = Some(place),
        }
        cx.notify();
    }

    /// `chat` shows its end when it is next opened.
    pub fn forget_place(&mut self, chat: &str) {
        if let Some(recall) = self.chats.get_mut(chat) {
            recall.place = None;
        }
    }

    /// Lets go of chats that are gone, and of their sub-agents, whose conversations are named after them
    /// (`Within::id`).
    pub fn forget(&mut self, chats: &[SharedString]) {
        let is_gone = |own: &SharedString| {
            let of = own.split_once('/').map_or(own.as_ref(), |(of, _)| of);
            chats.iter().any(|chat| chat == of)
        };
        self.chats.retain(|chat, _| !is_gone(chat));
        self.shown.take_if(|(chat, _)| is_gone(chat));
    }

    /// Whether the window shows `chat` now, whose place moves with its reader.
    pub fn shows(&self, chat: &str) -> bool {
        self.shown.as_ref().is_some_and(|(shown, _)| shown == chat)
    }

    /// Something of `chat` came or went by itself though none of its messages changed.
    pub fn changed(&mut self, chat: &SharedString, cx: &mut Context<Self>) {
        let recall = self.chats.entry(chat.clone()).or_default();
        recall.changes.came += 1;
        cx.notify();
    }

    /// How often what is open in `chat` changed, and what comes and goes in it.
    pub fn changes(&self, chat: &str) -> Changes {
        let recall = self.chats.get(chat);
        recall.map_or(Changes::default(), |recall| recall.changes)
    }
}

/// Whether the reader left what `key` names in `chat` open.
pub fn is_open(chat: &str, key: &str, cx: &mut App) -> bool {
    let recalls = Recalls::of(cx);
    let recall = recalls.read(cx).chats.get(chat);
    recall.is_some_and(|recall| recall.open.contains(key))
}

/// Keeps that its reader has what `key` names in `chat` another way than it begins, `or` that they do no longer, for
/// what draws itself so: nothing opens or closes by it. `is_open` tells.
pub fn leaves(chat: &SharedString, key: &SharedString, so: bool, cx: &mut App) {
    let recalls = Recalls::of(cx);
    recalls.update(cx, |recalls, _| {
        let recall = recalls.chats.entry(chat.clone()).or_default();
        match so {
            true => recall.open.insert(key.clone()),
            false => recall.open.remove(key),
        };
    });
}

pub fn set_open(chat: &SharedString, key: &SharedString, open: bool, cx: &mut App) {
    let recalls = Recalls::of(cx);
    recalls.update(cx, |recalls, cx| {
        let recall = recalls.chats.entry(chat.clone()).or_default();
        let changed = match open {
            true => recall.open.insert(key.clone()),
            false => recall.open.remove(key),
        };
        if changed {
            recall.changes.opened += 1;
            cx.notify();
        }
    });
}
