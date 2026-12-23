//! The climbs of a limit of an account and the replies that ran while each built up, and what each
//! of those replies takes of them.
use super::{
    AccountKey, RATE_POINTS,
    records::{Limit, Record},
    same_reset,
    weights::Weights,
};
use crate::model::Provider;
use gpui_kit::SharedString;
use std::{collections::HashSet, sync::Arc};

/// A share that falls by more than this before its window ends was given back by the provider, as
/// the user's weekly limits were 11 times, by 22 to 96 points. Their readings never fell by less.
const GIVEN_BACK: f64 = 5.;

/// How many seconds a reply that ran from `start` to `end` worked between two moments: those it ran
/// there without waiting (`workedSeconds`).
pub fn worked(run: (f64, f64), waits: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let (from, to) = (run.0.max(from), run.1.min(to));
    if to <= from {
        return 0.;
    }
    let waited =
        |seconds: f64, wait: &(f64, f64)| seconds - (wait.1.min(to) - wait.0.max(from)).max(0.);
    waits.iter().fold(to - from, waited).max(0.)
}

/// A reply of an account, how many seconds it worked, and its model's line.
#[derive(Clone)]
pub struct Entry<'a> {
    pub record: &'a Record,
    pub start: f64,
    pub end: f64,
    pub worked: f64,
    pub line: SharedString,
}

impl<'a> Entry<'a> {
    pub fn new(record: &'a Record, now: f64, line: SharedString) -> Self {
        let start = record.start;
        let end = start.max(record.end.unwrap_or(now));
        Self {
            record,
            start,
            end,
            worked: worked((start, end), &record.waits, start, end),
            line,
        }
    }

    fn worked_in(&self, from: f64, to: f64) -> f64 {
        worked((self.start, self.end), &self.record.waits, from, to)
    }

    /// What it cost in a stretch, its cost spread evenly over the time it worked, or how long it
    /// worked in it where a cost is unknown.
    fn weigh(&self, from: f64, to: f64, priced: bool) -> f64 {
        let worked = self.worked_in(from, to);
        match self.record.weight.filter(|_| priced) {
            Some(cost) => cost * worked / self.worked.max(1.),
            None => worked,
        }
    }
}

/// A limit's share used, as one reading had it.
#[derive(Clone, Copy)]
pub struct Sample<'a> {
    pub at: f64,
    pub percent: f64,
    pub reset: Option<f64>,
    pub limit: &'a Arc<Limit>,
}

/// A stretch in which a limit's share climbed, and what of it each reply running there cost.
pub struct Climb<'a> {
    pub points: f64,
    /// How much of them the share still holds, from 0 to 1.
    pub left: f64,
    pub reset: Option<f64>,
    /// The window it built up in, counted within the account's limit, anew once some was given
    /// back.
    pub window: usize,
    /// When the share moved before, and when it moved.
    pub start: f64,
    pub end: f64,
    pub shared: Vec<Entry<'a>>,
    /// What each of those cost in it, or how long each worked there when a cost is unknown.
    pub weights: Vec<f64>,
    pub priced: bool,
}

/// What was found of a limit: its climbs, how many windows they built up in, and the replies with a
/// cost that ran since its share last moved.
#[derive(Default)]
pub struct Found<'a> {
    pub climbs: Vec<Climb<'a>>,
    pub windows: usize,
    pub pending: Option<Climb<'a>>,
}

/// One limit of an account.
pub struct LimitClimbs<'a> {
    pub account: AccountKey,
    pub provider: Provider,
    pub id: SharedString,
    pub label: SharedString,
    pub found: Found<'a>,
}

/// The replies that run in each stretch. Stretches only move later, so one sweep finds them all.
struct Sweep<'e, 'a> {
    entries: &'e [Entry<'a>],
    next: usize,
    open: Vec<usize>,
    model: Option<&'e str>,
}

