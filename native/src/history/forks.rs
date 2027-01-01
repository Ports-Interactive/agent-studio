//! Copying a chat into a new one (src/lib/forks.ts), up to a finished reply: it is the user's own, goes
//! on by itself, and answers nothing that waited in the one it came from.
use crate::model::new_id;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// How the instructions begin that a chat an agent started has from it
/// (`hasStarterInstructions` in src/lib/started-chats.ts).
const STARTED: &str = "Another chat's agent started this chat";

/// Where a fork of these messages ends: at the reply `message`, or at the last finished one. Never
/// within a turn under way, nor past it.
fn point(messages: &[Value], message: Option<&str>) -> Option<usize> {
    let running = messages.iter().position(|one| one["status"] == "running");
    let ended = &messages[..running.unwrap_or(messages.len())];
    ended.iter().rposition(|one| {
        one["role"] == "assistant" && message.is_none_or(|message| one["id"] == message)
    })
}

/// A copy of `message`, whose earlier ones have the ids of `ids`.
fn copied(message: &Value, ids: &mut HashMap<String, String>) -> Value {
    let mut copy = message.clone();
    let Some(fields) = copy.as_object_mut() else {
        return copy;
    };
    let id = new_id().to_string();
    if let Some(Value::String(was)) = fields.insert("id".into(), id.clone().into()) {
        ids.insert(was, id);
    }
    // The reply a reply took over is one of the messages copied before it.
    if let Some(earlier) = fields.remove("tookOver") {
        let earlier = earlier.as_str().and_then(|earlier| ids.get(earlier));
        if let Some(earlier) = earlier {
            fields.insert("tookOver".into(), earlier.clone().into());
        }
    }
    // It sends nothing by itself, also once the usage limit that stopped its source resets.
    fields.remove("autoContinue");
    // Nor does it wait to go on from where a stop cut its source off.
    fields.remove("cutOff");
    // What other chats' agents had asked its source for they hear from that one.
    for asked in ["answerTo", "neededFor", "goesOnWith", "askedThrough"] {
        fields.remove(asked);
    }
    // The prompt cache a reply left is its source's, whose CLI holds it.
    if let Some(usage) = fields.get_mut("usage").and_then(Value::as_object_mut) {
        usage.remove("cache");
    }
    for receipt in waiting(fields, "elicitations") {
        receipt.insert("status".into(), "cancelled".into());
        let revision = receipt.get("revision").and_then(Value::as_u64);
        receipt.insert("revision".into(), (revision.unwrap_or(0) + 1).into());
    }
    for question in waiting(fields, "questions") {
        question.insert("status".into(), "cancelled".into());
        question.insert("revision".into(), 3.into());
        question.remove("response");
    }
    copy
}

/// What of the list `name` still waits for an answer, which a copy never gets.
fn waiting<'a>(
    fields: &'a mut Map<String, Value>,
    name: &str,
) -> impl Iterator<Item = &'a mut Map<String, Value>> {
    let list = fields.get_mut(name).and_then(Value::as_array_mut);
    let asked = list.into_iter().flatten().filter_map(Value::as_object_mut);
    asked.filter(|asked| {
        asked
            .get("status")
            .is_some_and(|status| status == "pending")
    })
}

