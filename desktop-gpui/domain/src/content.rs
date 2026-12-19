//! Only top-level markers in an answer refer to a sent record. Code, quoted
//! examples, instructions to tools and reasoning never create executable pages.
use crate::{Message, Properties, Role};
use markdown::{ParseOptions, mdast::Node};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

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
        name.to_owned()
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

fn split(
    text: &str,
    running: bool,
    mut lookup: impl FnMut(&str, &str) -> Option<Part>,
) -> Vec<Part> {
    let mut result = Vec::new();
    let mut tail = Vec::new();
    let mut position = 0;
    let mut index = 0;
    if (text.contains("<!-- ") || text.contains("~~~") || text.contains("\x60\x60\x60"))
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
                    let Some((page, replace)) = page(code, raw, index, running) else {
                        continue;
                    };
                    let part = Part::Fence(index, page);
                    index += 1;
                    if !replace {
                        tail.push(part);
                        continue;
                    }
                    Some(part)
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
    result.extend(tail);
    result
}

/// One placement ledger for all the messages of a single reply. The first
/// top-level marker owns each card. Unplaced cards follow the final answer,
/// even if they arrived before the text or have no marker in older saves.
pub struct Delivery {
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

impl Delivery {
    pub fn new(message: &Message) -> Self {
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
            records,
            order,
            structured: structured(message),
        }
    }
    fn matched(&mut self, text: &str, running: bool) -> Vec<Part> {
        split(text, running, |kind, id| {
            self.records.remove(&format!("{kind}:{id}"))
        })
    }
    pub fn sent(&mut self, text: &str) -> Vec<Part> {
        self.matched(text, false)
    }
    pub fn finish(mut self, text: &str, running: bool) -> Vec<Part> {
        let mut result = if self.structured {
            if text.is_empty() {
                Vec::new()
            } else {
                vec![Part::Json(text.into())]
            }
        } else {
            self.matched(text, running)
        };
        result.extend(
            self.order
                .into_iter()
                .filter_map(|key| self.records.remove(&key)),
        );
        result
    }
}

pub fn answer(message: &Message, text: &str) -> Vec<Part> {
    if message.role != Role::Assistant {
        return vec![Part::Text(text.into())];
    }
    Delivery::new(message).finish(text, message.running())
}

/// A plan, reasoning, tool input or file content can never be a delivery.
pub fn delivered(message: &Message) -> Option<(String, Page)> {
    if message.role != Role::Assistant || message.running() {
        return None;
    }
    let last = |source: &str, tag: &str| {
        let root = if source.contains("~~~") || source.contains("\x60\x60\x60") {
            markdown::to_mdast(source, &ParseOptions::gfm()).ok()
        } else {
            None
        };
        let Some(Node::Root(root)) = root else {
            return None;
        };
        let mut index = 0;
        let mut page_result = None;
        for node in root.children {
            let Node::Code(code) = node else { continue };
            let Some(raw) = code
                .position
                .as_ref()
                .and_then(|r| source.get(r.start.offset..r.end.offset))
            else {
                continue;
            };
            if let Some((page, replace)) = page(code, raw, index, false) {
                if replace {
                    page_result = Some((format!("{tag}:{index}"), page));
                }
                index += 1;
            }
        }
        page_result
    };
    let answer = if structured(message) {
        None
    } else {
        last(&message.text(), "answer")
    };
    answer.or_else(|| {
        message
            .blocks
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, b)| b.progress_id().is_some())
            .find_map(|(i, b)| last(b.text(), &format!("progress:{i}")))
    })
}

pub fn progress(text: &str, streaming: bool) -> Vec<Part> {
    split(text, streaming, |_, _| None)
}

pub fn from_record(v: &Value) -> Option<Page> {
    let language = v["language"].as_str()?;
    if !matches!(language, "html" | "svg") {
        return None;
    }
    let source = v["source"].as_str().filter(|s| !s.trim().is_empty())?;
    Some(Page {
        title: v["title"].as_str()?.into(),
        language: language.into(),
        source: source.into(),
        complete: true,
    })
}
