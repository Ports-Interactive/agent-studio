//! A Codex reply's own tokens and credits. Codex reports its thread's running totals: each
//! `thread/tokenUsage/updated` names the tokens the thread used so far (`total`, which goes on
//! across replies, parked processes and resumed ones) and those of its last request (`last`), and
//! `account/usage/read` the credits the thread is estimated to have used so far. A reply's own
//! share is how far each moved from where the thread stood when the reply began, where the runner
//! knows that; elsewhere the window counts from the reply before (`replyTokens` in
//! src/lib/spend.ts).
use crate::protocol::OwnTokens;
use serde_json::Value;

/// The share of its window a Codex model's requests may use, which Codex reports as the window
/// (`modelContextWindow`): every model of Codex 0.178's catalog has 95, its default
/// (`effective_context_window_percent`).
const USABLE_PERCENT: u64 = 95;

/// Where Codex compacts its thread by itself: at the chat's own auto-compaction size, never past
/// 90% of the model's window, which is where it compacts when the chat leaves it to Codex
/// (`ModelInfo::auto_compact_token_limit` in Codex 0.178). Codex reports the part of that window
/// its requests may use (`usable`), so the model's window is worked back from it.
pub fn compacts_at(usable: u64, configured: Option<u64>) -> u64 {
    let window = usable.saturating_mul(100).div_ceil(USABLE_PERCENT);
    let most = window.saturating_mul(9) / 10;
    configured.map_or(most, |limit| limit.min(most))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub reasoning: u64,
}

impl Totals {
    /// Counts Codex leaves out are none.
    fn read(value: &Value) -> Self {
        let count = |key: &str| value[key].as_u64().unwrap_or(0);
        Self {
            input: count("inputTokens"),
            cached: count("cachedInputTokens"),
            output: count("outputTokens"),
            reasoning: count("reasoningOutputTokens"),
        }
    }

    fn covers(&self, other: &Self) -> bool {
        self.input >= other.input
            && self.cached >= other.cached
            && self.output >= other.output
            && self.reasoning >= other.reasoning
    }

    fn minus(&self, other: &Self) -> Self {
        Self {
            input: self.input.saturating_sub(other.input),
            cached: self.cached.saturating_sub(other.cached),
            output: self.output.saturating_sub(other.output),
            reasoning: self.reasoning.saturating_sub(other.reasoning),
        }
    }
}

/// Where the reply's thread stood when it began.
#[derive(Debug, Default)]
pub struct TurnTokens {
    /// The thread's total when the process's last reply ended, or nothing on a new thread; none
    /// when the process resumed or forked the thread, whose totals it has not seen.
    before: Option<Totals>,
    /// Where the reply began, settled by its first report: `Some(None)` when that could not tell.
    base: Option<Option<Totals>>,
}

impl TurnTokens {
    /// `before` is the total the process last saw of the thread it serves again, if it does.
    pub fn new(before: Option<Totals>) -> Self {
        Self { before, base: None }
    }

    /// A thread Codex just started has used nothing.
    pub fn new_thread(&mut self) {
        self.before = Some(Totals::default());
    }

    /// A report of the reply's turn (`tokenUsage`): the thread's total, and the reply's own
    /// counts where it is known where the reply began. The first report settles that: the total
    /// the process last saw while this one still covers it; nothing when this total is its last
    /// request alone, the thread's counts having started again with it, as they do after some
    /// resumes; otherwise unknown, since a turn's first report can repeat the report before it,
    /// last request included, and a resumed thread's reply then counts from the reply before.
    pub fn report(&mut self, usage: &Value) -> Option<(Totals, Option<OwnTokens>)> {
        usage["total"]["inputTokens"].as_u64()?;
        let total = Totals::read(&usage["total"]);
        let last = Totals::read(&usage["last"]);
        let before = self.before;
        let base = *self.base.get_or_insert_with(|| {
            before
                .filter(|before| total.covers(before))
                .or_else(|| (total == last).then(Totals::default))
        });
        let own = base.map(|base| {
            let own = total.minus(&base);
            OwnTokens {
                input: own.input,
                output: own.output,
                cached_input: own.cached,
                reasoning_output: own.reasoning,
            }
        });
        Some((total, own))
    }
}

