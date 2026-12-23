//! What each Claude reply cost by itself, where its saved cost holds more
//! (src/lib/claude-costs.ts, whose rules and figures these are: change both together).
//!
//! Claude Code's running cost goes on within a CLI process and beyond it: a CLI saves its total in
//! the session's transcript as it exits, and the next one to resume or fork that session goes on
//! from there. Replies save where their cost was counted from (`costFrom`). For those from before
//! 2026-12-06, which did not, this reads it from what the chat's replies saved: which of them ran
//! on a CLI of their own, and where its total began, so that the costs left fit what each reply's
//! own tokens cost. The whole chat is decided at once, since one wrong turn would put every later
//! reply wrong. Nothing saved changes.
use crate::{
    format,
    model::{ChatSettings, Message, Usage},
};

/// Claude Code's model name for the messages it writes itself, which ran no request.
pub const SYNTHETIC: &str = "<synthetic>";

/// One Claude reply, as its cost is read. Times are in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Costed {
    /// The cost it saved, in USD; none when its CLI reported no total.
    pub cost: Option<f64>,
    /// The running total that cost was counted from, where it was known.
    pub from: Option<f64>,
    /// What its own tokens cost, without its sub-agents'.
    pub tokens: Option<f64>,
    pub start: f64,
    pub end: f64,
    /// How long its CLI took to be ready, where its time was recorded.
    pub startup: Option<f64>,
}

/// USD per million tokens of cached input, of other input at the price of the hour-long cache
/// Claude Code writes it to, and of output, by model, as Claude Code 2.1.337's own catalog has
/// them. Only replies saved before `costFrom` are priced with it, so it needs no later models.
const PRICES: [(&str, [f64; 3]); 18] = [
    ("opus-5-5", [0.2, 8., 20.]),
    ("opus-5", [0.5, 10., 25.]),
    ("opus-4-8", [0.5, 10., 25.]),
    ("opus-4-7", [0.5, 10., 25.]),
    ("opus-4-6", [0.5, 10., 25.]),
    ("opus-4-5", [0.5, 10., 25.]),
    ("fable-5-2", [0.2, 16., 40.]),
    ("fable-5-1", [0.25, 20., 50.]),
    ("fable-5", [1., 20., 50.]),
    ("mythos-5-2", [0.2, 16., 40.]),
    ("mythos-5-1", [0.25, 20., 50.]),
    ("mythos-5", [1., 20., 50.]),
    ("sonnet-5-5", [0.1, 4., 10.]),
    ("sonnet-5", [0.2, 4., 10.]),
    ("sonnet-4-6", [0.3, 6., 15.]),
    ("sonnet-4-5", [0.3, 6., 15.]),
    ("haiku-5-5", [0.01, 0.2, 0.5]),
    ("haiku-4-5", [0.1, 2., 5.]),
];
const FAST_PRICE: f64 = 2.;

/// A Claude model's line and version as its price is listed: `opus-5-5` for `claude-opus-5-5`,
/// `Opus 5.5` and `claude-opus-5-5-20261001`.
fn listed(model: &str) -> Option<String> {
    let model = model.to_lowercase();
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let named = |line: &str| {
        let mut from = 0;
        while let Some(at) = model[from..].find(line) {
            let at = from + at;
            let rest = &model[at + line.len()..];
            let rest = rest.strip_prefix([' ', '-']).unwrap_or(rest);
            let major = digits(rest);
            if major > 0 {
                let minor = rest[major..].strip_prefix(['.', '-']);
                // One digit alone: more of them are a date.
                let minor = minor.filter(|minor| digits(minor) == 1);
                let minor = minor.map_or(String::new(), |minor| format!("-{}", &minor[..1]));
                return Some((at, format!("{line}-{}{minor}", &rest[..major])));
            }
            from = at + line.len();
        }
        None
    };
    let lines = ["opus", "sonnet", "fable", "haiku", "mythos"];
    let first = lines.into_iter().filter_map(named).min();
    first.map(|(_, name)| name)
}

