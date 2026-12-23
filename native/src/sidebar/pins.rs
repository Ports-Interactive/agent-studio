//! Chats pinned to the top of the tab they are in (src/lib/pins.ts): pinning never moves a chat
//! between Active and History. The workspace keeps one per chat, so every device shows it.
use crate::{
    format::{self, Millis},
    model::settings::list_of,
};
use serde_json::{Map, Value, json};

/// Pins the chat `id` from `now`; one pinned already keeps its place.
pub fn put(raw: &mut Map<String, Value>, id: &str, now: Millis) {
    let pins = list_of(raw, "pins");
    if pins.iter().any(|pin| pin["conversationId"] == id) {
        return;
    }
    pins.push(json!({ "conversationId": id, "at": format::iso(now) }));
    // The order every device stores them in, by chat.
    pins.sort_by(|a, b| {
        let id = |pin: &Value| pin["conversationId"].as_str().map(str::to_owned);
        id(a).cmp(&id(b))
    });
}

/// Unpins the chat `id`.
pub fn end(raw: &mut Map<String, Value>, id: &str) {
    if raw.contains_key("pins") {
        list_of(raw, "pins").retain(|pin| pin["conversationId"] != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_chat_keeps_its_place() {
        let mut raw = Map::new();
        let at = format::parse("2026-11-01T10:00:00Z").unwrap();
        put(&mut raw, "b", at);
        put(&mut raw, "a", at + 3_600_000);
        put(&mut raw, "b", at + 7_200_000);
        assert_eq!(
            raw["pins"],
            json!([
                { "conversationId": "a", "at": "2026-11-01T11:00:00.000Z" },
                { "conversationId": "b", "at": "2026-11-01T10:00:00.000Z" },
            ])
        );
        end(&mut raw, "a");
        end(&mut raw, "gone");
        assert_eq!(raw["pins"].as_array().unwrap().len(), 1);
        let mut none = Map::new();
        end(&mut none, "a");
        assert!(none.is_empty(), "nothing was pinned");
    }
}
