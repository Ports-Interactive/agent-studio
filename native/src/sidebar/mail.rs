//! The messages other chats sent a chat that its agent has not read yet (src/lib/sidebar-motion.ts):
//! its row holds an envelope until it has, which shows once the message has reached it.
use crate::{format::Millis, reservations::Message};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// How long after it was sent a message still travels when the window first hears of it.
const FRESH: Millis = 4_000;

/// The messages that wait, by their reader.
pub fn by_reader(messages: &[Message]) -> HashMap<SharedString, Vec<Message>> {
    let mut readers: HashMap<SharedString, Vec<Message>> = HashMap::new();
    for message in messages {
        let list = readers.entry(message.to.clone()).or_default();
        list.push(message.clone());
    }
    readers
}

/// What a row adds to its title for the messages its agent has not read.
pub fn note(unread: &[Message], title: impl Fn(&str) -> SharedString) -> Option<String> {
    match unread {
        [] => None,
        [one] => Some(format!("Message from {}", title(&one.from))),
        several => Some(format!("{} messages from other chats", several.len())),
    }
}

/// Which messages this window has seen, and which have reached their reader's row.
#[derive(Clone, Debug, Default)]
pub struct Travels {
    seen: HashSet<u64>,
    landed: HashSet<u64>,
}

impl Travels {
    /// Takes in the messages that wait now, and answers those that set off: new to this window and
    /// sent a moment ago. The others are where they go already.
    pub fn take(&mut self, messages: &[Message], now: Millis) -> Vec<Message> {
        let waiting: HashSet<u64> = messages.iter().map(|message| message.id).collect();
        // A message read is gone for good.
        self.landed.retain(|id| waiting.contains(id));
        let seen = std::mem::replace(&mut self.seen, waiting);
        let new = messages.iter().filter(|one| !seen.contains(&one.id));
        let (fresh, late): (Vec<_>, Vec<_>) = new.partition(|one| now - one.sent_at < FRESH);
        self.landed.extend(late.iter().map(|message| message.id));
        fresh.into_iter().cloned().collect()
    }

    pub fn land(&mut self, id: u64) {
        self.landed.insert(id);
    }

    /// Whether every message the reader has yet to read is still on its way, so that its envelope
    /// waits.
    pub fn arriving(&self, unread: &[Message], now: Millis) -> bool {
        unread
            .iter()
            .all(|one| !self.landed.contains(&one.id) && now - one.sent_at < FRESH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Millis = 1_000_000;

    fn mail(id: u64, from: &str, to: &str, sent_at: Millis) -> Message {
        Message {
            id,
            from: from.to_owned().into(),
            to: to.to_owned().into(),
            sent_at,
            hand_over: false,
        }
    }

    #[test]
    fn a_row_names_who_wrote_to_its_chat() {
        let messages = [
            mail(1, "bench", "ui", 0),
            mail(2, "art", "ui", 0),
            mail(3, "ui", "art", 0),
        ];
        let readers = by_reader(&messages);
        assert_eq!(readers["ui"].len(), 2);
        assert!(!readers.contains_key("bench"));
        let title = |id: &str| SharedString::from(format!("Chat {id}"));
        assert_eq!(
            note(&readers["art"], title).as_deref(),
            Some("Message from Chat ui")
        );
        assert_eq!(
            note(&readers["ui"], title).as_deref(),
            Some("2 messages from other chats")
        );
        assert_eq!(note(&[], title), None);
    }

    #[test]
    fn only_a_fresh_message_travels() {
        let mut travels = Travels::default();
        let messages = [
            mail(1, "a", "b", NOW - 500),
            mail(2, "a", "c", NOW - FRESH - 1),
        ];
        let off: Vec<u64> = travels
            .take(&messages, NOW)
            .iter()
            .map(|one| one.id)
            .collect();
        assert_eq!(off, [1]);
        assert!(travels.take(&messages, NOW).is_empty());
        // The envelope waits while every message it holds still travels.
        assert!(travels.arriving(&messages[..1], NOW));
        assert!(!travels.arriving(&messages[1..], NOW));
        travels.land(1);
        assert!(!travels.arriving(&messages[..1], NOW));
        // A second message to a chat whose envelope shows keeps it shown while it travels.
        let more = [messages[0].clone(), mail(3, "c", "b", NOW)];
        assert_eq!(travels.take(&more, NOW).len(), 1);
        assert!(!travels.arriving(&more, NOW));
        assert!(travels.arriving(&more[1..], NOW));
    }
}
