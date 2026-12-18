//! Derived cost and usage reports. Keep the reply records, fit and hourly facts
//! in the worker. Return the requested chart or table, without workspace data.
mod calendar;
mod facts;
mod labels;
mod query;
mod report;
mod series;
pub use calendar::*;
pub use facts::*;
pub use labels::*;
pub use query::*;
pub use report::*;
pub use series::*;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
const HOUR_MS: i64 = 3_600_000;
const RATE_POINTS: f64 = 2.;

#[derive(Default, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub usd: f64,
    pub timed: f64,
    pub hours: f64,
    pub points: Vec<f64>,
    pub paid_points: Vec<f64>,
    pub paid: Vec<f64>,
    pub expected: Vec<f64>,
}
pub type Tallies = IndexMap<String, Tally>;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CostMeasure {
    #[default]
    Cost,
    Limit(usize),
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CostSplit {
    #[default]
    Account,
    Model,
}

impl Tally {
    pub fn zero(limits: usize) -> Self {
        Self {
            points: vec![0.; limits],
            paid_points: vec![0.; limits],
            paid: vec![0.; limits],
            expected: vec![0.; limits],
            ..Default::default()
        }
    }
    pub fn add(&mut self, part: &Self, share: f64) {
        self.usd += part.usd * share;
        self.timed += part.timed * share;
        self.hours += part.hours * share;
        for (mine, theirs) in [
            (&mut self.points, &part.points),
            (&mut self.paid_points, &part.paid_points),
            (&mut self.paid, &part.paid),
            (&mut self.expected, &part.expected),
        ] {
            if mine.len() < theirs.len() {
                mine.resize(theirs.len(), 0.);
            }
            for (a, b) in mine.iter_mut().zip(theirs) {
                *a += b * share;
            }
        }
    }
    /// Rates need at least six minutes of measured work, or two points
    /// both paid and expected for the account and model combination.
    pub fn value(&self, measure: CostMeasure, rate: bool) -> Option<f64> {
        match (measure, rate) {
            (CostMeasure::Cost, false) => Some(self.usd),
            (CostMeasure::Cost, true) => (self.hours >= 0.1).then(|| self.timed / self.hours),
            (CostMeasure::Limit(n), false) => self.points.get(n).copied(),
            (CostMeasure::Limit(n), true) => {
                let points = *self.paid_points.get(n)?;
                let paid = *self.paid.get(n)?;
                (paid > 0. && points.min(*self.expected.get(n)?) >= RATE_POINTS)
                    .then_some(100. * points / paid)
            }
        }
    }
    pub fn full_limit(&self, measure: CostMeasure) -> Option<f64> {
        if measure == CostMeasure::Cost {
            return None;
        }
        let rate = self.value(measure, true)?;
        (rate > 0.).then_some(10_000. / rate)
    }
    pub fn rate_note(&self, measure: CostMeasure) -> String {
        match measure {
            CostMeasure::Cost => format!(
                "{} in {}",
                cost_text(Some(self.timed), measure),
                hours_text(self.hours)
            ),
            CostMeasure::Limit(n) => format!(
                "{} for {}",
                cost_text(self.paid_points.get(n).copied(), measure),
                cost_text(self.paid.get(n).copied(), CostMeasure::Cost)
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostFact {
    pub at: i64,
    pub account: String,
    pub model: String,
    #[serde(flatten)]
    pub tally: Tally,
}
impl CostFact {
    pub fn key(&self, split: CostSplit) -> &str {
        match split {
            CostSplit::Account => &self.account,
            CostSplit::Model => &self.model,
        }
    }
    fn part(&self, until: Option<i64>) -> f64 {
        until.map_or(1., |end| {
            (end.saturating_sub(self.at) as f64 / HOUR_MS as f64).clamp(0., 1.)
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostFilter {
    pub account: String,
    pub model: String,
}
impl CostFilter {
    pub fn matches(&self, account: &str, model: &str) -> bool {
        (self.account.is_empty() || self.account == account)
            && (self.model.is_empty() || self.model == model)
    }
}

pub fn tally_of(facts: &[&CostFact], limits: usize, until: Option<i64>) -> Tally {
    let mut tally = Tally::zero(limits);
    for fact in facts {
        tally.add(&fact.tally, fact.part(until));
    }
    tally
}
pub fn tally_by(
    facts: &[&CostFact],
    limits: usize,
    split: CostSplit,
    until: Option<i64>,
) -> Tallies {
    let mut result = Tallies::new();
    for fact in facts {
        let key = fact.key(split);
        if !result.contains_key(key) {
            result.insert(key.to_owned(), Tally::zero(limits));
        }
        result[key].add(&fact.tally, fact.part(until));
    }
    result
}
