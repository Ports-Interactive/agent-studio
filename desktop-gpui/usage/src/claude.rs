//! Old Claude replies could include a resumed CLI's previous total. Use the
//! chat's sequence and startup times to recover the individual costs, without
//! ever rewriting saved usage. Mirrors src/lib/claude-costs.ts.
use crate::{SYNTHETIC_MODEL, windows::date_ms};
use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, LazyLock};
use studio_domain::{Message, Properties, Role};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CostedReply {
    pub cost: Option<f64>,
    pub from: Option<f64>,
    pub tokens: Option<f64>,
    pub start: f64,
    pub end: f64,
    pub startup: Option<f64>,
}

fn token_cost(usage: &Value, name: &str, fast: bool) -> Option<f64> {
    static MODEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(opus|sonnet|fable|haiku|mythos)[ -]?([0-9]+)(?:[.-]([0-9]+))?").unwrap()
    });
    let model = usage["model"]
        .as_str()
        .filter(|s| !s.is_empty() && *s != SYNTHETIC_MODEL)
        .unwrap_or(name);
    let parts = MODEL.captures(model)?;
    // A suffix like -20260101 is a build date, not a minor version.
    let minor = parts
        .get(3)
        .map(|v| v.as_str())
        .filter(|s| s.len() == 1)
        .unwrap_or("");
    let [cached, write, out] = match (parts[1].to_ascii_lowercase().as_str(), &parts[2], minor) {
        ("opus", "5", "5") => [0.2, 8., 20.],
        ("opus", "5", "") | ("opus", "4", "8" | "7" | "6" | "5") => [0.5, 10., 25.],
        ("fable" | "mythos", "5", "2") => [0.2, 16., 40.],
        ("fable" | "mythos", "5", "1") => [0.25, 20., 50.],
        ("fable" | "mythos", "5", "") => [1., 20., 50.],
        ("sonnet", "5", "5") => [0.1, 4., 10.],
        ("sonnet", "5", "") => [0.2, 4., 10.],
        ("sonnet", "4", "6" | "5") => [0.3, 6., 15.],
        ("haiku", "5", "5") => [0.01, 0.2, 0.5],
        ("haiku", "4", "5") => [0.1, 2., 5.],
        _ => return None,
    };
    let input = usage["input"].as_f64()?;
    let reused = usage["cachedInput"].as_f64().unwrap_or_default().min(input);
    let cost = reused * cached
        + (input - reused) * write
        + usage["output"].as_f64().unwrap_or_default() * out;
    Some((if fast { cost * 2. } else { cost }) / 1e6)
}

pub fn costed_reply(message: &Message, fast: bool) -> Option<CostedReply> {
    let usage = message.get("usage");
    if usage["scope"] != "reply" {
        return None;
    }
    let start = date_ms(&message.created_at).unwrap_or_default() as f64;
    let spent = &message.get("timeSpent")["spent"];
    Some(CostedReply {
        cost: usage["costUsd"].as_f64(),
        from: usage["costFrom"].as_f64(),
        tokens: token_cost(usage, message.string("modelName"), fast),
        start,
        end: start + message.get("durationMs").as_f64().unwrap_or_default(),
        startup: spent
            .is_object()
            .then(|| spent["startup"].as_f64().unwrap_or_default()),
    })
}

fn fresh(reply: &CostedReply, previous: Option<&CostedReply>) -> f64 {
    if let Some(startup) = reply.startup {
        return if startup >= 1000. { 0.97 } else { 0.003 };
    }
    let Some(previous) = previous else {
        return 0.97;
    };
    let minutes = ((reply.start - previous.end) / 60000.).max(0.1);
    (1. / (1. + (120. / minutes).powf(1.3))).max(0.03)
}
fn misfit(cost: f64, tokens: Option<f64>, slack: f64) -> f64 {
    if cost < -1e-6 {
        return f64::INFINITY;
    }
    let Some(tokens) = tokens.filter(|n| *n != 0.) else {
        return 1.;
    };
    if cost < 0.99 * tokens {
        return 8. + 5. * (1. - cost / tokens);
    }
    let over = cost - tokens - slack;
    if over <= 0.02 * tokens {
        0.
    } else {
        3. + 2. * (1. + over / tokens).ln()
    }
}

#[derive(Default, Clone, Copy)]
struct Path {
    loss: f64,
    total: f64,
    saved: f64,
    before: usize,
    own: Option<f64>,
}

