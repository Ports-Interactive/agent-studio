//! What a reading of an account says of its limits (src/lib/usage.ts): which of them show and in
//! which place, how much of each was used, when it resets and how old that is.
use crate::{
    format::{self, Look, Millis},
    model::{
        Provider,
        accounts::{LimitWindow, UsageSnapshot},
    },
};
use gpui_kit::SharedString;
use serde_json::Value;

/// How old a reading may be before it is only what it was, in milliseconds.
const OLD: Millis = 180_000;
const DAY: Millis = 86_400_000;

/// The kinds of limit the bars show, in the order they show in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    FiveHour,
    Weekly,
    FableWeekly,
}

impl Slot {
    pub const ALL: [Self; 3] = [Self::FiveHour, Self::Weekly, Self::FableWeekly];

    /// What 1.x keeps it as.
    pub fn id(self) -> &'static str {
        match self {
            Self::FiveHour => "five-hour",
            Self::Weekly => "weekly",
            Self::FableWeekly => "fable-weekly",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::FiveHour => "5-hour",
            Self::Weekly => "Weekly",
            Self::FableWeekly => "Fable weekly",
        }
    }

    fn minutes(self) -> f64 {
        match self {
            Self::FiveHour => 300.,
            _ => 10_080.,
        }
    }

    /// Whether `window` is as long as the limits of this kind usually are.
    pub fn is_usual(self, window: &LimitWindow) -> bool {
        window.window_minutes == Some(self.minutes())
    }

    /// The kind of limit a window `visible_limits` answered is (`limitSlot`).
    pub fn of(window: &LimitWindow) -> Self {
        if window.window_minutes.is_some_and(is_of_hours) {
            Self::FiveHour
        } else if is_scoped_to(window, "fable") {
            Self::FableWeekly
        } else {
            Self::Weekly
        }
    }
}

/// Whether a limit of so many minutes is one of hours, rather than one of days.
fn is_of_hours(minutes: f64) -> bool {
    minutes <= 24. * 60.
}

/// The model a limit is of alone, if it is.
fn scope(window: &LimitWindow) -> Option<&str> {
    window.model.as_deref().filter(|model| !model.is_empty())
}

fn is_scoped_to(window: &LimitWindow, model: &str) -> bool {
    scope(window).is_some_and(|scope| scope.eq_ignore_ascii_case(model))
}

fn names(text: &str, word: &str) -> bool {
    text.to_lowercase().contains(word)
}

/// Whether a chat runs Fable, by its model or by the one its account's CLI runs by default.
fn is_fable(provider: Provider, model: &str, snapshot: Option<&UsageSnapshot>) -> bool {
    let default = snapshot.and_then(|snapshot| snapshot.context.as_ref());
    let runs = match model {
        "" => default.map_or("", |context| &context.model),
        model => model,
    };
    provider == Provider::Claude && names(runs, "fable")
}

/// Whether a reading reports a limit, with the share of it used.
fn is_reported(window: &LimitWindow) -> bool {
    window.used_percent.is_some()
}

/// Which limits show for a chat, and why.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shows<'a> {
    pub provider: Provider,
    /// The chat's model, or none for an account by itself.
    pub model: &'a str,
    /// A first reading of the account is under way or due.
    pub checking: bool,
    /// The kinds of limit the account showed after its last reading on this device.
    pub expected: Option<&'a [Slot]>,
}

