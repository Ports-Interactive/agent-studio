//! marked's block lexer: a text's paragraphs, headings, lists, quotes, tables and code, in order.
//! What stands within a line is read once all of it is known, since a link's address may come last.
use super::{
    Align, Cell, DEEPEST, Item, Kind, List, Table, Token, Words,
    classes::{first_line, is_space, label, run, trim, trim_end, unescaped},
    rules, tags,
};
use std::collections::HashMap;

/// Where the links a text defines go, by their names.
pub type Links = HashMap<String, (String, Option<String>)>;

pub struct Blocks<'a> {
    pub links: &'a mut Links,
    /// Whether text here makes paragraphs. In a list's item it makes lines, up to a list within it:
    /// what comes after that one makes paragraphs again.
    pub top: bool,
    /// How many quotes and lists hold the text read now.
    pub depth: usize,
}

/// How many UTF-16 units `text` has, which marked counts by.
fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Where the first `count` UTF-16 units of `text` end.
fn units_in(text: &str, count: usize) -> usize {
    let mut left = count;
    for (at, c) in text.char_indices() {
        if left == 0 {
            return at;
        }
        left = left.saturating_sub(c.len_utf16());
    }
    text.len()
}

/// How much of `text` a token takes whose own `raw` may be pieced together.
fn taken(text: &str, raw: &str) -> usize {
    if text.starts_with(raw) {
        return raw.len();
    }
    units_in(text, units(raw))
}

/// The end of `whole`, as long as `part` is, replaced by `with`.
fn ending(whole: &str, part: &str, with: &str) -> String {
    let kept = units_in(whole, units(whole).saturating_sub(units(part)));
    format!("{}{with}", &whole[..kept])
}

fn past_units(text: &str, count: usize) -> &str {
    &text[units_in(text, count)..]
}

fn is_blank(line: &str) -> bool {
    trim(line).is_empty()
}

/// Where the first character stands that is no space.
fn indent_of(line: &str) -> Option<usize> {
    let indent = run(line.as_bytes(), 0, |b| b == b' ');
    (indent < line.len()).then_some(indent)
}

/// `line` with spaces in place of its tabs, each to the next column of four from `column` on.
fn tabs_expanded(line: &str, mut column: usize) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        let wide = if c == '\t' { 4 - column % 4 } else { 1 };
        if c == '\t' {
            out.extend(std::iter::repeat_n(' ', wide));
        } else {
            out.push(c);
        }
        column += wide;
    }
    out
}

/// A task's box at the start of an item, `\[[ xX]\] +`, as how long it is and whether it is checked.
/// `with_text` wants something after it.
fn task(text: &str, with_text: bool) -> Option<(usize, bool)> {
    let rest = text.strip_prefix('[')?;
    let mark = rest.chars().next().filter(|c| " xX".contains(*c))?;
    let after = rest[1..].strip_prefix("] ")?;
    let spaces = run(after.as_bytes(), 0, |b| b == b' ');
    let goes_on = after[spaces..].chars().next().is_some_and(|c| !is_space(c));
    (goes_on || !with_text).then_some((4 + spaces, mark != ' '))
}

