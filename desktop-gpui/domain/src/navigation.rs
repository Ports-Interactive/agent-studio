//! Session boundaries and device-independent reminders. A snooze names the
//! last message it saw, so another device can supersede it even with clock skew.
use crate::{Chat, Meta, Properties, Store, iso};
use serde_json::{Value, json};

pub fn timestamp(text: &str) -> Option<u64> {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    u64::try_from(
        OffsetDateTime::parse(text, &Rfc3339)
            .ok()?
            .unix_timestamp_nanos()
            / 1_000_000,
    )
    .ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session<'a> {
    pub id: &'a str,
    pub start: u64,
}
#[derive(Debug, Clone, Default)]
pub struct Timeline<'a>(Vec<Session<'a>>);
impl<'a> Timeline<'a> {
    pub fn new(meta: &'a Meta) -> Self {
        let mut sessions: Vec<_> = meta
            .list("appSessions")
            .iter()
            .filter_map(|s| {
                Some(Session {
                    id: s["id"].as_str()?,
                    start: timestamp(s["startedAt"].as_str()?)?,
                })
            })
            .collect();
        sessions.sort_by_key(|s| (s.start, s.id));
        Self(sessions)
    }
    pub fn latest(&self) -> u64 {
        self.0.last().map_or(0, |s| s.start)
    }
    pub fn at(&self, time: u64) -> Option<Session<'a>> {
        self.0
            .partition_point(|s| s.start <= time)
            .checked_sub(1)
            .map(|index| self.0[index])
    }
    pub fn used(&self, chat: &Chat) -> Option<Session<'a>> {
        self.at(chat.last_used())
    }
}
impl Chat {
    pub fn last_used(&self) -> u64 {
        let created = timestamp(&self.created_at).unwrap_or_default();
        self.messages
            .last()
            .and_then(|m| timestamp(&m.created_at))
            .unwrap_or_default()
            .max(created)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snooze {
    Waiting,
    Due,
}

fn current(item: &Value, c: &Chat) -> bool {
    item["lastMessageId"].as_str() == c.messages.last().map(|m| m.id.as_str())
}

impl Store {
    pub fn snooze(&self, id: &str, started: u64) -> Option<Snooze> {
        let c = self.get(id)?;
        let item = self
            .meta
            .list("snoozes")
            .iter()
            .find(|v| v["conversationId"] == id && current(v, c))?;
        let at = timestamp(item["at"].as_str()?)?;
        Some(if started > at {
            Snooze::Due
        } else {
            Snooze::Waiting
        })
    }
    /// Sort by ID so independently edited lists are byte comparable. Preserve
    /// entries for remote conversations that have not reached this store yet.
    pub fn set_snooze(&mut self, id: &str, at: Option<u64>) -> bool {
        let Some(chat) = self.get(id) else {
            return false;
        };
        if at.is_some() && (chat.running().is_some() || !chat.archived()) {
            return false;
        }
        let existing = self.meta.list("snoozes");
        let mut items: Vec<_> = existing
            .iter()
            .filter(|item| {
                item["conversationId"].as_str().is_some_and(|other| {
                    id != other && self.get(other).is_none_or(|c| current(item, c))
                })
            })
            .cloned()
            .collect();
        if let Some(at) = at {
            let mut item = json!({"conversationId":id,"at":iso(at)});
            if let Some(m) = chat.messages.last() {
                item["lastMessageId"] = json!(&m.id);
            }
            items.push(item);
        }
        items.sort_by(|a, b| {
            a["conversationId"]
                .as_str()
                .cmp(&b["conversationId"].as_str())
        });
        if items == existing {
            return false;
        }
        self.meta_mut()
            .extra
            .insert("snoozes".into(), Value::Array(items));
        true
    }
    pub fn due_snoozes(&self, started: u64) -> Vec<&str> {
        let mut due: Vec<_> = self
            .meta
            .list("snoozes")
            .iter()
            .filter_map(|entry| {
                let id = entry["conversationId"].as_str()?;
                let at = timestamp(entry["at"].as_str()?)?;
                let chat = self.get(id)?;
                (started > at && current(entry, chat)).then_some((at, id))
            })
            .collect();
        due.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        due.into_iter().map(|(_, id)| id).collect()
    }
}
