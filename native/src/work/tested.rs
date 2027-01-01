//! How tests go, by what their program prints: counted line by line while it runs, of which the window has every line from
//! the first on (`printing.rs`), and over all of it once more as its result is read (`outputs.rs`), so that both come to the
//! same. What a program sums up at its end is the last word.
mod fails;
mod runners;
#[cfg(test)]
mod tests;

pub use runners::{Runner, runs_tests};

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

/// How one test went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Went {
    Well,
    Badly,
    /// It was left out.
    Not,
}

/// The tests that ran, as far as is known.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counted {
    pub passed: usize,
    /// Which of them failed, by their places among all in the order they were told in. Where a program only says how many
    /// did, they stand evenly among the others.
    pub bad: Vec<usize>,
    /// How many there are, those to come as well, where the program says so as it begins.
    pub all: Option<usize>,
}

impl Counted {
    pub fn failed(&self) -> usize {
        self.bad.len()
    }

    pub fn count(&self) -> usize {
        self.passed + self.failed()
    }
}

/// How a run of tests went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Score {
    pub counted: Counted,
    /// The tests that failed, each with why where that was told.
    pub fails: Vec<(String, String)>,
}

/// How the tests went of which `command` printed `text`. None where nothing there says so.
pub fn score(text: &str, command: &str) -> Option<Score> {
    let mut tested = Tested::new(Runner::of(command));
    text.lines().for_each(|line| tested.take(line));
    let counted = tested.counted();
    if counted.count() == 0 {
        return None;
    }
    let mut fails = Vec::new();
    if counted.failed() > 0 {
        let text = plain(text);
        for of in tested.ran() {
            fails.extend(fails::fails(&text, of));
        }
    }
    Some(Score { counted, fails })
}

/// One run of a program that tests. A command can have several, and Cargo runs one for each library and program.
#[derive(Clone, Debug, Default, PartialEq)]
struct Run {
    /// Its program, and whether that said so itself. Else the command names it, or a line of it looks like one of its.
    of: Option<Runner>,
    is_sure: bool,
    passed: usize,
    /// Those that failed, by their places among all that ran.
    bad: Vec<usize>,
    /// How many there are, where it says so as it begins, and how many it left out.
    said: Option<usize>,
    skipped: usize,
    /// How many passed and failed by what it sums up itself.
    sum: Option<[usize; 2]>,
    /// It says once more what it said.
    says_again: bool,
    last: Option<Went>,
    /// It names each test, and not those alone that failed, or packages of them.
    names_each: bool,
    /// The tests that failed by their names, in the order of `bad`, where it tries them again.
    names: Vec<String>,
    /// The groups it has open, which it names once more as they end.
    groups: Vec<String>,
    /// How many passed and failed in the file whose tests it names, those that are yet to be named.
    within: Option<[usize; 2]>,
}

impl Run {
    fn count(&self) -> usize {
        self.passed + self.bad.len()
    }

    fn add(&mut self, went: Went) {
        match went {
            Went::Well => self.passed += 1,
            Went::Badly => self.bad.push(self.count()),
            Went::Not => self.skipped += 1,
        }
        self.last = Some(went);
    }

    /// What was added last was no test.
    fn take_back(&mut self) {
        match self.last.take() {
            Some(Went::Well) => self.passed -= 1,
            Some(Went::Badly) => drop(self.bad.pop()),
            Some(Went::Not) => self.skipped -= 1,
            None => {}
        }
    }

    /// What its program says itself of how many passed and failed, in a line for both or in one for each.
    fn says(&mut self, of: Option<Runner>, [passed, failed]: [usize; 2]) {
        let had = self.sum.get_or_insert([0, 0]);
        *had = match of {
            Some(_) => [had[0] + passed, had[1] + failed],
            // Some program nobody knows here may say it for parts of them first, and then for all.
            None => [had[0].max(passed), had[1].max(failed)],
        };
        self.of = of;
        self.says_again = true;
    }

    /// Nothing was told of any test.
    fn is_empty(&self) -> bool {
        self.count() + self.skipped == 0 && self.sum.is_none()
    }

