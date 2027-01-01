//! How the share used of a limit compares with what is expected of it by now (src/lib/pace.ts), were it
//! used evenly: whether it is over that or under, by how much, and in which words.
//!
//! A limit longer than a day is shared out by day: its window splits into days that each end at the
//! reset's time of day, each with an equal share of the limit, so a night without use costs nothing.
use super::limits;
use crate::{
    format::Millis,
    kit,
    model::accounts::{LimitWindow, UsageSnapshot},
};
const DAY: f64 = 86_400_000.;
const HOUR: f64 = 3_600_000.;
/// How far beside what is expected a limit shorter than a day still is on pace, in points.
const MARGIN: f64 = 5.;

/// What color tells of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Steady,
    Watch,
    Danger,
    Muted,
}

impl Tone {
    /// Whether what it tells of needs the user's attention.
    pub fn warns(self) -> bool {
        matches!(self, Self::Watch | Self::Danger)
    }

    /// As the window's own bars have it.
    pub fn shown(self) -> kit::Tone {
        match self {
            Self::Good => kit::Tone::Good,
            Self::Steady => kit::Tone::Even,
            Self::Watch => kit::Tone::Warn,
            Self::Danger => kit::Tone::Bad,
            Self::Muted => kit::Tone::Plain,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Under,
    OnPace,
    Over,
    UsedUp,
    Unknown,
}

impl State {
    pub fn tone(self) -> Tone {
        match self {
            Self::Under => Tone::Good,
            Self::OnPace => Tone::Steady,
            Self::Over => Tone::Watch,
            Self::UsedUp => Tone::Danger,
            Self::Unknown => Tone::Muted,
        }
    }
}

/// What is expected of a limit at the time of a reading: anywhere from what the earlier days' shares
/// add up to (`from`) to those shares with today's (`to`), or the time that is gone at the reading
/// for a limit shorter than a day, `from` and `to` alike.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guide {
    /// The limit is shared out by day, being longer than one.
    pub daily: bool,
    pub from: f64,
    pub to: f64,
    /// When today's share ends.
    pub until: Option<Millis>,
}

/// What is left of a limit for each day until its reset, today's included, or for each hour of one
/// shorter than a day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub share: f64,
    pub unit: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub state: State,
    /// None where the pace is unknown.
    pub guide: Option<Guide>,
    pub budget: Option<Budget>,
}

impl Pace {
    pub const UNKNOWN: Self = Self {
        state: State::Unknown,
        guide: None,
        budget: None,
    };
    /// Of a limit with nothing left, where nobody can tell what is expected of it.
    const USED_UP: Self = Self {
        state: State::UsedUp,
        ..Self::UNKNOWN
    };

    /// The share expected to be used: by the end of today's share for a limit shared out by day, by
    /// the reading for a shorter one (`expectedPercent`).
    pub fn expected(&self) -> Option<f64> {
        self.guide.map(|guide| guide.to)
    }

    pub fn tone(&self) -> Tone {
        self.state.tone()
    }

    /// How far `used` is off what is expected by now, in the words that stand beside a bar: `6%
    /// over`, `23% under`, `on pace` or `used up`, and nothing where no pace is known (`paceWords`).
    pub fn words(&self, used: f64) -> Option<String> {
        let off = |expected: f64| (whole(used) - expected.round()).abs().max(1.);
        match (self.state, self.expected()) {
            (State::UsedUp, _) => Some("used up".into()),
            (State::Unknown, _) | (_, None) => None,
            (State::OnPace, _) => Some("on pace".into()),
            (State::Over, Some(expected)) => Some(format!("{}% over", off(expected))),
            (State::Under, Some(expected)) => Some(format!("{}% under", off(expected))),
        }
    }

    /// The same where it stands by itself: `6% over pace` (`paceSentence`).
    pub fn sentence(&self, used: f64) -> Option<String> {
        let words = self.words(used)?;
        Some(match self.state {
            State::Over | State::Under => format!("{words} pace"),
            _ => words,
        })
    }

