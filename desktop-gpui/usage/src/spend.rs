//! Reply-level charges. The constants describe 1.x saved sessions. They do not
//! query provider or account credentials or reinterpret a user's subscription.
use crate::claude_costs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use studio_domain::{Chat, Message, Properties, Provider, Role};

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplyTokens {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached_input: Option<u64>,
    pub reasoning_output: Option<u64>,
}

impl ReplyTokens {
    fn read(usage: &Value) -> Self {
        Self {
            input: usage["input"].as_u64(),
            output: usage["output"].as_u64(),
            cached_input: usage["cachedInput"].as_u64(),
            reasoning_output: usage["reasoningOutput"].as_u64(),
        }
    }
    fn fields(self) -> [Option<u64>; 4] {
        [
            self.input,
            self.output,
            self.cached_input,
            self.reasoning_output,
        ]
    }
}

/// Codex stores cumulative thread counters alongside optional per-turn counters.
/// A drop in any one counter means this reply belongs to a new thread.
pub fn reply_tokens(provider: Provider, usage: &Value, previous: Option<&Value>) -> ReplyTokens {
    if provider != Provider::Codex {
        return ReplyTokens::read(usage);
    }
    if usage["own"].is_object() {
        return ReplyTokens::read(&usage["own"]);
    }
    let now = ReplyTokens::read(usage);
    let Some(prev) = previous.filter(|p| p["scope"] == "reply" && usage["scope"] == "reply") else {
        return now;
    };
    let was = ReplyTokens::read(prev);
    if now.input.is_none()
        || was.input.is_none()
        || now
            .fields()
            .into_iter()
            .zip(was.fields())
            .any(|(a, b)| a.zip(b).is_some_and(|(a, b)| a < b))
    {
        return now;
    }
    let less = |a: Option<u64>, b: Option<u64>| a.map(|value| value - b.unwrap_or_default());
    ReplyTokens {
        input: less(now.input, was.input),
        output: less(now.output, was.output),
        cached_input: less(now.cached_input, was.cached_input),
        reasoning_output: less(now.reasoning_output, was.reasoning_output),
    }
}

pub fn earlier_usage(messages: &[Arc<Message>]) -> HashMap<&str, &Value> {
    let mut previous = None;
    let mut found = HashMap::new();
    for m in messages.iter().filter(|m| m.role == Role::Assistant) {
        if let Some(was) = previous {
            found.insert(m.id.as_str(), was);
        }
        if !m.get("usage")["input"].is_null() {
            previous = Some(m.get("usage"));
        }
    }
    found
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ChatSpend {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cost: Option<f64>,
    pub credits: Option<f64>,
    pub partial: bool,
}

fn accumulate<T: std::ops::AddAssign + Default>(total: &mut Option<T>, part: Option<T>) {
    if let Some(n) = part {
        *total.get_or_insert_with(T::default) += n;
    }
}

pub fn chat_spend(chat: &Chat) -> ChatSpend {
    let mut total = ChatSpend::default();
    let provider = chat.settings.provider;
    let codex = provider == Provider::Codex;
    let mut previous = None;
    let mut latest = &Value::Null;
    for m in chat.messages.iter().filter(|m| m.role == Role::Assistant) {
        let usage = m.get("usage");
        latest = usage;
        let scoped = usage["scope"] == "reply";
        if !codex || scoped {
            let counts = reply_tokens(provider, usage, previous);
            accumulate(&mut total.input, counts.input);
            accumulate(&mut total.output, counts.output);
        }
        if !usage["input"].is_null() {
            previous = Some(usage);
        }
        if provider == Provider::Gemini {
            accumulate(&mut total.cost, usage["costUsd"].as_f64());
        }
        total.partial |= usage["input"].is_null()
            || usage["output"].is_null()
            || (provider != Provider::Gemini && !scoped)
            || (!codex && usage["costUsd"].is_null())
            || m.running();
    }
    if codex {
        total.cost = latest["sessionCostUsd"].as_f64();
        total.credits = latest["sessionCredits"].as_f64();
    } else if provider == Provider::Claude {
        for value in claude_costs(&chat.messages).into_values() {
            accumulate(&mut total.cost, Some(value));
        }
    }
    total
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountChanges {
    pub credits: Option<f64>,
    pub extra: Option<(String, f64)>,
}

/// Raw, signed account-wide changes including billing resets. Do not add them
/// to a reply's own charge.
pub fn account_changes(message: &Message) -> Option<AccountChanges> {
    let usage = message.get("accountUsage");
    let (a, b) = (&usage["before"], &usage["after"]);
    if b["checkedAt"].as_u64()? < a["checkedAt"].as_u64()? {
        return None;
    }
    let delta = |key: &str| Some(b[key].as_f64()? - a[key].as_f64()?);
    // Match Number(delta.toFixed(6)) in the 1.x footer. Multiplying
    // before rounding changes 0.0000005 (stored just below half) into 0.5.
    // An exact half at six decimal places has denominator 2^7 after
    // cancellation, and JS rounds it away from zero rather than to even.
    let credits = delta("balance").and_then(|d| {
        if (d * 64.).fract().abs() == 0.5 {
            Some(d.trunc() + (d.fract() * 1e6).round() / 1e6)
        } else {
            format!("{d:.6}").parse().ok()
        }
    });
    let extra = a["currency"]
        .as_str()
        .filter(|c| !c.is_empty() && b["currency"] == **c)
        .zip(delta("extraUsed"))
        .map(|(c, delta)| (c.to_owned(), delta));
    (credits.is_some() || extra.is_some()).then_some(AccountChanges { credits, extra })
}

type RateCard = &'static [(&'static str, [f64; 3])];
// Fresh input, cached input, output per million. Credits for Codex, USD for Gemini.
const CODEX: RateCard = &[
    ("6.2-astra", [200., 10., 1000.]),
    ("6.2-sol", [50., 2.5, 250.]),
    ("6.1-sol", [50., 2.5, 250.]),
    ("6.1-terra", [25., 1.25, 125.]),
    ("6-astra", [250., 25., 1250.]),
    ("6-sol", [50., 5., 250.]),
    ("6-luna", [2.5, 0.25, 12.5]),
    ("5.6-sol", [125., 12.5, 750.]),
    ("5.6-terra", [50., 5., 300.]),
    ("5.6-luna", [5., 0.5, 30.]),
    ("5.3-codex", [43.75, 4.375, 350.]),
    ("5.2", [43.75, 4.375, 350.]),
];
const GEMINI: RateCard = &[
    ("4-carbon", [4., 0.2, 20.]),
    ("4-neon", [3., 0.15, 15.]),
    ("4-hydrogen", [1.5, 0.075, 7.5]),
    ("4-argon", [4., 0.2, 20.]),
    ("3.8-flash", [0.75, 0.075, 3.75]),
    ("3.6-flash", [0.75, 0.075, 3.75]),
    ("3.5-flash-lite", [0.3, 0.03, 2.5]),
];