    /// How many passed, and which failed. What it sums up itself is the last word once that `is_over`, and before that
    /// from when it has all of them: in some programs how many passed has a line of its own, and how many failed another.
    fn went(&self, is_over: bool) -> (usize, Vec<usize>) {
        let sum = self.sum;
        let sum = sum.filter(|[passed, failed]| is_over || passed + failed >= self.count());
        match sum {
            Some([passed, failed]) if [passed, failed] != [self.passed, self.bad.len()] => {
                let (count, each) = (passed + failed, 2 * failed);
                let among = (0..failed).map(|at| (2 * at + 1) * count / each);
                (passed, among.collect())
            }
            _ => (self.passed, self.bad.clone()),
        }
    }

    /// How many there are, where that is known.
    fn all(&self, is_over: bool) -> Option<usize> {
        if self.sum.is_some() {
            let (passed, bad) = self.went(is_over);
            return Some(passed + bad.len());
        }
        let said = self.said?;
        Some(said.saturating_sub(self.skipped).max(self.count()))
    }
}

/// The tests a command ran so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tested {
    /// Those of the runs before the one it is at, and which programs those were.
    before: Counted,
    ran: Vec<Runner>,
    run: Run,
}

impl Tested {
    /// Before anything was printed, by the program the command names, if any.
    pub fn new(of: Option<Runner>) -> Self {
        let run = Run {
            of,
            ..Run::default()
        };
        Self {
            run,
            ..Self::default()
        }
    }

    /// Takes in the next line.
    pub fn take(&mut self, line: &str) {
        let bare;
        let line = match line.contains('\u{1b}') {
            true => {
                bare = plain(line);
                &bare
            }
            false => line,
        };
        let own = line.trim();
        if own.is_empty() {
            return;
        }
        if let Some((runner, said)) = runners::begins(own) {
            // Deno says so of each file, and sums up all of them as one run.
            let goes_on = runner == Runner::Deno && self.run.sum.is_none();
            if goes_on && self.run.of == Some(runner) && self.run.is_sure {
                let more = said.unwrap_or(0);
                self.run.said = self.run.said.map(|said| said + more);
                return;
            }
            self.begins(runner);
            (self.run.said, self.run.is_sure) = (said, true);
            return;
        }
        let of = self.run.of.filter(|_| self.run.is_sure);
        // What looks like a sum of nobody knows what is none of a program that is known.
        let sum = runners::sums(own, of);
        if let Some((of, sum)) = sum.filter(|(of, _)| of.is_some() || self.run.of.is_none()) {
            return self.run.says(of, sum);
        }
        // Another program may follow on one that is through.
        if self.run.of.is_none() || self.run.sum.is_some() {
            let other = runners::known_by(line, own).filter(|own| Some(*own) != self.run.of);
            if let Some(other) = other {
                self.begins(other);
            }
        }
        if !self.run.says_again {
            self.run.reads(line, own);
        }
    }

    fn begins(&mut self, runner: Runner) {
        let run = Run {
            of: Some(runner),
            ..Run::default()
        };
        let run = std::mem::replace(&mut self.run, run);
        if !run.is_empty() {
            self.ran.extend(run.of);
            let (passed, bad) = run.went(true);
            let places = self.before.count();
            self.before.passed += passed;
            self.before.bad.extend(bad.iter().map(|at| places + at));
        }
    }

    /// Each program of them once, and none where nobody here knows it.
    fn ran(&self) -> Vec<Option<Runner>> {
        let mut all: Vec<Option<Runner>> = Vec::new();
        for of in self.ran.iter().copied().map(Some).chain([self.run.of]) {
            if !all.contains(&of) {
                all.push(of);
            }
        }
        all
    }

    /// With the `line` it is at, of which there may be more.
    pub fn with(&self, line: &str) -> Counted {
        if line.trim().is_empty() {
            return self.counts(false);
        }
        let mut own = self.clone();
        own.take(line);
        own.counts(false)
    }

    /// Over all that was printed.
    pub fn counted(&self) -> Counted {
        self.counts(true)
    }

    fn counts(&self, is_over: bool) -> Counted {
        let places = self.before.count();
        let (passed, bad) = self.run.went(is_over);
        let before = self.before.bad.iter().copied();
        let all = self.run.all(is_over).map(|all| places + all);
        Counted {
            passed: self.before.passed + passed,
            bad: before.chain(bad.iter().map(|at| places + at)).collect(),
            all: all.filter(|all| *all > 0),
        }
    }
}
