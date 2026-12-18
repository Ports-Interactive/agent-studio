use super::{CostCalendar, CostFact, CostFilter, CostSpan, HOUR_MS, Tally, cost_model_name};
use crate::{
    CODEX_CREDIT_USD_RATE, LimitPart, ReplyRecord, UsageSnapshot, account_key, estimate_limit_use,
    worked_seconds,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use studio_domain::{Fleet, Provider};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostAccount {
    pub key: String,
    pub name: String,
    pub provider: Provider,
    pub usd: f64,
    pub connections: IndexMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostModel {
    pub key: String,
    pub name: String,
    pub provider: Provider,
    pub usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UncountedReply {
    pub from: f64,
    pub to: f64,
    pub account: String,
    pub model: String,
    pub running: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uncounted {
    pub running: usize,
    pub unpriced: usize,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostFacts {
    pub facts: Vec<CostFact>,
    pub limits: Vec<String>,
    pub accounts: IndexMap<String, CostAccount>,
    pub models: IndexMap<String, CostModel>,
    pub uncounted: Vec<UncountedReply>,
}

fn limits_of(parts: &[LimitPart]) -> Vec<String> {
    let mut used = IndexMap::<&str, f64>::new();
    for part in parts {
        *used.entry(&part.label).or_default() += part.percent;
    }
    let rank = |s: &str| match s {
        "5-hour" => 0,
        "Weekly" => 1,
        _ => 2,
    };
    used.sort_by(|a, x, b, y| {
        rank(a)
            .cmp(&rank(b))
            .then(y.total_cmp(x))
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
    used.into_keys().map(str::to_owned).collect()
}

struct Run<'a> {
    record: &'a ReplyRecord,
    end: f64,
    group: usize,
}

impl Run<'_> {
    // Allocate only across worked stretches. If the whole stretch is a wait,
    // there is no better signal than its wall clock.
    fn hours(&self, calendar: &CostCalendar, from: f64, to: f64, mut add: impl FnMut(i64, f64)) {
        let (a, b) = (self.record.start.max(from), self.end.min(to));
        let first = calendar.hour_start((a * 1000.) as i64);
        if b * 1000. <= (first + HOUR_MS) as f64 {
            add(first, 1.);
            return;
        }
        let waits = if self.record.worked_seconds(self.end, a, b) > 0. {
            self.record.waits.as_slice()
        } else {
            &[]
        };
        let total = worked_seconds(self.record.start, self.end, waits, a, b);
        let mut at = first;
        while (at as f64) < b * 1000. {
            let worked = worked_seconds(
                self.record.start,
                self.end,
                waits,
                a.max(at as f64 / 1000.),
                b.min((at + HOUR_MS) as f64 / 1000.),
            );
            if worked > 0. {
                add(at, worked / total);
            }
            at += HOUR_MS;
        }
    }
}

struct Group {
    account: String,
    model: String,
    hours: IndexMap<i64, CostFact>,
}
impl Group {
    fn at(&mut self, at: i64, n: usize) -> &mut Tally {
        &mut self
            .hours
            .entry(at)
            .or_insert_with(|| CostFact {
                at,
                account: self.account.clone(),
                model: self.model.clone(),
                tally: Tally::zero(n),
            })
            .tally
    }
    fn finish(self, n: usize, all: &mut Vec<CostFact>) {
        let mut total = Tally::zero(n);
        for fact in self.hours.values() {
            total.add(&fact.tally, 1.);
        }
        for mut fact in self.hours.into_values() {
            for (i, &paid) in fact.tally.paid.iter().enumerate() {
                if paid > 0. && total.paid[i] > 0. {
                    fact.tally.expected[i] = paid * total.paid_points[i] / total.paid[i];
                }
            }
            all.push(fact);
        }
    }
}

fn usd(provider: Provider, cost: f64) -> f64 {
    if provider == Provider::Codex {
        cost * CODEX_CREDIT_USD_RATE
    } else {
        cost
    }
}

impl CostFacts {
    pub fn read(
        records: &[Arc<ReplyRecord>],
        fleet: &Fleet,
        live: &[UsageSnapshot],
        now_ms: u64,
    ) -> Self {
        Self::read_in(records, fleet, live, now_ms, &CostCalendar::default())
    }
    pub fn read_in(
        records: &[Arc<ReplyRecord>],
        fleet: &Fleet,
        live: &[UsageSnapshot],
        now_ms: u64,
        calendar: &CostCalendar,
    ) -> Self {
        let mut parts = Vec::new();
        estimate_limit_use(records, fleet, live, now_ms, Some(&mut parts));
        Self::from_parts(records, fleet, now_ms, calendar, &parts)
    }

    pub(crate) fn from_parts(
        records: &[Arc<ReplyRecord>],
        fleet: &Fleet,
        now_ms: u64,
        calendar: &CostCalendar,
        parts: &[LimitPart],
    ) -> Self {
        let mut result = Self {
            limits: limits_of(parts),
            ..Default::default()
        };
        let n = result.limits.len();
        let limits = result
            .limits
            .iter()
            .enumerate()
            .map(|(i, s)| (s.as_str(), i))
            .collect::<HashMap<_, _>>();
        let mut names = HashMap::new();
        let mut runs = HashMap::new();
        let mut groups = IndexMap::new();
        for record in records {
            if runs.contains_key(&record.run) {
                continue;
            }
            let owner = account_key(
                fleet,
                record.connection_id.as_deref(),
                record.provider,
                record.account_label.as_deref(),
            );
            let model = names
                .entry((record.provider, record.model.as_str()))
                .or_insert_with(|| cost_model_name(record.provider, &record.model));
            let slot = groups.entry((owner.key.clone(), model.clone()));
            let index = slot.index();
            let group = slot.or_insert_with(|| Group {
                account: owner.key.clone(),
                model: model.clone(),
                hours: IndexMap::new(),
            });
            let end = record
                .start
                .max(record.end.unwrap_or(now_ms as f64 / 1000.));
            let run = runs.entry(&record.run).or_insert(Run {
                record,
                end,
                group: index,
            });
            let charge = record.weight.map(|c| usd(record.provider, c));
            let account = result
                .accounts
                .entry(owner.key.clone())
                .or_insert_with(|| CostAccount {
                    key: owner.key.clone(),
                    name: String::new(),
                    provider: record.provider,
                    usd: 0.,
                    connections: IndexMap::new(),
                });
            if account.name.is_empty() {
                account.name = owner.name;
            }
            let known = result
                .models
                .entry(model.clone())
                .or_insert_with(|| CostModel {
                    key: model.clone(),
                    name: model.clone(),
                    provider: record.provider,
                    usd: 0.,
                });
            if let Some(id) = record.connection_id.as_ref().filter(|s| !s.is_empty()) {
                *account.connections.entry(id.clone()).or_default() += charge.unwrap_or_default();
            }
            let Some(amount) = charge else {
                result.uncounted.push(UncountedReply {
                    from: record.start * 1000.,
                    to: end * 1000.,
                    account: owner.key,
                    model: model.clone(),
                    running: record.end.is_none(),
                });
                continue;
            };
            account.usd += amount;
            known.usd += amount;
            let worked = record.worked_seconds(end, record.start, end) / 3600.;
            run.hours(calendar, record.start, end, |at, portion| {
                let tally = group.at(at, n);
                tally.usd += amount * portion;
                if record.timed {
                    tally.timed += amount * portion;
                    tally.hours += worked * portion;
                }
            });
        }
        for part in parts {
            let Some(reply) = runs.get(&part.record.run) else {
                continue;
            };
            let limit = limits[part.label.as_str()];
            let group = &mut groups[reply.group];
            let charge = part.cost.map(|c| usd(part.record.provider, c));
            reply.hours(calendar, part.from, part.to, |at, portion| {
                let tally = group.at(at, n);
                tally.points[limit] += part.percent * portion;
                if let Some(paid) = charge {
                    tally.paid_points[limit] += part.percent * portion;
                    tally.paid[limit] += paid * portion;
                }
            });
        }
        for group in groups.into_values() {
            group.finish(n, &mut result.facts);
        }
        result.facts.sort_by_key(|f| f.at);
        result
    }

    pub fn in_period(&self, span: CostSpan, filter: &CostFilter) -> Vec<&CostFact> {
        let first = self.facts.partition_point(|f| f.at < span.from);
        self.facts[first..]
            .iter()
            .take_while(|f| f.at < span.to)
            .filter(|f| filter.matches(&f.account, &f.model))
            .collect()
    }
    pub fn uncounted_replies(&self, span: CostSpan, filter: &CostFilter) -> Uncounted {
        let mut counts = Uncounted::default();
        for reply in &self.uncounted {
            if reply.to >= span.from as f64
                && reply.from < span.to as f64
                && filter.matches(&reply.account, &reply.model)
            {
                if reply.running {
                    counts.running += 1;
                } else {
                    counts.unpriced += 1;
                }
            }
        }
        counts
    }
    pub fn timed_since(&self, shown: &[&CostFact]) -> Option<i64> {
        let since = self.facts.iter().find(|f| f.tally.hours > 0.)?.at;
        shown
            .iter()
            .any(|f| f.tally.usd > 0. && f.at < since)
            .then_some(since)
    }
}
