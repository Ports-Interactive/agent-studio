//! Selection for newly created chats and workflow steps. Existing chats stay
//! pinned. Each environment, including WSL, has its own eligible connections.
use crate::{
    UsageReadings, UsageSnapshot, days_until, reset_time, visible_limits,
    windows::{date_ms, refused_until},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use studio_domain::{Chat, Connection, Fleet, Properties, Provider, Role, Settings, Status};

pub const LEVEL_POINTS: f64 = 5.0;
pub const LAST_DAY_USED: f64 = 95.0;
pub const LAST_DAY_SHARE: f64 = 30.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BalanceCandidate {
    pub connection_id: String,
    pub snapshot: Option<UsageSnapshot>,
    pub running: usize,
    pub last_used: u64,
}

#[derive(Clone, Copy, Debug)]
struct Standing<'a> {
    account: &'a BalanceCandidate,
    group: u8,
    room: f64,
    tolerance: f64,
    five_hour: f64,
    resumes: u64,
}

#[derive(Clone, Copy)]
struct Room {
    used: f64,
    room: f64,
    weight: f64,
    last_day: bool,
}

fn standing<'a>(candidate: &'a BalanceCandidate, chat: &Settings, now: u64) -> Standing<'a> {
    let mut five_hour: Option<Room> = None;
    let mut weekly: Option<Room> = None;
    let mut resumes = candidate
        .snapshot
        .as_ref()
        .and_then(|s| refused_until(s, now))
        .unwrap_or(0);
    for w in visible_limits(candidate.snapshot.as_ref(), chat, false, None) {
        let (Some(mut used), Some(minutes)) = (w.used_percent, w.window_minutes) else {
            continue;
        };
        let reset = reset_time(&w.resets_at);
        let current = reset.filter(|at| *at > now);
        if reset != current {
            used = 0.0;
        }
        if used >= 100.0 {
            resumes = resumes.max(reset.unwrap_or(u64::MAX));
        }
        let days = minutes.div_ceil(1440).max(1);
        let left = current.map(|at| days.min(days_until(at, now)));
        let weight = left.map_or(1.0, |n| days as f64 / n as f64);
        let limit = Room {
            used,
            weight,
            room: (100.0 - used).max(0.0) * weight,
            last_day: days > 1 && left == Some(1),
        };
        match minutes {
            300 if five_hour.is_none() => five_hour = Some(limit),
            10080 if weekly.is_none_or(|w| limit.room < w.room) => weekly = Some(limit),
            _ => {}
        }
    }
    let slots = candidate.running as f64 + 1.0;
    let five = five_hour.map(|w| w.room / slots);
    let share = five.map_or(1.0, |n| n / 100.0);
    let last_day = weekly.is_some_and(|w| w.last_day && w.used < LAST_DAY_USED)
        && five.is_none_or(|n| n >= LAST_DAY_SHARE);
    let missing = five_hour.is_none() && weekly.is_none();
    Standing {
        account: candidate,
        group: if resumes != 0 {
            3
        } else if missing {
            2
        } else if last_day {
            0
        } else {
            1
        },
        room: if missing {
            f64::NEG_INFINITY
        } else {
            weekly.map_or(100.0, |w| w.room) * share
        },
        tolerance: LEVEL_POINTS * weekly.map_or(1.0 / slots, |w| w.weight * share),
        five_hour: five.unwrap_or(f64::INFINITY),
        resumes,
    }
}

pub fn balanced_account(
    candidates: &[BalanceCandidate],
    settings: &Settings,
    now: u64,
    current: Option<&str>,
) -> Option<String> {
    let accounts = candidates
        .iter()
        .map(|c| standing(c, settings, now))
        .collect::<Vec<_>>();
    let group = accounts.iter().map(|s| s.group).min()?;
    let most = accounts
        .iter()
        .filter(|s| s.group == group)
        .map(|s| s.room)
        .fold(f64::NEG_INFINITY, f64::max);
    let level = accounts
        .iter()
        .filter(|s| s.group == group && (group > 1 || s.room >= most - s.tolerance));
    if let Some(id) = current
        && level.clone().any(|s| s.account.connection_id == id)
    {
        return Some(id.into());
    }
    let first = level.min_by(|a, b| {
        if group == 3 {
            return a.resumes.cmp(&b.resumes);
        }
        a.account
            .running
            .cmp(&b.account.running)
            .then_with(|| b.five_hour.total_cmp(&a.five_hour))
            .then_with(|| a.account.last_used.cmp(&b.account.last_used))
    })?;
    Some(first.account.connection_id.clone())
}

