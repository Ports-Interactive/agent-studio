//! How the share used of a limit compares with even use of it (src/lib/pace.ts), which the bars'
//! arrows, colors and guides tell.
//!
//! A limit longer than a day is shared out by day: its window splits into days that each end at the
//! reset's time of day, each with an equal share of the limit, so a night without use costs nothing.
use super::{
    limits::{self, percentage, soon},
    words::fixed,
};
use crate::{
    format::Millis,
    look::Tokens,
    model::accounts::{LimitWindow, UsageSnapshot},
};
use gpui_kit::Hsla;

const DAY: f64 = 86_400_000.;
const HOUR: f64 = 3_600_000.;
/// How far beside even use a limit shorter than a day still is on track, in points.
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
    pub fn color(self, look: &Tokens) -> Hsla {
        match self {
            Self::Good => look.pace_good,
            Self::Steady => look.pace_steady,
            Self::Watch => look.pace_watch,
            Self::Danger => look.pace_danger,
            Self::Muted => look.pace_muted,
        }
    }

    /// Whether what it tells of needs the user's attention.
    pub fn warns(self) -> bool {
        matches!(self, Self::Watch | Self::Danger)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Below,
    OnTrack,
    Ahead,
    Exhausted,
    Unknown,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Below => "Below pace",
            Self::OnTrack => "On track",
            Self::Ahead => "Ahead of pace",
            Self::Exhausted => "Limit reached",
            Self::Unknown => "Pace unavailable",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Self::Below => Tone::Good,
            Self::OnTrack => Tone::Steady,
            Self::Ahead => Tone::Watch,
            Self::Exhausted => Tone::Danger,
            Self::Unknown => Tone::Muted,
        }
    }

    /// The arrow that tells it.
    pub fn arrow(self) -> &'static str {
        match self {
            Self::Below => "trending-down",
            Self::OnTrack => "move-right",
            Self::Ahead | Self::Exhausted => "trending-up",
            Self::Unknown => "minus",
        }
    }
}

/// Even use of a limit at the time of a reading: anywhere from what the earlier days' shares add
/// up to (`from`) to those shares with today's (`to`), or at the reading itself for a limit
/// shorter than a day, `from` and `to` alike.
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

#[derive(Clone, Debug, PartialEq)]
pub struct Pace {
    pub state: State,
    pub detail: String,
    pub advice: &'static str,
    /// None where the pace is unknown.
    pub guide: Option<Guide>,
    pub budget: Option<Budget>,
}

impl Pace {
    pub fn unknown(detail: impl Into<String>) -> Self {
        Self {
            state: State::Unknown,
            detail: detail.into(),
            advice: "",
            guide: None,
            budget: None,
        }
    }

    /// The share even use reaches, the bars' recommended fill (`expectedPercent`).
    pub fn recommended(&self) -> Option<f64> {
        self.guide.map(|guide| guide.to)
    }

    pub fn tone(&self) -> Tone {
        self.state.tone()
    }

    /// Its hover, which says more than its arrow.
    pub fn describe(&self) -> String {
        format!("{} {}", self.detail, self.advice)
    }
}

