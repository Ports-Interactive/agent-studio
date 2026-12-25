//! Text as an answer writes it: `code`, **strong**, and nothing else, with the words that are looked
//! for marked.
use super::{Child, el};

/// `text` with every place `sought` stands in marked, however it is written.
pub fn marked(text: &str, sought: &str) -> Vec<Child> {
    if sought.is_empty() {
        return vec![text.to_owned().into()];
    }
    let (low, word) = (text.to_lowercase(), sought.to_lowercase());
    // Some letters are written with others in the other case, and then where they stand is not told.
    if low.len() != text.len() {
        return vec![text.to_owned().into()];
    }
    let mut parts = Vec::new();
    let mut from = 0;
    while let Some(at) = low[from..].find(&word).map(|at| from + at) {
        let to = at + word.len();
        if !text.is_char_boundary(at) || !text.is_char_boundary(to) {
            break;
        }
        if at > from {
            parts.push(text[from..at].to_owned().into());
        }
        parts.push(el("mark").child(text[at..to].to_owned()).into());
        from = to;
    }
    if from < text.len() || parts.is_empty() {
        parts.push(text[from..].to_owned().into());
    }
    parts
}

/// `text` with what stands between backticks as code and between double stars as strong.
pub fn rich(text: &str) -> Vec<Child> {
    rich_marked(text, "")
}

pub fn rich_marked(text: &str, sought: &str) -> Vec<Child> {
    let mut parts: Vec<Child> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let next = match (rest.find('`'), rest.find("**")) {
            (Some(code), Some(strong)) => Some(code.min(strong)),
            (one, other) => one.or(other),
        };
        let Some(at) = next else {
            parts.extend(marked(rest, sought));
            break;
        };
        if at > 0 {
            parts.extend(marked(&rest[..at], sought));
        }
        let (mark, tag) = match rest[at..].starts_with('`') {
            true => ("`", "code"),
            false => ("**", "b"),
        };
        let inside = &rest[at + mark.len()..];
        // One still being written has no end yet.
        let end = inside.find(mark).unwrap_or(inside.len());
        parts.push(el(tag).children(marked(&inside[..end], sought)).into());
        rest = inside.get(end + mark.len()..).unwrap_or_default();
    }
    parts
}
