//! Combine keep-alive account notifications and full, model-specific readings.
//! Every revision gate is scoped to its connection. Replacing a session retires
//! the old epoch even if an earlier notification arrives late.
use crate::{LimitWindow, cache::validate_snapshot};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use studio_domain::{Provider, Settings};

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    pub provider: Provider,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub checked_at: u64,
    pub windows: Vec<LimitWindow>,
    pub context: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credits: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credits_checked_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<Value>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    pub detail: String,
}

pub fn usage_key(settings: &Settings) -> String {
    let mut key = format!("{}:{}", settings.provider.id(), settings.model);
    if let Some(connection) = settings.connection_id.as_ref().filter(|id| !id.is_empty()) {
        key.push(':');
        key.push_str(connection);
    }
    key
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRevision {
    pub epoch: String,
    pub revision: u64,
    pub account_changed: u64,
    pub checked_at: u64,
}

impl AccountRevision {
    /// The first record of a different login supersedes scheduled reads,
    /// including when a host restarted its event counter at a new epoch.
    pub fn login_changed(&self, previous: Option<&Self>) -> bool {
        self.account_changed > 0
            && previous
                .is_none_or(|r| r.epoch != self.epoch || r.account_changed != self.account_changed)
    }
}

#[derive(Clone, Default, Debug)]
pub struct UsageReadings {
    pub(crate) readings: IndexMap<String, UsageSnapshot>,
    latest: HashMap<String, AccountRevision>,
    retired: HashSet<(String, String)>,
}

impl UsageReadings {
    /// A cache read can finish after the first live update. In that case the
    /// entire connection belongs to the new session, even on other models.
    pub fn restore_missing(&mut self, cached: Self) {
        let present = self
            .readings
            .values()
            .filter_map(|v| v.connection_id.clone())
            .collect::<HashSet<_>>();
        for (key, value) in cached.readings {
            if value.kept
                && let Some(id) = value.connection_id.as_ref()
                && !present.contains(id)
                && !self.latest.contains_key(id)
            {
                self.readings.entry(key).or_insert(value);
            }
        }
    }

    /// Removing an account must also discard its live revision gate. A
    /// replacement connection starts with its own identity and session.
    pub fn retain_connections(&mut self, known: &HashMap<String, Provider>) -> bool {
        let n = self.readings.len();
        self.readings.retain(|_, s| {
            s.connection_id.as_ref().and_then(|id| known.get(id)) == Some(&s.provider)
        });
        let current = self
            .readings
            .values()
            .filter_map(|s| s.connection_id.as_ref())
            .collect::<HashSet<_>>();
        self.latest.retain(|id, _| current.contains(id));
        self.retired.retain(|(id, _)| current.contains(id));
        self.readings.len() != n
    }

    /// Drop all model readings when an existing connection id changes owner.
    /// A later answer must be matched to its original request by the caller.
    pub fn forget_connection(&mut self, id: &str) {
        self.readings
            .retain(|_, row| row.connection_id.as_deref() != Some(id));
        self.latest.remove(id);
        self.retired.retain(|(owner, _)| owner != id);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn raw(&self) -> &IndexMap<String, UsageSnapshot> {
        &self.readings
    }
    pub fn revision(&self, id: &str) -> Option<&AccountRevision> {
        self.latest.get(id)
    }

    /// Capture revision(id).cloned() before sending a usage request. A live
    /// event that arrives while a request is in flight takes precedence.
    pub fn insert_if_current(
        &mut self,
        settings: &Settings,
        snapshot: UsageSnapshot,
        expected: Option<&AccountRevision>,
    ) -> bool {
        let current = settings
            .connection_id
            .as_deref()
            .and_then(|id| self.revision(id));
        if current != expected {
            return false;
        }
        self.insert(settings, snapshot)
    }

    /// A full poll keeps live sign-in and denial information until the next
    /// account update. Never apply a poll result to a different connection.
    pub fn insert(&mut self, settings: &Settings, mut snapshot: UsageSnapshot) -> bool {
        if settings.provider != snapshot.provider
            || snapshot.connection_id.is_some() && snapshot.connection_id != settings.connection_id
        {
            return false;
        }
        snapshot.connection_id = settings.connection_id.clone();
        if snapshot.live.is_none() {
            snapshot.live = self.get(settings).and_then(|v| v.live);
        }
        // Poll and provider timestamps use whole seconds. Preserve the
        // order of accepted answers so a same-second refresh after a reset
        // supersedes the previous value across model-specific queries.
        let (at, _) = self.readings.insert_full(usage_key(settings), snapshot);
        self.readings.move_index(at, self.readings.len() - 1);
        true
    }

    /// Context only travels with the exact model. Account limits can be newer on
    /// another model. A partial update fills gaps from the last complete poll.
    pub fn get(&self, settings: &Settings) -> Option<UsageSnapshot> {
        let matches = |s: &UsageSnapshot| {
            s.provider == settings.provider && s.connection_id == settings.connection_id
        };
        let exact = self
            .readings
            .get(&usage_key(settings))
            .filter(|s| matches(s));
        // A partial login notification and the first complete poll can
        // also share a timestamp. Only context belongs to the exact model.
        let rank = |s: &UsageSnapshot| (s.checked_at, !s.kept, !s.partial);
        let mut latest = None;
        let mut complete = None;
        for item in self.readings.values().filter(|s| matches(s)) {
            if latest.is_none_or(|last| rank(item) >= rank(last)) {
                latest = Some(item);
            }
            if !item.partial && complete.is_none_or(|last| rank(item) >= rank(last)) {
                complete = Some(item);
            }
        }
        let mut result = latest?.clone();
        result.context = exact.and_then(|s| s.context.clone());
        if result.partial
            && let Some(stored) = complete
        {
            let newer = result
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<HashSet<_>>();
            let kept = stored
                .windows
                .iter()
                .filter(|w| !newer.contains(w.id.as_str()))
                .cloned()
                .map(|mut w| {
                    w.checked_at.get_or_insert(stored.checked_at);
                    w
                })
                .collect::<Vec<_>>();
            result.windows.extend(kept);
            result.partial = false;
        }
        Some(result)
    }

    /// Ingest a live event after its connection and execution host are verified.
    /// For events from another device prefer update_from, which also checks age.
    pub fn update(&mut self, update: Value) -> Result<bool, String> {
        let update = AccountUpdate::parse(update)?;
        Ok(self.accept(update))
    }

    pub fn update_from(
        &mut self,
        update: Value,
        now: u64,
        expected: impl FnOnce(&str, Provider) -> bool,
    ) -> Result<bool, String> {
        let parsed = AccountUpdate::parse(update)?;
        let at = parsed.snapshot.checked_at.saturating_mul(1000);
        if now.saturating_sub(at) > 180_000
            || at.saturating_sub(now) > 60_000
            || !expected(&parsed.connection_id, parsed.snapshot.provider)
        {
            return Ok(false);
        }
        Ok(self.accept(parsed))
    }

    fn accept(&mut self, update: AccountUpdate) -> bool {
        let id = &update.connection_id;
        let previous = self.latest.get(id);
        if self.retired.contains(&(id.clone(), update.epoch.clone())) {
            return false;
        }
        if let Some(old) = previous {
            if old.epoch == update.epoch {
                if old.revision >= update.revision {
                    return false;
                }
            } else {
                if update.snapshot.checked_at < old.checked_at {
                    return false;
                }
                self.retired.insert((id.clone(), old.epoch.clone()));
            }
        }
        let latest = AccountRevision {
            epoch: update.epoch.clone(),
            revision: update.revision,
            account_changed: update.account_changed,
            checked_at: update.snapshot.checked_at,
        };
        let changed = latest.login_changed(previous);
        self.latest.insert(id.clone(), latest);
        let mut matched = false;
        for prior in self.readings.values_mut() {
            if prior.connection_id.as_ref() != Some(id)
                || prior.provider != update.snapshot.provider
            {
                continue;
            }
            matched = true;
            *prior = update.merge((!changed).then_some(prior));
        }
        if !matched {
            let key = format!("{}::{id}", update.snapshot.provider.id());
            self.readings.insert(key, update.merge(None));
        }
        true
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountUpdate {
    connection_id: String,
    epoch: String,
    revision: u64,
    account_changed: u64,
    auth_mode: Option<String>,
    plan_type: Option<String>,
    credits_checked_at: Option<u64>,
    limit_status: Option<Value>,
    snapshot: UsageSnapshot,
}
const JS_MAX: u64 = 9_007_199_254_740_991;
fn timestamp(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| n <= JS_MAX)
}
fn nullable(v: Option<&Value>, check: fn(&Value) -> bool) -> bool {
    v.is_some_and(|v| v.is_null() || check(v))
}

impl AccountUpdate {
    fn parse(mut value: Value) -> Result<Self, String> {
        let invalid = || "Invalid account update.".to_string();
        let status = &value["limitStatus"];
        if !timestamp(&value["revision"])
            || !timestamp(&value["accountChanged"])
            || !nullable(value.get("authMode"), Value::is_string)
            || !nullable(value.get("planType"), Value::is_string)
            || !nullable(value.get("creditsCheckedAt"), timestamp)
            || value.get("limitStatus").is_none()
            || !status.is_null()
                && (!matches!(
                    status["status"].as_str(),
                    Some("allowed" | "allowed_warning" | "rejected")
                ) || !timestamp(&status["checkedAt"])
                    || !nullable(status.get("limitType"), Value::is_string)
                    || !nullable(status.get("resetsAt"), timestamp)
                    || !nullable(status.get("usingOverage"), Value::is_boolean))
        {
            return Err(invalid());
        }
        if let Some(map) = value["limitStatus"].as_object_mut() {
            map.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "status" | "limitType" | "resetsAt" | "usingOverage" | "checkedAt"
                )
            });
        }
        let snap = &mut value["snapshot"];
        if !validate_snapshot(snap, true) {
            return Err(invalid());
        }
        let update = serde_json::from_value::<AccountUpdate>(value).map_err(|_| invalid())?;
        if [update.connection_id.as_str(), &update.epoch]
            .iter()
            .any(|id| id.len() != 36 || uuid::Uuid::parse_str(id).is_err())
        {
            return Err(invalid());
        }
        Ok(update)
    }

    fn merge(&self, prior: Option<&UsageSnapshot>) -> UsageSnapshot {
        let mut windows = IndexMap::new();
        if let Some(old) = prior {
            for mut window in old.windows.clone() {
                window.checked_at.get_or_insert(old.checked_at);
                windows.insert(window.id.clone(), window);
            }
        }
        for mut w in self.snapshot.windows.clone() {
            let at = w.checked_at.unwrap_or(self.snapshot.checked_at);
            w.checked_at = Some(at);
            if let Some(old) = windows.get(&w.id) {
                if old.checked_at.is_some_and(|n| at < n) {
                    continue;
                }
                if w.used_percent.is_none() {
                    w.checked_at = old.checked_at;
                    w.used_percent = old.used_percent;
                }
                if w.window_minutes.is_none() {
                    w.window_minutes = old.window_minutes;
                    w.label.clone_from(&old.label);
                }
                if w.model.is_none() {
                    w.model.clone_from(&old.model);
                }
                if w.resets_at.is_null() {
                    w.resets_at = old.resets_at.clone();
                }
            }
            windows.insert(w.id.clone(), w);
        }
        let use_credits = self.credits_checked_at.is_some_and(|at| {
            at >= prior.map_or(0, |p| p.credits_checked_at.unwrap_or(p.checked_at))
        });
        let mut credits = prior.and_then(|s| s.credits.clone());
        let mut credits_checked_at = prior.and_then(|s| s.credits_checked_at);
        if use_credits {
            credits_checked_at = self.credits_checked_at;
            if let Some(mut next) = self.snapshot.credits.clone() {
                if let Some(old) = &credits
                    && old["kind"] == next["kind"]
                    && let Some(map) = next.as_object_mut()
                {
                    for (key, value) in map.iter_mut() {
                        if value.is_null() {
                            *value = old[key].clone();
                        }
                    }
                }
                credits = Some(next);
            }
        }
        UsageSnapshot {
            connection_id: Some(self.connection_id.clone()),
            checked_at: self
                .snapshot
                .checked_at
                .max(prior.map_or(0, |s| s.checked_at)),
            windows: windows.into_values().collect(),
            context: prior.and_then(|s| s.context.clone()),
            credits,
            credits_checked_at,
            partial: prior.is_none_or(|s| s.partial),
            kept: prior.is_some_and(|s| s.kept),
            live: Some(
                json!({"accountChanged":format!("{}:{}",self.epoch,self.account_changed),"authMode":self.auth_mode,"planType":self.plan_type,"limitStatus":self.limit_status}),
            ),
            ..self.snapshot.clone()
        }
    }
}

pub(crate) fn valid_time(v: &Value) -> bool {
    timestamp(v)
}
pub(crate) fn valid_amount(v: &Value) -> bool {
    v.as_f64()
        .is_some_and(|n| (0.0..=JS_MAX as f64).contains(&n))
}
