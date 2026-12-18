//! A message sent while the reply is still running has its own receipt. The wire
//! format keeps the final 40 characters of the provider's progress identifier.
//! This constrains receipt syntax only. The text is never shortened in the chat.
pub(super) fn message_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 40
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:.~".contains(&b))
}

#[cfg(test)]
mod tests {
    use crate::notifications::Notice;
    use serde_json::json;

    #[test]
    fn only_completed_interim_messages_can_use_progress_receipts() {
        let run = uuid::Uuid::new_v4().to_string();
        let chat = uuid::Uuid::new_v4().to_string();
        let accepts = |kind: &str, key: &str, conversation: &str| {
            let notice: Notice = serde_json::from_value(json!({
                "kind":kind,"tag":format!("{run}:message:{key}"),"conversationId":conversation
            }))
            .unwrap();
            notice.validate().is_ok()
        };
        for valid in ["progress-7", "id.prefix~v3:123_4", &run, &"p".repeat(40)] {
            assert!(accepts("complete", valid, &chat));
            for kind in ["test", "attention", "cancelled", "error", "shutdown"] {
                assert!(!accepts(kind, valid, &chat));
            }
        }
        assert!(!accepts("complete", "p", "other"));
        for bad in ["", "private text", "../../file", "a\nb", &"p".repeat(41)] {
            assert!(!accepts("complete", bad, &chat));
        }
    }
}
