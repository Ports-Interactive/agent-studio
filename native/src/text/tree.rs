//! What a text shows: its blocks, and the lines, links and code in them, whether marked wrote them or
//! HTML of the text's own. Nothing here knows of sizes or colors (layout.rs).
use super::{
    artifacts::{self, Fence},
    code::{Colors, Console, shell},
    highlight, links,
    marked::{self, Kind, Span as Piece, Token, entities},
    style::Ink,
};
use gpui_kit::SharedString;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Lines(LineKind, Arc<Inline>),
    Rule,
    Quote(Vec<Block>),
    List(List),
    Table(Table),
    Code(Arc<Code>),
    /// An artifact in place of its code (`artifact-card`).
    Card(Arc<Card>),
}

/// What some lines of text are, which decides their size and the room around them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LineKind {
    Paragraph,
    Heading(u8),
    /// Text with no block of its own, as the lines of a list's item are.
    Bare,
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub ordered: bool,
    /// The number of its first item.
    pub start: i64,
    pub items: Vec<Vec<Block>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub heads: bool,
    pub blocks: Vec<Block>,
}

/// A block of code.
#[derive(Debug)]
pub struct Code {
    /// What its fence names, in small letters, or nothing.
    pub label: SharedString,
    /// The language it is colored in.
    pub language: Option<&'static str>,
    /// What the block shows, which is what its Copy copies.
    pub text: SharedString,
    /// Its controls stand over it, once its fence has closed.
    pub controls: bool,
    /// The shell that runs it.
    pub shell: Option<Console>,
    pub colors: Colors,
}

impl PartialEq for Code {
    fn eq(&self, other: &Self) -> bool {
        (&self.label, &self.text) == (&other.label, &other.text) && self.controls == other.controls
    }
}

/// An artifact a text holds, as the card that opens it.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: SharedString,
    pub language: artifacts::Language,
    pub source: SharedString,
    /// It is still being written.
    pub writing: bool,
}

/// Text in lines: its characters, and how each run of them is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inline {
    /// With `\n` where a line is broken, and [`OBJECT`] for what is no text.
    pub text: SharedString,
    pub spans: Vec<Span>,
    pub links: Vec<Link>,
}

impl Inline {
    /// Text that is shown as it is written, its spaces and lines kept (`white-space: pre-wrap`).
    pub fn plain(text: SharedString) -> Self {
        let span = (!text.is_empty()).then(|| Span {
            end: text.len(),
            style: Style::default(),
            object: None,
        });
        Self {
            text,
            spans: span.into_iter().collect(),
            links: Vec::new(),
        }
    }
}

/// What stands in a text for something that is none, as browsers have it.
pub const OBJECT: char = '\u{fffc}';

/// A run of text up to `end`, all of it drawn alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub end: usize,
    pub style: Style,
    pub object: Option<Object>,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Style {
    /// Its color, which the innermost of what stands around it gives it.
    pub ink: Ink,
    /// Its weight, where that is not its block's.
    pub weight: Option<u16>,
    pub emphasis: bool,
    /// It is struck through, in the color the line through it took where it began.
    pub deleted: Option<Ink>,
    /// The piece of code it belongs to, each of which has a chip of its own.
    pub code: Option<u32>,
    /// The link it belongs to.
    pub link: Option<u32>,
}

impl Style {
    pub fn strong(self) -> Self {
        Self {
            ink: Ink::Strong,
            weight: Some(600),
            ..self
        }
    }

    pub fn emphasis(self) -> Self {
        Self {
            emphasis: true,
            ..self
        }
    }

    pub fn deleted(self) -> Self {
        Self {
            deleted: Some(self.ink),
            ..self
        }
    }

    /// Within the piece of code `number`.
    pub fn code(self, number: u32) -> Self {
        Self {
            ink: Ink::Strong,
            code: Some(number),
            ..self
        }
    }

