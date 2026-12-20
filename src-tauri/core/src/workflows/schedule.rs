//! When a workflow's schedule starts runs, as src/lib/workflow-schedule.ts has it: every N minutes or
//! hours, daily at a time, or weekly on chosen days, in the time zone the editor saved. Each slot's
//! run has an id derived from the workflow, schedule and time (`model::slot_run_id`), so two
//! computers never start one slot twice, and a slot's time is worked out step by step as the window
//! works it out, days on which the clocks change included.
use super::{
    js,
    model::{zone, Every, Schedule},
};
use jiff::{civil, tz::TimeZone, Timestamp, Zoned};

const DAY: i64 = 24 * 60 * 60 * 1000;

fn shown(at: i64, zone: &TimeZone) -> Option<Zoned> {
    Some(Timestamp::from_millisecond(at).ok()?.to_zoned(zone.clone()))
}
/// A date and time as if it were UTC's.
fn as_utc(date: civil::DateTime) -> Option<i64> {
    js::instant(date, &TimeZone::UTC)
}

/// The instant a wall-clock time names in a time zone (`zonedInstant`).
fn instant(date: civil::Date, hour: i8, minute: i8, zone: &TimeZone) -> Option<i64> {
    let wanted = as_utc(date.at(hour, minute, 0, 0))?;
    let mut guess = wanted;
    // Two corrections settle every offset, daylight saving changes included.
    for _ in 0..3 {
        let seen = shown(guess, zone)?;
        let seen = as_utc(seen.date().at(seen.hour(), seen.minute(), 0, 0))?;
        let next = wanted - (seen - guess);
        if next == guess {
            break;
        }
        guess = next;
    }
    Some(guess)
}

/// Days since 1970-01-01 of a wall-clock date, for every-N-days schedules.
fn day_number(date: civil::Date) -> i64 {
    as_utc(date.at(0, 0, 0, 0)).unwrap_or(0).div_euclid(DAY)
}

/// Whether a daily or weekly schedule runs on a date.
fn runs_on(schedule: &Schedule, date: civil::Date) -> bool {
    let interval = interval(schedule);
    let number = day_number(date);
    if schedule.every == Every::Days {
        return number % interval == 0;
    }
    // 1970-01-01 was a Thursday, so weeks counted this way start on Sunday.
    let weekday = date.weekday().to_sunday_zero_offset() as u8;
    schedule.days.contains(&weekday) && (number + 4).div_euclid(7) % interval == 0
}

fn interval(schedule: &Schedule) -> i64 {
    i64::try_from(schedule.interval.max(1)).unwrap_or(i64::MAX)
}

/// The latest slot at or before `now`, or none when it is before the schedule was set
/// (`latestSlot`).
pub fn latest_slot(schedule: &Schedule, now: i64) -> Option<i64> {
    let since = match schedule.since.as_deref().filter(|since| !since.is_empty()) {
        Some(since) => js::parse_date(since)?,
        None => i64::MIN,
    };
    let slot = match schedule.every {
        Every::Minutes | Every::Hours => {
            let unit = if schedule.every == Every::Minutes {
                60_000
            } else {
                3_600_000
            };
            let period = interval(schedule).saturating_mul(unit);
            now.div_euclid(period) * period
        }
        Every::Days | Every::Weeks => past_slot(schedule, now)?,
    };
    (slot >= since).then_some(slot)
}

/// The latest slot of a daily or weekly schedule: its dates are looked at from today back, so the
/// first whose time has come is the latest.
fn past_slot(schedule: &Schedule, now: i64) -> Option<i64> {
    if schedule.every == Every::Weeks && schedule.days.is_empty() {
        return None;
    }
    let (hour, minute) = schedule.at.split_once(':')?;
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    let zone = zone(&schedule.timezone);
    let span = interval(schedule).saturating_mul(7).saturating_add(1);
    (0..=span)
        .map_while(|back| {
            let date = shown(now.checked_sub(back.checked_mul(DAY)?)?, &zone)?.date();
            Some(
                runs_on(schedule, date)
                    .then(|| instant(date, hour, minute, &zone))
                    .flatten()
                    .filter(|at| *at <= now),
            )
        })
        .flatten()
        .next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule(every: Every, interval: u64, at: &str, days: &[u8], timezone: &str) -> Schedule {
        Schedule {
            id: "s".into(),
            enabled: true,
            every,
            interval,
            at: at.into(),
            days: days.to_vec(),
            timezone: timezone.into(),
            since: None,
        }
    }
    fn latest(schedule: &Schedule, now: &str) -> Option<String> {
        latest_slot(schedule, js::parse_date(now).unwrap()).map(js::iso)
    }

    #[test]
    fn a_schedule_gives_its_latest_slot() {
        let every = schedule(Every::Minutes, 15, "09:00", &[], "UTC");
        assert_eq!(
            latest(&every, "2026-12-20T14:37:20Z").as_deref(),
            Some("2026-12-20T14:30:00.000Z")
        );
        // Daily at 09:00 in São Paulo, three hours behind UTC.
        let daily = schedule(Every::Days, 1, "09:00", &[], "America/Sao_Paulo");
        assert_eq!(
            latest(&daily, "2026-12-20T11:59:00Z").as_deref(),
            Some("2026-12-19T12:00:00.000Z")
        );
        assert_eq!(
            latest(&daily, "2026-12-20T12:00:00Z").as_deref(),
            Some("2026-12-20T12:00:00.000Z")
        );
        // Mondays and Thursdays; 2026-12-20 is a Sunday.
        let weekly = schedule(Every::Weeks, 1, "08:30", &[1, 4], "UTC");
        assert_eq!(
            latest(&weekly, "2026-12-20T14:00:00Z").as_deref(),
            Some("2026-12-17T08:30:00.000Z")
        );
        let none = schedule(Every::Weeks, 1_000_000, "08:30", &[], "UTC");
        assert_eq!(latest(&none, "2026-12-20T14:00:00Z"), None);
    }

    #[test]
    fn no_slot_before_the_schedule_was_set_starts() {
        let mut daily = schedule(Every::Days, 1, "09:00", &[], "UTC");
        daily.since = Some("2026-12-20T09:30:00.000Z".into());
        assert_eq!(latest(&daily, "2026-12-20T10:00:00Z"), None);
        assert_eq!(
            latest(&daily, "2026-12-21T09:00:00Z").as_deref(),
            Some("2026-12-21T09:00:00.000Z")
        );
    }

    #[test]
    fn days_on_which_the_clocks_change_have_the_slot_the_window_gives_them() {
        let slot = |at: &str, zone: &str, now: &str| {
            latest(&schedule(Every::Days, 1, at, &[], zone), now).unwrap_or_default()
        };
        // 02:30 is skipped on 2026-03-08 in New York and on 2026-03-29 in Berlin.
        assert_eq!(
            slot("02:30", "America/New_York", "2026-03-08T12:00:00Z"),
            "2026-03-08T07:30:00.000Z"
        );
        assert_eq!(
            slot("02:30", "Europe/Berlin", "2026-03-29T12:00:00Z"),
            "2026-03-29T00:30:00.000Z"
        );
        // 01:30 and 02:30 show twice when summer time ends.
        assert_eq!(
            slot("01:30", "America/New_York", "2026-11-01T12:00:00Z"),
            "2026-11-01T05:30:00.000Z"
        );
        assert_eq!(
            slot("02:30", "Europe/Berlin", "2026-10-25T12:00:00Z"),
            "2026-10-25T01:30:00.000Z"
        );
    }
}
