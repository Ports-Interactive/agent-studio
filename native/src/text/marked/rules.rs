//! marked's block rules (its `rules.ts`), each answering how much of the text it takes.
use super::{
    classes::{first_line, is_space, run, trim},
    tags::starts_html,
};

/// `text` past its spaces, when there are no more than `most`.
pub fn past_indent(text: &str, most: usize) -> Option<&str> {
    let indent = run(text.as_bytes(), 0, |b| b == b' ');
    (indent <= most).then(|| &text[indent..])
}

pub fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// The end of a line at `at`: past its `\n`, or the end of the text. None where the line goes on.
fn line_end(bytes: &[u8], at: usize) -> Option<usize> {
    match bytes.get(at) {
        None => Some(at),
        Some(b'\n') => Some(at + 1),
        Some(_) => None,
    }
}

/// `newline`: the blank lines at the start.
pub fn blank_lines(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut end = 0;
    while end < bytes.len() {
        match line_end(bytes, run(bytes, end, is_blank)) {
            Some(next) => end = next,
            None => break,
        }
    }
    end
}

/// Whether a line begins as indented code does.
fn is_indented(bytes: &[u8]) -> Option<usize> {
    let spaces = run(bytes, 0, |b| b == b' ').min(4);
    match bytes.get(spaces) {
        _ if spaces == 4 => Some(4),
        Some(b'\t') => Some(spaces + 1),
        _ => None,
    }
}

/// `code`: lines of indented code, and the blank ones after them.
pub fn indented_code(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut end = 0;
    loop {
        let line = &bytes[end..];
        let Some(indent) =
            is_indented(line).filter(|at| line.get(*at).is_some_and(|b| *b != b'\n'))
        else {
            break;
        };
        let stop = run(line, indent, |b| b != b'\n');
        if stop == line.len() {
            end = bytes.len();
            break;
        }
        end += stop + 1;
        end += blank_lines(&text[end..]);
    }
    (end > 0).then_some(end)
}

/// The run of a fence at the start of a line, as its character and length.
fn fence_run(line: &str) -> Option<(u8, usize)> {
    let bytes = line.as_bytes();
    let mark = *bytes.first().filter(|b| **b == b'`' || **b == b'~')?;
    let length = run(bytes, 0, |b| b == mark);
    // Nothing after a fence of backticks has one, or it would be code within a line.
    let opens = length >= 3 && (mark == b'~' || !first_line(&line[length..]).contains('`'));
    opens.then_some((mark, length))
}

/// A fenced block: what stands after its opening run, its code, and how much it takes with its
/// closing run, if it has one.
pub struct Fence<'a> {
    pub info: &'a str,
    pub code: &'a str,
    pub length: usize,
}

/// `fences`
pub fn fence(text: &str) -> Option<Fence<'_>> {
    let bytes = text.as_bytes();
    let line = past_indent(text, 3)?;
    let (mark, count) = fence_run(line)?;
    let after = text.len() - line.len() + count;
    let info = first_line(&text[after..]);
    let begin = (after + info.len() + 1).min(bytes.len());
    // Where a line at `at` closes the block, or the text ends.
    let closes = |at: usize| -> Option<usize> {
        if at == bytes.len() {
            return Some(at);
        }
        let from = run(bytes, at, |b| b == b' ');
        let run_end = run(bytes, from, |b| b == mark);
        if from - at > 3 || run_end - from < count {
            return None;
        }
        let end = run(bytes, run_end, |b| b == b'`' || b == b'~');
        let end = run(bytes, end, |b| b == b' ');
        matches!(bytes.get(end), None | Some(b'\n')).then_some(end)
    };
    if let Some(length) = closes(begin) {
        let code = "";
        return Some(Fence { info, code, length });
    }
    let mut at = begin;
    loop {
        let stop = run(bytes, at, |b| b != b'\n');
        let end = if stop == bytes.len() {
            Some(stop)
        } else {
            closes(stop + 1)
        };
        if let Some(length) = end {
            let code = &text[begin..stop];
            return Some(Fence { info, code, length });
        }
        at = stop + 1;
    }
}

/// `heading`: its depth, its text and how much it takes.
pub fn heading(text: &str) -> Option<(u8, &str, usize)> {
    let line = past_indent(text, 3)?;
    let depth = run(line.as_bytes(), 0, |b| b == b'#');
    let rest = &line[depth..];
    if !(1..=6).contains(&depth) || !rest.chars().next().is_none_or(is_space) {
        return None;
    }
    let title = first_line(rest);
    if title.contains(['\u{2028}', '\u{2029}']) {
        return None;
    }
    let end = text.len() - rest.len() + title.len();
    Some((
        depth as u8,
        title,
        run(text.as_bytes(), end, |b| b == b'\n'),
    ))
}

