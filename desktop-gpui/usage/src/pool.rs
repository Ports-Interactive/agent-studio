//! Keep a stable overall bar until every account in the round has answered.
use crate::{
    LimitSlot, PaceGuide, PaceSummary, UsageSnapshot, guide_pace, limit_slot, quota_pace,
    visible_limits,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use studio_domain::{Provider, Settings};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct PoolReading {
    pub connection_id: Option<String>,
    pub snapshot: Option<UsageSnapshot>,
    pub loading: bool,
    pub failed: bool,
    pub pending: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<Vec<LimitSlot>>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PoolLimit {
    pub id: LimitSlot,
    pub label: &'static str,
    pub counted: usize,
    pub unread: usize,
    pub used_percent: Option<f64>,
    pub expected_percent: Option<f64>,
    pub pace: PaceSummary,
}

#[derive(Default)]
struct Tally {
    daily: bool,
    used: f64,
    from: f64,
    to: f64,
    count: usize,
    unread: usize,
    partial: usize,
}

pub fn pool_usage(provider: Provider, readings: &[PoolReading], now: u64) -> Vec<PoolLimit> {
    let settings = Settings {
        provider,
        ..Default::default()
    };
    let mut tallies = HashMap::<LimitSlot, Tally>::new();
    let mut incomplete = 0;
    for reading in readings {
        let snapshot = reading.snapshot.as_ref();
        let partial = snapshot.is_none_or(|s| s.partial);
        if partial {
            incomplete += 1;
        }
        for window in visible_limits(snapshot, &settings, false, None) {
            let tally = tallies.entry(limit_slot(&window)).or_default();
            if partial {
                tally.partial += 1;
            }
            let pace = quota_pace(&window, snapshot, now, reading.failed, !reading.failed);
            if let (Some(used), Some(guide)) = (window.used_percent, pace.guide) {
                tally.count += 1;
                tally.used += used;
                tally.from += guide.from;
                tally.to += guide.to;
                tally.daily = guide.daily;
            } else {
                tally.unread += 1;
            }
        }
    }
    let limits = LimitSlot::ALL
        .into_iter()
        .filter_map(|id| {
            let tally = tallies.get(&id).filter(|t| t.count > 0)?;
            let n = tally.count as f64;
            let used = tally.used / n;
            let guide = PaceGuide {
                daily: tally.daily,
                from: tally.from / n,
                to: tally.to / n,
                until: None,
            };
            Some(PoolLimit {
                id,
                label: id.label(),
                counted: tally.count,
                unread: tally.unread + incomplete - tally.partial,
                used_percent: Some(used),
                expected_percent: Some(guide.to),
                pace: guide_pace(used, &guide),
            })
        })
        .collect::<Vec<_>>();
    let waiting = readings
        .iter()
        .filter(|r| r.loading && !r.failed)
        .collect::<Vec<_>>();
    if !limits.is_empty() || waiting.is_empty() {
        return limits;
    }
    let expected = waiting
        .iter()
        .map(|r| r.expected.as_deref())
        .collect::<Option<Vec<_>>>()
        .map(|slots| slots.into_iter().flatten().copied().collect::<Vec<_>>());
    visible_limits(None, &settings, true, expected.as_deref())
        .into_iter()
        .map(|w| {
            let id = limit_slot(&w);
            PoolLimit {
                id,
                label: id.label(),
                counted: 0,
                unread: readings.len(),
                used_percent: None,
                expected_percent: None,
                pace: PaceSummary::unknown(""),
            }
        })
        .collect()
}

#[derive(Default, Debug, Clone)]
pub struct PoolHold {
    provider: Option<Provider>,
    accounts: Vec<Option<String>>,
    limits: Vec<PoolLimit>,
}
impl PoolHold {
    /// The last published group, including any previous round retained
    /// while one or more accounts are still being refreshed.
    pub fn limits(&self) -> &[PoolLimit] {
        &self.limits
    }

    /// A pending refresh normally keeps the current group's average stable.
    /// A reused connection id with a different login must start a fresh round.
    pub fn forget_connection(&mut self, id: &str) {
        if self
            .accounts
            .iter()
            .any(|member| member.as_deref() == Some(id))
        {
            *self = Self::default();
        }
    }

    pub fn update(
        &mut self,
        provider: Provider,
        readings: &[PoolReading],
        now: u64,
    ) -> &[PoolLimit] {
        if self.provider != Some(provider)
            || !self
                .accounts
                .iter()
                .eq(readings.iter().map(|r| &r.connection_id))
            || !readings.iter().any(|r| r.pending)
        {
            self.provider = Some(provider);
            self.accounts = readings.iter().map(|r| r.connection_id.clone()).collect();
            self.limits = pool_usage(provider, readings, now);
        }
        &self.limits
    }
}
