//! Chats snoozed until the desktop app starts again (src/lib/snoozes.ts). Snoozing moves a chat to
//! History; from the next start it waits atop Active to be opened, snoozed again or closed. The
//! workspace keeps one per chat, so every device shows it.
use crate::{
    format::{self, Millis},
    model::settings::{Snooze, list_of},
};
use serde_json::{Map, Value, json};
use std::cmp::Reverse;

/// Where a chat's snooze stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Until the app starts again after it.
    Snoozed,
    Due,
}

/// Where `snooze` stands for its chat, whose newest message is `last`: nowhere once the chat was
/// used again, whatever the devices' clocks say (`snoozeState`). `started` is the app's latest
/// start on any computer.
pub fn standing(snooze: &Snooze, last: Option<&str>, started: Option<Millis>) -> Option<Standing> {
    if snooze.last_message_id.as_deref() != last {
        return None;
    }
    let at = format::parse(&snooze.at);
    let due = started.is_some_and(|started| at.is_some_and(|at| started > at));
    Some(if due {
        Standing::Due
    } else {
        Standing::Snoozed
    })
}

/// What orders the due ones: the most recently snoozed first.
pub fn most_recent(snooze: &Snooze) -> Reverse<Option<Millis>> {
    Reverse(format::parse(&snooze.at))
}

/// Leaves out the snoozes of chats used again since, which wait for nothing any more. One whose
/// chat this device does not hold stays: its chat may still be on its way. `last` answers a held
/// chat's newest message.
fn current(raw: &mut Map<String, Value>, last: impl Fn(&str) -> Option<Option<String>>) {
    list_of(raw, "snoozes").retain(|snooze| {
        let held = snooze["conversationId"].as_str().and_then(&last);
        held.is_none_or(|last| last.as_deref() == snooze["lastMessageId"].as_str())
    });
}

/// The order every device stores them in, by chat.
fn stored(raw: &mut Map<String, Value>) {
    list_of(raw, "snoozes").sort_by(|a, b| {
        let id = |snooze: &Value| snooze["conversationId"].as_str().map(str::to_owned);
        id(a).cmp(&id(b))
    });
}

/// Snoozes the chat `id` from `now`, or snoozes it again.
pub fn put(
    raw: &mut Map<String, Value>,
    id: &str,
    now: Millis,
    last: impl Fn(&str) -> Option<Option<String>>,
) {
    let newest = last(id).flatten();
    end(raw, id, last);
    let mut snooze = json!({ "conversationId": id, "at": format::iso(now) });
    if let Some(newest) = newest {
        snooze["lastMessageId"] = newest.into();
    }
    list_of(raw, "snoozes").push(snooze);
    stored(raw);
}

/// Ends the snooze of the chat `id`.
pub fn end(raw: &mut Map<String, Value>, id: &str, last: impl Fn(&str) -> Option<Option<String>>) {
    current(raw, last);
    list_of(raw, "snoozes").retain(|snooze| snooze["conversationId"] != id);
    stored(raw);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snooze(id: &str, last: Option<&str>, at: &str) -> Snooze {
        Snooze {
            conversation_id: id.to_owned().into(),
            last_message_id: last.map(|last| last.to_owned().into()),
            at: at.to_owned().into(),
        }
    }

    #[test]
    fn a_snoozed_chat_wakes_once_the_app_starts_again() {
        let entry = snooze("a", Some("m2"), "2026-10-14T10:00:00.000Z");
        let start = |at: &str| format::parse(at);
        let morning = start("2026-10-14T09:00:00Z");
        let evening = start("2026-10-14T18:30:00Z");
        assert_eq!(
            standing(&entry, Some("m2"), morning),
            Some(Standing::Snoozed)
        );
        assert_eq!(standing(&entry, Some("m2"), None), Some(Standing::Snoozed));
        assert_eq!(standing(&entry, Some("m2"), evening), Some(Standing::Due));
        // Used again: a message followed, or a rewind took the last one away.
        assert_eq!(standing(&entry, Some("m3"), evening), None);
        assert_eq!(standing(&entry, Some("m1"), evening), None);
        // A fork not sent yet has no message until it gets one.
        let unsent = snooze("b", None, "2026-10-14T10:00:00.000Z");
        assert_eq!(standing(&unsent, None, evening), Some(Standing::Due));
        assert_eq!(standing(&unsent, Some("m1"), evening), None);
    }

    #[test]
    fn a_change_drops_the_snoozes_of_chats_used_again() {
        let mut raw = Map::new();
        let at = format::parse("2026-10-14T10:00:00Z").unwrap();
        let first = |id: &str| match id {
            "a" | "b" => Some(Some(format!("{id}1"))),
            _ => None,
        };
        put(&mut raw, "b", at, first);
        put(&mut raw, "a", at, first);
        assert_eq!(
            raw["snoozes"],
            json!([
                { "conversationId": "a", "lastMessageId": "a1", "at": "2026-10-14T10:00:00.000Z" },
                { "conversationId": "b", "lastMessageId": "b1", "at": "2026-10-14T10:00:00.000Z" },
            ])
        );
        // Snoozed again, a chat has one still.
        put(&mut raw, "a", at + 60_000, first);
        assert_eq!(raw["snoozes"].as_array().unwrap().len(), 2);
        assert_eq!(raw["snoozes"][0]["at"], "2026-10-14T10:01:00.000Z");
        // One whose chat has not arrived here yet stays, and one used again goes with the next
        // change.
        list_of(&mut raw, "snoozes").push(json!({ "conversationId": "elsewhere", "at": "x" }));
        let continued = |id: &str| match id {
            "a" => Some(Some("a1".to_owned())),
            "b" => Some(Some("b2".to_owned())),
            _ => None,
        };
        end(&mut raw, "a", continued);
        assert_eq!(
            raw["snoozes"],
            json!([{ "conversationId": "elsewhere", "at": "x" }])
        );
        let mut none = Map::new();
        put(&mut none, "new", at, |_| Some(None));
        assert_eq!(none["snoozes"][0].get("lastMessageId"), None);
    }
}