    /// By when so much is expected: the end of today's share of a week, now for a limit of hours.
    pub fn by_when(&self, now: Millis) -> String {
        match self.guide.and_then(|guide| guide.until) {
            Some(until) => format!("by {}", limits::at(until, now)),
            None => "by now".into(),
        }
    }
}

/// A share of a limit as it is read: a whole number, and 100 only once all of it is used
/// (`wholeShare`).
pub fn whole(share: f64) -> f64 {
    match share < 100. {
        true => share.round().min(99.),
        false => share.round(),
    }
}

/// How a share used compares with what is expected (`guidePace`). A limit shared out by day is over
/// past the shares of the days so far, today's included, and under short of the earlier days', by the
/// whole numbers one reads: 29% used where 29% is expected is neither. A shorter one is so beyond
/// `MARGIN` points either side. A limit with nothing left is used up.
pub fn against(used: f64, guide: Guide) -> Pace {
    let (over, under) = match guide.daily {
        true => (
            used.round() > guide.to.round(),
            used.round() < guide.from.round(),
        ),
        false => (
            used - guide.to > MARGIN + 1e-6,
            guide.from - used > MARGIN + 1e-6,
        ),
    };
    let state = match () {
        () if used >= 100. => State::UsedUp,
        () if over => State::Over,
        () if under => State::Under,
        () => State::OnPace,
    };
    Pace {
        state,
        guide: Some(guide),
        budget: None,
    }
}

/// How much is known of a reading, beside what it says.
#[derive(Clone, Copy, Debug, Default)]
pub struct Standing {
    /// It could not be refreshed.
    pub failed: bool,
    /// A newer reading of its account is under way or can be had, until which it stands as it was
    /// read.
    pub renewing: bool,
}

/// A limit's pace at its reading (`quotaPace`). One that could not be refreshed has none, nor one
/// more than three minutes old unless a newer one is coming.
pub fn pace(
    window: &LimitWindow,
    snapshot: Option<&UsageSnapshot>,
    now: Millis,
    standing: Standing,
) -> Pace {
    let used = window.used_percent.filter(|used| used.is_finite());
    let (Some(snapshot), Some(used)) = (snapshot, used) else {
        return Pace::UNKNOWN;
    };
    if standing.failed || limits::is_stale(window, Some(snapshot), now, standing.renewing) {
        return Pace::UNKNOWN;
    }
    let now = now as f64;
    let duration = window.window_minutes.unwrap_or(0.) * 60_000.;
    let read = limits::read_at(window, snapshot);
    let reset = limits::reset_time(&window.resets_at).map(|at| at as f64);
    let known = |reset: &f64| {
        duration.is_finite()
            && duration > 0.
            && read.is_finite()
            && read <= now + 60_000.
            && read >= reset - duration
            && read < *reset
            && now < *reset
            && used >= 0.
    };
    // Nothing left until its reset is used up, also where nobody can tell what is expected.
    let spent = used >= 100. && reset.is_none_or(|reset| now < reset);
    let Some(reset) = reset.filter(known) else {
        return if spent { Pace::USED_UP } else { Pace::UNKNOWN };
    };
    // The time budget goes with the reading and not with the ticking clock: an unchanged reading
    // must not slowly look more favorable.
    let start = reset - duration;
    let share = |time: f64| (time - start) / duration * 100.;
    let left = (100. - used).max(0.);
    let (guide, budget) = if duration > DAY {
        let days = days_until(reset, read);
        let until = reset - (days - 1.) * DAY;
        let guide = Guide {
            daily: true,
            from: share(start.max(until - DAY)),
            to: share(until),
            until: Some(until as Millis),
        };
        let budget = Budget {
            share: left / days,
            unit: "day",
        };
        (guide, budget)
    } else {
        let guide = Guide {
            from: share(read),
            to: share(read),
            ..Guide::default()
        };
        let budget = Budget {
            share: left / ((reset - read) / HOUR),
            unit: "hour",
        };
        (guide, budget)
    };
    Pace {
        budget: Some(budget),
        ..against(used, guide)
    }
}