/// Match the 1.x toFixed(2) key including 0.125 => 0.13 and 1.005 => 1.00.
fn cents(value: f64) -> u64 {
    if value == 0. {
        return 0;
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let shift = 52 - exponent;
    if shift <= 0 {
        return bits;
    }
    if shift > 64 {
        return 0;
    }
    let significand = (bits & ((1 << 52) - 1)) | (1 << 52);
    ((u128::from(significand) * 100 + (1 << (shift - 1))) >> shift) as u64
}

/// Select the most likely path across the chat. Keep only indexes to earlier
/// choices, so even a long resumed chat can be traversed/dropped iteratively.
pub fn own_costs(replies: &[CostedReply]) -> Vec<Option<f64>> {
    if replies.iter().all(|r| r.cost.is_none() || r.from.is_some()) {
        return replies.iter().map(|r| r.cost).collect();
    }
    const SAVED_SINCE: f64 = 1_791_731_400_000.;
    const WIDTH: usize = 8; // Number of alternative hypotheses in the 1.x estimator.
    let mut paths = vec![Path::default()];
    let mut first = 0;
    for (i, reply) in replies.iter().enumerate() {
        let fresh = fresh(reply, i.checked_sub(1).map(|n| &replies[n]));
        let saves = if reply.start >= SAVED_SINCE { 1. } else { 0.2 };
        let mut next = IndexMap::<(u64, u64), Path>::new();
        for (before, path) in paths.iter().enumerate().skip(first) {
            let mut take = |off: f64, total: f64, saved: f64, own: Option<f64>| {
                if !off.is_finite() {
                    return;
                }
                let key = (cents(total), cents(saved));
                let loss = path.loss + off;
                if next.get(&key).is_none_or(|prior| prior.loss > loss) {
                    next.insert(
                        key,
                        Path {
                            loss,
                            total,
                            saved,
                            before,
                            own,
                        },
                    );
                }
            };
            let Some(cost) = reply.cost else {
                take(
                    0.,
                    path.total + reply.tokens.unwrap_or_default(),
                    path.saved,
                    None,
                );
                continue;
            };
            if let Some(from) = reply.from {
                take(0., from + cost, path.saved, Some(cost));
                continue;
            }
            take(
                misfit(cost, reply.tokens, 0.) - (1. - fresh).ln(),
                path.total + cost,
                path.saved,
                Some(cost),
            );
            let mut began = |base: f64, chance: f64| {
                let part = cost - base;
                let slack = if base != 0. { 0.02 * base + 3. } else { 0. };
                let own = reply
                    .tokens
                    .filter(|t| *t != 0. && part > *t && part <= *t + slack)
                    .unwrap_or(part.max(0.));
                take(
                    misfit(part, reply.tokens, slack) - (fresh * chance).ln(),
                    cost,
                    cost - own,
                    Some(own),
                );
            };
            let total = if path.total > 0. { saves * 0.87 } else { 0. };
            let saved = if path.saved > 0. { saves * 0.1 } else { 0. };
            if total > 0. {
                began(path.total, total);
            }
            if saved > 0. && (path.saved - path.total).abs() > 0.005 {
                began(path.saved, saved);
            }
            began(0., 1. - total - saved);
        }
        if next.is_empty() {
            // Corrupt negative charges must not drop valid data or panic.
            return replies
                .iter()
                .map(|r| r.cost.filter(|c| *c >= 0.))
                .collect();
        }
        first = paths.len();
        next.sort_by(|_, a, _, b| a.loss.total_cmp(&b.loss));
        paths.extend(next.into_values().take(WIDTH));
    }
    let mut costs = Vec::with_capacity(replies.len());
    while first != 0 {
        costs.push(paths[first].own);
        first = paths[first].before;
    }
    costs.reverse();
    costs
}

pub fn claude_costs(messages: &[Arc<Message>]) -> IndexMap<&str, f64> {
    let (ids, costs): (Vec<_>, Vec<_>) = messages
        .iter()
        .filter(|m| m.role == Role::Assistant)
        .filter_map(|m| {
            Some((
                m.id.as_str(),
                costed_reply(m, m.settings.as_ref().is_some_and(|s| s.flag("fastMode")))?,
            ))
        })
        .unzip();
    ids.into_iter()
        .zip(own_costs(&costs))
        .filter_map(|(id, cost)| Some((id, cost?)))
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn cent_rounding_is_stable() {
        assert_eq!(super::cents(0.125), 13);
        assert_eq!(super::cents(1.005), 100);
        assert_eq!(super::cents(1.9), 190);
    }
}
