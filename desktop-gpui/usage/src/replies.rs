//! Compact, body-free reply records for history, allocation and cost reports.
use crate::{
    CostedReply, SYNTHETIC_MODEL, costed_reply, own_costs, reply_weight, windows::date_ms,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Weak};
use studio_domain::{Chat, Message, Properties, Provider, Role, Settings};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub checked_at: f64,
    pub windows: Vec<ObservedWindow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedWindow {
    pub id: String,
    pub label: String,
    pub used_percent: Option<f64>,
    pub resets_at: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<f64>,
}

pub type Waits = Vec<(f64, f64)>;

/// Time is in UNIX seconds including any fractional part. Two copies of a
/// forked reply have the same run id but different conversation ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyRecord {
    pub run: String,
    pub conversation_id: String,
    pub connection_id: Option<String>,
    pub account_label: Option<String>,
    pub provider: Provider,
    pub model: String,
    pub start: f64,
    pub end: Option<f64>,
    pub waits: Waits,
    pub timed: bool,
    pub weight: Option<f64>,
    pub before: Option<Observation>,
    pub after: Option<Observation>,
}

impl ReplyRecord {
    pub fn worked_seconds(&self, end: f64, from: f64, to: f64) -> f64 {
        worked_seconds(self.start, end, &self.waits, from, to)
    }
}

pub fn worked_seconds(start: f64, end: f64, waits: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let (a, b) = (start.max(from), end.min(to));
    if b <= a {
        return 0.;
    }
    let mut seconds = b - a;
    for (start, end) in waits {
        if *start >= b {
            break;
        }
        seconds -= (b.min(*end) - a.max(*start)).max(0.);
    }
    seconds.max(0.)
}

const WAITING: [&str; 7] = [
    "user",
    "held",
    "slot",
    "turn",
    "commands",
    "background",
    "resting",
];

/// The 1.x estimate applies the timeline only after a minute of combined waits.
pub fn reply_waits(time: &Value, start: f64) -> Waits {
    let spent = &time["spent"];
    if WAITING
        .iter()
        .map(|key| spent[key].as_f64().unwrap_or_default())
        .sum::<f64>()
        < 60_000.
    {
        return Vec::new();
    }
    let timeline = &time["timeline"];
    let Some(runs) = timeline["runs"].as_array() else {
        return Vec::new();
    };
    let mut at = start;
    let mut waits = Waits::new();
    for pair in runs.as_chunks::<2>().0 {
        let kind = pair[0]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|i| timeline["kinds"][i].as_str());
        let to = at + pair[1].as_f64().unwrap_or_default() / 1000.;
        if kind.is_some_and(|s| WAITING.contains(&s)) {
            if let Some(last) = waits.last_mut().filter(|w| w.1 == at) {
                last.1 = to;
            } else {
                waits.push((at, to));
            }
        }
        at = to;
    }
    waits
}

fn read(
    message: &Message,
    id: &str,
    settings: &Settings,
    fallback: &Settings,
    earlier: Option<&Value>,
) -> Option<ReplyRecord> {
    let usage = message.get("usage");
    let model = usage["model"]
        .as_str()
        .filter(|m| *m != SYNTHETIC_MODEL)
        .or_else(|| message.get("modelName").as_str())
        .unwrap_or(&settings.model);
    let weight = reply_weight(
        settings.provider,
        usage,
        earlier,
        settings.flag("fastMode"),
        model,
    );
    let observed = message.get("accountUsage");
    if observed.is_null() && weight.is_none() && !message.running() {
        return None;
    }
    let before = Observation::deserialize(&observed["before"]).ok();
    let after = Observation::deserialize(&observed["after"]).ok();
    let start = before
        .as_ref()
        .map(|p| p.checked_at)
        .or_else(|| Some(date_ms(&message.created_at)? as f64 / 1000.))?;
    let end = if message.running() {
        None
    } else {
        Some(after.as_ref().map_or_else(
            || start + message.get("durationMs").as_f64().unwrap_or_default() / 1000.,
            |p| p.checked_at,
        ))
    };
    let time = message.get("timeSpent");
    Some(ReplyRecord {
        run: message.run_id.clone().unwrap_or_else(|| message.id.clone()),
        conversation_id: id.to_owned(),
        connection_id: settings
            .connection_id
            .clone()
            .or_else(|| fallback.connection_id.clone()),
        account_label: message
            .string("executionLabel")
            .split(" · ")
            .next()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        provider: settings.provider,
        model: model.to_lowercase(),
        start,
        end,
        weight,
        before,
        after,
        waits: reply_waits(time, start),
        timed: time["timeline"].is_object(),
    })
}