/// What a reply's own tokens cost, its model named by id or as it shows.
fn token_cost(usage: &Usage, model_name: Option<&str>, fast: bool) -> Option<f64> {
    let reported = usage.model.as_deref();
    let reported = reported.filter(|model| !model.is_empty() && *model != SYNTHETIC);
    let name = listed(reported.or(model_name)?)?;
    let (_, [cached_price, price, output_price]) =
        PRICES.into_iter().find(|(known, _)| *known == name)?;
    let input = usage.input?;
    let cached = usage.cached_input.unwrap_or(0.).min(input);
    let cost = cached * cached_price
        + (input - cached) * price
        + usage.output.unwrap_or(0.) * output_price;
    Some(if fast { cost * FAST_PRICE } else { cost } / 1e6)
}

/// How a Claude reply ran, beside what it used.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ran<'a> {
    pub model_name: Option<&'a str>,
    pub fast: bool,
    /// When it began, in milliseconds, 0 where that cannot be read.
    pub start: f64,
    pub duration_ms: Option<f64>,
    pub startup: Option<f64>,
}

impl Costed {
    /// A Claude reply's cost as it was saved, and what tells its own part; none where its usage is
    /// not the reply's.
    pub fn of(usage: Option<&Usage>, ran: Ran) -> Option<Self> {
        let usage = usage.filter(|usage| usage.scope.as_deref() == Some("reply"))?;
        Some(Self {
            cost: usage.cost_usd,
            from: usage.cost_from,
            tokens: token_cost(usage, ran.model_name, ran.fast),
            start: ran.start,
            end: ran.start + ran.duration_ms.unwrap_or(0.),
            startup: ran.startup,
        })
    }
}

/// What each reply of a chat cost by itself, by its place among the messages, where that is known
/// (`claudeCosts`). Only a Claude chat's, whose replies on another agent tell no cost.
pub fn by_reply(messages: &[Message]) -> Vec<Option<f64>> {
    let costed = |message: &Message| {
        let fast = message.settings.as_deref().is_some_and(ChatSettings::fast);
        let time = message.time_spent.as_deref();
        let startup = time.map(|time| time.spent.get("startup").copied().unwrap_or(0) as f64);
        let ran = Ran {
            model_name: message.model_name.as_deref(),
            fast,
            start: format::parse(&message.created_at).map_or(0., |at| at as f64),
            duration_ms: message.duration_ms,
            startup,
        };
        Costed::of(message.usage.as_ref().filter(|_| message.is_reply()), ran)
    };
    let ran: Vec<Option<Costed>> = messages.iter().map(costed).collect();
    let replies: Vec<Costed> = ran.iter().flatten().copied().collect();
    let mut own = own_costs(&replies).into_iter();
    ran.iter()
        .map(|ran| ran.and_then(|_| own.next()).flatten())
        .collect()
}

/// How likely a reply ran on a CLI of its own rather than on the one the reply before it left: a
/// parked CLI is ready at once and a fresh one takes seconds, and before that was recorded, the
/// longer the chat had rested the likelier its CLI was gone.
fn own_cli(reply: &Costed, previous: Option<&Costed>) -> f64 {
    if let Some(startup) = reply.startup {
        return if startup >= 1000. { 0.97 } else { 0.003 };
    }
    let Some(previous) = previous else {
        return 0.97;
    };
    let idle = ((reply.start - previous.end) / 60_000.).max(0.1);
    (1. / (1. + (120. / idle).powf(1.3))).max(0.03)
}

/// How likely a fresh CLI's total began at the chat's, at an older one, or else at nothing.
const FROM_TOTAL: f64 = 0.87;
const FROM_SAVED: f64 = 0.1;
/// Until v0.9.1 (2026-10-11T15:10:00Z) Agent Studio killed the CLIs it released, and a killed one
/// saves no total.
const SAVED_SINCE: f64 = 1_791_731_400_000.;
const SAVED_BEFORE: f64 = 0.2;

