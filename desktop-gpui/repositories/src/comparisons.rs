use crate::{Result, execution_host, nonempty, response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use studio_domain::{Chat, Fields, Fleet, Location, Meta, Properties, Role, iso, uuid};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Isolation {
    Worktree,
    Standalone,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub conversation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(flatten)]
    pub extra: Fields,
}

impl Run {
    pub fn json(&self) -> Value {
        json!(self)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub id: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    pub isolation: Isolation,
    pub runs: Vec<Run>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub one_at_a_time: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picked: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applied: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<String>,
    pub at: String,
    #[serde(flatten)]
    pub extra: Fields,
}

impl Comparison {
    pub fn read(value: &Value) -> Result<Self> {
        let comparison: Self = response(value.clone())?;
        comparison.validate()?;
        Ok(comparison)
    }

    pub fn validate(&self) -> Result<()> {
        uuid(&self.id)?;
        for stamp in [
            Some(&self.created_at),
            Some(&self.at),
            self.applied.as_ref(),
            self.removed.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            OffsetDateTime::parse(stamp, &Rfc3339).map_err(|_| "Invalid comparison time.")?;
        }
        if let Some(location) = &self.location {
            uuid(&location.computer_id)?;
            uuid(&location.environment_id)?;
            uuid(location.target())?;
        }
        if self.runs.is_empty() {
            return Err("A comparison needs a run.".into());
        }
        if let Some(picked) = &self.picked {
            uuid(picked)?;
        }
        let mut all = HashSet::new();
        for run in &self.runs {
            uuid(&run.conversation_id)?;
            if !all.insert(&run.conversation_id) {
                return Err("Each chat runs once.".into());
            }
            if let Some(branch) = &run.branch {
                nonempty(branch)?;
            }
        }
        Ok(())
    }

    pub fn json(&self) -> Value {
        json!(self)
    }

    pub fn lead(&self) -> &str {
        self.runs
            .first()
            .map(|r| r.conversation_id.as_str())
            .unwrap_or_default()
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.runs.iter().map(|r| r.conversation_id.as_str())
    }

    pub fn picked_tree(&self) -> Option<usize> {
        let picked = self.picked.as_ref()?;
        self.runs
            .iter()
            .find(|r| &r.conversation_id == picked)?
            .worktree
    }

    pub fn managed_here(&self, fleet: &Fleet, installation: Option<&str>) -> bool {
        self.isolation == Isolation::Worktree
            && self.removed.is_none()
            && self.location.as_ref().is_some_and(|loc| {
                !loc.path.is_empty()
                    && fleet
                        .environment(&loc.environment_id)
                        .is_some_and(|env| env.computer_id == loc.computer_id)
                    && Some(execution_host(fleet, &loc.environment_id)) == installation
            })
    }

    pub fn picked(&mut self, chat: Option<&str>, now: u64) -> Result<()> {
        if let Some(chat) = chat
            && !self.ids().any(|id| id == chat)
        {
            return Err("Run unavailable.".into());
        }
        self.picked = chat.map(String::from);
        self.at = iso(now);
        Ok(())
    }

    pub fn applied(&mut self, now: u64) {
        self.at = iso(now);
        self.applied = Some(self.at.clone());
    }

    pub fn removed(&mut self, now: u64) {
        self.at = iso(now);
        self.removed = Some(self.at.clone());
    }

    pub fn running<'a>(&self, lookup: impl Fn(&str) -> Option<&'a Chat>) -> bool {
        self.ids()
            .filter_map(lookup)
            .any(|chat| chat.running().is_some())
    }

