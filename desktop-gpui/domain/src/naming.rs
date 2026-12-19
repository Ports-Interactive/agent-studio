//! A new chat can receive its title after the user has moved on, edited it,
//! changed accounts, or synced a different copy. Only complete our own proposal.
use crate::{Chat, Properties, Provider};
use serde_json::{Value, json};

pub const IMAGE_SUBJECT: &str = "A conversation about attached images";

pub fn subject(text: &str) -> String {
    // This is only the sidebar label. Do not scan or duplicate an entire paste.
    let mut subject = String::new();
    let mut gap = false;
    let mut count = 0;
    for c in text.chars() {
        if c.is_whitespace() {
            gap = !subject.is_empty();
            continue;
        }
        if gap {
            if count == 79 {
                break;
            }
            subject.push(' ');
            count += 1;
            gap = false;
        }
        subject.push(c);
        count += 1;
        if count == 80 {
            break;
        }
    }
    if subject.is_empty() {
        IMAGE_SUBJECT.into()
    } else {
        subject
    }
}

pub struct Naming {
    pub chat: String,
    pub connection: String,
    pub provider: Provider,
    first: String,
    fallback: String,
}

impl Naming {
    pub fn new(chat: &Chat, connection: &str) -> Option<Self> {
        Some(Self {
            chat: chat.id.clone(),
            provider: chat.settings.provider,
            connection: connection.into(),
            first: chat.messages.first()?.id.clone(),
            fallback: chat.title.clone(),
        })
    }
    pub fn pending(&self, chat: &Chat) -> bool {
        self.chat == chat.id
            && self.provider == chat.settings.provider
            && self.fallback == chat.title
            && chat.string("titleStatus") == "pending"
            && chat.messages.first().is_some_and(|m| m.id == self.first)
    }
    pub fn request(&self, chat: &Chat) -> Option<Value> {
        if !self.pending(chat) {
            return None;
        }
        let mut text = chat.messages.first()?.text();
        if text.trim().is_empty() {
            text = IMAGE_SUBJECT.into();
        }
        let mut args = json!({"conversationId":self.chat,"connectionId":self.connection,"provider":self.provider});
        args["firstMessage"] = Value::String(text);
        Some(args)
    }
    pub fn finish(&self, chat: &mut Chat, result: &Value) -> bool {
        if !self.pending(chat) {
            return false;
        }
        let title = result["title"].as_str().unwrap_or_default().trim();
        if title.is_empty()
            || title.chars().any(char::is_control)
            || result["provider"] != self.provider.id()
            || !result["model"].is_string()
        {
            chat.extra.insert("titleStatus".into(), json!("fallback"));
            return false;
        }
        chat.title = title.into();
        chat.extra.insert("titleStatus".into(), json!("generated"));
        chat.extra.insert(
            "titleSource".into(),
            json!({"provider":self.provider,"model":result["model"]}),
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Settings};
    use std::sync::Arc;

    fn start() -> (Chat, Naming) {
        let mut chat = Chat::new(Settings::default(), None, 1);
        chat.messages
            .push(Arc::new(Input::from("Hello").message(1)));
        chat.title = "Hello".into();
        chat.extra.insert("titleStatus".into(), json!("pending"));
        let name = Naming::new(&chat, "captured").unwrap();
        (chat, name)
    }
    #[test]
    fn subject_is_only_a_label() {
        assert_eq!(subject("\n \t"), IMAGE_SUBJECT);
        assert_eq!(subject("  hello  \t  world  "), "hello world");
        assert_eq!(subject(&"𐐀".repeat(121)), "𐐀".repeat(80));
    }
    #[test]
    fn stale_generation_does_not_rename() {
        let (mut chat, n) = start();
        let answer = json!({"title":"Fruit","provider":n.provider,"model":"small"});
        chat.title = "Mine".into();
        assert!(!n.finish(&mut chat, &answer));
        assert_eq!(chat.title, "Mine");
        chat.title = "Hello".into();
        chat.extra.insert("titleStatus".into(), json!("generated"));
        assert!(!n.finish(&mut chat, &answer));
        chat.extra.insert("titleStatus".into(), json!("pending"));
        chat.messages.clear();
        assert!(!n.finish(&mut chat, &answer));
        assert!(n.request(&chat).is_none());
    }
    #[test]
    fn captured_account_and_failed_or_valid_source() {
        let (mut chat, n) = start();
        chat.settings.connection_id = Some("new".into());
        assert_eq!(n.request(&chat).unwrap()["connectionId"], "captured");
        for answer in [
            Value::Null,
            json!({"provider":"wrong","title":"a","model":"small"}),
            json!({"provider":n.provider,"title":"a\nb","model":"small"}),
        ] {
            let mut copy = chat.clone();
            assert!(!n.finish(&mut copy, &answer));
            assert_eq!(copy.string("titleStatus"), "fallback");
            assert_eq!(copy.title, "Hello");
            assert!(!copy.extra.contains_key("titleSource"));
        }
        assert!(n.finish(
            &mut chat,
            &json!({"provider":n.provider,"title":"  Apple  ","model":"small"})
        ));
        assert_eq!(chat.title, "Apple");
        assert_eq!(chat.get("titleSource")["model"], "small");
    }
}
