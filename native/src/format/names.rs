//! Names in the order a browser has them in (`localeCompare`).
use icu_normalizer::DecomposingNormalizerBorrowed;
use std::cmp::Ordering;

/// The marks, in their order.
const MARKS: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// What a letter weighs among others: marks come before digits, and digits before letters.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    Mark(u32),
    Digit(char),
    /// How many digits it has past its zeros, and those.
    Number(usize, String),
    Letter(char),
}

/// What orders a name among others: its letters, whatever their case and accents, then those accents,
/// and then small letters before capitals.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameOrder {
    letters: Vec<Weight>,
    accents: Vec<char>,
    capitals: Vec<bool>,
}

fn order(name: &str, numbers: bool) -> NameOrder {
    // An accent stands apart from its letter.
    let plain = DecomposingNormalizerBorrowed::new_nfd().normalize(name);
    let is_accent = |letter: char| ('\u{300}'..='\u{36f}').contains(&letter);
    let mut order = NameOrder {
        letters: Vec::new(),
        accents: Vec::new(),
        capitals: Vec::new(),
    };
    let mut left = plain.chars().peekable();
    while let Some(letter) = left.next() {
        if is_accent(letter) {
            order.accents.push(letter);
            continue;
        }
        order.accents.push('\0');
        order.capitals.push(letter.is_uppercase());
        if letter.is_ascii_digit() && numbers {
            let mut digits = String::from(letter);
            while let Some(digit) = left.next_if(char::is_ascii_digit) {
                digits.push(digit);
            }
            let digits = digits.trim_start_matches('0').to_owned();
            order.letters.push(Weight::Number(digits.len(), digits));
        } else if letter.is_ascii_digit() {
            order.letters.push(Weight::Digit(letter));
        } else if let Some(at) = MARKS.find(letter) {
            order.letters.push(Weight::Mark(at as u32));
        } else {
            let small = letter.to_lowercase().map(Weight::Letter);
            order.letters.extend(small);
        }
    }
    order
}

/// What orders a name, for a list long enough to work it out once for each.
pub fn name_order(name: &str) -> NameOrder {
    order(name, false)
}

pub fn by_name(one: &str, other: &str) -> Ordering {
    name_order(one).cmp(&name_order(other))
}

/// As `by_name` with `numeric` and the sensitivity `base`: numbers by what they come to, and neither
/// case nor accents tell two names apart.
pub fn by_name_and_number(one: &str, other: &str) -> Ordering {
    order(one, true).letters.cmp(&order(other, true).letters)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordered<const N: usize>(mut names: [&str; N], by: fn(&str, &str) -> Ordering) -> [&str; N] {
        names.sort_by(|one, other| by(one, other));
        names
    }

    #[test]
    fn names_are_ordered_as_a_browser_orders_them() {
        let names = [
            "src/app.ts",
            "README.md",
            "docs/notes.md",
            "AGENTS.md",
            "a b",
            "a_b",
        ];
        let expected = [
            "a b",
            "a_b",
            "AGENTS.md",
            "docs/notes.md",
            "README.md",
            "src/app.ts",
        ];
        assert_eq!(ordered(names, by_name), expected);
        // Accents come before case, and both after the letters.
        let names = ["côté", "Cote", "coté", "cotes", "côte", "cote", "10", "9"];
        let expected = ["10", "9", "cote", "Cote", "coté", "côte", "côté", "cotes"];
        assert_eq!(ordered(names, by_name), expected);
    }

    #[test]
    fn numbers_go_by_what_they_come_to() {
        let names = [
            "Zeta", "build 10", "Build 9", "alpha", "(new)", "Ágora", "7 days",
        ];
        let expected = [
            "(new)", "7 days", "Ágora", "alpha", "Build 9", "build 10", "Zeta",
        ];
        assert_eq!(ordered(names, by_name_and_number), expected);
        assert_eq!(by_name_and_number("Ágora", "agora"), Ordering::Equal);
    }
}
