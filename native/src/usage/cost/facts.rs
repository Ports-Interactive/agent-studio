//! What every reply cost and how much of each limit it used, by hour, account and model
//! (`costFacts` in src/lib/cost-report.ts), which the report adds up.
//!
//! Both are estimates. A cost is what a Claude reply cost by itself at API prices, a Codex reply's
//! credits at US$0.04 each, or a Gemini reply's tokens at the Gemini API's list prices. Points of a
//! limit are the limit estimate's. A reply's cost is spread over the hours it worked, since the
//! replies longer than an hour held most of the user's cost, and a climb over the hours its reply
//! worked while it built up. Sub-agents count with the reply, and the model, that started them.
use super::clock::{self, HOUR};
use crate::{
    format::{Millis, by_name},
    model::Provider,
    usage::{
        credits::CREDIT_USD,
        estimate::{
            self, AccountKeys, Estimator, Live,
            records::{Record, Records},
            worked,
        },
    },
};
use agent_studio_core::sends::places::model_name;
use gpui_kit::SharedString;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::AddAssign,
};

/// How much of a limit something used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Points {
    pub all: f64,
    /// Of which points whose cost is known, and the dollars that used them.
    pub paid: f64,
    pub usd: f64,
    /// The points those dollars take at their account and model's own rate over all its replies.
    pub expected: f64,
}

/// Amounts added up: over a period, an account, a model, an hour or any of them together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub usd: f64,
    /// Of which dollars of replies whose time was recorded, and the hours those worked.
    pub timed: f64,
    pub hours: f64,
    /// Of each limit, in the order of `Facts::limits`.
    pub limits: Vec<Points>,
}

impl Tally {
    pub fn empty(limits: usize) -> Self {
        Self {
            limits: vec![Points::default(); limits],
            ..Self::default()
        }
    }

    /// Adds `share` of another.
    pub fn add(&mut self, other: &Self, share: f64) {
        self.usd += other.usd * share;
        self.timed += other.timed * share;
        self.hours += other.hours * share;
        for (own, other) in self.limits.iter_mut().zip(&other.limits) {
            own.all += other.all * share;
            own.paid += other.paid * share;
            own.usd += other.usd * share;
            own.expected += other.expected * share;
        }
    }
}

/// What the replies of one account and one model did in one hour of the reader's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    /// When the hour began.
    pub at: Millis,
    pub account: SharedString,
    pub model: SharedString,
    pub tally: Tally,
}

/// An account or a model, by its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub key: SharedString,
    pub name: SharedString,
    pub provider: Provider,
    pub usd: f64,
    /// What an account's replies cost through each connection.
    pub connections: BTreeMap<SharedString, f64>,
}

/// A reply with no cost here: none was reported, or not yet while it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Uncounted {
    pub from: Millis,
    pub to: Millis,
    pub account: SharedString,
    pub model: SharedString,
    pub running: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub facts: Vec<Fact>,
    /// The limits whose climbs the replies built up, as they show: 5-hour, Weekly, Fable weekly.
    pub limits: Vec<SharedString>,
    pub accounts: Vec<Holder>,
    pub models: Vec<Holder>,
    pub uncounted: Vec<Uncounted>,
}

impl Facts {
    pub fn account(&self, key: &str) -> Option<&Holder> {
        self.accounts.iter().find(|account| account.key == key)
    }

    pub fn model(&self, key: &str) -> Option<&Holder> {
        self.models.iter().find(|model| model.key == key)
    }
}

/// A reply's model as the report names it: `Opus 5.5`, `GPT-6.2-Astra`, `Gemini 4 Neon`
/// (`costModelName`).
pub fn named_model(provider: Provider, model: &str) -> SharedString {
    let id = model.trim();
    let id = id.strip_suffix(" (latest)").unwrap_or(id);
    if id.is_empty() || id == "cli default" {
        return "CLI default".into();
    }
    let name = model_name(id);
    match provider {
        Provider::Codex => name.replace(' ', "-").into(),
        _ => name.into(),
    }
}

/// When a reply ran, in seconds.
struct Run<'a> {
    start: f64,
    end: f64,
    waits: &'a [(f64, f64)],
}

