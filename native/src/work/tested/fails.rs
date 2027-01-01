//! Which tests failed and why, as far as their program tells: most name them once more at their end, each with what was wrong.
use super::{Runner, runners::is_script};
use std::collections::HashMap;

/// A test that failed.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Test {
    /// Its name behind those of the groups it stands in, the outermost first, as far as its program tells them.
    names: Vec<String>,
    /// Where it is, where that is told apart from its name.
    at: String,
}

/// The tests that failed, each once, with the first words of why.
#[derive(Default)]
struct Named {
    all: Vec<(Test, String)>,
    /// The latest of each.
    known: HashMap<Test, usize>,
}

impl Named {
    fn add(&mut self, names: &[&str], at: &str, why: &str) {
        let mut names: Vec<String> = names.iter().map(|own| own.trim().to_owned()).collect();
        let Some(name) = names.pop() else {
            return;
        };
        names.push(without_time(&name).to_owned());
        if names.last().is_some_and(String::is_empty) {
            return;
        }
        let (test, why) = (
            Test {
                names,
                at: at.trim().to_owned(),
            },
            bare(why),
        );
        match self.known.get(&test).map(|known| &mut self.all[*known].1) {
            Some(known) if known.is_empty() => *known = why.to_owned(),
            Some(known) if known == why || why.is_empty() => {}
            // Or another one of that name, as in another library.
            _ => {
                self.known.insert(test.clone(), self.all.len());
                self.all.push((test, why.to_owned()));
            }
        }
    }

    /// Whether it is known why the one of that name alone failed.
    fn knows_why(&self, name: &str) -> bool {
        let name = without_time(name.trim());
        let mut all = self.all.iter();
        all.any(|(test, why)| !why.is_empty() && test.names == [name])
    }

    /// Each by its own name alone, or with as many of its groups before that as tell it from another of that name.
    fn told(self, between: &str) -> Vec<(String, String)> {
        let of = |test: &Test, count: usize| {
            let names = &test.names;
            names[names.len().saturating_sub(count)..].join(between)
        };
        let mut counts = vec![1; self.all.len()];
        loop {
            let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
            for (at, (test, _)) in self.all.iter().enumerate() {
                by_name.entry(of(test, counts[at])).or_default().push(at);
            }
            let mut goes_on = false;
            for alike in by_name.into_values() {
                let names = |at: usize| &self.all[at].0.names;
                if alike.iter().all(|at| names(*at) == names(alike[0])) {
                    continue;
                }
                for at in alike {
                    if counts[at] < names(at).len() {
                        counts[at] += 1;
                        goes_on = true;
                    }
                }
            }
            if !goes_on {
                break;
            }
        }
        let told = self.all.iter().zip(counts);
        told.map(|((test, why), count)| (of(test, count), why.clone()))
            .collect()
    }
}

/// The name of a test without how long it took: `turns (3.2ms)`, `turns 5ms`.
fn without_time(name: &str) -> &str {
    let is_time = |own: &str| {
        let time = own.trim_start_matches('(').trim_end_matches(')');
        let count = time
            .strip_suffix("ms")
            .or_else(|| time.strip_suffix('s'))
            .map(str::trim_end);
        count.is_some_and(|own| own.parse::<f64>().is_ok())
    };
    let timed = name
        .rsplit_once(" (")
        .filter(|(_, time)| is_time(time))
        .or_else(|| name.rsplit_once(' ').filter(|(_, time)| is_time(time)));
    timed.map_or(name, |(name, _)| name)
}

/// What was wrong, without the word that something was.
fn bare(why: &str) -> &str {
    const SAYS_SO: [&str; 4] = [
        "AssertionError [ERR_ASSERTION]: ",
        "AssertionError: ",
        "Error: ",
        "error: ",
    ];
    let why = why.trim().trim_start_matches(['→', '↳', ' ']);
    let why = SAYS_SO
        .iter()
        .find_map(|own| why.strip_prefix(own))
        .unwrap_or(why);
    why.strip_suffix(" // Object.is equality").unwrap_or(why)
}

fn inward(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The first of `lines` that says something.
fn first<'a>(lines: &[&'a str]) -> &'a str {
    let mut lines = lines.iter().map(|line| line.trim());
    lines.find(|line| !line.is_empty()).unwrap_or_default()
}

/// What was wrong, with what follows where its first line only says what that is.
fn whole(lines: &[&str]) -> String {
    let mut lines = lines.iter().map(|line| line.trim());
    let mut lines = lines.by_ref().filter(|line| !line.is_empty());
    let why = lines.next().unwrap_or_default();
    match lines.next().filter(|_| why.ends_with(':')) {
        Some(more) => format!("{why} {more}"),
        None => why.to_owned(),
    }
}

/// `1) rest` of a list with numbers.
fn numbered(own: &str) -> Option<&str> {
    let (number, rest) = own.split_once(") ")?;
    number.parse::<usize>().is_ok().then(|| rest.trim_start())
}

