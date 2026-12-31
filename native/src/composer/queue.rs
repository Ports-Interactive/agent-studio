//! Messages written while a reply runs (src/lib/queue.ts). The workspace keeps them in its synced
//! `queuedMessages`, one list for every chat, so every device shows a chat's queue and the app of
//! the computer that runs the chat sends its next message as the reply ends, whichever device
//! wrote it. When that reply stops or fails, the messages waiting for it are held: they go no
//! longer by themselves, and the device that queued each takes it back into its composer once the
//! chat is open there.
use super::{drafts::saved::Content, images::Attached};
use crate::{
    format::{self, Millis},
    model::{
        About, Mention, Message, Row, SkillReference, new_id,
        settings::{QueuedMessage, Settings},
    },
};
use gpui_kit::SharedString;
use serde_json::{Value, json};

/// How much of a message its line shows, which is a line's worth and more.
const PREVIEW: usize = 120;

/// What a chat's next message goes with, as it is saved, and when that was chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    settings: Option<Value>,
    chosen_at: Option<Value>,
}

impl Choice {
    pub fn of(row: &Row) -> Self {
        Self {
            settings: row.field("settings").cloned(),
            chosen_at: row.field("chosenAt").cloned(),
        }
    }

    pub fn connection(&self) -> Option<SharedString> {
        let connection = self.settings.as_ref()?["connectionId"].as_str()?;
        Some(connection.to_owned().into())
    }
}

/// A message to queue.
#[derive(Clone, Debug, Default)]
pub struct Waiting {
    pub chat: SharedString,
    pub text: String,
    pub images: Vec<Attached>,
    pub skills: Vec<SkillReference>,
    pub mentions: Vec<Mention>,
    /// The account the mentions were chosen for.
    pub connection: Option<SharedString>,
    /// Its chat's as its writer saw it, which it goes with unless another is made for the chat after it.
    pub choice: Choice,
    /// The sub-agent it is about, on whose page it was written.
    pub about: Option<About>,
    /// The installation of the device that queues it.
    pub from: SharedString,
}

/// The messages the chat `chat` waits to send, the oldest first.
pub fn of(settings: &Settings, chat: &str) -> Vec<QueuedMessage> {
    let queued = settings.queued_messages.iter();
    let mut queued: Vec<QueuedMessage> = queued
        .filter(|message| message.conversation_id == chat)
        .cloned()
        .collect();
    queued.sort_by(|a, b| (&a.at, &a.id).cmp(&(&b.at, &b.id)));
    queued
}

/// Adds a message to its chat's queue. Its time follows the chat's last queued message, so two
/// written within one millisecond keep the order they were written in.
pub fn add(list: &mut Vec<Value>, message: Waiting, now: Millis) {
    let mine = list
        .iter()
        .filter(|queued| queued["conversationId"] == *message.chat);
    let last = mine.filter_map(|queued| format::parse(queued["at"].as_str()?));
    let at = last.max().map_or(now, |last| now.max(last + 1));
    let mut queued = json!({
        "id": new_id(), "conversationId": message.chat, "text": message.text.trim(),
        "from": message.from, "at": format::iso(at),
    });
    if !message.images.is_empty() {
        queued["images"] = json!(message.images);
    }
    if !message.skills.is_empty() {
        queued["skills"] = json!(message.skills);
    }
    if !message.mentions.is_empty() {
        queued["mentions"] = json!(message.mentions);
        if let Some(connection) = message.connection {
            queued["mentionConnectionId"] = json!(connection);
        }
    }
    if let Some(about) = message.about {
        queued["about"] = json!(about);
    }
    let Choice {
        settings,
        chosen_at,
    } = message.choice;
    for (name, part) in [("settings", settings), ("chosenAt", chosen_at)] {
        if let Some(part) = part {
            queued[name] = part;
        }
    }
    list.push(queued);
    // The order every device keeps them in.
    let order = |queued: &Value| {
        let part = |name: &str| queued[name].as_str().unwrap_or_default().to_owned();
        (part("at"), part("id"))
    };
    list.sort_by_key(order);
}

/// Takes the messages `ids` out, as they were sent or taken back.
pub fn remove(list: &mut Vec<Value>, ids: &[SharedString]) {
    list.retain(|queued| !ids.iter().any(|id| queued["id"] == **id));
}

/// Takes the messages of these chats out, as the chats are deleted.
pub fn remove_chats(list: &mut Vec<Value>, chats: &[SharedString]) {
    list.retain(|queued| !chats.iter().any(|chat| queued["conversationId"] == **chat));
}

