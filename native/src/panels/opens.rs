//! What the replies of a chat open beside it by themselves is news once (`createReplyOpens`), and which of
//! them has the newest card of a claude.ai artifact.
use crate::model::{Message, PublishedArtifact};
use gpui_kit::SharedString;
use std::collections::HashMap;

/// The last version each reply of a chat reported of each of its artifacts, by the chat.
#[derive(Debug, Default)]
pub struct ReplyOpens(HashMap<SharedString, HashMap<[SharedString; 2], u64>>);

impl ReplyOpens {
    /// Whether `reply` opens the artifact `id` it reports at `revision`: only as news. A reply followed
    /// again after its window began anew reports again what its message already `held`, and one a rewind
    /// makes the last of its chat again is read once more. Each reply counts its revisions from one.
    pub fn opens(
        &mut self,
        chat: &SharedString,
        reply: &SharedString,
        id: &SharedString,
        revision: u64,
        held: u64,
    ) -> bool {
        let of = self.0.entry(chat.clone()).or_default();
        let seen = of.entry([reply.clone(), id.clone()]).or_default();
        let is_news = revision > held.max(*seen);
        if is_news {
            *seen = revision;
        }
        is_news
    }

    pub fn forget(&mut self, chat: &str) {
        self.0.remove(chat);
    }
}

/// Which card of a chat a claude.ai artifact's viewer shows. Each reply counts its own revisions from
/// one, so a later reply's card is newer whatever its revision says.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub message: SharedString,
    pub revision: u64,
}

/// The newest card of the artifact `id` among `messages`, and what names it.
pub fn newest_page<'a>(
    messages: &'a [Message],
    id: &str,
) -> Option<(&'a PublishedArtifact, Version)> {
    messages.iter().rev().find_map(|message| {
        let mut cards = message.published_artifacts.iter();
        let card = cards.find(|card| card.id == id)?;
        let version = Version {
            message: message.id.clone(),
            revision: card.revision,
        };
        Some((card, version))
    })
}

/// What names each card of the artifact `id` among `messages`, the newest last.
pub fn page_versions(messages: &[Message], id: &str) -> Vec<Version> {
    let own = messages.iter().filter_map(|message| {
        let card = newest_page(std::slice::from_ref(message), id);
        card.map(|(_, version)| version)
    });
    own.collect()
}

/// The newest card there was before `reply` reported this one at `revision`.
pub fn page_before(messages: &[Message], reply: &str, id: &str, revision: u64) -> Option<Version> {
    if revision > 1 {
        return Some(Version {
            message: reply.to_owned().into(),
            revision: revision - 1,
        });
    }
    let at = messages.iter().position(|message| message.id == reply)?;
    newest_page(&messages[..at], id).map(|(_, version)| version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(id: &str, cards: &[(&str, u64)]) -> Message {
        let cards: Vec<_> = cards
            .iter()
            .map(|(id, revision)| {
                json!({ "id": id, "revision": revision, "title": "Report",
                    "url": "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax" })
            })
            .collect();
        serde_json::from_value(
            json!({ "id": id, "role": "assistant", "publishedArtifacts": cards }),
        )
        .unwrap()
    }

    fn version(message: &str, revision: u64) -> Version {
        Version {
            message: message.to_owned().into(),
            revision,
        }
    }

    #[test]
    fn a_later_replys_card_is_newer_whatever_its_revision() {
        let [first, none, other] = [
            message("first", &[("page", 3)]),
            message("none", &[]),
            message("other", &[("another", 7)]),
        ];
        let newest = |messages: &[&Message]| {
            let messages: Vec<_> = messages.iter().map(|message| (*message).clone()).collect();
            newest_page(&messages, "page").map(|(_, version)| version)
        };
        assert_eq!(newest(&[]), None);
        assert_eq!(newest(&[&none, &other]), None);
        assert_eq!(newest(&[&first, &none, &other]), Some(version("first", 3)));
        let later = message("later", &[("page", 1)]);
        assert_eq!(newest(&[&first, &later, &none]), Some(version("later", 1)));
        let again = message("later", &[("page", 2)]);
        assert_eq!(newest(&[&first, &again]), Some(version("later", 2)));
        let all = page_versions(&[first, none, other, again], "page");
        assert_eq!(all, [version("first", 3), version("later", 2)]);
    }

    #[test]
    fn what_a_reply_writes_to_a_page_follows_the_card_before() {
        let messages = [
            message("first", &[("page", 3)]),
            message("later", &[("page", 2)]),
        ];
        let before = |revision| page_before(&messages, "later", "page", revision);
        assert_eq!(before(2), Some(version("later", 1)));
        assert_eq!(before(1), Some(version("first", 3)));
        assert_eq!(page_before(&messages, "first", "page", 1), None);
    }

    #[test]
    fn one_opens_as_news_alone() {
        let id = |text: &str| SharedString::from(text.to_owned());
        let mut opens = ReplyOpens::default();
        let (chat, reply, later) = (id("chat"), id("reply"), id("later"));
        let (page, held) = (id("page"), id("held"));
        assert!(opens.opens(&chat, &reply, &page, 1, 0));
        // The same report again.
        assert!(!opens.opens(&chat, &reply, &page, 1, 0));
        assert!(opens.opens(&chat, &reply, &page, 2, 0));
        // What the message held before its window began anew is no news.
        assert!(!opens.opens(&chat, &reply, &held, 3, 3));
        assert!(opens.opens(&chat, &reply, &held, 4, 3));
        // Another reply counts its revisions from one, and each chat has its own.
        assert!(opens.opens(&chat, &later, &page, 1, 0));
        assert!(opens.opens(&id("other"), &reply, &page, 1, 0));
        opens.forget("chat");
        assert!(opens.opens(&chat, &later, &page, 1, 0));
        assert!(!opens.opens(&id("other"), &reply, &page, 1, 0));
    }

    /// A rewind ends the chat with an earlier reply, and its taking back with the later one again.
    #[test]
    fn what_a_reply_reported_is_news_once_whichever_is_the_latest() {
        let id = |text: &str| SharedString::from(text.to_owned());
        let mut opens = ReplyOpens::default();
        let (chat, first, later, page) = (id("chat"), id("first"), id("later"), id("page"));
        assert!(opens.opens(&chat, &first, &page, 2, 0));
        assert!(opens.opens(&chat, &later, &page, 1, 0));
        assert!(!opens.opens(&chat, &first, &page, 2, 0));
        assert!(!opens.opens(&chat, &later, &page, 1, 0));
        assert!(opens.opens(&chat, &later, &page, 2, 0));
    }
}
