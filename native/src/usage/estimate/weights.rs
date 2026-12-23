//! How much of a limit a unit of each model line's cost uses, where the user's own climbs show it
//! (`lineWeights` in src/lib/limit-use.ts): a dollar of Fable took twice the points of a dollar of
//! Opus on their weekly limits.
use super::{
    RATE_POINTS,
    climbs::{LimitClimbs, lines_of},
};
use gpui_kit::SharedString;
use std::sync::Arc;

/// How strongly each line's weight is held at the weight of the line that cost the most: as if this
/// many points had been seen at that weight.
const PRIOR_POINTS: f64 = 10.;
/// The parts a limit's climbs are cut into, in the order they ended, to test its weights.
const TEST_PARTS: usize = 5;
/// How much closer, in Poisson deviance, the weights' predictions must come than cost alone, for
/// each weight they fit: AIC's two, so that a few climbs that happen to favour them do not.
const TEST_MARGIN: f64 = 2.;
const FIT_ROUNDS: usize = 1000;

/// The lines whose replies are taken to use a limit alike.
const LINES: [&str; 9] = [
    "opus", "sonnet", "fable", "haiku", "mythos", "astra", "sol", "luna", "terra",
];

/// A model's line: `claude-fable-5-2` is Fable's, `gpt-6.2-sol` Sol's (`lineOf`).
pub fn line_of(model: &SharedString) -> SharedString {
    let is_letter = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_lowercase);
    let bytes = model.as_bytes();
    let found = LINES.into_iter().filter_map(|line| {
        let mut places = model.match_indices(line).map(|(at, _)| at);
        let at = places.find(|at| {
            let before = at.checked_sub(1).map(|before| &bytes[before]);
            !is_letter(before) && !is_letter(bytes.get(at + line.len()))
        })?;
        Some((at, line))
    });
    match found.min() {
        Some((_, line)) => line.into(),
        None => model.clone(),
    }
}

/// The weight of each line's cost, 1 for the one that cost the most.
#[derive(Clone, Debug, PartialEq)]
pub struct Weights(Arc<Vec<(SharedString, f64)>>);

impl Weights {
    pub fn of(&self, line: &str) -> f64 {
        let known = self.0.iter().find(|(known, _)| known == line);
        known.map_or(1., |(_, weight)| *weight)
    }
}

/// The climbs of one limit, on every account of a provider, as weights are fitted to them: those
/// whose replies all had a cost, in the order they ended.
#[derive(Default, PartialEq)]
struct Evidence {
    lines: Vec<SharedString>,
    /// How many windows they built up in, each an account's window of the limit.
    windows: usize,
    climbs: Vec<Priced>,
}

#[derive(PartialEq)]
struct Priced {
    window: usize,
    points: f64,
    /// What each line's replies cost in it.
    costs: Vec<f64>,
}

impl Evidence {
    fn of(limits: &[&LimitClimbs]) -> Self {
        let lines = lines_of(limits);
        let mut climbs: Vec<(f64, Priced)> = Vec::new();
        // Each account's windows follow the windows of the accounts before it.
        let mut windows = 0;
        for limit in limits {
            for climb in limit.found.climbs.iter().filter(|climb| climb.priced) {
                let mut costs = vec![0.; lines.len()];
                let mut any = false;
                for (entry, weight) in climb.shared.iter().zip(&climb.weights) {
                    let line = lines.iter().position(|line| *line == entry.line);
                    if let Some(line) = line.filter(|_| *weight > 0.) {
                        costs[line] += weight;
                        any = true;
                    }
                }
                if any {
                    let priced = Priced {
                        window: windows + climb.window,
                        points: climb.points,
                        costs,
                    };
                    climbs.push((climb.end, priced));
                }
            }
            windows += limit.found.windows;
        }
        climbs.sort_by(|one, other| one.0.total_cmp(&other.0));
        Self {
            lines,
            windows,
            climbs: climbs.into_iter().map(|(_, priced)| priced).collect(),
        }
    }

