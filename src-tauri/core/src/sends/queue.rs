//! The messages written while a reply still runs (`queuedMessages`), which the app sends once that
//! reply ends, by the rules of src/lib/queue.ts: the window followed them before the app took it
//! over (docs/decisions/one-core.md), and still lists each chat's queue, adds to it and takes
//! messages back. Change both together.
use crate::{
    cut_off,
    relay_sync::{
        chats,
        json::{get, list, same_opt, text, time, truthy},
    },
};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// The workspace's field that holds every chat's queued messages.
pub const FIELD: &str = "queuedMessages";

/// Each chat's queued messages, in the order they were queued (`queuesByChat`).
pub fn by_chat(index: &Map<String, Value>) -> HashMap<String, Vec<Value>> {
    let mut messages: Vec<&Value> = index
        .get(FIELD)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    messages.sort_by_key(|message| (text(message, "at"), text(message, "id")));
    let mut queues: HashMap<String, Vec<Value>> = HashMap::new();
    for message in messages {
        if let Some(chat) = text(message, "conversationId") {
            queues
                .entry(chat.to_owned())
                .or_default()
                .push(message.clone());
        }
    }
    queues
}

/// The workspace's settings without these queued messages, as they are sent, or none when it holds
/// none of them.
pub fn without(index: &Map<String, Value>, ids: &[&str]) -> Option<Map<String, Value>> {
    let queue = index.get(FIELD)?.as_array()?;
    let kept: Vec<Value> = queue
        .iter()
        .filter(|message| !text(message, "id").is_some_and(|id| ids.contains(&id)))
        .cloned()
        .collect();
    (kept.len() != queue.len()).then(|| with(index, kept))
}

/// The queued messages of a merge's result that its `base` did not have, by the chat each waits in: some
/// device brings them, which may know nothing of what became of one.
pub fn brought(base: &Value, merged: &Map<String, Value>) -> HashMap<String, Vec<String>> {
    let known: HashSet<&str> = list(base, FIELD)
        .iter()
        .filter_map(|message| text(message, "id"))
        .collect();
    let mut brought: HashMap<String, Vec<String>> = HashMap::new();
    let messages = merged.get(FIELD).and_then(Value::as_array);
    for message in messages.into_iter().flatten() {
        let named = (text(message, "id"), text(message, "conversationId"));
        if let (Some(id), Some(chat)) = named {
            if !known.contains(id) {
                brought.entry(chat.into()).or_default().push(id.into());
            }
        }
    }
    brought
}

/// Which of the messages `brought` to a merge were sent before (`mergeQueued`): those that their chat
/// holds, as `merged` has it, or else as `saved` tells of one that is no part of the merge.
pub fn sent_before<'a>(
    brought: &'a HashMap<String, Vec<String>>,
    merged: &[Value],
    saved: impl Fn(&str, &str) -> bool,
) -> Vec<&'a str> {
    let mut sent = Vec::new();
    for (id, messages) in brought {
        let chat = merged.iter().find(|chat| chat["id"] == **id);
        let went = |message: &&str| match chat {
            Some(chat) => chats::holds(chat, message),
            None => saved(id, message),
        };
        sent.extend(messages.iter().map(String::as_str).filter(went));
    }
    sent
}

/// The workspace's settings with these queued messages held, which wait for someone to take them
/// back, or none when none of them still goes by itself.
pub fn held(index: &Map<String, Value>, ids: &HashSet<String>) -> Option<Map<String, Value>> {
    let queue = index.get(FIELD)?.as_array()?;
    let mut changed = false;
    let messages: Vec<Value> = queue
        .iter()
        .map(|message| {
            let mut message = message.clone();
            if text(&message, "id").is_some_and(|id| ids.contains(id)) && !is_held(&message) {
                message["held"] = true.into();
                changed = true;
            }
            message
        })
        .collect();
    changed.then(|| with(index, messages))
}

fn with(index: &Map<String, Value>, messages: Vec<Value>) -> Map<String, Value> {
    let mut index = index.clone();
    index.insert(FIELD.into(), Value::Array(messages));
    index
}

