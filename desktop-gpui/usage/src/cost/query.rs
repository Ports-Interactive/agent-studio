use super::{
    CostCalendar, CostFact, CostMeasure, CostSplit, RATE_POINTS, Tallies, Tally, cost_change,
    cost_text, hours_text, tally_by,
};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostHours<T> {
    pub cells: Vec<Vec<T>>,
    pub hours: Vec<T>,
    pub weekdays: Vec<T>,
}

impl<T> CostHours<T> {
    fn fill(init: impl Fn() -> T) -> Self {
        Self {
            cells: (0..7).map(|_| (0..24).map(|_| init()).collect()).collect(),
            hours: (0..24).map(|_| init()).collect(),
            weekdays: (0..7).map(|_| init()).collect(),
        }
    }
    pub fn map<R>(&self, f: impl Fn(&T) -> R) -> CostHours<R> {
        CostHours {
            cells: self
                .cells
                .iter()
                .map(|row| row.iter().map(&f).collect())
                .collect(),
            hours: self.hours.iter().map(&f).collect(),
            weekdays: self.weekdays.iter().map(&f).collect(),
        }
    }
}

impl CostCalendar {
    pub(crate) fn by_hour<T>(
        &self,
        facts: &[&CostFact],
        empty: impl Fn() -> T,
        add: impl Fn(&mut T, &CostFact),
    ) -> CostHours<T> {
        let mut result = CostHours::fill(empty);
        let mut last = None;
        for fact in facts {
            let (_, day, hour) = last.filter(|(at, _, _)| *at == fact.at).unwrap_or_else(|| {
                let at = self.at(fact.at);
                (
                    fact.at,
                    at.weekday().to_monday_zero_offset() as usize,
                    at.hour() as usize,
                )
            });
            last = Some((fact.at, day, hour));
            add(&mut result.cells[day][hour], fact);
            add(&mut result.hours[hour], fact);
            add(&mut result.weekdays[day], fact);
        }
        result
    }
    pub fn hours(&self, facts: &[&CostFact], limits: usize) -> CostHours<Tally> {
        self.by_hour(
            facts,
            || Tally::zero(limits),
            |sum, fact| sum.add(&fact.tally, 1.),
        )
    }
    /// Compare the same mix of accounts and models against their own rate
    /// over the selected period. A 100-point prior stabilizes sparse hours.
    pub fn against_normal(
        &self,
        facts: &[&CostFact],
        limit: usize,
    ) -> Option<CostHours<Option<f64>>> {
        let mut used = HashMap::new();
        for fact in facts {
            let paid = *fact.tally.paid.get(limit)?;
            if paid <= 0. {
                continue;
            }
            let (points, usd) = used.entry((&fact.account, &fact.model)).or_insert((0., 0.));
            *points += fact.tally.paid_points.get(limit)?;
            *usd += paid;
        }
        if used.len() < 2 {
            return None;
        }
        let amount = self.by_hour(
            facts,
            || (0., 0.),
            |(took, normal), fact| {
                let paid = fact.tally.paid[limit];
                if paid > 0. {
                    let (points, usd) = used[&(&fact.account, &fact.model)];
                    *took += fact.tally.paid_points[limit];
                    *normal += paid * points / usd;
                }
            },
        );
        Some(amount.map(|(took, normal)| {
            (*normal >= RATE_POINTS).then_some(100. * ((took + 100.) / (normal + 100.) - 1.))
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostRow {
    pub key: String,
    pub value: Option<f64>,
    pub share: Option<f64>,
    pub change: String,
    pub tally: Tally,
}

impl CostRow {
    pub fn aside(&self, measure: CostMeasure, rate: bool) -> String {
        if !rate {
            return match self.share {
                None => String::new(),
                Some(s) if s > 0. && s < 0.005 => "<1%".into(),
                Some(s) => format!("{}%", (s * 100.).round()),
            };
        }
        if measure == CostMeasure::Cost {
            if self.tally.hours > 0. {
                hours_text(self.tally.hours)
            } else {
                String::new()
            }
        } else if self.value.is_some() {
            cost_text(self.tally.full_limit(measure), CostMeasure::Cost)
        } else {
            String::new()
        }
    }
}

pub fn cost_rows(
    tallies: &Tallies,
    before: Option<&Tallies>,
    limits: usize,
    measure: CostMeasure,
    rate: bool,
    always: &[String],
) -> Vec<CostRow> {
    let empty = Tally::zero(limits);
    let amount = |t: &Tally| t.value(measure, false).unwrap_or_default();
    let total = tallies.values().map(amount).sum::<f64>();
    let mut keys = tallies
        .iter()
        .filter(|(_, t)| amount(t) > 0.)
        .map(|(k, _)| k)
        .collect::<IndexSet<_>>();
    keys.extend(always);
    let mut rows = keys
        .into_iter()
        .map(|id| {
            let tally = tallies.get(id).unwrap_or(&empty);
            let value = tally.value(measure, rate);
            let was =
                before.and_then(|values| values.get(id).unwrap_or(&empty).value(measure, rate));
            CostRow {
                key: id.clone(),
                value,
                share: (!rate && total != 0.).then(|| amount(tally) / total),
                change: cost_change(value, was),
                tally: tally.clone(),
            }
        })
        .collect::<Vec<_>>();
    rows.sort_by(|a, b| {
        b.value
            .unwrap_or(-1.)
            .total_cmp(&a.value.unwrap_or(-1.))
            .then_with(|| amount(&b.tally).total_cmp(&amount(&a.tally)))
            .then_with(|| a.key.to_lowercase().cmp(&b.key.to_lowercase()))
    });
    rows
}

/// Each series is identified by the visible account or model key. The empty key
/// combines all remaining series as Other, including all their costs.
pub fn top_series(tallies: &Tallies, measure: CostMeasure, most: usize) -> Vec<String> {
    let mut ranked = tallies
        .iter()
        .filter_map(|(key, t)| {
            let v = t.value(measure, false)?;
            (v > 0.).then_some((key, v))
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|(a, n), (b, m)| {
        m.total_cmp(n)
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
    let mut keys = ranked
        .into_iter()
        .map(|(k, _)| k.clone())
        .collect::<Vec<_>>();
    if keys.len() > most {
        keys.truncate(most.saturating_sub(1));
        keys.push(String::new());
    }
    keys
}

pub fn series_parts(
    facts: &[&CostFact],
    limits: usize,
    measure: CostMeasure,
    split: CostSplit,
    series: &[String],
) -> Vec<f64> {
    let mut amounts = IndexMap::new();
    for (key, tally) in tally_by(facts, limits, split, None) {
        let own = if series.contains(&key) {
            key
        } else {
            String::new()
        };
        *amounts.entry(own).or_insert(0.) += tally.value(measure, false).unwrap_or_default();
    }
    series
        .iter()
        .map(|k| amounts.get(k).copied().unwrap_or_default())
        .collect()
}