// Reusing message identities makes edited text and live usage updates cheap,
// without holding on to entire messages or their (potentially large) outputs.
#[derive(Clone)]
struct Kept {
    message: Weak<Message>,
    previous: Weak<Message>,
    record: Option<Arc<ReplyRecord>>,
    cost: Option<CostedReply>,
}

#[derive(Default, PartialEq)]
struct Fallback {
    provider: Provider,
    model: String,
    connection_id: Option<String>,
    fast: bool,
}

#[derive(Default)]
pub(crate) struct ReplyReader {
    fallback: Fallback,
    kept: Vec<Kept>,
    pub records: Vec<Arc<ReplyRecord>>,
}

impl ReplyReader {
    pub fn put(&mut self, chat: &Chat) -> bool {
        let fallback = Fallback {
            provider: chat.settings.provider,
            model: chat.settings.model.clone(),
            connection_id: chat.settings.connection_id.clone(),
            fast: chat.settings.flag("fastMode"),
        };
        let mut changed = self.fallback != fallback;
        let mut costs_changed = false;
        let mut earlier: Option<&Arc<Message>> = None;
        let mut kept = Vec::with_capacity(self.kept.len());
        for message in chat.messages.iter().filter(|m| m.role == Role::Assistant) {
            let settings = message.settings.as_ref().unwrap_or(&chat.settings);
            let prev = earlier;
            if !message.get("usage")["input"].is_null() {
                earlier = Some(message);
            }
            let old = self.kept.get(kept.len());
            let key = Arc::downgrade(message);
            let previous = if settings.provider == Provider::Codex {
                prev.map(Arc::downgrade).unwrap_or_default()
            } else {
                Weak::new()
            };
            if let Some(cached) = old.filter(|k| {
                self.fallback == fallback && k.message.ptr_eq(&key) && k.previous.ptr_eq(&previous)
            }) {
                kept.push(cached.clone());
                continue;
            }
            let cost = if settings.provider == Provider::Claude {
                costed_reply(message, settings.flag("fastMode"))
            } else {
                None
            };
            let mut record = read(
                message,
                &chat.id,
                settings,
                &chat.settings,
                prev.map(|m| m.get("usage")),
            )
            .map(Arc::new);
            if old.is_none_or(|k| k.cost != cost) {
                costs_changed = true;
            }
            if let Some(was) = old.and_then(|k| k.record.as_ref())
                && let Some(next) = record.as_mut()
            {
                if cost.is_some() && !costs_changed {
                    Arc::make_mut(next).weight = was.weight;
                }
                if **next == **was {
                    *next = was.clone();
                }
            }
            changed |= old.is_none_or(|k| k.record != record);
            kept.push(Kept {
                message: key,
                previous,
                record,
                cost,
            });
        }
        costs_changed |= self.kept.len() != kept.len();
        self.fallback = fallback;
        self.kept = kept;
        if !changed && !costs_changed {
            return false;
        }
        if costs_changed {
            let costs = self.kept.iter().filter_map(|k| k.cost).collect::<Vec<_>>();
            for (kept, charge) in self
                .kept
                .iter_mut()
                .filter(|k| k.cost.is_some())
                .zip(own_costs(&costs))
            {
                if let Some(record) = kept.record.as_mut().filter(|r| r.weight != charge) {
                    Arc::make_mut(record).weight = charge;
                }
            }
        }
        let next: Vec<_> = self.kept.iter().filter_map(|k| k.record.clone()).collect();
        if next == self.records {
            return false;
        }
        self.records = next;
        true
    }
}

pub fn chat_replies(chat: &Chat) -> Vec<Arc<ReplyRecord>> {
    let mut reader = ReplyReader::default();
    reader.put(chat);
    reader.records
}