impl Blocks<'_> {
    /// Adds the tokens of `text` to `tokens`, the last of which its first paragraph goes on with
    /// where it `goes_on`.
    pub fn lex(&mut self, mut text: &str, tokens: &mut Vec<Token>, mut goes_on: bool) {
        if self.depth == DEEPEST {
            tokens.push(Token::new(text, Kind::Paragraph(Words::new(text))));
            self.top = true;
            return;
        }
        self.depth += 1;
        while !text.is_empty() {
            let blank = rules::blank_lines(text);
            if blank > 0 {
                match tokens.last_mut() {
                    Some(last) if blank == 1 => last.raw.push('\n'),
                    _ => tokens.push(Token::new(&text[..blank], Kind::Space)),
                }
                text = &text[blank..];
                continue;
            }
            if let Some(length) = rules::indented_code(text) {
                self.indented(&text[..length], tokens);
                text = &text[length..];
                continue;
            }
            if let Some(token) = self.block(text) {
                text = &text[taken(text, &token.raw)..];
                tokens.push(token);
                continue;
            }
            if let Some(found) = rules::definition(text) {
                self.define(&found, &text[..found.length], tokens);
                text = &text[found.length..];
                continue;
            }
            if let Some((token, length)) = table(text) {
                tokens.push(token);
                text = &text[length..];
                continue;
            }
            if let Some((depth, title, length)) = rules::underlined_heading(text) {
                let words = Words::new(trim(title));
                tokens.push(Token::new(&text[..length], Kind::Heading { depth, words }));
                text = &text[length..];
                continue;
            }
            let top = self.top;
            let length = if top {
                rules::paragraph(text, true)
            } else {
                first_line(text).len()
            };
            let (own, rest) = text.split_at(length);
            text = rest;
            match tokens.last_mut() {
                Some(Token {
                    raw,
                    kind: Kind::Paragraph(words),
                }) if top && goes_on => add_line(raw, &mut words.text, own, own),
                Some(Token {
                    raw,
                    kind: Kind::Text(words),
                }) if !top => add_line(raw, &mut words.text, own, own),
                _ if top => tokens.push(Token::new(own, Kind::Paragraph(Words::new(own)))),
                _ => tokens.push(Token::new(own, Kind::Text(Words::new(own)))),
            }
            goes_on = goes_on && !top;
        }
        self.depth -= 1;
        self.top = true;
    }

    /// The blocks nothing before them changes.
    fn block(&mut self, text: &str) -> Option<Token> {
        if let Some(fence) = rules::fence(text) {
            return Some(fenced(&text[..fence.length], &fence));
        }
        if let Some((depth, title, length)) = rules::heading(text) {
            let words = Words::new(heading_text(trim(title)));
            return Some(Token::new(&text[..length], Kind::Heading { depth, words }));
        }
        if let Some(length) = rules::rule(text) {
            let raw = text[..length].trim_end_matches('\n');
            return Some(Token::new(raw, Kind::Rule));
        }
        if let Some(length) = rules::quote(text) {
            return Some(self.quote(&text[..length]));
        }
        if let Some(list) = self.list(text) {
            return Some(list);
        }
        tags::html(text).map(|length| {
            let own = &text[..length];
            Token::new(own, Kind::Html(own.into()))
        })
    }

    /// Indented code, which goes on with a paragraph right before it.
    fn indented(&mut self, raw: &str, tokens: &mut Vec<Token>) {
        let mut code = String::with_capacity(raw.len());
        for line in raw.split_inclusive('\n') {
            let spaces = run(line.as_bytes(), 0, |b| b == b' ').min(4);
            let tab = usize::from(spaces == 0 && line.starts_with('\t'));
            code.push_str(&line[spaces + tab..]);
        }
        let code = code.trim_end_matches('\n');
        if let Some(Token {
            raw: last,
            kind: Kind::Paragraph(words) | Kind::Text(words),
        }) = tokens.last_mut()
        {
            return add_line(last, &mut words.text, raw, code);
        }
        let kind = Kind::Code {
            info: None,
            text: code.into(),
            closed: true,
        };
        tokens.push(Token::new(raw, kind));
    }

    fn define(&mut self, found: &rules::Definition, raw: &str, tokens: &mut Vec<Token>) {
        if let Some(Token {
            raw: last,
            kind: Kind::Paragraph(words) | Kind::Text(words),
        }) = tokens.last_mut()
        {
            return add_line(last, &mut words.text, raw, raw);
        }
        let name = label(found.label);
        if self.links.contains_key(&name) {
            return;
        }
        let address = found.address;
        let bare = address
            .strip_prefix('<')
            .and_then(|address| address.strip_suffix('>'));
        let title = found
            .title
            .map(|title| unescaped(&title[1..title.len() - 1]));
        self.links
            .insert(name, (unescaped(bare.unwrap_or(address)), title));
        tokens.push(Token::new(raw, Kind::Definition));
    }

    /// A quote, whose text is read as one of its own. A paragraph, a quote or a list at its end goes
    /// on through the lines after it that have no mark.
    fn quote(&mut self, whole: &str) -> Token {
        let whole = whole.trim_end_matches('\n');
        let split = |text: &str| text.split('\n').map(str::to_owned).collect::<Vec<_>>();
        let mut lines = split(whole);
        let mut raw = String::new();
        let mut tokens: Vec<Token> = Vec::new();
        while !lines.is_empty() {
            let marked = lines.iter().position(|line| rules::starts_quote(line));
            let count = match marked {
                Some(first) => {
                    let quoted = lines[first..].iter();
                    first + quoted.take_while(|line| rules::starts_quote(line)).count()
                }
                None => lines.len(),
            };
            let own = lines[..count].join("\n");
            if !raw.is_empty() {
                raw.push('\n');
            }
            raw.push_str(&own);
            let top = std::mem::replace(&mut self.top, true);
            self.lex(&unquoted(&own), &mut tokens, true);
            self.top = top;
            lines.drain(..count);
            if lines.is_empty() {
                break;
            }
            let rest = lines.join("\n");
            let Some(last) = tokens.last_mut() else {
                continue;
            };
            match last.kind {
                Kind::Code { .. } => break,
                Kind::Quote(_) => {
                    let text = format!("{}\n{rest}", last.raw);
                    let length = rules::quote(&text).unwrap_or(text.len());
                    let next = self.quote(&text[..length]);
                    raw = ending(&raw, &last.raw, &next.raw);
                    *last = next;
                    break;
                }
                Kind::List(_) => {
                    let text = format!("{}\n{rest}", last.raw);
                    let Some(next) = self.list(&text) else { break };
                    raw = ending(&raw, &last.raw, &next.raw);
                    let left = taken(&text, &next.raw);
                    *last = next;
                    lines = split(&text[left..]);
                }
                _ => {}
            }
        }
        Token {
            raw,
            kind: Kind::Quote(tokens),
        }
    }

    fn list(&mut self, text: &str) -> Option<Token> {
        let first = rules::list_start(text)?;
        let same = |bullet: &rules::Bullet| {
            bullet.mark == first.mark && bullet.number.is_some() == first.number.is_some()
        };
        let mut src = text;
        let mut list = List {
            ordered: first.number.is_some(),
            start: first
                .number
                .and_then(|number| number.parse().ok())
                .unwrap_or(1),
            loose: false,
            items: Vec::new(),
        };
        let mut raws: Vec<String> = Vec::new();
        let mut texts: Vec<String> = Vec::new();
        let mut ended_blank = false;
        while !src.is_empty() {
            let Some(bullet) = rules::bullet(src, 3).filter(same) else {
                break;
            };
            let Some(after) = rules::item_text(&src[bullet.length..]) else {
                break;
            };
            if rules::rule(src).is_some() {
                break;
            }
            let (raw, own, rest) = item(src, bullet.length, after);
            src = rest;
            if !list.loose {
                if ended_blank {
                    list.loose = true;
                } else if ends_blank(&raw) {
                    ended_blank = true;
                }
            }
            raws.push(raw);
            texts.push(own);
        }
        let last = raws.last_mut()?;
        last.truncate(trim_end(last).len());
        let raw = trim_end(&raws.concat()).to_owned();
        let last = texts.last_mut()?;
        last.truncate(trim_end(last).len());
        for (raw, text) in raws.iter().zip(&texts) {
            let item = self.item(raw, text, list.loose);
            if !list.loose {
                // Blank lines between its blocks make a list's items stand apart.
                list.loose = item.tokens.iter().any(|token| {
                    matches!(token.kind, Kind::Space) && token.raw.matches('\n').count() > 1
                });
            }
            list.items.push(item);
        }
        if list.loose {
            for token in list.items.iter_mut().flat_map(|item| &mut item.tokens) {
                if let Kind::Text(words) = &mut token.kind {
                    token.kind = Kind::Paragraph(std::mem::take(words));
                }
            }
        }
        Some(Token {
            raw,
            kind: Kind::List(list),
        })
    }

    /// The blocks of a list's item, with a task's box before them.
    fn item(&mut self, raw: &str, text: &str, loose: bool) -> Item {
        let mut tokens = Vec::new();
        self.top = false;
        self.lex(text, &mut tokens, false);
        if task(text, true).is_none() {
            return Item { tokens };
        }
        if let Some(Token {
            kind: Kind::Text(words) | Kind::Paragraph(words),
            ..
        }) = tokens.first_mut()
            && let Some((length, _)) = task(&words.text, false)
        {
            words.text.drain(..length);
        }
        // `/\[[ xX]\]/`, the first of the item as it is written.
        let boxed =
            raw.match_indices('[')
                .find_map(|(at, _)| match raw.as_bytes().get(at + 1..at + 3) {
                    Some([mark @ (b' ' | b'x' | b'X'), b']']) => Some(*mark != b' '),
                    _ => None,
                });
        let Some(checked) = boxed else {
            return Item { tokens };
        };
        match tokens.first_mut().map(|token| &mut token.kind) {
            Some(Kind::Text(words) | Kind::Paragraph(words)) if loose => {
                words.checkbox = Some(checked);
            }
            _ if loose => {
                let words = Words {
                    checkbox: Some(checked),
                    ..Words::default()
                };
                tokens.insert(0, Token::new("", Kind::Paragraph(words)));
            }
            _ => tokens.insert(0, Token::new("", Kind::Checkbox(checked))),
        }
        Item { tokens }
    }
}

