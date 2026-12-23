//! What replies and chats used and cost, from what they saved (src/lib/spend.ts).
use super::words::{fixed, money};
use crate::model::{AccountUsage, Message, Provider, Usage};

/// Tokens a reply used, each none where nothing told it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tokens {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cached_input: Option<f64>,
    pub reasoning: Option<f64>,
}

impl Tokens {
    fn each(self) -> [Option<f64>; 4] {
        [self.input, self.output, self.cached_input, self.reasoning]
    }

    fn of([input, output, cached_input, reasoning]: [Option<f64>; 4]) -> Self {
        Self {
            input,
            output,
            cached_input,
            reasoning,
        }
    }

    fn reported(usage: &Usage) -> Self {
        Self::of([
            usage.input,
            usage.output,
            usage.cached_input,
            usage.reasoning_output,
        ])
    }
}

/// Whether a reading's counts are its reply's alone, or a Codex thread's running totals that say so.
fn is_scoped(usage: &Usage) -> bool {
    usage.scope.as_deref() == Some("reply")
}

/// The tokens a reply used (`replyTokens`). Codex reports its thread's running totals, which go on
/// across the chat's replies: a reply its runner counted keeps its own beside them, and one saved
/// before that counts how far they moved since `previous`, the usage of the chat's latest earlier
/// reply that reported them, or all of them when one went back, as a new thread's start again from
/// nothing.
pub fn reply_tokens(provider: Provider, usage: Option<&Usage>, previous: Option<&Usage>) -> Tokens {
    let Some(usage) = usage else {
        return Tokens::default();
    };
    let now = Tokens::reported(usage);
    if provider != Provider::Codex {
        return now;
    }
    if let Some(own) = &usage.own {
        return Tokens::of([
            own.input,
            own.output,
            own.cached_input,
            own.reasoning_output,
        ]);
    }
    let previous = previous.filter(|previous| is_scoped(previous));
    let was = previous.map(Tokens::reported);
    let was = was.filter(|was| was.input.is_some());
    let Some(was) = was.filter(|_| is_scoped(usage) && now.input.is_some()) else {
        return now;
    };
    let pairs = || now.each().into_iter().zip(was.each());
    if pairs().any(|(now, was)| matches!((now, was), (Some(now), Some(was)) if now < was)) {
        return now;
    }
    let mut less = pairs().map(|(now, was)| now.map(|now| now - was.unwrap_or(0.)));
    Tokens::of([(); 4].map(|()| less.next().flatten()))
}

/// The usage of the latest reply before the message at `at` that reported tokens
/// (`earlierUsage`).
pub fn earlier_usage(messages: &[Message], at: usize) -> Option<&Usage> {
    let earlier = messages[..at].iter().rev().filter(|m| m.is_reply());
    let mut usages = earlier.filter_map(|message| message.usage.as_ref());
    usages.find(|usage| usage.input.is_some())
}

/// What a chat used and cost altogether.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChatSpend {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cost: Option<f64>,
    pub credits: Option<f64>,
    /// Some of its replies told less.
    pub partial: bool,
}

/// The values that are known, added up; none where none is.
fn sum(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values.flatten().fold(None, |sum: Option<f64>, value| {
        Some(sum.unwrap_or(0.) + value)
    })
}

/// What the replies of a chat of `provider` used and cost (`chatSpend`). `own` are what its Claude
/// replies cost by themselves, in order.
pub fn chat_spend(
    provider: Provider,
    messages: &[Message],
    own: impl Iterator<Item = f64>,
) -> ChatSpend {
    let codex = provider == Provider::Codex;
    let claude = provider == Provider::Claude;
    let replies = || messages.iter().enumerate().filter(|(_, m)| m.is_reply());
    let scoped = |message: &Message| message.usage.as_ref().is_some_and(is_scoped);
    let mut previous: Option<&Usage> = None;
    let tokens: Vec<Tokens> = replies()
        .filter_map(|(_, message)| {
            let earlier = previous;
            if let Some(usage) = message.usage.as_ref().filter(|usage| usage.input.is_some()) {
                previous = Some(usage);
            }
            // Codex replies saved before their usage was scoped hold counts of unknown meaning.
            (!codex || scoped(message))
                .then(|| reply_tokens(provider, message.usage.as_ref(), earlier))
        })
        .collect();
    let latest = replies().next_back().and_then(|(_, m)| m.usage.as_ref());
    let is_missing = |message: &Message| {
        let usage = message.usage.as_ref();
        let has = |of: fn(&Usage) -> Option<f64>| usage.is_some_and(|usage| of(usage).is_some());
        let priced = if codex {
            scoped(message)
        } else {
            has(|usage| usage.cost_usd)
        };
        !has(|usage| usage.input)
            || !has(|usage| usage.output)
            || !priced
            || (claude && !scoped(message))
            || message.is_running()
    };
    let cost = if codex {
        latest.and_then(|usage| usage.session_cost_usd)
    } else if claude {
        sum(own.map(Some))
    } else {
        sum(replies().map(|(_, m)| m.usage.as_ref().and_then(|usage| usage.cost_usd)))
    };
    ChatSpend {
        input: sum(tokens.iter().map(|tokens| tokens.input)),
        output: sum(tokens.iter().map(|tokens| tokens.output)),
        cost,
        credits: latest
            .filter(|_| codex)
            .and_then(|usage| usage.session_credits),
        partial: replies().any(|(_, message)| is_missing(message)),
    }
}

