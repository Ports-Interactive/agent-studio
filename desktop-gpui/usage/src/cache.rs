//! Version 1 per-device cache. Only known account readings are retained. Save
//! output is a complete replacement, so deleting an account drops its entries.
use crate::{
    LimitSlot, UsageReadings, UsageSnapshot,
    readings::{valid_amount, valid_time},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use studio_domain::Provider;

pub const SHOWN_LIMITS_KEY: &str = "agent-studio.shown-limits";
pub fn usage_cache_key(scope: &str) -> String {
    if scope == "desktop" {
        "agent-studio.usage-readings".into()
    } else {
        format!("{scope}:usage")
    }
}

fn valid_key(key: &str, s: &UsageSnapshot, known: &HashSet<String>) -> bool {
    s.connection_id.as_ref().is_some_and(|id| {
        !id.is_empty()
            && known.contains(id)
            && key.starts_with(&format!("{}:", s.provider.id()))
            && key.ends_with(&format!(":{id}"))
    })
}

fn allows(obj: &Value, key: &str, check: fn(&Value) -> bool) -> bool {
    obj.get(key).is_some_and(|v| v.is_null() || check(v))
}
fn projected(value: &mut Value, fields: &[&str]) {
    if let Some(obj) = value.as_object_mut() {
        obj.retain(|key, _| fields.contains(&key.as_str()));
    }
}

/// Check required nullable fields separately. Serde's Option alone would also
/// accept a missing field. Reject a bad entry without discarding its siblings.
pub(crate) fn validate_snapshot(value: &mut Value, live: bool) -> bool {
    if !value.is_object()
        || !value["windows"].is_array()
        || !value["detail"].is_string()
        || !valid_time(&value["checkedAt"])
        || !matches!(
            value["provider"].as_str(),
            Some("codex" | "claude" | "gemini")
        )
        || (live && value["provider"] == "gemini")
    {
        return false;
    }
    if live {
        if value.get("context") != Some(&Value::Null) || value.get("credits").is_none() {
            return false;
        }
        projected(
            value,
            &[
                "provider",
                "checkedAt",
                "windows",
                "credits",
                "context",
                "detail",
            ],
        );
    } else {
        if !value
            .get("connectionId")
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty())
            || value
                .get("creditsCheckedAt")
                .is_some_and(|v| !valid_time(v))
            || !allows(value, "context", |v| {
                v["tokens"].is_number() && v["source"].is_string() && v["model"].is_string()
            })
        {
            return false;
        }
        projected(
            value,
            &[
                "provider",
                "connectionId",
                "checkedAt",
                "creditsCheckedAt",
                "windows",
                "credits",
                "context",
                "detail",
            ],
        );
        projected(&mut value["context"], &["model", "tokens", "source"]);
    }
    for window in value["windows"].as_array_mut().unwrap() {
        if !window["id"].is_string()
            || !window["label"].is_string()
            || !window["bucket"].is_string()
            || !allows(window, "model", Value::is_string)
            || !allows(window, "windowMinutes", valid_time)
            || !allows(window, "usedPercent", Value::is_number)
            || !allows(window, "resetsAt", |v| v.is_string() || v.is_number())
            || window.get("checkedAt").is_some_and(|v| !valid_time(v))
            || live
                && (!allows(window, "usedPercent", |v| {
                    v.as_f64().is_some_and(|p| (0.0..=100.0).contains(&p))
                }) || !allows(window, "resetsAt", |v| v.is_string() || valid_time(v)))
        {
            return false;
        }
        projected(
            window,
            &[
                "id",
                "label",
                "bucket",
                "model",
                "windowMinutes",
                "usedPercent",
                "resetsAt",
                "checkedAt",
            ],
        );
    }
    if let Some(credits) = value.get_mut("credits").filter(|v| !v.is_null()) {
        match credits["kind"].as_str() {
            Some("codex") => {
                if !allows(credits, "hasCredits", Value::is_boolean)
                    || !allows(credits, "unlimited", Value::is_boolean)
                    || !allows(
                        credits,
                        "balance",
                        if live { valid_amount } else { Value::is_number },
                    )
                    || !allows(
                        credits,
                        "resetCredits",
                        if live { valid_time } else { Value::is_number },
                    )
                {
                    return false;
                }
                projected(
                    credits,
                    &["kind", "balance", "resetCredits", "hasCredits", "unlimited"],
                );
            }
            Some("claude") if !live => {
                if !allows(credits, "enabled", Value::is_boolean)
                    || !allows(credits, "currency", Value::is_string)
                    || !["used", "limit", "usedPercent"]
                        .iter()
                        .all(|k| allows(credits, k, Value::is_number))
                {
                    return false;
                }
                projected(
                    credits,
                    &[
                        "kind",
                        "enabled",
                        "used",
                        "limit",
                        "currency",
                        "usedPercent",
                    ],
                );
            }
            _ => return false,
        }
    }
    true
}

