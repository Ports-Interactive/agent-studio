//! How many tokens a text takes of a model's context, told from its letters alone.
//!
//! Claude Code counts the instruction files of a session itself (`get_context_usage`), which is no
//! measure for hundreds of files nobody loaded. A quarter of the characters, by which such sizes are
//! often told, is a third too little for the models of 2026: over 308 of the user's own rules,
//! memories and skills, Claude Code counted 34% more than that (2.1.358, the same for Opus 5.6, Fable
//! 5.2 and Haiku 5.5). What each word, long word, digit, mark and line adds was fitted to its counts:
//! half of those texts, which the fit had not seen, come out within 3% of theirs, 95 of 100 within 9%,
//! and all together within 0.1%.
use super::kinds::Agent;

const WORD: f64 = 1.152;
/// Each letter of a word past its sixth.
const LONGER: f64 = 0.666;
const DIGIT: f64 = 1.058;
const MARK: f64 = 1.316;
const LINE: f64 = 1.948;
/// A letter or a sign beyond ASCII.
const OTHER: f64 = 0.543;
const SHORT: usize = 6;

/// About how many tokens Claude's models read `text` as.
fn for_claude(text: &str) -> f64 {
    let (mut sum, mut run) = (0., 0);
    let mut lower = false;
    let ends = |run: &mut usize| {
        let length = std::mem::take(run);
        match length {
            0 => 0.,
            _ => WORD + LONGER * length.saturating_sub(SHORT) as f64,
        }
    };
    for c in text.chars() {
        if c.is_ascii_alphabetic() {
            // `camelCase` is two words.
            if c.is_ascii_uppercase() && lower {
                sum += ends(&mut run);
            }
            run += 1;
            lower = c.is_ascii_lowercase();
            continue;
        }
        sum += ends(&mut run);
        lower = false;
        sum += match c {
            '0'..='9' => DIGIT,
            '\n' => LINE,
            ' ' | '\r' | '\t' => 0.,
            _ if c.is_ascii() => MARK,
            _ => OTHER,
        };
    }
    sum + ends(&mut run)
}

/// About how many tokens `text` takes for the models of `agent`. OpenAI's take about four characters a
/// token, as Codex counts its own files.
pub fn tokens(text: &str, agent: Agent) -> u64 {
    let count = match agent {
        Agent::Claude => for_claude(text),
        Agent::Codex => text.chars().count() as f64 / 4.,
    };
    count.round() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_takes_what_claude_code_counts_for_it() {
        // What Claude Code 2.1.358 counted for these.
        let instructions = "# Probe\n\nThe word of the day is plum. ".repeat(20);
        let rule = "# Always\n\nA rule without paths. ".repeat(20);
        for (text, counted) in [(instructions, 288.), (rule, 228.)] {
            let told = tokens(&text, Agent::Claude) as f64;
            assert!((told / counted - 1.).abs() < 0.15, "{told} for {counted}");
        }
        assert_eq!(tokens("", Agent::Claude), 0);
        assert_eq!(tokens("a", Agent::Claude), 1);
        assert_eq!(tokens(&"four".repeat(10), Agent::Codex), 10);
        // A word in two languages, a path and a number each take more than one.
        assert!(tokens("getContextUsage", Agent::Claude) > tokens("context", Agent::Claude));
    }
}