/// What the account's credit balance and extra usage did while a reply ran: readings of the whole
/// account, which other chats may share (`accountChanges`).
pub fn account_changes(observed: Option<&AccountUsage>) -> Vec<(&'static str, String)> {
    let points =
        observed.and_then(|observed| Some((observed.before.as_ref()?, observed.after.as_ref()?)));
    let Some((before, after)) =
        points.filter(|(before, after)| after.checked_at >= before.checked_at)
    else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if let (Some(was), Some(is)) = (before.balance, after.balance) {
        let change: f64 = fixed(is - was, 6).parse().unwrap_or_default();
        let plus = if change >= 0. { "+" } else { "" };
        // JavaScript has no minus zero in words.
        rows.push((
            "Account credit balance",
            format!("{plus}{} credits", change + 0.),
        ));
    }
    if let (Some(was), Some(is), Some(currency)) =
        (before.extra_used, after.extra_used, &before.currency)
        && !currency.is_empty()
        && after.currency.as_ref() == Some(currency)
    {
        // Claude names no reset of this monthly total, so what is seen of it stays apart from what
        // a reply cost, resets included.
        let change = is - was;
        let sign = if change >= 0. { "+" } else { "−" };
        let amount = money(Some(change.abs()), currency);
        rows.push(("Account extra usage", format!("{sign}{amount}")));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn usage(value: Value) -> Usage {
        serde_json::from_value(value).unwrap()
    }

    fn reply(more: Value) -> Message {
        let mut reply = json!({ "id": "a", "role": "assistant", "status": "complete" });
        reply
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(reply).unwrap()
    }

    #[test]
    fn a_codex_reply_counts_from_where_its_thread_was() {
        let first =
            usage(json!({ "scope": "reply", "input": 100, "output": 10, "cachedInput": 40 }));
        let second =
            usage(json!({ "scope": "reply", "input": 300, "output": 25, "cachedInput": 90 }));
        let of = |usage: &Usage, previous| reply_tokens(Provider::Codex, Some(usage), previous);
        let moved = of(&second, Some(&first));
        assert_eq!(moved.each(), [Some(200.), Some(15.), Some(50.), None]);
        // A new thread's counts start again.
        assert_eq!(of(&first, Some(&second)).input, Some(100.));
        assert_eq!(of(&second, None).input, Some(300.));
        let counted = usage(json!({ "scope": "reply", "input": 900, "own": { "input": 7 } }));
        assert_eq!(
            of(&counted, Some(&second)).each(),
            [Some(7.), None, None, None]
        );
        // Claude's are the reply's own as they stand.
        let claude = reply_tokens(Provider::Claude, Some(&second), Some(&first));
        assert_eq!(claude.input, Some(300.));
    }

    #[test]
    fn a_chat_adds_up_what_its_replies_told() {
        let replies = [
            reply(
                json!({ "usage": { "scope": "reply", "input": 10, "output": 2, "costUsd": 0.5 } }),
            ),
            reply(
                json!({ "usage": { "scope": "reply", "input": 20, "output": 3, "costUsd": 0.25 } }),
            ),
        ];
        let spend = chat_spend(Provider::Claude, &replies, [0.5, 0.25].into_iter());
        let whole = ChatSpend {
            input: Some(30.),
            output: Some(5.),
            cost: Some(0.75),
            ..ChatSpend::default()
        };
        assert_eq!(spend, whole);
        // One without a count leaves the sum incomplete, never zero.
        let less = [reply(json!({}))];
        let spend = chat_spend(Provider::Claude, &less, std::iter::empty());
        assert_eq!((spend.input, spend.cost, spend.partial), (None, None, true));
        let codex = [
            reply(json!({ "usage": { "scope": "session", "input": 999, "output": 9 } })),
            reply(json!({ "usage": { "scope": "reply", "input": 100, "output": 10 } })),
            reply(
                json!({ "usage": { "scope": "reply", "input": 150, "output": 14,
                "sessionCredits": 2.5, "sessionCostUsd": 0.1 } }),
            ),
        ];
        let spend = chat_spend(Provider::Codex, &codex, std::iter::empty());
        assert_eq!((spend.input, spend.output), (Some(150.), Some(14.)));
        assert_eq!((spend.cost, spend.credits), (Some(0.1), Some(2.5)));
        assert!(spend.partial);
    }

    #[test]
    fn an_accounts_changes_keep_their_sign() {
        let observed = |before: Value, after: Value| {
            let observed = json!({ "version": 1, "revision": 2, "runId": "r",
                "before": before, "after": after });
            serde_json::from_value::<AccountUsage>(observed).unwrap()
        };
        let point = |at: u64, balance: Value, extra: Value| {
            json!({ "checkedAt": at, "windows": [], "balance": balance, "extraUsed": extra,
                "currency": "USD" })
        };
        let changes = |before, after| account_changes(Some(&observed(before, after)));
        assert_eq!(
            changes(
                point(1, json!(10), json!(3)),
                point(2, json!(8.5), json!(4.25))
            ),
            [
                ("Account credit balance", "-1.5 credits".into()),
                ("Account extra usage", "+$1.25".into()),
            ]
        );
        assert_eq!(
            changes(
                point(1, json!(1), Value::Null),
                point(2, json!(1), Value::Null)
            ),
            [("Account credit balance", "+0 credits".into())]
        );
        assert!(changes(point(2, json!(1), json!(1)), point(1, json!(1), json!(1))).is_empty());
        assert!(account_changes(None).is_empty());
    }
}
