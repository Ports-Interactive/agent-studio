//! The html and svg blocks a reply writes that are artifacts of their own (`src/lib/artifacts.ts`): its
//! answer and its comments show one as a card in place of its code, and what opens artifacts tells
//! one from another by what is here.
use super::{
    marked::{self, Kind, is_space, trim},
    tree::Card,
};
use crate::model::{ArtifactRecord, Block, Message, Role};
use gpui_kit::SharedString;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Language {
    Html,
    Svg,
}

impl Language {
    pub fn of(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "html" => Some(Self::Html),
            "svg" => Some(Self::Svg),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Svg => "svg",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Html => "HTML",
            Self::Svg => "SVG",
        }
    }
}

/// An html or svg fence: its language, and the name its opening line gives it after that.
#[derive(Clone, Debug, PartialEq)]
pub struct Fence {
    pub language: Language,
    pub name: String,
}

impl Fence {
    /// The fence whose opening line says `info`, if it is one.
    pub fn read(info: &str) -> Option<Self> {
        let first = info.split(is_space).next()?;
        let language = Language::of(first)?;
        let name = trim(&info[first.len()..]);
        let name = name.strip_prefix("title=").unwrap_or(name);
        let quote = ['\'', '"'];
        let name = name.strip_prefix(quote).unwrap_or(name);
        let name = name.strip_suffix(quote).unwrap_or(name).into();
        Some(Self { language, name })
    }

    /// Whether its reply shows it as a card and not as code: its opening line names it (```html
    /// Sales report), as models are asked to write artifacts, or it holds a whole page.
    pub fn is_shown(&self, source: &str) -> bool {
        !self.name.is_empty() || (self.language == Language::Html && is_whole_page(source))
    }

    /// Its name, its page's title, or its place among those of its reply.
    pub fn title(&self, source: &str, index: usize) -> String {
        let title = match self.name.as_str() {
            "" => page_title(source).map(str::to_owned),
            name => Some(name.to_owned()),
        };
        let title =
            title.unwrap_or_else(|| format!("{} artifact {}", self.language.name(), index + 1));
        title.chars().take(100).collect()
    }
}

/// `text` past `prefix` in any case.
fn past<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.as_bytes().get(..prefix.len())?;
    let is = head.eq_ignore_ascii_case(prefix.as_bytes());
    is.then(|| &text[prefix.len()..])
}

/// A whole HTML page, perhaps after comments: a doctype or its html element.
fn is_whole_page(source: &str) -> bool {
    let mut rest = source.trim_start_matches(is_space);
    while let Some(comment) = rest.strip_prefix("<!--") {
        let Some((_, after)) = comment.split_once("-->") else {
            return false;
        };
        rest = after.trim_start_matches(is_space);
    }
    let after_tag = |rest: &str| rest.starts_with(|c: char| is_space(c) || c == '>' || c == '/');
    if past(rest, "<html").is_some_and(after_tag) {
        return true;
    }
    past(rest, "<!doctype").is_some_and(|rest| {
        let name = rest.trim_start_matches(is_space);
        name.len() < rest.len() && past(name, "html").is_some()
    })
}

/// `<title[^>]*>([^<]{1,100})</title>`
fn page_title(source: &str) -> Option<&str> {
    let lower = source.to_ascii_lowercase();
    lower.match_indices("<title").find_map(|(at, _)| {
        let begin = at + lower[at..].find('>')? + 1;
        let end = begin + lower[begin..].find('<')?;
        let title = &source[begin..end];
        let fits = !title.is_empty() && title.encode_utf16().count() <= 100;
        (fits && lower[end..].starts_with("</title>")).then_some(title)
    })
}

/// An artifact as what opens it knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Artifact {
    /// The same through its revisions, so that what shows one goes on to its latest.
    pub id: SharedString,
    pub title: SharedString,
    pub language: Language,
    pub source: SharedString,
    pub revision: Option<u64>,
}

impl Artifact {
    /// Whether two are one artifact: the same source in the same language.
    pub fn is(&self, language: Language, source: &str) -> bool {
        self.language == language && self.source == source
    }

    /// A page a reply showed with its show_artifact tool.
    pub fn of_record(message: &str, record: &ArtifactRecord) -> Self {
        Self {
            id: format!("{message}:artifact:{}", record.id).into(),
            title: record.title.clone(),
            language: Language::of(&record.language).unwrap_or(Language::Html),
            source: record.source.clone(),
            revision: Some(record.revision),
        }
    }

