//! Where a line of text may break, as Chromium has it: a table of its own for two characters of ASCII,
//! read from Edge pair by pair, and Unicode's rules for the others.
use icu_segmenter::{LineSegmenter, LineSegmenterBorrowed};
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;

static UNICODE: LazyLock<LineSegmenterBorrowed<'static>> =
    LazyLock::new(|| LineSegmenter::new_for_non_complex_scripts(Default::default()));

/// The places of a text, by the byte a character begins at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places(Vec<u64>);

impl Places {
    fn of(text: &str) -> Self {
        Self(vec![0; text.len() / 64 + 1])
    }

    fn insert(&mut self, at: usize) {
        self.0[at / 64] |= 1 << (at % 64);
    }

    pub fn contains(&self, at: usize) -> bool {
        self.0
            .get(at / 64)
            .is_some_and(|word| word >> (at % 64) & 1 == 1)
    }
}

/// Whether a line may break between two characters of ASCII, neither a space, after `first`.
fn between(before: Option<u8>, first: u8, second: u8) -> bool {
    match first {
        // A dash before a digit may be a minus, unless a word or a number stands before it.
        b'-' if second.is_ascii_digit() => before.is_some_and(|b| b.is_ascii_alphanumeric()),
        b'-' => !b"!$),./:;?]}\x7f".contains(&second),
        b'?' => !b"!\"'),./:;?]}\x7f".contains(&second),
        // Before what opens something, after most other marks.
        b'!' | b'"' | b'#' | b'%' | b'&' | b')' | b'*' | b'+' | b',' | b'.' | b':' | b';'
        | b'=' | b'>' | b'\\' | b']' | b'|' | b'}' | b'~' => b"(<[{".contains(&second),
        _ => false,
    }
}

/// Where the lines of `text` may break: before the characters at these places.
pub fn places(text: &str) -> Places {
    let mut places = Places::of(text);
    let bytes = text.as_bytes();
    // Unicode's own rules take a while, and most text is ASCII.
    let mut unicode = None;
    let mut before: Option<char> = None;
    for (at, c) in text.char_indices() {
        if let Some(last) = before
            && !is_space(c)
        {
            let breaks = if is_space(last) {
                true
            } else if last.is_ascii() && c.is_ascii() {
                let earlier = at.checked_sub(2).map(|at| bytes[at]);
                between(earlier, last as u8, c as u8)
            } else if [last, c].iter().any(|c| !c.is_ascii() && *c != '\u{a0}') {
                unicode
                    .get_or_insert_with(|| {
                        let mut places = Places::of(text);
                        let found = UNICODE.segment_str(text);
                        found.for_each(|at| places.insert(at));
                        places
                    })
                    .contains(at)
            } else {
                false
            };
            if breaks {
                places.insert(at);
            }
        }
        before = Some(c);
    }
    places
}

/// The bytes of `text` a new line may begin with, and its end.
pub fn line_breaks(text: &str) -> Vec<usize> {
    let places = places(text);
    let ends = (1..text.len()).filter(|at| places.contains(*at));
    ends.chain((!text.is_empty()).then_some(text.len()))
        .collect()
}

/// Where each character of `text` begins as a reader counts them, for a word longer than its line.
pub fn characters(text: &str) -> Places {
    let mut places = Places::of(text);
    for (at, _) in text.grapheme_indices(true) {
        places.insert(at);
    }
    places
}

/// A space a line may end with, or a line's end.
pub fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<&str> {
        let mut cuts = vec![0];
        cuts.extend(line_breaks(text));
        cuts.windows(2).map(|cut| &text[cut[0]..cut[1]]).collect()
    }

    #[test]
    fn lines_break_where_a_browsers_do() {
        for (text, parts) in [
            ("one two  three", vec!["one ", "two  ", "three"]),
            // Addresses and paths stay whole, but for dashes and question marks.
            ("src/lib/a.ts", vec!["src/lib/a.ts"]),
            (
                "a-b --flag x-1 -1",
                vec!["a-", "b ", "-", "-", "flag ", "x-", "1 ", "-1"],
            ),
            ("/x?a=1&b=2", vec!["/x?", "a=1&b=2"]),
            ("f(x)[0] a.(b)", vec!["f(x)", "[0] ", "a.", "(b)"]),
            ("don't \"stop\"!", vec!["don't ", "\"stop\"!"]),
            // Chinese breaks between characters, never before what closes something.
            ("中文，好。a", vec!["中", "文，", "好。", "a"]),
            ("a\u{a0}b c", vec!["a\u{a0}b ", "c"]),
            ("a—b…c", vec!["a", "—", "b…", "c"]),
            ("see \u{fffc}link", vec!["see ", "\u{fffc}", "link"]),
        ] {
            assert_eq!(cut(text), parts, "{text}");
        }
    }

    #[test]
    fn a_character_of_several_parts_stays_whole() {
        let text = "e\u{301}👩‍👩‍👧x";
        let places = characters(text);
        let begins: Vec<_> = (0..text.len()).filter(|at| places.contains(*at)).collect();
        assert_eq!(begins, [0, 3, text.len() - 1]);
    }
}
