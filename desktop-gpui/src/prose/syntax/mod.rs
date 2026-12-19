//! Highlight existing UTF-8 source directly. Ranges are paint metadata.
//! Neither selection nor a clipboard/console request is reconstructed from it.
mod lexer;
mod markup;

use crate::appearance::token;
use gpui_kit::{FontStyle, HighlightStyle, base::text::CodeBlock, rgb};
use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    sync::{Arc, LazyLock},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tint {
    Comment,
    Keyword,
    String,
    Number,
    Title,
    Type,
    Deletion,
}
type Ranges = Vec<(Range<usize>, Tint)>;
type Styles = Vec<(Range<usize>, HighlightStyle)>;
type Painter = Arc<dyn Fn(&CodeBlock) -> Styles + Send + Sync>;
pub(super) type Colors = [u32; 7];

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

fn ranges(code: &str, language: &str) -> Ranges {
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
pub(super) fn colors() -> Colors {
    [
        "syntax-comment",
        "syntax-keyword",
        "syntax-string",
        "syntax-number",
        "syntax-title",
        "syntax-type",
        "syntax-deletion",
    ]
    .map(token)
}
fn styles(code: &str, language: &str, inks: Colors) -> Styles {
    ranges(code, language)
        .into_iter()
        .map(|(r, t)| (r, styled(t, &inks)))
        .collect()
}

fn styled(tint: Tint, inks: &Colors) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(inks[tint as usize]).into()),
        font_style: (tint == Tint::Comment).then_some(FontStyle::Italic),
        ..Default::default()
    }
}

/// Retain compact color roles across frames. A row may begin inside a tag,
/// comment, string, script or style block opened many rows earlier.
pub(crate) struct SourceSyntax(Ranges);

impl SourceSyntax {
    pub(crate) fn new(source: &str, language: &str) -> Self {
        let tokens = ranges(source, language);
        debug_assert!(
            tokens
                .windows(2)
                .all(|pair| pair[0].0.end <= pair[1].0.start)
        );
        Self(tokens)
    }
    pub(crate) fn visible(&self, line: Range<usize>) -> Styles {
        self.painted(line, colors())
    }
    fn painted(&self, line: Range<usize>, inks: Colors) -> Styles {
        let first = self.0.partition_point(|(token, _)| token.end <= line.start);
        self.0[first..]
            .iter()
            .take_while(|(token, _)| token.start < line.end)
            .filter_map(|(token, tint)| {
                let start = token.start.max(line.start) - line.start;
                let end = token.end.min(line.end) - line.start;
                (start < end).then(|| (start..end, styled(*tint, &inks)))
            })
            .collect()
    }
}

#[cfg(test)]
mod source_tests {
    use super::{SourceSyntax, styles};

    #[test]
    fn html_and_svg_rows_keep_multiline_context_and_follow_ink_changes() {
        for language in ["html", "svg"] {
            let source = "<svg>\n<!-- ça\nretires here -->\n<text id=\"Lima\n✈\">shape</text>\n<style>\nbody { color: red }\n</style>\n<script>\n/* comment\nend */ const value = 31;\n</script>\n</svg>";
            let syntax = SourceSyntax::new(source, language);
            for inks in [[1, 2, 3, 4, 5, 6, 7], [10, 20, 30, 40, 50, 60, 70]] {
                let all = styles(source, language, inks);
                assert!(!all.is_empty());
                let mut start = 0;
                for line in source.split('\n') {
                    let end = start + line.len();
                    let expected = all
                        .iter()
                        .filter_map(|(r, ink)| {
                            let a = r.start.max(start);
                            let b = r.end.min(end);
                            (a < b).then(|| (a - start..b - start, *ink))
                        })
                        .collect::<Vec<_>>();
                    assert_eq!(syntax.painted(start..end, inks), expected);
                    assert!(syntax.painted(start..start, inks).is_empty());
                    start = end + 1;
                }
            }
        }
    }
}
/// Source views can use the same color roles without parsing Markdown.
pub fn highlight(code: &str, language: &str) -> Vec<(Range<usize>, HighlightStyle)> {
    styles(code, language, colors())
}
thread_local! {
    static PAINTER: RefCell<Option<(Colors,Painter)>>= const { RefCell::new(None) };
}
pub(super) fn painter() -> Painter {
    // GPUI caches styles by callback identity for each parsed block. Keep the
    // Arc stable until one of the seven semantic colors actually changes.
    let current = colors();
    PAINTER.with_borrow_mut(|slot| {
        if let Some((previous, render)) = slot
            && *previous == current
        {
            return render.clone();
        }
        let paint: Painter = Arc::new(move |block| {
            let Some(label) = block.lang() else {
                return vec![];
            };
            styles(&block.code(), &label, current)
        });
        *slot = Some((current, paint.clone()));
        paint
    })
}

#[cfg(test)]
mod tests;
