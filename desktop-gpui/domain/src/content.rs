//! Only top-level markers in an answer refer to a sent record. Code, quoted
//! examples, instructions to tools and reasoning never create executable pages.
use crate::{Block, Event, Message, Properties, Role, Status};
use markdown::{ParseOptions, mdast::Node};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Weak},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub language: String,
    pub source: Arc<str>,
    pub complete: bool,
}

impl Page {
    pub fn filename(&self) -> String {
        let mut stem = self
            .title
            .chars()
            .filter(|c| c.is_alphanumeric() || " ._-".contains(*c))
            .collect::<String>()
            .trim_matches(['.', ' '])
            .chars()
            .take(80)
            .collect::<String>();
        if stem.is_empty() {
            stem = "artifact".into();
        }
        let suffix = format!(".{}", self.language);
        if !stem.to_ascii_lowercase().ends_with(&suffix) {
            stem.push_str(&suffix);
        }
        stem
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    /// A structured provider answer is literal throughout streaming and on error.
    Json(String),
    /// Stable field and index in the very same, immutable message snapshot.
    Record(&'static str, usize),
    Fence(usize, Page),
}
const FIELDS: [(&str, &str); 7] = [
    ("visualizations", "visualize"),
    ("artifacts", "artifact"),
    ("sentFiles", "files"),
    ("extraSentFiles", "files"),
    ("laterSentFiles", "files"),
    ("publishedArtifacts", "published"),
    ("screens", "screen"),
];

fn marker(text: &str) -> Option<(&str, &str)> {
    let token = text.trim().strip_prefix("<!-- ")?.strip_suffix(" -->")?;
    let (kind, id) = token.split_once(':')?;
    (matches!(kind, "visualize" | "artifact" | "files")
        && !id.is_empty()
        && id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || v == b'_' || v == b'-'))
    .then_some((kind, id))
}

fn whole(mut text: &str) -> bool {
    text = text.trim_start();
    while let Some(rest) = text.strip_prefix("<!--") {
        let Some((_, after)) = rest.split_once("-->") else {
            return false;
        };
        text = after.trim_start();
    }
    if text
        .get(..9)
        .is_some_and(|s| s.eq_ignore_ascii_case("<!doctype"))
    {
        let tail = &text[9..];
        return tail.starts_with(char::is_whitespace)
            && tail
                .trim_start()
                .get(..4)
                .is_some_and(|s| s.eq_ignore_ascii_case("html"));
    }
    text.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("<html"))
        && text[5..].starts_with(|c: char| c.is_whitespace() || matches!(c, '>' | '/'))
}

fn closed(block: &str) -> bool {
    let Some((open, rest)) = block.split_once('\n') else {
        return false;
    };
    let start = open.trim_start();
    let Some(mark @ ('~' | '\x60')) = start.chars().next() else {
        return false;
    };
    let width = start.chars().take_while(|c| *c == mark).count();
    let end = rest
        .trim_end_matches(['\r', '\n'])
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .trim_end();
    let fence = end.trim_start_matches(' ');
    width >= 3
        && fence.len() >= width
        && end.len() - fence.len() < 4
        && fence.chars().all(|c| c == mark)
}

fn document_title(source: &str) -> Option<&str> {
    let bytes = source.as_bytes();
    let start = bytes
        .windows(6)
        .position(|b| b.eq_ignore_ascii_case(b"<title"))?;
    let after = source[start..].split_once('>')?.1;
    let end = after.find('<')?;
    (end > 0
        && after[..end].chars().take(101).count() <= 100
        && after[end..]
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("</title>")))
    .then_some(&after[..end])
}

fn page(
    code: markdown::mdast::Code,
    raw: &str,
    index: usize,
    streaming: bool,
) -> Option<(Page, bool)> {
    let language = code.lang?.to_ascii_lowercase();
    if !matches!(language.as_str(), "html" | "svg") {
        return None;
    }
    let name = code.meta.as_deref().unwrap_or_default().trim();
    let name = name
        .strip_prefix("title=")
        .unwrap_or(name)
        .trim_matches(['\'', '"']);
    let complete = closed(raw);
    let replace = !name.is_empty() || language == "html" && whole(&code.value);
    if !(complete || streaming && replace) {
        return None;
    }
    let title = if !name.is_empty() {
        name.chars().take(100).collect()
    } else {
        document_title(&code.value)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} artifact {}", language.to_uppercase(), index + 1))
    };
    Some((
        Page {
            title,
            language,
            source: code.value.into(),
            complete,
        },
        replace,
    ))
}

// Keep the ordinal even when an unnamed example stays inline as code.
// The answer and its fallback buttons share one namespace.
#[derive(Default)]
struct Split {
    inline: Vec<Part>,
    examples: Vec<(usize, Page)>,
    index: usize,
}

fn has_fence(text: &str) -> bool {
    text.contains("~~~") || text.contains("\x60\x60\x60")
}

