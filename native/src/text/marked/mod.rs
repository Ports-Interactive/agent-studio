//! GitHub Markdown as 1.x reads it: marked 17 with `gfm` and `breaks` on (src/lib/markdown.ts), rule
//! by rule, since how a reply looks depends on what marked makes of the odd things models write.
//! The names are marked's where a name helps to find the rule there.
mod address;
mod block;
mod classes;
mod emphasis;
pub mod entities;
pub mod html;
mod inline;
mod rules;
mod tags;
#[cfg(test)]
mod tests;

pub use block::Links;
pub use classes::{is_space, trim};

use std::borrow::Cow;

/// How many quotes, lists or pieces of a line may stand within one another before what they hold is
/// text as it is written. marked goes on until the browser's stack ends, and shows nothing then.
const DEEPEST: usize = 100;

/// A block of a text, with all of it as written.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub raw: String,
    pub kind: Kind,
}

impl Token {
    fn new(raw: &str, kind: Kind) -> Self {
        Self {
            raw: raw.into(),
            kind,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Blank lines.
    Space,
    Code {
        /// What stands after its opening fence, or none for code that is only indented.
        info: Option<String>,
        text: String,
        /// Its closing fence has come.
        closed: bool,
    },
    Heading {
        depth: u8,
        words: Words,
    },
    Rule,
    Quote(Vec<Token>),
    List(List),
    Html(String),
    Table(Table),
    /// The address of a link, which shows nothing.
    Definition,
    Paragraph(Words),
    /// Lines of a list's item with no paragraph of their own.
    Text(Words),
    /// The box of a task.
    Checkbox(bool),
}

/// Text within lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub text: String,
    /// The box of a task before it.
    pub checkbox: Option<bool>,
    pub spans: Vec<Span>,
}

impl Words {
    fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub ordered: bool,
    pub start: u64,
    pub loose: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub tokens: Vec<Token>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub align: Vec<Align>,
    pub head: Vec<Cell>,
    pub rows: Vec<Vec<Cell>>,
}

pub type Cell = Words;

/// A piece of what stands within lines.
#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    /// Text, whose entities are still to be read. `raw` text is a piece of HTML as it is.
    Text {
        text: String,
        raw: bool,
    },
    /// A character that a backslash took its meaning from.
    Escape(char),
    /// A tag, or a comment.
    Html(String),
    Link {
        href: String,
        title: Option<String>,
        spans: Vec<Span>,
    },
    /// An image, which a reply never shows.
    Image,
    Strong(Vec<Span>),
    Emphasis(Vec<Span>),
    Deleted(Vec<Span>),
    Code(String),
    Break,
}

/// `text` with one character for each line's end, as marked reads it.
pub fn normal(text: &str) -> Cow<'_, str> {
    match text.contains('\r') {
        true => Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n")),
        false => Cow::Borrowed(text),
    }
}

/// Every block of `text`.
pub fn lex(text: &str) -> Vec<Token> {
    lex_on(&normal(text), &mut Links::new())
}

/// Every block of a [`normal`] text that goes on from one that defined `links`, to which it adds
/// its own.
pub fn lex_on(text: &str, links: &mut Links) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut blocks = block::Blocks {
        links,
        top: true,
        depth: 0,
    };
    blocks.lex(text, &mut tokens, false);
    inline::Inline::new(links).tokens(&mut tokens);
    tokens
}
