//! What a call brought back, read from what it printed: how tests went, and what a search found.

/// How a run of tests went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Score {
    pub passed: usize,
    pub failed: usize,
    /// The tests that failed, each with why where that was told.
    pub fails: Vec<(String, String)>,
}

/// The number right before `word` in `line`: 12 of `12 passed`.
fn before(line: &str, word: &str) -> Option<usize> {
    let at = line.find(word)?;
    let head = line[..at].trim_end_matches([' ', '\u{a0}']);
    let digits = head.len() - head.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    head[head.len() - digits..].parse().ok()
}

/// `text` without the codes that color a terminal.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '\u{1b}' {
            if letters.next_if_eq(&'[').is_some() {
                for code in letters.by_ref() {
                    if code.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(letter);
    }
    out
}

/// How the tests went whose runner printed `text`: Cargo, Vitest, Jest, Playwright, pytest, Go, Node and
/// those that say it as one of them. None where nothing there says so.
pub fn score(text: &str) -> Option<Score> {
    let text = plain(text);
    let mut score = Score::default();
    let mut told = false;
    let (mut going, mut stopped) = (0, 0);
    for line in text.lines() {
        let line = line.trim();
        // Cargo sums up each program it tests; the others all of them at their end.
        if line.starts_with("test result:") {
            score.passed += before(line, " passed").unwrap_or(0);
            score.failed += before(line, " failed").unwrap_or(0);
            told = true;
            continue;
        }
        let counted = [
            "Tests ", "Tests:", "tests ", "# pass", "# fail", "=", "ℹ pass", "ℹ fail",
        ];
        let sums = counted.iter().any(|begin| line.starts_with(begin))
            || line.split_whitespace().nth(1).is_some_and(|word| {
                matches!(word, "passed" | "failed" | "passing" | "failing")
                    && line.starts_with(|c: char| c.is_ascii_digit())
            });
        if sums {
            for (word, passes) in [
                (" passed", true),
                (" passing", true),
                (" failed", false),
                (" failing", false),
            ] {
                if let Some(count) = before(line, word) {
                    told = true;
                    match passes {
                        true => score.passed = score.passed.max(count),
                        false => score.failed = score.failed.max(count),
                    }
                }
            }
            for (word, passes) in [("pass ", true), ("fail ", false)] {
                let mark = line.trim_start_matches(['#', 'ℹ', ' ']);
                if let Some(count) = mark.strip_prefix(word).and_then(|n| n.trim().parse().ok()) {
                    told = true;
                    match passes {
                        true => score.passed = count,
                        false => score.failed = count,
                    }
                }
            }
        }
        if line.starts_with("--- PASS") || line.starts_with("ok  \t") {
            going += 1;
        } else if line.starts_with("--- FAIL") {
            stopped += 1;
        }
    }
    if !told && going + stopped > 0 {
        (score.passed, score.failed, told) = (going, stopped, true);
    }
    if !told || score.passed + score.failed == 0 {
        return None;
    }
    if score.failed > 0 {
        score.fails = fails(&text);
    }
    Some(score)
}

/// What the line of a test begins with, whichever way that went.
const TESTS: [&str; 7] = ["✓", "✔", "✗", "✖", "×", "●", "test "];