    /// Within the link `number`.
    pub fn link(self, number: u32) -> Self {
        Self {
            ink: Ink::Link,
            weight: Some(500),
            link: Some(number),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Object {
    /// The mark of a link's site.
    Mark,
    /// The box of a task.
    Checkbox(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// The page it opens, if it opens one.
    pub address: Option<SharedString>,
    pub title: Option<SharedString>,
    /// The site whose icon stands before it.
    pub site: Option<SharedString>,
    /// What it names within the app, for a text that leads there (`links::memory`).
    pub within: Option<SharedString>,
}

/// How a text shows its artifacts (`ArtifactCards` in markdown.ts).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Artifacts {
    /// As the code they are.
    #[default]
    Code,
    /// As cards in place of their code.
    Cards,
    /// As cards, also the one its reply is still writing.
    Writing,
}

/// Puts lines together: runs of spaces become one, as in a page.
#[derive(Default)]
pub struct Lines {
    text: String,
    spans: Vec<Span>,
    links: Vec<Link>,
    chips: u32,
    /// The text goes on after a space, or begins a line.
    spaced: bool,
}

impl Lines {
    pub fn new() -> Self {
        Self {
            spaced: true,
            ..Self::default()
        }
    }

    fn cover(&mut self, style: Style) {
        let end = self.text.len();
        match self.spans.last_mut() {
            Some(last) if last.style == style && last.object.is_none() => last.end = end,
            _ => self.spans.push(Span {
                end,
                style,
                object: None,
            }),
        }
    }

    pub fn text(&mut self, text: &str, style: Style) {
        let before = self.text.len();
        for c in text.chars() {
            match c {
                ' ' | '\t' | '\n' | '\r' if self.spaced => {}
                ' ' | '\t' | '\n' | '\r' => {
                    self.text.push(' ');
                    self.spaced = true;
                }
                c => {
                    self.text.push(c);
                    self.spaced = false;
                }
            }
        }
        if self.text.len() > before {
            self.cover(style);
        }
    }

    pub fn object(&mut self, object: Object, style: Style) {
        self.text.push(OBJECT);
        self.spaced = false;
        self.spans.push(Span {
            end: self.text.len(),
            style,
            object: Some(object),
        });
    }

    /// Takes the space away that a line ends with.
    fn trim(&mut self) {
        if !(self.spaced && self.text.ends_with(' ')) {
            return;
        }
        self.text.pop();
        let end = self.text.len();
        while let Some(last) = self.spans.last_mut() {
            last.end = last.end.min(end);
            let begins = self.spans.iter().rev().nth(1).map_or(0, |span| span.end);
            if begins < end || self.spans.is_empty() {
                break;
            }
            self.spans.pop();
        }
    }

    pub fn line_break(&mut self, style: Style) {
        self.trim();
        self.text.push('\n');
        self.cover(style);
        self.spaced = true;
    }

    /// The number of one more chip in the lines.
    pub fn add_chip(&mut self) -> u32 {
        self.chips += 1;
        self.chips
    }

    /// A piece of code, whose chip is a new one.
    pub fn code(&mut self, text: &str, style: Style) {
        let style = style.code(self.add_chip());
        let before = self.text.len();
        self.text(text, style);
        if self.text.len() == before {
            self.empty_chip(style);
        }
    }

    /// A chip shows with nothing in it too.
    pub fn empty_chip(&mut self, style: Style) {
        self.text.push('\u{200b}');
        self.cover(style);
    }

    /// How much text the lines hold so far.
    pub fn size(&self) -> usize {
        self.text.len()
    }

    /// A link the lines hold, by its number.
    pub fn add_link(&mut self, link: Link) -> u32 {
        self.links.push(link);
        self.links.len() as u32 - 1
    }

    /// Begins a link with the mark of its site, and answers how its text is drawn.
    pub fn link(&mut self, link: Link, style: Style) -> Style {
        let marked = link.site.is_some();
        let style = style.link(self.add_link(link));
        if marked {
            self.object(Object::Mark, style);
        }
        style
    }

    pub fn finish(mut self) -> Inline {
        self.trim();
        Inline {
            text: self.text.into(),
            spans: self.spans,
            links: self.links,
        }
    }
}

/// Makes the blocks of tokens.
pub struct Builder {
    pub artifacts: Artifacts,
    /// The html and svg blocks so far, which name an artifact that has no name of its own.
    pub count: usize,
}

impl Builder {
    pub fn new(artifacts: Artifacts) -> Self {
        Self {
            artifacts,
            count: 0,
        }
    }

    pub fn blocks(&mut self, tokens: &[Token]) -> Vec<Block> {
        if holds_html(tokens) {
            return super::sanitize::blocks(tokens, self);
        }
        let mut blocks = Vec::new();
        self.add(tokens, &mut blocks);
        blocks
    }

    /// The blocks of tokens that hold no HTML of their own.
    fn add(&mut self, tokens: &[Token], blocks: &mut Vec<Block>) {
        // Lines with no block of their own, up to the next that has one.
        let mut bare = Lines::new();
        for token in tokens {
            match &token.kind {
                Kind::Text(words) => {
                    self.words(words, &mut bare);
                    continue;
                }
                Kind::Checkbox(checked) => {
                    checkbox(*checked, &mut bare);
                    continue;
                }
                Kind::Space | Kind::Definition | Kind::Html(_) => continue,
                _ => {}
            }
            flush(&mut bare, blocks);
            blocks.push(match &token.kind {
                Kind::Heading { depth, words } => {
                    Block::Lines(LineKind::Heading(*depth), self.lines(words))
                }
                Kind::Paragraph(words) => Block::Lines(LineKind::Paragraph, self.lines(words)),
                Kind::Rule => Block::Rule,
                Kind::Code { info, text, closed } => self.code(info.as_deref(), text, *closed),
                Kind::Quote(tokens) => {
                    let mut within = Vec::new();
                    self.add(tokens, &mut within);
                    Block::Quote(within)
                }
                Kind::List(list) => {
                    let mut items = Vec::with_capacity(list.items.len());
                    for item in &list.items {
                        let mut within = Vec::new();
                        self.add(&item.tokens, &mut within);
                        items.push(within);
                    }
                    Block::List(List {
                        ordered: list.ordered,
                        start: list.start as i64,
                        items,
                    })
                }
                Kind::Table(table) => {
                    let head = std::iter::once((true, &table.head));
                    let rows = head.chain(table.rows.iter().map(|row| (false, row)));
                    let cell = |heads: bool, words: &marked::Words| {
                        let mut lines = Lines::new();
                        self.words(words, &mut lines);
                        let mut blocks = Vec::new();
                        flush(&mut lines, &mut blocks);
                        Cell { heads, blocks }
                    };
                    let rows = rows
                        .map(|(heads, row)| row.iter().map(|words| cell(heads, words)).collect());
                    Block::Table(Table {
                        rows: rows.collect(),
                    })
                }
                _ => continue,
            });
        }
        flush(&mut bare, blocks);
    }

    fn lines(&self, words: &marked::Words) -> Arc<Inline> {
        let mut lines = Lines::new();
        self.words(words, &mut lines);
        Arc::new(lines.finish())
    }

    fn words(&self, words: &marked::Words, lines: &mut Lines) {
        if let Some(checked) = words.checkbox {
            checkbox(checked, lines);
        }
        pieces(&words.spans, Style::default(), lines);
    }

    /// A fenced or indented block, as `codeBlock` in markdown.ts has it.
    pub fn code(&mut self, info: Option<&str>, text: &str, closed: bool) -> Block {
        if let Some(fence) = info.and_then(Fence::read) {
            let index = self.count;
            self.count += usize::from(closed);
            let shown = match self.artifacts {
                Artifacts::Code => false,
                Artifacts::Cards => closed,
                Artifacts::Writing => true,
            };
            if shown && fence.is_shown(text) {
                return Block::Card(Arc::new(Card {
                    title: fence.title(text, index).into(),
                    language: fence.language,
                    source: text.to_owned().into(),
                    writing: !closed,
                }));
            }
        }
        let label = info.and_then(|info| info.split_whitespace().next());
        let label = label.unwrap_or_default().to_lowercase();
        let is_name = |b: u8| b.is_ascii_alphanumeric() || b"_+#.-".contains(&b);
        let label = match label.bytes().all(is_name) {
            true => label,
            false => String::new(),
        };
        let language = highlight::language(&label);
        // Code nothing colors is written without the empty line it may end with.
        let text = match language {
            Some(_) => text,
            None => text.strip_suffix('\n').unwrap_or(text),
        };
        Block::Code(Arc::new(Code {
            shell: shell(&label),
            label: label.into(),
            language,
            text: text.to_owned().into(),
            controls: closed,
            colors: Colors::default(),
        }))
    }
}

/// The lines so far, as a block of their own if there are any.
pub fn flush(lines: &mut Lines, blocks: &mut Vec<Block>) {
    let own = std::mem::replace(lines, Lines::new()).finish();
    if !own.text.is_empty() {
        blocks.push(Block::Lines(LineKind::Bare, Arc::new(own)));
    }
}

fn checkbox(checked: bool, lines: &mut Lines) {
    lines.object(Object::Checkbox(checked), Style::default());
    lines.text(" ", Style::default());
}

/// Adds the pieces of a line, none of them HTML but what shows nothing.
fn pieces(spans: &[Piece], style: Style, lines: &mut Lines) {
    for span in spans {
        match span {
            Piece::Text { text, .. } => lines.text(&entities::read(text), style),
            Piece::Escape(c) => lines.text(c.encode_utf8(&mut [0; 4]), style),
            Piece::Strong(spans) => pieces(spans, style.strong(), lines),
            Piece::Emphasis(spans) => pieces(spans, style.emphasis(), lines),
            Piece::Deleted(spans) => pieces(spans, style.deleted(), lines),
            Piece::Code(text) => lines.code(text, style),
            Piece::Break => lines.line_break(style),
            Piece::Html(tag) if is_break(tag) => lines.line_break(style),
            Piece::Html(_) | Piece::Image => {}
            Piece::Link { href, title, spans } => {
                let site = links::site(href);
                // 1.x writes the title of a link to a page as it stands, and leaves any other to marked.
                let title = title.as_ref().map(|title| match &site {
                    Some(_) => title.clone().into(),
                    None => entities::read(title).into(),
                });
                let link = Link {
                    address: site.as_ref().map(|site| site.address.clone()),
                    title,
                    site: site.map(|site| site.origin),
                    within: links::memory(href),
                };
                let style = lines.link(link, style);
                pieces(spans, style, lines);
            }
        }
    }
}

/// The name of a tag within a line, in small letters.
fn tag_name(tag: &str) -> String {
    let name = tag.trim_start_matches(['<', '/']);
    let end = name.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
    name[..end.unwrap_or(name.len())].to_lowercase()
}

fn is_break(tag: &str) -> bool {
    tag_name(tag) == "br"
}

/// Whether some tokens hold HTML that changes more than the line it stands in: they are then read
/// as a browser reads the page marked writes of them.
pub fn holds_html(tokens: &[Token]) -> bool {
    let words = |words: &marked::Words| words.spans.iter().any(|span| is_html(span, false));
    tokens.iter().any(|token| match &token.kind {
        Kind::Html(text) => !is_comment(text),
        Kind::Heading { words: own, .. } | Kind::Paragraph(own) | Kind::Text(own) => words(own),
        Kind::Quote(tokens) => holds_html(tokens),
        Kind::List(list) => list.items.iter().any(|item| holds_html(&item.tokens)),
        Kind::Table(table) => {
            let cells = table.head.iter().chain(table.rows.iter().flatten());
            cells.into_iter().any(words)
        }
        _ => false,
    })
}

/// One comment and nothing else.
fn is_comment(text: &str) -> bool {
    let text = text.trim();
    text.starts_with("<!--") && text.find("-->") == Some(text.len() - 3)
}

/// Tags a reply may not have and whose text stays: without them the line reads the same.
const PASSED_OVER: &str = "abbr b big cite dfn i img kbd mark q s samp small sub sup u var wbr";

fn is_html(span: &Piece, in_link: bool) -> bool {
    let within = |spans: &[Piece], in_link: bool| spans.iter().any(|span| is_html(span, in_link));
    match span {
        Piece::Html(tag) if tag.starts_with("<!") => !is_comment(tag),
        Piece::Html(tag) => {
            let name = tag_name(tag);
            let closes = tag.starts_with("</");
            !(name == "br" && !closes || PASSED_OVER.split(' ').any(|own| own == name))
        }
        Piece::Text { text, raw } => *raw && text.contains('<'),
        // A browser lets no link stand in another.
        Piece::Link { spans, .. } => in_link || within(spans, true),
        Piece::Strong(spans) | Piece::Emphasis(spans) | Piece::Deleted(spans) => {
            within(spans, in_link)
        }
        _ => false,
    }
}