/// How a share used compares with even use (`guidePace`). A limit shared out by day is ahead of
/// pace past the shares of the days so far, today's included, and below it short of the earlier
/// days'; a shorter one beyond `MARGIN` points either side. A limit used up is reached.
pub fn against(used: f64, guide: Guide) -> Pace {
    let margin = if guide.daily { 0. } else { MARGIN };
    let (over, under) = (used - guide.to, guide.from - used);
    let past = over > margin + 1e-6;
    let short = under > margin + 1e-6;
    let state = match () {
        () if used >= 100. => State::Exhausted,
        () if past => State::Ahead,
        () if short => State::Below,
        () => State::OnTrack,
    };
    let points = |value: f64| format!("{} percentage points", fixed(value.abs(), 1));
    let detail = match (guide.daily, past, short) {
        (true, true, _) => format!("{} past today's share.", points(over)),
        (true, _, true) => format!("{} of earlier days' shares unused.", points(under)),
        (true, ..) => "Within today's share.".into(),
        (false, true, _) | (false, _, true) => {
            let side = if over > 0. { "above" } else { "below" };
            format!("{} {side} the even-use guide.", points(over))
        }
        (false, ..) => "Within 5 percentage points of the even-use guide.".into(),
    };
    let advice = match (state, guide.daily) {
        (State::Exhausted, _) => "Wait for reset or switch provider.",
        (State::Ahead | State::Unknown, _) => "",
        (State::Below, _) => "Room to spare compared with evenly spread usage.",
        (State::OnTrack, true) => "Stay within a day's share a day to last until reset.",
        (State::OnTrack, false) => "Keep usage close to the guide to last until reset.",
    };
    Pace {
        state,
        detail,
        advice,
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
        return Pace::unknown("A reported usage percentage is needed to compare pace.");
    };
    if standing.failed || limits::is_stale(window, Some(snapshot), now, standing.renewing) {
        return Pace::unknown("Waiting for a current usage reading to compare pace.");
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
    let Some(reset) = reset.filter(known) else {
        return Pace::unknown("A valid reset time and window duration are needed to compare pace.");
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

/// What a bar's hover and value recommend: by the end of today's share for a limit shared out by
/// day (`recommended 57.1% by 21:00`), at the reading for a shorter one.
pub fn recommendation(pace: &Pace, now: Millis) -> String {
    let Some(guide) = pace.guide else {
        return String::new();
    };
    let value = format!("recommended {}", percentage(guide.to));
    match guide.until {
        Some(until) => format!("{value} by {}", soon(until, now)),
        None => value,
    }
}

/// A bar's hover: the share used beside the recommendation, or what keeps it from one
/// (`recommendationTitle`).
pub fn recommendation_title(used: f64, pace: &Pace, now: Millis) -> String {
    let Some(guide) = pace.guide else {
        return pace.detail.clone();
    };
    let when = if guide.daily {
        ""
    } else {
        " at the time of this reading"
    };
    format!(
        "{} used; {}{when}.",
        percentage(used),
        recommendation(pace, now)
    )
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
    fn pace_is_told_around_even_use_with_what_is_left() {
        let states = [
            (30., State::Below),
            (45., State::OnTrack),
            (55., State::OnTrack),
            (56., State::Ahead),
            (100., State::Exhausted),
        ];
        for (used, state) in states {
            assert_eq!(of(&five_hours(used)).state, state, "{used}");
        }
        let ahead = of(&five_hours(70.));
        assert_eq!(ahead.recommended(), Some(50.));
        assert_eq!(ahead.budget.unwrap().unit, "hour");
        near(ahead.budget.unwrap().share, 12.);
        assert_eq!((ahead.tone(), ahead.advice), (Tone::Watch, ""));
    }

    #[test]
    fn a_limit_longer_than_a_day_is_shared_out_by_day() {
        // Halfway through a week: today is the fourth of seven days and ends 12 hours from now,
        // when the shares of four days add up to 57.1%.
        let half = 3.5 * DAY;
        let pace = of(&week(50., half));
        let guide = pace.guide.unwrap();
        assert_eq!(pace.state, State::OnTrack);
        assert_eq!(guide.until, Some(NOW + 12 * 3_600_000));
        near(guide.from, 300. / 7.);
        near(guide.to, 400. / 7.);
        near(pace.budget.unwrap().share, 12.5);
        assert_eq!(pace.detail, "Within today's share.");
        let states = [
            (42.8, State::Below),
            (43., State::OnTrack),
            (57., State::OnTrack),
            (57.2, State::Ahead),
            (100., State::Exhausted),
        ];
        for (used, state) in states {
            assert_eq!(of(&week(used, half)).state, state, "{used}");
        }
        // A night without use costs nothing.
        let later = NOW + 10 * 3_600_000;
        let night = at(&week(57., half), later, later, Standing::default());
        assert_eq!(night.state, State::OnTrack);
        let past = of(&week(60., half)).detail;
        assert_eq!(past, "2.9 percentage points past today's share.");
        // 75% used with less than a day to go is short of the earlier days' shares, and all that
        // is left is today's.
        let last = of(&week(75., 20. * HOUR));
        assert_eq!(last.state, State::Below);
        near(last.recommended().unwrap(), 100.);
        near(last.budget.unwrap().share, 25.);
        assert_eq!(
            last.detail,
            "10.7 percentage points of earlier days' shares unused."
        );
        let first = of(&week(10., 7. * DAY));
        assert_eq!(first.guide.unwrap().from, 0.);
        near(first.budget.unwrap().share, 90. / 7.);
        assert_eq!(of(&week(15., 7. * DAY)).state, State::Ahead);
    }

    #[test]
    fn a_bar_says_what_it_recommends_and_until_when() {
        format::set_locale("en-US");
        let pace = of(&week(50., 3.5 * DAY));
        let until = pace.guide.unwrap().until.unwrap();
        let today = recommendation(&pace, until);
        assert!(today.starts_with("recommended 57.1% by ") && !today.contains(','));
        let days = recommendation(&pace, until - 2 * DAY as Millis);
        assert!(days.contains("day, "), "{days}");
        assert_eq!(
            recommendation_title(70., &of(&five_hours(70.)), NOW),
            "70% used; recommended 50% at the time of this reading."
        );
        let unknown = Pace::unknown("No reading.");
        assert_eq!(recommendation_title(70., &unknown, NOW), "No reading.");
        assert_eq!(recommendation(&unknown, NOW), "");
    }

    #[test]
    fn the_guide_stands_at_the_reading_and_not_at_the_clock() {
        let later = at(&five_hours(70.), NOW, NOW + 120_000, Standing::default());
        near(later.recommended().unwrap(), 50.);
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
    }

    #[test]
    fn a_reading_stands_however_old_while_a_newer_one_is_coming() {
        let window = five_hours(70.);
        let renewing = Standing {
            renewing: true,
            ..Standing::default()
        };
        let later = NOW + 3_600_000;
        assert_eq!(at(&window, NOW, later, renewing).state, State::Ahead);
        // Not past its reset, which a reading from before it cannot tell.
        let past = at(&window, NOW, NOW + 3 * 3_600_000, renewing);
        assert_eq!(past.state, State::Unknown);
    }
}
