//! marked's rules for HTML: the blocks that tags make, and the tags that stand within a line.
use super::{
    classes::{is_space, run},
    rules::{blank_lines, is_blank, past_indent},
};

const BLOCK_TAGS: &str = "address article aside base basefont blockquote body caption center col colgroup dd details \
    dialog dir div dl dt fieldset figcaption figure footer form frame frameset h1 h2 h3 h4 h5 \
    h6 head header hr html iframe legend li link main menu menuitem meta nav noframes ol \
    optgroup option p param search section summary table tbody td tfoot th thead title tr \
    track ul";
const RAW_TAGS: [&str; 4] = ["script", "pre", "style", "textarea"];

/// Whether a block's tag begins here, its name in any case or in small letters alone, followed by
/// what may follow a name: `</?(?:tag)(?: +|\n|/?>)`.
fn block_tag(text: &str, any_case: bool) -> bool {
    let Some(rest) = text.strip_prefix('<') else {
        return false;
    };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let name = &rest[..run(rest.as_bytes(), 0, |b| b.is_ascii_alphanumeric())];
    let is_one = BLOCK_TAGS.split(' ').any(|tag| match any_case {
        true => tag.eq_ignore_ascii_case(name),
        false => tag == name,
    });
    is_one && after_name(&rest[name.len()..])
}

fn after_name(rest: &str) -> bool {
    rest.starts_with([' ', '\n', '>']) || rest.starts_with("/>")
}

/// `text` past `prefix`, in any case.
fn past<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.as_bytes().get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix.as_bytes())
        .then(|| &text[prefix.len()..])
}

/// Where a blank line ends that comes at or after `from`, `(?:\n[ \t]*)+\n`, or the text.
fn past_blank_line(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut at = from;
    loop {
        let stop = run(bytes, at, |b| b != b'\n');
        if stop == bytes.len() {
            return stop;
        }
        let blank = blank_lines(&text[stop + 1..]);
        // Blank lines end with a line's end: what the text ends with is none.
        let blank = match text[stop + 1..stop + 1 + blank].rfind('\n') {
            Some(last) => last + 1,
            None => 0,
        };
        if blank > 0 {
            return stop + 1 + blank;
        }
        at = stop + 1;
    }
}

/// An attribute with the spaces before it, as `html` has it: ` +name(?: *= *value)?`.
fn attribute(bytes: &[u8], at: usize) -> Option<usize> {
    let from = run(bytes, at, |b| b == b' ');
    let first = *bytes.get(from)?;
    if from == at || !(first.is_ascii_alphabetic() || first == b':' || first == b'_') {
        return None;
    }
    let name = run(bytes, from + 1, |b| {
        b.is_ascii_alphanumeric() || b"_.:-".contains(&b)
    });
    let sign = run(bytes, name, |b| b == b' ');
    if bytes.get(sign) != Some(&b'=') {
        return Some(name);
    }
    let value = run(bytes, sign + 1, |b| b == b' ');
    let end = match bytes.get(value) {
        Some(quote @ (b'"' | b'\'')) => {
            let end = run(bytes, value + 1, |b| b != *quote && b != b'\n');
            (bytes.get(end) == Some(quote)).then_some(end + 1)
        }
        _ => {
            let end = run(bytes, value, |b| {
                !b.is_ascii_whitespace() && b != b'\x0b' && !b"\"'=<>`".contains(&b)
            });
            (end > value).then_some(end)
        }
    };
    Some(end.unwrap_or(name))
}

/// Any other tag alone on its line, with everything to the next blank line.
fn lone_tag(text: &str, line: &str) -> Option<usize> {
    let offset = text.len() - line.len();
    let bytes = line.as_bytes();
    let closing = line.starts_with("</");
    let name = if closing { 2 } else { 1 };
    let rest = &line[name..];
    if RAW_TAGS.iter().any(|tag| past(rest, tag).is_some())
        || !rest.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        return None;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut at = run(bytes, name, word);
    if closing {
        let spaces = line[at..].chars().take_while(|c| is_space(*c));
        at += spaces.map(char::len_utf8).sum::<usize>();
    } else {
        while let Some(next) = attribute(bytes, at) {
            at = next;
        }
        at = run(bytes, at, |b| b == b' ');
        at += usize::from(bytes.get(at) == Some(&b'/'));
    }
    if bytes.get(at) != Some(&b'>') {
        return None;
    }
    let after = run(bytes, at + 1, is_blank);
    matches!(bytes.get(after), None | Some(b'\n')).then(|| offset + past_blank_line(line, at + 1))
}