/// The limits a chat's usage bars show (`visibleLimits`): its account's 5-hour and weekly limits,
/// and Fable weekly for a Fable model, each only as the account's reading reports it. An account
/// without one of the first two shows its limit of another length in that one's place, by its own
/// name: that of a Codex account without a subscription is of 30 days, and it is all there is. Only
/// while a first reading is under way, and none the account has lists all its limits, do the limits
/// it may have wait in their places, unmeasured.
pub fn visible_limits(snapshot: Option<&UsageSnapshot>, shows: Shows) -> Vec<LimitWindow> {
    let provider = shows.provider;
    let all = snapshot.map_or(&[][..], |snapshot| &snapshot.windows);
    let mut windows: Vec<&LimitWindow> = all.iter().collect();
    if provider == Provider::Codex {
        let of_spark = |window: &&LimitWindow| {
            let scoped = scope(window).is_some_and(|scope| names(scope, "spark"));
            scoped && names(shows.model, "spark")
        };
        let scoped: Vec<_> = windows.iter().copied().filter(of_spark).collect();
        windows = match scoped.is_empty() {
            true => windows
                .into_iter()
                .filter(|window| window.bucket == "codex")
                .collect(),
            false => scoped,
        };
    }
    let expects = |slot: Slot| shows.expected.is_some_and(|slots| slots.contains(&slot));
    let default = snapshot.and_then(|snapshot| snapshot.context.as_ref());
    let unnamed = default.is_none_or(|context| context.model.is_empty());
    let fable = is_fable(provider, shows.model, snapshot)
        || (provider == Provider::Claude
            && shows.model.is_empty()
            && unnamed
            && expects(Slot::FableWeekly));
    let waits = shows.checking && snapshot.is_none_or(|snapshot| snapshot.partial);
    let shown = Slot::ALL.into_iter().filter_map(|slot| {
        if slot == Slot::FableWeekly && !fable {
            return None;
        }
        let mut own = windows.iter().copied().filter(|window| {
            is_reported(window)
                && match slot {
                    Slot::FableWeekly => is_scoped_to(window, "fable"),
                    _ => scope(window).is_none() || provider == Provider::Codex,
                }
        });
        // One of hours stands for one of hours, and one of days for one of days.
        let of_hours = is_of_hours(slot.minutes());
        let alike =
            |own: f64| slot != Slot::FableWeekly && own > 0. && is_of_hours(own) == of_hours;
        let usual = own.clone().find(|window| slot.is_usual(window));
        let window = usual.or_else(|| own.find(|own| own.window_minutes.is_some_and(alike)));
        if let Some(window) = window {
            return Some(window.clone());
        }
        let expected = shows.expected.is_none() || expects(slot);
        (waits && expected).then(|| waiting(slot, provider))
    });
    shown.collect()
}

/// A limit whose share is not known yet, in its place.
fn waiting(slot: Slot, provider: Provider) -> LimitWindow {
    LimitWindow {
        id: slot.id().into(),
        label: slot.label().into(),
        window_minutes: Some(slot.minutes()),
        model: (slot == Slot::FableWeekly).then(|| "fable".into()),
        bucket: provider.id().into(),
        ..LimitWindow::default()
    }
}

/// The limits an account shows by itself (`accountLimits`): those of its bars, then every other its
/// reading reports, named by its model.
pub fn account_limits(
    snapshot: Option<&UsageSnapshot>,
    provider: Provider,
    checking: bool,
) -> Vec<LimitWindow> {
    let mut limits = visible_limits(
        snapshot,
        Shows {
            provider,
            checking,
            ..Shows::default()
        },
    );
    let shown: Vec<SharedString> = limits.iter().map(|window| window.id.clone()).collect();
    let windows = snapshot.map_or(&[][..], |snapshot| &snapshot.windows);
    let others = windows
        .iter()
        .filter(|window| is_reported(window) && !shown.contains(&window.id));
    limits.extend(others.map(|window| {
        let label = match scope(window) {
            Some(model) if !names(&window.label, &model.to_lowercase()) => {
                format!("{model} · {}", window.label).into()
            }
            _ => window.label.clone(),
        };
        LimitWindow {
            label,
            ..window.clone()
        }
    }));
    limits
}

/// When a limit resets: seconds since 1970, or a date (`resetTime`).
pub fn reset_time(value: &Value) -> Option<Millis> {
    let at = match value {
        Value::Number(seconds) => seconds.as_f64()? * 1000.,
        Value::String(date) => format::parse(date)? as f64,
        _ => return None,
    };
    (at.is_finite() && at > 0.).then_some(at as Millis)
}

