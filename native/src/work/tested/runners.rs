//! What each test program prints of its tests, line by line. One's mark for a test that failed is another's for one that was
//! left out, so each has a reader of its own, by what it prints into a pipe. Cargo, Vitest, Jest, Mocha, Playwright and Node
//! were run for that. Of pytest, Go, nextest and Deno it is what others show of them.
use super::{Run, Went, before};
use agent_studio_core::command_kind::{executable, statements, words};

/// A program that runs tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runner {
    /// Cargo's own, which has each library and program tested by itself.
    Rust,
    Nextest,
    Vitest,
    Jest,
    Mocha,
    Playwright,
    Pytest,
    Go,
    Node,
    Deno,
}

/// The words of each statement of a command, and before them those of a command one of them is, as of a shell that is given it.
fn said(command: &str) -> Vec<Vec<String>> {
    // The shell reads on in the next line.
    let line = ["\\\r\n", "\\\n", "`\r\n", "`\n"];
    let line = line
        .iter()
        .fold(command.to_owned(), |own, goes_on| own.replace(goes_on, " "));
    let mut all = Vec::new();
    for statement in line.lines().flat_map(statements) {
        let own = words(statement);
        for word in &own {
            if word.contains(char::is_whitespace) && word.len() < command.len() {
                all.extend(said(word));
            }
        }
        all.push(own.into_iter().map(str::to_owned).collect());
    }
    all
}

/// A program by its name alone, as `executable`, also where that is a script or has its version with it.
fn program(word: &str) -> String {
    let name = executable(word);
    let name = name.split_once('@').map_or(&*name, |(name, _)| name);
    let ends = [".mjs", ".cjs", ".js", ".py"];
    let bare = ends.iter().find_map(|end| name.strip_suffix(end));
    bare.unwrap_or(name).to_owned()
}

impl Runner {
    /// The one that a statement of these words names, with the words behind that.
    fn named(words: &[String]) -> Option<(Self, &[String])> {
        words.iter().enumerate().find_map(|(at, word)| {
            let rest = &words[at + 1..];
            // What it is to do, past how: `cargo +nightly --locked test`.
            let does = rest.iter().position(|own| !own.starts_with(['-', '+']));
            let (does, behind) = match does {
                Some(does) => (rest[does].as_str(), &rest[does + 1..]),
                None => ("", rest),
            };
            Some(match (program(word).as_str(), does) {
                ("vitest", _) => (Self::Vitest, rest),
                ("jest", _) => (Self::Jest, rest),
                ("mocha" | "_mocha", _) => (Self::Mocha, rest),
                ("pytest", _) => (Self::Pytest, rest),
                ("playwright", "test") => (Self::Playwright, behind),
                ("cargo", "nextest") => (Self::Nextest, behind),
                ("cargo", "test" | "t") => (Self::Rust, behind),
                ("go", "test") => (Self::Go, behind),
                ("deno", "test") => (Self::Deno, behind),
                ("node", _) if rest.iter().any(|own| own == "--test") => (Self::Node, rest),
                _ => return None,
            })
        })
    }

    /// Whether it runs any test with these words behind its name: with some it only builds them, or tells what there is.
    fn runs(self, rest: &[String]) -> bool {
        let does = rest.iter().find(|own| !own.starts_with('-'));
        let does = does.map(String::as_str);
        let tells: &[&str] = match self {
            Self::Nextest if !matches!(does, Some("run" | "r")) => return false,
            Self::Vitest if matches!(does, Some("list" | "init")) => return false,
            Self::Rust => &["--no-run", "--list"],
            Self::Nextest | Self::Deno => &["--no-run"],
            Self::Vitest => &["-v"],
            Self::Jest => &[
                "-v",
                "--listTests",
                "--showConfig",
                "--init",
                "--clearCache",
            ],
            Self::Mocha => &[
                "-V",
                "--dry-run",
                "--list-files",
                "--list-reporters",
                "--list-interfaces",
            ],
            Self::Playwright => &["-V", "--list"],
            Self::Pytest => &[
                "-V",
                "--collect-only",
                "--co",
                "--fixtures",
                "--markers",
                "--setup-plan",
            ],
            Self::Go => &["-c", "-list", "--list"],
            Self::Node => &[],
        };
        !rest.iter().any(|own| {
            let name = own.split_once('=').map_or(&**own, |(name, _)| name);
            matches!(name, "-h" | "--help" | "--version") || tells.contains(&name)
        })
    }