/// The tests that failed, each named once, with the first words of why.
fn fails(text: &str) -> Vec<(String, String)> {
    let mut fails: Vec<(String, String)> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let own = line.trim();
        let named = own
            .strip_prefix("test ")
            .and_then(|rest| rest.strip_suffix(" ... FAILED"))
            .or_else(|| own.strip_prefix("FAILED "))
            .or_else(|| own.strip_prefix("FAIL "))
            .or_else(|| own.strip_prefix("--- FAIL: "))
            .or_else(|| own.strip_prefix("✗ "))
            .or_else(|| own.strip_prefix("✖ "))
            .or_else(|| own.strip_prefix("× "))
            .or_else(|| own.strip_prefix("● "));
        if let Some(named) = named {
            // pytest says why on the same line, and others right below it, further in.
            let (name, why) = named.split_once(" - ").unwrap_or((named, ""));
            let (name, mut why) = (name.trim().to_owned(), why.trim().to_owned());
            let deep = |line: &str| line.len() - line.trim_start().len();
            if why.is_empty() {
                let below = lines.next_if(|next| {
                    let own = next.trim_start();
                    let tests = TESTS.iter().any(|mark| own.starts_with(mark));
                    deep(next) > deep(line) && !own.is_empty() && !tests
                });
                let says = below.unwrap_or_default().trim();
                why = says.trim_start_matches(['→', '↳', '-', ' ']).to_owned();
            }
            if !name.is_empty() && !fails.iter().any(|(known, _)| *known == name) {
                fails.push((name, why));
            }
            continue;
        }
        // Cargo prints why under a heading of its own.
        if let Some(name) = own
            .strip_prefix("---- ")
            .and_then(|rest| rest.strip_suffix(" stdout ----"))
        {
            let mut why = String::new();
            while let Some(line) = lines.next_if(|line| !line.trim().is_empty()) {
                let line = line.trim();
                if !line.starts_with("thread ") && !line.starts_with("note:") {
                    why = line.to_owned();
                    break;
                }
            }
            match fails.iter_mut().find(|(known, _)| known == name) {
                Some(known) => known.1 = why,
                None => fails.push((name.to_owned(), why)),
            }
        }
    }
    fails
}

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

    fn counts(text: &str) -> Option<(usize, usize)> {
        score(text).map(|score| (score.passed, score.failed))
    }

    #[test]
    fn each_runner_says_how_its_tests_went() {
        let cargo = "running 3 tests\ntest a ... ok\ntest result: ok. 3 passed; 0 failed; 1 ignored\n\
            \ntest result: FAILED. 10 passed; 2 failed; 0 ignored";
        assert_eq!(counts(cargo), Some((13, 2)));
        let vitest = " Test Files  2 passed (2)\n      Tests  1 failed | 58 passed (59)\n";
        assert_eq!(counts(vitest), Some((58, 1)));
        assert_eq!(
            counts("Tests:       2 failed, 10 passed, 12 total"),
            Some((10, 2))
        );
        let playwright = "Running 5 tests using 4 workers\n\n  1 failed\n  4 passed (12.1s)";
        assert_eq!(counts(playwright), Some((4, 1)));
        assert_eq!(
            counts("===== 3 failed, 97 passed in 2.31s ====="),
            Some((97, 3))
        );
        assert_eq!(counts("# tests 8\n# pass 7\n# fail 1"), Some((7, 1)));
        assert_eq!(
            counts("--- PASS: TestA (0.00s)\n--- FAIL: TestB (0.01s)"),
            Some((1, 1))
        );
        assert_eq!(
            counts("\u{1b}[32m  12 passed\u{1b}[39m (3s)"),
            Some((12, 0))
        );
        // A build that says nothing of tests, and none that ran.
        assert_eq!(counts("Compiling a\nFinished in 3s"), None);
        assert_eq!(counts("test result: ok. 0 passed; 0 failed"), None);
    }

    #[test]
    fn those_that_failed_say_why() {
        let cargo = "test tide::turns ... FAILED\n\nfailures:\n\n---- tide::turns stdout ----\n\
            thread 'tide::turns' panicked at src/tide.rs:4:5:\n\
            assertion `left == right` failed\n  left: 3\n\ntest result: FAILED. 1 passed; 1 failed";
        assert_eq!(
            score(cargo).unwrap().fails,
            [(
                "tide::turns".to_owned(),
                "assertion `left == right` failed".to_owned()
            )]
        );
        let vitest = " × turns at the ebb 5ms\n   → expected 2 to be 3\n ✓ rests\n      Tests  1 failed | 1 passed";
        assert_eq!(
            score(vitest).unwrap().fails,
            [(
                "turns at the ebb 5ms".to_owned(),
                "expected 2 to be 3".to_owned()
            )]
        );
        // Another test is no reason.
        let nested = "✗ tide\n  ✗ turns\n  1 failed\n  4 passed (1s)";
        let nested = score(nested).unwrap().fails;
        assert_eq!(nested[0], ("tide".to_owned(), String::new()));
        let pytest = "FAILED tests/a.py::test_b - assert 1 == 2\n=== 1 failed, 2 passed in 1s ===";
        assert_eq!(
            score(pytest).unwrap().fails,
            [("tests/a.py::test_b".to_owned(), "assert 1 == 2".to_owned())]
        );
    }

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
