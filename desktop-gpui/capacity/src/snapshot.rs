use crate::{plural, recover};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum Scope {
    #[default]
    Computer,
    Gpu,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Queued,
    Lull,
    Draining,
    Open,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum Weight {
    #[default]
    Build,
    Light,
    Run,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Run {
    Tests,
    Game,
    Editor,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Blocker {
    pub conversation_id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand_over: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reservation {
    pub id: String,
    pub conversation_id: String,
    pub purpose: String,
    #[serde(default, deserialize_with = "recover")]
    pub scope: Scope,
    pub phase: Phase,
    pub asked_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holds_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    pub waiting_for: Vec<Blocker>,
    pub held: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub id: String,
    pub name: String,
    pub landing: bool,
    pub conversation_id: String,
    pub purpose: String,
    pub asked_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stalled_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_until: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub conversation_id: String,
    pub label: String,
    #[serde(default, deserialize_with = "recover")]
    pub weight: Weight,
    pub since: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub need: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub conversation_id: String,
    #[serde(default, deserialize_with = "recover")]
    pub weight: Weight,
    pub bytes: u64,
    pub since: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub conversation_id: String,
    #[serde(default, deserialize_with = "recover")]
    pub weight: Weight,
    #[serde(
        default,
        deserialize_with = "recover",
        skip_serializing_if = "Option::is_none"
    )]
    pub run: Option<Run>,
    pub label: String,
    pub since: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waited_ms: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Wait {
    pub conversation_id: String,
    pub since: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Builds {
    #[serde(default, deserialize_with = "recover")]
    pub running: Vec<Running>,
    pub slots: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Car {
    pub id: String,
    pub conversation_id: String,
    pub purpose: String,
    pub branch: String,
    pub sha: String,
    pub queued_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub riding: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Train {
    pub id: String,
    pub repository: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    #[serde(default, deserialize_with = "recover")]
    pub cars: Vec<Car>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mail {
    pub id: u64,
    pub from: String,
    pub to: String,
    pub sent_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand_over: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(default, deserialize_with = "recover")]
    pub revision: u64,
    pub reservations: Vec<Reservation>,
    #[serde(default, deserialize_with = "recover")]
    pub turns: Vec<Turn>,
    #[serde(default, deserialize_with = "recover")]
    pub slots: Vec<Slot>,
    #[serde(default, deserialize_with = "recover")]
    pub waiting: Vec<String>,
    #[serde(default, deserialize_with = "recover")]
    pub waits: Vec<Wait>,
    #[serde(default, deserialize_with = "recover")]
    pub grants: Vec<Grant>,
    #[serde(default, deserialize_with = "recover")]
    pub works: Vec<Task>,
    #[serde(
        default,
        deserialize_with = "recover",
        skip_serializing_if = "Option::is_none"
    )]
    pub build_slots: Option<u64>,
    #[serde(default, deserialize_with = "recover")]
    pub trains: Vec<Train>,
    #[serde(
        default,
        deserialize_with = "recover",
        skip_serializing_if = "Option::is_none"
    )]
    pub builds: Option<Builds>,
    #[serde(default, deserialize_with = "recover")]
    pub messages: Vec<Mail>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job<'a> {
    Workflow(&'a str),
    Screen(&'a str),
    Train(&'a str),
}
impl<'a> Job<'a> {
    pub fn parse(id: &'a str) -> Option<Self> {
        if let Some(repository) = id.strip_prefix("train:") {
            return Some(Self::Train(repository));
        }
        let (kind, rest) = id.split_once(':')?;
        let key = rest.split(':').next().filter(|s| !s.is_empty())?;
        match kind {
            "workflow" => Some(Self::Workflow(key)),
            "screen" => Some(Self::Screen(key)),
            _ => None,
        }
    }
}

/// Titles only, detached from conversation bodies and provider sessions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names {
    pub chats: HashMap<String, String>,
    pub workflows: HashMap<String, String>,
    pub screens: HashMap<String, String>,
}
impl Names {
    pub fn title(&self, id: &str) -> String {
        let (title, fallback) = match Job::parse(id) {
            Some(Job::Train(repo)) => return format!("Merge train of {repo}"),
            Some(Job::Workflow(key)) => (self.workflows.get(key), "A workflow"),
            Some(Job::Screen(key)) => (self.screens.get(key), "A screen"),
            None => (self.chats.get(id), "Another chat"),
        };
        title
            .filter(|v| !v.is_empty())
            .cloned()
            .unwrap_or_else(|| fallback.into())
    }
    pub fn opens(&self, id: &str) -> bool {
        self.chats.contains_key(id)
    }
}

impl Turn {
    pub fn name(&self) -> &str {
        if self.landing {
            "the landing turn"
        } else {
            &self.name
        }
    }
    pub fn key(&self) -> String {
        if self.landing {
            format!("landing:{}", self.name)
        } else {
            self.name.to_lowercase()
        }
    }
    pub fn note(&self, now: u64) -> Option<String> {
        let minutes = |ms: u64| ((ms as f64 / 60_000.).round() as u64).max(1);
        if let Some(end) = self.kept_until {
            return Some(format!(
                "its reply ended: kept for its next reply, {} min left",
                minutes(end.saturating_sub(now))
            ));
        }
        self.stalled_at.map(|at| {
            format!(
                "its work used no CPU for {} min",
                minutes(now.saturating_sub(at))
            )
        })
    }
}

pub const MAIL_FRESH_MS: u64 = 4_000;
pub const TASK_SHOWN_AFTER: u64 = 2_000;
impl Task {
    pub fn shown(&self, now: u64) -> bool {
        self.waited_ms.is_some() || now.saturating_sub(self.since) >= TASK_SHOWN_AFTER
    }
}
impl Snapshot {
    pub fn parse(value: Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value)
    }

    /// studio-pc can arrive ahead of the initial pc_state reply.
    pub fn accept(&mut self, value: Value) -> bool {
        let Ok(next) = Self::parse(value) else {
            return false;
        };
        if next.revision < self.revision || next == *self {
            return false;
        }
        *self = next;
        true
    }
    pub fn visible_at(&self, now: u64) -> std::borrow::Cow<'_, Self> {
        if self.works.iter().all(|task| task.shown(now)) {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut visible = self.clone();
        visible.works.retain(|task| task.shown(now));
        std::borrow::Cow::Owned(visible)
    }
    pub fn next_reveal(&self, now: u64) -> Option<u64> {
        self.works
            .iter()
            .filter(|task| !task.shown(now))
            .map(|task| task.since.saturating_add(TASK_SHOWN_AFTER))
            .min()
    }
    pub fn busy(&self) -> bool {
        !self.reservations.is_empty()
            || !self.slots.is_empty()
            || self.turns.iter().any(|t| t.granted_at.is_none())
            || self
                .trains
                .iter()
                .any(|t| t.cars.iter().any(|c| !c.riding.unwrap_or_default()))
    }
    pub fn turn_groups(&self) -> Vec<Vec<&Turn>> {
        let mut indices = HashMap::new();
        let mut groups: Vec<Vec<&Turn>> = Vec::new();
        for t in &self.turns {
            let idx = *indices.entry(t.key()).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[idx].push(t);
        }
        groups
    }
    pub fn unread(&self, who: &str, names: &Names) -> Option<String> {
        let mut mail = self.messages.iter().filter(|m| m.to == who);
        let first = mail.next()?;
        let rest = mail.count();
        if rest == 0 {
            Some(format!("Message from {}", names.title(&first.from)))
        } else {
            Some(format!("{} messages from other chats", rest + 1))
        }
    }
    pub fn arriving(&self, flown: &HashSet<u64>, now: u64) -> HashSet<&str> {
        let mut arriving = HashSet::new();
        let mut landed = HashSet::new();
        for mail in &self.messages {
            if flown.contains(&mail.id) || now.saturating_sub(mail.sent_at) >= MAIL_FRESH_MS {
                landed.insert(mail.to.as_str());
            } else {
                arriving.insert(mail.to.as_str());
            }
        }
        arriving.retain(|id| !landed.contains(id));
        arriving
    }
    pub fn reservation_title(&self, names: &Names) -> String {
        let Some((first, queued)) = self.reservations.split_first() else {
            return String::new();
        };
        let mut parts = vec![
            format!("Computer reserved: {}", first.purpose),
            names.title(&first.conversation_id),
        ];
        match first.phase {
            Phase::Open => parts.push("Measuring".into()),
            Phase::Lull => parts.push("Waiting for a lull".into()),
            _ if !first.waiting_for.is_empty() => {
                let hand = first
                    .waiting_for
                    .iter()
                    .filter(|b| b.hand_over == Some(true))
                    .count();
                let commands = first.waiting_for.len() - hand;
                let mut waits = Vec::new();
                if commands > 0 {
                    waits.push(plural(commands, "command", "commands"))
                }
                if hand > 0 {
                    waits.push(format!("{} to hand over", plural(hand, "chat", "chats")))
                }
                parts.push(format!("Waiting for {}", waits.join(" and ")));
            }
            _ => {}
        }
        if first.held > 0 {
            parts.push(plural(first.held, "chat waits", "chats wait"));
        }
        if !queued.is_empty() {
            parts.push(format!("{} more in line", queued.len()));
        }
        parts.join(" · ")
    }
    pub fn queue_title(&self) -> String {
        let turns = self.turns.iter().filter(|t| t.granted_at.is_none()).count();
        let cars = self.trains.iter().flat_map(|t| &t.cars);
        let riding = cars.clone().filter(|c| c.riding == Some(true)).count();
        let runs = self
            .works
            .iter()
            .filter(|t| t.weight == Weight::Run)
            .count();
        [
            (self.works.len() - runs, "build runs", "builds run"),
            (runs, "game or test run", "game or test runs"),
            (
                self.slots.len(),
                "build waits for a slot",
                "builds wait for a slot",
            ),
            (turns, "chat waits for a turn", "chats wait for a turn"),
            (
                riding,
                "branch lands on a merge train",
                "branches land on a merge train",
            ),
            (
                cars.count() - riding,
                "branch waits for a merge train",
                "branches wait for a merge train",
            ),
        ]
        .into_iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, s, p)| plural(n, s, p))
        .collect::<Vec<_>>()
        .join(" · ")
    }
    pub fn title(&self, names: &Names) -> String {
        match (self.reservation_title(names), self.queue_title()) {
            (r, q) if r.is_empty() && q.is_empty() => "Reservations".into(),
            (r, q) if r.is_empty() => q,
            (r, q) if q.is_empty() => r,
            (r, q) => format!("{r} · {q}"),
        }
    }
}