impl<'e, 'a> Sweep<'e, 'a> {
    /// The replies running between two moments, and which of them ran the model the limit is of.
    fn running(&mut self, from: f64, to: f64) -> (Vec<&'e Entry<'a>>, Vec<&'e Entry<'a>>) {
        while self.next < self.entries.len() && self.entries[self.next].start < to {
            self.open.push(self.next);
            self.next += 1;
        }
        let entries = self.entries;
        self.open.retain(|at| entries[*at].end > from - 1.);
        let open = self.open.iter().map(|at| &entries[*at]);
        let there: Vec<_> = open
            .filter(|entry| entry.start < to && entry.end > from)
            .collect();
        // A reply that only waited through the stretch used nothing in it, unless none worked then.
        let works = |entry: &&&Entry| entry.worked_in(from, to) > 0.;
        let working: Vec<_> = there.iter().filter(works).copied().collect();
        let active = if working.is_empty() { there } else { working };
        let matching = match self.model {
            Some(model) => active
                .iter()
                .filter(|entry| entry.record.model.contains(model))
                .copied()
                .collect(),
            None => Vec::new(),
        };
        (active, matching)
    }
}

/// The window of a limit its share is in.
struct Instance {
    reset: Option<f64>,
    level: f64,
    since: f64,
    last: f64,
}

/// Finds the climbs of one limit of an account and the replies running while each built up
/// (`findClimbs`). `entries` are the account's replies by when they began, `samples` the limit's
/// readings by time.
pub fn find<'a>(entries: &[Entry<'a>], samples: &[Sample], model: Option<&str>) -> Found<'a> {
    let mut sweep = Sweep {
        entries,
        next: 0,
        open: Vec::new(),
        model,
    };
    let mut found = Found::default();
    fn share<'a>(
        sweep: &mut Sweep<'_, 'a>,
        found: &mut Found<'a>,
        points: f64,
        (from, to): (f64, f64),
        reset: Option<f64>,
    ) {
        let from = if to - from < 1. { to - 1. } else { from };
        let (active, matching) = sweep.running(from, to);
        // A model's limit climbs with that model's replies, or with another's sub-agents.
        let shared = if matching.is_empty() {
            active
        } else {
            matching
        };
        if shared.is_empty() {
            return;
        }
        let priced = shared.iter().all(|entry| entry.record.weight.is_some());
        found.climbs.push(Climb {
            points,
            left: 1.,
            reset,
            window: found.windows - 1,
            start: from,
            end: to,
            weights: shared.iter().map(|e| e.weigh(from, to, priced)).collect(),
            shared: shared.into_iter().cloned().collect(),
            priced,
        });
    }
    let begin = |found: &mut Found, reset: Option<f64>, level: f64, at: f64| {
        found.windows += 1;
        Instance {
            reset,
            level,
            since: at,
            last: at,
        }
    };
    let mut instance: Option<Instance> = None;
    for sample in samples {
        let (at, percent) = (sample.at, sample.percent);
        let Some(reset) = sample.reset else {
            // The window has not started: the account's next use starts it.
            if percent == 0. {
                instance = Some(begin(&mut found, None, 0., at));
            }
            continue;
        };
        if let Some(now) = &mut instance
            && same_reset(Some(reset), now.reset)
        {
            if percent > now.level {
                let (points, stretch) = (percent - now.level, (now.since, at));
                share(&mut sweep, &mut found, points, stretch, now.reset);
                now.level = percent;
                now.since = at;
            } else if percent < now.level - GIVEN_BACK {
                // The window goes on from there. What the share still holds is taken to be as much
                // of each climb before.
                let left = percent / now.level;
                let climbs = found.climbs.iter_mut().rev();
                for climb in climbs.take_while(|climb| same_reset(climb.reset, now.reset)) {
                    climb.left *= left;
                }
                *now = begin(&mut found, now.reset, percent, at);
            }
            now.last = now.last.max(at);
            continue;
        }
        let before = instance.as_ref();
        // A reading of a window already over, read late.
        if before
            .and_then(|before| before.reset)
            .is_some_and(|before| reset < before)
        {
            continue;
        }
        // A window that began since the last reading holds what built up since then; one whose
        // predecessor had not ended moved its reset, and what it holds has no known start.
        let from = before.filter(|_| percent > 0.).and_then(|before| {
            let Some(ended) = before.reset else {
                return Some(before.last);
            };
            (ended <= at * 1000.).then(|| before.last.max(ended / 1000.))
        });
        instance = Some(begin(&mut found, Some(reset), percent, at));
        if let Some(from) = from {
            share(&mut sweep, &mut found, percent, (from, at), Some(reset));
        }
    }
    let Some(instance) = instance.filter(|instance| instance.reset.is_some()) else {
        return found;
    };
    let from = instance.since;
    let to = instance.last.max(from + 1.);
    let (active, matching) = sweep.running(from, to);
    let shared = if model.is_some() { matching } else { active };
    let priced = shared
        .into_iter()
        .filter(|entry| entry.record.weight.is_some());
    let shared: Vec<Entry> = priced.cloned().collect();
    found.pending = Some(Climb {
        points: 0.,
        left: 1.,
        reset: instance.reset,
        window: found.windows - 1,
        start: from,
        end: to,
        weights: shared.iter().map(|e| e.weigh(from, to, true)).collect(),
        shared,
        priced: true,
    });
    found
}