/// `hr`: a rule of dashes, underscores or stars, between which `gap` may stand.
fn rule_with(text: &str, most_indent: usize, gap: fn(u8) -> bool) -> Option<usize> {
    let line = past_indent(text, most_indent)?;
    let bytes = line.as_bytes();
    let mark = *bytes.first().filter(|b| b"-_*".contains(b))?;
    let (mut at, mut marks) = (0, 0);
    while bytes.get(at) == Some(&mark) {
        marks += 1;
        at = run(bytes, at + 1, gap);
    }
    let ends = marks >= 3 && matches!(bytes.get(at), None | Some(b'\n'));
    ends.then(|| text.len() - line.len() + run(bytes, at, |b| b == b'\n'))
}

pub fn rule(text: &str) -> Option<usize> {
    rule_with(text, 3, is_blank)
}

/// A rule that ends the item of a list whose text begins `indent` in.
pub fn rule_in_item(line: &str, most_indent: usize) -> bool {
    rule_with(line, most_indent, |b| b == b' ').is_some()
}

/// A list's bullet: how much it takes with the spaces before it, its number, and its last character.
#[derive(Clone, Copy)]
pub struct Bullet<'a> {
    pub length: usize,
    pub number: Option<&'a str>,
    pub mark: u8,
}

pub fn bullet(text: &str, most_indent: usize) -> Option<Bullet<'_>> {
    let line = past_indent(text, most_indent)?;
    let bytes = line.as_bytes();
    let digits = run(bytes, 0, |b| b.is_ascii_digit());
    let mark = *bytes.get(digits)?;
    let is_one = match digits {
        0 => b"*+-".contains(&mark),
        1..=9 => mark == b'.' || mark == b')',
        _ => false,
    };
    is_one.then(|| Bullet {
        length: text.len() - line.len() + digits + 1,
        number: (digits > 0).then(|| &line[..digits]),
        mark,
    })
}

/// `list`: a bullet a list begins with.
pub fn list_start(text: &str) -> Option<Bullet<'_>> {
    let bullet = bullet(text, 3)?;
    let after = first_line(&text[bullet.length..]).as_bytes();
    (after.is_empty() || (after.len() > 1 && is_blank(after[0]))).then_some(bullet)
}

/// What follows a bullet on its line, with the line's end, if an item begins there.
pub fn item_text(after: &str) -> Option<&str> {
    let line = first_line(after);
    let is_item = line.is_empty() || is_blank(line.as_bytes()[0]);
    is_item.then(|| &after[..(line.len() + 1).min(after.len())])
}

/// `(?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?`, the row under a table's head.
fn align_row(bytes: &[u8]) -> Option<usize> {
    let spaces = |at: usize| run(bytes, at, |b| b == b' ');
    let is = |at: usize, b: u8| bytes.get(at) == Some(&b);
    let column = |at: usize| {
        let at = at + usize::from(is(at, b':'));
        let end = run(bytes, at, |b| b == b'-');
        (end > at).then(|| spaces(end + usize::from(is(end, b':'))))
    };
    let mut at = if is(0, b'|') { spaces(1) } else { 0 };
    at = column(at)?;
    while is(at, b'|') {
        let next = spaces(at + 1);
        match column(next) {
            Some(end) => at = end,
            None => return Some(next),
        }
    }
    Some(at)
}

/// A table's head, the row under it, its other rows, and how much it takes.
pub struct TableText<'a> {
    pub head: &'a str,
    pub align: &'a str,
    pub rows: &'a str,
    pub length: usize,
}

/// The head of a table with the row under it, which end where a line does.
fn table_start(text: &str) -> Option<(&str, &str, usize)> {
    let head = first_line(text);
    let begins = head.trim_start_matches(' ');
    if begins.is_empty() || head.contains(['\u{2028}', '\u{2029}']) || head.len() == text.len() {
        return None;
    }
    let row = past_indent(&text[head.len() + 1..], 3)?;
    let align = align_row(row.as_bytes())?;
    let end = text.len() - row.len() + align;
    matches!(text.as_bytes().get(end), None | Some(b'\n')).then(|| (begins, &row[..align], end))
}

