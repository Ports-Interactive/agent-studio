//! CSS taken apart at commas, spaces and the like, but for those within parentheses, brackets and
//! quotes.

/// The parts of `text` between each `by`.
pub fn split(text: &str, by: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    each_outside(text, |at, letter| {
        if letter == by {
            parts.push(text[from..at].trim());
            from = at + letter.len_utf8();
        }
    });
    parts.push(text[from..].trim());
    parts.retain(|part| !part.is_empty());
    parts
}

/// The words of `text`, apart by white space.
pub fn words(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    each_outside(text, |at, letter| {
        if letter.is_whitespace() {
            parts.push(&text[from..at]);
            from = at + letter.len_utf8();
        }
    });
    parts.push(&text[from..]);
    parts.retain(|part| !part.is_empty());
    parts
}

/// Calls `each` with every letter that stands outside parentheses, brackets and quotes.
fn each_outside(text: &str, mut each: impl FnMut(usize, char)) {
    let (mut depth, mut quote) = (0, None);
    for (at, letter) in text.char_indices() {
        match (quote, letter) {
            (Some(open), _) => {
                if letter == open {
                    quote = None;
                }
            }
            (None, '"' | '\'') => quote = Some(letter),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, _) if depth == 0 => each(at, letter),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_in_parentheses_stays_together() {
        assert_eq!(split("a, b(c, d), 'e, f'", ','), ["a", "b(c, d)", "'e, f'"]);
        assert_eq!(
            words(" 1px  calc(1px + 2px)\tred "),
            ["1px", "calc(1px + 2px)", "red"]
        );
        assert_eq!(split("", ','), Vec::<&str>::new());
    }
}
