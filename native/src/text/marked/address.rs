//! Links within a line, as marked finds them: addresses that stand by themselves, those in angle
//! brackets, and the brackets of `[text](address "title")`.
use super::{
    Span,
    classes::{is_mail, is_space, run},
    rules,
};

/// A link to `href` whose text is the address itself.
fn plain(text: &str, href: String) -> Span {
    Span::Link {
        href,
        title: None,
        spans: vec![Span::Text {
            text: text.into(),
            raw: false,
        }],
    }
}

/// `url`: an address or a mail address that stands by itself, and how much it takes.
pub fn standing(text: &str) -> Option<(Span, usize)> {
    if let Some(length) = address_length(text) {
        let own = &text[..length];
        let href = match own.starts_with("www.") {
            true => format!("http://{own}"),
            false => own.to_owned(),
        };
        return Some((plain(own, href), length));
    }
    let length = mail_length(text)?;
    let own = &text[..length];
    Some((plain(own, format!("mailto:{own}")), length))
}

/// `https?://` or `ftp://` in any case, as how long it is.
pub fn protocol(bytes: &[u8]) -> Option<usize> {
    let protocols = ["https://", "http://", "ftp://"];
    protocols.into_iter().find_map(|name| {
        let own = bytes.get(..name.len())?;
        own.eq_ignore_ascii_case(name.as_bytes())
            .then_some(name.len())
    })
}

/// An address that stands by itself, without the punctuation after it.
fn address_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let begin = match protocol(bytes) {
        Some(length) => length,
        None => bytes.starts_with(b"www.").then_some(4)?,
    };
    let host = |b: &u8| b.is_ascii_alphanumeric() || *b == b'-';
    if !bytes.get(begin).is_some_and(host) {
        return None;
    }
    let end = text.find(|c: char| is_space(c) || c == '<');
    let mut end = end.unwrap_or(text.len());
    loop {
        let next = without_tail(&text[..end]);
        if next == end {
            return Some(end);
        }
        end = next;
    }
}

/// `_backpedal`: how much of an address is one, once. It stops at a bracket nothing closes, and
/// leaves the punctuation or the entity at its end.
fn without_tail(text: &str) -> usize {
    let bytes = text.as_bytes();
    let tail = |b: u8| b"?!.,:;*_'\"~)".contains(&b);
    let mut at = 0;
    loop {
        let own = run(bytes, at, |b| !tail(b) && b != b'(' && b != b'&');
        let next = match bytes.get(own) {
            Some(b'(') => {
                let close = run(bytes, own, |b| b != b')');
                (close < bytes.len()).then_some(close + 1)
            }
            Some(b'&') => {
                let name = run(bytes, own + 1, |b| b.is_ascii_alphanumeric());
                let entity = name > own + 1 && &bytes[name..] == b";";
                (!entity).then_some(own + 1)
            }
            Some(b) if tail(*b) => {
                let end = run(bytes, own, tail);
                // All but the last where the text ends with them.
                let end = if end == bytes.len() { end - 1 } else { end };
                (end > own).then_some(end)
            }
            _ => None,
        };
        match next {
            Some(next) => at = next,
            None => return own,
        }
    }
}

/// `[A-Za-z0-9._+-]+@[a-zA-Z0-9-_]+(?:\.[a-zA-Z0-9-_]*[a-zA-Z0-9])+(?![-_])`
fn mail_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let name = run(bytes, 0, |b| {
        b.is_ascii_alphanumeric() || b"._+-".contains(&b)
    });
    if name == 0 || bytes.get(name) != Some(&b'@') {
        return None;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let mut at = run(bytes, name + 1, word);
    if at == name + 1 {
        return None;
    }
    // Where it can end within each part: after its last letter that no dash or underscore follows.
    let mut end = None;
    while bytes.get(at) == Some(&b'.') {
        let stop = run(bytes, at + 1, word);
        let part = &bytes[at + 1..stop];
        let Some(last) = part.iter().rposition(u8::is_ascii_alphanumeric) else {
            break;
        };
        let last = at + 1 + last + 1;
        let ends = |end: &usize| {
            bytes[end - 1].is_ascii_alphanumeric() && !matches!(bytes.get(*end), Some(b'-' | b'_'))
        };
        end = (at + 2..=last).rev().find(ends).or(end);
        // Only a part that ends with a letter goes on into another.
        if last < stop {
            break;
        }
        at = stop;
    }
    end
}

