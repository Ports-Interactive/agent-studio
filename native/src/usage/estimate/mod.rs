//! How much of each usage limit every chat and reply used: an estimate (src/lib/limit-use.ts, whose
//! rules these are: change both together).
//!
//! No provider says how much of a limit a request used: Claude Code and Codex report only the
//! account's share used, in whole points. Every reply saves a reading of its account before and
//! after it runs, so the readings of all the replies of an account trace that share as it climbs.
//! Each climb goes to the replies that ran while it built up, in proportion to what each cost
//! meanwhile, spread evenly over the time it worked, with each model line's cost at the weight the
//! limit's own climbs show for it (weights.rs). What built up since the share last moved, under a
//! point, is estimated at the rate of the account's recent climbs.
//!
//! It weighs every reply there is, so it is worked out off the window's thread, once a reply, a
//! reading or an account changed (state.rs). The cost report adds up the same climbs.
mod climbs;
pub mod rates;
pub mod records;
#[cfg(test)]
mod tests;
mod weights;

use crate::{
    format,
    model::{
        Provider,
        accounts::{LimitWindow, UsageSnapshot},
        settings::{Account, Fleet},
    },
};
pub use climbs::worked;
use climbs::{Entry, LimitClimbs, Sample, find, split};
use gpui_kit::SharedString;
use records::{Limit, Reading, Record, Records, Share, reset_ms};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// Readings within this of each other name the same reset, in milliseconds: Claude's moves by
/// under a second.
const SAME_RESET: f64 = 5. * 60_000.;
/// A rate of points per cost needs this many points behind it.
const RATE_POINTS: f64 = 2.;

fn same_reset(one: Option<f64>, other: Option<f64>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => (one - other).abs() <= SAME_RESET,
        (one, other) => one == other,
    }
}

/// Things found one after another, each once, in the order they were first met.
struct Met<K, V> {
    places: HashMap<K, usize>,
    found: Vec<(K, V)>,
}

impl<K: Clone + Eq + Hash, V> Met<K, V> {
    fn new() -> Self {
        Self {
            places: HashMap::new(),
            found: Vec::new(),
        }
    }

    fn at(&mut self, key: &K, new: impl FnOnce() -> V) -> &mut V {
        let place = match self.places.get(key) {
            Some(place) => *place,
            None => {
                self.places.insert(key.clone(), self.found.len());
                self.found.push((key.clone(), new()));
                self.found.len() - 1
            }
        };
        &mut self.found[place].1
    }
}

/// An account by agent and name: the same account connected on Windows, in WSL and on another
/// computer shares one set of limits under one name, though each may hold its own record of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AccountKey {
    pub key: SharedString,
    pub name: SharedString,
}

/// Tells whose a reply is (`accountKeys`). One whose connection was removed is its account's by the
/// name it saved, so an account connected again goes on where it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountKeys(HashMap<SharedString, AccountKey>);

fn named(provider: Provider, name: &str) -> AccountKey {
    let key = format!("{}:{}", provider.id(), name.trim().to_lowercase());
    AccountKey {
        key: key.into(),
        name: name.to_owned().into(),
    }
}

/// The key of an account of the fleet's.
pub fn key_of(account: &Account) -> SharedString {
    named(account.provider, &account.name).key
}

impl AccountKeys {
    pub fn new(fleet: &Fleet) -> Self {
        let owners = fleet.connections.iter().filter_map(|connection| {
            let account = fleet.account(&connection.account_id)?;
            let key = named(account.provider, &account.name);
            Some((connection.id.clone(), key))
        });
        Self(owners.collect())
    }

    /// The account of a connection of an agent, or by the name `label` where that is gone.
    pub fn of(
        &self,
        connection: Option<&SharedString>,
        provider: Provider,
        label: Option<&SharedString>,
    ) -> AccountKey {
        if let Some(known) = connection.and_then(|connection| self.0.get(connection)) {
            return known.clone();
        }
        match label.filter(|label| !label.trim().is_empty()) {
            Some(label) => named(provider, label),
            None => {
                let connection = connection.map_or("default", |connection| connection);
                AccountKey {
                    key: format!("{}:{connection}", provider.id()).into(),
                    name: SharedString::default(),
                }
            }
        }
    }
}