/// Whether the workspace still queues this message and lets it go by itself.
pub fn waits(index: &Map<String, Value>, id: &str) -> bool {
    index
        .get(FIELD)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|message| text(message, "id") == Some(id) && !is_held(message))
}

pub fn is_held(message: &Value) -> bool {
    truthy(message.get("held"))
}

/// Whether a queued message's mentions may go with the chat's account (`mentionsFit`).
pub fn mentions_fit(message: &Value, connection: Option<&str>) -> bool {
    list(message, "mentions").is_empty()
        || get(message, "mentionConnectionId").and_then(Value::as_str) == connection
}

/// When the settings of a chat, or those a queued message carries, were chosen. None is before all.
pub fn choice(of: &Value) -> &str {
    text(of, "chosenAt").unwrap_or("")
}

/// The settings a queued message goes with (`goesWith`): those its writer saw, or its chat's
/// (`settings`) if chosen later (`chosen_at`).
pub fn goes_with<'a>(message: &'a Value, settings: &'a Value, chosen_at: &str) -> &'a Value {
    get(message, "settings")
        .filter(|_| choice(message) >= chosen_at)
        .unwrap_or(settings)
}

/// When a choice of a chat's settings is made at `now`: after all it is `known` to follow
/// (`choiceTime`).
pub fn choice_time<'a>(known: impl Iterator<Item = &'a str>, now: i64) -> String {
    // What names no time is no number, which is never the later one.
    let known = known.map(|at| time(Some(at)) + 1.0);
    super::limits::iso(known.fold(now as f64, f64::max) as i64)
}

/// Gives a chat other settings for its next message, and says when: after its last ones, and after
/// those of each message that waits in it, which another device may have chosen by a clock that is
/// ahead. `index` is what the workspace holds beside its chats.
pub fn choose(chat: &mut Value, settings: Value, index: &Map<String, Value>) {
    let id = text(chat, "id").unwrap_or_default();
    let waiting = by_chat(index).remove(id).unwrap_or_default();
    let known = std::iter::once(&*chat).chain(&waiting).map(choice);
    let at = choice_time(known, crate::diagnostics::now_ms() as i64);
    chat["chosenAt"] = at.into();
    chat["settings"] = settings;
}

/// What a chat's queue does now.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// The reply it waited for completed: its oldest message goes.
    Send(Box<Value>),
    /// That reply stopped or failed, or mentions were chosen for another account: these messages
    /// wait for the device that queued each to take it back.
    Hold(HashSet<String>),
    Wait,
}

/// What a chat's queue does now (`queueStep`), from its oldest message still waiting: `last` is the
/// chat's last message, `settings` its own for the next one, and `chosen_at` when those were chosen.
pub fn step(
    last: Option<&Value>,
    settings: &Value,
    chosen_at: &str,
    waiting: &[Value],
    running: bool,
) -> Step {
    let open: Vec<&Value> = waiting.iter().filter(|message| !is_held(message)).collect();
    let ids = |messages: &[&Value]| {
        messages
            .iter()
            .filter_map(|message| text(message, "id"))
            .map(str::to_owned)
            .collect()
    };
    // One a stop cut off goes on first, once its user says so (cut_off.rs).
    if open.is_empty() || running || last.is_some_and(|last| cut_off::of(last).is_some()) {
        return Step::Wait;
    }
    let completed = last.is_some_and(|last| {
        text(last, "role") == Some("assistant") && text(last, "status") == Some("complete")
    });
    if !completed {
        return Step::Hold(ids(&open));
    }
    let misfit: Vec<&Value> = open
        .iter()
        .copied()
        .filter(|message| {
            let goes = goes_with(message, settings, chosen_at);
            !mentions_fit(message, text(goes, "connectionId"))
        })
        .collect();
    if !misfit.is_empty() {
        return Step::Hold(ids(&misfit));
    }
    Step::Send(Box::new(open[0].clone()))
}

