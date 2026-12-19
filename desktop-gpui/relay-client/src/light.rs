//! Keep work the relay does not yet hold intact. Light copies always include the final answers
//! and all the metadata, including the messages a rewind would restore.
use crate::{
    history::{blocks, copy_field},
    wire::array,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn messages(v: &Value) -> impl Iterator<Item = &Value> {
    array(&v["messages"])
        .iter()
        .chain(array(&v["rewind"]["removed"]))
}

pub(crate) fn kept_messages(base: &Value, local: &Value) -> Vec<String> {
    let held: HashSet<_> = messages(base).filter_map(|m| m["id"].as_str()).collect();
    messages(local)
        .filter(|m| m["role"] == "assistant")
        .filter_map(|m| m["id"].as_str())
        .filter(|id| held.contains(id))
        .map(str::to_owned)
        .collect()
}
fn each(chat: &mut Value, mut f: impl FnMut(&mut Value)) {
    for m in chat["messages"].as_array_mut().into_iter().flatten() {
        f(m);
    }
    if let Some(removed) = chat
        .get_mut("rewind")
        .and_then(|v| v.get_mut("removed"))
        .and_then(Value::as_array_mut)
    {
        for m in removed {
            f(m);
        }
    }
}
fn heavy(m: &Value) -> bool {
    array(&m["blocks"]).iter().any(|b| b["type"] != "markdown")
}
pub(crate) fn keep_field(key: &str, pages: bool) -> bool {
    key != "fileChanges" && (!pages || key != "artifacts")
}
pub(crate) fn light(chat: &mut Value, known: Option<&Value>, pages: bool) {
    let held: HashSet<_> = known
        .into_iter()
        .flat_map(messages)
        .filter_map(|m| m["id"].as_str())
        .collect();
    each(chat, |m| {
        if known.is_some() && !m["id"].as_str().is_some_and(|id| held.contains(id)) {
            return;
        }
        if let Some(list) = m.get_mut("blocks").and_then(Value::as_array_mut) {
            list.retain(|v| v["type"] == "markdown");
        }
        if let Some(obj) = m.as_object_mut() {
            for key in ["fileChanges", "artifacts"] {
                if !keep_field(key, pages) {
                    obj.remove(key);
                }
            }
        }
    });
}
fn markdown(v: &Value) -> impl Iterator<Item = &Value> {
    array(&v["blocks"])
        .iter()
        .filter(|b| b["type"] == "markdown")
        .map(|b| &b["text"])
}
/// Restore work by message id without reverting newer local markdown or metadata.
pub fn restore(chat: &mut Value, source: &Value) {
    let by_id: HashMap<_, _> = messages(source)
        .filter_map(|m| m["id"].as_str().map(|id| (id, m)))
        .collect();
    each(chat, |m| {
        let Some(original) = m["id"].as_str().and_then(|id| by_id.get(id)).copied() else {
            return;
        };
        if !heavy(m) && heavy(original) {
            if markdown(m).eq(markdown(original)) {
                copy_field(m, original, "blocks");
            } else {
                blocks(m, original, true);
            }
        }
        for k in [
            "fileChanges",
            "artifacts",
            "extraSentFiles",
            "laterSentFiles",
            "interim",
            "rerouted",
            "goal",
        ] {
            if m.get(k).is_none() {
                copy_field(m, original, k);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn kept_ids_follow_rewound_and_restored_replies_only_if_the_host_has_them() {
        let current = json!({"id":"current","role":"assistant"});
        let prior = json!({"id":"prior","role":"assistant"});
        let prompt = json!({"id":"prompt","role":"user"});
        let fresh = json!({"id":"fresh","role":"assistant"});
        let before = json!({"messages":[prompt, current],"rewind":{"removed":[prior]}});
        let after = json!({"messages":[prompt,prior,fresh],"rewind":{"removed":[current]}});
        assert_eq!(kept_messages(&before, &after), ["prior", "current"]);
        assert_eq!(kept_messages(&after, &before), ["current", "prior"]);
    }
    #[test]
    fn light_chat_keeps_unpublished_work_and_rehydrates_across_rewind() {
        let base = json!({"messages":[{"id":"old","blocks":[{"type":"reasoning","id":"r"},{"type":"markdown","text":"Answer"}],"artifacts":[{"id":"a"}],"fileChanges":{}}]});
        let mut chat = json!({"messages":[{"id":"new","blocks":[{"type":"activity","text":"note"}]}],"rewind":{"removed":base["messages"]}});
        let before = chat.clone();
        light(&mut chat, Some(&base), true);
        assert!(chat["rewind"]["removed"][0]["fileChanges"].is_null());
        assert!(chat["rewind"]["removed"][0]["artifacts"].is_null());
        assert_eq!(chat["messages"], before["messages"]);
        restore(&mut chat, &base);
        assert_eq!(chat, before);
    }
}