/// The days from `time` until `reset`, the one under way included, each ending at the reset's time
/// of day (`daysUntil`).
pub fn days_until(reset: f64, time: f64) -> f64 {
    ((reset - time) / DAY).ceil().max(1.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        format,
        model::Provider,
        usage::testing::{limit, reading},
    };
    use serde_json::{Value, json};

    /// 2026-09-08T12:00:00Z.
    const NOW: Millis = 1_788_868_800_000;

    fn seconds(at: f64) -> Value {
        json!(at / 1000.)
    }

    fn five_hours(used: f64) -> LimitWindow {
        let reset = seconds(NOW as f64 + 2.5 * HOUR);
        limit("5h", "5-hour", Some(used), reset, 300., None)
    }

    fn week(used: f64, resets_in: f64) -> LimitWindow {
        let reset = seconds(NOW as f64 + resets_in);
        limit("week", "Weekly", Some(used), reset, 10_080., None)
    }

    fn at(window: &LimitWindow, read: Millis, now: Millis, standing: Standing) -> Pace {
        let snapshot = reading(Provider::Claude, read as f64 / 1000., vec![window.clone()]);
        pace(window, Some(&snapshot), now, standing)
    }

    fn of(window: &LimitWindow) -> Pace {
        at(window, NOW, NOW, Standing::default())
    }

    fn near(one: f64, other: f64) {
        assert!((one - other).abs() < 1e-8, "{one} beside {other}");
    }

    #[test]
    fn what_is_used_is_told_beside_what_is_expected_with_what_is_left() {
        let states = [
            (30., State::Under, "20% under"),
            (45., State::OnPace, "on pace"),
            (55., State::OnPace, "on pace"),
            (56., State::Over, "6% over"),
            (100., State::UsedUp, "used up"),
        ];
        for (used, state, words) in states {
            let pace = of(&five_hours(used));
            assert_eq!(pace.state, state, "{used}");
            assert_eq!(pace.words(used).as_deref(), Some(words), "{used}");
        }
        let over = of(&five_hours(70.));
        assert_eq!(over.expected(), Some(50.));
        assert_eq!(over.budget.unwrap().unit, "hour");
        near(over.budget.unwrap().share, 12.);
        assert_eq!(over.tone(), Tone::Watch);
    }

    #[test]
    fn a_limit_longer_than_a_day_is_shared_out_by_day() {
        // Halfway through a week: today is the fourth of seven days and ends 12 hours from now,
        // when the shares of four days add up to 57.1%.
        let half = 3.5 * DAY;
        let pace = of(&week(50., half));
        let guide = pace.guide.unwrap();
        assert_eq!(pace.state, State::OnPace);
        assert_eq!(guide.until, Some(NOW + 12 * 3_600_000));
        near(guide.from, 300. / 7.);
        near(guide.to, 400. / 7.);
        near(pace.budget.unwrap().share, 12.5);
        // By the whole numbers one reads.
        let states = [
            (42.4, State::Under),
            (42.8, State::OnPace),
            (43., State::OnPace),
            (57., State::OnPace),
            (57.4, State::OnPace),
            (58., State::Over),
            (100., State::UsedUp),
        ];
        for (used, state) in states {
            assert_eq!(of(&week(used, half)).state, state, "{used}");
        }
        // A night without use costs nothing.
        let later = NOW + 10 * 3_600_000;
        let night = at(&week(57., half), later, later, Standing::default());
        assert_eq!(night.state, State::OnPace);
        let past = of(&week(60., half)).sentence(60.);
        assert_eq!(past.as_deref(), Some("3% over pace"));
        // 75% used with less than a day to go is short of the earlier days' shares, and all that
        // is left is today's.
        let last = of(&week(75., 20. * HOUR));
        assert_eq!(last.state, State::Under);
        near(last.expected().unwrap(), 100.);
        near(last.budget.unwrap().share, 25.);
        assert_eq!(last.words(75.).as_deref(), Some("25% under"));
        let first = of(&week(10., 7. * DAY));
        assert_eq!(first.guide.unwrap().from, 0.);
        near(first.budget.unwrap().share, 90. / 7.);
        assert_eq!(of(&week(15., 7. * DAY)).state, State::Over);
    }

    /// A seventh of a week is no whole number, and a provider reports whole ones.
    #[test]
    fn two_numbers_that_read_alike_are_never_over_or_under_one_another() {
        for left in 1..=7 {
            for used in 0..100 {
                let used = f64::from(used);
                let pace = of(&week(used, (f64::from(left) - 0.5) * DAY));
                let guide = pace.guide.unwrap();
                let (from, to) = (guide.from.round(), guide.to.round());
                let (state, words) = match () {
                    () if used > to => (State::Over, format!("{}% over", used - to)),
                    () if used < from => (State::Under, format!("{}% under", to - used)),
                    () => (State::OnPace, "on pace".to_owned()),
                };
                assert_eq!(pace.state, state, "{used} with {left} days left");
                assert_eq!(pace.words(used), Some(words), "{used} with {left} left");
            }
        }
        assert_eq!([99.4, 99.7, 100., 0.4].map(whole), [99., 99., 100., 0.]);
    }

    #[test]
    fn so_much_is_expected_by_the_end_of_today_s_share_or_by_now() {
        format::set_locale("en-US");
        let pace = of(&week(50., 3.5 * DAY));
        let until = pace.guide.unwrap().until.unwrap();
        let today = pace.by_when(until);
        assert!(today.starts_with("by ") && today.len() == 8, "{today}");
        let days = pace.by_when(until - 2 * DAY as Millis);
        assert!(days.len() == 12 && days.contains(':'), "{days}");
        assert_eq!(of(&five_hours(70.)).by_when(NOW), "by now");
        assert_eq!(Pace::UNKNOWN.words(70.), None);
    }

    #[test]
    fn the_guide_stands_at_the_reading_and_not_at_the_clock() {
        let later = at(&five_hours(70.), NOW, NOW + 120_000, Standing::default());
        near(later.expected().unwrap(), 50.);
    }

    #[test]
    fn nothing_is_said_of_a_missing_stale_failed_or_impossible_reading() {
        let window = five_hours(70.);
        let failed = Standing {
            failed: true,
            renewing: true,
        };
        let unknown = [
            pace(&window, None, NOW, Standing::default()),
            at(&window, NOW, NOW, failed),
            at(&window, NOW, NOW + 180_001, Standing::default()),
            at(&window, NOW + 120_000, NOW, Standing::default()),
        ];
        for pace in unknown {
            assert_eq!(pace.state, State::Unknown);
        }
        let changed: [fn(&mut LimitWindow); 7] = [
            |window| window.used_percent = None,
            |window| window.used_percent = Some(f64::NAN),
            |window| window.resets_at = Value::Null,
            |window| window.resets_at = json!("invalid"),
            |window| window.resets_at = seconds(NOW as f64),
            |window| window.window_minutes = None,
            |window| window.resets_at = seconds(NOW as f64 + 6. * HOUR),
        ];
        for change in changed {
            let mut window = window.clone();
            change(&mut window);
            assert_eq!(of(&window).state, State::Unknown, "{window:?}");
        }
        // Nothing left is used up, whatever is known of its reset.
        let mut spent = five_hours(100.);
        spent.resets_at = Value::Null;
        assert_eq!(of(&spent).words(100.).as_deref(), Some("used up"));
        let old = at(&spent, NOW, NOW + 180_001, Standing::default());
        assert_eq!(old.words(100.), None);
        // Once its reset is due, a reading taken since that still has it tells nothing.
        spent.resets_at = seconds(NOW as f64 - 10_000.);
        let due = at(&spent, NOW - 5_000, NOW, Standing::default());
        assert_eq!(due.state, State::Unknown);
    }

    #[test]
    fn a_reading_stands_however_old_while_a_newer_one_is_coming() {
        let window = five_hours(70.);
        let renewing = Standing {
            renewing: true,
            ..Standing::default()
        };
        let later = NOW + 3_600_000;
        assert_eq!(at(&window, NOW, later, renewing).state, State::Over);
        // Not past its reset, which a reading from before it cannot tell.
        let past = at(&window, NOW, NOW + 3 * 3_600_000, renewing);
        assert_eq!(past.state, State::Unknown);
    }
}