impl Run<'_> {
    fn worked(&self, from: f64, to: f64) -> f64 {
        worked((self.start, self.end), self.waits, from, to)
    }

    /// How its work between two moments falls on the hours of the clock, as shares of it.
    fn hours(&self, from: f64, to: f64) -> Vec<(Millis, f64)> {
        let (from, to) = (self.start.max(from), self.end.min(to));
        let first = clock::hour_start((from * 1000.).floor() as Millis);
        // Nearly every climb, and most replies, stay within an hour.
        if to * 1000. <= (first + HOUR) as f64 {
            return vec![(first, 1.)];
        }
        // A reply that only waited there counts as working through all of it.
        let waits = if self.worked(from, to) > 0. {
            self.waits
        } else {
            &[]
        };
        let own = Run { waits, ..*self };
        let total = own.worked(from, to);
        let mut hours = Vec::new();
        let mut at = first;
        while (at as f64) < to * 1000. {
            let within = |at: Millis| at as f64 / 1000.;
            let worked = own.worked(from.max(within(at)), to.min(within(at + HOUR)));
            if worked > 0. {
                hours.push((at, worked / total));
            }
            at += HOUR;
        }
        hours
    }
}

/// Amounts by account and model, whose hours are found by when they began.
#[derive(Default)]
struct Groups {
    places: HashMap<(SharedString, SharedString), usize>,
    groups: Vec<Group>,
}

struct Group {
    account: SharedString,
    model: SharedString,
    places: HashMap<Millis, usize>,
    hours: Vec<Fact>,
}

impl Groups {
    fn of(&mut self, account: &SharedString, model: &SharedString) -> usize {
        let key = (account.clone(), model.clone());
        *self.places.entry(key).or_insert_with(|| {
            self.groups.push(Group {
                account: account.clone(),
                model: model.clone(),
                places: HashMap::new(),
                hours: Vec::new(),
            });
            self.groups.len() - 1
        })
    }
}

impl Group {
    fn at(&mut self, at: Millis, limits: usize) -> &mut Tally {
        let place = *self.places.entry(at).or_insert_with(|| {
            self.hours.push(Fact {
                at,
                account: self.account.clone(),
                model: self.model.clone(),
                tally: Tally::empty(limits),
            });
            self.hours.len() - 1
        });
        &mut self.hours[place].tally
    }
}

/// The holder `key` of a list, added where it is not there.
fn holder<'a>(
    holders: &'a mut Vec<Holder>,
    key: &SharedString,
    name: &SharedString,
    provider: Provider,
) -> &'a mut Holder {
    let place = holders.iter().position(|holder| holder.key == *key);
    let place = place.unwrap_or_else(|| {
        holders.push(Holder {
            key: key.clone(),
            name: name.clone(),
            provider,
            usd: 0.,
            connections: BTreeMap::new(),
        });
        holders.len() - 1
    });
    &mut holders[place]
}

/// The 5-hour and weekly limits, then the others, those used most first (`limitsOf`).
fn in_order(used: Vec<(SharedString, f64)>) -> Vec<SharedString> {
    let kind = |label: &str| match label {
        "5-hour" => 0,
        "Weekly" => 1,
        _ => 2,
    };
    let mut used = used;
    used.sort_by(|(one, most), (other, less)| {
        let kinds = kind(one).cmp(&kind(other));
        kinds
            .then(less.total_cmp(most))
            .then_with(|| by_name(one, other))
    });
    used.into_iter().map(|(label, _)| label).collect()
}

/// A reply's part of a climb, as it falls on the clock.
struct Climbed {
    run: SharedString,
    label: SharedString,
    from: f64,
    to: f64,
    percent: f64,
    cost: Option<f64>,
}