/// A copy of the chat `source` made `now`, whole or up to its reply `message`.
pub fn fork(source: &Value, message: Option<&str>, now: &str) -> Result<Value, String> {
    let messages = source["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let end = point(messages, message);
    let end = end.ok_or("A finished reply is needed to fork this conversation.")?;
    let mut ids = HashMap::new();
    let copies = messages[..=end].iter().map(|one| copied(one, &mut ids));
    let copies: Vec<Value> = copies.collect();
    let own = message.and_then(|_| messages[end].get("settings"));
    let mut settings = own.unwrap_or(&source["settings"]).clone();
    let instructions = settings["instructions"].as_str();
    if instructions.is_some_and(|instructions| instructions.starts_with(STARTED)) {
        settings["instructions"] = "".into();
    }
    // Until it has a reply of its own, its source's native session holds what it is given.
    let earlier = source["forkedFrom"].as_array().cloned().unwrap_or_default();
    let from: Vec<Value> = [source["id"].clone()].into_iter().chain(earlier).collect();
    let title = source["title"].as_str().unwrap_or_default();
    let mut fork = json!({
        "id": new_id().to_string(), "forked": true, "forkedFrom": from,
        "title": format!("{title} (fork)"), "titleStatus": "generated", "settings": settings,
        "archived": false, "createdAt": now, "updatedAt": now, "messages": copies,
    });
    // Both go on in the source's worktree, which goes once neither is left.
    for kept in ["location", "worktree"] {
        if let Some(value) = source.get(kept).filter(|value| !value.is_null()) {
            fork[kept] = value.clone();
        }
    }
    Ok(fork)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-22T15:00:00.000Z";

    fn source() -> Value {
        json!({
            "id": "source", "title": "Atlas", "forkedFrom": ["older"], "archived": true,
            "settings": { "provider": "claude", "model": "opus",
                "instructions": "Another chat's agent started this chat (chat \"A\")" },
            "location": { "computerId": "pc", "environmentId": "win", "path": "C:\\atlas" },
            "worktree": { "path": "C:\\w", "source": "C:\\atlas" },
            "rewind": { "removed": [], "createdAt": "x" },
            "messages": [
                { "id": "u1", "role": "user", "status": "complete" },
                { "id": "a1", "role": "assistant", "status": "complete",
                    "settings": { "provider": "claude", "model": "sonnet", "instructions": "" },
                    "usage": { "inputTokens": 5, "cache": { "until": 1 } },
                    "autoContinue": { "status": "waiting" },
                    "questions": [{ "id": "q", "status": "pending", "revision": 1, "response": {} }],
                    "elicitations": [{ "id": "e", "status": "pending", "revision": 4 }] },
                { "id": "u2", "role": "user", "status": "complete", "answerTo": "asks",
                    "neededFor": "its", "goesOnWith": "u1", "askedThrough": ["asks"],
                    "senders": [{ "chatId": "asks", "name": "A" }] },
                { "id": "a2", "role": "assistant", "status": "cancelled", "tookOver": "a1" },
                { "id": "u3", "role": "user", "status": "complete" },
                { "id": "a3", "role": "assistant", "status": "running" },
            ],
        })
    }

    #[test]
    fn a_fork_holds_the_finished_replies_under_ids_of_its_own() {
        let source = source();
        let fork = fork(&source, None, NOW).unwrap();
        let messages = fork["messages"].as_array().unwrap();
        assert_eq!(
            messages.len(),
            4,
            "a turn under way stays behind, with its message"
        );
        for (copy, was) in messages.iter().zip(source["messages"].as_array().unwrap()) {
            assert_ne!(copy["id"], was["id"]);
            assert_eq!(copy["role"], was["role"]);
        }
        assert_eq!(messages[3]["tookOver"], messages[1]["id"]);
        assert_ne!(fork["id"], "source");
        assert_eq!(fork["forkedFrom"], json!(["source", "older"]));
        assert_eq!(fork["title"], "Atlas (fork)");
        assert_eq!(
            (&fork["archived"], &fork["updatedAt"]),
            (&false.into(), &NOW.into())
        );
        assert_eq!(fork["location"], source["location"]);
        assert_eq!(fork["worktree"], source["worktree"]);
        assert!(fork.get("rewind").is_none());
        // Nobody waits for its answer but the user.
        assert_eq!(fork["settings"]["instructions"], "");
        let asked = &messages[2];
        assert_eq!(asked["senders"][0]["chatId"], "asks");
        for mark in ["answerTo", "neededFor", "goesOnWith", "askedThrough"] {
            assert!(asked.get(mark).is_none(), "{mark}");
        }
    }

    #[test]
    fn nothing_that_waited_in_the_source_waits_in_its_fork() {
        let fork = fork(&source(), None, NOW).unwrap();
        let reply = &fork["messages"][1];
        assert!(reply.get("autoContinue").is_none());
        assert_eq!(reply["usage"], json!({ "inputTokens": 5 }));
        let question = json!({ "id": "q", "status": "cancelled", "revision": 3 });
        assert_eq!(reply["questions"][0], question);
        let form = json!({ "id": "e", "status": "cancelled", "revision": 5 });
        assert_eq!(reply["elicitations"][0], form);
    }

    #[test]
    fn a_fork_up_to_a_reply_goes_on_with_what_that_reply_ran_with() {
        let up_to = |message| fork(&source(), Some(message), NOW);
        let fork = up_to("a1").unwrap();
        assert_eq!(fork["messages"].as_array().unwrap().len(), 2);
        assert_eq!(fork["settings"]["model"], "sonnet");
        assert_eq!(up_to("a2").unwrap()["settings"]["model"], "opus");
        for none in ["u1", "a3", "gone"] {
            assert!(up_to(none).is_err(), "{none}");
        }
        assert!(super::fork(&json!({ "messages": [] }), None, NOW).is_err());
    }
}