fn split(
    text: &str,
    running: bool,
    out: &mut Split,
    mut lookup: impl FnMut(&str, &str) -> Option<Part>,
) {
    let result = &mut out.inline;
    let mut position = 0;
    if (text.contains("<!-- ") || has_fence(text))
        && let Ok(Node::Root(root)) = markdown::to_mdast(text, &ParseOptions::gfm())
    {
        for node in root.children {
            let Some(range) = node.position().map(|p| p.start.offset..p.end.offset) else {
                continue;
            };
            let Some(raw) = text.get(range.clone()) else {
                continue;
            };
            let item = match node {
                Node::Html(html) => {
                    let Some((kind, id)) = marker(&html.value) else {
                        continue;
                    };
                    lookup(kind, id)
                }
                Node::Code(code) => {
                    let index = out.index;
                    let Some((page, replace)) = page(code, raw, index, running) else {
                        continue;
                    };
                    out.index += 1;
                    if !replace {
                        out.examples.push((index, page));
                        continue;
                    }
                    Some(Part::Fence(index, page))
                }
                _ => continue,
            };
            let prefix = &text[position..range.start];
            if !prefix.trim().is_empty() {
                result.push(Part::Text(prefix.into()));
            }
            result.extend(item);
            position = range.end;
        }
    }
    if !text[position..].trim().is_empty() {
        result.push(Part::Text(text[position..].into()));
    }
}

// Scan only independently authored Markdown or progress blocks. A fence may
// never be completed by a second block, a tool result, or a reasoning trace.
fn pages(source: &str) -> impl Iterator<Item = (usize, Page, bool)> {
    let nodes = if has_fence(source)
        && let Ok(Node::Root(root)) = markdown::to_mdast(source, &ParseOptions::gfm())
    {
        root.children
    } else {
        Vec::new()
    };
    let mut index = 0;
    nodes.into_iter().filter_map(move |node| {
        let Node::Code(code) = node else { return None };
        let range = code.position.as_ref()?;
        let raw = source.get(range.start.offset..range.end.offset)?;
        let (item, replace) = page(code, raw, index, false)?;
        let key = index;
        index += 1;
        Some((key, item, replace))
    })
}
type SourceKey = (String, Arc<str>);
fn source_key(p: &Page) -> SourceKey {
    (p.language.clone(), p.source.clone())
}
fn authored_comment(block: &Block) -> bool {
    block.progress_id().is_some() && block.tool().is_none()
}

#[derive(Default)]
struct PageBlocks {
    markdown: Vec<usize>,
    comments: Vec<Page>,
}
impl PageBlocks {
    fn scan(message: &Message) -> Self {
        let mut found = Self::default();
        if !structured(message) {
            for (index, block) in message.blocks.iter().enumerate() {
                if matches!(block.as_ref(), Block::Markdown { .. }) {
                    found.markdown.push(index);
                } else if authored_comment(block) && has_fence(block.text()) {
                    found
                        .comments
                        .extend(pages(block.text()).map(|(_, page, _)| page));
                }
            }
        }
        found
    }
}

/// One visible reply's page index. A collapsed history with thousands of calls
/// must not rescan tool blocks or reparse comments on every frame. Weak identity
/// keeps neither the message nor its work alive and invalidates on copy-on-write,
/// including when a replacement reuses the very same saved message ID.
#[derive(Default)]
pub struct PageIndex {
    owner: Weak<Message>,
    pages: Arc<PageBlocks>,
}
impl PageIndex {
    pub fn delivery<'a>(&mut self, message: &'a Arc<Message>) -> Delivery<'a> {
        if self.owner.as_ptr() != Arc::as_ptr(message) {
            self.pages = Arc::new(PageBlocks::scan(message));
            self.owner = Arc::downgrade(message);
        }
        Delivery::indexed(message, self.pages.clone())
    }
}

/// One placement ledger for all the messages of a single reply. The first
/// top-level marker owns each card. Unplaced cards follow the final answer,
/// even if they arrived before the text or have no marker in older saves.
pub struct Delivery<'a> {
    message: &'a Message,
    blocks: Arc<PageBlocks>,
    shown: Vec<SourceKey>,
    structured: bool,
    records: HashMap<String, Part>,
    order: Vec<String>,
}

fn structured(message: &Message) -> bool {
    !message.flag("compact")
        && message
            .settings
            .as_ref()
            .is_some_and(|s| !s.string("outputSchema").is_empty())
}

