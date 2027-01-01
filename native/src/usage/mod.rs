//! What the accounts used: the bars of their limits and their pace,
//! the panel under the composer, and the reports of costs and of time.
//!
//! How much of each limit every chat and reply used is estimated (estimate/) from what the lists hold
//! of each reply (`records`), off the window's thread and at most every five seconds (state.rs), which
//! also reads an account again once a reply or a title used it and keeps the readings for the next
//! start. The cost report adds the same up (cost/), and a time report reads the one chat it is of
//! (time/). What an account is read as is `Accounts`' (model/accounts.rs). `differential_tests` sets
//! the rules beside 1.x's own code, on data made at random.
mod claude_costs;
mod controls;
mod cost;
mod credits;
#[cfg(test)]
mod differential_tests;
mod estimate;
mod kept;
mod limits;
mod line;
mod meter;
mod pace;
mod page;
pub mod panel;
mod pool;
mod readings;
mod reply;
mod short;
mod shown;
mod spend;
mod stand;
pub(crate) mod state;
#[cfg(test)]
mod testing;
pub mod time;
mod words;

/// Whether a cost report is worked out again and again now.
#[cfg(test)]
pub fn is_reported(cx: &mut App) -> bool {
    state::state(cx).read(cx).costs().is_some()
}

pub use estimate::records;
pub use limits::{Slot, at};
pub use line::{Filled, Share, context_of, limits_of, tightest};
#[cfg(test)]
pub use page::PAGES;
#[cfg(test)]
pub use page::context::tests::many_files;
pub use page::{comes_back, limit_cards, purses, read_all, while_shown, wide_in};
pub use reply::{Total, chat_cost, spend};
pub use stand::{Stand, filled};

use crate::model::{Message, Provider};
use gpui_kit::{AnyView, App, SharedString, Window};

/// Begins what goes on whatever the window shows: the readings this device kept, those read again
/// after a reply, and the estimates. Once, as the window opens; whatever is asked for here begins it
/// too.
pub fn start(cx: &mut App) {
    state::state(cx);
}

pub use short::{context_line, model_line};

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

/// What the chat used of each limit of its accounts, estimated, each with what the limit is called.
pub fn chat_shares(chat: &str, cx: &App) -> Vec<(String, String)> {
    let Some(usage) = state::held(cx) else {
        return Vec::new();
    };
    let usage = usage.read(cx);
    let uses = usage.estimate().by_chat.get(chat);
    let totals = estimate::totals(uses.map_or(&[][..], Vec::as_slice));
    let rows = estimate::rows(&totals).into_iter();
    rows.map(|row| (row.label.to_string(), row.value.to_string()))
        .collect()
}

/// Shows where the time of the chat `chat` went, and of its reply `message` where one is named.
pub fn time_report(chat: &SharedString, message: Option<&SharedString>, cx: &mut App) {
    crate::panel::show_time(chat, message, cx);
}

/// The page Usage, as the window goes to it.
pub fn page(window: &mut Window, cx: &mut App) -> AnyView {
    page::page(window, cx)
}
