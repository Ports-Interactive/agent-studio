//! One time-ordered sweep per limit. Separate measured climbs from the
//! fraction that can be inferred since the last whole-point change.
use super::{Climb, Entry, Limit, LineWeights, RATE_POINTS, Share, same_reset};

pub(super) struct Sample<'a> {
    pub time: f64,
    pub pct: f64,
    pub reset: Option<u64>,
    pub label: &'a str,
    pub model: Option<&'a str>,
}

#[derive(Clone, Copy)]
struct Instance {
    reset: Option<u64>,
    level: f64,
    since: f64,
    last: f64,
}
impl Instance {
    fn begin(reset: Option<u64>, level: f64, time: f64) -> Self {
        Self {
            reset,
            level,
            since: time,
            last: time,
        }
    }
}

struct Sweep<'a, 'b> {
    entries: &'b [Entry<'a>],
    model: Option<&'b str>,
    open: Vec<Entry<'a>>,
}

impl<'a> Sweep<'a, '_> {
    fn climb(
        &mut self,
        window: usize,
        instance: Instance,
        to: f64,
        points: Option<f64>,
    ) -> Climb<'a> {
        let end = if points.is_none() {
            to.max(instance.since + 1.)
        } else {
            to
        };
        let start = instance.since.min(end - 1.);
        while let Some((entry, tail)) = self.entries.split_first() {
            if entry.record.start >= end {
                break;
            }
            self.open.push(*entry);
            self.entries = tail;
        }
        self.open.retain(|entry| entry.end > start - 1.);
        let mut shared = self
            .open
            .iter()
            .filter(|e| e.record.start < end && e.end > start)
            .map(|&entry| Share {
                entry,
                cost: entry.record.worked_seconds(entry.end, start, end),
            })
            .collect::<Vec<_>>();
        if shared.iter().any(|s| s.cost > 0.) {
            shared.retain(|s| s.cost > 0.);
        }
        if let Some(model) = self.model {
            let matches = |s: &Share<'_>| s.entry.record.model.contains(model);
            if points.is_none() || shared.iter().any(matches) {
                shared.retain(matches);
            }
        }
        if points.is_none() {
            shared.retain(|s| s.entry.record.weight.is_some());
        }
        let priced = shared.iter().all(|s| s.entry.record.weight.is_some());
        if priced {
            for share in &mut shared {
                share.cost = share.entry.record.weight.unwrap_or_default() * share.cost
                    / share.entry.worked.max(1.);
            }
        }
        Climb {
            start,
            end,
            window,
            points: points.unwrap_or_default(),
            left: 1.,
            reset: instance.reset,
            priced,
            shared,
        }
    }
}

impl<'a> Limit<'a> {
    pub fn trace(&mut self, entries: &[Entry<'a>], samples: &[Sample<'_>], model: Option<&str>) {
        let mut sweep = Sweep {
            entries,
            model,
            open: Vec::new(),
        };
        let mut instance: Option<Instance> = None;
        for x in samples {
            let Some(reset) = x.reset else {
                if x.pct == 0. {
                    self.windows += 1;
                    instance = Some(Instance::begin(None, 0., x.time));
                }
                continue;
            };
            if let Some(current) = instance.as_mut().filter(|i| same_reset(i.reset, x.reset)) {
                if x.pct > current.level {
                    let climb = sweep.climb(
                        self.windows - 1,
                        *current,
                        x.time,
                        Some(x.pct - current.level),
                    );
                    if !climb.shared.is_empty() {
                        self.climbs.push(climb);
                    }
                    current.level = x.pct;
                    current.since = x.time;
                } else if x.pct < current.level - 5. {
                    // Providers sometimes return part of a window. Preserve the
                    // historical allocation and reduce only the remaining share.
                    for climb in self
                        .climbs
                        .iter_mut()
                        .rev()
                        .take_while(|c| same_reset(c.reset, current.reset))
                    {
                        climb.left *= x.pct / current.level;
                    }
                    self.windows += 1;
                    *current = Instance::begin(current.reset, x.pct, x.time);
                }
                current.last = current.last.max(x.time);
                continue;
            }
            if instance.and_then(|i| i.reset).is_some_and(|r| reset < r) {
                continue;
            }
            let from = instance.filter(|_| x.pct > 0.).and_then(|i| match i.reset {
                None => Some(i.last),
                Some(r) if r as f64 <= x.time * 1000. => Some(i.last.max(r as f64 / 1000.)),
                _ => None,
            });
            self.windows += 1;
            instance = Some(Instance::begin(x.reset, x.pct, x.time));
            if let Some(from) = from {
                let climb = sweep.climb(
                    self.windows - 1,
                    Instance::begin(x.reset, 0., from),
                    x.time,
                    Some(x.pct),
                );
                if !climb.shared.is_empty() {
                    self.climbs.push(climb);
                }
            }
        }
        if let Some(i) = instance.filter(|i| i.reset.is_some()) {
            self.pending = Some(sweep.climb(self.windows - 1, i, i.last, None));
        }
    }

    pub fn split(
        &self,
        lines: Option<&LineWeights>,
        mut charge: impl FnMut(&Share<'a>, &Climb<'a>, f64, bool),
    ) {
        let mut rates = vec![(0., 0.); self.windows];
        let weighted = |share: &Share<'a>| {
            share.cost
                * lines
                    .and_then(|m| m.get(share.entry.line))
                    .copied()
                    .unwrap_or(1.)
        };
        let alone = |climb: &Climb<'a>| {
            climb.shared.first().is_some_and(|first| {
                climb
                    .shared
                    .iter()
                    .all(|s| s.entry.record.conversation_id == first.entry.record.conversation_id)
            })
        };
        for climb in &self.climbs {
            let cost = |s: &Share<'a>| if climb.priced { weighted(s) } else { s.cost };
            let sum = climb.shared.iter().map(cost).sum::<f64>();
            if sum > 0. && climb.priced {
                let (points, cost) = &mut rates[climb.window];
                *points += climb.points;
                *cost += sum;
            }
            let solo = alone(climb);
            for share in &climb.shared {
                let part = if sum <= 0. {
                    climb.points / climb.shared.len() as f64
                } else {
                    climb.points * cost(share) / sum
                };
                charge(share, climb, part, solo);
            }
        }
        let Some(pending) = &self.pending else {
            return;
        };
        let Some((points, cost)) = rates.into_iter().rev().find(|(p, _)| *p >= RATE_POINTS) else {
            return;
        };
        if cost <= 0. {
            return;
        }
        let rate = points / cost;
        let estimate = pending.shared.iter().map(weighted).sum::<f64>() * rate;
        if estimate <= 0. {
            return;
        }
        let scale = rate * (0.99 / estimate).min(1.);
        let solo = alone(pending);
        for share in &pending.shared {
            charge(share, pending, weighted(share) * scale, solo);
        }
    }
}