/// Another line of a paragraph or a text, as it is written and as it reads.
fn add_line(raw: &mut String, text: &mut String, line: &str, reads: &str) {
    if !raw.ends_with('\n') {
        raw.push('\n');
    }
    raw.push_str(line);
    text.push('\n');
    text.push_str(reads);
}

/// `\n[ \t]*\n[ \t]*$`
fn ends_blank(raw: &str) -> bool {
    let trimmed = raw.trim_end_matches([' ', '\t']);
    trimmed
        .strip_suffix('\n')
        .is_some_and(|rest| rest.trim_end_matches([' ', '\t']).ends_with('\n'))
}

/// A quote's lines without their marks. An underline after a paragraph is none in a quote.
fn unquoted(own: &str) -> String {
    let mut out = String::with_capacity(own.len());
    for (at, line) in own.split('\n').enumerate() {
        if at > 0 {
            out.push('\n');
        }
        let bare = line.trim_start_matches(' ');
        let marks = bare.trim_end_matches(' ');
        let underline = at > 0
            && line.len() - bare.len() <= 3
            && !marks.is_empty()
            && (marks.bytes().all(|b| b == b'=') || marks.bytes().all(|b| b == b'-'));
        if underline {
            out.push_str("    ");
            out.push_str(bare);
            continue;
        }
        let marked = rules::past_indent(line, 3).and_then(|line| line.strip_prefix('>'));
        out.push_str(match marked {
            Some(rest) => rest.strip_prefix([' ', '\t']).unwrap_or(rest),
            None => line,
        });
    }
    out
}

