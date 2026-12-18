//! Schedule intervals are anchored at the Unix epoch. Calendar schedules use the saved IANA
//! zone, not elapsed 24-hour periods, so daylight saving changes preserve local wall time.
use crate::{
    Schedule, SummarySchedule, derived_id,
    hours::{local_clock, minutes_of},
};
use jiff::{
    Timestamp,
    civil::{Date, DateTime},
    tz::TimeZone,
};

pub fn parse_time(input: &str) -> Option<u64> {
    let text = input.trim();
    let when = if let Ok(t) = text.parse::<Timestamp>() {
        t
    } else if let Ok(t) = text.parse::<DateTime>() {
        t.to_zoned(TimeZone::system()).ok()?.timestamp()
    } else {
        text.parse::<Date>()
            .ok()?
            .at(0, 0, 0, 0)
            .to_zoned(TimeZone::UTC)
            .ok()?
            .timestamp()
    };
    when.as_millisecond().try_into().ok()
}
pub fn until_time(input: &str, now: u64) -> Option<u64> {
    let s = input.trim();
    if let Some((h, m)) = s.split_once(':')
        && (1..=2).contains(&h.len())
        && m.len() == 2
        && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
    {
        let h = h.parse::<i8>().ok()?;
        let m = m.parse::<i8>().ok()?;
        if h >= 24 || m >= 60 {
            return None;
        }
        let zone = TimeZone::system();
        let now = Timestamp::from_millisecond(now.try_into().ok()?)
            .ok()?
            .to_zoned(zone.clone());
        let t = now.date().at(h, m, 0, 0).to_zoned(zone.clone()).ok()?;
        let selected = if t <= now {
            now.date()
                .tomorrow()
                .ok()?
                .at(h, m, 0, 0)
                .to_zoned(zone)
                .ok()?
        } else {
            t
        };
        return selected.timestamp().as_millisecond().try_into().ok();
    }
    parse_time(s)
}
pub fn clock(at: u64) -> String {
    let Some(t) = i64::try_from(at)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
    else {
        return String::new();
    };
    let local = t.to_zoned(TimeZone::system());
    format!("{:02}:{:02}", local.hour(), local.minute())
}

impl From<&SummarySchedule> for Schedule {
    fn from(summary: &SummarySchedule) -> Self {
        Self {
            id: summary.id.clone(),
            enabled: true,
            every: summary.every.clone(),
            interval: summary.interval,
            at: summary.at.clone(),
            days: summary.days.clone(),
            timezone: summary.timezone.clone(),
            since: summary.since.clone(),
        }
    }
}

const DAY: i64 = 86_400;
fn date_at(day: i64, minutes: u16, zone: &TimeZone) -> Option<u64> {
    let d = Timestamp::from_second(day.checked_mul(DAY)?)
        .ok()?
        .to_zoned(TimeZone::UTC)
        .date();
    let clock = d
        .at((minutes / 60) as i8, (minutes % 60) as i8, 0, 0)
        .to_zoned(zone.clone())
        .ok()?;
    clock.timestamp().as_millisecond().try_into().ok()
}
fn slot(schedule: &Schedule, now: u64, next: bool) -> Option<u64> {
    let interval = schedule.interval.max(1);
    match schedule.every.as_str() {
        "minutes" | "hours" => {
            let period = interval.checked_mul(if schedule.every == "minutes" {
                60_000
            } else {
                3_600_000
            })?;
            return ((now / period) + u64::from(next)).checked_mul(period);
        }
        "days" | "weeks" => {}
        _ => return None,
    }
    let local = local_clock(now, &schedule.timezone)?;
    let zone = local.time_zone();
    let minute = minutes_of(&schedule.at);
    let today = local
        .date()
        .at(0, 0, 0, 0)
        .to_zoned(TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_second()
        .div_euclid(DAY);
    let interval = i64::try_from(interval).ok()?;
    // Jump directly to the candidate cycle; a very large interval never allocates
    // an interval-sized array or makes the editor loop over years of days.
    let (unit, days) = if schedule.every == "weeks" {
        let week = (today + 4).div_euclid(7);
        let sunday = week
            .div_euclid(interval)
            .checked_mul(interval)?
            .checked_mul(7)?
            .checked_sub(4)?;
        (
            interval.checked_mul(7)?,
            schedule
                .days
                .iter()
                .filter(|&&d| d < 7)
                .map(|&d| sunday + i64::from(d))
                .collect::<Vec<_>>(),
        )
    } else {
        (
            interval,
            vec![today.div_euclid(interval).checked_mul(interval)?],
        )
    };
    let options = days
        .into_iter()
        .flat_map(|date| [date.checked_sub(unit), Some(date), date.checked_add(unit)])
        .flatten()
        .filter_map(|day| date_at(day, minute, zone));
    if next {
        options.filter(|&t| t > now).min()
    } else {
        options.filter(|&t| t <= now).max()
    }
}
pub fn latest_slot(schedule: &Schedule, now: u64) -> Option<u64> {
    let result = slot(schedule, now, false)?;
    if let Some(since) = &schedule.since
        && result < parse_time(since)?
    {
        return None;
    }
    Some(result)
}
pub fn next_slot(schedule: &Schedule, now: u64) -> Option<u64> {
    slot(schedule, now, true)
}
pub fn slot_run_id(definition_id: &str, schedule_id: &str, slot: u64) -> String {
    derived_id(&format!(
        "agent-studio-workflow-slot:{definition_id}:{schedule_id}:{slot}"
    ))
}
pub fn schedule_label(schedule: &Schedule) -> String {
    let n = schedule.interval.max(1);
    let at = &schedule.at;
    match schedule.every.as_str() {
        "minutes" if n == 1 => "Every minute".into(),
        "hours" if n == 1 => "Every hour".into(),
        "minutes" | "hours" => format!("Every {n} {}", schedule.every),
        "days" if n == 1 => format!("Daily at {at}"),
        "days" => format!("Every {n} days at {at}"),
        _ => {
            let mut days = schedule.days.clone();
            days.sort_unstable();
            let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
            let list = days
                .iter()
                .filter_map(|&i| names.get(i as usize).copied())
                .collect::<Vec<_>>()
                .join(", ");
            let selected = if list.is_empty() { "No days" } else { &list };
            if n == 1 {
                format!("{selected} at {at}")
            } else {
                format!("Every {n} weeks, {selected} at {at}")
            }
        }
    }
}