/// A share of a limit, `12.5%`.
pub fn percentage(share: f64) -> String {
    format!("{}%", format::english(share, 1))
}

fn same_day(one: Millis, other: Millis) -> bool {
    format::start_of_day(one) == format::start_of_day(other)
}

/// How many days two midnights so far apart are: a day has 23 or 25 hours where the clocks change.
fn days_apart(midnights: Millis) -> Millis {
    (midnights.abs() + DAY / 2) / DAY
}

/// A moment in a few letters: its time today, its weekday too within the week, else its day (`soon`).
pub fn at(at: Millis, now: Millis) -> String {
    let clock = format::time(at, Look::Time24);
    match days_apart(format::start_of_day(at) - format::start_of_day(now)) {
        0 => clock,
        1..7 => format!("{} {clock}", format::time(at, Look::ShortWeekday)),
        _ => format::time(at, Look::MonthDay),
    }
}

/// When a limit resets, in words (`resetLabel`).
pub fn reset_label(resets_at: &Value, now: Millis) -> String {
    match reset_time(resets_at) {
        None => "Reset time not reported".into(),
        Some(at) if at <= now => "Reset due · awaiting update".into(),
        Some(then) => format!("Resets {}", at(then, now)),
    }
}

/// When a limit was read, in milliseconds.
pub fn read_at(window: &LimitWindow, snapshot: &UsageSnapshot) -> f64 {
    window.checked_at.unwrap_or(snapshot.checked_at) * 1000.
}

/// Whether a reading of a limit is only what it was (`isStale`): the limit reset since, or it is
/// more than three minutes old. One whose account is being read again or can be (`renewing`)
/// stands, however old, until the newer one arrives.
pub fn is_stale(
    window: &LimitWindow,
    snapshot: Option<&UsageSnapshot>,
    now: Millis,
    renewing: bool,
) -> bool {
    let Some(snapshot) = snapshot else {
        return false;
    };
    let read = read_at(window, snapshot);
    let reset = reset_time(&window.resets_at);
    (!renewing && now as f64 - read > OLD as f64)
        || reset.is_some_and(|reset| now >= reset && read < reset as f64)
}