/// Holds the messages `ids`: they wait for someone to take them back.
pub fn hold(list: &mut [Value], ids: &[SharedString]) {
    let named = |queued: &&mut Value| ids.iter().any(|id| queued["id"] == **id);
    for queued in list.iter_mut().filter(named) {
        queued["held"] = true.into();
    }
}

/// Lets the messages `ids` go by themselves again.
pub fn free(list: &mut [Value], ids: &[SharedString]) {
    let named = |queued: &&mut Value| ids.iter().any(|id| queued["id"] == **id);
    for queued in list.iter_mut().filter(named) {
        if let Some(queued) = queued.as_object_mut() {
            queued.remove("held");
        }
    }
}

/// A queued message in one line.
pub fn preview(message: &QueuedMessage) -> String {
    let text = message.text.split_whitespace().collect::<Vec<_>>();
    let text = text.join(" ");
    let mut letters = text.chars();
    let start: String = letters.by_ref().take(PREVIEW - 1).collect();
    let label = match letters.count() {
        0 | 1 => text.clone(),
        _ => format!("{start}…"),
    };
    let images = match message.images.len() {
        0 => String::new(),
        1 => " (1 image)".into(),
        count => format!(" ({count} images)"),
    };
    match label.is_empty() {
        true => format!("Image message{images}"),
        false => format!("{label}{images}"),
    }
}

/// A message on its way back to a composer: a queued one taken back, or one a rewind took out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Returning {
    pub text: String,
    pub images: Vec<Attached>,
    pub mentions: Vec<Mention>,
    /// The account the mentions were chosen for.
    pub connection: Option<SharedString>,
    /// The sub-agent a queued one is about.
    pub about: Option<About>,
}

impl Returning {
    pub fn queued(message: &QueuedMessage) -> Self {
        Self {
            text: message.text.to_string(),
            images: message.images.iter().filter_map(Attached::again).collect(),
            mentions: message.mentions.clone(),
            connection: message.mention_connection_id.clone(),
            about: message.about.clone(),
        }
    }

    /// It as a composer holds it whose chat goes with none of the settings it was written under: what
    /// it names is chosen again.
    pub fn written(self) -> Content {
        let named = self.mentions.into_iter().map(|mention| mention.token);
        let content = Content {
            text: self.text.into(),
            images: self.images,
            stale: named.collect(),
            ..Content::default()
        };
        content.kept()
    }

    /// A message of the user's that `reply` answered.
    pub fn sent(message: &Message, reply: Option<&Message>) -> Self {
        let settings = reply.and_then(|reply| reply.settings.as_deref());
        Self {
            text: message.text(),
            images: message.images.iter().filter_map(Attached::again).collect(),
            mentions: message.mentions.clone(),
            connection: settings.and_then(|settings| settings.connection_id.clone()),
            about: None,
        }
    }
}