/// A heading's text without the marks that close it.
fn heading_text(text: &str) -> &str {
    if !text.ends_with('#') {
        return text;
    }
    let bare = text.trim_end_matches('#');
    if bare.is_empty() || bare.ends_with(' ') {
        return trim(bare);
    }
    text
}

fn fenced(raw: &str, fence: &rules::Fence) -> Token {
    let info = (!fence.info.is_empty()).then(|| unescaped(trim(fence.info)));
    // A fence that stands further in takes its code along (`indentCodeCompensation`).
    let begins = raw.trim_start_matches(is_space);
    let indent = raw.len() - begins.len();
    let text = if indent > 0 && begins.starts_with("```") {
        let line = |line: &str| {
            let own = line.len() - line.trim_start_matches(is_space).len();
            let past = if own >= indent { indent } else { 0 };
            past_units(line, past).to_owned()
        };
        fence
            .code
            .split('\n')
            .map(line)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        fence.code.to_owned()
    };
    let kind = Kind::Code {
        info,
        text,
        closed: is_closed(raw),
    };
    Token::new(raw, kind)
}

/// Whether a fenced block has its closing fence (`fenceClosed` in code-blocks.ts).
pub fn is_closed(raw: &str) -> bool {
    let Some(line) = rules::past_indent(raw, 3) else {
        return true;
    };
    let mark = line.bytes().next().filter(|b| *b == b'`' || *b == b'~');
    let opens = |line: &str, mark: u8| run(line.as_bytes(), 0, |b| b == mark);
    let Some((mark, count)) = mark
        .map(|mark| (mark, opens(line, mark)))
        .filter(|(_, count)| *count >= 3)
    else {
        // Indented code has no fence to close.
        return true;
    };
    let Some((_, last)) = trim_end(raw).rsplit_once('\n') else {
        return false;
    };
    rules::past_indent(last, 3).is_some_and(|last| {
        let own = opens(last, mark);
        own >= count && own == last.len()
    })
}

