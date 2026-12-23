//! The entities of HTML, as a browser reads them in the text marked leaves them in.
use super::html::entity;
use html5ever::data::{C1_REPLACEMENTS, NAMED_ENTITIES};

/// `text` with its entities read. An `&` marked would escape stays what it is.
pub fn read(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let taken = entity(rest).and_then(|name| match name.strip_prefix('#') {
            Some(number) => Some((numbered(number)?, name.len() + 2)),
            None => named(&rest[1..name.len() + 2]).map(|(text, length)| (text, length + 1)),
        });
        match taken {
            Some((text, length)) => {
                out.push_str(&text);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The character of `&#…;`, where some numbers mean another than their own.
fn numbered(number: &str) -> Option<String> {
    let code = match number.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    let code = code.ok()?;
    let windows = |code: u32| *C1_REPLACEMENTS.get(code.checked_sub(0x80)? as usize)?;
    let c = windows(code).or_else(|| char::from_u32(code).filter(|c| *c != '\0'));
    Some(c.unwrap_or('\u{fffd}').to_string())
}

/// What the longest name at the start of `text` stands for, and how long it is: some need no
/// semicolon.
fn named(text: &str) -> Option<(String, usize)> {
    let ends = (1..=text.len()).rev();
    ends.filter(|end| text.is_char_boundary(*end))
        .find_map(|end| {
            let (first, second) = *NAMED_ENTITIES.get(&text[..end])?;
            let first = char::from_u32(first).filter(|c| *c != '\0')?;
            let second = char::from_u32(second).filter(|c| *c != '\0');
            Some(([Some(first), second].into_iter().flatten().collect(), end))
        })
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn entities_read_as_in_a_browser() {
        for (text, reads) in [
            ("AT&T &amp; a &lt; b", "AT&T & a < b"),
            ("&nbsp;&copy;&hellip;&NotEqualTilde;", "\u{a0}©…≂̸"),
            ("&#35;&#x41;&#X1F600;", "#A😀"),
            // Numbers no character has, and those Windows once gave another meaning.
            ("&#0;&#xD800;&#x110000;&#150;", "\u{fffd}\u{fffd}\u{fffd}–"),
            // Names that need no semicolon count within others.
            ("&notit; &ampx;", "¬it; &x;"),
            ("&copy &nothing; &; &#; &#x;", "&copy ¬hing; &; &#; &#x;"),
            ("a & b && c", "a & b && c"),
        ] {
            assert_eq!(read(text), reads, "{text}");
        }
    }
}