/// `draft` with `message` ahead of it (`returnedDraft` in src/lib/rewind.ts). The message's
/// mentions stay chosen only while the composer uses the account they were chosen for, and the
/// draft's own only where they were chosen, at `scope`; the others are chosen again.
pub fn returned(
    draft: Content,
    message: Returning,
    connection: Option<&SharedString>,
    scope: SharedString,
) -> Content {
    let texts = [message.text.trim(), draft.text.trim()];
    let texts: Vec<&str> = texts.into_iter().filter(|text| !text.is_empty()).collect();
    let mut stale = draft.stale;
    let mut chosen = |mentions: Vec<Mention>, stay: bool| match stay {
        true => mentions,
        false => {
            stale.extend(mentions.into_iter().map(|mention| mention.token));
            Vec::new()
        }
    };
    let mut mentions = chosen(draft.mentions, draft.scope == scope);
    let same = message.connection.as_ref() == connection;
    mentions.extend(chosen(message.mentions, same));
    Content {
        text: texts.join("\n\n").into(),
        images: message.images.into_iter().chain(draft.images).collect(),
        mentions,
        stale,
        scope,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Image;

    fn waiting(chat: &str, text: &str) -> Waiting {
        Waiting {
            chat: chat.to_owned().into(),
            text: text.into(),
            from: "pc".into(),
            ..Waiting::default()
        }
    }

    fn settings(list: &[Value]) -> Settings {
        serde_json::from_value(json!({ "queuedMessages": list })).unwrap()
    }

    fn mention(token: &str) -> Mention {
        Mention {
            kind: "file".into(),
            name: "a.ts".into(),
            path: "/a.ts".into(),
            token: token.to_owned().into(),
        }
    }

    #[test]
    fn messages_wait_in_the_order_they_were_written() {
        let mut list = Vec::new();
        for (chat, text, now) in [
            ("a", " First ", 1000),
            ("b", "Other chat", 900),
            ("a", "Second", 1000),
            // A clock that went back still queues after what waits.
            ("a", "Third", 10),
        ] {
            add(&mut list, waiting(chat, text), now);
        }
        let texts = |list: &[Value], chat: &str| -> Vec<String> {
            let queued = of(&settings(list), chat);
            queued
                .iter()
                .map(|queued| queued.text.to_string())
                .collect()
        };
        assert_eq!(texts(&list, "a"), ["First", "Second", "Third"]);
        assert_eq!(list[0]["text"], "Other chat", "one list, by time");
        assert_eq!(list[2]["at"], "1970-01-01T00:00:01.001Z");
        let ids: Vec<SharedString> = of(&settings(&list), "a")
            .iter()
            .map(|queued| queued.id.clone())
            .collect();
        hold(&mut list, &ids[1..]);
        let held: Vec<_> = of(&settings(&list), "a").iter().map(|m| m.held).collect();
        assert_eq!(held, [None, Some(true), Some(true)]);
        remove(&mut list, &ids[..1]);
        assert_eq!(texts(&list, "a"), ["Second", "Third"]);
        remove_chats(&mut list, &["a".into()]);
        assert_eq!(texts(&list, "b"), ["Other chat"]);
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn a_message_keeps_what_it_names() {
        let mut list = Vec::new();
        let image = Attached {
            id: new_id(),
            name: "a.png".into(),
            media_type: "image/png".into(),
            hash: "a".repeat(64).into(),
            bytes: 8,
        };
        let message = Waiting {
            images: vec![image.clone()],
            mentions: vec![mention("@a.ts")],
            connection: Some("c1".into()),
            ..waiting("a", "See @a.ts")
        };
        add(&mut list, message, 0);
        assert_eq!(list[0]["images"], json!([image]));
        assert_eq!(list[0]["mentionConnectionId"], "c1");
        let queued = of(&settings(&list), "a").remove(0);
        let back = Returning::queued(&queued);
        assert_eq!(back.images[0].hash, image.hash);
        assert_eq!(back.connection.as_deref(), Some("c1"));
        // One without mentions names no account.
        add(&mut list, waiting("b", "Plain"), 0);
        assert!(list.iter().any(|m| m.get("mentionConnectionId").is_none()));
    }

    #[test]
    fn a_queued_message_reads_in_one_line() {
        let shown = |text: &str, images: usize| {
            preview(&QueuedMessage {
                text: text.to_owned().into(),
                images: vec![Image::default(); images],
                ..QueuedMessage::default()
            })
        };
        assert_eq!(shown("Fix  the\n bug", 0), "Fix the bug");
        assert_eq!(shown("", 1), "Image message (1 image)");
        assert_eq!(shown("Look", 2), "Look (2 images)");
        assert_eq!(shown(&"x".repeat(120), 0), "x".repeat(120));
        assert_eq!(shown(&"x".repeat(121), 0), format!("{}…", "x".repeat(119)));
    }

    #[test]
    fn a_message_comes_back_ahead_of_the_draft() {
        let draft = Content {
            text: "Then test it  ".into(),
            mentions: vec![mention("@b.ts")],
            stale: vec!["@old.ts".into()],
            scope: "here".into(),
            ..Content::default()
        };
        let message = Returning {
            text: "Fix @a.ts\n".into(),
            mentions: vec![mention("@a.ts")],
            connection: Some("c1".into()),
            ..Returning::default()
        };
        let account = SharedString::from("c1");
        let same = returned(
            draft.clone(),
            message.clone(),
            Some(&account),
            "here".into(),
        );
        assert_eq!(same.text, "Fix @a.ts\n\nThen test it");
        assert_eq!(same.mentions, [mention("@b.ts"), mention("@a.ts")]);
        assert_eq!(same.stale, ["@old.ts"]);
        // Under another account, in another place, both are chosen again.
        let other = returned(draft, message.clone(), Some(&"c2".into()), "there".into());
        assert!(other.mentions.is_empty());
        assert_eq!(other.stale, ["@old.ts", "@b.ts", "@a.ts"]);
        assert_eq!(other.scope, "there");
        let empty = returned(Content::default(), message, None, "there".into());
        assert_eq!(empty.text, "Fix @a.ts");
    }
}
