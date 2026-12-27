//! What became of a text, in the lines a diff shows: a memory a command changed left no edit of its
//! own to show.
use crate::protocol::file_changes::Hunk;

/// How many lines stand around a change.
const AROUND: usize = 3;
/// How many lines may go and come for the ones in common to be looked for, which takes four times the
/// square of that in bytes. What differs in more is told as one text in place of another: a
/// memory of fifteen hundred lines rewritten whole.
const LOOKED: usize = 3_000;
const NO_BREAK: &str = "\\ No newline at end of file";

/// A text's lines, each with whether a line break ends it.
fn lines(text: &str) -> Vec<(&str, bool)> {
    text.split_inclusive('\n')
        .map(|line| match line.strip_suffix('\n') {
            Some(line) => (line.strip_suffix('\r').unwrap_or(line), true),
            None => (line, false),
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Same,
    Less,
    More,
}

/// The steps from the lines `a` to the lines `b`: what goes stands before what comes.
fn steps<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Step> {
    let same = |(a, b): &(&T, &T)| a == b;
    let head = a.iter().zip(b).take_while(same).count();
    let (a, b) = (&a[head..], &b[head..]);
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(same).count();
    let (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
    let mut steps = vec![Step::Same; head];
    match fewest(a, b) {
        Some(between) => steps.extend(between),
        None => {
            steps.extend(a.iter().map(|_| Step::Less));
            steps.extend(b.iter().map(|_| Step::More));
        }
    }
    steps.extend(std::iter::repeat_n(Step::Same, tail));
    // Between two lines that stay either may come first.
    for changed in steps.split_mut(|step| *step == Step::Same) {
        let less = changed.iter().filter(|step| **step == Step::Less).count();
        changed[..less].fill(Step::Less);
        changed[less..].fill(Step::More);
    }
    steps
}

/// The fewest steps from `a` to `b` (Myers, An O(ND) Difference Algorithm, 1986), none where they are
/// more than are looked for. A large text that changed in a few places takes as little as a small
/// one.
fn fewest<T: PartialEq>(a: &[T], b: &[T]) -> Option<Vec<Step>> {
    let most = (a.len() + b.len()).min(LOOKED);
    // How far into `a` one comes on each diagonal, from `-most` on, and what that was before each
    // round: the diagonals that round reached.
    let mut far = vec![0usize; 2 * most + 3];
    let on = |diagonal: isize| (diagonal + most as isize + 1) as usize;
    let mut rounds: Vec<Vec<u32>> = Vec::new();
    // Whether one comes to a diagonal from the one above, by a line of `b`.
    let comes = |far: &dyn Fn(isize) -> usize, diagonal: isize, round: isize| {
        diagonal == -round || diagonal != round && far(diagonal - 1) < far(diagonal + 1)
    };
    for round in 0..=most as isize {
        let reached = &far[on(-round)..=on(round)];
        rounds.push(reached.iter().map(|at| *at as u32).collect());
        for diagonal in (-round..=round).step_by(2) {
            let mut i = match comes(&|own| far[on(own)], diagonal, round) {
                true => far[on(diagonal + 1)],
                false => far[on(diagonal - 1)] + 1,
            };
            if round == 0 {
                i = 0;
            }
            let mut j = (i as isize - diagonal) as usize;
            while i < a.len() && j < b.len() && a[i] == b[j] {
                (i, j) = (i + 1, j + 1);
            }
            far[on(diagonal)] = i;
            if i >= a.len() && j >= b.len() {
                return Some(back(&rounds, a.len(), b.len()));
            }
        }
    }
    None
}

/// The way back through what each round reached, as the steps there.
fn back(rounds: &[Vec<u32>], mut i: usize, mut j: usize) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for (round, reached) in rounds.iter().enumerate().skip(1).rev() {
        let round = round as isize;
        let far = |diagonal: isize| reached[(diagonal + round) as usize] as usize;
        let diagonal = i as isize - j as isize;
        let came = diagonal == -round || diagonal != round && far(diagonal - 1) < far(diagonal + 1);
        let before = if came { diagonal + 1 } else { diagonal - 1 };
        let from = far(before);
        // Where that one step ended, all the way from there is alike.
        let start = if came { from } else { from + 1 };
        steps.extend(std::iter::repeat_n(Step::Same, i - start));
        steps.push(if came { Step::More } else { Step::Less });
        i = from;
        j = (from as isize - before) as usize;
    }
    steps.extend(std::iter::repeat_n(Step::Same, i.min(j)));
    steps.reverse();
    steps
}

/// The changes that make `after` of `before`, with the lines around each. None where they are alike.
pub fn hunks(before: &str, after: &str) -> Vec<Hunk> {
    let (old, new) = (lines(before), lines(after));
    let steps = steps(&old, &new);
    // The stretches of steps that show: each change with the lines around it, joined where they touch.
    let mut shown: Vec<(usize, usize)> = Vec::new();
    for (at, _) in steps
        .iter()
        .enumerate()
        .filter(|(_, step)| **step != Step::Same)
    {
        let (from, to) = (
            at.saturating_sub(AROUND),
            (at + 1 + AROUND).min(steps.len()),
        );
        match shown.last_mut().filter(|(_, end)| from <= *end) {
            Some((_, end)) => *end = to,
            None => shown.push((from, to)),
        }
    }
    let mut hunks = Vec::with_capacity(shown.len());
    let (mut i, mut j, mut at) = (0, 0, 0);
    for (from, to) in shown {
        // What lies between two of them is alike.
        (i, j) = (i + from - at, j + from - at);
        let mut hunk = Hunk {
            old_start: i as u64 + 1,
            old_lines: 0,
            new_start: j as u64 + 1,
            new_lines: 0,
            lines: vec![],
        };
        for step in &steps[from..to] {
            let (sign, (text, ended)) = match step {
                Step::Same => (' ', new[j]),
                Step::Less => ('-', old[i]),
                Step::More => ('+', new[j]),
            };
            hunk.lines.push(format!("{sign}{text}"));
            if !ended {
                hunk.lines.push(NO_BREAK.into());
            }
            if *step != Step::More {
                i += 1;
                hunk.old_lines += 1;
            }
            if *step != Step::Less {
                j += 1;
                hunk.new_lines += 1;
            }
        }
        // A side without lines begins at the line before it, as a diff has it.
        if hunk.old_lines == 0 {
            hunk.old_start -= 1;
        }
        if hunk.new_lines == 0 {
            hunk.new_start -= 1;
        }
        at = to;
        hunks.push(hunk);
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `before` becomes by its hunks, each checked against the text it is of.
    fn applied(before: &str, hunks: &[Hunk]) -> String {
        let old = lines(before);
        let mut text = String::new();
        let mut at = 0;
        let mut put = |line: &str, ended: bool| {
            text.push_str(line);
            if ended {
                text.push('\n');
            }
        };
        for hunk in hunks {
            let from = match hunk.old_lines {
                0 => hunk.old_start as usize,
                _ => hunk.old_start as usize - 1,
            };
            for (line, ended) in &old[at..from] {
                put(line, *ended);
            }
            at = from;
            let mut counts = (0, 0);
            for (place, line) in hunk.lines.iter().enumerate() {
                if line == NO_BREAK {
                    continue;
                }
                let ended = hunk
                    .lines
                    .get(place + 1)
                    .is_none_or(|next| next != NO_BREAK);
                let (sign, own) = line.split_at(1);
                if sign != "+" {
                    assert_eq!(old[at].0, own);
                    at += 1;
                    counts.0 += 1;
                }
                if sign != "-" {
                    put(own, ended);
                    counts.1 += 1;
                }
            }
            assert_eq!(counts, (hunk.old_lines, hunk.new_lines));
        }
        for (line, ended) in &old[at..] {
            put(line, *ended);
        }
        text
    }

    #[test]
    fn a_change_shows_with_the_lines_around_it() {
        let before = (1..=20).map(|n| format!("{n}\n")).collect::<String>();
        let after = before.replace("10\n", "ten\nand a half\n");
        let hunks = hunks(&before, &after);
        assert_eq!(hunks.len(), 1);
        let hunk = &hunks[0];
        assert_eq!((hunk.old_start, hunk.old_lines), (7, 7));
        assert_eq!((hunk.new_start, hunk.new_lines), (7, 8));
        assert_eq!(
            hunk.lines,
            [
                " 7",
                " 8",
                " 9",
                "-10",
                "+ten",
                "+and a half",
                " 11",
                " 12",
                " 13"
            ]
        );
    }

    #[test]
    fn what_came_and_what_went_whole() {
        let came = &hunks("", "a\nb")[0];
        assert_eq!((came.old_start, came.old_lines), (0, 0));
        assert_eq!((came.new_start, came.new_lines), (1, 2));
        assert_eq!(came.lines, ["+a", "+b", NO_BREAK]);
        let went = &hunks("a\n", "")[0];
        assert_eq!((went.new_start, went.new_lines), (0, 0));
        assert_eq!(went.lines, ["-a"]);
        assert!(hunks("a\nb\n", "a\nb\n").is_empty());
        // Windows ends its lines otherwise, which is no change of what they say.
        assert!(hunks("a\r\nb\r\n", "a\nb\n").is_empty());
    }

    #[test]
    fn a_few_lines_of_a_long_text() {
        let text = |first: &str, last: &str| {
            let between: String = (0..20_000).map(|at| format!("line {at}\n")).collect();
            format!("{first}\n{between}{last}\n")
        };
        let (before, after) = (text("a", "b"), text("c", "d"));
        let told = hunks(&before, &after);
        let lines: Vec<_> = told.iter().map(|hunk| hunk.lines.len()).collect();
        assert_eq!(lines, [5, 5]);
        assert_eq!(applied(&before, &told), after);
        // More than are looked for: one text in place of another.
        let text =
            |sign: &str| -> String { (0..LOOKED).map(|at| format!("{sign}{at}\n")).collect() };
        let (before, after) = (
            text("a") + "same\n" + &text("b"),
            text("c") + "same\n" + &text("d"),
        );
        let told = hunks(&before, &after);
        assert_eq!((told.len(), told[0].old_lines), (1, 2 * LOOKED as u64 + 1));
        assert_eq!(applied(&before, &told), after);
    }

    /// How many lines two texts have in common at most, by the table of all their beginnings.
    fn common(a: &[(&str, bool)], b: &[(&str, bool)]) -> usize {
        let mut row = vec![0; b.len() + 1];
        for own in a {
            let mut before = 0;
            for (at, other) in b.iter().enumerate() {
                let above = row[at + 1];
                row[at + 1] = if own == other {
                    before + 1
                } else {
                    above.max(row[at])
                };
                before = above;
            }
        }
        row[b.len()]
    }

    #[test]
    fn any_two_texts_are_made_of_each_other() {
        let mut seed = 7u64;
        let mut next = |below: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        for _ in 0..3000 {
            let text = |next: &mut dyn FnMut(u64) -> u64| {
                let lines = next(12);
                let mut text: String = (0..lines).map(|_| format!("{}\n", next(5))).collect();
                if next(3) == 0 {
                    text.pop();
                }
                text
            };
            let (before, after) = (text(&mut next), text(&mut next));
            let told = hunks(&before, &after);
            assert_eq!(applied(&before, &told), after, "{before:?} {told:?}");
            // By as few lines as can be.
            let (old, new) = (lines(&before), lines(&after));
            let changed = steps(&old, &new);
            let changed = changed.iter().filter(|step| **step != Step::Same);
            let fewest = old.len() + new.len() - 2 * common(&old, &new);
            assert_eq!(changed.count(), fewest, "{before:?} {after:?}");
        }
    }
}
