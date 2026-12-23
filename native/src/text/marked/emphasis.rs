//! Where emphasis ends: marked's delimiters for `*`, `_` and `~`, found in a copy of the text whose
//! links, code and tags are covered, so that nothing in them counts as one.
use super::{
    block::Links,
    classes::{is_mark, is_space, run},
    inline::{code_run, reference},
};

/// `text` with what emphasis skips over covered, each byte where it was.
pub fn covered(text: &str, links: &Links) -> String {
    let mut out = text.to_owned();
    if !links.is_empty() {
        cover_named_links(&mut out, links);
    }
    let mut at = 0;
    while let Some(next) = out[at..].find('\\') {
        let slash = at + next;
        at = slash + 1;
        if let Some(mark) = out[at..].chars().next().filter(|c| is_mark(*c)) {
            let end = at + mark.len_utf8();
            out.replace_range(slash..end, &"+".repeat(end - slash));
            at = end;
        }
    }
    let mut at = 0;
    while let Some(next) = out[at..].find(['[', '`', '<']) {
        let from = at + next;
        let rest = &out[from..];
        let first = rest.as_bytes()[0];
        let length = match first {
            b'[' => whole_link(rest),
            b'`' => code_run(rest, true).map(|(_, end)| end),
            _ => whole_tag(rest),
        };
        at = match length {
            Some(length) => {
                cover(&mut out, from, from + length);
                from + length
            }
            // No code begins within a run of backticks.
            None if first == b'`' => run(out.as_bytes(), from, |b| b == b'`'),
            None => from + 1,
        };
    }
    out
}

fn cover(out: &mut String, at: usize, end: usize) {
    let cover = format!("[{}]", "a".repeat(end - at - 2));
    out.replace_range(at..end, &cover);
}

/// Covers the links that name a definition as it is written, in small letters.
fn cover_named_links(out: &mut String, links: &Links) {
    let mut at = 0;
    while let Some(next) = out[at..].find('[') {
        let open = at + next;
        let from = open - usize::from(open > at && out.as_bytes()[open - 1] == b'!');
        let found = named_link(&out[from..]).map(|(end, name)| (end, links.contains_key(name)));
        at = match found {
            Some((length, known)) => {
                if known {
                    cover(out, from, from + length);
                }
                from + length
            }
            None => open + 1,
        };
    }
}

/// `[…][name]` or `[name]` at the start of `text`, as how long it is and what stands last in it.
fn named_link(text: &str) -> Option<(usize, &str)> {
    let whole = reference(text, true).map(|found| found.length);
    let length = whole.or_else(|| {
        let length = reference(text, false)?.length;
        (!text[length..].starts_with('(')).then_some(length)
    })?;
    let own = &text[..length];
    Some((length, &own[own.rfind('[')? + 1..own.len() - 1]))
}

/// `[…](…)` at the start of `text`, with code and one pair of brackets within.
fn whole_link(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut at = 1;
    loop {
        match bytes.get(at)? {
            b'[' => return None,
            b']' => break,
            b'`' => at += code_run(&text[at..], true)?.1,
            _ => at += 1,
        }
    }
    if bytes.get(at + 1) != Some(&b'(') {
        return None;
    }
    at += 2;
    let mut open = false;
    loop {
        match (bytes.get(at)?, open) {
            (b'\\', _) => at += 1,
            (b'(', false) => open = true,
            (b')', true) => open = false,
            (b')', false) => return Some(at + 1),
            (b'(', true) => return None,
            _ => {}
        }
        at += 1;
    }
}

/// `<(?! )[^<>]*?>`
fn whole_tag(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let end = run(bytes, 1, |b| b != b'<' && b != b'>');
    (bytes.get(end) == Some(&b'>') && bytes[1] != b' ').then_some(end + 1)
}

/// What stands on a side of a delimiter.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    /// A space, or the end.
    Space,
    Mark,
    Word,
}

fn side(c: Option<char>, tilde_is_word: bool) -> Side {
    match c {
        None => Side::Space,
        Some(c) if is_space(c) => Side::Space,
        Some('~') if tilde_is_word => Side::Word,
        Some(c) if is_mark(c) => Side::Mark,
        Some(_) => Side::Word,
    }
}

/// What a run of marks can be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Closes,
    Opens,
    Either,
}

pub struct Delimiter {
    pub role: Role,
    pub count: usize,
    /// Where it ends.
    pub end: usize,
}

/// The runs of `mark` in `text`, which begins right after the one that opened.
pub struct Delimiters<'a> {
    text: &'a str,
    mark: char,
    at: usize,
}

impl<'a> Delimiters<'a> {
    pub fn new(text: &'a str, mark: char) -> Self {
        // A mark that stands alone within strong text of the other kind is passed over with it.
        let at = match mark {
            '*' => orphan(text, "__", '*'),
            '_' => orphan(text, "**", '_'),
            _ => None,
        };
        Self {
            text,
            mark,
            at: at.unwrap_or(0),
        }
    }
}

/// `^[^_*]*?__[^_*]*?\*[^_*]*?(?=__)`, or the same with the marks changed over.
fn orphan(text: &str, strong: &str, mark: char) -> Option<usize> {
    let marks = ['*', '_'];
    let after = text[text.find(marks)?..].strip_prefix(strong)?;
    let rest = after[after.find(marks)?..].strip_prefix(mark)?;
    let close = rest.find(marks)?;
    rest[close..]
        .starts_with(strong)
        .then(|| text.len() - rest.len() + close)
}

impl Iterator for Delimiters<'_> {
    type Item = Delimiter;

    fn next(&mut self) -> Option<Delimiter> {
        let star = self.mark == '*';
        loop {
            let from = self.at + self.text[self.at..].find(self.mark)?;
            let end = run(self.text.as_bytes(), from, |b| b == self.mark as u8);
            let before = self.text[self.at..from].chars().next_back();
            self.at = end;
            let count = end - from;
            if before.is_none() || (self.mark == '~' && count > 2) {
                continue;
            }
            let after = self.text[end..].chars().next();
            let role = match (side(before, star), side(after, star)) {
                (Side::Mark | Side::Word, Side::Space) | (Side::Word, Side::Mark) => Role::Closes,
                (Side::Mark | Side::Space, Side::Word) | (Side::Space, Side::Mark) => Role::Opens,
                (Side::Mark, Side::Mark) => Role::Either,
                // No underscore within a word is one.
                (Side::Word, Side::Word) if self.mark != '_' => Role::Either,
                _ => continue,
            };
            return Some(Delimiter { role, count, end });
        }
    }
}