    /// The one whose tests `command` runs, where it names that. A script of a package does not, and is known by what it
    /// prints.
    pub fn of(command: &str) -> Option<Self> {
        let all = said(command);
        let mut known = all.iter().filter_map(|own| Self::named(own));
        known.find_map(|(own, rest)| own.runs(rest).then_some(own))
    }
}

/// Whether a command of the kind that tests runs any.
pub fn runs_tests(command: &str) -> bool {
    /// By which most programs only tell of them, or build them.
    const ONLY_TELLS: [&str; 7] = [
        "--help",
        "--version",
        "--list",
        "--listTests",
        "--showConfig",
        "--collect-only",
        "--no-run",
    ];
    let all = said(command);
    let known: Vec<_> = all.iter().filter_map(|own| Runner::named(own)).collect();
    match known.as_slice() {
        // A script, or a program nobody here knows.
        [] => !all.iter().flatten().any(|own| ONLY_TELLS.contains(&&**own)),
        known => known.iter().any(|(own, rest)| own.runs(rest)),
    }
}

/// Which program says with the line `own` that it begins, and how many tests there are, where it says that.
pub(super) fn begins(own: &str) -> Option<(Runner, Option<usize>)> {
    let words: Vec<&str> = own.split_whitespace().take(5).collect();
    let is_version = |word: &str| {
        let number = word.strip_prefix('v');
        number.is_some_and(|own| own.starts_with(|first: char| first.is_ascii_digit()))
    };
    let (runner, count) = match *words.as_slice() {
        ["running", count, "test" | "tests"] => (Runner::Rust, count),
        ["running", count, "test" | "tests", "from", _] => (Runner::Deno, count),
        ["Starting", count, "test" | "tests", "across", _] => (Runner::Nextest, count),
        ["Running", count, "test" | "tests", "using", _] => (Runner::Playwright, count),
        ["RUN" | "DEV", version, ..] if is_version(version) => return Some((Runner::Vitest, None)),
        ["TAP", "version", _] => return Some((Runner::Node, None)),
        [_, "test", "session", "starts", _] => return Some((Runner::Pytest, None)),
        _ => return None,
    };
    Some((runner, Some(count.parse().ok()?)))
}

