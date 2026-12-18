use crate::UsageSnapshot;
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_domain::{Provider, Settings};

/// Provider clocks are UNIX seconds. Callers pass and receive milliseconds.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LimitWindow {
    pub id: String,
    pub label: String,
    pub used_percent: Option<f64>,
    pub resets_at: Value,
    pub window_minutes: Option<u64>,
    pub model: Option<String>,
    pub bucket: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum LimitSlot {
    FiveHour,
    Weekly,
    FableWeekly,
}

impl LimitSlot {
    pub const ALL: [Self; 3] = [Self::FiveHour, Self::Weekly, Self::FableWeekly];
    pub fn label(self) -> &'static str {
        match self {
            Self::FiveHour => "5-hour",
            Self::Weekly => "Weekly",
            Self::FableWeekly => "Fable weekly",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::FiveHour => "five-hour",
            Self::Weekly => "weekly",
            Self::FableWeekly => "fable-weekly",
        }
    }
    fn minutes(self) -> u64 {
        if self == Self::FiveHour { 300 } else { 10080 }
    }
}

pub fn limit_slot(window: &LimitWindow) -> LimitSlot {
    if window.window_minutes == Some(300) {
        LimitSlot::FiveHour
    } else if window
        .model
        .as_ref()
        .is_some_and(|m| m.eq_ignore_ascii_case("fable"))
    {
        LimitSlot::FableWeekly
    } else {
        LimitSlot::Weekly
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn device_zone() -> TimeZone {
    TimeZone::system()
}

#[cfg(target_family = "wasm")]
pub(crate) fn device_zone() -> TimeZone {
    // Jiff's system detection does not see the browser's IANA setting.
    let options = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &js_sys::Object::new())
        .resolved_options();
    js_sys::Reflect::get(&options, &"timeZone".into())
        .ok()
        .and_then(|v| v.as_string())
        .and_then(|zone| TimeZone::get(&zone).ok())
        .unwrap_or(TimeZone::UTC)
}

pub(crate) fn date_ms(value: &str) -> Option<u64> {
    if let Ok(stamp) = value.parse::<Timestamp>() {
        return stamp.as_millisecond().try_into().ok();
    }
    if let Ok(datetime) = value.parse::<DateTime>() {
        return datetime
            .to_zoned(device_zone())
            .ok()?
            .timestamp()
            .as_millisecond()
            .try_into()
            .ok();
    }
    value
        .parse::<jiff::civil::Date>()
        .ok()?
        .at(0, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_millisecond()
        .try_into()
        .ok()
}

pub fn reset_time(value: &Value) -> Option<u64> {
    match value {
        Value::String(text) => date_ms(text),
        Value::Number(n) => n.as_f64().map(|sec| (sec * 1000.0) as u64),
        _ => None,
    }
    .filter(|n| *n > 0)
}

pub fn is_fable(settings: &Settings, snapshot: Option<&UsageSnapshot>) -> bool {
    let source = if settings.model.is_empty() {
        snapshot
            .and_then(|s| s.context.as_ref()?.get("model")?.as_str())
            .unwrap_or_default()
    } else {
        &settings.model
    };
    settings.provider == Provider::Claude && source.to_ascii_lowercase().contains("fable")
}

pub fn visible_limits(
    snapshot: Option<&UsageSnapshot>,
    settings: &Settings,
    checking: bool,
    expected: Option<&[LimitSlot]>,
) -> Vec<LimitWindow> {
    let windows = snapshot.map_or(&[][..], |s| s.windows.as_slice());
    let codex = settings.provider == Provider::Codex;
    let spark = |w: &LimitWindow| {
        w.model
            .as_ref()
            .is_some_and(|m| m.to_ascii_lowercase().contains("spark"))
    };
    let scoped =
        codex && settings.model.to_ascii_lowercase().contains("spark") && windows.iter().any(spark);
    let fable = is_fable(settings, snapshot)
        || (settings.provider == Provider::Claude
            && settings.model.is_empty()
            && snapshot
                .and_then(|s| s.context.as_ref()?.get("model")?.as_str())
                .is_none_or(str::is_empty)
            && expected.is_some_and(|v| v.contains(&LimitSlot::FableWeekly)));
    let waiting = checking && snapshot.is_none_or(|s| s.partial);
    LimitSlot::ALL
        .into_iter()
        .filter_map(|slot| {
            let specific = slot == LimitSlot::FableWeekly;
            if specific && !fable {
                return None;
            }
            if let Some(window) = windows.iter().find(|w| {
                if codex
                    && if scoped {
                        !spark(w)
                    } else {
                        w.bucket != "codex"
                    }
                {
                    return false;
                }
                w.used_percent.is_some()
                    && w.window_minutes == Some(slot.minutes())
                    && if specific {
                        w.model
                            .as_ref()
                            .is_some_and(|m| m.eq_ignore_ascii_case("fable"))
                    } else {
                        codex || w.model.as_deref().is_none_or(str::is_empty)
                    }
            }) {
                return Some(window.clone());
            }
            (waiting && expected.is_none_or(|v| v.contains(&slot))).then(|| LimitWindow {
                id: slot.id().into(),
                label: slot.label().into(),
                window_minutes: Some(slot.minutes()),
                model: specific.then(|| "fable".into()),
                bucket: settings.provider.id().into(),
                ..Default::default()
            })
        })
        .collect()
}

pub fn account_limits(
    snapshot: Option<&UsageSnapshot>,
    provider: Provider,
    checking: bool,
) -> Vec<LimitWindow> {
    let mut primary = visible_limits(
        snapshot,
        &Settings {
            provider,
            ..Default::default()
        },
        checking,
        None,
    );
    let count = primary.len();
    for window in snapshot.into_iter().flat_map(|s| &s.windows) {
        if window.used_percent.is_none() || primary[..count].iter().any(|p| p.id == window.id) {
            continue;
        }
        let mut copy = window.clone();
        if let Some(model) = &copy.model
            && !copy.label.to_lowercase().contains(&model.to_lowercase())
        {
            copy.label = format!("{model} · {}", copy.label);
        }
        primary.push(copy);
    }
    primary
}

pub fn is_stale(
    snapshot: Option<&UsageSnapshot>,
    window: &LimitWindow,
    now: u64,
    renewing: bool,
) -> bool {
    let Some(snapshot) = snapshot else {
        return false;
    };
    let read = window
        .checked_at
        .unwrap_or(snapshot.checked_at)
        .saturating_mul(1000);
    (!renewing && now.saturating_sub(read) > 180_000)
        || reset_time(&window.resets_at).is_some_and(|reset| now >= reset && read < reset)
}

pub(crate) fn refused_until(snapshot: &UsageSnapshot, now: u64) -> Option<u64> {
    let status = &snapshot.live.as_ref()?["limitStatus"];
    if status["status"] != "rejected"
        || !matches!(
            status["limitType"].as_str(),
            Some("five_hour" | "seven_day")
        )
    {
        return None;
    }
    reset_time(&status["resetsAt"]).filter(|reset| *reset > now)
}

pub fn exhausted_until(
    snapshot: Option<&UsageSnapshot>,
    settings: &Settings,
    now: u64,
) -> Option<u64> {
    let snapshot = snapshot?;
    visible_limits(Some(snapshot), settings, false, None)
        .iter()
        .filter(|w| w.used_percent.is_some_and(|p| p >= 100.0))
        .map(|w| reset_time(&w.resets_at).unwrap_or_else(|| now.saturating_add(15 * 60_000)))
        .filter(|reset| *reset > now)
        .chain(refused_until(snapshot, now))
        .max()
}

pub fn can_reset_usage(snapshot: Option<&UsageSnapshot>) -> bool {
    snapshot.is_some_and(|s| {
        s.provider == Provider::Codex
            && s.credits.as_ref().is_some_and(|c| {
                c["kind"] == "codex" && c["resetCredits"].as_f64().is_some_and(|n| n > 0.0)
            })
            && s.windows.iter().any(|w| {
                w.bucket == "codex"
                    && matches!(w.window_minutes, Some(300 | 10080))
                    && w.used_percent.is_some_and(|p| p >= 90.0)
            })
    })
}
