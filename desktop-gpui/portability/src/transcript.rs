use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, de::IgnoredAny};
use std::io::Read;

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Eq, PartialEq, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Complete,
    Running,
    Error,
    Cancelled,
    #[serde(other)]
    Unknown,
}

/// A reference-only image is a label. Never search for a matching hash
/// locally or ask a paired computer for an image named in this file.
pub struct Picture {
    pub name: String,
    pub bytes: Option<Vec<u8>>,
}

pub struct Message {
    pub role: Role,
    pub status: Status,
    pub created_at: Option<String>,
    pub model: Option<String>,
    pub author: Option<String>,
    pub duration_ms: Option<f32>,
    pub error: Option<String>,
    pub text: String,
    pub markdown: usize,
    pub activities: usize,
    pub reasoning: usize,
    pub pictures: Vec<Picture>,
}

pub struct Conversation {
    pub title: String,
    pub messages: Vec<Message>,
    /// Undo history is separate. Removed messages must never look like part
    /// of the current conversation.
    pub removed: Vec<Message>,
}

#[derive(Deserialize)]
struct Root<I> {
    title: Option<String>,
    messages: Option<Vec<SourceMessage<I>>>,
    rewind: Option<Rewind<I>>,
    conversations: Option<Vec<Saved<I>>>,
}
#[derive(Deserialize)]
struct Saved<I> {
    title: Option<String>,
    messages: Vec<SourceMessage<I>>,
    rewind: Option<Rewind<I>>,
}
#[derive(Deserialize)]
struct Rewind<I> {
    removed: Vec<SourceMessage<I>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceMessage<I> {
    role: Role,
    #[serde(default)]
    status: Status,
    created_at: Option<String>,
    model_name: Option<String>,
    author_name: Option<String>,
    duration_ms: Option<f32>,
    error: Option<String>,
    #[serde(default)]
    blocks: Vec<Block>,
    images: Option<Vec<I>>,
}
#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Embedded {
    name: Option<String>,
    media_type: Option<String>,
    data: Option<String>,
}
impl Embedded {
    fn into_picture(self) -> Picture {
        let bytes = self.data.and_then(|data| {
            let bytes = STANDARD.decode(data).ok()?;
            (self.media_type.as_deref()? == crate::image_type(&bytes)?).then_some(bytes)
        });
        Picture {
            name: self
                .name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Image".into()),
            bytes,
        }
    }
}
impl<I> SourceMessage<I> {
    fn project(self, picture: fn(I) -> Option<Picture>) -> Option<Message> {
        if self.role == Role::Unknown {
            return None;
        }
        let mut texts = Vec::new();
        let mut activities = 0;
        let mut reasoning = 0;
        for block in self.blocks {
            match block.kind.as_str() {
                "markdown" => texts.extend(block.text),
                "activity" => activities += 1,
                "reasoning" => reasoning += 1,
                _ => {}
            }
        }
        Some(Message {
            role: self.role,
            status: self.status,
            created_at: self.created_at,
            model: self.model_name,
            author: self.author_name,
            duration_ms: self.duration_ms.filter(|v| v.is_finite() && *v >= 0.),
            error: self.error,
            markdown: texts.len(),
            text: texts.join("\n\n"),
            activities,
            reasoning,
            pictures: self
                .images
                .unwrap_or_default()
                .into_iter()
                .filter_map(picture)
                .collect(),
        })
    }
}

fn read<I: serde::de::DeserializeOwned>(
    reader: impl Read,
    picture: fn(I) -> Option<Picture>,
) -> Result<Vec<Conversation>, String> {
    let root: Root<I> = serde_json::from_reader(reader)
        .map_err(|_| "Expected an Agent Studio conversation or JSON export".to_string())?;
    let mut sources = root.conversations.unwrap_or_default();
    if let Some(messages) = root.messages {
        sources.push(Saved {
            title: root.title,
            messages,
            rewind: root.rewind,
        });
    }
    let project = |rows: Vec<SourceMessage<I>>| {
        rows.into_iter()
            .filter_map(|row| row.project(picture))
            .collect::<Vec<_>>()
    };
    let docs: Vec<_> = sources
        .into_iter()
        .filter_map(|source| {
            let messages = project(source.messages);
            let removed = source
                .rewind
                .map(|r| project(r.removed))
                .unwrap_or_default();
            (!messages.is_empty() || !removed.is_empty()).then(|| Conversation {
                title: source
                    .title
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Transcript".into()),
                messages,
                removed,
            })
        })
        .collect();
    if docs.is_empty() {
        Err("No messages in this file".into())
    } else {
        Ok(docs)
    }
}

pub fn parse(reader: impl Read) -> Result<Vec<Conversation>, String> {
    read(reader, |image: Embedded| Some(image.into_picture()))
}

/// The offline preview uses just the text. Skip images in the deserializer
/// so it need not allocate the bytes for an entire portable workspace.
pub fn parse_text(reader: impl Read) -> Result<Vec<Conversation>, String> {
    read(reader, |_: IgnoredAny| None)
}
