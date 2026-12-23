//! The reader's clock, by whose hours, days, weeks and months the report adds amounts up.
use crate::format::Millis;
use chrono::{
    DateTime, Datelike, Days, FixedOffset, Local, Months, NaiveDateTime, TimeZone, Timelike,
};

pub const HOUR: Millis = 3_600_000;

#[cfg(test)]
thread_local! {
    /// Tests that compare with 1.x's answers read the clock in UTC, as those were made.
    pub static UTC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn in_utc() -> bool {
    #[cfg(test)]
    return UTC.get();
    #[cfg(not(test))]
    false
}

/// What the clock shows at `at`.
pub fn shown(at: Millis) -> DateTime<FixedOffset> {
    let moment = DateTime::from_timestamp_millis(at).unwrap_or_default();
    match in_utc() {
        true => moment.fixed_offset(),
        false => moment.with_timezone(&Local).fixed_offset(),
    }
}

/// When the clock shows `wall`, the first time it does; a time it skips is as much later.
fn moment(wall: NaiveDateTime) -> Millis {
    if in_utc() {
        return wall.and_utc().timestamp_millis();
    }
    let at = |wall: &NaiveDateTime| {
        let found = Local.from_local_datetime(wall).earliest();
        found.map(|found| found.timestamp_millis())
    };
    let before = || {
        let earlier = wall - chrono::Duration::hours(1);
        at(&earlier).map(|earlier| earlier + HOUR)
    };
    let found = at(&wall).or_else(before);
    found.unwrap_or_else(|| wall.and_utc().timestamp_millis())
}

/// `wall` that many days later, or earlier below zero.
fn shifted(wall: NaiveDateTime, days: i64) -> NaiveDateTime {
    let by = Days::new(days.unsigned_abs());
    let to = match days < 0 {
        true => wall.checked_sub_days(by),
        false => wall.checked_add_days(by),
    };
    to.unwrap_or(wall)
}

/// When the day began that is `days` after the day of `at`.
pub fn day_start(at: Millis, days: i64) -> Millis {
    let midnight = shown(at).date_naive().and_time(Default::default());
    moment(shifted(midnight, days))
}

/// The same time of day `days` after `at`.
pub fn same_time(at: Millis, days: i64) -> Millis {
    moment(shifted(shown(at).naive_local(), days))
}

pub fn hour_start(at: Millis) -> Millis {
    let clock = shown(at);
    let past = clock.minute() * 60_000 + clock.second() * 1000 + clock.nanosecond() / 1_000_000;
    at - Millis::from(past)
}

/// When the month began that is `months` after the month of `at`.
pub fn month_start(at: Millis, months: u32) -> Millis {
    let day = shown(at).date_naive();
    let first = day.with_day(1).unwrap_or(day);
    let month = first
        .checked_add_months(Months::new(months))
        .unwrap_or(first);
    moment(month.and_time(Default::default()))
}

/// The hour of the day and the day of the week, Monday first.
pub fn place_in_week(at: Millis) -> (usize, usize) {
    let clock = shown(at);
    let weekday = clock.weekday().num_days_from_monday();
    (clock.hour() as usize, weekday as usize)
}

/// Monday's first hour of a week to name days and hours by.
pub fn some_monday() -> Millis {
    let monday = chrono::NaiveDate::from_ymd_opt(2026, 1, 5).unwrap_or_default();
    moment(monday.and_time(Default::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format;

    #[test]
    fn days_weeks_and_months_follow_the_clock() {
        UTC.set(true);
        let at = format::parse("2026-12-22T14:35:10.250Z").unwrap();
        let iso = |at| format::iso(at)[..16].to_owned();
        assert_eq!(iso(day_start(at, 0)), "2026-12-22T00:00");
        assert_eq!(iso(day_start(at, -27)), "2026-11-25T00:00");
        assert_eq!(iso(same_time(at, -7)), "2026-12-15T14:35");
        assert_eq!(iso(hour_start(at)), "2026-12-22T14:00");
        assert_eq!(iso(month_start(at, 0)), "2026-12-01T00:00");
        assert_eq!(iso(month_start(at, 2)), "2027-02-01T00:00");
        assert_eq!(place_in_week(at), (14, 1));
        assert_eq!(place_in_week(some_monday()), (0, 0));
        UTC.set(false);
        let local = day_start(at, 0);
        assert_eq!(local, format::start_of_day(at));
        assert_eq!(place_in_week(local).0, 0);
    }
}