#[derive(Debug)]
pub struct BalanceGroup<'a> {
    pub provider: Provider,
    pub environment_id: &'a str,
    pub connections: Vec<&'a Connection>,
}

pub fn balance_groups(fleet: &Fleet) -> Vec<BalanceGroup<'_>> {
    let providers = fleet
        .accounts
        .iter()
        .map(|a| (a.id.as_str(), a.provider))
        .collect::<HashMap<_, _>>();
    let mut result = vec![];
    for provider in Provider::ALL {
        for computer in &fleet.computers {
            let mut environments = fleet
                .environments
                .iter()
                .filter(|e| e.computer_id == computer.id)
                .collect::<Vec<_>>();
            environments
                .sort_by_key(|e| e.platform == "wsl" && !e.string("discoveredOn").is_empty());
            for env in environments {
                let connections = fleet
                    .connections
                    .iter()
                    .filter(|c| {
                        c.environment_id == env.id
                            && providers.get(c.account_id.as_str()) == Some(&provider)
                    })
                    .collect::<Vec<_>>();
                if connections.len() > 1 {
                    result.push(BalanceGroup {
                        provider,
                        environment_id: &env.id,
                        connections,
                    });
                }
            }
        }
    }
    result
}

pub fn excluded_connections(preferences: &Value, fleet: &Fleet) -> HashSet<String> {
    if let Some(entries) = preferences["balanceExcludedConnections"].as_array() {
        return entries
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
    }
    let accounts = preferences["balanceExcluded"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<HashSet<_>>();
    fleet
        .connections
        .iter()
        .filter(|c| accounts.contains(c.account_id.as_str()))
        .map(|c| c.id.clone())
        .collect()
}

/// The fallback to an all-excluded environment is exclusively for workflows.
/// The ordinary new-chat picker never relaxes a connection exclusion.
pub fn workflow_candidates<'a>(
    here: &[&'a Connection],
    excluded: &HashSet<String>,
    usable: impl Fn(&Connection) -> bool,
) -> Vec<&'a Connection> {
    let fallback = here.iter().all(|c| excluded.contains(&c.id));
    here.iter()
        .copied()
        .filter(|c| (fallback || !excluded.contains(&c.id)) && usable(c))
        .collect()
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AccountActivity {
    pub running: usize,
    pub last_used: u64,
}

pub fn account_activity<'a>(
    chats: impl IntoIterator<Item = &'a Chat>,
    fleet: &Fleet,
) -> HashMap<String, AccountActivity> {
    let accounts = fleet
        .connections
        .iter()
        .map(|c| (c.id.as_str(), c.account_id.as_str()))
        .collect::<HashMap<_, _>>();
    let mut result = HashMap::<String, AccountActivity>::new();
    for chat in chats {
        for message in chat
            .messages
            .iter()
            .rev()
            .filter(|m| m.role == Role::Assistant)
        {
            let Some(account) = message
                .settings
                .as_ref()
                .and_then(|s| s.connection_id.as_deref())
                .and_then(|id| accounts.get(id))
            else {
                continue;
            };
            let entry = result.entry(account.to_string()).or_default();
            if message.status == Status::Running {
                entry.running += 1;
            }
            entry.last_used = entry
                .last_used
                .max(date_ms(&message.created_at).unwrap_or(0));
            break;
        }
    }
    result
}

pub fn balance_candidates<'a>(
    connections: impl IntoIterator<Item = &'a Connection>,
    provider: Provider,
    readings: &UsageReadings,
    activity: &HashMap<String, AccountActivity>,
) -> Vec<BalanceCandidate> {
    connections
        .into_iter()
        .map(|connection| {
            let busy = activity
                .get(&connection.account_id)
                .copied()
                .unwrap_or_default();
            let snapshot = readings.get(&Settings {
                provider,
                connection_id: Some(connection.id.clone()),
                ..Default::default()
            });
            BalanceCandidate {
                connection_id: connection.id.clone(),
                snapshot,
                running: busy.running,
                last_used: busy.last_used,
            }
        })
        .collect()
}

/// A location decision and its last authentication result. A connection that
/// needs sign-in, is offline or cannot be chosen is always unavailable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BalanceStatus {
    Unavailable,
    Unknown,
    Known,
    Ready,
}
impl BalanceStatus {
    /// A failed usage read stops the wait, as does a usable cached reading.
    /// An outstanding refresh always waits for its own completion.
    pub fn waiting(self, readable: bool, loading: bool, snapshot: bool, failed: bool) -> bool {
        match self {
            Self::Unavailable => false,
            Self::Unknown => true,
            Self::Known | Self::Ready => readable && (loading || (!snapshot && !failed)),
        }
    }
}