/// `autolink`: an address in angle brackets, and how much it takes.
pub fn bracketed(text: &str) -> Option<(Span, usize)> {
    let end = text.find('>')?;
    let own = &text[1..end];
    let bytes = own.as_bytes();
    let scheme = run(bytes, 0, |b| {
        b.is_ascii_alphanumeric() || b"+.-".contains(&b)
    });
    let is_address = own.starts_with(|c: char| c.is_ascii_alphabetic())
        && (2..=32).contains(&scheme)
        && bytes.get(scheme) == Some(&b':')
        && !own.contains(|c: char| is_space(c) || c < ' ' || c == '<');
    if is_address {
        return Some((plain(own, own.into()), end + 1));
    }
    let (name, host) = own.split_once('@')?;
    let label = |label: &str| {
        let ends = |b: Option<&u8>| b.is_some_and(u8::is_ascii_alphanumeric);
        label.len() <= 63
            && ends(label.as_bytes().first())
            && ends(label.as_bytes().last())
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let is_mail = !name.is_empty()
        && name.bytes().all(|b| is_mail(b) || b == b'^')
        && host.contains('.')
        && host.split('.').all(label);
    is_mail.then(|| (plain(own, format!("mailto:{own}")), end + 1))
}

/// The length of a link's text, up to the bracket that closes it (`_inlineLabel`).
pub fn label_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let escaped = |at: usize| Some(at + 1 + text[at + 1..].chars().next()?.len_utf8());
    let mut at = 0;
    loop {
        match bytes.get(at)? {
            b']' => return Some(at),
            b'\\' => at = escaped(at)?,
            b'[' => {
                // One pair of brackets within.
                at += 1;
                loop {
                    match bytes.get(at)? {
                        b'[' => return None,
                        b']' => break,
                        b'\\' => at = escaped(at)?,
                        _ => at += 1,
                    }
                }
                at += 1;
            }
            b'`' => {
                let open = run(bytes, at, |b| b == b'`');
                let close = run(bytes, open, |b| b != b'`');
                let end = run(bytes, close, |b| b == b'`');
                if end > close {
                    at = end;
                } else if open - at > 1 && bytes.get(open) == Some(&b']') {
                    at = open;
                } else {
                    return None;
                }
            }
            _ => at += 1,
        }
    }
}

/// What stands in the round brackets of a link: its address as written, its title with its quotes,
/// and where the link ends.
pub struct Target<'a> {
    pub address: &'a str,
    pub title: Option<&'a str>,
    pub end: usize,
}

/// The target that begins at `from`, past the bracket and its spaces.
pub fn target(text: &str, from: usize) -> Option<Target<'_>> {
    let bytes = text.as_bytes();
    let whole = |to: usize| {
        let (title, end) = title_and_end(text, to)?;
        let address = &text[from..to];
        Some(Target {
            address,
            title,
            end,
        })
    };
    if bytes.get(from) == Some(&b'<') {
        let mut at = from + 1;
        while let Some(b) = bytes.get(at).filter(|b| !b"\n<>".contains(b)) {
            at += 1;
            if *b == b'\\' {
                at += match text[at..].chars().next() {
                    Some(c) if c != '\n' => c.len_utf8(),
                    _ => break,
                };
            }
        }
        if bytes.get(at) == Some(&b'>')
            && at > from + 1
            && let Some(target) = whole(at + 1)
        {
            return Some(target);
        }
    }
    let end = run(bytes, from, |b| b > b' ');
    whole(end).or_else(|| {
        // The last bracket before the address ends closes the link.
        let close = from + text[from..end].rfind(')')?;
        Some(Target {
            address: &text[from..close],
            title: None,
            end: close + 1,
        })
    })
}

/// The title that may stand at `at`, after an address, and where the bracket after both ends.
fn title_and_end(text: &str, at: usize) -> Option<(Option<&str>, usize)> {
    let bytes = text.as_bytes();
    let closes = |at: usize| {
        let rest = text[at..].trim_start_matches(is_space);
        rest.starts_with(')').then(|| text.len() - rest.len() + 1)
    };
    let blank = |b: u8| b == b' ' || b == b'\t';
    let mut title = run(bytes, at, blank);
    if bytes.get(title) == Some(&b'\n') {
        title = run(bytes, title + 1, blank);
    }
    let ends = match bytes.get(title) {
        Some(quote @ (b'"' | b'\'')) if title > at => rules::quoted(&text[title..], *quote, *quote),
        Some(b'(') if title > at => rules::quoted(&text[title..], b'(', b')'),
        _ => Vec::new(),
    };
    let titled = ends.into_iter().find_map(|length| {
        let to = title + length;
        Some((Some(&text[title..to]), closes(to)?))
    });
    titled.or_else(|| Some((None, closes(at)?)))
}

pub enum Closing {
    /// It has more brackets that open than close.
    Missing,
    /// All its brackets are its own.
    Fine,
    /// This one closes the link.
    At(usize),
}

/// `findClosingBracket`
pub fn closing_bracket(address: &str) -> Closing {
    if !address.contains(')') {
        return Closing::Fine;
    }
    let mut open = 0;
    let mut bytes = address.bytes().enumerate();
    while let Some((at, b)) = bytes.next() {
        match b {
            b'\\' => {
                bytes.next();
            }
            b'(' => open += 1,
            b')' if open == 0 => return Closing::At(at),
            b')' => open -= 1,
            _ => {}
        }
    }
    if open > 0 {
        Closing::Missing
    } else {
        Closing::Fine
    }
}