/// Whether a running reply of a chat with `settings` gives its process to the next message while it
/// waits for background work (`takeOverTarget`): a Claude reply of the same account and launch
/// settings, since other settings need a process of their own, which would end that work.
pub fn hands_over(reply: &Value, settings: &Value) -> bool {
    text(reply, "role") == Some("assistant")
        && text(reply, "status") == Some("running")
        && text(reply, "runId").is_some()
        && !truthy(reply.get("compact"))
        && get(reply, "settings").is_some_and(|ran| {
            text(ran, "provider") == Some("claude") && same_process(ran, settings)
        })
}

/// Whether a Claude reply with `next` settings keeps the process of one with `previous` ones
/// (`sameProcess`): the model and thinking budget change in the running process.
fn same_process(previous: &Value, next: &Value) -> bool {
    let flag = |settings: &Value, name: &str| truthy(settings.get(name));
    let written = |settings: &Value, name: &str| text(settings, name).unwrap_or("").to_owned();
    [
        "provider",
        "connectionId",
        "reasoning",
        "fastMode",
        "autoCompactTokens",
    ]
    .iter()
    .all(|name| same_opt(previous.get(*name), next.get(*name)))
        && flag(previous, "planMode") == flag(next, "planMode")
        && ["fallbackModel", "outputSchema"]
            .iter()
            .all(|name| written(previous, name) == written(next, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn queued(id: &str, chat: &str, at: &str) -> Value {
        json!({"id": id, "conversationId": chat, "text": id, "from": "pc", "at": at})
    }
    fn index(messages: &[Value]) -> Map<String, Value> {
        let Value::Object(index) = json!({"version": 3, "queuedMessages": messages}) else {
            unreachable!()
        };
        index
    }
    fn ids(found: &[&str]) -> HashSet<String> {
        found.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn each_chat_has_its_own_queue_in_the_order_it_was_written() {
        let index = index(&[
            queued("b", "one", "2026-12-20T10:00:01.000Z"),
            queued("z", "two", "2026-12-20T10:00:00.000Z"),
            queued("a", "one", "2026-12-20T10:00:00.000Z"),
        ]);
        let queues = by_chat(&index);
        let names: Vec<_> = queues["one"].iter().map(|m| m["id"].clone()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(queues["two"].len(), 1);
        assert!(by_chat(&Map::new()).is_empty());
        let sent = without(&index, &["a"]).unwrap();
        assert_eq!(by_chat(&sent)["one"].len(), 1);
        assert!(!waits(&sent, "a") && waits(&sent, "b"));
        assert!(without(&index, &["other"]).is_none());
        let kept = held(&index, &ids(&["a", "b"])).unwrap();
        assert!(!waits(&kept, "a") && waits(&kept, "z"));
        assert!(held(&kept, &ids(&["a"])).is_none());
    }

    #[test]
    fn the_oldest_message_goes_once_the_reply_it_waited_for_completed() {
        let waiting = [queued("a", "c", "1"), queued("b", "c", "2")];
        let reply = |status: &str| json!({"role": "assistant", "status": status});
        let own = json!({});
        let next = |last: &Value, running: bool| step(Some(last), &own, "", &waiting, running);
        assert_eq!(
            next(&reply("complete"), false),
            Step::Send(Box::new(waiting[0].clone()))
        );
        assert_eq!(next(&reply("complete"), true), Step::Wait);
        for status in ["cancelled", "error"] {
            assert_eq!(next(&reply(status), false), Step::Hold(ids(&["a", "b"])));
        }
        assert_eq!(
            next(&json!({"role": "user", "status": "complete"}), false),
            Step::Hold(ids(&["a", "b"]))
        );
        assert_eq!(
            step(None, &own, "", &waiting, false),
            Step::Hold(ids(&["a", "b"]))
        );
        assert_eq!(
            step(Some(&reply("complete")), &own, "", &[], false),
            Step::Wait
        );
        let mut kept = waiting.clone();
        kept[0]["held"] = true.into();
        assert_eq!(
            step(Some(&reply("complete")), &own, "", &kept, false),
            Step::Send(Box::new(waiting[1].clone()))
        );
    }

    #[test]
    fn mentions_chosen_for_another_account_wait_for_their_writer() {
        let mut message = queued("a", "c", "1");
        message["mentions"] = json!([{"kind": "file", "name": "a", "path": "/a", "token": "@a"}]);
        message["mentionConnectionId"] = "one".into();
        let done = json!({"role": "assistant", "status": "complete"});
        let with = |account: &str| json!({"connectionId": account});
        let next = |waiting: &[Value], account: &str, chosen_at: &str| {
            step(Some(&done), &with(account), chosen_at, waiting, false)
        };
        let waiting = [message.clone(), queued("b", "c", "2")];
        assert_eq!(next(&waiting, "two", ""), Step::Hold(ids(&["a"])));
        assert_eq!(
            next(&waiting, "one", ""),
            Step::Send(Box::new(message.clone()))
        );
        // The account its writer saw counts, unless the chat got another one since.
        message["settings"] = with("one");
        message["chosenAt"] = "2".into();
        for earlier in ["", "1", "2"] {
            let goes = Step::Send(Box::new(message.clone()));
            assert_eq!(next(std::slice::from_ref(&message), "two", earlier), goes);
        }
        let held = Step::Hold(ids(&["a"]));
        assert_eq!(next(std::slice::from_ref(&message), "two", "3"), held);
    }

    #[test]
    fn a_choice_comes_after_all_its_chat_has_whatever_the_clocks_say() {
        let settings = |model: &str| json!({"model": model});
        let mut chat = json!({"id": "c", "settings": settings("one")});
        let mut waits = queued("a", "c", "1");
        choose(&mut chat, settings("two"), &index(&[waits.clone()]));
        let first = choice(&chat).to_owned();
        assert!(first.as_str() > "2026" && chat["settings"] == settings("two"));
        choose(&mut chat, settings("three"), &Map::new());
        assert!(choice(&chat) > first.as_str());
        chat["chosenAt"] = "2998-01-01T00:00:00.000Z".into();
        choose(&mut chat, settings("four"), &Map::new());
        assert_eq!(choice(&chat), "2998-01-01T00:00:00.001Z");
        // Also after those of a message that waits in the chat, though not of another chat's.
        waits["chosenAt"] = "2999-01-01T00:00:00.000Z".into();
        choose(&mut chat, settings("five"), &index(&[waits.clone()]));
        assert_eq!(choice(&chat), "2999-01-01T00:00:00.001Z");
        waits["conversationId"] = "another".into();
        waits["chosenAt"] = "3000-01-01T00:00:00.000Z".into();
        choose(&mut chat, settings("six"), &index(&[waits]));
        assert_eq!(choice(&chat), "2999-01-01T00:00:00.002Z");
    }

    #[test]
    fn a_waiting_reply_hands_over_only_to_the_settings_its_process_serves() {
        let settings = json!({"provider": "claude", "connectionId": "one", "model": "opus", "reasoning": "high", "instructions": ""});
        let reply =
            json!({"role": "assistant", "status": "running", "runId": "r", "settings": settings});
        assert!(hands_over(&reply, &settings));
        let with = |name: &str, value: Value| {
            let mut next = settings.clone();
            next[name] = value;
            next
        };
        // The model and thinking budget change in the running process.
        assert!(hands_over(&reply, &with("model", json!("sonnet"))));
        assert!(hands_over(&reply, &with("maxThinkingTokens", json!(4000))));
        assert!(hands_over(&reply, &with("planMode", json!(false))));
        for (name, value) in [
            ("connectionId", json!("two")),
            ("reasoning", json!("max")),
            ("planMode", json!(true)),
            ("fastMode", json!(false)),
            ("fallbackModel", json!("haiku")),
            ("outputSchema", json!("{}")),
            ("autoCompactTokens", json!(1)),
        ] {
            assert!(!hands_over(&reply, &with(name, value)), "{name}");
        }
        let changed = |name: &str, value: Value| {
            let mut reply = reply.clone();
            reply[name] = value;
            reply
        };
        assert!(!hands_over(&changed("compact", json!(true)), &settings));
        assert!(!hands_over(
            &changed("status", json!("complete")),
            &settings
        ));
        assert!(!hands_over(&changed("settings", Value::Null), &settings));
    }
}
