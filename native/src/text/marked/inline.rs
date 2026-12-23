//! marked's inline lexer: what stands within the lines of a paragraph, a heading or a cell.
use super::{
    DEEPEST, Kind, Span, Token, Words,
    address::{self, Closing},
    block::Links,
    classes::{is_letter_or_digit, is_mail, is_mark, is_space, label, run, trim, unescaped},
    emphasis::{Delimiters, Role, covered},
    rules,
    tags::tag_length,
};

pub struct Inline<'a> {
    links: &'a Links,
    /// Within a link's text, in which no address becomes a link of its own.
    in_link: bool,
    /// Within a tag whose text stays as it is written.
    in_raw: bool,
    /// How many pieces hold the one read now.
    depth: usize,
}

/// The character before a piece of text, as the rules for emphasis ask for it.
#[derive(Clone, Copy, PartialEq)]
enum Before {
    Nothing,
    /// A space or punctuation.
    Mark,
    Word,
    Other,
}

impl Before {
    fn of(c: char) -> Self {
        match c {
            // marked looks at the last half of a character that takes two, which is neither.
            c if c > '\u{ffff}' => Self::Other,
            '*' | '_' => Self::Other,
            c if is_space(c) || is_mark(c) => Self::Mark,
            c if is_letter_or_digit(c) => Self::Word,
            _ => Self::Other,
        }
    }

    /// Whether a delimiter with punctuation after it opens emphasis here.
    fn lets_marks_open(self) -> bool {
        matches!(self, Self::Nothing | Self::Mark)
    }
}

/// The text the lexer goes through, and what of it is left.
struct Line<'a> {
    whole: &'a str,
    left: &'a str,
    /// The whole with what emphasis skips over covered, made once a mark asks for it.
    covered: Option<String>,
}

impl Line<'_> {
    /// What is left from `past` on, as the covered text has it.
    fn covered(&mut self, past: usize, links: &Links) -> &str {
        let at = self.whole.len() - self.left.len() + past;
        let whole = self.whole;
        &self.covered.get_or_insert_with(|| covered(whole, links))[at..]
    }
}

impl<'a> Inline<'a> {
    pub fn new(links: &'a Links) -> Self {
        Self {
            links,
            in_link: false,
            in_raw: false,
            depth: 0,
        }
    }

    /// Reads the words of every one of `tokens`, in order.
    pub fn tokens(&mut self, tokens: &mut [Token]) {
        for token in tokens {
            match &mut token.kind {
                Kind::Heading { words, .. } | Kind::Paragraph(words) | Kind::Text(words) => {
                    self.words(words)
                }
                Kind::Quote(tokens) => self.tokens(tokens),
                Kind::List(list) => {
                    for item in &mut list.items {
                        self.tokens(&mut item.tokens);
                    }
                }
                Kind::Table(table) => {
                    let cells = table.head.iter_mut();
                    for cell in cells.chain(table.rows.iter_mut().flatten()) {
                        self.words(cell);
                    }
                }
                _ => {}
            }
        }
    }

    fn words(&mut self, words: &mut Words) {
        words.spans = self.spans(&words.text);
    }

    fn spans(&mut self, text: &str) -> Vec<Span> {
        if self.depth == DEEPEST {
            let text = text.into();
            return vec![Span::Text { text, raw: false }];
        }
        self.depth += 1;
        let mut spans: Vec<Span> = Vec::new();
        let mut line = Line {
            whole: text,
            left: text,
            covered: None,
        };
        let mut before = Before::Nothing;
        while let Some(first) = line.left.bytes().next() {
            let previous = std::mem::replace(&mut before, Before::Nothing);
            if let Some((span, length)) = self.special(first, &mut line, previous) {
                line.left = &line.left[length..];
                match (span, spans.last_mut()) {
                    // A bracket that begins no link is text, which goes on with the text before it.
                    (Span::Text { text, .. }, Some(Span::Text { text: last, .. })) => {
                        last.push_str(&text)
                    }
                    (span, _) => spans.push(span),
                }
                continue;
            }
            let (own, rest) = line.left.split_at(text_length(line.left));
            line.left = rest;
            // A run of underscores leaves what stands before it.
            before = match own.chars().next_back() {
                Some('_') | None => previous,
                Some(last) => Before::of(last),
            };
            match spans.last_mut() {
                Some(Span::Text { text, .. }) => text.push_str(own),
                _ => spans.push(Span::Text {
                    text: own.into(),
                    raw: self.in_raw,
                }),
            }
        }
        self.depth -= 1;
        spans
    }

    /// What `first` begins, if it is more than text, and how much it takes.
    fn special(&mut self, first: u8, line: &mut Line, before: Before) -> Option<(Span, usize)> {
        let text = line.left;
        match first {
            b'\\' => match text[1..].chars().next() {
                Some(next) if next.is_ascii_punctuation() => Some((Span::Escape(next), 2)),
                _ => line_break(text),
            },
            b' ' | b'\n' => line_break(text),
            b'<' => self.tag(text).or_else(|| address::bracketed(text)),
            b'[' | b'!' => self.link(text).or_else(|| self.named_link(text)),
            b'*' | b'_' => self.emphasis(line, before).or_else(|| self.standing(text)),
            b'`' => code_run(text, false).map(|(count, end)| {
                let code = text[count..end - count].replace('\n', " ");
                (Span::Code(without_ends(code)), end)
            }),
            b'~' => self.deleted(line, before),
            _ => self.standing(text),
        }
    }

