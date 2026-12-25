//! What the accounts used (docs/MIGRATION-2.0.md, ticket 14): the bars of their limits and their pace,
//! the panel under the composer, and the reports of costs and of time.
//!
//! How much of each limit every chat and reply used is estimated (estimate/) from what the lists hold
//! of each reply (`records`), off the window's thread and at most every five seconds (state.rs), which
//! also reads an account again once a reply or a title used it and keeps the readings for the next
//! start. The cost report adds the same up (cost/), and a time report reads the one chat it is of
//! (time/). What an account is read as is `Accounts`' (model/accounts.rs). `differential_tests` sets
//! the rules beside 1.x's own code, on data made at random.
mod account;
mod bars;
mod claude_costs;
mod controls;
mod cost;
mod credit_view;
mod credits;
#[cfg(test)]
mod differential_tests;
mod estimate;
mod figures;
mod growing;
mod kept;
mod limits;
mod line;
mod meter;
mod meter_bar;
mod pace;
pub mod panel;
mod pool;
mod pool_bars;
mod pressed;
mod readings;
mod reply;
mod short;
mod shown;
mod spend;
mod state;
mod stripes;
#[cfg(test)]
mod testing;
pub mod time;
mod width;
mod words;

/// Whether a cost report is worked out again and again now.
#[cfg(test)]
pub fn is_reported(cx: &mut App) -> bool {
    state::state(cx).read(cx).costs().is_some()
}

pub use account::{AccountUsage, account};
pub use bars::{Columns, columns};
pub use estimate::records;
pub use limits::Slot;
pub use line::{Share, context_of, limits_of};
pub use panel::{details, panel};
pub use pool_bars::{Overall, overall, together};
pub use reply::{LimitShare, Spend, Total, spend};

use crate::{
    chat::Of,
    model::{HasModel as _, Message, Provider},
};
use gpui_kit::{AnyElement, AnyView, App, IntoElement as _, Pixels, SharedString, Window};

/// Begins what goes on whatever the window shows: the readings this device kept, those read again
/// after a reply, and the estimates. Once, as the window opens; whatever is asked for here begins it
/// too.
pub fn start(cx: &mut App) {
    state::state(cx);
}

/// A bar of a limit so far used, for pictures of any reading.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn pictured_bar(used: f64, guide: Option<f64>, chat: f64, cx: &App) -> AnyElement {
    use crate::look::HasLook as _;
    let shares = meter_bar::Shares {
        used: Some(used),
        guide,
        chat,
    };
    let bar = meter_bar::meter_bar(shares, cx.look().pace_good);
    bar.compact().into_any_element()
}

/// A bar of a time of which so much of a hundred went to the model, for pictures of any time.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn pictured_makeup(model: f64, scale: f64, tall: bool) -> AnyElement {
    use time::{kinds::Family, makeup::makeup_bar};
    let parts = [(Family::Model, model), (Family::Work, 100. - model)];
    let parts = parts.map(|(family, ms)| time::kinds::Share {
        family,
        ms,
        share: ms / 100.,
    });
    let bar = makeup_bar("made", parts.to_vec(), scale);
    let bar = if tall { bar.tall() } else { bar };
    bar.into_any_element()
}

pub use short::{context_line, model_line, tightest};

/// Shows what the account of the open chat has left, as `/usage` does.
pub fn expand(cx: &mut App) {
    if let Some(chat) = cx.model().nav.read(cx).chat().cloned() {
        crate::panel::show_limits(&chat, cx);
    }
}

/// What `messages`, a chat of `provider`, used and cost altogether.
pub fn chat_total(provider: Provider, messages: &[Message]) -> Total {
    let own = claude_costs::by_reply(messages);
    let spend = spend::chat_spend(provider, messages, own.into_iter().flatten());
    Total {
        input: spend.input,
        output: spend.output,
        cost: spend.cost,
    }
}

/// The bars of an account's limits as a row of a picker or a card shows them, and how wide they are.
/// They are in columns beside those of its computer's other accounts, so that a list of these lines
/// up.
pub fn bars(provider: Provider, connection: &str, cx: &mut App) -> Option<(AnyElement, Pixels)> {
    let columns = columns(&bars::listed_with(connection, cx), cx);
    let width = columns.width(cx);
    Some((bars_in(&columns, provider, connection, cx)?, width))
}

/// As `bars`, in the columns of a list of other accounts.
pub fn bars_in(
    columns: &Columns,
    provider: Provider,
    connection: &str,
    cx: &mut App,
) -> Option<AnyElement> {
    bars::bars(provider, connection, Some(columns), cx)
}

/// What the chat used of each limit of its accounts, estimated, each with what the limit is called.
pub fn chat_shares(chat: &str, cx: &App) -> Vec<(String, String)> {
    let Some(usage) = state::held(cx) else {
        return Vec::new();
    };
    let usage = usage.read(cx);
    let uses = usage.estimate().by_chat.get(chat);
    let totals = estimate::totals(uses.map_or(&[][..], Vec::as_slice));
    let rows = estimate::rows(&totals).into_iter();
    rows.map(|row| (row.label.to_string(), row.value.to_string())).collect()
}

/// Where the time of a reply went, at a glance, as the panel under it shows it (TimeReport.svelte),
/// with the button that opens the whole report on it.
pub fn reply_time(of: &Of, _: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let (chat, reply) = (of.chat_id.clone(), of.message.clone());
    let id = SharedString::from(format!("reply-time/{reply}"));
    let opens = move |cx: &mut App| time_report(&chat, Some(&reply), cx);
    Some(time::summary::summary(id, of.read(cx)?, opens).into_any_element())
}

/// Shows where the time of the chat `chat` went, and of its reply `message` where one is named.
pub fn time_report(chat: &SharedString, message: Option<&SharedString>, cx: &mut App) {
    crate::panel::show_time(chat, message, cx);
}

/// The cost report, as the window goes to it.
pub fn cost_report(window: &mut Window, cx: &mut App) -> AnyView {
    cost::page::CostPage::new(window, cx).into()
}