pub(super) fn fails(text: &str, of: Option<Runner>) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut all = Named::default();
    let between = match of {
        Some(Runner::Vitest) => " > ",
        _ => " › ",
    };
    match of {
        Some(Runner::Rust) => rust(&lines, &mut all),
        Some(Runner::Nextest) => nextest(&lines, &mut all),
        Some(Runner::Vitest) => vitest(&lines, &mut all),
        Some(Runner::Jest) => jest(&lines, &mut all),
        Some(Runner::Mocha) => mocha(&lines, &mut all),
        Some(Runner::Playwright) => playwright(&lines, &mut all),
        Some(Runner::Pytest) => pytest(&lines, &mut all),
        Some(Runner::Go) => go(&lines, &mut all),
        Some(Runner::Node) => node(&lines, &mut all),
        Some(Runner::Deno) => deno(&lines, &mut all),
        None => {}
    }
    if all.all.is_empty() {
        by_marks(&lines, &mut all);
    }
    all.told(between)
}

/// A heading for each that failed, and below it what it printed, its panic last: where that was, and what was wrong.
fn rust(lines: &[&str], all: &mut Named) {
    for (at, line) in lines.iter().enumerate() {
        let own = line.trim();
        let named = own.strip_prefix("test ");
        let named = named.and_then(|own| own.strip_suffix(" ... FAILED"));
        if let Some(name) = named.or_else(|| own.strip_suffix(" --- FAILED")) {
            all.add(&[name], "", "");
        }
        let heads = own.strip_prefix("---- ");
        if let Some(name) = heads.and_then(|own| own.strip_suffix(" stdout ----")) {
            let below = lines[at + 1..].iter();
            let below = below.take_while(|own| !own.starts_with("---- ") && **own != "failures:");
            let below: Vec<&str> = below.copied().collect();
            let panics = below.iter().position(|own| own.contains(" panicked at "));
            all.add(&[name], "", first(&below[panics.map_or(0, |at| at + 1)..]));
        }
    }
}

/// `FAIL [   0.010s] (2/120) crate a::c`.
fn nextest(lines: &[&str], all: &mut Named) {
    for line in lines {
        let failed = line.trim().strip_prefix("FAIL [");
        if let Some((_, name)) = failed.and_then(|own| own.split_once("] ")) {
            let counted = name.strip_prefix('(').and_then(|own| own.split_once(") "));
            all.add(&[counted.map_or(name, |(_, name)| name)], "", "");
        }
    }
}

/// `FAIL  a.test.ts > tide > turns`, several of them above what was wrong with all.
fn vitest(lines: &[&str], all: &mut Named) {
    let mut failed: Vec<&str> = Vec::new();
    for line in lines {
        let own = line.trim();
        if let Some(name) = own.strip_prefix("FAIL ") {
            failed.push(name.split(" [ ").next().unwrap_or(name));
        } else if !own.is_empty() {
            for name in failed.drain(..) {
                all.add(&name.split(" > ").collect::<Vec<_>>(), "", own);
            }
        }
    }
}

/// `● tide › turns`, and below it what was wrong.
fn jest(lines: &[&str], all: &mut Named) {
    for (at, line) in lines.iter().enumerate() {
        let name = line.trim().strip_prefix("● ");
        let name = name.filter(|name| !name.starts_with("Console"));
        if let Some(name) = name {
            let names: Vec<&str> = name.split(" › ").collect();
            all.add(&names, "", first(&lines[at + 1..]));
        }
    }
}

/// Behind `2 failing` a number for each, the groups it stands in and its name below one another, and what was wrong.
fn mocha(lines: &[&str], all: &mut Named) {
    let sums = |line: &&str| line.trim().split(' ').nth(1) == Some("failing");
    let ends = lines.iter().position(sums).unwrap_or(lines.len());
    for at in ends..lines.len() {
        if numbered(lines[at].trim()).is_none() {
            continue;
        }
        let name = lines[at..].iter().position(|line| line.ends_with(':'));
        if let Some(name) = name.map(|name| at + name) {
            let names = lines[at..=name].iter().map(|line| {
                let own = line.trim();
                numbered(own).unwrap_or(own).trim_end_matches(':')
            });
            let why = first(&lines[name + 1..]);
            all.add(&names.collect::<Vec<_>>(), "", why);
        }
    }
}

/// `1) [edge] › a.spec.ts:3:1 › turns ────`, and below it what was wrong. Which of them failed in the end it lists below
/// `1 failed`: the others went well as they were tried again.
fn playwright(lines: &[&str], all: &mut Named) {
    let named = |own: &str| own.trim_end_matches(['─', ' ']).to_owned();
    let sums = |line: &&str| {
        let (count, rest) = line.trim().split_once(' ').unwrap_or_default();
        count.parse::<usize>().is_ok() && rest == "failed"
    };
    let listed = lines.iter().position(sums).map(|at| {
        let below = lines[at + 1..].iter();
        let below = below.take_while(|line| inward(line) > inward(lines[at]));
        below.map(|line| named(line.trim())).collect::<Vec<_>>()
    });
    for (at, line) in lines.iter().enumerate() {
        let name = numbered(line.trim()).map(named);
        let name = name.filter(|name| name.contains(" › "));
        let name = name.filter(|name| listed.as_ref().is_none_or(|all| all.contains(name)));
        if let Some(name) = name {
            let names: Vec<&str> = name.split(" › ").collect();
            all.add(&names, "", first(&lines[at + 1..]));
        }
    }
}