/// `html`
pub fn html(text: &str) -> Option<usize> {
    let line = past_indent(text, 3)?;
    if !line.starts_with('<') {
        return None;
    }
    let offset = text.len() - line.len();
    let bytes = line.as_bytes();
    let newlines = |at: usize| run(bytes, at, |b| b == b'\n');
    // Through the first `end` from `from` on and the lines' ends after it, or all there is.
    let through = |from: usize, end: &str| match line[from..].find(end) {
        Some(at) => offset + newlines(from + at + end.len()),
        None => text.len(),
    };
    let raw = RAW_TAGS.iter().find_map(|tag| {
        let next = past(&line[1..], tag)?.chars().next()?;
        (is_space(next) || next == '>').then_some((*tag, 1 + tag.len() + next.len_utf8()))
    });
    if let Some((tag, from)) = raw {
        let mut at = from;
        // Its closing tag counts where its line ends.
        while let Some(next) = line[at..].find("</") {
            at += next + 2;
            if let Some(rest) = past(&line[at..], tag)
                && rest.starts_with('>')
            {
                let end = run(bytes, at + tag.len(), |b| b != b'\n');
                if end < bytes.len() {
                    return Some(offset + newlines(end));
                }
            }
        }
        return Some(text.len());
    }
    if let Some(rest) = line.strip_prefix("<!--") {
        let end = if rest.starts_with('>') {
            5
        } else if rest.starts_with("->") {
            6
        } else {
            rest.find("-->").map_or(line.len(), |at| 4 + at + 3)
        };
        return Some(offset + newlines(run(bytes, end, |b| b != b'\n')));
    }
    if line.starts_with("<?") {
        return Some(through(2, "?>"));
    }
    if line.starts_with("<!") && bytes.get(2).is_some_and(u8::is_ascii_alphabetic) {
        return Some(through(3, ">"));
    }
    if past(line, "<![CDATA[").is_some() {
        return Some(through(9, "]]>"));
    }
    if block_tag(line, true) {
        let name = run(bytes, 2, |b| b.is_ascii_alphanumeric());
        // A line's end right after the name is not yet a blank line's.
        let from = name + usize::from(bytes.get(name) == Some(&b'\n'));
        return Some(offset + past_blank_line(line, from));
    }
    lone_tag(text, line)
}

/// `</?(?:tag)(?: +|\n|/?>)|<(?:script|pre|style|textarea|!--)`
pub fn starts_html(line: &str) -> bool {
    let raw =
        |rest: &str| RAW_TAGS.iter().any(|tag| rest.starts_with(tag)) || rest.starts_with("!--");
    block_tag(line, false) || line.strip_prefix('<').is_some_and(raw)
}

/// How long the tag, comment, instruction or declaration at the start of `text` is.
pub fn tag_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let through = |from: usize, end: &str| Some(from + text[from..].find(end)? + end.len());
    let spaces = |at: usize| text.len() - text[at..].trim_start_matches(is_space).len();
    if let Some(rest) = text.strip_prefix("<!--") {
        return match rest {
            _ if rest.starts_with('>') => Some(5),
            _ if rest.starts_with("->") => Some(6),
            _ => through(4, "-->"),
        };
    }
    if text.starts_with("<?") {
        return through(2, "?>");
    }
    if text.starts_with("<![CDATA[") {
        return through(9, "]]>");
    }
    if text.starts_with("<!") {
        let name = run(bytes, 2, |b| b.is_ascii_alphabetic());
        let from = spaces(name);
        return (name > 2 && from > name).then(|| through(from, ">"))?;
    }
    let closing = text.starts_with("</");
    let from = 1 + usize::from(closing);
    if !bytes.get(from)?.is_ascii_alphabetic() {
        return None;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let mut at = run(bytes, from, |b| word(b) || (closing && b == b':'));
    if closing {
        let end = spaces(at);
        return (bytes.get(end) == Some(&b'>')).then_some(end + 1);
    }
    loop {
        let next = spaces(at);
        match bytes.get(next)? {
            b'>' => return Some(next + 1),
            b'/' => return (bytes.get(next + 1) == Some(&b'>')).then_some(next + 2),
            b if next > at && (b.is_ascii_alphabetic() || *b == b':' || *b == b'_') => {}
            _ => return None,
        }
        at = run(bytes, next + 1, |b| word(b) || b == b'.' || b == b':');
        let sign = spaces(at);
        if bytes.get(sign) != Some(&b'=') {
            continue;
        }
        let value = spaces(sign + 1);
        at = match bytes.get(value)? {
            quote @ (b'"' | b'\'') => {
                let end = run(bytes, value + 1, |b| b != *quote);
                (end < bytes.len()).then_some(end + 1)?
            }
            _ => {
                let end = text[value..].find(|c: char| is_space(c) || "\"'=<>`".contains(c))?;
                (end > 0).then_some(value + end)?
            }
        };
    }
}