/// An account's reading that the window holds, newer than any reply's.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub connection: Option<SharedString>,
    pub provider: Provider,
    pub reading: Reading,
}

impl Live {
    pub fn of(snapshot: &UsageSnapshot) -> Option<Self> {
        let share = |window: &LimitWindow| Share {
            limit: Limit::named(&window.id, &window.label, window.model.as_ref()),
            used: window.used_percent,
            reset: reset_ms(&window.resets_at),
            at: window.checked_at,
        };
        Some(Self {
            connection: snapshot.connection_id.clone(),
            provider: Provider::of(&snapshot.provider)?,
            reading: Reading {
                at: snapshot.checked_at,
                shares: snapshot.windows.iter().map(share).collect(),
            },
        })
    }
}

/// How much of one window of a limit a reply or a chat used.
#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub account: AccountKey,
    /// The limit, as readings name it: `five_hour`, `seven_day`, `fable-weekly`, …
    pub limit: SharedString,
    pub label: SharedString,
    /// When the window resets, in milliseconds, which tells its windows apart.
    pub reset: Option<f64>,
    /// Points of the limit.
    pub percent: f64,
    /// Of which its share still holds, since the provider can give some back before the reset.
    pub left: f64,
}

fn add(uses: &mut Vec<Use>, used: Use) {
    let same = uses.iter_mut().find(|known| {
        known.account.key == used.account.key
            && known.limit == used.limit
            && same_reset(known.reset, used.reset)
    });
    match same {
        Some(same) => {
            same.percent += used.percent;
            same.left += used.left;
        }
        None => uses.push(used),
    }
}

/// The replies of `chats` that tell something of what they used, as costs and limits go by.
pub fn used(chats: &[Records]) -> impl Iterator<Item = &Record> {
    chats
        .iter()
        .flat_map(|chat| chat.iter())
        .filter(|record| record.used)
}

/// How much of each limit the replies and the chats of a workspace used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estimate {
    /// By run, or by message for a reply without one.
    pub by_run: HashMap<SharedString, Vec<Use>>,
    /// By chat: its replies' together, a fork's copied replies included.
    pub by_chat: HashMap<SharedString, Vec<Use>>,
}

/// A reply's part of one climb of a limit, as the cost report places it in time.
pub struct Part<'a> {
    pub record: &'a Record,
    pub label: SharedString,
    /// The stretch the climb built up in, in seconds.
    pub from: f64,
    pub to: f64,
    /// Points of the limit.
    pub percent: f64,
    /// What the reply cost in the stretch; none when the cost of a reply in it is unknown.
    pub cost: Option<f64>,
}

/// What is kept from one estimate to the next, each provider's weights while its climbs stay the
/// same, as they mostly do.
#[derive(Default)]
pub struct Estimator {
    fitted: HashMap<(Provider, SharedString), weights::Fitted>,
}

struct AccountReplies<'a> {
    account: AccountKey,
    provider: Provider,
    entries: Vec<Entry<'a>>,
    readings: Vec<&'a Reading>,
}

impl Estimator {
    /// The estimate of the replies of `chats`. `live` adds the account readings the window holds,
    /// so a running reply's part shows as it runs. `now` is in seconds.
    pub fn estimate(
        &mut self,
        chats: &[Records],
        keys: &AccountKeys,
        live: &[Live],
        now: f64,
    ) -> Estimate {
        let mut holders: HashMap<&SharedString, Vec<&SharedString>> = HashMap::new();
        for record in self::used(chats) {
            let chats = holders.entry(&record.run).or_default();
            if !chats.contains(&&record.chat) {
                chats.push(&record.chat);
            }
        }
        let mut estimate = Estimate::default();
        // In the order runs are first met, so that a chat's limits come in the order of its use.
        let mut runs: Met<SharedString, Vec<Use>> = Met::new();
        self.each_part(chats, keys, live, now, |part, used| {
            add(runs.at(&part.record.run, Vec::new), used);
        });
        for (run, uses) in runs.found {
            for chat in holders.get(&run).into_iter().flatten() {
                let all = estimate.by_chat.entry((*chat).clone()).or_default();
                for used in &uses {
                    add(all, used.clone());
                }
            }
            estimate.by_run.insert(run, uses);
        }
        estimate
    }