fn rates(name: &str, gemini: bool) -> Option<[f64; 3]> {
    let card = if gemini { GEMINI } else { CODEX };
    let normalized = name
        .trim()
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    let name = normalized
        .strip_prefix(if gemini { "gemini-" } else { "gpt-" })
        .unwrap_or(&normalized);
    let name = if gemini {
        ["-low", "-medium", "-high", "-xhigh", "-max"]
            .iter()
            .find_map(|level| name.strip_suffix(level))
            .unwrap_or(name)
    } else {
        name
    };
    if let Some((_, rates)) = card
        .iter()
        .filter(|(key, _)| {
            name.strip_prefix(key)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        })
        .max_by_key(|(k, _)| k.len())
    {
        return Some(*rates);
    }
    let (version, line) = name.split_once('-')?;
    if !version.chars().all(|c| c.is_ascii_digit() || c == '.')
        || version.starts_with('.')
        || version.ends_with('.')
    {
        return None;
    }
    let version = version.parse::<f64>().ok()?;
    let line = if gemini {
        line
    } else {
        line.split(|c: char| !c.is_ascii_lowercase()).next()?
    };
    card.iter()
        .filter_map(|(key, rate)| {
            let (v, l) = key.split_once('-')?;
            let v = v.parse::<f64>().ok()?;
            (l == line).then_some(((v - version).abs(), v, *rate))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)))
        .map(|(_, _, rate)| rate)
}
pub fn codex_rates(model: &str) -> [f64; 3] {
    rates(model, false).unwrap_or([50., 2.5, 250.])
}
pub fn gemini_rates(model: &str) -> Option<[f64; 3]> {
    rates(model, true)
}

/// A Codex reply's weight is in credits. Other providers use USD. A Claude
/// reply predating costFrom needs the context of the whole chat in claude_costs.
pub fn reply_weight(
    provider: Provider,
    usage: &Value,
    previous: Option<&Value>,
    fast: bool,
    model: &str,
) -> Option<f64> {
    if provider == Provider::Gemini {
        let [input, cached, output] = gemini_rates(usage["model"].as_str().unwrap_or(model))?;
        return Some(
            (usage["input"].as_f64()? * input
                + usage["cachedInput"].as_f64().unwrap_or(0.) * cached
                + usage["output"].as_f64()? * output)
                / 1e6,
        );
    }
    if usage["scope"] != "reply" {
        return None;
    }
    if provider == Provider::Claude {
        return usage["costUsd"].as_f64();
    }
    if let Some(credits) = usage["replyCredits"].as_f64().filter(|c| *c > 0.) {
        return Some(credits);
    }
    let own = reply_tokens(provider, usage, previous);
    let [input, cached, output] = codex_rates(usage["model"].as_str().unwrap_or_default());
    let reused = own.cached_input.unwrap_or_default().min(own.input?);
    let credits = ((own.input? - reused) as f64 * input
        + reused as f64 * cached
        + own.output? as f64 * output)
        / 1e6;
    Some(if fast { credits * 2. } else { credits })
}
