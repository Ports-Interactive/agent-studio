//! A Codex reply's own tokens and credits. Codex reports its thread's running totals: each
//! `thread/tokenUsage/updated` names the tokens the thread used so far (`total`, which goes on
//! across replies, parked processes and resumed ones) and those of its last request (`last`), and
//! `account/usage/read` the credits the thread is estimated to have used so far. A reply's own
//! share is how far each moved from where the thread stood when the reply began.
use crate::protocol::OwnTokens;
use serde_json::Value;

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
    /// The thread's total when the process's last reply ended, or none on a new thread.
    before: Option<Totals>,
    base: Option<Totals>,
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

    /// The reply's own counts from a report of its turn (`tokenUsage`), and the thread's total.
    /// The first report sets where the thread stood: the total the process last saw when this
    /// one still covers it, else this total less its last request, which is the reply's first.
    pub fn own(&mut self, usage: &Value) -> Option<(OwnTokens, Totals)> {
        usage["total"]["inputTokens"].as_u64()?;
        let total = Totals::read(&usage["total"]);
        let base = *self.base.get_or_insert_with(|| {
            self.before
                .filter(|before| total.covers(before))
                .unwrap_or_else(|| total.minus(&Totals::read(&usage["last"])))
        });
        let own = total.minus(&base);
        Some((
            OwnTokens {
                input: own.input,
                output: own.output,
                cached_input: own.cached,
                reasoning_output: own.reasoning,
            },
            total,
        ))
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

    fn own(tokens: &mut TurnTokens, usage: &Value) -> (u64, u64, u64, u64) {
        let (own, _) = tokens.own(usage).unwrap();
        (
            own.input,
            own.cached_input,
            own.output,
            own.reasoning_output,
        )
    }

    #[test]
    fn a_new_thread_counts_from_nothing() {
        let mut tokens = TurnTokens::new(None);
        tokens.new_thread();
        assert_eq!(
            own(&mut tokens, &report((900, 100, 50, 20), (500, 0, 30, 10))),
            (900, 100, 50, 20)
        );
    }

    #[test]
    fn a_parked_thread_counts_from_where_its_last_reply_left_it() {
        let before = Totals {
            input: 10_000,
            cached: 8_000,
            output: 400,
            reasoning: 100,
        };
        let mut tokens = TurnTokens::new(Some(before));
        assert_eq!(
            own(
                &mut tokens,
                &report((13_000, 10_000, 450, 110), (2_500, 1_900, 40, 8))
            ),
            (3_000, 2_000, 50, 10)
        );
        // Later reports of the same turn count from the same place.
        let (own_counts, total) = tokens
            .own(&report((16_000, 12_500, 500, 120), (3_000, 2_500, 50, 10)))
            .unwrap();
        assert_eq!((own_counts.input, own_counts.output), (6_000, 100));
        assert_eq!(total.input, 16_000);
    }

    #[test]
    fn a_resumed_thread_counts_from_its_first_report() {
        // A fresh process knows nothing of the thread: its first report's last request is the
        // reply's first, so the total before it is where the thread stood.
        let mut tokens = TurnTokens::new(None);
        assert_eq!(
            own(
                &mut tokens,
                &report((50_000, 40_000, 900, 300), (6_000, 5_000, 80, 20))
            ),
            (6_000, 5_000, 80, 20)
        );
        assert_eq!(
            own(
                &mut tokens,
                &report((57_000, 46_000, 950, 310), (7_000, 6_000, 50, 10))
            ),
            (13_000, 11_000, 130, 30)
        );
    }

    #[test]
    fn a_thread_whose_totals_went_back_counts_from_its_first_report() {
        // A rewound thread forked at an earlier reply has less than the process last saw.
        let before = Totals {
            input: 90_000,
            cached: 0,
            output: 2_000,
            reasoning: 0,
        };
        let mut tokens = TurnTokens::new(Some(before));
        assert_eq!(
            own(
                &mut tokens,
                &report((60_000, 0, 1_500, 0), (4_000, 0, 100, 0))
            ),
            (4_000, 0, 100, 0)
        );
    }

    #[test]
    fn reports_without_totals_count_nothing() {
        let mut tokens = TurnTokens::new(None);
        assert!(tokens.own(&json!({"last":{"inputTokens":5}})).is_none());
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