    /// The artifact a card opens, which its source tells from another.
    pub fn of_card(card: &Card) -> Self {
        let source = &card.source;
        Self {
            id: format!("card:{}:{}", card.language.id(), checksum(source)).into(),
            title: card.title.clone(),
            language: card.language,
            source: source.clone(),
            revision: None,
        }
    }

    /// The name its file is saved by.
    pub fn file_name(&self) -> String {
        let is_part = |c: &char| c.is_alphanumeric() || " ._-".contains(*c);
        let name: String = self.title.chars().filter(is_part).collect();
        let name: String = name.trim_matches(['.', ' ']).chars().take(80).collect();
        let name = if name.is_empty() { "artifact" } else { &name };
        let ending = format!(".{}", self.language.id());
        match name.to_lowercase().ends_with(&ending) {
            true => name.to_owned(),
            false => format!("{name}{ending}"),
        }
    }
}

/// Tells texts apart for what shows one, which starts again when it changes.
fn checksum(text: &str) -> String {
    let (mut hash, mut length) = (0x811c_9dc5_u32, 0_u32);
    for unit in text.encode_utf16() {
        hash = (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193);
        length += 1;
    }
    format!("{length:x}-{hash:x}")
}

/// The complete html and svg fences of a text, in order. Most text has none, and is not read.
fn fences(text: &str) -> Vec<(Fence, String)> {
    let lower = text.to_ascii_lowercase();
    if !["html", "svg"].iter().any(|name| {
        lower.match_indices(name).any(|(at, _)| {
            let before = lower[..at].trim_end_matches(is_space);
            before.ends_with("```") || before.ends_with("~~~")
        })
    }) {
        return Vec::new();
    }
    let fence = |token: marked::Token| match token.kind {
        // One still being written is a block of code already.
        Kind::Code {
            info: Some(info),
            text,
            closed: true,
        } => Fence::read(&info).map(|fence| (fence, text)),
        _ => None,
    };
    marked::lex(text).into_iter().filter_map(fence).collect()
}

/// The artifacts of a text, each by its place in it (`responseArtifacts`).
pub fn of_text(text: &str, id: &str) -> Vec<Artifact> {
    let fences = fences(text).into_iter().enumerate();
    fences
        .map(|(index, (fence, source))| Artifact {
            id: format!("{id}:{index}").into(),
            title: fence.title(&source, index).into(),
            language: fence.language,
            source: source.into(),
            revision: None,
        })
        .collect()
}

fn comment(block: &Block) -> Option<&SharedString> {
    match block {
        Block::Activity(own) if own.progress.is_some() && own.tool.is_none() => Some(&own.text),
        _ => None,
    }
}

/// Every artifact of a reply, those of its answer first (`messageArtifacts`): a short closing status
/// may follow the comment that delivered one.
pub fn of_message(message: &Message) -> Vec<Artifact> {
    let mut found: Vec<Artifact> = Vec::new();
    if message.role != Role::Assistant {
        return found;
    }
    let answers = message.blocks.iter().filter_map(|block| match block {
        Block::Markdown { text } => Some(text),
        _ => None,
    });
    let comments = message.blocks.iter().filter_map(comment);
    for (index, text) in answers.chain(comments).enumerate() {
        for artifact in of_text(text, &format!("{}:{index}", message.id)) {
            if !found
                .iter()
                .any(|own| own.is(artifact.language, &artifact.source))
            {
                found.push(artifact);
            }
        }
    }
    found
}