/// How badly a cost fits what the reply's own tokens cost, as a negative logarithm: never below
/// it, most often the same, and above it by whatever sub-agents and compactions cost, the less
/// likely the more. `slack` is how far off the total it was counted from may be.
fn misfit(cost: f64, tokens: Option<f64>, slack: f64) -> f64 {
    if cost < -1e-6 {
        return f64::INFINITY;
    }
    let Some(tokens) = tokens.filter(|tokens| *tokens != 0.) else {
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

/// One reading of the chat so far.
#[derive(Clone, Copy, Debug)]
struct Way {
    /// How unlikely it is, as a sum of negative logarithms.
    off: f64,
    /// The session's running total, and the one last saved in its transcript.
    total: f64,
    saved: f64,
    /// What its last reply cost by itself, and the way there.
    step: usize,
}

struct Step {
    own: Option<f64>,
    before: Option<usize>,
}

/// Readings kept from one reply to the next.
const WAYS: usize = 8;

/// An amount to the cent: whether it is less than nothing, and how much.
type Cents = (bool, i64);

/// An amount as `toFixed(2)` tells amounts apart.
fn cents(value: f64) -> Cents {
    let size = value.abs();
    let whole = (size * 100.).floor();
    // Whether it lies in the upper half, to the last bit.
    let up = size.mul_add(100., -(whole + 0.5)) >= 0.;
    (value < 0., whole as i64 + i64::from(up))
}

/// What each reply of one chat, in order, cost by itself (`ownCosts`).
pub fn own_costs(replies: &[Costed]) -> Vec<Option<f64>> {
    if replies
        .iter()
        .all(|reply| reply.cost.is_none() || reply.from.is_some())
    {
        return replies.iter().map(|reply| reply.cost).collect();
    }
    let mut steps = vec![Step {
        own: None,
        before: None,
    }];
    let mut ways = vec![Way {
        off: 0.,
        total: 0.,
        saved: 0.,
        step: 0,
    }];
    for (at, reply) in replies.iter().enumerate() {
        let fresh = own_cli(reply, at.checked_sub(1).map(|before| &replies[before]));
        let saves = if reply.start >= SAVED_SINCE {
            1.
        } else {
            SAVED_BEFORE
        };
        // Of those that come to the same total and saved the same, the likeliest.
        let mut next: Vec<([Cents; 2], Way)> = Vec::new();
        for way in &ways {
            let mut take = |off: f64, total: f64, saved: f64, own: Option<f64>| {
                let key = [cents(total), cents(saved)];
                let known = next.iter().position(|(known, _)| *known == key);
                let off_there = way.off + off;
                if off == f64::INFINITY || known.is_some_and(|known| next[known].1.off <= off_there)
                {
                    return;
                }
                steps.push(Step {
                    own,
                    before: Some(way.step),
                });
                let found = Way {
                    off: off_there,
                    total,
                    saved,
                    step: steps.len() - 1,
                };
                match known {
                    Some(known) => next[known].1 = found,
                    None => next.push((key, found)),
                }
            };
            let Some(cost) = reply.cost else {
                take(0., way.total + reply.tokens.unwrap_or(0.), way.saved, None);
                continue;
            };
            if let Some(from) = reply.from {
                take(0., from + cost, way.saved, Some(cost));
                continue;
            }
            // On the CLI the reply before it left, whose total its runner knew.
            let went_on = misfit(cost, reply.tokens, 0.) - (1. - fresh).ln();
            take(went_on, way.total + cost, way.saved, Some(cost));
            let mut began = |base: f64, chance: f64| {
                let part = cost - base;
                // A total put together from the replies' costs misses what none of them reported.
                let slack = if base == 0. { 0. } else { 0.02 * base + 3. };
                let own = match reply.tokens.filter(|tokens| *tokens != 0.) {
                    Some(tokens) if part > tokens && part <= tokens + slack => tokens,
                    _ => part.max(0.),
                };
                let off = misfit(part, reply.tokens, slack) - (fresh * chance).ln();
                take(off, cost, cost - own, Some(own));
            };
            let from_total = if way.total > 0. {
                saves * FROM_TOTAL
            } else {
                0.
            };
            let from_saved = if way.saved > 0. {
                saves * FROM_SAVED
            } else {
                0.
            };
            if from_total != 0. {
                began(way.total, from_total);
            }
            // A CLI that ended without saving leaves the next one the total saved before it.
            if from_saved != 0. && (way.saved - way.total).abs() > 0.005 {
                began(way.saved, from_saved);
            }
            began(0., 1. - from_total - from_saved);
        }
        ways = next.into_iter().map(|(_, way)| way).collect();
        ways.sort_by(|one, other| one.off.total_cmp(&other.off));
        ways.truncate(WAYS);
    }
    let mut costs = Vec::with_capacity(replies.len());
    let mut at = ways.first().map(|way| way.step);
    while let Some(step) = at.map(|at| &steps[at])
        && step.before.is_some()
    {
        costs.push(step.own);
        at = step.before;
    }
    costs.reverse();
    costs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_priced_by_its_line_and_version() {
        let named = |model: &str| listed(model).unwrap_or_default();
        assert_eq!(named("claude-opus-5-5"), "opus-5-5");
        assert_eq!(named("Opus 5.5"), "opus-5-5");
        assert_eq!(named("claude-haiku-4-5-20251001"), "haiku-4-5");
        assert_eq!(named("claude-opus-4-20250514"), "opus-4");
        assert_eq!(named("us.anthropic.claude-fable-5-1[1m]"), "fable-5-1");
        assert_eq!(named("opus"), "");
        let usage = Usage {
            model: Some("claude-opus-5-5".into()),
            input: Some(2e6),
            cached_input: Some(1e6),
            output: Some(1e5),
            ..Usage::default()
        };
        assert_eq!(token_cost(&usage, None, false), Some(10.2));
        assert_eq!(token_cost(&usage, None, true), Some(20.4));
    }

    #[test]
    fn costs_counted_from_a_known_total_are_the_replies_own() {
        let known = |cost, from| Costed {
            cost,
            from,
            ..Costed::default()
        };
        let replies = [
            known(Some(2.), Some(0.)),
            known(None, None),
            known(Some(3.), Some(2.)),
        ];
        assert_eq!(own_costs(&replies), [Some(2.), None, Some(3.)]);
        assert!(own_costs(&[]).is_empty());
    }

    #[test]
    fn a_reply_after_its_cli_was_released_leaves_out_what_the_chat_had_cost() {
        let reply = |cost: f64, tokens: f64, minute: f64, startup: f64| Costed {
            cost: Some(cost),
            tokens: Some(tokens),
            start: SAVED_SINCE + minute * 60_000.,
            end: SAVED_SINCE + (minute + 1.) * 60_000.,
            startup: Some(startup),
            ..Costed::default()
        };
        // The third ran on a CLI of its own, which went on from the total of the two before it.
        let replies = [
            reply(4., 4., 0., 3000.),
            reply(2., 2., 10., 100.),
            reply(9., 3., 600., 3000.),
            reply(1., 1., 610., 100.),
        ];
        let own: Vec<f64> = own_costs(&replies).into_iter().flatten().collect();
        assert_eq!(own, [4., 2., 3., 1.]);
    }

    #[test]
    fn amounts_are_told_apart_to_the_cent() {
        assert_eq!(cents(1.005), (false, 100));
        assert_eq!(cents(1.125), (false, 113));
        assert_eq!(cents(-0.001), (true, 0));
        assert_eq!(cents(0.), (false, 0));
    }
}