impl UsageReadings {
    pub fn from_cache(saved: &str, known: &HashSet<String>) -> Self {
        let mut result = Self::default();
        let Ok(Value::Object(mut root)) = serde_json::from_str(saved) else {
            return result;
        };
        if root.get("version") != Some(&json!(1)) {
            return result;
        }
        let Some(Value::Object(entries)) = root.remove("readings") else {
            return result;
        };
        for (key, mut value) in entries {
            if validate_snapshot(&mut value, false)
                && let Ok(mut reading) = serde_json::from_value::<UsageSnapshot>(value)
                && valid_key(&key, &reading, known)
            {
                reading.kept = true;
                result.readings.insert(key, reading);
            }
        }
        result
    }

    /// Delete the storage key when no complete readings remain. Neither live
    /// notifications nor authentication state are serialized.
    pub fn cache(&self, known: &HashSet<String>) -> Option<String> {
        let mut readings = Map::new();
        for (key, snapshot) in &self.readings {
            if snapshot.partial || !valid_key(key, snapshot, known) {
                continue;
            }
            let mut value = serde_json::to_value(snapshot).ok()?;
            if validate_snapshot(&mut value, false) {
                readings.insert(key.clone(), value);
            }
        }
        (!readings.is_empty()).then(|| json!({"version":1,"readings":readings}).to_string())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Expected {
    provider: Provider,
    limits: Vec<LimitSlot>,
}

#[derive(Clone, Default, Debug)]
pub struct ShownLimits(HashMap<String, Expected>);
impl ShownLimits {
    pub fn from_cache(saved: &str) -> Self {
        let Ok(Value::Object(entries)) = serde_json::from_str(saved) else {
            return Self::default();
        };
        let mut result = Self::default();
        for (id, value) in entries {
            if let Some(limits) = value["limits"].as_array()
                && let Ok(provider) = serde_json::from_value(value["provider"].clone())
            {
                result.0.insert(
                    id,
                    Expected {
                        provider,
                        limits: LimitSlot::ALL
                            .into_iter()
                            .filter(|s| limits.iter().any(|v| v == s.id()))
                            .collect(),
                    },
                );
            }
        }
        result
    }
    pub fn cache(&self) -> String {
        serde_json::to_string(&self.0).expect("serializable limit slots")
    }
    /// Forget the removed login immediately, even if no account polls again.
    pub fn retain_connections(&mut self, known: &HashMap<String, Provider>) -> bool {
        let before = self.0.len();
        self.0
            .retain(|id, entry| known.get(id) == Some(&entry.provider));
        self.0.len() != before
    }
    pub fn expected(&self, provider: Provider, connection: &str) -> Option<Vec<LimitSlot>> {
        if let Some(existing) = self.0.get(connection) {
            return (existing.provider == provider).then(|| existing.limits.clone());
        }
        let accounts = self
            .0
            .values()
            .filter(|v| v.provider == provider)
            .collect::<Vec<_>>();
        (!accounts.is_empty()).then(|| {
            LimitSlot::ALL
                .into_iter()
                .filter(|s| accounts.iter().any(|a| a.limits.contains(s)))
                .collect()
        })
    }
    pub fn remember(
        &mut self,
        provider: Provider,
        connection: &str,
        limits: &[LimitSlot],
        known: Option<&HashSet<String>>,
    ) -> bool {
        let before = self.0.len();
        if let Some(known) = known {
            self.0
                .retain(|id, _| id == connection || known.contains(id));
        }
        if before == self.0.len()
            && self
                .0
                .get(connection)
                .is_some_and(|old| old.provider == provider && old.limits == limits)
        {
            return false;
        }
        self.0.insert(
            connection.to_owned(),
            Expected {
                provider,
                limits: LimitSlot::ALL
                    .into_iter()
                    .filter(|s| limits.contains(s))
                    .collect(),
            },
        );
        true
    }
}
