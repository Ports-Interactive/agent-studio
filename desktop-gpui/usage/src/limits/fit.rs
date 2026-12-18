//! How much of a provider's limit a dollar (or a credit) takes on each model
//! line. Fit the 1.x Poisson model per provider + window type. Sparse rows let
//! large histories keep unfamiliar models without allocating a dense table.
use super::{Limit, LineWeights, RATE_POINTS};
use indexmap::IndexSet;
use std::collections::BTreeMap;

const PRIOR_POINTS: f64 = 10.;
const PARTS: usize = 5;
const MARGIN: f64 = 2.;
const FIT_ROUNDS: usize = 1000;

#[derive(Debug, PartialEq)]
struct Row {
    window: usize,
    points: f64,
    costs: Vec<(usize, f64)>,
}
impl Row {
    fn weighted(&self, weights: Option<&[f64]>) -> f64 {
        self.costs
            .iter()
            .map(|&(line, cost)| weights.map_or(cost, |w| w[line] * cost))
            .sum()
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct Evidence {
    lines: IndexSet<String>,
    windows: usize,
    rows: Vec<Row>,
}

impl Evidence {
    pub fn read(limits: &[&Limit<'_>]) -> Self {
        let mut lines = IndexSet::new();
        let mut windows = 0;
        let mut rows = Vec::new();
        for limit in limits {
            for climb in &limit.climbs {
                if !climb.priced {
                    continue;
                }
                let mut costs = BTreeMap::<usize, f64>::new();
                for share in &climb.shared {
                    if share.cost <= 0. {
                        continue;
                    }
                    let line = share.entry.line;
                    let index = lines
                        .get_index_of(line)
                        .unwrap_or_else(|| lines.insert_full(line.to_owned()).0);
                    *costs.entry(index).or_default() += share.cost;
                }
                if !costs.is_empty() {
                    rows.push((
                        climb.end,
                        Row {
                            window: windows + climb.window,
                            points: climb.points,
                            costs: costs.into_iter().collect(),
                        },
                    ));
                }
            }
            windows += limit.windows;
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        Self {
            lines,
            windows,
            rows: rows.into_iter().map(|(_, row)| row).collect(),
        }
    }

    fn fit(&self, count: usize) -> Option<Vec<f64>> {
        let rows = &self.rows[..count];
        let width = self.lines.len();
        if width < 2 {
            return None;
        }
        let mut mixed = vec![false; self.windows];
        let mut line = vec![None; self.windows];
        for row in rows {
            for &(index, _) in &row.costs {
                if *line[row.window].get_or_insert(index) != index {
                    mixed[row.window] = true;
                }
            }
        }
        if !mixed.iter().any(|&m| m) {
            return None;
        }
        let mut spent = vec![0.; width];
        let mixed: Vec<_> = rows.iter().filter(|row| mixed[row.window]).collect();
        for row in &mixed {
            for &(index, cost) in &row.costs {
                spent[index] += cost;
            }
        }
        let first = (1..width).fold(0, |a, b| if spent[b] > spent[a] { b } else { a });
        let mut weights = vec![1.; width];
        let mut window_points = vec![0.; self.windows];
        let mut window_cost = vec![0.; self.windows];
        let mut up = vec![0.; width];
        let mut down = vec![0.; width];
        let mut sums = vec![0.; mixed.len()];
        for row in &mixed {
            window_points[row.window] += row.points;
        }
        for _ in 0..FIT_ROUNDS {
            window_cost.fill(0.);
            for (row, sum) in mixed.iter().zip(&mut sums) {
                *sum = row.weighted(Some(&weights));
                window_cost[row.window] += *sum;
            }
            up.fill(0.);
            down.fill(0.);
            for (row, at) in mixed.iter().zip(&sums) {
                let rate = window_points[row.window] / window_cost[row.window];
                for &(index, cost) in &row.costs {
                    up[index] += row.points * weights[index] * cost / at;
                    down[index] += rate * cost;
                }
            }
            let mut change = 0_f64;
            for index in 0..width {
                if index == first {
                    continue;
                }
                let next = (up[index] + PRIOR_POINTS) / (down[index] + PRIOR_POINTS);
                change = change.max((next / weights[index] - 1.).abs());
                weights[index] = next;
            }
            if change < 1e-6 {
                break;
            }
        }
        Some(weights)
    }

    fn deviance(&self, from: usize, to: usize, weights: Option<&[f64]>) -> f64 {
        let mut points = vec![0.; self.windows];
        let mut cost = vec![0.; self.windows];
        let mut sum = 0.;
        for (i, row) in self.rows[..to].iter().enumerate() {
            let at = row.weighted(weights);
            let w = row.window;
            if i >= from && points[w] >= RATE_POINTS {
                let expected = points[w] / cost[w] * at;
                sum += 2. * (row.points * (row.points / expected).ln() - (row.points - expected));
            }
            points[w] += row.points;
            cost[w] += at;
        }
        sum
    }

    /// Use fitted weights only when earlier climbs predict later ones better
    /// than equal costs across model lines.
    pub fn weights(&self) -> Option<LineWeights> {
        let count = self.rows.len();
        let all = self.fit(count)?;
        let (mut fitted, mut plain) = (0., 0.);
        for part in 1..PARTS {
            let from = count * part / PARTS;
            let to = count * (part + 1) / PARTS;
            if from >= to {
                continue;
            }
            fitted += self.deviance(from, to, self.fit(from).as_deref());
            plain += self.deviance(from, to, None);
        }
        if fitted + MARGIN * ((self.lines.len() - 1) as f64) < plain {
            Some(self.lines.iter().cloned().zip(all).collect())
        } else {
            None
        }
    }
}
