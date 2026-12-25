//! What one reply used and cost, as the footer under it says (ReplyFooter.svelte): its own tokens,
//! its cost by itself, its estimated share of its account's limits, and what the account's credits
//! did while it ran.
use super::{
    credits::CREDIT_USD,
    estimate::{share_label, totals},
    spend::{account_changes, earlier_usage, reply_tokens},
    state,
};
use crate::{
    kit::dollars,
    model::{Chat, Message, Provider},
};
use gpui_kit::{App, SharedString};

/// A share of a limit of an account's that a reply used, estimated.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitShare {
    /// What the limit is called: 5-hour, Weekly.
    pub label: SharedString,
    /// The share as it is written: ≈ 2.4%.
    pub share: SharedString,
    /// Over how many of the limit's windows it ran.
    pub windows: usize,
    /// The account's name, where the reply used limits of several.
    pub account: Option<SharedString>,
}

/// What a reply used and cost, as its footer says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spend {
    /// The reply's own tokens (`replyTokens` in src/lib/spend.ts).
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cached_input: Option<f64>,
    pub reasoning: Option<f64>,
    /// In dollars, by itself where it saved more, and whether the app worked it out from prices
    /// rather than read it.
    pub usd: Option<f64>,
    pub estimated: bool,
    /// The credits of its chat so far, as Codex told them.
    pub credits: Option<f64>,
    /// Its share of each limit of its account's it used, in the order they are listed.
    pub limits: Vec<LimitShare>,
    /// What the account's credits and extra usage did while it ran, each with what it came to
    /// (`accountChanges`).
    pub changes: Vec<(SharedString, SharedString)>,
}

/// What the replies of a chat used and cost altogether, each none where nothing told it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Total {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cost: Option<f64>,
}

/// What the `weight` of a record comes to in dollars, where its provider tells no cost itself: a Codex
/// reply's credits, or a Gemini reply's tokens at list prices, as the report of costs has them.
fn worked_out(provider: Provider, weight: f64) -> Option<f64> {
    match provider {
        Provider::Codex => Some(weight * CREDIT_USD),
        Provider::Gemini => Some(weight),
        Provider::Claude => None,
    }
}

/// A cost as it is written: about so much, where it was worked out from prices.
fn written(usd: f64, worked_out: bool) -> String {
    format!("{}{}", if worked_out { "~" } else { "" }, dollars(usd))
}

impl Spend {
    /// What it cost, as it is written, where that is known.
    pub fn cost(&self) -> Option<String> {
        self.usd.map(|usd| written(usd, self.estimated))
    }
}

/// What the replies of `chat` cost altogether, as it is written, where that is known.
pub fn chat_cost(chat: &Chat) -> Option<String> {
    let told = super::chat_total(chat.settings.provider, &chat.messages).cost;
    let worked = || {
        let records = chat.spent();
        let costs = records
            .iter()
            .filter_map(|own| worked_out(own.provider, own.weight?));
        costs.reduce(|all, own| all + own)
    };
    told.map(|cost| written(cost, false))
        .or_else(|| Some(written(worked()?, true)))
}

/// What the reply `message` of `chat` used and cost.
pub fn spend(chat: &Chat, message: &Message, cx: &App) -> Spend {
    let settings = message.settings.as_deref();
    let provider = settings.map_or(Provider::Claude, |settings| settings.provider);
    let usage = message.usage.as_ref();
    // A Codex reply saved before its runner counted its own takes them from the one before it.
    let counts = provider == Provider::Codex && usage.is_some_and(|usage| usage.own.is_none());
    let place = counts.then(|| {
        let mut messages = chat.messages.iter();
        messages.rposition(|known| known.id == message.id)
    });
    let earlier = place
        .flatten()
        .and_then(|at| earlier_usage(&chat.messages, at));
    let tokens = reply_tokens(provider, usage, earlier);
    let run = message.run_id.as_ref().unwrap_or(&message.id);
    let weight = {
        let records = chat.spent();
        let mut records = records.iter().rev();
        records
            .find(|record| record.run == *run)
            .and_then(|own| own.weight)
    };
    let own = weight.filter(|_| chat.settings.provider == Provider::Claude);
    let reported = usage.and_then(|usage| usage.cost_usd);
    let told = own.filter(|_| reported.is_some()).or(reported);
    let worked = weight.filter(|_| told.is_none());
    let worked = worked.and_then(|weight| worked_out(provider, weight));
    let estimate = state::held(cx);
    let uses = estimate
        .as_ref()
        .and_then(|usage| usage.read(cx).estimate().by_run.get(run));
    let mut used = totals(uses.map_or(&[][..], Vec::as_slice));
    used.retain(|total| total.percent > 0.);
    let first = used.first().map(|total| total.account.key.clone());
    let several = used
        .iter()
        .any(|total| Some(&total.account.key) != first.as_ref());
    let limits = used.into_iter().map(|total| LimitShare {
        label: total.label,
        share: share_label(total.percent).into(),
        windows: total.windows,
        account: Some(total.account.name).filter(|name| several && !name.is_empty()),
    });
    let changes = account_changes(message.account_usage.as_deref()).into_iter();
    Spend {
        input: tokens.input,
        output: tokens.output,
        cached_input: tokens.cached_input,
        reasoning: tokens.reasoning,
        usd: told.or(worked),
        estimated: worked.is_some(),
        credits: usage.and_then(|usage| usage.session_credits),
        limits: limits.collect(),
        changes: changes
            .map(|(label, value)| (label.into(), value.into()))
            .collect(),
    }
}