    /// `url`: an address that stands by itself, unless it is a link's text.
    fn standing(&mut self, text: &str) -> Option<(Span, usize)> {
        (!self.in_link).then(|| address::standing(text))?
    }

    /// `tag`
    fn tag(&mut self, text: &str) -> Option<(Span, usize)> {
        let length = tag_length(text)?;
        let tag = &text[..length];
        // `^<(pre|code|kbd|script)(\s|>)`, or the tag that closes one.
        let keeps_text = |opens: &str| {
            let rest = tag.strip_prefix(opens).unwrap_or_default();
            ["pre", "code", "kbd", "script"].iter().any(|name| {
                let next = rest.as_bytes().get(name.len());
                next.is_some_and(|b| *b == b'>' || b.is_ascii_whitespace())
                    && rest[..name.len()].eq_ignore_ascii_case(name)
            })
        };
        let is = |own: &str| {
            let head = tag.as_bytes().get(..own.len());
            head.is_some_and(|head| head.eq_ignore_ascii_case(own.as_bytes()))
        };
        if !self.in_link && is("<a ") {
            self.in_link = true;
        } else if self.in_link && is("</a>") {
            self.in_link = false;
        }
        if !self.in_raw && keeps_text("<") {
            self.in_raw = true;
        } else if self.in_raw && keeps_text("</") {
            self.in_raw = false;
        }
        Some((Span::Html(tag.into()), length))
    }

    /// A link or an image to `href`, whose text is `text` as it is written.
    fn linked(&mut self, image: bool, text: &str, href: String, title: Option<String>) -> Span {
        let text = text.replace("\\[", "[").replace("\\]", "]");
        self.in_link = true;
        let spans = self.spans(&text);
        self.in_link = false;
        if image {
            return Span::Image;
        }
        Span::Link {
            href,
            title: title.filter(|title| !title.is_empty()),
            spans,
        }
    }

    /// `link`: `[text](address "title")`
    fn link(&mut self, text: &str) -> Option<(Span, usize)> {
        let image = text.starts_with('!');
        let start = 1 + usize::from(image);
        text[start - 1..].strip_prefix('[')?;
        let words = address::label_length(&text[start..])?;
        let after = text[start + words..].strip_prefix("](")?;
        let from = text.len() - after.trim_start_matches(is_space).len();
        let found = address::target(text, from)?;
        let (mut address, mut title, mut end) = (found.address, found.title, found.end);
        let bare = trim(address);
        if bare.starts_with('<') {
            // A bracket behind a backslash closes nothing.
            let inner = bare.strip_suffix('>')?;
            let slashes = inner.bytes().rev().take_while(|b| *b == b'\\').count();
            if slashes % 2 == 1 {
                return None;
            }
        } else {
            match address::closing_bracket(address) {
                Closing::Missing => return None,
                Closing::Fine => {}
                Closing::At(at) => {
                    address = &address[..at];
                    title = None;
                    // Counted as if no spaces stood before the address.
                    end = text.floor_char_boundary(start + words + 2 + at + 1);
                    end = trim(&text[..end]).len();
                }
            }
        }
        let address = trim(address);
        let address = match address.strip_prefix('<') {
            Some(rest) => &rest[..rest.len().saturating_sub(1)],
            None => address,
        };
        let title = title.map(|title| unescaped(&title[1..title.len() - 1]));
        let own = &text[start..start + words];
        Some((self.linked(image, own, unescaped(address), title), end))
    }

    /// `reflink` and `nolink`: `[text][name]` and `[name]`, for a name some block defines.
    fn named_link(&mut self, text: &str) -> Option<(Span, usize)> {
        let found = reference(text, true).or_else(|| reference(text, false))?;
        let Some((href, title)) = self.links.get(&label(found.name)) else {
            let text = text[..1].into();
            return Some((Span::Text { text, raw: false }, 1));
        };
        let image = text.starts_with('!');
        let (href, title) = (href.clone(), title.clone());
        Some((self.linked(image, found.text, href, title), found.length))
    }