/// One item of a list as it is written, its text, and what comes after it. `after` is what follows
/// its bullet on its line.
fn item<'a>(src: &'a str, bullet: usize, after: &str) -> (String, String, &'a str) {
    let mut raw = src[..bullet + after.len()].to_owned();
    let mut src = &src[raw.len()..];
    let mut line = tabs_expanded(first_line(after), bullet);
    let mut blank = is_blank(&line);
    let (mut text, indent) = match indent_of(&line) {
        _ if blank => (String::new(), bullet + 1),
        // Code that stands further in belongs to the item's text.
        Some(own) if own > 4 => (line[1..].to_owned(), bullet + 1),
        own => {
            let own = own.unwrap_or_default();
            (line[own..].to_owned(), bullet + own)
        }
    };
    let next = first_line(src);
    if blank && next.bytes().all(|b| b == b' ' || b == b'\t') {
        // An item begins with one blank line at most.
        raw.push_str(next);
        raw.push('\n');
        return (raw, text, &src[(next.len() + 1).min(src.len())..]);
    }
    let most = (indent - 1).min(3);
    let begins = |line: &str, with: &[&str]| {
        rules::past_indent(line, most)
            .is_some_and(|line| with.iter().any(|mark| line.starts_with(mark)))
    };
    let tag = |line: &str| {
        rules::past_indent(line, most).is_some_and(|line| {
            line.starts_with("<!--")
                || line.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic)
                    && line.starts_with('<')
                    && line[2..].contains('>')
        })
    };
    while !src.is_empty() {
        let own = first_line(src);
        let bare = own.replace('\t', "    ");
        let another = rules::bullet(own, most)
            .is_some_and(|bullet| rules::item_text(&own[bullet.length..]).is_some());
        if begins(own, &["```", "~~~", "#"])
            || tag(own)
            || begins(own, &[">"])
            || another
            || rules::rule_in_item(own, most)
        {
            break;
        }
        if indent_of(&bare).is_some_and(|own| own >= indent) || is_blank(own) {
            text.push('\n');
            text.push_str(past_units(&bare, indent));
        } else {
            let code = indent_of(&line.replace('\t', "    ")).is_some_and(|own| own >= 4);
            if blank
                || code
                || begins(&line, &["```", "~~~", "#"])
                || rules::rule_in_item(&line, most)
            {
                break;
            }
            text.push('\n');
            text.push_str(own);
        }
        blank = is_blank(own);
        raw.push_str(own);
        raw.push('\n');
        src = &src[(own.len() + 1).min(src.len())..];
        line = past_units(&bare, indent).to_owned();
    }
    (raw, text, src)
}

/// A row's cells (`splitCells`): cut at the bars without a backslash.
fn cells(row: &str, count: Option<usize>) -> Vec<String> {
    let mut cells = vec![String::new()];
    let mut escaped = false;
    for c in row.chars() {
        let cuts = c == '|' && !escaped;
        escaped = c == '\\' && !escaped;
        match cells.last_mut() {
            Some(cell) if !cuts => cell.push(c),
            _ => cells.push(String::new()),
        }
    }
    if is_blank(&cells[0]) {
        cells.remove(0);
    }
    if cells.last().is_some_and(|cell| is_blank(cell)) {
        cells.pop();
    }
    if let Some(count) = count {
        cells.resize(count, String::new());
    }
    let bare = |cell: String| trim(&cell).replace("\\|", "|");
    cells.into_iter().map(bare).collect()
}

/// How a column's cells are aligned, by the row under its head.
fn aligned(column: &str) -> Align {
    let column = column.trim_matches(' ');
    match (column.starts_with(':'), column.ends_with(':')) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        _ => Align::None,
    }
}

/// A table, and how much of `text` it takes.
fn table(text: &str) -> Option<(Token, usize)> {
    let found = rules::table(text)?;
    if !found.align.contains([':', '|']) {
        return None;
    }
    let head = cells(found.head, None);
    let align = found.align.strip_prefix('|').unwrap_or(found.align);
    let align = align.trim_end_matches(' ');
    let align = align.strip_suffix('|').unwrap_or(align);
    let align: Vec<Align> = align.split('|').map(aligned).collect();
    if align.len() != head.len() {
        return None;
    }
    let rows = found.rows.trim_end_matches([' ', '\t']);
    let rows = rows.strip_suffix('\n').unwrap_or(found.rows);
    let rows = match is_blank(found.rows) {
        true => Vec::new(),
        false => rows.split('\n').collect(),
    };
    let table = Table {
        align,
        head: head.iter().map(|cell| Cell::new(cell)).collect(),
        rows: rows
            .into_iter()
            .map(|row| {
                let cells = cells(row, Some(head.len()));
                cells.iter().map(|cell| Cell::new(cell)).collect()
            })
            .collect(),
    };
    let token = Token::new(&text[..found.length], Kind::Table(table));
    Some((token, found.length))
}
