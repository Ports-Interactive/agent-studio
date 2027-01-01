//! How an account and a chat stand in a few words, for a look at them in passing.
use crate::{
    kit::tokens,
    model::{Row, names},
};
use gpui_kit::SharedString;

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
