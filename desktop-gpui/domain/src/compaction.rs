//! Prompt-cache lifetime and opt-in idle compaction. Only the computer
//! running the chat is eligible to act. A Viewer can change shared sizes.
use crate::{Chat, Drafts, Meta, Properties, Provider, Role, Scratch, Settings, Status, timestamp};
use serde_json::{Value, json};

pub const AUTO_SIZES: [u64; 4] = [100_000, 200_000, 500_000, 1_000_000];
pub const IDLE_SIZES: [u64; 3] = [100_000, 200_000, 300_000];
const AUTO: &str = "autoCompactTokens";
const DEFAULTS: &str = "autoCompactDefaults";
const IDLE: &str = "idleCompactTokens";
pub fn supported(provider: Provider) -> bool {
    matches!(provider, Provider::Claude | Provider::Codex)
}
pub fn options(mut choices: Vec<u64>, custom: Option<u64>) -> Vec<u64> {
    choices.extend(custom.filter(|&v| v > 0));
    choices.sort_unstable();
    choices.dedup();
    choices
}
pub fn selected(settings: &Settings) -> Option<u64> {
    settings
        .get(AUTO)
        .as_u64()
        .filter(|&v| v > 0 && supported(settings.provider))
}
pub fn set(settings: &mut Settings, next: Option<u64>) {
    if let Some(size) = next.filter(|&v| v > 0 && supported(settings.provider)) {
        settings.extra.insert(AUTO.into(), size.into());
    } else {
        settings.extra.remove(AUTO);
    }
}
pub fn default_size(meta: &Meta, provider: Provider) -> Option<u64> {
    meta.get(DEFAULTS)[provider.id()]
        .as_u64()
        .filter(|&v| v > 0 && supported(provider))
}
/// Preserve a present empty object. An older peer may omit this field, which
/// carries different merge semantics from deliberately clearing all sizes.
pub fn set_default(meta: &mut Meta, provider: Provider, size: Option<u64>) {
    if !supported(provider) {
        return;
    }
    let mut values = json!({});
    for agent in [Provider::Claude, Provider::Codex] {
        let v = if provider == agent {
            size
        } else {
            default_size(meta, agent)
        };
        if let Some(value) = v.filter(|&value| value > 0) {
            values[agent.id()] = value.into();
        }
    }
    meta.extra.insert(DEFAULTS.into(), values);
}
pub fn idle_size(meta: &Meta) -> Option<u64> {
    meta.preferences[IDLE].as_u64().filter(|&v| v > 0)
}
pub fn set_idle(meta: &mut Meta, next: Option<u64>) {
    if let Some(v) = next.filter(|&v| v > 0) {
        meta.preferences[IDLE] = v.into();
    } else if let Some(p) = meta.preferences.as_object_mut() {
        p.remove(IDLE);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Update {
    pub provider: Provider,
    pub previous: Option<u64>,
    pub next: Option<u64>,
}
impl Update {
    pub fn follow(self, scratch: &mut Scratch) -> bool {
        if let Some(settings) = &mut scratch.settings
            && settings.provider == self.provider
            && selected(settings) == self.previous
            && self.previous != self.next
        {
            set(settings, self.next);
            true
        } else {
            false
        }
    }
    pub fn apply(self, drafts: &mut Drafts, now: u64) {
        let changed = drafts
            .scratches()
            .filter_map(|d| {
                let place = d.scratch.as_ref()?;
                let settings = place.settings.as_ref()?;
                if settings.provider != self.provider || selected(settings) != self.previous {
                    return None;
                }
                let mut place = place.clone();
                self.follow(&mut place)
                    .then(|| (d.key.clone(), d.text.clone(), place))
            })
            .collect::<Vec<_>>();
        for (key, text, place) in changed {
            drafts.set(&key, text, Some(place), now);
        }
    }
}
pub fn manual(chat: &Chat) -> bool {
    supported(chat.settings.provider)
        && !chat.get("rewind").is_object()
        && chat.active_run().is_none()
        && chat
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant)
            .and_then(|m| m.settings.as_ref())
            .is_some_and(|s| s.connection_id == chat.settings.connection_id)
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct OwnTurns {
    pub running: bool,
    pub compacted: bool,
    pub requested_at: Option<u64>,
    pub ttl: Option<u64>,
}
impl OwnTurns {
    pub fn read(own: &Value) -> Self {
        Self {
            running: own["running"] == true,
            compacted: own["compacted"] == true,
            requested_at: own["requested"].as_str().and_then(timestamp),
            ttl: own["ttl"].as_u64().filter(|&v| v > 0),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cache {
    pub at: u64,
    pub ttl: u64,
}
impl Cache {
    pub fn expires(self) -> u64 {
        self.at.saturating_add(self.ttl.saturating_mul(1000))
    }
}
/// A request from the parked CLI refreshes the cache. A compaction discards
/// it unless a later request in that process supplies a new lifetime.
pub fn cache(chat: &Chat, own: OwnTurns) -> Option<Cache> {
    if chat.settings.provider != Provider::Claude {
        return None;
    }
    let reply = chat
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)?;
    let c = &reply.get("usage")["cache"];
    let previous = if !reply.flag("compact")
        && !own.compacted
        && let Some(at) = c["at"].as_str().and_then(timestamp)
        && let Some(ttl) = c["ttl"].as_u64().filter(|&v| v > 0)
    {
        Some(Cache { at, ttl })
    } else {
        None
    };
    if let Some(at) = own.requested_at
        && let Some(ttl) = own.ttl.or_else(|| previous.map(|v| v.ttl))
        && previous
            .map(|v| v.at)
            .or_else(|| timestamp(&reply.created_at))
            .is_some_and(|time| at > time)
    {
        Some(Cache { at, ttl })
    } else {
        previous
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan<'a> {
    pub reply: &'a str,
    pub due: u64,
    pub until: u64,
}
impl Plan<'_> {
    pub fn ready(self, now: u64) -> bool {
        now >= self.due && now < self.until
    }
}
pub fn idle(chat: &Chat, size: u64, own: OwnTurns) -> Option<Plan<'_>> {
    if size == 0
        || chat.archived()
        || chat.get("rewind").is_object()
        || chat.settings.provider != Provider::Claude
        || own.running
        || own.compacted
    {
        return None;
    }
    let reply = chat.messages.last()?;
    if reply.role != Role::Assistant
        || reply.flag("compact")
        || !matches!(reply.status, Status::Complete | Status::Cancelled)
        || reply.get("usage")["contextInput"]
            .as_u64()
            .unwrap_or_default()
            < size
        || reply.settings.as_ref() != Some(&chat.settings)
    {
        return None;
    }
    let clock = cache(chat, own)?;
    if clock.ttl < 3600 {
        return None;
    }
    Some(Plan {
        reply: &reply.id,
        due: clock.at.saturating_add(clock.ttl.saturating_mul(900)),
        until: clock.expires().saturating_sub(180_000),
    })
}