/// How far in a line begins.
fn inward(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The first word of a line, and what follows.
fn marked(own: &str) -> (&str, &str) {
    let (mark, rest) = own.split_once(' ').unwrap_or((own, ""));
    (mark, rest.trim_start())
}

/// Which program alone prints such a line, where none said that it begins.
pub(super) fn known_by(line: &str, own: &str) -> Option<Runner> {
    let (mark, rest) = marked(own);
    // Node tells parts of a millisecond, as nobody else with these marks does.
    let in_parts = || {
        let time = rest
            .rsplit_once(" (")
            .and_then(|(_, time)| time.split_once("ms)"));
        time.is_some_and(|(time, _)| time.contains('.'))
    };
    match mark {
        "===" if rest.starts_with("RUN ") => Some(Runner::Go),
        "---" if go_says(rest).is_some() => Some(Runner::Go),
        "▶" | "﹣" => Some(Runner::Node),
        "✔" | "✖" if in_parts() => Some(Runner::Node),
        "✓" | "✔" | "√" if inward(line) >= 2 => Some(Runner::Mocha),
        "✓" | "√" | "❯" | "×" if is_script(rest) || vitest_file(rest).is_some() => {
            Some(Runner::Vitest)
        }
        // Vitest names a test behind its file.
        "PASS" | "FAIL" if is_script(rest) && !rest.contains(" > ") => Some(Runner::Jest),
        _ if go_package(own).is_some() => Some(Runner::Go),
        _ => {
            let (bare, shared) = without_share(own);
            let is_file = marked(bare).0.ends_with(".py");
            let is_test = pytest_says(bare).is_some();
            let is_letters = || pytest_letters(bare).is_some();
            (is_test || (is_file || shared) && is_letters()).then_some(Runner::Pytest)
        }
    }
}

/// What a program sums up in the line `own`: how many passed, and how many failed. Of the program `of`, or of whichever
/// says it so where that is not known.
pub(super) fn sums(own: &str, of: Option<Runner>) -> Option<(Option<Runner>, [usize; 2])> {
    const ALL: [Runner; 10] = [
        Runner::Rust,
        Runner::Nextest,
        Runner::Vitest,
        Runner::Jest,
        Runner::Mocha,
        Runner::Playwright,
        Runner::Pytest,
        Runner::Go,
        Runner::Node,
        Runner::Deno,
    ];
    if let Some(of) = of {
        return Some((Some(of), of.sums(own)?));
    }
    let mut all = ALL.into_iter();
    let known = all.find_map(|runner| Some((Some(runner), runner.sums(own)?)));
    known.or_else(|| {
        // Some other program that says it as most do.
        let (count, rest) = marked(own);
        let counted = count.parse::<usize>().is_ok()
            && ["passed", "failed", "passing", "failing"]
                .iter()
                .any(|word| rest.starts_with(word));
        let sums = counted || own.starts_with("Tests ") || own.starts_with("Tests:");
        let of = |words: [&str; 2]| words.iter().find_map(|word| before(own, word));
        let (passed, failed) = (of([" passed", " passing"]), of([" failed", " failing"]));
        let told = sums && (passed.is_some() || failed.is_some());
        told.then(|| (None, [passed.unwrap_or(0), failed.unwrap_or(0)]))
    })
}

impl Runner {
    fn sums(self, own: &str) -> Option<[usize; 2]> {
        let told = |word: &str| before(own, word).unwrap_or(0);
        let both = || [told(" passed"), told(" failed")];
        let (first, rest) = marked(own);
        let count = || first.parse::<usize>().ok();
        match self {
            Self::Rust => own.starts_with("test result: ").then(both),
            Self::Nextest => (own.starts_with("Summary [") && own.contains(" run: ")).then(|| {
                let failed = [" failed", " timed out", " exec failed"].map(told);
                [told(" passed"), failed.into_iter().sum()]
            }),
            Self::Vitest => (first == "Tests" && rest.ends_with(')')).then(both),
            Self::Jest => (first == "Tests:" && own.ends_with(" total")).then(both),
            Self::Mocha => match rest.split(' ').next()? {
                "passing" => Some([count()?, 0]),
                "failing" => Some([0, count()?]),
                _ => None,
            },
            // A flaky one passed in the end. Each of them has a line of its own.
            Self::Playwright => match *rest.split(' ').collect::<Vec<_>>().as_slice() {
                ["passed" | "flaky"] => Some([count()?, 0]),
                ["passed", took] if took.starts_with('(') => Some([count()?, 0]),
                ["failed"] => Some([0, count()?]),
                _ => None,
            },
            Self::Pytest => pytest_sums(own),
            // It sums up nothing.
            Self::Go => None,
            Self::Node => {
                let (what, count) = own.strip_prefix(['ℹ', '#'])?.trim_start().split_once(' ')?;
                let count = count.parse().ok();
                match what {
                    "pass" => Some([count?, 0]),
                    "fail" | "cancelled" => Some([0, count?]),
                    _ => None,
                }
            }
            Self::Deno => (own.starts_with("ok | ") || own.starts_with("FAILED | ")).then(both),
        }
    }
}

/// What pytest sums up, with the lines beside it or without: `=== 1 failed, 2 passed, 1 error in 0.35s ===`.
fn pytest_sums(own: &str) -> Option<[usize; 2]> {
    let own = own.trim_matches(['=', ' ']);
    let (counts, took) = own.rsplit_once(" in ")?;
    if !took.starts_with(|first: char| first.is_ascii_digit()) {
        return None;
    }
    let (mut passed, mut failed) = (0, 0);
    for part in counts.split(", ") {
        let (count, what) = part.split_once(' ')?;
        let count: usize = count.parse().ok()?;
        match what {
            "passed" | "xpassed" => passed += count,
            "failed" | "error" | "errors" => failed += count,
            _ => {}
        }
    }
    Some([passed, failed])
}

/// How each test went of which `text` has a letter, and nothing else.
fn letters(text: &str, went: impl Fn(char) -> Option<Went>) -> Option<Vec<Went>> {
    (!text.is_empty()).then(|| text.chars().map(went).collect())?
}

/// A line without how far its program says it has come, and whether it said that: `[ 12%]` of pytest, `88/256` of Cargo.
fn without_share(own: &str) -> (&str, bool) {
    let share = own
        .strip_suffix("%]")
        .and_then(|own| own.rsplit_once('['))
        .filter(|(_, share)| share.trim().parse::<u8>().is_ok());
    if let Some((rest, _)) = share {
        return (rest.trim_end(), true);
    }
    let of = own.rsplit_once(' ').filter(|(_, share)| {
        let (at, of) = share.split_once('/').unwrap_or_default();
        at.parse::<usize>().is_ok() && of.parse::<usize>().is_ok()
    });
    of.map_or((own, false), |(rest, _)| (rest.trim_end(), true))
}

/// Whether what follows `PASS` or `FAIL` is a file of Jest's.
pub(super) fn is_script(rest: &str) -> bool {
    const ENDS: [&str; 8] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"];
    let file = rest.split(' ').next().unwrap_or_default();
    let end = file.rsplit_once('.').map(|(_, end)| end);
    end.is_some_and(|end| ENDS.contains(&end))
}

/// How many tests of a file passed, failed and were left out, as Vitest tells of it: `a.test.ts (12 tests | 1 failed) 5ms`.
fn vitest_file(rest: &str) -> Option<[usize; 3]> {
    let (file, told) = rest.rsplit_once(" (")?;
    // A test that is named so stands below its file.
    if file.contains(" > ") {
        return None;
    }
    let mut parts = told.split(')').next()?.split(" | ");
    let (all, what) = parts.next()?.split_once(' ')?;
    let all: usize = all.parse().ok()?;
    if !matches!(what, "test" | "tests") {
        return None;
    }
    let (mut failed, mut left) = (0, 0);
    for own in parts {
        let (count, what) = own.split_once(' ')?;
        let count: usize = count.parse().ok()?;
        match what {
            "failed" => failed += count,
            "passed" => {}
            _ => left += count,
        }
    }
    Some([all.checked_sub(failed + left)?, failed, left])
}

fn go_says(rest: &str) -> Option<Went> {
    Some(match rest.split(' ').next()? {
        "PASS:" => Went::Well,
        "FAIL:" => Went::Badly,
        "SKIP:" => Went::Not,
        _ => return None,
    })
}

/// How a package of Go's went: `ok  \ta/b\t0.3s`.
fn go_package(own: &str) -> Option<Went> {
    if own.starts_with("ok  \t") {
        return Some(Went::Well);
    }
    own.starts_with("FAIL\t").then_some(Went::Badly)
}

/// How a test went that pytest names, `a.py::turns PASSED`, or `[gw0] PASSED a.py::turns` of several at once. What fails
/// it names once more at its end, by how it went first.
fn pytest_says(own: &str) -> Option<Went> {
    if !own.contains("::") {
        return None;
    }
    let mut words = own.split_whitespace().enumerate();
    words.find_map(|(at, word)| {
        let went = match word {
            "PASSED" | "XPASS" => Went::Well,
            "FAILED" | "ERROR" => Went::Badly,
            "SKIPPED" | "XFAIL" => Went::Not,
            _ => return None,
        };
        (at > 0).then_some(went)
    })
}

/// How the tests went of which a line of pytest's has the letters, behind their file or alone.
fn pytest_letters(own: &str) -> Option<Vec<Went>> {
    let (file, rest) = marked(own);
    let text = if file.ends_with(".py") { rest } else { own };
    letters(text, |letter| {
        Some(match letter {
            '.' | 'X' => Went::Well,
            'F' | 'E' => Went::Badly,
            's' | 'x' => Went::Not,
            _ => return None,
        })
    })
}

impl Run {
    /// Takes in what a line tells of tests, `own` without the room beside it.
    pub(super) fn reads(&mut self, line: &str, own: &str) {
        match self.of {
            Some(Runner::Rust) => self.rust(own),
            Some(Runner::Nextest) => self.nextest(own),
            Some(Runner::Vitest) => self.vitest(line, own),
            Some(Runner::Jest) => self.jest(own),
            Some(Runner::Mocha) => self.mocha(own),
            Some(Runner::Playwright) => self.playwright(own),
            Some(Runner::Pytest) => self.pytest(own),
            Some(Runner::Go) => self.go(own),
            Some(Runner::Node) => self.node(own),
            Some(Runner::Deno) => self.deno(line, own),
            None => {}
        }
    }

    fn all_of(&mut self, went: Option<Vec<Went>>) {
        went.into_iter().flatten().for_each(|went| self.add(went));
    }

    /// `test a ... ok`, or a letter for each and a line for one that failed.
    fn rust(&mut self, own: &str) {
        if own == "failures:" {
            self.says_again = true;
        } else if let Some(name) = own.strip_prefix("test ") {
            // Of a name alone nothing is known yet, and one that takes long is told of meanwhile.
            let went = name.rsplit_once(" ... ").map(|(_, went)| went);
            match went.and_then(|went| went.split([' ', ',']).next()) {
                Some("ok") => self.add(Went::Well),
                Some("FAILED") => self.add(Went::Badly),
                Some("ignored") => self.add(Went::Not),
                _ => {}
            }
        } else if own.ends_with(" --- FAILED") {
            self.add(Went::Badly);
        } else {
            self.all_of(letters(without_share(own).0, |letter| {
                Some(match letter {
                    '.' => Went::Well,
                    'F' => Went::Badly,
                    'i' => Went::Not,
                    _ => return None,
                })
            }));
        }
    }

    /// `PASS [   0.004s] crate a::b`. One that is tried again says so, and how the last try went if it went well.
    fn nextest(&mut self, own: &str) {
        let Some((said, _)) = own.split_once(" [") else {
            return;
        };
        match *said.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["PASS" | "LEAK"] | ["TRY", _, "PASS" | "LEAK"] => self.add(Went::Well),
            ["FAIL" | "TIMEOUT" | "ABORT"] | ["FAIL", "+", "LEAK"] => self.add(Went::Badly),
            [signal] if signal.starts_with("SIG") => self.add(Went::Badly),
            _ => {}
        }
    }

    /// A file with how many tests it has, below one that failed those tests, or with `verbose` each test by its file. An
    /// agent is told of the files alone that failed, with the tests that did.
    fn vitest(&mut self, line: &str, own: &str) {
        if own.starts_with('⎯') {
            self.says_again = true;
            return self.leaves_file();
        }
        let (mark, rest) = marked(own);
        let went = match mark {
            "✓" | "√" => Some(Went::Well),
            "×" => Some(Went::Badly),
            "↓" | "□" => Some(Went::Not),
            _ => None,
        };
        // Below a file stand its tests: all of one that failed, and of another those that took long, which are counted.
        if inward(line) > 2 {
            if let (Some([passed, failed]), Some(went)) = (&mut self.within, went) {
                match went {
                    Went::Well => *passed = passed.saturating_sub(1),
                    Went::Badly => *failed = failed.saturating_sub(1),
                    // Counted with the file as well.
                    Went::Not => return,
                }
                self.names_each |= went == Went::Well;
                self.add(went);
            }
            return;
        }
        self.leaves_file();
        match (mark, vitest_file(rest)) {
            ("❯", Some([passed, failed, left])) => {
                self.skipped += left;
                self.within = Some([passed, failed]);
            }
            ("✓" | "√" | "↓", Some([passed, _, left])) => {
                self.names_each = true;
                self.passed += passed;
                self.skipped += left;
            }
            _ if rest.contains(" > ") => self.all_of(went.map(|went| vec![went])),
            _ if own.contains(['·', 'x']) => self.all_of(letters(own, |letter| {
                Some(match letter {
                    '·' => Went::Well,
                    'x' => Went::Badly,
                    '-' | '*' => Went::Not,
                    _ => return None,
                })
            })),
            _ => {}
        }
    }

    /// What Vitest said of a file that failed and did not name below it. How many passed there counts only where it tells of
    /// what passed elsewhere too: else that would be a few of them all.
    fn leaves_file(&mut self) {
        if let Some([passed, failed]) = self.within.take() {
            (0..failed).for_each(|_| self.add(Went::Badly));
            if self.names_each {
                self.passed += passed;
            }
        }
    }

    /// Below a file each of its tests, where it names them. Of several files it says alone which tests failed, and why.
    fn jest(&mut self, own: &str) {
        const NO_TEST: [&str; 5] = [
            "Console",
            "Test suite failed to run",
            "Validation Warning",
            "Deprecation Warning",
            "Cannot log after",
        ];
        if own == "Summary of all failing tests" {
            self.says_again = true;
            return;
        }
        let (mark, rest) = marked(own);
        let went = match mark {
            "PASS" | "FAIL" if is_script(rest) => {
                self.names_each = false;
                return;
            }
            "●" if self.names_each || NO_TEST.iter().any(|own| rest.starts_with(own)) => return,
            "●" => return self.add(Went::Badly),
            "✓" | "√" => Went::Well,
            "✕" | "×" => Went::Badly,
            "○" | "✎" => Went::Not,
            _ => return,
        };
        self.names_each = true;
        self.add(went);
    }

    /// Those that failed have a number, by which it says at its end why. Or a sign for each.
    fn mocha(&mut self, own: &str) {
        let (mark, rest) = marked(own);
        let number = mark
            .strip_suffix(')')
            .and_then(|own| own.parse::<usize>().ok());
        match mark {
            "✓" | "✔" | "√" => self.add(Went::Well),
            "-" => self.add(Went::Not),
            _ if number == Some(self.bad.len() + 1) && !rest.is_empty() => self.add(Went::Badly),
            _ => self.all_of(letters(own, |letter| {
                Some(match letter {
                    '.' | '․' => Went::Well,
                    '!' => Went::Badly,
                    ',' => Went::Not,
                    _ => return None,
                })
            })),
        }
    }

    /// `ok 3 [edge] › a.spec.ts:3:1 › turns (1.2s)`, with a line for each try. Or a sign for each, beside whatever the tests
    /// print.
    fn playwright(&mut self, own: &str) {
        let (mark, rest) = marked(own);
        let is_number = |own: &str| own.parse::<usize>().is_ok();
        if mark.strip_suffix(')').is_some_and(is_number) {
            self.says_again = true;
            return;
        }
        // With `line` it names each as that begins, and never how it went.
        let at = mark.strip_prefix('[').and_then(|own| own.strip_suffix(']'));
        if at.is_some_and(|own| own.split('/').all(is_number)) {
            self.said = None;
            return;
        }
        let went = match mark {
            "ok" | "✓" | "√" => Some(Went::Well),
            "x" | "✘" | "×" => Some(Went::Badly),
            "-" => Some(Went::Not),
            _ => None,
        };
        let (number, name) = marked(rest);
        if let Some(went) = went.filter(|_| is_number(number) && name.contains(" › ")) {
            let name = name.rsplit_once(" (").map_or(name, |(name, _)| name);
            return match name.rsplit_once(" (retry #") {
                Some((name, _)) => self.tried_again(name, went),
                None => {
                    if went == Went::Badly {
                        self.names.push(name.to_owned());
                    }
                    self.add(went);
                }
            };
        }
        let sign = |letter: &char| "·×±°FT".contains(*letter);
        let signs = own.chars().take_while(sign).count();
        let after = own.chars().nth(signs);
        if signs > 0 && after.is_none_or(|own| matches!(own, '(' | '[' | ' ')) {
            for sign in own.chars().take(signs) {
                match sign {
                    '·' | '±' => self.add(Went::Well),
                    'F' | 'T' => self.add(Went::Badly),
                    '°' => self.add(Went::Not),
                    // One that is tried again.
                    _ => {}
                }
            }
        }
    }

    /// Another try of the test `name`, which failed before: where that went well it is none of those any more.
    fn tried_again(&mut self, name: &str, went: Went) {
        let failed = self.names.iter().position(|own| own == name);
        if let Some(at) = failed.filter(|_| went == Went::Well) {
            self.names.remove(at);
            self.bad.remove(at);
            self.passed += 1;
        }
    }

    /// A letter for each behind its file, or a line for each.
    fn pytest(&mut self, own: &str) {
        let (what, rest) = marked(own);
        if what == "collected" {
            let all = before(own, " selected");
            self.said = all.or_else(|| rest.split(' ').next()?.parse().ok());
        } else if own.starts_with('=') {
            self.says_again = true;
        } else {
            let own = without_share(own).0;
            match pytest_says(own) {
                Some(went) => self.add(went),
                None => self.all_of(pytest_letters(own)),
            }
        }
    }

    /// With `-v` each test, of which a part is one as well, and else the packages.
    fn go(&mut self, own: &str) {
        if let Some(went) = own.strip_prefix("--- ").and_then(go_says) {
            self.names_each = true;
            self.add(went);
        } else if let Some(went) = go_package(own)
            && !std::mem::take(&mut self.names_each)
        {
            self.add(went);
        }
    }

    /// A line for each, where a group has one as it begins and, like a test, as it ends. In TAP it says below each which of
    /// the two that was. One that is yet to be written counts for none, as in what it sums up.
    fn node(&mut self, own: &str) {
        let is_over = matches!(own, "✖ failing tests:" | "Failed tests:");
        if is_over || own.starts_with("ℹ tests ") || own.starts_with("# tests ") {
            self.says_again = true;
            return;
        }
        if own == "type: 'suite'" {
            return self.take_back();
        }
        let (mark, rest) = marked(own);
        let left = own.contains(" # SKIP") || own.contains(" # TODO");
        let went = |well: bool| match left {
            true => Went::Not,
            false if well => Went::Well,
            false => Went::Badly,
        };
        let numbered = |rest: &str| marked(rest).0.parse::<usize>().is_ok();
        // Or a sign for each and no name, for a group as well. In TAP three dots end what it says of a test.
        let signs = match self.names_each {
            true => None,
            false => letters(own, |letter| match letter {
                '.' => Some(Went::Well),
                'X' => Some(Went::Badly),
                _ => None,
            }),
        };
        if signs.is_some() {
            return self.all_of(signs);
        }
        self.names_each = true;
        match mark {
            "▶" => self.groups.push(rest.to_owned()),
            "✔" | "✖" | "﹣" | "⚠" => {
                let name = rest.rsplit_once(" (").map_or(rest, |(name, _)| name);
                match self.groups.iter().rposition(|open| open == name) {
                    Some(at) => self.groups.truncate(at),
                    None => self.add(if mark == "﹣" {
                        Went::Not
                    } else {
                        went(mark == "✔")
                    }),
                }
            }
            "ok" if numbered(rest) => self.add(went(true)),
            "not" if rest.strip_prefix("ok ").is_some_and(numbered) => self.add(went(false)),
            _ => {}
        }
    }

    /// `a ... ok (5ms)`, and its steps further in.
    fn deno(&mut self, line: &str, own: &str) {
        if matches!(own, "ERRORS" | "FAILURES") {
            self.says_again = true;
        }
        let went = own
            .rsplit_once(" ... ")
            .filter(|_| inward(line) == 0)
            .and_then(|(_, went)| went.split(' ').next());
        match went {
            Some("ok") => self.add(Went::Well),
            Some("FAILED") => self.add(Went::Badly),
            Some("ignored") => self.add(Went::Not),
            _ => {}
        }
    }
}
