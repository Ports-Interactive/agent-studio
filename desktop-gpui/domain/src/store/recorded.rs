//! A rewind can move work between typed messages and the serialized removed
//! list in either direction. Verify all requested identities first, then
//! transfer only projected fields. Never rewind local status or chat settings.
use crate::{Block, Chat, Message};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

const CHANGED: &str = "Saved work changed. Reload the chat.";
const MISSING: &str = "Missing saved message.";
const PROJECTED: [&str; 2] = ["fileChanges", "artifacts"];

enum Source {
    Typed(Arc<Message>),
    Removed(Value),
}
impl Source {
    fn typed(self) -> Result<Arc<Message>, String> {
        match self {
            Self::Typed(m) => Ok(m),
            Self::Removed(v) => serde_json::from_value(v).map_err(|_| CHANGED.into()),
        }
    }
    fn raw(self) -> Result<Value, String> {
        match self {
            Self::Removed(v) => Ok(v),
            Self::Typed(m) => serde_json::to_value(m).map_err(|_| CHANGED.into()),
        }
    }
}

fn removed(chat: &mut Chat) -> &mut [Value] {
    chat.extra
        .get_mut("rewind")
        .and_then(|v| v.get_mut("removed"))
        .and_then(Value::as_array_mut)
        .map_or(&mut [], Vec::as_mut_slice)
}

fn markdown(m: &Message) -> impl Iterator<Item = &str> {
    m.blocks.iter().filter_map(|b| match b.as_ref() {
        Block::Markdown { text, .. } => Some(text.as_str()),
        _ => None,
    })
}

fn raw_markdown(m: &Value) -> impl Iterator<Item = &Value> {
    m["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "markdown")
        .map(|b| &b["text"])
}

pub(super) fn hydrate(
    live: &mut Arc<Chat>,
    mut whole: Chat,
    kept: &[String],
) -> Result<(), String> {
    let mut sources: HashMap<&str, Option<Source>> =
        kept.iter().map(|k| (k.as_str(), None)).collect();
    if sources.len() != kept.len() {
        return Err(CHANGED.into());
    }
    for row in removed(&mut whole) {
        if let Some(slot) = row["id"].as_str().and_then(|id| sources.get_mut(id))
            && slot.replace(Source::Removed(row.take())).is_some()
        {
            return Err(CHANGED.into());
        }
    }
    for m in whole.messages {
        if let Some(slot) = sources.get_mut(m.id.as_str())
            && slot.replace(Source::Typed(m)).is_some()
        {
            return Err(CHANGED.into());
        }
    }
    // None now distinguishes an absent or already used row. A source left
    // over at the end has no destination. Both mean the projection is stale.
    let mut current = Vec::new();
    for (i, m) in live.messages.iter().enumerate() {
        let Some(slot) = sources.get_mut(m.id.as_str()) else {
            continue;
        };
        let full = slot.take().ok_or(MISSING)?.typed()?;
        if m.run_id != full.run_id || m.role != full.role || !markdown(m).eq(markdown(&full)) {
            return Err(CHANGED.into());
        }
        current.push((i, full));
    }
    let mut past = Vec::new();
    for (i, m) in live
        .extra
        .get("rewind")
        .and_then(|v| v["removed"].as_array())
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(slot) = m["id"].as_str().and_then(|id| sources.get_mut(id)) else {
            continue;
        };
        let full = slot.take().ok_or(MISSING)?.raw()?;
        if m["runId"] != full["runId"]
            || m["role"] != full["role"]
            || !m["blocks"].is_array()
            || !full["blocks"].is_array()
            || !raw_markdown(m).eq(raw_markdown(&full))
        {
            return Err(CHANGED.into());
        }
        past.push((i, full));
    }
    if current.len() + past.len() != kept.len() {
        return Err(MISSING.into());
    }

    let chat = Arc::make_mut(live);
    for (i, full) in current {
        let m = Arc::make_mut(&mut chat.messages[i]);
        let mut full = Arc::unwrap_or_clone(full);
        if m.blocks
            .iter()
            .all(|b| matches!(b.as_ref(), Block::Markdown { .. }))
        {
            m.blocks = full.blocks;
        }
        for key in PROJECTED {
            if !m.extra.contains_key(key)
                && let Some(value) = full.extra.remove(key)
            {
                m.extra.insert(key.into(), value);
            }
        }
    }
    let removed = removed(chat);
    for (i, mut full) in past {
        let m = &mut removed[i];
        if m["blocks"]
            .as_array()
            .is_some_and(|list| list.iter().all(|b| b["type"] == "markdown"))
        {
            m["blocks"] = full["blocks"].take();
        }
        for key in PROJECTED {
            if m.get(key).is_none() && full.get(key).is_some() {
                m[key] = full[key].take();
            }
        }
    }
    Ok(())
}

pub(super) fn release_removed(chat: &mut Chat, kept: &mut Vec<String>) {
    for row in removed(chat) {
        if row["role"] != "assistant" {
            continue;
        }
        let Some(id) = row["id"].as_str().map(str::to_owned) else {
            continue;
        };
        let Some(blocks) = row.get_mut("blocks").and_then(Value::as_array_mut) else {
            continue;
        };
        let count = blocks.len();
        blocks.retain(|b| b["type"] == "markdown");
        let dropped = count != blocks.len();
        let edits = row.as_object_mut().and_then(|m| m.remove("fileChanges"));
        if dropped || edits.is_some() {
            kept.push(id);
        }
    }
}

#[cfg(test)]
mod tests;
