//! The amounts of the report as they are read: dollars or points of a limit, whole or as rates, by
//! account and by model, against the period before (src/lib/cost-report.ts).
use super::{
    colors::Tint,
    facts::{Fact, Tally},
    period::{Split, Tallies, tally_by},
    words,
};
use crate::format::{Millis, by_name};
use gpui_kit::SharedString;
use std::collections::HashMap;

/// What the report shows: dollars, or the limit at this place of `Facts::limits`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Measure {
    #[default]
    Cost,
    Limit(usize),
}

/// A rate needs this much behind it: six minutes of work, or two points of a limit and dollars that
/// normally take as many. Without the dollars, an hour whose limit was mostly used outside Agent
/// Studio stood out instead of being left out: 7 points for $0.50 flattened every other column of
/// the user's report.
pub const RATE_POINTS: f64 = 2.;
const RATE_HOURS: f64 = 0.1;

/// The amount a tally holds of a measure: dollars or points, or as a rate, dollars an hour of work
/// or points for every $100, when enough is behind it to tell (`costValue`).
pub fn value(tally: &Tally, measure: Measure, rate: bool) -> Option<f64> {
    match (measure, rate) {
        (Measure::Cost, false) => Some(tally.usd),
        (Measure::Cost, true) => (tally.hours >= RATE_HOURS).then(|| tally.timed / tally.hours),
        (Measure::Limit(at), false) => Some(tally.limits[at].all),
        (Measure::Limit(at), true) => {
            let points = tally.limits[at];
            let behind = points.paid.min(points.expected);
            (behind >= RATE_POINTS).then(|| 100. * points.paid / points.usd)
        }
    }
}

fn amount(tally: &Tally, measure: Measure) -> f64 {
    value(tally, measure, false).unwrap_or(0.)
}

/// What a rate was read from: `12% for $240`, `$120 in 4.2 h` (`rateNote`).
pub fn rate_note(tally: &Tally, measure: Measure) -> String {
    let dollars = |usd| words::amount(Some(usd), Measure::Cost);
    match measure {
        Measure::Cost => format!("{} in {}", dollars(tally.timed), words::hours(tally.hours)),
        Measure::Limit(at) => {
            let points = tally.limits[at];
            let paid = words::amount(Some(points.paid), measure);
            format!("{paid} for {}", dollars(points.usd))
        }
    }
}

/// What a whole limit took in dollars, when enough of it was used to tell (`fullLimit`).
pub fn full_limit(tally: &Tally, measure: Measure) -> Option<f64> {
    let rate = value(tally, measure, true).filter(|_| measure != Measure::Cost);
    rate.filter(|rate| *rate != 0.).map(|rate| 10_000. / rate)
}

/// An account or a model in a list of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: SharedString,
    pub value: Option<f64>,
    /// Its part of the list's total; none of a rate.
    pub share: Option<f64>,
    pub change: String,
    pub tally: Tally,
}

/// The accounts or models that had any of a measure, and those `always` listed, the one with the
/// most first (`costRows`). One whose rate too little tells comes after the others.
pub fn rows(
    tallies: &Tallies,
    before: Option<&Tallies>,
    limits: usize,
    (measure, rate): (Measure, bool),
    always: &[SharedString],
) -> Vec<Row> {
    let none = Tally::empty(limits);
    let total: f64 = tallies.values().map(|tally| amount(tally, measure)).sum();
    let used = tallies
        .iter()
        .filter(|(_, tally)| amount(tally, measure) > 0.);
    let mut keys: Vec<&SharedString> = used.map(|(key, _)| key).collect();
    for key in always {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let row = |key: &SharedString| {
        let tally = tallies.get(key).unwrap_or(&none);
        let now = value(tally, measure, rate);
        let was = before.and_then(|before| {
            let tally = before.get(key).unwrap_or(&none);
            value(tally, measure, rate)
        });
        Row {
            key: key.clone(),
            value: now,
            share: (!rate && total != 0.).then(|| amount(tally, measure) / total),
            change: words::change(now, was),
            tally: tally.clone(),
        }
    };
    let mut rows: Vec<Row> = keys.into_iter().map(row).collect();
    rows.sort_by(|one, other| {
        let by_value = |row: &Row| row.value.unwrap_or(-1.);
        let values = by_value(other).total_cmp(&by_value(one));
        let amounts = amount(&other.tally, measure).total_cmp(&amount(&one.tally, measure));
        values
            .then(amounts)
            .then_with(|| by_name(&one.key, &other.key))
    });
    rows
}

/// A part of a chart: an account or a model, or the rest of them together.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// None for the rest.
    pub key: Option<SharedString>,
    pub name: SharedString,
    pub color: Tint,
}

/// The accounts or models a stacked chart shows: those with the most of the measure, and whether
/// the rest are together as Other, once there are more than `most` (`topSeries`).
pub fn top(tallies: &Tallies, measure: Measure, most: usize) -> (Vec<SharedString>, bool) {
    let mut ranked: Vec<(&SharedString, f64)> = tallies
        .iter()
        .map(|(key, tally)| (key, amount(tally, measure)))
        .filter(|(_, amount)| *amount > 0.)
        .collect();
    ranked.sort_by(|(one, more), (other, less)| {
        less.total_cmp(more).then_with(|| by_name(one, other))
    });
    let rest = ranked.len() > most;
    if rest {
        ranked.truncate(most - 1);
    }
    let keys = ranked.into_iter().map(|(key, _)| key.clone());
    (keys.collect(), rest)
}

/// What each series had of a measure in some amounts; the rest of them is what no other had
/// (`seriesParts`).
pub fn parts(
    facts: &[&Fact],
    limits: usize,
    measure: Measure,
    split: Split,
    series: &[Series],
) -> Vec<f64> {
    let mut amounts: HashMap<Option<SharedString>, f64> = HashMap::new();
    for (key, tally) in tally_by(facts, limits, split, Millis::MAX) {
        let own = series.iter().any(|item| item.key.as_ref() == Some(&key));
        *amounts.entry(own.then_some(key)).or_default() += amount(&tally, measure);
    }
    series
        .iter()
        .map(|item| amounts.get(&item.key).copied().unwrap_or(0.))
        .collect()
}