    /// `emStrong`
    fn emphasis(&mut self, line: &mut Line, before: Before) -> Option<(Span, usize)> {
        let text = line.left;
        let mark = text.chars().next()?;
        let opens = run(text.as_bytes(), 0, |b| b == mark as u8);
        let next = text[opens..].chars().next().filter(|c| !is_space(*c))?;
        let next_is_mark = is_mark(next) && next != '~';
        // No underscore opens anything within a word.
        if mark == '_' && !next_is_mark && before == Before::Word
            || next_is_mark && !before.lets_marks_open()
        {
            return None;
        }
        let (mut open, mut passed) = (opens as isize, 0);
        let masked = line.covered(opens, self.links);
        for found in Delimiters::new(masked, mark) {
            let count = found.count as isize;
            if found.role == Role::Opens {
                open += count;
                continue;
            }
            if found.role == Role::Either && opens % 3 != 0 && (opens + found.count) % 3 == 0 {
                passed += count;
                continue;
            }
            open -= count;
            if open > 0 {
                continue;
            }
            let closes = count.min(count + open + passed).max(0) as usize;
            let raw = &text[..opens + found.end - found.count + closes];
            let single = opens.min(closes) % 2 == 1;
            let cut = if single { 1 } else { 2 };
            let within = raw.get(cut..raw.len().saturating_sub(cut));
            let spans = self.spans(within.unwrap_or_default());
            let span = match single {
                true => Span::Emphasis(spans),
                false => Span::Strong(spans),
            };
            return Some((span, raw.len()));
        }
        None
    }

    /// `del`
    fn deleted(&mut self, line: &mut Line, before: Before) -> Option<(Span, usize)> {
        let text = line.left;
        let opens = run(text.as_bytes(), 0, |b| b == b'~');
        let next = text[opens..].chars().next().filter(|c| !is_space(*c))?;
        if opens > 2 || (is_mark(next) && !before.lets_marks_open()) {
            return None;
        }
        let mut open = 1;
        let masked = line.covered(opens, self.links);
        for found in Delimiters::new(masked, '~').filter(|found| found.count == opens) {
            if found.role == Role::Opens {
                open += 1;
                continue;
            }
            open -= 1;
            if open == 0 {
                let end = opens + found.end;
                let spans = self.spans(&text[opens..end - opens]);
                return Some((Span::Deleted(spans), end));
            }
        }
        None
    }
}

/// Code within a line without the space at each end, when it has one at both and more between.
fn without_ends(code: String) -> String {
    let inner = code
        .strip_prefix(' ')
        .and_then(|code| code.strip_suffix(' '));
    match inner {
        Some(inner) if code.bytes().any(|b| b != b' ') => inner.to_owned(),
        _ => code,
    }
}

/// `br`: `^( *|\\)\n(?!\s*$)`
fn line_break(text: &str) -> Option<(Span, usize)> {
    let rest = match text.strip_prefix('\\') {
        Some(rest) => rest,
        None => text.trim_start_matches(' '),
    };
    let rest = rest.strip_prefix('\n')?;
    (!trim(rest).is_empty()).then(|| (Span::Break, text.len() - rest.len()))
}

/// How long the text at the start is, up to where something else may begin.
fn text_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut at = match run(bytes, 0, |b| b == b'`' || b == b'~') {
        0 => text.chars().next().map_or(0, char::len_utf8),
        marks => marks,
    };
    let mail = |at: usize| {
        let end = run(bytes, at, is_mail);
        end > at && bytes.get(end) == Some(&b'@')
    };
    if mail(at) {
        return at;
    }
    // Whether a mail address could go on from the character before.
    let mut mails = true;
    while let Some(b) = bytes.get(at) {
        let stops = match b {
            b'\\' | b'<' | b'!' | b'[' | b'`' | b'*' | b'~' | b'_' | b'\n' => true,
            b' ' => bytes.get(run(bytes, at, |b| b == b' ')) == Some(&b'\n'),
            b'h' | b'H' | b'f' | b'F' => address::protocol(&bytes[at..]).is_some(),
            b'w' => bytes[at..].starts_with(b"www."),
            _ => false,
        };
        if stops || (!mails && mail(at)) {
            return at;
        }
        mails = is_mail(*b);
        at = text.ceil_char_boundary(at + 1);
    }
    at
}

/// Code within a line at the start of `text`: its run of backticks, and where it ends. `alone` code
/// has no backtick in it, as emphasis looks for it.
pub fn code_run(text: &str, alone: bool) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let count = run(bytes, 0, |b| b == b'`');
    let mut at = count;
    loop {
        let close = run(bytes, at, |b| b != b'`');
        let end = run(bytes, close, |b| b == b'`');
        if end - close == count {
            return Some((count, end));
        }
        if end == close || alone {
            return None;
        }
        at = end;
    }
}

/// A link that names a definition.
pub struct Reference<'a> {
    pub text: &'a str,
    pub name: &'a str,
    pub length: usize,
}

/// `[text][name]` at the start of `text`, or `[name]` where it need not be `whole`.
pub fn reference(text: &str, whole: bool) -> Option<Reference<'_>> {
    let start = 1 + usize::from(text.starts_with('!'));
    let rest = text[start - 1..].strip_prefix('[')?;
    if !whole {
        let name = &rest[..rules::label(rest)?];
        let end = start + name.len() + 1;
        let empty = if text[end..].starts_with("[]") { 2 } else { 0 };
        return Some(Reference {
            text: name,
            name,
            length: end + empty,
        });
    }
    let own = &rest[..address::label_length(rest)?];
    let after = rest[own.len() + 1..].strip_prefix('[')?;
    let name = &after[..rules::label(after)?];
    Some(Reference {
        text: own,
        name,
        length: start + own.len() + 2 + name.len() + 1,
    })
}