/// `table`
pub fn table(text: &str) -> Option<TableText<'_>> {
    let bytes = text.as_bytes();
    let (head, align, end) = table_start(text)?;
    if end == bytes.len() {
        let rows = "";
        return Some(TableText {
            head,
            align,
            rows,
            length: end,
        });
    }
    let begin = end + 1;
    let mut at = begin;
    while at < bytes.len() {
        let line = &text[at..];
        let ends = first_line(line).trim_matches(' ').is_empty() && line.contains('\n')
            || rule(line).is_some()
            || starts_heading(line)
            || starts_quote(line)
            || is_indented(line.as_bytes())
                .is_some_and(|i| line.as_bytes().get(i).is_some_and(|b| *b != b'\n'))
            || starts_fence(line)
            || starts_list(line)
            || starts_html(line);
        if ends {
            break;
        }
        at = (run(bytes, at, |b| b != b'\n') + 1).min(bytes.len());
    }
    let rows = &text[begin..at];
    let length = run(bytes, at, |b| b == b'\n');
    Some(TableText {
        head,
        align,
        rows,
        length,
    })
}

/// ` {0,3}#{1,6}(?:\s|$)`
fn starts_heading(line: &str) -> bool {
    past_indent(line, 3).is_some_and(|line| {
        let depth = run(line.as_bytes(), 0, |b| b == b'#');
        (1..=6).contains(&depth) && line[depth..].chars().next().is_none_or(is_space)
    })
}

/// ` {0,3}>`
pub fn starts_quote(line: &str) -> bool {
    past_indent(line, 3).is_some_and(|line| line.starts_with('>'))
}

/// A fence whose line has ended: one still being written does not end a paragraph.
fn starts_fence(line: &str) -> bool {
    past_indent(line, 3).is_some_and(|line| fence_run(line).is_some() && line.contains('\n'))
}

/// ` {0,3}(?:[*+-]|1[.)])[ \t]`: only a list that starts from 1 ends a paragraph.
fn starts_list(line: &str) -> bool {
    bullet(line, 3).is_some_and(|bullet| {
        bullet.number.is_none_or(|number| number == "1")
            && line
                .as_bytes()
                .get(bullet.length)
                .copied()
                .is_some_and(is_blank)
    })
}

/// `paragraph`: lines up to one that begins something else. A table does so only where `tables`.
pub fn paragraph(text: &str, tables: bool) -> usize {
    let bytes = text.as_bytes();
    let mut end = run(bytes, 0, |b| b != b'\n');
    if end == 0 {
        return 0;
    }
    while end + 1 < bytes.len() {
        let line = &text[end + 1..];
        let stop = run(line.as_bytes(), 0, |b| b != b'\n');
        let blank = line[..stop].bytes().all(|b| b == b' ');
        if (blank && (stop == 0 || stop < line.len()))
            || rule(line).is_some()
            || starts_heading(line)
            || starts_quote(line)
            || starts_fence(line)
            || starts_list(line)
            || starts_html(line)
            || (tables && table_start(line).is_some())
        {
            break;
        }
        end += 1 + stop;
    }
    end
}

/// `blockquote`: quoted lines, each with the lines of its paragraph that go on without a mark.
pub fn quote(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut end = 0;
    while end < bytes.len() && starts_quote(&text[end..]) {
        let mark = run(bytes, end, |b| b == b' ') + 1;
        let from = mark + usize::from(bytes.get(mark) == Some(&b' '));
        let stop = from + paragraph(&text[from..], false);
        end = (stop + 1).min(bytes.len());
    }
    (end > 0).then_some(end)
}

/// Whether a line begins what no heading underlined later goes on through (`lheading`).
fn ends_underlined(line: &str) -> bool {
    let bytes = line.as_bytes();
    let begins = |line: &str| {
        let bytes = line.as_bytes();
        let fence = |mark: u8| run(bytes, 0, |b| b == mark) >= 3;
        let bullet = bullet(line, 0);
        let html = || {
            let end = run(bytes, 1, |b| b != b'\n' && b != b'>');
            bytes[0] == b'<' && end > 1 && line[end..].starts_with(">\n")
        };
        // `\|?(?:[:\- ]*\|)+[\:\- ]*\n`
        let columns = || {
            let end = run(bytes, 0, |b| b":- |".contains(&b));
            bytes.get(end) == Some(&b'\n') && line[..end].contains('|')
        };
        bullet.is_some_and(|bullet| bytes.get(bullet.length) == Some(&b' '))
            || fence(b'`')
            || fence(b'~')
            || matches!(bytes.first(), Some(b'>' | b'#'))
            || (!bytes.is_empty() && html())
            || columns()
    };
    is_indented(bytes).is_some() || past_indent(line, 3).is_some_and(begins)
}