    pub fn waiting<'a>(&self, lookup: impl Fn(&str) -> Option<&'a Chat>) -> Vec<&'a Chat> {
        self.ids()
            .filter_map(lookup)
            .filter(|chat| waiting(chat))
            .collect()
    }

    /// A serial comparison advances on the computer responsible for the next
    /// account. A device cannot skip a remote run to start one of its own.
    pub fn next<'a>(
        &self,
        lookup: impl Fn(&str) -> Option<&'a Chat>,
        runs_here: impl FnOnce(&Chat) -> bool,
    ) -> Option<&'a Chat> {
        if !self.one_at_a_time || self.removed.is_some() || self.running(&lookup) {
            return None;
        }
        let next = self.ids().filter_map(lookup).find(|chat| waiting(chat))?;
        runs_here(next).then_some(next)
    }

    /// Borrow only the run with the most urgent status. The row keeps the
    /// lead's title, id, settings and history state and the comparison's location.
    pub fn face<'a>(
        &self,
        lookup: impl Fn(&str) -> Option<&'a Chat>,
        limited: impl Fn(&Chat) -> bool,
    ) -> Option<&'a Chat> {
        let mut working = None;
        let mut held = None;
        for chat in self.ids().filter_map(&lookup) {
            if let Some(message) = chat.messages.last().filter(|m| m.running()) {
                if message
                    .list("questions")
                    .iter()
                    .chain(message.list("elicitations"))
                    .any(|q| q["status"] == "pending")
                {
                    return Some(chat);
                }
                working.get_or_insert(chat);
            } else if held.is_none() && working.is_none() && limited(chat) {
                held = Some(chat);
            }
        }
        working.or(held).or_else(|| lookup(self.lead()))
    }

    /// A comparison takes its pending title from the lead, without replacing
    /// a title the user already edited.
    pub fn copy_title(&self, lead: &Chat, chat: &mut Chat) -> bool {
        if lead.id != self.lead()
            || lead.id == chat.id
            || lead.string("titleStatus") == "pending"
            || chat.string("titleStatus") != "pending"
            || !self.ids().any(|id| id == chat.id)
        {
            return false;
        }
        chat.title.clone_from(&lead.title);
        for name in ["titleStatus", "titleSource"] {
            if let Some(value) = lead.extra.get(name) {
                chat.extra.insert(name.into(), value.clone());
            } else {
                chat.extra.remove(name);
            }
        }
        true
    }

    /// Replace a single synced record, preserving unrelated records and any
    /// future fields. Empty lists must stay present so sync can see deletions.
    pub fn save(&self, meta: &mut Meta) -> Result<()> {
        self.validate()?;
        let chats: HashSet<_> = self.ids().collect();
        let records = meta
            .extra
            .entry("comparisons")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or("Invalid comparisons.")?;
        for other in records.iter().filter(|v| v["id"] != self.id) {
            if other["runs"].as_array().is_some_and(|runs| {
                runs.iter().any(|run| {
                    run["conversationId"]
                        .as_str()
                        .is_some_and(|id| chats.contains(id))
                })
            }) {
                return Err("Each chat runs in one comparison.".into());
            }
        }
        records.retain(|item| item["id"] != self.id);
        records.push(self.json());
        records.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        Ok(())
    }

    pub fn delete(meta: &mut Meta, id: &str) {
        if let Some(records) = meta
            .extra
            .get_mut("comparisons")
            .and_then(Value::as_array_mut)
        {
            records.retain(|item| item["id"] != id);
            records.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        }
    }
}

pub fn waiting(chat: &Chat) -> bool {
    !chat.messages.iter().any(|msg| msg.role == Role::Assistant)
}

/// Rebuild on comparison metadata changes. This index never copies a
/// conversation or transcript and can serve the sidebar, search and navigation.
#[derive(Default, Debug)]
pub struct ComparisonIndex {
    records: Vec<Comparison>,
    by_chat: HashMap<String, usize>,
    by_id: HashMap<String, usize>,
}

impl ComparisonIndex {
    pub fn read(meta: &Meta) -> Result<Self> {
        let mut index = Self::default();
        for value in meta.list("comparisons") {
            let comparison = Comparison::read(value)?;
            let at = index.records.len();
            if index.by_id.insert(comparison.id.clone(), at).is_some() {
                return Err("Each comparison once.".into());
            }
            for id in comparison.ids() {
                if index.by_chat.insert(id.to_owned(), at).is_some() {
                    return Err("Each chat runs in one comparison.".into());
                }
            }
            index.records.push(comparison);
        }
        Ok(index)
    }
    pub fn all(&self) -> &[Comparison] {
        &self.records
    }
    pub fn get(&self, id: &str) -> Option<&Comparison> {
        self.records.get(*self.by_id.get(id)?)
    }
    pub fn of(&self, chat: &str) -> Option<&Comparison> {
        self.records.get(*self.by_chat.get(chat)?)
    }
    pub fn lead<'a>(&'a self, chat: &'a str) -> &'a str {
        self.of(chat).map_or(chat, Comparison::lead)
    }
    pub fn listed(&self, chat: &str) -> bool {
        self.lead(chat) == chat
    }
    pub fn row_location<'a>(&'a self, chat: &'a Chat) -> Option<std::borrow::Cow<'a, Location>> {
        self.of(&chat.id)
            .and_then(|c| c.location.as_ref())
            .map(std::borrow::Cow::Borrowed)
            .or_else(|| crate::project_location(chat))
    }
}
