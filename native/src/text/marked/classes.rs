//! The classes of characters marked's rules go by, as JavaScript has them.
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, GeneralCategoryGroup},
};

fn in_group(c: char, group: GeneralCategoryGroup) -> bool {
    group.contains(CodePointMapData::<GeneralCategory>::new().get(c))
}

/// `\s`, which `trim` goes by too.
pub fn is_space(c: char) -> bool {
    match c {
        '\t'..='\r' | ' ' => true,
        c if c.is_ascii() => false,
        '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' => true,
        '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}' => true,
        _ => false,
    }
}

/// `[\p{P}\p{S}]`
pub fn is_mark(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation();
    }
    in_group(
        c,
        GeneralCategoryGroup::Punctuation.union(GeneralCategoryGroup::Symbol),
    )
}

/// `[\p{L}\p{N}]`
pub fn is_letter_or_digit(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    in_group(
        c,
        GeneralCategoryGroup::Letter.union(GeneralCategoryGroup::Number),
    )
}

/// What an address before its `@` is made of, as marked's text stops at one.
pub fn is_mail(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b".!#$%&'*+/=?_`{|}~-".contains(&b)
}

pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

pub fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// The end of the run of bytes from `from` on that `within` takes.
pub fn run(bytes: &[u8], from: usize, within: impl Fn(u8) -> bool) -> usize {
    let rest = bytes.get(from..).unwrap_or_default();
    from + rest.iter().take_while(|byte| within(**byte)).count()
}

/// The first line of `text`, without its end.
pub fn first_line(text: &str) -> &str {
    &text[..text.find('\n').unwrap_or(text.len())]
}

/// `text` without the backslashes before punctuation, `\\(punct)` with `$1` for it.
pub fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        match rest.clone().next() {
            Some(next) if c == '\\' && is_mark(next) => {
                out.push(next);
                rest.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// `text` with each run of spaces as one, which names a link's definition with it in lower case.
pub fn label(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut spaced = false;
    for c in text.chars() {
        if !is_space(c) {
            out.push(c);
        } else if !spaced {
            out.push(' ');
        }
        spaced = is_space(c);
    }
    out.to_lowercase()
}
