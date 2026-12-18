//! The full set of derived values needed for CostReport.svelte's controls and
//! charts. All series and each hit-testable hour carry stable lookup keys.
use super::*;
use crate::account_key;
use std::collections::HashMap;
use studio_domain::Fleet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostChoices {
    pub range: CostRange,
    pub measure: String,
    pub rate: bool,
    pub split: CostSplit,
    pub account: String,
    pub model: String,
}
impl Default for CostChoices {
    fn default() -> Self {
        Self {
            range: CostRange::Week,
            measure: "cost".into(),
            rate: false,
            split: CostSplit::Account,
            account: String::new(),
            model: String::new(),
        }
    }
}
impl CostChoices {
    pub fn filter(&self) -> CostFilter {
        CostFilter {
            account: self.account.clone(),
            model: self.model.clone(),
        }
    }
    pub fn effective_split(&self) -> Option<CostSplit> {
        match (self.account.is_empty(), self.model.is_empty()) {
            (false, false) => None,
            (false, true) => Some(CostSplit::Model),
            (true, false) => Some(CostSplit::Account),
            _ => Some(self.split),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostTile {
    pub key: String,
    pub name: String,
    pub measure: CostMeasure,
    pub value: Option<f64>,
    pub unit: String,
    pub change: String,
    pub title: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostColumn {
    pub start: i64,
    pub end: i64,
    pub mark: String,
    pub title: String,
    pub total: Option<f64>,
    pub parts: Vec<f64>,
    pub note: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostHour {
    pub value: Option<f64>,
    pub note: Option<String>,
    pub parts: Vec<(String, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostReport {
    pub has_facts: bool,
    pub choices: CostChoices,
    pub period: CostPeriod,
    pub measure: CostMeasure,
    pub measure_name: String,
    pub rate_name: String,
    pub shown_name: String,
    pub split: Option<CostSplit>,
    pub tiles: Vec<CostTile>,
    pub total: Tally,
    pub accounts: Vec<CostRow>,
    pub models: Vec<CostRow>,
    pub legends: CostLegends,
    pub series: Vec<String>,
    pub columns: Vec<CostColumn>,
    pub unit: CostUnit,
    pub hours: CostHours<CostHour>,
    pub normal: bool,
    pub missing: Uncounted,
    pub timed_since: Option<i64>,
    /// Legacy costs exist in the selection but the workspace has never recorded hours.
    pub hours_unknown: bool,
}

fn measure_name(key: &str) -> String {
    if key == "cost" {
        "Estimated cost".into()
    } else {
        format!("{key} limit")
    }
}

impl CostFacts {
    pub fn report(
        &self,
        choices: &CostChoices,
        fleet: &Fleet,
        colors: &HashMap<String, String>,
        now_ms: u64,
        plot_width: usize,
    ) -> CostReport {
        self.report_in(
            choices,
            fleet,
            colors,
            now_ms,
            plot_width,
            &CostCalendar::default(),
        )
    }

    pub fn report_in(
        &self,
        choices: &CostChoices,
        fleet: &Fleet,
        colors: &HashMap<String, String>,
        now_ms: u64,
        plot_width: usize,
        calendar: &CostCalendar,
    ) -> CostReport {
        let period = calendar.period(choices.range, self, now_ms);
        let n = self.limits.len();
        let measure = self
            .limits
            .iter()
            .position(|k| k == &choices.measure)
            .map_or(CostMeasure::Cost, CostMeasure::Limit);
        let rate = choices.rate;
        let filter = choices.filter();
        let shown = self.in_period(period.span, &filter);
        let split = choices.effective_split();
        let whole = tally_of(
            &self.in_period(period.span, &CostFilter::default()),
            n,
            None,
        );
        let total = tally_of(&shown, n, None);
        let earlier = period
            .before
            .map(|p| tally_of(&self.in_period(p, &filter), n, Some(p.to)));
        let ever = tally_of(
            &self.in_period(
                CostSpan {
                    from: 0,
                    to: i64::MAX,
                },
                &filter,
            ),
            n,
            None,
        );
        let mut tiles = Vec::new();
        let tile_keys = std::iter::once(("cost", CostMeasure::Cost)).chain(
            self.limits
                .iter()
                .enumerate()
                .map(|(i, key)| (key.as_str(), CostMeasure::Limit(i))),
        );
        for (key, metric) in tile_keys {
            if metric != measure && whole.value(metric, false).unwrap_or_default() == 0. {
                continue;
            }
            let value = total.value(metric, rate);
            let was = earlier.as_ref().and_then(|e| e.value(metric, rate));
            let unit = if !rate {
                ""
            } else if metric == CostMeasure::Cost {
                "per hour"
            } else {
                "per $100"
            };
            let title = was.filter(|v| *v != 0.).map(|v| {
                [
                    cost_text(Some(v), metric).as_str(),
                    unit,
                    choices.range.previous(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
            });
            tiles.push(CostTile {
                key: key.into(),
                name: measure_name(key),
                measure: metric,
                value: if ever.value(metric, false).unwrap_or_default() > 0. {
                    value
                } else {
                    None
                },
                unit: if value.is_some() {
                    unit.into()
                } else {
                    String::new()
                },
                change: cost_change(value, was),
                title,
            });
        }
        let name = measure_name(if let CostMeasure::Limit(i) = measure {
            &self.limits[i]
        } else {
            "cost"
        });
        let rate_name = if measure == CostMeasure::Cost {
            "Per hour worked"
        } else {
            "Per $100"
        };
        let shown_name = if rate {
            format!("{name} {}", rate_name.to_lowercase())
        } else {
            name.clone()
        };
        let rows = |by: CostSplit, within: CostFilter, always: &[String]| {
            cost_rows(
                &tally_by(&self.in_period(period.span, &within), n, by, None),
                period
                    .before
                    .map(|p| tally_by(&self.in_period(p, &within), n, by, Some(p.to)))
                    .as_ref(),
                n,
                measure,
                rate,
                always,
            )
        };
        let mut listed = Vec::new();
        let all_accounts = tally_by(
            &self.facts.iter().collect::<Vec<_>>(),
            n,
            CostSplit::Account,
            None,
        );
        for c in &fleet.connections {
            let Some(a) = fleet.account(&c.account_id) else {
                continue;
            };
            let id = account_key(fleet, Some(&c.id), a.provider, None).key;
            if measure == CostMeasure::Cost
                || all_accounts
                    .get(&id)
                    .and_then(|v| v.value(measure, false))
                    .is_some_and(|v| v > 0.)
            {
                listed.push(id);
            }
        }
        if !filter.account.is_empty() {
            listed.push(filter.account.clone());
        }
        let accounts = rows(
            CostSplit::Account,
            CostFilter {
                model: filter.model.clone(),
                ..Default::default()
            },
            &listed,
        );
        let models = rows(
            CostSplit::Model,
            CostFilter {
                account: filter.account.clone(),
                ..Default::default()
            },
            if filter.model.is_empty() {
                &[]
            } else {
                std::slice::from_ref(&filter.model)
            },
        );
        let note = |total: Option<f64>, tally: &Tally| {
            (rate && total.is_some()).then(|| tally.rate_note(measure))
        };
        let mut series = split
            .filter(|_| !rate)
            .map(|key| top_series(&tally_by(&shown, n, key, None), measure, 7))
            .unwrap_or_default();
        if series.len() < 2 {
            series.clear();
        }
        let room = if plot_width > 0 { plot_width / 10 } else { 90 };
        let (unit, buckets) = calendar.buckets(&shown, period, room);
        let columns = buckets
            .iter()
            .map(|b| {
                let (mut mark, title) = calendar.bucket_names(b.start, b.end, unit, buckets.len());
                if unit == CostUnit::Day && b.start <= period.span.to && period.span.to < b.end {
                    mark = "Today".into();
                }
                let tally = tally_of(&b.facts, n, None);
                let total = tally.value(measure, rate);
                CostColumn {
                    start: b.start,
                    end: b.end,
                    mark,
                    title,
                    total,
                    note: note(total, &tally),
                    parts: split
                        .filter(|_| !series.is_empty())
                        .map(|key| series_parts(&b.facts, n, measure, key, &series))
                        .unwrap_or_default(),
                }
            })
            .collect();

        let normal = if let (true, CostMeasure::Limit(i)) = (rate, measure) {
            calendar.against_normal(&shown, i)
        } else {
            None
        };
        let hours = calendar.hours(&shown, n);
        let lines = calendar.by_hour(&shown, Tallies::new, |map, fact| {
            if let Some(split) = split.filter(|_| !rate) {
                let key = fact.key(split);
                if !map.contains_key(key) {
                    map.insert(key.to_owned(), Tally::zero(n));
                }
                map[key].add(&fact.tally, 1.);
            }
        });
        let hour = |t: &Tally, lines: &Tallies, against: Option<Option<f64>>| {
            let value = against.unwrap_or_else(|| t.value(measure, rate));
            let ranked = top_series(lines, measure, 6);
            let mut parts = Vec::new();
            let mut rest = 0.;
            for key in &ranked {
                if let Some(v) = lines.get(key) {
                    parts.push((key.clone(), v.value(measure, false).unwrap_or_default()));
                }
            }
            if ranked.last().is_some_and(String::is_empty) {
                for (k, v) in lines {
                    if !ranked.contains(k) {
                        rest += v.value(measure, false).unwrap_or_default();
                    }
                }
                parts.push((String::new(), rest));
            }
            CostHour {
                value,
                note: note(value, t),
                parts,
            }
        };
        let hours = CostHours {
            hours: (0..24)
                .map(|h| {
                    hour(
                        &hours.hours[h],
                        &lines.hours[h],
                        normal.as_ref().map(|c| c.hours[h]),
                    )
                })
                .collect(),
            weekdays: (0..7)
                .map(|d| {
                    hour(
                        &hours.weekdays[d],
                        &lines.weekdays[d],
                        normal.as_ref().map(|c| c.weekdays[d]),
                    )
                })
                .collect(),
            cells: (0..7)
                .map(|d| {
                    (0..24)
                        .map(|h| {
                            hour(
                                &hours.cells[d][h],
                                &lines.cells[d][h],
                                normal.as_ref().map(|c| c.cells[d][h]),
                            )
                        })
                        .collect()
                })
                .collect(),
        };
        CostReport {
            has_facts: !self.facts.is_empty(),
            choices: choices.clone(),
            period,
            measure,
            measure_name: name,
            rate_name: rate_name.into(),
            shown_name,
            split,
            tiles,
            total,
            accounts,
            models,
            legends: self.legends(fleet, colors),
            series,
            columns,
            unit,
            hours,
            normal: normal.is_some(),
            missing: self.uncounted_replies(period.span, &filter),
            timed_since: self.timed_since(&shown),
            hours_unknown: shown.iter().any(|f| f.tally.usd > 0.)
                && !self.facts.iter().any(|f| f.tally.hours > 0.),
        }
    }
}