/// `lheading`: a heading underlined with `=` or `-`, as its depth, text and how much it takes.
pub fn underlined_heading(text: &str) -> Option<(u8, &str, usize)> {
    if ends_underlined(text) || text.starts_with('\n') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut end = 0;
    loop {
        let line = first_line(&text[end..]);
        end += line.len();
        if end == bytes.len() || line.contains(['\u{2028}', '\u{2029}']) {
            return None;
        }
        let next = &text[end + 1..];
        let from = run(next.as_bytes(), 0, |b| b == b' ');
        if let Some(mark @ (b'=' | b'-')) = next.as_bytes().get(from).copied()
            && from <= 3
        {
            let stop = run(next.as_bytes(), from, |b| b == mark);
            let stop = run(next.as_bytes(), stop, |b| b == b' ');
            if matches!(next.as_bytes().get(stop), None | Some(b'\n')) {
                let depth = if mark == b'=' { 1 } else { 2 };
                let length = run(bytes, end + 1 + stop, |b| b == b'\n');
                return Some((depth, &text[..end], length));
            }
        }
        if trim(first_line(next)).is_empty() && next.contains('\n') || ends_underlined(next) {
            return None;
        }
        end += 1;
    }
}

/// A link's definition: its label, address and title as written, and how much it takes.
pub struct Definition<'a> {
    pub label: &'a str,
    pub address: &'a str,
    pub title: Option<&'a str>,
    pub length: usize,
}

/// `(?!\s*\])(?:\\[\s\S]|[^\[\]\\])+`, a label that names a definition, up to its bracket.
pub fn label(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(b) = bytes.get(at) {
        match b {
            b'[' => return None,
            b']' => break,
            b'\\' => at += 1 + text[at + 1..].chars().next()?.len_utf8(),
            _ => at += 1,
        }
    }
    (at < bytes.len() && !trim(&text[..at]).is_empty()).then_some(at)
}

/// Where a title in quotes that begins `text` may end, the one a rule tries first in front: past
/// its first quote without a backslash, else past one with it.
pub fn quoted(text: &str, quote: u8, close: u8) -> Vec<usize> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&quote) {
        return Vec::new();
    }
    let (mut at, mut ends) = (1, Vec::new());
    while let Some(b) = bytes.get(at) {
        if *b == close {
            ends.push(at + 1);
            break;
        }
        if *b == b'\\' && bytes.get(at + 1) == Some(&close) {
            at += 1;
            ends.push(at + 1);
        }
        at += 1;
    }
    ends.reverse();
    ends
}

/// The titles a definition's rest may begin with, each as where it ends.
fn definition_titles(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    match bytes.first() {
        Some(b'"') => quoted(text, b'"', b'"'),
        Some(b'(') => {
            let end = run(bytes, 1, |b| b != b'(' && b != b')');
            let closes = bytes.get(end) == Some(&b')');
            if closes { vec![end + 1] } else { Vec::new() }
        }
        Some(b'\'') => {
            let end = run(bytes, 1, |b| b != b'\'');
            // No blank line stands in it.
            let blank = text[1..end.max(1)].find("\n\n").is_some();
            let closes = bytes.get(end) == Some(&b'\'') && !blank;
            if closes { vec![end + 1] } else { Vec::new() }
        }
        _ => Vec::new(),
    }
}

/// `def`
pub fn definition(text: &str) -> Option<Definition<'_>> {
    let line = past_indent(text, 3)?;
    let offset = text.len() - line.len();
    let rest = line.strip_prefix('[')?;
    let end = label(rest)?;
    let named = &rest[..end];
    let after = rest[end + 1..].strip_prefix(':')?;
    let bytes = line.as_bytes();
    let mut at = line.len() - after.len();
    at = run(bytes, at, |b| b == b' ');
    if bytes.get(at) == Some(&b'\n') {
        at = run(bytes, at + 1, is_blank);
    }
    let ends = |at: usize| {
        let at = run(bytes, at, |b| b == b' ');
        matches!(bytes.get(at), None | Some(b'\n')).then(|| run(bytes, at, |b| b == b'\n'))
    };
    let with = |address: usize| -> Option<Definition<'_>> {
        let spaces = run(bytes, address, |b| b == b' ');
        let title = if bytes.get(spaces) == Some(&b'\n') {
            run(bytes, spaces + 1, is_blank)
        } else {
            spaces
        };
        let titles = match title > address {
            true => definition_titles(&line[title..]),
            false => Vec::new(),
        };
        let titled = titles
            .into_iter()
            .find_map(|length| Some((Some(&line[title..title + length]), ends(title + length)?)));
        let (title, length) = titled.or_else(|| Some((None, ends(address)?)))?;
        Some(Definition {
            label: named,
            address: &line[at..address],
            title,
            length: offset + length,
        })
    };
    let first = line[at..].chars().next()?;
    if first == '<' {
        let on_line = first_line(&line[at..]);
        return on_line
            .match_indices('>')
            .find_map(|(end, _)| with(at + end + 1));
    }
    if is_space(first) {
        return None;
    }
    let word = line[at..].find(is_space).map_or(line.len(), |end| at + end);
    with(word)
}