/// Points and cost of climbs whose replies all had a cost.
#[derive(Clone, Copy, Default)]
struct Rate {
    points: f64,
    cost: f64,
}

/// Splits a limit's climbs between the replies running while each built up, by what each cost there
/// at its line's weight for the limit, when the limit has weights, and estimates what built up
/// since the share last moved (`splitClimbs`). `tell` hears each reply's part: the climb, its points
/// and what the reply cost in it.
pub fn split<'a>(
    limit: &LimitClimbs<'a>,
    lines: Option<&Weights>,
    mut tell: impl FnMut(&'a Record, &Climb<'a>, f64, Option<f64>),
) {
    let weighed = |climb: &Climb| -> Vec<f64> {
        let pairs = climb.weights.iter().zip(&climb.shared);
        pairs
            .map(|(weight, entry)| match lines {
                Some(lines) => weight * lines.of(&entry.line),
                None => *weight,
            })
            .collect()
    };
    let found = &limit.found;
    let mut rates = vec![Rate::default(); found.windows];
    for climb in &found.climbs {
        let mut weights = match climb.priced {
            true => weighed(climb),
            false => climb.weights.clone(),
        };
        let mut total: f64 = weights.iter().sum();
        if total <= 0. {
            weights = vec![1.; climb.shared.len()];
            total = climb.shared.len() as f64;
        } else if climb.priced {
            let rate = &mut rates[climb.window];
            rate.points += climb.points;
            rate.cost += total;
        }
        for (at, entry) in climb.shared.iter().enumerate() {
            let percent = climb.points * weights[at] / total;
            let cost = climb.priced.then(|| climb.weights[at]);
            tell(entry.record, climb, percent, cost);
        }
    }
    // What built up since the share last moved is under a point. It is estimated at the rate of
    // this window's climbs, or of the latest window before it that had enough.
    let known = rates.iter().rev().find(|rate| rate.points >= RATE_POINTS);
    let (Some(pending), Some(known)) = (&found.pending, known.filter(|rate| rate.cost > 0.)) else {
        return;
    };
    let weights = weighed(pending);
    let rate = known.points / known.cost;
    let estimate = weights.iter().sum::<f64>() * rate;
    if estimate <= 0. {
        return;
    }
    let scale = rate * (0.99 / estimate).min(1.);
    for (at, entry) in pending.shared.iter().enumerate() {
        let cost = Some(pending.weights[at]);
        tell(entry.record, pending, weights[at] * scale, cost);
    }
}

/// The lines whose replies had a cost in the climbs of these limits, in the order they are first
/// met.
pub fn lines_of(limits: &[&LimitClimbs]) -> Vec<SharedString> {
    let mut met = HashSet::new();
    let climbs = limits.iter().flat_map(|limit| &limit.found.climbs);
    let priced = climbs.filter(|climb| climb.priced);
    let entries = priced.flat_map(|climb| climb.shared.iter().zip(&climb.weights));
    let costly = entries.filter(|(_, weight)| **weight > 0.);
    costly
        .filter(|(entry, _)| met.insert(entry.line.clone()))
        .map(|(entry, _)| entry.line.clone())
        .collect()
}