/// `FAILED a.py::turns - assert 1 == 2`.
fn pytest(lines: &[&str], all: &mut Named) {
    for line in lines {
        let own = line.trim();
        let failed = own.strip_prefix("FAILED ");
        if let Some(own) = failed.or_else(|| own.strip_prefix("ERROR ")) {
            let (name, why) = own.split_once(" - ").unwrap_or((own, ""));
            if name.contains(".py") {
                all.add(&[name], "", why);
            }
        }
    }
}

/// `--- FAIL: TestTurns (0.01s)`, and further in what was wrong.
fn go(lines: &[&str], all: &mut Named) {
    for (at, line) in lines.iter().enumerate() {
        if let Some(name) = line.trim().strip_prefix("--- FAIL: ") {
            let below = lines.get(at + 1).copied().unwrap_or_default();
            let says = inward(below) > inward(line) && !below.trim().starts_with("--- ");
            all.add(&[name], "", if says { below } else { "" });
        }
    }
}

/// Behind a line that says so, each with what was wrong. Before that it marks their groups like them.
fn node(lines: &[&str], all: &mut Named) {
    let again = |line: &&str| matches!(line.trim(), "✖ failing tests:" | "Failed tests:");
    let from = lines.iter().rposition(again).map_or(0, |at| at + 1);
    for (at, line) in lines.iter().enumerate().skip(from) {
        if let Some(name) = line.trim().strip_prefix("✖ ") {
            let place = at.checked_sub(1).map(|above| lines[above].trim());
            let place = place.and_then(|own| own.strip_prefix("test at "));
            all.add(&[name], place.unwrap_or_default(), &whole(&lines[at + 1..]));
        }
    }
    if all.all.is_empty() {
        tap(lines, all);
    }
}

/// `not ok 2 - fails`, and below it, further in, what that is and what was wrong.
fn tap(lines: &[&str], all: &mut Named) {
    for (at, line) in lines.iter().enumerate() {
        let named = line.trim().strip_prefix("not ok ");
        let named = named.and_then(|own| own.split_once(" - "));
        // One that is yet to be written is none that failed.
        let Some((_, name)) = named.filter(|(_, name)| !name.contains(" # ")) else {
            continue;
        };
        let below = lines[at + 1..].iter().copied();
        let below = below.take_while(|own| own.trim().is_empty() || inward(own) > inward(line));
        let below: Vec<&str> = below.take_while(|own| own.trim() != "...").collect();
        if below.iter().any(|own| own.trim() == "type: 'suite'") {
            continue;
        }
        let said = |what: &str| {
            let mut own = below.iter().enumerate();
            own.find_map(|(at, own)| Some((at, own.trim().strip_prefix(what)?)))
        };
        let place = said("location: ").map_or("", |(_, place)| place);
        let why = said("error: ").map(|(at, why)| match why.starts_with(['|', '>']) {
            true => whole(&below[at + 1..]),
            false => why.trim_matches(['\'', '"']).to_owned(),
        });
        all.add(&[name], place, &why.unwrap_or_default());
    }
}

/// `turns => ./a_test.ts:3:6`, and below it what was wrong.
fn deno(lines: &[&str], all: &mut Named) {
    for (at, line) in lines.iter().enumerate() {
        let named = line.trim().split_once(" => ");
        if let Some((name, place)) = named.filter(|(_, place)| place.contains(':')) {
            let why = first(&lines[at + 1..]);
            let why = if why.starts_with("error:") { why } else { "" };
            all.add(&[name], place, why);
        }
    }
}

/// As most others mark them, and as the ones above do where what they say at their end is cut off.
fn by_marks(lines: &[&str], all: &mut Named) {
    /// What the line of a test begins with, whichever way that went.
    const TESTS: [&str; 8] = ["✓", "✔", "✗", "✖", "×", "✕", "●", "test "];
    for (at, line) in lines.iter().enumerate() {
        let own = line.trim();
        let marks = ["✗ ", "✖ ", "× ", "✕ ", "FAILED ", "FAIL "];
        let name = marks.iter().find_map(|mark| own.strip_prefix(mark));
        let name = name.filter(|name| !(own.starts_with("FAIL ") && is_script(name)));
        // It may be said once more at its end, in other words.
        let Some(name) = name.filter(|name| !all.knows_why(name)) else {
            continue;
        };
        // Right below it, further in, unless that is another test.
        let below = lines.get(at + 1).copied().unwrap_or_default();
        let is_test = TESTS.iter().any(|mark| below.trim().starts_with(mark));
        let says = inward(below) > inward(line) && !is_test;
        all.add(&[name], "", if says { below } else { "" });
    }
}
