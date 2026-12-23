//! What one reply used and cost, as the footer under it says (ReplyFooter.svelte): its own tokens,
//! its cost by itself, its estimated share of its account's limits, and what the account's credits
//! did while it ran.
use super::{
    estimate::{share_label, totals},
    spend::{account_changes, earlier_usage, reply_tokens},
    state,
};
use crate::model::{Chat, Message, Provider};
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
    let own = (chat.settings.provider == Provider::Claude).then(|| {
        let records = chat.spent();
        let mut records = records.iter().rev();
        records.find(|record| record.run == *run)?.weight
    });
    let reported = usage.and_then(|usage| usage.cost_usd);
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
        usd: own.flatten().filter(|_| reported.is_some()).or(reported),
        estimated: false,
        credits: usage.and_then(|usage| usage.session_credits),
        limits: limits.collect(),
        changes: changes
            .map(|(label, value)| (label.into(), value.into()))
            .collect(),
    }
}