/// The page a finished reply delivered as a card of its text, which opens beside its chat as one its
/// tools made does: the last of its answer, or else of its comments (`deliveredPage`).
pub fn delivered(blocks: &[Block]) -> Option<Artifact> {
    let last = |text: &SharedString| {
        let fences = fences(text);
        let shown = |(fence, source): &(Fence, String)| fence.is_shown(source);
        let at = fences.iter().rposition(shown)?;
        let (fence, source) = &fences[at];
        Some(Artifact::of_card(&Card {
            title: fence.title(source, at).into(),
            language: fence.language,
            source: source.clone().into(),
            writing: false,
        }))
    };
    let mut commented = None;
    for block in blocks.iter().rev() {
        if let Block::Markdown { text } = block
            && let Some(page) = last(text)
        {
            return Some(page);
        }
        if commented.is_none() {
            commented = comment(block).and_then(last);
        }
    }
    commented
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn blocks(of: serde_json::Value) -> Vec<Block> {
        serde_json::from_value(of).unwrap()
    }

    fn answer(text: &str) -> serde_json::Value {
        json!({ "type": "markdown", "text": text })
    }

    fn said(text: &str) -> serde_json::Value {
        let progress = json!({ "id": text, "revision": 1 });
        json!({ "type": "activity", "text": text, "progress": progress })
    }

    fn named(name: &str, body: &str) -> String {
        format!("```html {name}\n<h1>{body}</h1>\n```")
    }

    fn title(of: serde_json::Value) -> Option<String> {
        delivered(&blocks(of)).map(|page| page.title.to_string())
    }

    #[test]
    fn a_reply_delivers_the_last_page_its_answer_shows_as_a_card() {
        let two = format!(
            "Two pages.\n\n{}\n\n{}\n\nDone.",
            named("First", "First"),
            named("Second", "Second")
        );
        let page = delivered(&blocks(json!([answer(&two)]))).unwrap();
        assert!(page.id.starts_with("card:html:"));
        assert_eq!(page.title, "Second");
        assert!(page.is(Language::Html, "<h1>Second</h1>"));
        // The same source is the same artifact, whatever names it.
        let again = delivered(&blocks(json!([answer(&named("Renamed", "Second"))])));
        assert_eq!(again.unwrap().id, page.id);
        let changed = delivered(&blocks(json!([answer(&named("Second", "Changed"))])));
        assert_ne!(changed.unwrap().id, page.id);
        // A whole page needs no name, and a drawing only a name.
        let whole = "```html\n<!doctype html><title>Report</title><p>Text</p>\n```";
        assert_eq!(title(json!([answer(whole)])).unwrap(), "Report");
        let drawing = "```svg Logo\n<svg></svg>\n```";
        assert_eq!(title(json!([answer(drawing)])).unwrap(), "Logo");
    }

    #[test]
    fn a_page_of_its_comments_counts_when_a_short_status_follows() {
        let mut of = vec![
            said(&named("Early", "Early")),
            said(&named("Late", "Late")),
            said("Checking it."),
        ];
        of.push(answer("Finished."));
        assert_eq!(title(json!(of)).unwrap(), "Late");
        of.push(answer(&named("Answer", "Answer")));
        assert_eq!(title(json!(of)).unwrap(), "Answer");
    }

    #[test]
    fn code_shown_as_code_is_no_page() {
        for text in [
            "Nothing here.",
            "```html\n<p>Snippet</p>\n```",
            "```css Styles\np {}\n```",
            "```html Cut off\n<h1>Half",
        ] {
            assert_eq!(title(json!([answer(text)])), None, "{text}");
        }
        // A call's own text is never a page.
        let tool = json!({ "id": "call", "revision": 1, "name": "Read", "category": "tool",
            "status": "complete", "facts": [], "sources": [], "agents": [] });
        let call = json!({ "type": "activity", "text": named("Call", "Call"), "tool": tool });
        assert_eq!(title(json!([call])), None);
    }

    #[test]
    fn a_fence_names_its_artifact() {
        let name = |info: &str| Fence::read(info).map(|fence| fence.name);
        assert_eq!(name("html").unwrap(), "");
        assert_eq!(name("HTML  Sales report ").unwrap(), "Sales report");
        assert_eq!(name("svg title=\"A logo\"").unwrap(), "A logo");
        assert_eq!(name("css Styles"), None);
        assert_eq!(name("htmlx"), None);
        let bare = Fence::read("html").unwrap();
        assert!(bare.is_shown(" <!-- a --> <!-- b -->\n<HTML lang=en>"));
        assert!(!bare.is_shown("<p>&lt;html></p>"));
        assert_eq!(bare.title("<p>x</p>", 1), "HTML artifact 2");
        assert_eq!(bare.title("<TITLE>é</TITLE>", 0), "é");
    }

    #[test]
    fn a_reply_holds_each_artifact_once() {
        let message: Message = serde_json::from_value(json!({
            "id": "m", "role": "assistant", "createdAt": "", "author": { "provider": "claude" },
            "blocks": [said(&named("Said", "a")), answer(&named("Written", "b")),
                answer("```svg\n<svg/>\n```"), said(&named("Again", "b"))],
        }))
        .unwrap();
        let found = of_message(&message);
        let titles: Vec<_> = found.iter().map(|own| (&*own.id, &*own.title)).collect();
        assert_eq!(
            titles,
            [
                ("m:0:0", "Written"),
                ("m:1:0", "SVG artifact 1"),
                ("m:2:0", "Said")
            ]
        );
        let named = Artifact {
            title: "../Sales: Q4 / é.html ".into(),
            ..found[0].clone()
        };
        assert_eq!(named.file_name(), "Sales Q4  é.html");
        assert_eq!(found[1].file_name(), "SVG artifact 1.svg");
    }
}
