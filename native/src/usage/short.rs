//! How an account and a chat stand in a few words, for a look at them in passing.
use super::{
    limits::{Shows, visible_limits},
    readings,
};
use crate::{
    kit::tokens,
    model::{HasModel, Row, accounts::UsageKey, names},
};
use gpui_kit::{App, SharedString};

/// The limit of its account that would stop the chat first, with how much of it is used.
pub fn tightest(row: &Row, cx: &App) -> Option<SharedString> {
    let usage = match &row.settings.connection_id {
        Some(own) => {
            readings::reading(row.settings.provider, own, cx)
                .reading
                .snapshot
        }
        None => {
            let accounts = cx.model().accounts.read(cx);
            accounts.usage(&UsageKey::of(&row.settings)).value
        }
    };
    let shows = Shows {
        provider: row.settings.provider,
        model: &row.settings.model,
        ..Shows::default()
    };
    let limits = visible_limits(usage.as_ref(), shows);
    let used = |own: &crate::model::accounts::LimitWindow| own.used_percent.unwrap_or(-1.);
    let first = limits
        .into_iter()
        .max_by(|one, other| used(one).total_cmp(&used(other)))?;
    let share = first.used_percent?.round();
    Some(format!("{} {share}%", first.label).into())
}

/// How much of its context the chat uses: `132K of 400K`.
pub fn context_line(row: &Row) -> Option<SharedString> {
    let mut replies = row.tail().rev().filter(|message| message.is_reply());
    let usage = replies.find_map(|reply| {
        let usage = reply.usage.as_ref()?;
        Some((
            usage.context_input?,
            usage.compact_window.or(usage.context_window)?,
        ))
    });
    let (used, whole) = usage?;
    Some(format!("{} of {}", tokens(used), tokens(whole)).into())
}

/// The model of the chat's next reply with its reasoning: `Opus 5.6, Max`.
pub fn model_line(row: &Row) -> SharedString {
    let model = names::model_name(&row.settings.model);
    let level = names::reasoning_name(&row.settings.reasoning);
    match level.is_empty() {
        true => model,
        false => format!("{model}, {level}").into(),
    }
}
