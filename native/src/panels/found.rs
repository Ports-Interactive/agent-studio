//! The page of a reply an artifact's viewer shows, found by the name what opens it gives it: one the
//! reply showed with its show_artifact tool, a block of its own text, or a visual opened large.
use crate::{
    model::{Block, Chat, Message, Visualization},
    text::{
        Card,
        artifacts::{Artifact, Language, of_message},
    },
};
use gpui_kit::SharedString;

/// What of which message a page is, for one whose later revisions its viewer follows.
#[derive(Clone, Debug, PartialEq)]
struct Record {
    message: SharedString,
    id: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub artifact: Artifact,
    /// A visual keeps its offline page and the chat's look.
    pub visual: bool,
    record: Option<Record>,
}

/// A visual as its viewer has it.
fn of_visual(message: &str, visual: &Visualization) -> Artifact {
    Artifact {
        id: format!("{message}:visual:{}", visual.id).into(),
        title: visual.title.clone(),
        language: Language::Html,
        source: visual.source.clone(),
        revision: Some(visual.revision),
    }
}

impl Found {
    fn new(artifact: Artifact, visual: bool, message: &Message, id: &str) -> Self {
        Self {
            artifact,
            visual,
            record: Some(Record {
                message: message.id.clone(),
                id: id.to_owned().into(),
            }),
        }
    }

    /// The name its agent gave it, for one a tool made.
    pub fn name(&self) -> Option<&SharedString> {
        self.record.as_ref().map(|record| &record.id)
    }

    /// The message that holds it, for one a tool made.
    pub fn message(&self) -> Option<&SharedString> {
        self.record.as_ref().map(|record| &record.message)
    }

    /// The page the reply showed under the name `id`.
    pub fn shown(message: &Message, id: &str) -> Option<Self> {
        let record = message.artifacts.iter().find(|record| record.id == id)?;
        let artifact = Artifact::of_record(&message.id, record);
        Some(Self::new(artifact, false, message, id))
    }

    pub fn visual(message: &Message, id: &str) -> Option<Self> {
        let visual = message.visualizations.iter().find(|own| own.id == id)?;
        Some(Self::new(of_visual(&message.id, visual), true, message, id))
    }

    /// A block of a reply's text, whose source no revision replaces.
    pub fn written(artifact: Artifact) -> Self {
        Self {
            artifact,
            visual: false,
            record: None,
        }
    }

    /// The artifact `id` of `message`: by the name its agent gave it, or by its own.
    pub fn of(message: &Message, id: &str) -> Option<Self> {
        let named = id.strip_prefix(&format!("{}:artifact:", message.id));
        if let Some(found) = Self::shown(message, named.unwrap_or(id)) {
            return Some(found);
        }
        let artifacts = of_message(message);
        if let Some(at) = artifacts.iter().position(|artifact| artifact.id == id) {
            return artifacts.into_iter().nth(at).map(Self::written);
        }
        // As the card that stands in its place names it.
        let card = |artifact: &Artifact| {
            Artifact::of_card(&Card {
                title: artifact.title.clone(),
                language: artifact.language,
                source: artifact.source.clone(),
                writing: false,
            })
        };
        let mut cards = artifacts.iter().map(card);
        cards.find(|card| card.id == id).map(Self::written)
    }

    /// The same page as its chat has it now, where that is newer.
    pub fn newer(&self, chat: &Chat) -> Option<Artifact> {
        let record = self.record.as_ref()?;
        let message = chat.message(&record.message)?;
        let latest = match self.visual {
            true => Self::visual(message, &record.id)?,
            false => Self::shown(message, &record.id)?,
        };
        let newer = latest.artifact.revision > self.artifact.revision;
        newer.then_some(latest.artifact)
    }
}

/// Whether the reply answers with JSON of a schema, whose pages are none.
pub fn is_structured(message: &Message) -> bool {
    let settings = message.settings.as_ref();
    settings.is_some_and(|settings| settings.output_schema.is_some())
}

/// The page a finished reply delivered as a card of its text: none where it made pages with its
/// tools, which opened as they came.
pub fn delivered(message: &Message) -> Option<Found> {
    if !message.published_artifacts.is_empty()
        || !message.artifacts.is_empty()
        || is_structured(message)
    {
        return None;
    }
    let blocks: &[Block] = &message.blocks;
    crate::text::artifacts::delivered(blocks).map(Found::written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message() -> Message {
        serde_json::from_value(json!({
            "id": "m", "role": "assistant",
            "blocks": [{ "type": "markdown", "text": "Done.\n\n```html Written\n<h1>W</h1>\n```" }],
            "artifacts": [{ "id": "page", "revision": 2, "title": "Shown", "language": "svg",
                "source": "<svg/>" }],
            "visualizations": [{ "id": "chart", "revision": 3, "title": "Chart",
                "source": "<p>1</p>" }],
        }))
        .unwrap()
    }

    #[test]
    fn a_page_is_found_by_any_of_its_names() {
        let message = message();
        let title = |id: &str| Found::of(&message, id).map(|found| found.artifact.title);
        assert_eq!(title("page").unwrap(), "Shown");
        assert_eq!(title("m:artifact:page").unwrap(), "Shown");
        assert_eq!(title("m:0:0").unwrap(), "Written");
        let card = Artifact::of_card(&Card {
            title: "Written".into(),
            language: Language::Html,
            source: "<h1>W</h1>".into(),
            writing: false,
        });
        assert_eq!(title(&card.id).unwrap(), "Written");
        assert_eq!(title("another"), None);
        let visual = Found::visual(&message, "chart").unwrap();
        assert!(visual.visual);
        assert_eq!(visual.artifact.id, "m:visual:chart");
    }

    #[test]
    fn a_viewer_follows_the_later_revisions_of_what_a_tool_showed() {
        let mut chat = Chat::default();
        chat.messages.push(message());
        let found = Found::of(&chat.messages[0], "page").unwrap();
        assert_eq!(found.newer(&chat), None);
        chat.messages[0].artifacts[0].revision = 3;
        chat.messages[0].artifacts[0].title = "Renamed".into();
        assert_eq!(found.newer(&chat).unwrap().title, "Renamed");
        let written = Found::of(&chat.messages[0], "m:0:0").unwrap();
        assert_eq!(written.newer(&chat), None);
    }

    #[test]
    fn a_reply_delivers_its_text_only_where_its_tools_made_no_page() {
        let mut message = message();
        assert_eq!(delivered(&message), None);
        message.artifacts.clear();
        assert_eq!(delivered(&message).unwrap().artifact.title, "Written");
        message.settings = Some(Box::new(
            serde_json::from_value(json!({ "provider": "codex", "outputSchema": "{}" })).unwrap(),
        ));
        assert_eq!(delivered(&message), None);
    }
}