    /// Splits each account's climbs between its replies, telling every reply's part of each.
    pub fn each_part<'a>(
        &mut self,
        chats: &'a [Records],
        keys: &AccountKeys,
        live: &'a [Live],
        now: f64,
        mut tell: impl FnMut(Part<'a>, Use),
    ) {
        let mut seen: HashSet<&SharedString> = HashSet::new();
        let mut accounts: Met<SharedString, AccountReplies<'a>> = Met::new();
        let mut lines: HashMap<&SharedString, SharedString> = HashMap::new();
        for record in self::used(chats) {
            // A fork's or a conflict copy's replies are the same runs.
            if !seen.insert(&record.run) {
                continue;
            }
            let account = keys.of(
                record.connection.as_ref(),
                record.provider,
                record.label.as_ref(),
            );
            let line = lines.entry(&record.model);
            let line = line
                .or_insert_with(|| weights::line_of(&record.model))
                .clone();
            let replies = accounts.at(&account.key.clone(), || AccountReplies {
                account,
                provider: record.provider,
                entries: Vec::new(),
                readings: Vec::new(),
            });
            replies.entries.push(Entry::new(record, now, line));
            replies.readings.extend(&record.before);
            replies.readings.extend(&record.after);
        }
        for live in live {
            let key = keys.of(live.connection.as_ref(), live.provider, None).key;
            if let Some(place) = accounts.places.get(&key) {
                accounts.found[*place].1.readings.push(&live.reading);
            }
        }
        let mut limits: Vec<LimitClimbs> = Vec::new();
        for (_, replies) in &mut accounts.found {
            let entries = &mut replies.entries;
            entries.sort_by(|one, other| one.start.total_cmp(&other.start));
            limits.extend(climbs_of(replies));
        }
        // A provider's limit weighs its lines alike on every account.
        let mut same: Met<(Provider, SharedString), Vec<usize>> = Met::new();
        for (at, limit) in limits.iter().enumerate() {
            same.at(&(limit.provider, limit.id.clone()), Vec::new)
                .push(at);
        }
        let mut weighed: HashMap<usize, weights::Weights> = HashMap::new();
        for (key, places) in same.found {
            let all: Vec<&LimitClimbs> = places.iter().map(|at| &limits[*at]).collect();
            let fitted = self.fitted.entry(key).or_default().refit(&all);
            if let Some(fitted) = fitted {
                weighed.extend(places.iter().map(|at| (*at, fitted.clone())));
            }
        }
        for (at, limit) in limits.iter().enumerate() {
            split(limit, weighed.get(&at), |record, climb, percent, cost| {
                let used = Use {
                    account: limit.account.clone(),
                    limit: limit.id.clone(),
                    label: limit.label.clone(),
                    reset: climb.reset,
                    percent,
                    left: percent * climb.left,
                };
                let part = Part {
                    record,
                    label: limit.label.clone(),
                    from: climb.start,
                    to: climb.end,
                    percent,
                    cost,
                };
                tell(part, used);
            });
        }
    }
}

