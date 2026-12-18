use crate::content::{BODY, TITLE, line, markdown_blocks, markdown_text};
use serde::Serialize;
use studio_domain::{Block, Chat, Message, Properties, Status, new_id};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Complete,
    Attention,
    Error,
    Cancelled,
    Test,
    Shutdown,
}

impl Kind {
    fn fallback(self) -> (&'static str, &'static str) {
        match self {
            Self::Complete => ("Reply ready", "Your agent finished its reply."),
            Self::Attention => (
                "Your attention is needed",
                "Your agent asked for your input.",
            ),
            Self::Error => ("Your agent needs attention", "The reply could not finish."),
            Self::Cancelled => ("Your agent stopped", "The reply was stopped."),
            Self::Test => (
                "Notifications are ready",
                "Agent Studio can notify you when work finishes or needs your attention.",
            ),
            Self::Shutdown => ("Shutting down in 1 minute", "All chats finished."),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub kind: Kind,
    pub tag: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

pub(super) enum Subject<'a> {
    End,
    Question(usize),
    Form,
    Progress(&'a str),
}

fn labelled(label: &str, text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else {
        format!("{label}: {text}")
    }
}

fn progress(reply: &Message, id: &str) -> String {
    reply
        .blocks
        .iter()
        .rev()
        .find(|b| b.progress_id() == Some(id))
        .map(|b| markdown_text(b.text()))
        .unwrap_or_default()
}

fn answer(reply: &Message, stopped: bool) -> String {
    let mut blocks = reply.blocks.iter().filter_map(|b| match &**b {
        Block::Markdown { text, .. } => Some(text.as_str()),
        _ => None,
    });
    if let Some(first) = blocks.next() {
        let mut rest = blocks.peekable();
        if !first.is_empty() || rest.peek().is_some() {
            return markdown_blocks(std::iter::once(first).chain(rest));
        }
    }
    if stopped {
        return reply
            .blocks
            .iter()
            .rev()
            .find(|block| {
                block
                    .progress_id()
                    .is_some_and(|id| !id.starts_with("studio-"))
                    && !block.text().trim().is_empty()
            })
            .map(|b| markdown_text(b.text()))
            .unwrap_or_default();
    }
    if let Some(plan) = reply
        .list("proposedPlans")
        .iter()
        .rev()
        .find_map(|p| p["text"].as_str().filter(|s| !s.is_empty()))
    {
        return markdown_text(plan);
    }
    reply
        .list("interim")
        .last()
        .and_then(|value| value["id"].as_str())
        .map(|id| progress(reply, id))
        .unwrap_or_default()
}

/// Provider progress IDs are opaque. Match the page's receipt suffix where safe,
/// otherwise use a stable UUID without putting arbitrary text into OS tags.
pub(super) fn progress_key(id: &str) -> String {
    let offset = id
        .char_indices()
        .rev()
        .nth(39)
        .map_or(0, |(index, _)| index);
    let suffix = &id[offset..];
    if !suffix.is_empty()
        && suffix
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_:.~".contains(&c))
    {
        return format!("message:{suffix}");
    }
    format!(
        "message:{}",
        Uuid::new_v5(&Uuid::NAMESPACE_OID, id.as_bytes())
    )
}

fn or_default(text: &str, limit: usize, default: &str) -> String {
    let clean = line(text, limit);
    if clean.is_empty() {
        default.into()
    } else {
        clean
    }
}

impl Notice {
    pub(super) fn chat(
        chat: &Chat,
        reply: &Message,
        run: &str,
        key: &str,
        subject: Subject<'_>,
    ) -> Self {
        let (kind, body) = match subject {
            Subject::Form => (Kind::Attention, "An MCP server requests your input.".into()),
            Subject::Question(index) => {
                let text = reply
                    .list("questions")
                    .get(index)
                    .and_then(|q| q["questions"][0]["question"].as_str())
                    .map(markdown_text)
                    .unwrap_or_default();
                (Kind::Attention, labelled("Question", &text))
            }
            Subject::Progress(id) => (Kind::Complete, progress(reply, id)),
            Subject::End => match reply.status {
                Status::Error => {
                    let error = line(reply.string("error"), BODY * 4);
                    let mut text = error.as_str();
                    while let Some(rest) = text.strip_prefix("Error:") {
                        text = rest.trim_start();
                    }
                    (Kind::Error, labelled("Failed", text))
                }
                Status::Cancelled => (Kind::Cancelled, labelled("Stopped", &answer(reply, true))),
                _ => (Kind::Complete, answer(reply, false)),
            },
        };
        let (default_title, default_body) = kind.fallback();
        Self {
            kind,
            tag: format!("{run}:{key}"),
            conversation_id: Some(chat.id.clone()),
            workflow_id: None,
            title: Some(or_default(&chat.title, TITLE, default_title)),
            body: Some(or_default(&body, BODY, default_body)),
        }
    }

    pub fn workflow(run: &str, alert: &str, kind: Kind, title: &str, body: &str) -> Option<Self> {
        if Uuid::parse_str(run).is_err()
            || alert.is_empty()
            || alert.len() > 64
            || !alert
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || matches!(kind, Kind::Test | Kind::Shutdown)
        {
            return None;
        }
        let (t, b) = kind.fallback();
        Some(Self {
            kind,
            tag: format!("{run}:workflow:{alert}"),
            conversation_id: None,
            workflow_id: Some(run.into()),
            title: Some(or_default(title, TITLE, t)),
            body: Some(or_default(body, BODY, b)),
        })
    }

    fn system(kind: Kind, prefix: &str) -> Self {
        Self {
            kind,
            tag: format!("{prefix}:{}", new_id()),
            conversation_id: None,
            workflow_id: None,
            title: None,
            body: None,
        }
    }
    pub fn test() -> Self {
        Self::system(Kind::Test, "test")
    }
    pub fn shutdown() -> Self {
        Self::system(Kind::Shutdown, "shutdown")
    }
}