/// The credits a reply used: how far the thread's estimate moved since the process's last reply
/// read it, or since the thread began.
pub fn reply_credits(before: Option<f64>, now: Option<f64>) -> Option<f64> {
    let (before, now) = (before?, now?);
    // Both are whole micros; a thread's estimate never goes down.
    (now >= before).then(|| ((now - before) * 1_000_000.).round() / 1_000_000.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(total: (u64, u64, u64, u64), last: (u64, u64, u64, u64)) -> Value {
        let counts = |(input, cached, output, reasoning): (u64, u64, u64, u64)| json!({"inputTokens":input,"cachedInputTokens":cached,"outputTokens":output,"reasoningOutputTokens":reasoning});
        json!({"total":counts(total),"last":counts(last)})
    }

    fn own(tokens: &mut TurnTokens, usage: &Value) -> Option<(u64, u64, u64, u64)> {
        let (_, own) = tokens.report(usage).unwrap();
        own.map(|own| {
            (
                own.input,
                own.cached_input,
                own.output,
                own.reasoning_output,
            )
        })
    }

    const BEFORE: Totals = Totals {
        input: 10_000,
        cached: 8_000,
        output: 400,
        reasoning: 100,
    };

    #[test]
    fn codex_compacts_at_the_chats_size_never_past_ninety_percent_of_the_window() {
        // A 272K model, whose requests may use 95% of it, compacts at 244.8K by itself.
        assert_eq!(compacts_at(258_400, None), 244_800);
        assert_eq!(compacts_at(258_400, Some(150_000)), 150_000);
        assert_eq!(compacts_at(258_400, Some(300_000)), 244_800);
        // A 500K one at 450K.
        assert_eq!(compacts_at(475_000, None), 450_000);
        // A window that 95% does not divide evenly rounds as Codex's own did.
        assert_eq!(compacts_at(950, None), 900);
        assert_eq!(compacts_at(951, None), 901);
    }

    #[test]
    fn a_new_thread_counts_from_nothing() {
        let mut tokens = TurnTokens::new(None);
        tokens.new_thread();
        assert_eq!(
            own(&mut tokens, &report((900, 100, 50, 20), (500, 0, 30, 10))),
            Some((900, 100, 50, 20))
        );
    }

    #[test]
    fn a_parked_thread_counts_from_where_its_last_reply_left_it() {
        let mut tokens = TurnTokens::new(Some(BEFORE));
        assert_eq!(
            own(
                &mut tokens,
                &report((13_000, 10_000, 450, 110), (2_500, 1_900, 40, 8))
            ),
            Some((3_000, 2_000, 50, 10))
        );
        // Later reports of the same turn count from the same place.
        let (total, own_counts) = tokens
            .report(&report((16_000, 12_500, 500, 120), (3_000, 2_500, 50, 10)))
            .unwrap();
        let own_counts = own_counts.unwrap();
        assert_eq!((own_counts.input, own_counts.output), (6_000, 100));
        assert_eq!(total.input, 16_000);
    }

    #[test]
    fn a_report_repeating_the_one_before_adds_nothing() {
        // Codex can begin a turn by repeating its last report, last request included.
        let mut tokens = TurnTokens::new(Some(BEFORE));
        assert_eq!(
            own(
                &mut tokens,
                &report((10_000, 8_000, 400, 100), (2_000, 1_500, 30, 5))
            ),
            Some((0, 0, 0, 0))
        );
        assert_eq!(
            own(
                &mut tokens,
                &report((12_000, 9_500, 440, 110), (2_000, 1_500, 40, 10))
            ),
            Some((2_000, 1_500, 40, 10))
        );
    }

    #[test]
    fn a_resumed_thread_leaves_its_counts_to_the_reply_before() {
        // A fresh process cannot tell a turn's first request from a repeated report, so its reply
        // keeps the thread's totals alone; the process knows them for its next reply.
        let mut tokens = TurnTokens::new(None);
        let usage = report((50_000, 40_000, 900, 300), (6_000, 5_000, 80, 20));
        assert_eq!(own(&mut tokens, &usage), None);
        let (total, own_counts) = tokens
            .report(&report((57_000, 46_000, 950, 310), (7_000, 6_000, 50, 10)))
            .unwrap();
        assert!(own_counts.is_none());
        let mut next = TurnTokens::new(Some(total));
        assert_eq!(
            own(
                &mut next,
                &report((60_000, 48_000, 980, 315), (3_000, 2_000, 30, 5))
            ),
            Some((3_000, 2_000, 30, 5))
        );
    }

    #[test]
    fn counts_that_started_again_count_from_nothing() {
        // After some resumes a thread's totals start again with the turn's first request, below
        // what the process last saw or above it.
        let mut parked = TurnTokens::new(Some(BEFORE));
        assert_eq!(
            own(
                &mut parked,
                &report((4_000, 1_000, 100, 0), (4_000, 1_000, 100, 0))
            ),
            Some((4_000, 1_000, 100, 0))
        );
        let mut resumed = TurnTokens::new(None);
        assert_eq!(
            own(
                &mut resumed,
                &report((23_070, 21_248, 316, 0), (23_070, 21_248, 316, 0))
            ),
            Some((23_070, 21_248, 316, 0))
        );
        assert_eq!(
            own(
                &mut resumed,
                &report((50_000, 45_000, 500, 0), (26_930, 23_752, 184, 0))
            ),
            Some((50_000, 45_000, 500, 0))
        );
    }

    #[test]
    fn reports_without_totals_count_nothing() {
        let mut tokens = TurnTokens::new(None);
        assert!(tokens.report(&json!({"last":{"inputTokens":5}})).is_none());
    }

    #[test]
    fn reply_credits_are_the_change_of_the_threads_estimate() {
        assert_eq!(reply_credits(Some(0.0), Some(1.25)), Some(1.25));
        assert_eq!(reply_credits(Some(1.25), Some(1.75)), Some(0.5));
        assert_eq!(reply_credits(Some(0.1), Some(0.3)), Some(0.2));
        assert_eq!(reply_credits(None, Some(1.25)), None);
        assert_eq!(reply_credits(Some(1.0), None), None);
        assert_eq!(reply_credits(Some(2.0), Some(1.0)), None);
    }
}
