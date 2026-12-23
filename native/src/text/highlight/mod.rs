//! Code in color as 1.x has it: highlight.js's own grammars and its way through them, whose classes
//! the rules of `styles.css` color.
mod engine;
mod grammar;
#[cfg(test)]
mod tests;

pub use grammar::language;

use std::ops::Range;

/// The colors of code, each a token of the look (`--syntax-*`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Syntax {
    /// The code's own.
    #[default]
    Plain,
    Comment,
    Keyword,
    String,
    Number,
    Title,
    Type,
    Deletion,
}

/// How a piece of code is drawn.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Paint {
    pub color: Syntax,
    pub italic: bool,
    pub bold: bool,
}

/// A piece of code, up to `end`, all of it drawn alike.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Run {
    pub end: usize,
    pub paint: Paint,
}

impl Paint {
    /// What stands within, whose scope the rules of `styles.css` may draw another way.
    fn within(self, scope: &str) -> Self {
        let color = match scope.split('.').next().unwrap_or(scope) {
            "comment" | "quote" => {
                return Self {
                    color: Syntax::Comment,
                    italic: true,
                    ..self
                };
            }
            "emphasis" => {
                return Self {
                    italic: true,
                    ..self
                };
            }
            "strong" => return Self { bold: true, ..self },
            "keyword" | "selector-tag" | "literal" | "doctag" => Syntax::Keyword,
            "string" | "regexp" | "template-tag" | "template-variable" | "addition" => {
                Syntax::String
            }
            "number" | "attr" | "attribute" | "variable" | "symbol" | "bullet" => Syntax::Number,
            "title" | "section" | "selector-id" | "selector-class" => Syntax::Title,
            "type" | "built_in" | "name" | "meta" => Syntax::Type,
            "deletion" => Syntax::Deletion,
            _ => return self,
        };
        Self { color, ..self }
    }
}

#[derive(Default)]
struct Runs {
    held: Vec<Paint>,
    paint: Paint,
    runs: Vec<Run>,
}

impl engine::Emitter for Runs {
    fn open(&mut self, scope: &str) {
        self.held.push(self.paint);
        self.paint = self.paint.within(scope);
    }

    fn open_language(&mut self, _: &str) {
        self.held.push(self.paint);
    }

    fn close(&mut self) {
        self.paint = self.held.pop().unwrap_or_default();
    }

    fn text(&mut self, text: Range<usize>) {
        match self.runs.last_mut() {
            Some(last) if last.paint == self.paint => last.end = text.end,
            _ => self.runs.push(Run {
                end: text.end,
                paint: self.paint,
            }),
        }
    }
}

/// `code` in the colors of `language`, by the name [`language`] gives it. One run where there is
/// nothing to color.
pub fn runs(language: &str, code: &str) -> Vec<Run> {
    let mut runs = Runs::default();
    if engine::walk(language, code, &mut runs) {
        return runs.runs;
    }
    vec![Run {
        end: code.len(),
        paint: Paint::default(),
    }]
}

/// Makes ready what coloring `language` takes, which takes a moment the first time.
pub fn prepare(language: &str) {
    if let Some(grammar) = grammar::grammar(language) {
        grammar.prepare();
    }
}