/// When a reading was taken: its time today, else its weekday within the week, else its date
/// (`checkedLabel`).
pub fn checked_label(checked_at: f64, now: Millis) -> String {
    let at = (checked_at * 1000.) as Millis;
    let time = format::time(at, Look::Time2);
    if same_day(at, now) {
        return format!("Checked {time}");
    }
    let day = if now - at < 6 * DAY {
        Look::Weekday
    } else {
        Look::MonthDay
    };
    format!("Checked {}, {time}", format::time(at, day))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::testing::{limit, reading};
    use serde_json::json;

    fn labels(windows: &[LimitWindow]) -> Vec<(&str, Option<f64>)> {
        windows
            .iter()
            .map(|window| (window.label.as_ref(), window.used_percent))
            .collect()
    }

    fn claude() -> UsageSnapshot {
        reading(
            Provider::Claude,
            1000.,
            vec![
                limit("5h", "5-hour", Some(0.), json!(2000), 300., None),
                limit("week", "Weekly", Some(31.), json!(9000), 10_080., None),
                limit(
                    "fable",
                    "Fable weekly",
                    Some(62.),
                    json!(9000),
                    10_080.,
                    Some("fable"),
                ),
            ],
        )
    }

    fn of(provider: Provider, model: &str) -> Shows<'_> {
        Shows {
            provider,
            model,
            ..Shows::default()
        }
    }

    #[test]
    fn an_account_shows_what_it_reports_with_model_scopes_apart() {
        let shown = account_limits(Some(&claude()), Provider::Claude, false);
        let all = [
            ("5-hour", Some(0.)),
            ("Weekly", Some(31.)),
            ("Fable weekly", Some(62.)),
        ];
        assert_eq!(labels(&shown), all);
        assert!(account_limits(None, Provider::Codex, false).is_empty());
        let waiting = account_limits(None, Provider::Codex, true);
        assert_eq!(labels(&waiting), [("5-hour", None), ("Weekly", None)]);
        let codex = |bucket: &str, model: Option<&str>, used| LimitWindow {
            bucket: bucket.to_owned().into(),
            ..limit(bucket, "5-hour", Some(used), json!(2000), 300., model)
        };
        let windows = vec![codex("codex", None, 0.), codex("spark", Some("Spark"), 99.)];
        let snapshot = reading(Provider::Codex, 1000., windows);
        let shown = account_limits(Some(&snapshot), Provider::Codex, false);
        assert_eq!(
            labels(&shown),
            [("5-hour", Some(0.)), ("Spark · 5-hour", Some(99.))]
        );
        let spark = visible_limits(Some(&snapshot), of(Provider::Codex, "gpt-5.3-codex-spark"));
        assert_eq!(labels(&spark), [("5-hour", Some(99.))]);
    }

    #[test]
    fn fable_weekly_shows_for_fable_alone_and_for_a_default_that_is_fable() {
        let mut snapshot = claude();
        let count = |snapshot: &UsageSnapshot, provider, model| {
            visible_limits(Some(snapshot), of(provider, model)).len()
        };
        assert_eq!(count(&snapshot, Provider::Claude, "sonnet"), 2);
        assert_eq!(count(&snapshot, Provider::Claude, "fable"), 3);
        assert_eq!(count(&snapshot, Provider::Gemini, "fable"), 2);
        assert_eq!(count(&snapshot, Provider::Claude, ""), 2);
        snapshot.context = Some(crate::model::accounts::UsageContext {
            model: "claude-fable-5-1".into(),
            tokens: 1e6,
            source: "CLI".into(),
        });
        assert_eq!(count(&snapshot, Provider::Claude, ""), 3);
    }

    #[test]
    fn a_limit_a_reading_leaves_out_or_names_without_a_share_is_not_shown() {
        let mut snapshot = claude();
        snapshot.windows.remove(0);
        let sonnet = of(Provider::Claude, "sonnet");
        assert_eq!(
            labels(&visible_limits(Some(&snapshot), sonnet)),
            [("Weekly", Some(31.))]
        );
        // A later reading under way keeps to the limits the last one reported.
        let checking = Shows {
            checking: true,
            ..sonnet
        };
        assert_eq!(visible_limits(Some(&snapshot), checking).len(), 1);
        snapshot.windows[0].used_percent = None;
        assert!(visible_limits(Some(&snapshot), sonnet).is_empty());
        snapshot.windows.clear();
        assert!(account_limits(Some(&snapshot), Provider::Claude, true).is_empty());
    }

    #[test]
    fn a_limit_of_another_length_stands_in_the_place_of_the_usual_one() {
        let long = |label: &str, minutes: Option<f64>| LimitWindow {
            bucket: "codex".into(),
            window_minutes: minutes,
            ..limit(label, label, Some(4.), json!(9000), 0., None)
        };
        let shown = |windows: &[&LimitWindow]| {
            let windows = windows.iter().map(|window| (*window).clone()).collect();
            let read = reading(Provider::Codex, 1000., windows);
            let shown = visible_limits(Some(&read), of(Provider::Codex, "gpt-6-codex"));
            let named = shown
                .iter()
                .map(|own| (own.label.to_string(), Slot::of(own)));
            named.collect::<Vec<_>>()
        };
        let is = |label: &str, slot| (label.to_owned(), slot);
        // An account without a subscription, whose 30 days are all it has.
        let month = long("30-day", Some(43_200.));
        assert_eq!(shown(&[&month]), [is("30-day", Slot::Weekly)]);
        let (short, week) = (long("3-hour", Some(180.)), long("Weekly", Some(10_080.)));
        assert_eq!(
            shown(&[&short, &month, &week]),
            [is("3-hour", Slot::FiveHour), is("Weekly", Slot::Weekly)]
        );
        // One whose length nobody told stands for neither.
        let (untold, none) = (long("Usage window", None), long("0-minute", Some(0.)));
        assert_eq!(
            shown(&[&untold, &none, &short]),
            [is("3-hour", Slot::FiveHour)]
        );
    }

    #[test]
    fn limits_wait_only_for_a_first_reading_in_the_places_the_last_one_filled() {
        let checking = Shows {
            checking: true,
            ..of(Provider::Claude, "sonnet")
        };
        // A live update alone names only the limit it concerns.
        let mut live = claude();
        live.partial = true;
        live.windows.truncate(1);
        assert_eq!(
            labels(&visible_limits(Some(&live), checking)),
            [("5-hour", Some(0.)), ("Weekly", None)]
        );
        assert_eq!(
            visible_limits(Some(&live), of(Provider::Claude, "sonnet")).len(),
            1
        );
        let last = [Slot::Weekly, Slot::FableWeekly];
        let account = |provider, checking| Shows {
            provider,
            checking,
            expected: Some(&last),
            ..Shows::default()
        };
        assert_eq!(
            labels(&visible_limits(None, account(Provider::Claude, true))),
            [("Weekly", None), ("Fable weekly", None)]
        );
        assert_eq!(
            labels(&visible_limits(None, account(Provider::Codex, true))),
            [("Weekly", None)]
        );
        assert!(visible_limits(None, account(Provider::Claude, false)).is_empty());
        // Fable weekly stays while no reading says which model the CLI runs by default.
        let shown = visible_limits(Some(&claude()), account(Provider::Claude, false));
        assert_eq!(shown.len(), 3);
        let slots: Vec<Slot> = shown.iter().map(Slot::of).collect();
        assert_eq!(slots, Slot::ALL);
    }

    #[test]
    fn resets_and_readings_are_named_by_their_time_or_their_day() {
        format::set_locale("en-US");
        let now = format::start_of_day(format::now()) + 12 * 3_600_000;
        let at = |hours: i64| json!((now + hours * 3_600_000) as f64 / 1000.);
        assert_eq!(reset_label(&at(2), now), "Resets 14:00");
        let days = reset_label(&at(48), now);
        assert!(days.ends_with(" 12:00") && !days.contains("day"), "{days}");
        // One of a month is further off than a weekday tells.
        assert!(!reset_label(&at(24 * 12), now).contains(':'));
        assert_eq!(
            reset_label(&Value::from("not a date"), now),
            "Reset time not reported"
        );
        assert_eq!(reset_label(&at(-1), now), "Reset due · awaiting update");
        let apart = [0, 23, 24, 25, 7 * 24 - 1].map(|hours| days_apart(hours * 3_600_000));
        assert_eq!(apart, [0, 1, 1, 1, 7], "also where the clocks change");
        let read = |hours: i64| {
            checked_label((now - hours * 3_600_000) as f64 / 1000., now).replace('\u{202f}', " ")
        };
        assert_eq!(read(1), "Checked 11:00 AM");
        assert!(read(48).ends_with("day, 12:00 PM"));
        assert!(read(24 * 9).starts_with("Checked "));
    }

    #[test]
    fn a_moment_is_told_as_near_as_it_is() {
        format::set_locale("en-US");
        let now = format::start_of_day(1_797_951_600_000) + 10 * 3_600_000;
        let hours = |count: i64| now + count * 3_600_000;
        assert_eq!(at(hours(5), now), "15:00");
        assert!(at(hours(48), now).ends_with(" 10:00"));
        assert!(!at(hours(24 * 12), now).contains(':'));
    }

    #[test]
    fn a_reading_grows_old_unless_a_newer_one_is_coming() {
        let snapshot = claude();
        let window = &snapshot.windows[1];
        let stale = |now, renewing| is_stale(window, Some(&snapshot), now, renewing);
        assert!(!stale(1_180_000, false));
        assert!(stale(1_180_001, false));
        assert!(!stale(1_180_001, true));
        // Its limit reset since.
        assert!(stale(9_000_000, true));
        assert!(!is_stale(window, None, 9_000_000, false));
    }
}
