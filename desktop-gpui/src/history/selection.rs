//! Selection text for rows that weren't laid out. Copy follows the same
//! timeline, consumed media placeholders, history disclosures and parser as
//! the visible reply. No hidden tool output and no loads from disk or network.
use super::*;
use studio_domain::{
    Properties, Role,
    content::{Delivery, Part},
};

fn append(parts: Vec<Part>, to: &mut Vec<String>) {
    for part in parts {
        match part {
            Part::Json(text) => to.push(text),
            Part::Text(text) => to.push(crate::prose::selection_text(&text)),
            Part::Fence(..) | Part::Record(..) => {}
        }
    }
}

/// Follow the visible sent sections and the final answer in display order.
/// This path runs only on messages with file records, outside layout.
pub(crate) fn file_placements(message: &Arc<Message>) -> Vec<(&'static str, usize)> {
    let placement = |part| match part {
        Part::Record(field @ ("sentFiles" | "extraSentFiles" | "laterSentFiles"), index) => {
            Some((field, index))
        }
        _ => None,
    };
    let reply = if timeline::Closed::eligible(message) {
        timeline::Closed::read(message).timeline(message)
    } else {
        timeline::Timeline::read(message)
    };
    let mut files = Vec::new();
    let mut delivery = Delivery::new(message);
    for sent in reply.sections.into_iter().filter_map(|s| s.sent) {
        files.extend(delivery.sent(&sent.text).into_iter().filter_map(placement));
    }
    files.extend(
        delivery
            .finish(&reply.answer, message.running())
            .into_iter()
            .filter_map(placement),
    );
    files
}

impl History {
    pub(crate) fn copy_message(&self, chat: &str, message: &Message, workflow: bool) -> String {
        if message.role == Role::User {
            if message.string("sentBy") == "limit"
                || message.flag("idleCompact")
                || message.get("fromWork").is_object()
                || message.string("sentBy") == "workflow" && !workflow
            {
                return String::new();
            }
            return message.text();
        }
        let mut result = Vec::new();
        let mut delivery = Delivery::new(message);
        let mut scope = state::Scope::reply(chat, &message.id);
        let reply = timeline::Timeline::read(message);
        for section in reply.sections {
            scope.part = section.key;
            scope.live = message.running() && section.sent.is_none();
            if let Some(steer) = section.steer {
                result.push(steer.text);
            }
            if scope.live || (self.expanded(&scope) ^ reply.limited) {
                for item in section.groups {
                    match item {
                        timeline::Group::Thought { text, .. } => {
                            result.push(crate::prose::selection_text(text))
                        }
                        timeline::Group::Note {
                            text,
                            progress: true,
                            ..
                        } => append(
                            studio_domain::content::progress(text, message.running()),
                            &mut result,
                        ),
                        _ => {}
                    }
                }
            }
            if let Some(sent) = section.sent {
                append(delivery.sent(&sent.text), &mut result);
            }
        }
        append(
            delivery.finish(&reply.answer, message.running()),
            &mut result,
        );
        result.retain(|s| !s.trim().is_empty());
        result.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::History;
    use serde_json::json;
    use studio_domain::Message;

    #[test]
    fn viewer_places_revised_groups_by_marker_then_unplaced_files() {
        let mut message = Message::reply(Default::default(), 1);
        message.extra.insert("sentFiles".into(),json!([
            {"id":"first","revision":1}, {"id":"unplaced","revision":1},{"id":"last","revision":1}
        ]));
        message.extra.insert(
            "extraSentFiles".into(),
            json!([{"id":"first","revision":2}]),
        );
        let text = "<!-- files:last -->\n\n~~~text\n<!-- files:unplaced -->\n~~~\n\n<!-- files:first -->\n\n<!-- files:last -->";
        message
            .blocks
            .push(std::sync::Arc::new(studio_domain::Block::markdown(
                text.into(),
            )));
        let expected = vec![("sentFiles", 2), ("extraSentFiles", 0), ("sentFiles", 1)];
        assert_eq!(
            super::file_placements(&std::sync::Arc::new(message.clone())),
            expected
        );
        message
            .blocks
            .push(std::sync::Arc::new(studio_domain::Block::markdown(
                String::new(),
            )));
        message.finish(studio_domain::Status::Complete, None, None);
        assert_eq!(
            super::file_placements(&std::sync::Arc::new(message)),
            expected
        );
    }

    #[test]
    fn skipped_rows_omit_hidden_activity_and_media_sources() {
        let m:Message=serde_json::from_value(json!({
            "id":"r","role":"assistant","status":"complete","createdAt":"2026-01-23T00:00:00Z",
            "blocks":[{"type":"reasoning","id":"r1","text":"hidden","revision":1},
                {"type":"markdown","text":"A **São Paulo** stop.\n\n![hidden](https://example.invalid)\n\n~~~sh\ncd café\n~~~\n\n<!-- files:pic -->\n\nNext."}],
            "sentFiles":[{"id":"pic","title":"hidden"}]
        })).unwrap();
        let text = History::default().copy_message("a", &m, false);
        assert!(
            text.contains("A São Paulo stop.")
                && text.contains("cd café")
                && text.contains("Next."),
            "{text:?}"
        );
        assert!(!text.contains("hidden") && !text.contains("files:") && !text.contains("invalid"));
    }
}
