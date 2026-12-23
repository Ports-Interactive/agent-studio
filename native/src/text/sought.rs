//! Words looked for in a text as a browser's find looks for them (Chromium's text_searcher_icu.cc and
//! find_buffer.cc): whatever their case, their accents and the kind of their quotes.
use icu_normalizer::{
    DecomposingNormalizerBorrowed, properties::CanonicalCombiningClassMapBorrowed,
};
use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
use std::{borrow::Cow, ops::Range};

/// Some words, ready to be looked for in any text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Sought(String);

impl Sought {
    /// `words` to look for, or none where they come to nothing.
    pub fn new(words: &str) -> Option<Self> {
        let folded = Folded::new(words).text.into_owned();
        (!folded.is_empty()).then_some(Self(folded))
    }

    /// Where the words stand in `text`, by its bytes, from the first on.
    pub fn within(&self, text: &str) -> Vec<Range<usize>> {
        // What is folded to plain letters is all the text could hold.
        if text.is_ascii() && !self.0.is_ascii() {
            return Vec::new();
        }
        let folded = Folded::new(text);
        let found = folded.text.match_indices(&self.0);
        found
            .filter_map(|(at, own)| Some(folded.place(at)?..folded.place(at + own.len())?))
            .collect()
    }
}

/// A character that became something of another length: what became of it, and where it ends in the
/// text.
struct Turn {
    folded: Range<usize>,
    ends: usize,
}

/// A text as it is looked through.
struct Folded<'a> {
    text: Cow<'a, str>,
    turns: Vec<Turn>,
}

impl<'a> Folded<'a> {
    fn new(text: &'a str) -> Self {
        if text.is_ascii() {
            let is_folded = !text.bytes().any(|byte| byte.is_ascii_uppercase());
            return Self {
                text: match is_folded {
                    true => Cow::Borrowed(text),
                    false => Cow::Owned(text.to_ascii_lowercase()),
                },
                turns: Vec::new(),
            };
        }
        let mut folded = String::with_capacity(text.len());
        let mut turns = Vec::new();
        for (at, c) in text.char_indices() {
            let from = folded.len();
            fold(c, &mut folded);
            if folded.len() - from != c.len_utf8() {
                turns.push(Turn {
                    folded: from..folded.len(),
                    ends: at + c.len_utf8(),
                });
            }
        }
        Self {
            text: Cow::Owned(folded),
            turns,
        }
    }

    /// Where the text goes on that `at` lies before once it is folded, past what was left out there,
    /// or none where that is within a character.
    fn place(&self, at: usize) -> Option<usize> {
        let next = self.turns.partition_point(|turn| turn.folded.end <= at);
        if self
            .turns
            .get(next)
            .is_some_and(|turn| turn.folded.start < at)
        {
            return None;
        }
        let before = next.checked_sub(1).map(|before| &self.turns[before]);
        Some(before.map_or(at, |turn| turn.ends + at - turn.folded.end))
    }
}

/// Adds what `c` is looked for as: nothing for what only changes the letter before it or shows nothing.
fn fold(c: char, folded: &mut String) {
    match c {
        c if c.is_ascii() => return folded.push(c.to_ascii_lowercase()),
        '\u{2018}' | '\u{2019}' | '\u{5f3}' => return folded.push('\''),
        '\u{201c}' | '\u{201d}' | '\u{5f4}' => return folded.push('"'),
        _ => {}
    }
    let classes = CanonicalCombiningClassMapBorrowed::new();
    let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    for part in DecomposingNormalizerBorrowed::new_nfkd().normalize_iter(std::iter::once(c)) {
        if ignorable.contains(part) || is_accent(classes.get_u8(part)) {
            continue;
        }
        for small in part.to_lowercase() {
            match small {
                // Letters that are others with a stroke through them, or two in one.
                'ß' => folded.push_str("ss"),
                'æ' => folded.push_str("ae"),
                'œ' => folded.push_str("oe"),
                'ø' => folded.push('o'),
                'đ' => folded.push('d'),
                'ħ' => folded.push('h'),
                'ł' => folded.push('l'),
                'ŧ' => folded.push('t'),
                'ς' => folded.push('σ'),
                // A Japanese syllable is the same in either of its scripts.
                'ァ'..='ヶ' => folded.extend(char::from_u32(small as u32 - 0x60)),
                small => folded.push(small),
            }
        }
    }
}

/// Whether a sign that stands on the letter before it, of this combining class, is an accent of that:
/// others write a sound of their own, as the vowels of Thai do.
fn is_accent(class: u8) -> bool {
    !matches!(class, 0 | 8 | 9 | 84 | 91 | 103 | 118 | 129 | 130 | 132)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(words: &str, text: &'static str) -> Vec<&'static str> {
        let sought = Sought::new(words).unwrap();
        let places = sought.within(text);
        places.into_iter().map(|place| &text[place]).collect()
    }

    #[test]
    fn words_are_found_whatever_their_case_and_accents() {
        assert_eq!(
            found("plan", "Plan the plane, PLAN."),
            ["Plan", "plan", "PLAN"]
        );
        // Either way round, as in a browser.
        let text = "A ação, a ACAO e a Ac\u{327}a\u{303}o.";
        assert_eq!(found("acao", text), ["ação", "ACAO", "Ac\u{327}a\u{303}o"]);
        assert_eq!(found("AÇÃO", text), ["ação", "ACAO", "Ac\u{327}a\u{303}o"]);
        assert_eq!(found("über", "Uber ÜBER"), ["Uber", "ÜBER"]);
        assert_eq!(found("İstanbul", "istanbul"), ["istanbul"]);
        assert_eq!(found("strasse", "Die Straße"), ["Straße"]);
        assert_eq!(found("office", "The oﬃce"), ["oﬃce"]);
        assert_eq!(found("ΟΔΟΣ", "οδος, ὁδός"), ["οδος", "ὁδός"]);
        assert_eq!(found("か", "かカが"), ["か", "カ"]);
        assert!(found("é", "a plan").is_empty() && found("é", "plain e").len() == 1);
    }

    #[test]
    fn quotes_and_spaces_are_one_kind_each() {
        assert_eq!(found("don't \"stop\"", "Don’t “stop”"), ["Don’t “stop”"]);
        assert_eq!(found("5 MB", "5\u{a0}MB"), ["5\u{a0}MB"]);
        // A place where a word may break is nothing of the word.
        assert_eq!(
            found("syllable", "a syl\u{ad}la\u{200b}ble"),
            ["syl\u{ad}la\u{200b}ble"]
        );
        assert!(Sought::new("").is_none() && Sought::new("\u{200b}").is_none());
    }

    #[test]
    fn a_place_is_never_within_a_character() {
        // ½ is a 1, a stroke and a 2, and ﬁ an f and an i.
        assert!(found("1", "½").is_empty());
        assert!(found("i", "oﬁ").is_empty());
        assert!(found("하", "한").is_empty());
        assert_eq!(found("한", "한국"), ["한"]);
        assert_eq!(found("aa", "aaaaa"), ["aa", "aa"]);
        // An accent that follows goes with its letter, and one before does not.
        assert_eq!(found("e", "e\u{301}e"), ["e\u{301}", "e"]);
        assert_eq!(found("b", "a\u{301}b"), ["b"]);
    }
}
