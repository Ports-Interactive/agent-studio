//! Quota pace follows the actual measurement, never a moving "now" estimate.
use crate::{
    LimitWindow, UsageSnapshot, display::clock, is_stale, percentage, reset_time, visible_limits,
};
use serde::Serialize;
use std::ops::Deref;
use studio_domain::{Settings, iso};

pub(crate) const DAY: u64 = 86_400_000;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PaceTone {
    Good,
    Steady,
    Watch,
    Danger,
    Muted,
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PaceState {
    Below,
    OnTrack,
    Ahead,
    Exhausted,
    Unknown,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct PaceGuide {
    pub daily: bool,
    pub from: f64,
    pub to: f64,
    pub until: Option<u64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PaceSummary {
    pub state: PaceState,
    pub label: &'static str,
    pub tone: PaceTone,
    pub detail: String,
    pub advice: &'static str,
}

impl PaceSummary {
    pub(crate) fn unknown(detail: &str) -> Self {
        Self {
            state: PaceState::Unknown,
            label: "Pace unavailable",
            tone: PaceTone::Muted,
            detail: detail.into(),
            advice: "",
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaPace {
    #[serde(flatten)]
    pub summary: PaceSummary,
    pub expected_percent: Option<f64>,
    pub guide: Option<PaceGuide>,
    pub projected_percent: Option<f64>,
    pub allowance: Option<f64>,
    pub allowance_unit: &'static str,
}
impl Deref for QuotaPace {
    type Target = PaceSummary;
    fn deref(&self) -> &PaceSummary {
        &self.summary
    }
}

pub fn guide_pace(used: f64, guide: &PaceGuide) -> PaceSummary {
    let margin = if guide.daily { 0.0 } else { 5.0 };
    let over = used - guide.to;
    let under = guide.from - used;
    let past = over > margin + 1e-6;
    let short = under > margin + 1e-6;
    let (state, label, tone, advice) = if used >= 100.0 {
        (
            PaceState::Exhausted,
            "Limit reached",
            PaceTone::Danger,
            "Wait for reset or switch provider.",
        )
    } else if past {
        (PaceState::Ahead, "Ahead of pace", PaceTone::Watch, "")
    } else if short {
        (
            PaceState::Below,
            "Below pace",
            PaceTone::Good,
            "Room to spare compared with evenly spread usage.",
        )
    } else {
        (
            PaceState::OnTrack,
            "On track",
            PaceTone::Steady,
            if guide.daily {
                "Stay within a day's share a day to last until reset."
            } else {
                "Keep usage close to the guide to last until reset."
            },
        )
    };
    let points = |value: f64| format!("{:.1} percentage points", value.abs());
    let detail = if guide.daily {
        if past {
            format!("{} past today's share.", points(over))
        } else if short {
            format!("{} of earlier days' shares unused.", points(under))
        } else {
            "Within today's share.".into()
        }
    } else if past || short {
        format!(
            "{} {} the even-use guide.",
            points(over),
            if over > 0.0 { "above" } else { "below" }
        )
    } else {
        "Within 5 percentage points of the even-use guide.".into()
    };
    PaceSummary {
        state,
        label,
        tone,
        detail,
        advice,
    }
}

pub fn quota_pace(
    window: &LimitWindow,
    snapshot: Option<&UsageSnapshot>,
    now: u64,
    failed: bool,
    renewing: bool,
) -> QuotaPace {
    let unknown = |detail: &str| QuotaPace {
        summary: PaceSummary::unknown(detail),
        expected_percent: None,
        guide: None,
        projected_percent: None,
        allowance: None,
        allowance_unit: if window.window_minutes == Some(300) {
            "hour"
        } else {
            "day"
        },
    };
    let (Some(snapshot), Some(used)) = (snapshot, window.used_percent.filter(|p| p.is_finite()))
    else {
        return unknown("A reported usage percentage is needed to compare pace.");
    };
    if failed || is_stale(Some(snapshot), window, now, renewing) {
        return unknown("Waiting for a current usage reading to compare pace.");
    }
    let invalid = || unknown("A valid reset time and window duration are needed to compare pace.");
    let Some(reset) = reset_time(&window.resets_at) else {
        return invalid();
    };
    let Some(duration) = window.window_minutes.and_then(|m| m.checked_mul(60_000)) else {
        return invalid();
    };
    let measured = window
        .checked_at
        .unwrap_or(snapshot.checked_at)
        .saturating_mul(1000);
    if duration == 0
        || measured > now.saturating_add(60_000)
        || measured < reset.saturating_sub(duration)
        || measured >= reset
        || now >= reset
        || used < 0.0
    {
        return invalid();
    }
    // Imported timestamps may fall inside a window starting before 1970.
    let start = reset as f64 - duration as f64;
    let share = |time: f64| ((time - start) / duration as f64) * 100.0;
    let elapsed = share(measured as f64);
    let left = (100.0 - used).max(0.0);
    let (guide, allowance, unit) = if duration > DAY {
        let days = days_until(reset, measured);
        let until = reset - (days - 1) * DAY;
        (
            PaceGuide {
                daily: true,
                from: share(start.max(until as f64 - DAY as f64)),
                to: share(until as f64),
                until: Some(until),
            },
            left / days as f64,
            "day",
        )
    } else {
        (
            PaceGuide {
                daily: false,
                from: elapsed,
                to: elapsed,
                until: None,
            },
            left / ((reset - measured) as f64 / 3_600_000.0),
            "hour",
        )
    };
    QuotaPace {
        summary: guide_pace(used, &guide),
        expected_percent: Some(guide.to),
        guide: Some(guide),
        projected_percent: (elapsed >= 5.0).then(|| used / elapsed * 100.0),
        allowance: Some(allowance),
        allowance_unit: unit,
    }
}

pub fn days_until(reset: u64, at: u64) -> u64 {
    reset.saturating_sub(at).div_ceil(DAY).max(1)
}

pub fn recommendation(pace: &QuotaPace, now: u64) -> String {
    let Some(expected) = pace.expected_percent else {
        return String::new();
    };
    let mut result = format!("recommended {}", percentage(expected));
    if let Some(until) = pace.guide.and_then(|g| g.until)
        && let Some(time) = clock(until, now)
    {
        result.push_str(" by ");
        result.push_str(&time);
    }
    result
}
pub fn recommendation_title(used: f64, pace: &QuotaPace, now: u64) -> String {
    if pace.expected_percent.is_none() {
        return pace.detail.clone();
    }
    let when = if pace.guide.is_some_and(|g| g.daily) {
        ""
    } else {
        " at the time of this reading"
    };
    format!(
        "{} used; {}{when}.",
        percentage(used),
        recommendation(pace, now)
    )
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub limit: String,
    pub used_percent: Option<f64>,
    pub resets_at: Option<String>,
    pub pace: Option<&'static str>,
}
pub fn usage_report(
    snapshot: Option<&UsageSnapshot>,
    settings: &Settings,
    now: u64,
) -> Vec<UsageReport> {
    visible_limits(snapshot, settings, false, None)
        .into_iter()
        .map(|w| {
            let pace = quota_pace(&w, snapshot, now, false, false);
            UsageReport {
                limit: w.label,
                used_percent: w.used_percent,
                resets_at: reset_time(&w.resets_at).map(iso),
                pace: (pace.state != PaceState::Unknown).then_some(pace.label),
            }
        })
        .collect()
}