/// Reads every reply once into amounts by hour, account and model. `now` is in milliseconds.
pub fn facts(
    estimator: &mut Estimator,
    chats: &[Records],
    keys: &AccountKeys,
    live: &[Live],
    now: Millis,
) -> Facts {
    let now = now as f64 / 1000.;
    let mut parts: Vec<Climbed> = Vec::new();
    let mut used: Vec<(SharedString, f64)> = Vec::new();
    estimator.each_part(chats, keys, live, now, |part, _| {
        match used.iter_mut().find(|(label, _)| *label == part.label) {
            Some((_, all)) => all.add_assign(part.percent),
            None => used.push((part.label.clone(), part.percent)),
        }
        parts.push(Climbed {
            run: part.record.run.clone(),
            label: part.label,
            from: part.from,
            to: part.to,
            percent: part.percent,
            cost: part.cost,
        });
    });
    let limits = in_order(used);
    let count = limits.len();
    let mut found = Facts {
        limits,
        ..Facts::default()
    };
    let mut groups = Groups::default();
    let mut names: HashMap<(Provider, SharedString), SharedString> = HashMap::new();
    let mut runs: HashMap<SharedString, (&Record, usize)> = HashMap::new();
    let mut seen: HashSet<&SharedString> = HashSet::new();
    let usd_of = |record: &Record, cost: f64| match record.provider {
        Provider::Codex => cost * CREDIT_USD,
        _ => cost,
    };
    let run_of = |record: &Record| (record.start, record.start.max(record.end.unwrap_or(now)));
    for record in estimate::used(chats) {
        // A fork's or a conflict copy's replies are the same runs.
        if !seen.insert(&record.run) {
            continue;
        }
        let account = keys.of(
            record.connection.as_ref(),
            record.provider,
            record.label.as_ref(),
        );
        let model = names.entry((record.provider, record.model.clone()));
        let model = model
            .or_insert_with(|| named_model(record.provider, &record.model))
            .clone();
        let group = groups.of(&account.key, &model);
        runs.insert(record.run.clone(), (record, group));
        let usd = record.weight.map(|cost| usd_of(record, cost));
        let owner = holder(
            &mut found.accounts,
            &account.key,
            &account.name,
            record.provider,
        );
        if owner.name.is_empty() {
            owner.name = account.name.clone();
        }
        if let Some(connection) = &record.connection {
            *owner.connections.entry(connection.clone()).or_default() += usd.unwrap_or(0.);
        }
        owner.usd += usd.unwrap_or(0.);
        let known = holder(&mut found.models, &model, &model, record.provider);
        known.usd += usd.unwrap_or(0.);
        let (start, end) = run_of(record);
        let Some(usd) = usd else {
            found.uncounted.push(Uncounted {
                from: (start * 1000.) as Millis,
                to: (end * 1000.) as Millis,
                account: account.key,
                model,
                running: record.end.is_none(),
            });
            continue;
        };
        let run = Run {
            start,
            end,
            waits: &record.waits,
        };
        let hours = run.worked(start, end) / 3600.;
        for (at, share) in run.hours(start, end) {
            let tally = groups.groups[group].at(at, count);
            tally.usd += usd * share;
            if record.timed {
                tally.timed += usd * share;
                tally.hours += hours * share;
            }
        }
    }
    for part in parts {
        let Some((record, group)) = runs.get(&part.run) else {
            continue;
        };
        let Some(limit) = found.limits.iter().position(|label| *label == part.label) else {
            continue;
        };
        let usd = part.cost.map(|cost| usd_of(record, cost));
        let (start, end) = run_of(record);
        let run = Run {
            start,
            end,
            waits: &record.waits,
        };
        for (at, share) in run.hours(part.from, part.to) {
            let points = &mut groups.groups[*group].at(at, count).limits[limit];
            points.all += part.percent * share;
            if let Some(usd) = usd {
                points.paid += part.percent * share;
                points.usd += usd * share;
            }
        }
    }
    for group in &mut groups.groups {
        let mut whole = Tally::empty(count);
        for fact in &group.hours {
            whole.add(&fact.tally, 1.);
        }
        for fact in &mut group.hours {
            for (points, whole) in fact.tally.limits.iter_mut().zip(&whole.limits) {
                if points.usd > 0. {
                    points.expected = points.usd * whole.paid / whole.usd;
                }
            }
        }
    }
    let hours = groups.groups.into_iter().flat_map(|group| group.hours);
    found.facts = hours.collect();
    found.facts.sort_by_key(|fact| fact.at);
    found
}
