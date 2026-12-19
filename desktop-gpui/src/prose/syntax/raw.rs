//! Byte ranges and line metrics for code and the standalone source worker.
//! Keep this module independent of GPUI and the native/web platform.

#[path = "lexer.rs"]
mod lexer;
#[path = "markup.rs"]
mod markup;

use std::{collections::HashMap, ops::Range, sync::LazyLock};
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Tint {
    Comment,
    Keyword,
    String,
    Number,
    Title,
    Type,
    Deletion,
}
pub(crate) type Ranges = Vec<(Range<usize>, Tint)>;

struct Language {
    name: &'static str,
    fold_case: bool,
    words: HashMap<&'static str, Tint>,
}
impl Language {
    fn word(&self, name: &str) -> Option<Tint> {
        if self.fold_case && name.bytes().any(|b| b.is_ascii_uppercase()) {
            self.words.get(name.to_ascii_lowercase().as_str()).copied()
        } else {
            self.words.get(name).copied()
        }
    }
}
struct Dictionary {
    languages: Vec<Language>,
    aliases: HashMap<&'static str, usize>,
}
impl Dictionary {
    fn new() -> Self {
        let mut languages = vec![];
        let mut aliases = HashMap::new();
        // Generated from the pinned highlight.js grammars by qa/prose-syntax.mjs.
        // The original BSD notice is in ../HIGHLIGHT-LICENSE.
        for line in include_str!("../languages.tsv").lines() {
            let mut cols = line.split('\t');
            let names = cols.next().unwrap();
            for name in names.split_whitespace() {
                aliases.insert(name, languages.len());
            }
            let mut entry = Language {
                name: names.split_whitespace().next().unwrap(),
                fold_case: cols.next() == Some("i"),
                words: HashMap::new(),
            };
            for (group, tint) in cols.zip([Tint::Keyword, Tint::Type, Tint::Number]) {
                if group != "-" {
                    for word in group.split_whitespace() {
                        entry.words.entry(word).or_insert(tint);
                    }
                }
            }
            languages.push(entry);
        }
        Self { languages, aliases }
    }
    fn language(&self, name: &str) -> Option<&Language> {
        let token = name.split_whitespace().next()?;
        if !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+#.-".contains(&b))
        {
            return None;
        }
        let index = *self.aliases.get(token.to_ascii_lowercase().as_str())?;
        let lang = &self.languages[index];
        match lang.name {
            "plaintext" => None,
            "python-repl" => self.language("python"),
            "shell" => self.language("bash"),
            _ => Some(lang),
        }
    }
}
static DICTIONARY: LazyLock<Dictionary> = LazyLock::new(Dictionary::new);

pub(crate) fn ranges(code: &str, language: &str) -> Ranges {
    let mut spans = Vec::new();
    if let Some(syntax) = DICTIONARY.language(language) {
        match syntax.name {
            "xml" => markup::xml(code, &mut spans),
            "diff" | "markdown" => markup::lines(code, syntax.name, &mut spans),
            _ => lexer::scan(code, syntax, &mut spans, 0),
        }
    }
    spans
}

pub(crate) fn columns(raw: &str) -> usize {
    raw.split_inclusive('\t')
        .map(|part| {
            if let Some(prefix) = part.strip_suffix('\t') {
                let width = prefix.width();
                width + 2 - width % 2
            } else {
                part.width()
            }
        })
        .sum()
}

pub(crate) fn line_index(text: &str) -> (Vec<usize>, usize) {
    let mut offsets = vec![0];
    let mut width = 0;
    let mut widest = 0;
    for line in text.split_inclusive('\n') {
        // Keep the original line delimiters in the backing buffer.
        let size = columns(line.trim_end_matches(['\r', '\n']));
        if size > width {
            widest = offsets.len() - 1;
            width = size;
        }
        let start = *offsets.last().unwrap();
        offsets.push(start + line.len());
    }
    if text.is_empty() || text.ends_with('\n') {
        offsets.push(text.len());
    }
    (offsets, widest)
}

#[cfg(any(test, target_family = "wasm"))]
pub(crate) const WIRE: u32 = 1;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