/// Pass the selected provider's connections at the selected location in fleet
/// order. Only restrict to authenticated connections when all checks have
/// returned and at least one connection is known ready. Never fall back to an
/// explicitly excluded connection, even when the ordinary pool is empty.
pub fn balance_pool<'a>(
    here: impl IntoIterator<Item = &'a Connection>,
    excluded: &HashSet<String>,
    inspect: impl Fn(&Connection) -> BalanceStatus,
) -> Vec<&'a Connection> {
    let mut pool = vec![];
    let mut unknown = false;
    let mut ready = false;
    for c in here {
        if excluded.contains(&c.id) {
            continue;
        }
        let status = inspect(c);
        match status {
            BalanceStatus::Unavailable => continue,
            BalanceStatus::Unknown => unknown = true,
            BalanceStatus::Ready => ready = true,
            BalanceStatus::Known => {}
        }
        pool.push((c, status));
    }
    pool.into_iter()
        .filter_map(|(c, s)| (unknown || !ready || s == BalanceStatus::Ready).then_some(c))
        .collect()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BalanceState {
    pub picking: bool,
    /// Text or any attachment, including an image with no text.
    pub filled: bool,
    /// The composer holds a mention chosen under the current account.
    pub mentions: bool,
    /// Any candidate is still checking authentication or fetching usage.
    pub waiting: bool,
}

/// Short-lived state for this workspace's scratch chats. Keep this separate
/// from credentials, user preferences and the per-device reading cache.
/// Only invoke refresh and choose with an active scratch that follows
/// balancing, after loading and while the pool is nonempty.
#[derive(Clone, Debug, Default)]
pub struct BalanceDrafts {
    settled: HashSet<String>,
    chosen: Option<String>,
    read: Option<(String, Vec<String>)>,
}

impl BalanceDrafts {
    pub fn afresh(&mut self, id: &str) {
        self.settled.remove(id);
        if self.chosen.as_deref() == Some(id) {
            self.chosen = None;
        }
    }
    pub fn settled(&self, id: &str) -> bool {
        self.settled.contains(id)
    }
    /// Call before choosing. Start a normal cached usage read for each
    /// returned connection. Switching scratch or changing the ordered set of
    /// readable connections is what starts another round of requests.
    pub fn refresh<'a>(
        &mut self,
        id: &str,
        readable: impl IntoIterator<Item = &'a Connection>,
    ) -> Vec<&'a Connection> {
        let pool = readable.into_iter().collect::<Vec<_>>();
        if let Some((last, connections)) = &self.read
            && last == id
            && connections.iter().eq(pool.iter().map(|c| &c.id))
        {
            return Vec::new();
        }
        self.read = Some((id.to_string(), pool.iter().map(|c| c.id.clone()).collect()));
        pool
    }
    /// The picker stays stable under the pointer. A carried-in draft can
    /// receive an initial account unless it already contains a mention.
    /// Once settled, any text or attachment protects the account.
    pub fn can_choose(&self, id: &str, state: BalanceState) -> bool {
        !state.picking
            && !(if self.settled(id) {
                state.filled
            } else {
                state.mentions
            })
    }
    /// Return a replacement connection only when the selected one changes.
    /// Callers supply current usage and activity for eligible connections,
    /// then update draft settings and invalidate stale folder checks on Some.
    pub fn choose(
        &mut self,
        id: &str,
        state: BalanceState,
        settings: &Settings,
        candidates: &[BalanceCandidate],
        now: u64,
    ) -> Option<String> {
        if candidates.is_empty() || !self.can_choose(id, state) {
            return None;
        }
        let settled = self.settled(id);
        let current = settings.connection_id.as_deref();
        if state.waiting
            && (settled
                || self.chosen.as_deref() == Some(id)
                || !candidates.iter().any(|c| c.snapshot.is_some()))
            && candidates
                .iter()
                .any(|c| Some(c.connection_id.as_str()) == current)
        {
            return None;
        }
        let choice = balanced_account(
            candidates,
            settings,
            now,
            if settled { current } else { None },
        );
        if state.waiting {
            self.chosen = Some(id.to_string());
        } else {
            self.settled.insert(id.to_string());
        }
        choice.filter(|c| Some(c.as_str()) != current)
    }
}
