//! The device that typed a message and the computer that sends it are independent.
//! Compute the work from durable state. A relay delta or restart can be the first
//! time we see a message for a reply that has already finished.
use crate::{Chat, Fleet, Input, Properties, Queued, Role, Status, Store, timestamp};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueueOwner<'a> {
    All,
    Origin(&'a str),
    None,
}

impl<'a> QueueOwner<'a> {
    pub fn for_chat(
        fleet: &Fleet,
        chat: &Chat,
        installation: &'a str,
        desktop: bool,
        shared_queues: impl FnOnce(&str) -> Option<bool>,
    ) -> Self {
        if installation.is_empty() {
            return Self::None;
        }
        let host = chat
            .settings
            .connection_id
            .as_deref()
            .and_then(|id| fleet.connection(id))
            .map(|conn| fleet.host_of(&conn.environment_id))
            .or_else(|| chat.location.as_ref().map(|l| fleet.host_of(l.target())));
        match host {
            Some(id) if desktop && installation == id => Self::All,
            Some(id) if shared_queues(id) == Some(false) => Self::Origin(installation),
            None if desktop => Self::Origin(installation),
            _ => Self::None,
        }
    }

    pub fn sends(self, item: &Queued) -> bool {
        !item.flag("held")
            && match self {
                Self::All => true,
                Self::Origin(device) => device == item.from,
                Self::None => false,
            }
    }
}

impl Queued {
    pub fn mentions_fit(&self, chat: &Chat) -> bool {
        self.list("mentions").is_empty()
            || self.get("mentionConnectionId").as_str() == chat.settings.connection_id.as_deref()
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct QueueActions {
    pub load: Vec<String>,
    pub hold: HashSet<String>,
    /// At most one item for each ready chat, in the order it was written.
    pub send: Vec<(String, String)>,
    pub takeover: Vec<(String, String)>,
}

impl Store {
    /// The UI supplies wall time. Make the next local item strictly later
    /// than its predecessors even after a clock correction or a sync.
    pub fn queue_input(
        &mut self,
        id: &str,
        mut input: Input,
        device: &str,
        now: u64,
    ) -> Result<String, String> {
        let at = self
            .queue(id)
            .filter_map(|q| timestamp(&q.at))
            .max()
            .map_or(now, |t| now.max(t.saturating_add(1)));
        input.text = input.text.trim().to_owned();
        self.enqueue(id, input, device, at)
    }

    /// Inspect only the queued chats. A light projection does not have
    /// authority over the outcome, even if the last block looks complete.
    pub fn queue_actions<'a>(
        &self,
        mut owner: impl FnMut(&Chat) -> QueueOwner<'a>,
    ) -> QueueActions {
        let mut actions = QueueActions::default();
        let mut chats = HashMap::new();
        for item in self
            .meta
            .queued_messages
            .iter()
            .flatten()
            .filter(|q| !q.flag("held"))
        {
            let id = item.conversation_id.as_str();
            let Some(chat) = self.get(id) else { continue };
            let (computer, open) = chats.entry(id).or_insert_with(|| (owner(chat), Vec::new()));
            if computer.sends(item) {
                open.push(item);
            }
        }
        for (id, open) in chats
            .into_iter()
            .filter_map(|(id, (_, open))| (!open.is_empty()).then_some((id, open)))
        {
            let chat = self.get(id).expect("queued conversation");
            if self.is_light(id) {
                actions.load.push(id.to_owned());
                continue;
            }
            if chat.running().is_some() {
                if chat.waiting_turn().is_some()
                    && let Some(item) = open.iter().min_by_key(|item| (&item.at, &item.id))
                    && item.mentions_fit(chat)
                {
                    actions.takeover.push((id.to_owned(), item.id.clone()));
                }
                continue;
            }
            let complete = chat
                .messages
                .last()
                .is_some_and(|m| m.role == Role::Assistant && m.status == Status::Complete);
            let mut next: Option<&Queued> = None;
            for item in open {
                if !complete || !item.mentions_fit(chat) {
                    actions.hold.insert(item.id.clone());
                } else if next.is_none_or(|q| (&item.at, &item.id) < (&q.at, &q.id)) {
                    next = Some(item);
                }
            }
            if let Some(item) = next {
                actions.send.push((id.to_owned(), item.id.clone()));
            }
        }
        actions
    }

    pub fn hold_items(&mut self, ids: &HashSet<String>) {
        if !ids.is_empty() {
            for item in self.meta_mut().queued_messages.iter_mut().flatten() {
                if ids.contains(&item.id) {
                    item.extra.insert("held".into(), true.into());
                }
            }
        }
    }

    /// Return only this installation's held items, only for its open chat.
    /// The return and dequeue are one mutation, leaving other devices' items
    /// recoverable even after an interruption or sign-out.
    pub fn take_held(&mut self, id: &str, device: &str) -> Vec<Queued> {
        let mine = |q: &Queued| q.conversation_id == id && q.from == device && q.flag("held");
        if device.is_empty() || !self.queue(id).any(mine) {
            return Vec::new();
        }
        let mut items = self
            .meta_mut()
            .queued_messages
            .as_mut()
            .expect("held messages")
            .extract_if(.., |q| mine(q))
            .collect::<Vec<_>>();
        items.sort_by(|a, b| (&a.at, &a.id).cmp(&(&b.at, &b.id)));
        items
    }
}
