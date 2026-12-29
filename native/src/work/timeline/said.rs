//! What a reply says beside its work: its notes and its answer.
use super::steer_places;
use crate::model::{Block, Message, Tool, limits::limit_of};
use agent_studio_core::restart::NOTICE;
use gpui_kit::SharedString;
use std::borrow::Cow;

/// The record that ends the calls of replies saved before 2026-09-29, which kept no more than 200:
/// it reads as a note and never counts as a call.
pub(super) const LIMIT: &str = "activity-limit";
pub(super) const LIMIT_NOTE: &str =
    "Calls after the first 200 were not recorded: earlier versions kept only 200 per reply.";

/// What a note says.
pub fn note(block: &Block) -> SharedString {
    match block {
        Block::Activity(activity) if is_limit(activity.tool.as_deref()) => LIMIT_NOTE.into(),
        Block::Activity(activity) if activity.tool.as_deref().is_some_and(restarts) => {
            NOTICE.into()
        }
        Block::Activity(activity) => activity.text.clone(),
        _ => SharedString::default(),
    }
}

/// Whether the call `tool` stands for the message that the computer restarts, which the app had its agent
/// read (the core's restart.rs).
pub fn restarts(tool: &Tool) -> bool {
    tool.operation.as_deref() == Some("receivedMessage")
        && tool.facts.iter().any(|fact| fact.value == NOTICE)
}

pub(super) fn is_limit(tool: Option<&Tool>) -> bool {
    tool.is_some_and(|tool| tool.id == LIMIT)
}

/// What the reply says at its end: its answer, or its last comment where it ended without one
/// (`closingComment`), unless a steer followed that comment or it was a message to the user already.
pub fn answer(message: &Message) -> Cow<'_, str> {
    let mut said = message.blocks.iter().filter_map(|block| match block {
        Block::Markdown { text } => Some(text.as_ref()),
        _ => None,
    });
    let first = said.next().unwrap_or_default();
    let text = match said.next() {
        None => Cow::Borrowed(first),
        Some(_) => Cow::Owned(message.text()),
    };
    let structured = message
        .settings
        .as_ref()
        .is_some_and(|settings| settings.output_schema.is_some());
    if !text.is_empty()
        || message.is_running()
        || !message.proposed_plans.is_empty()
        || structured
        || limit_of(message).is_some()
    {
        return text;
    }
    closing_comment(message).map_or(text, Cow::Borrowed)
}

fn closing_comment(message: &Message) -> Option<&str> {
    let records = message.recorded_work() as usize;
    let mut after = 0;
    let last = message.blocks.iter().rev().find_map(|block| {
        if matches!(block, Block::Markdown { .. }) {
            return None;
        }
        after += 1;
        match block {
            Block::Activity(activity) => Some((&activity.text, activity.progress.as_ref()?)),
            _ => None,
        }
    });
    let (text, progress) = last?;
    let steered = steer_places(message, records).last().copied();
    let told = message.interim.iter().any(|told| told.id == progress.id);
    (!told && steered.is_none_or(|steered| records - after >= steered)).then_some(&**text)
}