/// The climbs of each limit of an account, whose replies are in the order they began.
fn climbs_of<'a>(replies: &AccountReplies<'a>) -> Vec<LimitClimbs<'a>> {
    let mut limits: Met<SharedString, Vec<Sample<'a>>> = Met::new();
    for reading in &replies.readings {
        for share in &reading.shares {
            let Some(percent) = share.used.filter(|used| used.is_finite()) else {
                continue;
            };
            limits.at(&share.limit.id, Vec::new).push(Sample {
                at: share.at.unwrap_or(reading.at),
                percent,
                reset: share.reset,
                limit: &share.limit,
            });
        }
    }
    let climbs = limits.found.into_iter().filter_map(|(id, mut samples)| {
        samples.sort_by(|one, other| {
            let time = one.at.total_cmp(&other.at);
            time.then(one.percent.total_cmp(&other.percent))
        });
        // The limit is what its latest reading calls it.
        let limit = samples.last()?.limit;
        Some(LimitClimbs {
            account: replies.account.clone(),
            provider: replies.provider,
            id,
            label: limit.label.clone(),
            found: find(&replies.entries, &samples, limit.model.as_deref()),
        })
    });
    climbs.collect()
}

/// A chat's part of the share a bar shows: the same account, limit and reset (`windowShare`).
pub fn window_share(uses: Option<&Vec<Use>>, account: &str, window: &LimitWindow) -> f64 {
    let reset = reset_ms(&window.resets_at);
    let same = |used: &&Use| {
        used.account.key == account && used.limit == window.id && same_reset(used.reset, reset)
    };
    let uses = uses.filter(|_| reset.is_some()).into_iter().flatten();
    uses.filter(same).map(|used| used.left).sum()
}

/// How much of a limit something used, over every window of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Total {
    pub account: AccountKey,
    pub limit: SharedString,
    pub label: SharedString,
    pub percent: f64,
    /// How many windows of the limit it spans.
    pub windows: usize,
}

/// Each limit's windows together, 5-hour, then weekly, then the rest, account by account
/// (`limitTotals`).
pub fn totals(uses: &[Use]) -> Vec<Total> {
    let mut totals: Vec<Total> = Vec::new();
    for used in uses {
        let same = totals
            .iter_mut()
            .find(|total| total.account.key == used.account.key && total.limit == used.limit);
        match same {
            Some(same) => {
                same.percent += used.percent;
                same.windows += 1;
            }
            None => totals.push(Total {
                account: used.account.clone(),
                limit: used.limit.clone(),
                label: used.label.clone(),
                percent: used.percent,
                windows: 1,
            }),
        }
    }
    let mut accounts: Vec<SharedString> = Vec::new();
    for total in &totals {
        if !accounts.contains(&total.account.key) {
            accounts.push(total.account.key.clone());
        }
    }
    let kind = |total: &Total| match (&*total.limit, &*total.label) {
        ("five_hour", _) | (_, "5-hour") => 0,
        ("seven_day", _) | (_, "Weekly") => 1,
        _ => 2,
    };
    totals.sort_by_cached_key(|total| {
        let account = accounts.iter().position(|key| *key == total.account.key);
        (account, kind(total), format::name_order(&total.label))
    });
    totals
}

/// A row of a list of usage: how much of a limit a reply or a chat used, and over how many windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: SharedString,
    pub value: SharedString,
    pub hint: Option<SharedString>,
}

/// The rows of a usage list, naming the account when there are several (`limitRows`).
pub fn rows(totals: &[Total]) -> Vec<Row> {
    let first = totals.first().map(|total| &total.account.key);
    let several = totals.iter().any(|total| Some(&total.account.key) != first);
    let row = |total: &Total| {
        let name = &total.account.name;
        let account = match several && !name.is_empty() {
            true => format!(" · {name}"),
            false => String::new(),
        };
        let across = format!("Across {} windows", total.windows);
        Row {
            label: format!("{} limit used{account}", total.label).into(),
            value: share_label(total.percent).into(),
            hint: (total.windows > 1).then(|| across.into()),
        }
    };
    totals.iter().map(row).collect()
}

/// `≈ 2.4%`, `≈ 23%`, `<0.1%`: an estimate of points of a limit (`shareLabel`).
pub fn share_label(percent: f64) -> String {
    if percent < 0.05 {
        return "<0.1%".into();
    }
    let places = if percent < 10. { 1 } else { 0 };
    format!("≈ {}%", format::english(percent, places))
}