    /// Weights fitted to the limit's first `count` climbs (`fitLines`): each climb's points are
    /// taken as Poisson, their mean its window's rate times its lines' cost at their weights, the
    /// rate free in each window. Only a window where two lines used the limit tells their weights
    /// apart. Every weight but the most used line's leans towards 1.
    fn fit(&self, count: usize) -> Option<Vec<f64>> {
        let width = self.lines.len();
        let climbs = &self.climbs[..count];
        let mut used = vec![false; self.windows * width];
        for climb in climbs {
            for (line, cost) in climb.costs.iter().enumerate() {
                used[climb.window * width + line] |= *cost > 0.;
            }
        }
        let is_mixed = |window: usize| {
            let lines = &used[window * width..(window + 1) * width];
            lines.iter().filter(|used| **used).count() > 1
        };
        let mixed: Vec<&Priced> = climbs.iter().filter(|c| is_mixed(c.window)).collect();
        if mixed.is_empty() {
            return None;
        }
        let mut spent = vec![0.; width];
        for climb in &mixed {
            for (spent, cost) in spent.iter_mut().zip(&climb.costs) {
                *spent += cost;
            }
        }
        let mut first = 0;
        for line in 1..width {
            if spent[line] > spent[first] {
                first = line;
            }
        }
        let mut weights = vec![1.; width];
        for _ in 0..FIT_ROUNDS {
            let mut rates = vec![(0., 0.); self.windows];
            for climb in &mixed {
                let (points, cost) = &mut rates[climb.window];
                *points += climb.points;
                *cost += climb.cost(Some(&weights));
            }
            let mut up = vec![0.; width];
            let mut down = vec![0.; width];
            for climb in &mixed {
                let whole = climb.cost(Some(&weights));
                let (points, cost) = rates[climb.window];
                let rate = points / cost;
                for (line, cost) in climb.costs.iter().enumerate() {
                    if *cost > 0. {
                        // The points this line's replies built up in the climb, and what they would
                        // have at 1.
                        up[line] += climb.points * weights[line] * cost / whole;
                        down[line] += rate * cost;
                    }
                }
            }
            let mut change: f64 = 0.;
            for line in (0..width).filter(|line| *line != first) {
                let next = (up[line] + PRIOR_POINTS) / (down[line] + PRIOR_POINTS);
                change = change.max((next / weights[line] - 1.).abs());
                weights[line] = next;
            }
            if change < 1e-6 {
                break;
            }
        }
        Some(weights)
    }

    /// Poisson deviance of climbs `from` to `to` from what their window's earlier climbs predicted:
    /// their rate, once they held `RATE_POINTS`, times the climb's cost at `weights`, or cost alone.
    fn deviance(&self, from: usize, to: usize, weights: Option<&[f64]>) -> f64 {
        let mut seen = vec![(0., 0.); self.windows];
        let mut sum = 0.;
        for (at, climb) in self.climbs[..to].iter().enumerate() {
            let cost = climb.cost(weights);
            let (points, spent) = &mut seen[climb.window];
            if at >= from && *points >= RATE_POINTS {
                let expected = *points / *spent * cost;
                let far = climb.points * (climb.points / expected).ln();
                sum += 2. * (far - (climb.points - expected));
            }
            *points += climb.points;
            *spent += cost;
        }
        sum
    }

    /// The weights the climbs show, used only when those fitted to earlier climbs predicted later
    /// ones better than cost alone (`lineWeights`): the climbs are cut into `TEST_PARTS` parts, and
    /// each after the first is predicted climb by climb from its window's earlier climbs.
    fn weights(&self) -> Option<Weights> {
        let count = self.climbs.len();
        let weights = self.fit(count)?;
        let (mut fitted, mut plain) = (0., 0.);
        for part in 1..TEST_PARTS {
            let from = count * part / TEST_PARTS;
            let to = count * (part + 1) / TEST_PARTS;
            if from >= to {
                continue;
            }
            fitted += self.deviance(from, to, self.fit(from).as_deref());
            plain += self.deviance(from, to, None);
        }
        let better = fitted + TEST_MARGIN * (self.lines.len() - 1) as f64;
        if better.partial_cmp(&plain) != Some(std::cmp::Ordering::Less) {
            return None;
        }
        Some(Weights(Arc::new(
            self.lines.iter().cloned().zip(weights).collect(),
        )))
    }
}

impl Priced {
    fn cost(&self, weights: Option<&[f64]>) -> f64 {
        let costs = self.costs.iter().enumerate();
        costs.fold(0., |sum, (line, cost)| {
            sum + weights.map_or(1., |weights| weights[line]) * cost
        })
    }
}

/// A limit's weights, kept while its climbs stay the same.
#[derive(Default)]
pub struct Fitted {
    evidence: Option<Evidence>,
    weights: Option<Weights>,
}

impl Fitted {
    pub fn refit(&mut self, limits: &[&LimitClimbs]) -> Option<Weights> {
        let evidence = Evidence::of(limits);
        if self.evidence.as_ref() != Some(&evidence) {
            self.weights = evidence.weights();
            self.evidence = Some(evidence);
        }
        self.weights.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_belongs_to_a_line() {
        let line = |model: &str| line_of(&model.to_owned().into()).to_string();
        assert_eq!(line("claude-fable-5-2"), "fable");
        assert_eq!(line("gpt-6.2-sol"), "sol");
        assert_eq!(line("opus 5.5"), "opus");
        assert_eq!(line("solar-9"), "solar-9");
        assert_eq!(line(""), "");
    }
}
