//! What a search brought back, read from what it printed.

/// Something a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub file: String,
    pub line: Option<u64>,
    pub text: String,
}

/// What a search printed: `file:line:text`, a line beside one of those with `-`, or files alone.
pub fn places(text: &str) -> Vec<Place> {
    let lines = text.lines().filter(|line| {
        let line = line.trim();
        !line.is_empty() && line != "--" && !line.starts_with("Found ")
    });
    lines.filter_map(place).collect()
}

fn place(line: &str) -> Option<Place> {
    // The drive of a path of Windows has a colon of its own.
    let bytes = line.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let from = if drive { 2 } else { 0 };
    for (at, letter) in line[from..].char_indices() {
        if letter != ':' && letter != '-' {
            continue;
        }
        let rest = &line[from + at + 1..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 || !rest[digits..].starts_with(letter) {
            continue;
        }
        return Some(Place {
            file: line[..from + at].to_owned(),
            line: rest[..digits].parse().ok(),
            text: rest[digits + 1..].trim_end().to_owned(),
        });
    }
    // Lines of one file alone begin with their numbers.
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && line[digits..].starts_with([':', '-']) {
        return Some(Place {
            file: String::new(),
            line: line[..digits].parse().ok(),
            text: line[digits + 1..].trim_end().to_owned(),
        });
    }
    Some(Place {
        file: line.trim().to_owned(),
        line: None,
        text: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_tells_where_it_found_what() {
        let found = places(
            "src/a.rs:12:fn turns() {\nsrc/a.rs-13-    1\n--\nC:\\x\\b.rs:7:turns();\nsrc/c.rs\n",
        );
        let told = |file: &str, line: Option<u64>, text: &str| Place {
            file: file.into(),
            line,
            text: text.into(),
        };
        assert_eq!(
            found,
            [
                told("src/a.rs", Some(12), "fn turns() {"),
                told("src/a.rs", Some(13), "    1"),
                told("C:\\x\\b.rs", Some(7), "turns();"),
                told("src/c.rs", None, ""),
            ]
        );
        assert_eq!(
            places("41:const a = 1;"),
            [told("", Some(41), "const a = 1;")]
        );
        assert_eq!(
            places("Found 3 files\nmy-file-2.rs"),
            [told("my-file-2.rs", None, "")]
        );
    }
}