impl<'a> Delivery<'a> {
    pub fn new(message: &'a Message) -> Self {
        Self::indexed(message, Arc::new(PageBlocks::scan(message)))
    }
    fn indexed(message: &'a Message, blocks: Arc<PageBlocks>) -> Self {
        let mut records = HashMap::new();
        let mut order = Vec::new();
        for (field, kind) in FIELDS {
            for (index, row) in message.list(field).iter().enumerate() {
                let Some(id) = row["id"].as_str().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let key = format!("{kind}:{id}");
                use std::collections::hash_map::Entry;
                match records.entry(key.clone()) {
                    Entry::Vacant(v) => {
                        v.insert(Part::Record(field, index));
                        order.push(key);
                    }
                    // A revision may change the media kind and move between
                    // compatibility fields. Keep first placement, latest data.
                    Entry::Occupied(mut v) if kind == "files" => {
                        if let Part::Record(from, at) = *v.get()
                            && row["revision"].as_u64()
                                > message.list(from)[at]["revision"].as_u64()
                        {
                            v.insert(Part::Record(field, index));
                        }
                    }
                    _ => {}
                }
            }
        }
        Self {
            message,
            blocks,
            shown: Vec::new(),
            records,
            order,
            structured: structured(message),
        }
    }
    fn matched(&mut self, text: &str, running: bool, out: &mut Split) {
        split(text, running, out, |kind, id| {
            self.records.remove(&format!("{kind}:{id}"))
        });
    }

    pub fn sent(&mut self, text: &str) -> Vec<Part> {
        if self.structured {
            return vec![Part::Json(text.into())];
        }
        let mut sent = Split::default();
        self.matched(text, false, &mut sent);
        self.shown.extend(shown(&sent.inline));
        sent.inline
    }

    fn parts(&mut self, text: &str, running: bool) -> Split {
        let mut out = Split::default();
        if self.structured {
            if !text.is_empty() {
                out.inline.push(Part::Json(text.into()));
            }
            return out;
        }
        if has_fence(text) {
            // Work history joins answer blocks for presentation. When several
            // contributed, use the original boundaries for executable cards.
            let pages = self.blocks.clone();
            let message = self.message;
            let markdown = pages.markdown.iter().map(|&i| message.blocks[i].text());
            let mut parts = markdown.clone();
            let mut remaining = text;
            if let Some(first) = parts.next()
                && first.len() < text.len()
                && let Some(rest) = remaining.strip_prefix(first)
            {
                remaining = rest;
                if parts.all(|next| {
                    let Some(rest) = remaining
                        .strip_prefix("\n\n")
                        .and_then(|s| s.strip_prefix(next))
                    else {
                        return false;
                    };
                    remaining = rest;
                    true
                }) && remaining.is_empty()
                {
                    let mut blocks = markdown.peekable();
                    while let Some(block) = blocks.next() {
                        self.matched(block, running && blocks.peek().is_none(), &mut out);
                    }
                    return out;
                }
            }
        }
        self.matched(text, running, &mut out);
        out
    }

    pub fn finish(mut self, text: &str, running: bool) -> Vec<Part> {
        let Split {
            inline: mut result,
            examples,
            mut index,
        } = self.parts(text, running);
        result.extend(
            self.order
                .into_iter()
                .filter_map(|key| self.records.remove(&key)),
        );
        if !self.structured {
            // An earlier progress comment can hold the only useful output of
            // a background workflow. Do not duplicate a page already visible
            // in the final answer or in an interim message.
            if !examples.is_empty() || !self.blocks.comments.is_empty() {
                let mut seen: HashSet<_> = self.shown.into_iter().chain(shown(&result)).collect();
                for (i, p) in examples {
                    if seen.insert(source_key(&p)) {
                        result.push(Part::Fence(i, p));
                    }
                }
                for p in &self.blocks.comments {
                    if seen.insert(source_key(p)) {
                        result.push(Part::Fence(index, p.clone()));
                        index += 1;
                    }
                }
            }
        }
        result
    }
}

pub fn answer(message: &Message, text: &str) -> Vec<Part> {
    if message.role != Role::Assistant {
        return vec![Part::Text(text.into())];
    }
    Delivery::new(message).finish(text, message.running())
}

fn shown(parts: &[Part]) -> impl Iterator<Item = SourceKey> {
    parts.iter().filter_map(|part| match part {
        Part::Fence(_, page) if page.complete => Some(source_key(page)),
        _ => None,
    })
}

/// A plan, reasoning, tool input or file content can never be a delivery.
pub fn delivered(message: &Message) -> Option<(String, Page)> {
    if message.role != Role::Assistant || message.status != Status::Complete || structured(message)
    {
        return None;
    }
    let mut comment = None;
    for (i, block) in message.blocks.iter().enumerate().rev() {
        let answer = matches!(block.as_ref(), Block::Markdown { .. });
        if !answer && (comment.is_some() || !authored_comment(block)) {
            continue;
        }
        if let Some((index, page, _)) = pages(block.text()).filter(|(_, _, card)| *card).last() {
            if answer {
                return Some((format!("answer:{index}"), page));
            }
            comment = Some((format!("progress:{i}:{index}"), page));
        }
    }
    comment
}
pub fn progress(text: &str, streaming: bool) -> Vec<Part> {
    let mut out = Split::default();
    split(text, streaming, &mut out, |_, _| None);
    out.inline
}

pub fn from_record(v: &Value) -> Option<Page> {
    Event::display_revision("artifacts", v)?;
    let language = v["language"].as_str()?;
    let source = v["source"].as_str()?;
    Some(Page {
        title: v["title"].as_str()?.into(),
        language: language.into(),
        source: source.into(),
        complete: true,
    })
}
