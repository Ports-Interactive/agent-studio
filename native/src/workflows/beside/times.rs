//! When a workflow starts runs by itself: its schedules with the next times of each, and the days and
//! hours it starts any in.
use super::{
    kinds::{change_list, whole},
    parts::{adds, clock, days, num, plain, sect, seg},
    step::Step,
};
use crate::{
    format::{self, Look, Millis},
    kit::{Choice, El, el, ib_of, pick, switch},
    model::HasModel,
    workflows::{going::local_zone, words::clock as clock_of},
};
use agent_studio_core::workflows::{
    model::{Every, Hours, Schedule, within_hours},
    schedule::latest_slot,
};
use gpui_kit::{App, SharedString, Window};
use serde_json::{Map, Value, json};

const HOUR: Millis = 3_600_000;
const DAY: Millis = 24 * HOUR;

pub fn now(cx: &App) -> String {
    format::iso(cx.now())
}

/// A schedule of its own, every day at nine, from `at` on.
pub fn new_schedule(at: &str) -> Value {
    json!({ "id": &crate::model::new_id()[..8], "timezone": local_zone(), "since": at })
}

/// From how many days or weeks apart no next time is worked out: the first is years away.
const RARE: u64 = 1000;

/// The next `count` times `schedule` starts a run, as the core's own slots have them.
fn next_of(
    schedule: &Schedule,
    hours: Option<&Hours>,
    now: Millis,
    count: usize,
) -> Option<Vec<Millis>> {
    // It goes on from its last slot, whenever it was made.
    let own = Schedule {
        since: None,
        ..schedule.clone()
    };
    let every = i64::try_from(own.interval.max(1)).ok()?;
    let mut all = Vec::new();
    let takes = |slot: Millis| slot > now && within_hours(hours, slot);
    match own.every {
        Every::Minutes | Every::Hours => {
            let unit = if own.every == Every::Minutes {
                60_000
            } else {
                HOUR
            };
            let period = every.checked_mul(unit)?;
            // Its hours are the same each week.
            let end = period
                .checked_mul(count as i64 + 1)?
                .checked_add(now + 8 * DAY)?;
            let mut slot = now.div_euclid(period).checked_add(1)?.checked_mul(period)?;
            while all.len() < count && slot < end {
                if takes(slot) {
                    all.push(slot);
                }
                slot += period;
            }
        }
        Every::Days | Every::Weeks if own.interval > RARE => {}
        Every::Days => {
            let last = latest_slot(&own, now)?;
            // Its hours may leave out all days of a week but one.
            for turn in 1..=(7 * count as i64 + 7) {
                // A day that is an hour longer or shorter has its slot that much later or earlier.
                let near = last + turn * every * DAY + 2 * HOUR;
                all.extend(latest_slot(&own, near).filter(|slot| takes(*slot)));
                if all.len() == count {
                    break;
                }
            }
        }
        Every::Weeks => {
            let last = latest_slot(&own, now)?;
            // The rest of the week of its last slot, then each week it runs in.
            for turn in 0..=(count as i64 + 1) {
                let middle = last + turn * every * 7 * DAY;
                let halves = (-14..=14).map(|half| middle + half * 12 * HOUR);
                let slots = halves
                    .filter(|at| *at > now)
                    .filter_map(|at| latest_slot(&own, at));
                all.extend(slots.filter(|slot| takes(*slot)));
                all.sort_unstable();
                all.dedup();
            }
        }
    }
    Some(all)
}

/// The next `count` times one of `schedules` starts a run, those `hours` hold back aside.
pub fn next_times(
    schedules: &[Schedule],
    hours: Option<&Hours>,
    now: Millis,
    count: usize,
) -> Vec<Millis> {
    let on = schedules.iter().filter(|schedule| schedule.enabled);
    let each = on.filter_map(|schedule| next_of(schedule, hours, now, count));
    let mut all: Vec<Millis> = each.flatten().collect();
    all.sort_unstable();
    all.dedup();
    all.truncate(count);
    all
}

/// A time to come as one says it: Today 19:00, Tomorrow 7:00, Friday 7:00, or its date.
pub fn time_says(at: Millis, now: Millis) -> String {
    let days = (format::start_of_day(at) - format::start_of_day(now)) as f64 / DAY as f64;
    let day = match days.round() as i64 {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        2..=6 => format::time(at, Look::Weekday),
        _ => format::time(at, Look::MonthDay),
    };
    format!("{day} {}", clock_of(at))
}

/// The same within a line: today 19:00, tomorrow 7:00, Friday 7:00.
pub fn next_says(at: Millis, now: Millis) -> String {
    let says = time_says(at, now);
    let says = says.replacen("Today", "today", 1);
    says.replacen("Tomorrow", "tomorrow", 1)
}

/// The hours a trigger starts runs in as they are first chosen: from Monday to Friday, 08:00 to 20:00 on
/// this computer's clock.
fn first_hours() -> Value {
    json!({ "days": [1, 2, 3, 4, 5], "from": "08:00", "to": "20:00", "timezone": local_zone() })
}

/// Holds a trigger's settings to `patch` of days and hours, or lets it start runs at any time. Its
/// schedules go from `at`, so the slots it held back never start late.
fn hold(config: &mut Map<String, Value>, patch: Option<Value>, at: &str) {
    match patch {
        Some(patch) => {
            let known = config.shift_remove("hours").filter(Value::is_object);
            let mut hours = known.unwrap_or_else(first_hours);
            for (name, value) in patch.as_object().into_iter().flatten() {
                hours[name] = value.clone();
            }
            config.insert("hours".into(), hours);
        }
        None => _ = config.shift_remove("hours"),
    }
    if let Some(Value::Array(schedules)) = config.get_mut("schedules") {
        for schedule in schedules {
            schedule["since"] = at.into();
        }
    }
}

fn set_hours(step: &Step, patch: Option<Value>, cx: &mut App) {
    let at = now(cx);
    step.change(|config| hold(config, patch, &at), cx);
}

fn change_schedule(step: &Step, at: usize, field: &'static str, value: Value, cx: &mut App) {
    let of = format!("schedules/{at}/{field}");
    step.write(
        &of,
        |config| {
            let all = config.get_mut("schedules").and_then(Value::as_array_mut);
            if let Some(schedule) = all.and_then(|all| all.get_mut(at)) {
                schedule[field] = value;
            }
        },
        cx,
    );
}

/// The schedules of a step's settings.
pub fn schedules_of(config: &Map<String, Value>) -> Vec<Schedule> {
    let all = config.get("schedules").and_then(Value::as_array);
    let all = all.into_iter().flatten();
    all.filter_map(|own| serde_json::from_value(own.clone()).ok())
        .collect()
}

pub fn hours_of(config: &Map<String, Value>) -> Option<Hours> {
    serde_json::from_value(config.get("hours")?.clone()).ok()
}

/// Some zones by the city one knows them by, for a schedule that goes by another clock than this one.
const ZONES: [(&str, &str); 20] = [
    ("UTC", "UTC"),
    ("Pacific/Auckland", "Auckland"),
    ("Europe/Berlin", "Berlin"),
    ("Africa/Cairo", "Cairo"),
    ("America/Chicago", "Chicago"),
    ("America/Denver", "Denver"),
    ("Asia/Dubai", "Dubai"),
    ("Asia/Hong_Kong", "Hong Kong"),
    ("Africa/Johannesburg", "Johannesburg"),
    ("Europe/Lisbon", "Lisbon"),
    ("Europe/London", "London"),
    ("America/Los_Angeles", "Los Angeles"),
    ("America/Mexico_City", "Mexico City"),
    ("Asia/Kolkata", "Mumbai"),
    ("America/New_York", "New York"),
    ("Europe/Paris", "Paris"),
    ("America/Sao_Paulo", "São Paulo"),
    ("Asia/Singapore", "Singapore"),
    ("Australia/Sydney", "Sydney"),
    ("Asia/Tokyo", "Tokyo"),
];

/// What chooses whose clock a time goes by.
fn zone(value: &str, put: impl Fn(String, &mut App) + 'static) -> El {
    let here = local_zone();
    let mut list = vec![Choice::new(
        SharedString::from(here.clone()),
        "This computer’s time",
    )];
    let others = ZONES.iter().filter(|(own, _)| *own != here);
    list.extend(others.map(|(own, name)| Choice::new(SharedString::from(*own), *name)));
    let city = value.rsplit('/').next().unwrap_or(value).replace('_', " ");
    let own = pick(
        "Time zone",
        SharedString::from(value.to_owned()),
        list,
        move |own, _, cx| {
            put(own.to_string(), cx);
        },
    );
    own.unknown(city).draw().key("zone")
}

#[derive(Clone, Copy, PartialEq)]
enum Often {
    Weekly,
    Daily,
    More,
}

/// When it starts runs by the clock: each schedule, and the next times of all.
pub fn schedules(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let all = schedules_of(&step.config);
    let alone = all.len() < 2;
    let mut drawn: Vec<El> = Vec::with_capacity(all.len() + 2);
    for (at, schedule) in all.iter().enumerate() {
        drawn.push(editor(step, at, schedule, alone, window, cx));
    }
    let at = cx.now();
    let next = next_times(&all, hours_of(&step.config).as_ref(), at, 3);
    let none = next.is_empty().then(|| {
        let chosen = all
            .iter()
            .any(|own| own.every != Every::Weeks || !own.days.is_empty());
        let rare = all.iter().any(|own| own.enabled && own.interval > RARE);
        el("small").child(match (chosen, rare) {
            (_, true) => "Years from now.",
            (true, false) => "Never.",
            (false, false) => "No day is chosen.",
        })
    });
    let next: Vec<El> = next
        .into_iter()
        .map(|to| el("span").child(time_says(to, at)))
        .collect();
    drawn.push(sect("Next").child(el("div.w-next").children(next).children(none)));
    let own = step.clone();
    drawn.push(
        plain("another-time").child(adds("Another time", move |_, cx| {
            let schedule = new_schedule(&now(cx));
            change_list(&own, "schedules", |all| all.push(schedule), cx);
        })),
    );
    drawn
}

fn editor(
    step: &Step,
    at: usize,
    schedule: &Schedule,
    alone: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let id = step.field_id(&format!("schedules/{}", schedule.id));
    let often = match schedule.every {
        Every::Weeks => Often::Weekly,
        Every::Days => Often::Daily,
        Every::Minutes | Every::Hours => Often::More,
    };
    let own = step.clone();
    let list = [
        (Often::Weekly, "Days of the week"),
        (Often::Daily, "Every few days"),
        (Often::More, "More often"),
    ];
    let how = seg("How often", &often, list, move |often, _, cx| {
        own.change(
            |config| {
                let all = config.get_mut("schedules").and_then(Value::as_array_mut);
                if let Some(schedule) = all.and_then(|all| all.get_mut(at)) {
                    schedule["every"] = match often {
                        Often::Weekly => "weeks",
                        Often::Daily => "days",
                        Often::More => "hours",
                    }
                    .into();
                    schedule["interval"] = 1.into();
                }
            },
            cx,
        );
    });
    let puts = |field: &'static str| {
        let own = step.clone();
        move |value: Value, cx: &mut App| change_schedule(&own, at, field, value, cx)
    };
    let every = |window: &mut Window, cx: &mut App| {
        let put = puts("interval");
        let put = move |own: f64, cx: &mut App| put(whole(own.floor()), cx);
        num(
            format!("{id}/interval"),
            "Every",
            schedule.interval as f64,
            1.,
            put,
            window,
            cx,
        )
    };
    let mut whole_ = plain(id.clone()).child(how);
    let line = el("div.w-say-line");
    whole_ = match often {
        Often::More => {
            let units = [("minutes", "minutes"), ("hours", "hours")];
            let units = units.map(|(own, name)| Choice::new(SharedString::from(own), name));
            let put = puts("every");
            let now = SharedString::from(schedule.every.word());
            let unit = pick(
                "Unit",
                now,
                units.to_vec(),
                move |own: SharedString, _, cx| {
                    put(own.to_string().into(), cx);
                },
            );
            let number = every(window, cx);
            whole_.child(
                line.child("Every")
                    .child(number)
                    .child(unit.draw().key("unit")),
            )
        }
        _ => {
            let days_ = (often == Often::Weekly).then(|| {
                let put = puts("days");
                days("Days", &schedule.days, move |days, cx| put(json!(days), cx))
            });
            // Of a week one says how many only where it is not each.
            let few = often == Often::Daily || schedule.interval > 1;
            let few = few.then(|| {
                let words = if often == Often::Daily {
                    "days"
                } else {
                    "weeks"
                };
                (every(window, cx), words)
            });
            let (line, at) = match few {
                Some((number, words)) => (line.child("Every").child(number), format!("{words} at")),
                None => (line, "at".to_owned()),
            };
            let put = puts("at");
            let time = clock(
                format!("{id}/at"),
                "At",
                &schedule.at,
                move |time, cx| put(time.into(), cx),
                window,
                cx,
            );
            let put = puts("timezone");
            let zone = zone(&schedule.timezone, move |own, cx| put(own.into(), cx));
            whole_
                .children(days_)
                .child(line.child(at).child(time).child(zone))
        }
    };
    if alone {
        return whole_;
    }
    let own = step.clone();
    let gone = super::kinds::drop_at(&own, "schedules", at);
    let away = ib_of("x", 13., "Take away").press(move |_, _, cx| gone(cx));
    whole_.child(el("div.w-away").child(away))
}

/// Every how many weeks, for a schedule by the days of a week.
pub fn weeks(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let all = schedules_of(&step.config).into_iter().enumerate();
    let weekly: Vec<_> = all.filter(|(_, own)| own.every == Every::Weeks).collect();
    let drawn = weekly.into_iter().map(|(at, schedule)| {
        let own = step.clone();
        let put = move |to: f64, cx: &mut App| {
            change_schedule(&own, at, "interval", whole(to.floor()), cx);
        };
        let id = step.field_id(&format!("schedules/{}/weeks", schedule.id));
        let number = num(id, "Weeks", schedule.interval as f64, 1., put, window, cx);
        el("div.w-say-line")
            .child("Every")
            .child(number)
            .child("weeks")
    });
    drawn.collect()
}

/// The days and hours it starts runs in, or that it does at any time.
pub fn hours(step: &Step, window: &mut Window, cx: &mut App) -> Vec<El> {
    let hours = hours_of(&step.config);
    let own = step.clone();
    let on = switch(
        "Only at certain hours",
        None,
        hours.is_some(),
        true,
        move |on, _, cx| {
            set_hours(&own, on.then(|| json!({})), cx);
        },
    );
    let mut all = vec![on.key("hours")];
    let Some(hours) = hours else {
        return all;
    };
    let own = step.clone();
    all.push(days("Active days", &hours.days, move |days, cx| {
        set_hours(&own, Some(json!({ "days": days })), cx);
    }));
    let mut time = |label: &'static str, field: &'static str, value: &str| {
        let own = step.clone();
        let put = move |time: String, cx: &mut App| {
            set_hours(&own, Some(json!({ field: time })), cx);
        };
        clock(
            step.field_id(&format!("hours/{field}")),
            label,
            value,
            put,
            window,
            cx,
        )
    };
    let (from, to) = (
        time("From", "from", &hours.from),
        time("Until", "to", &hours.to),
    );
    let own = step.clone();
    let zone = zone(&hours.timezone, move |zone, cx| {
        set_hours(&own, Some(json!({ "timezone": zone })), cx);
    });
    let line = el("div.w-say-line")
        .child("Between")
        .child(from)
        .child("and")
        .child(to);
    all.push(line.child(zone));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    fn schedule(value: Value) -> Schedule {
        let mut whole = json!({
            "id": "a", "enabled": true, "every": "days", "interval": 1, "at": "09:00", "days": [1],
            "timezone": "UTC",
        });
        for (name, own) in value.as_object().unwrap() {
            whole[name] = own.clone();
        }
        serde_json::from_value(whole).unwrap()
    }

    fn next(all: &[Schedule], hours: Option<&Hours>, count: usize) -> Vec<String> {
        // A Thursday.
        let now = format::parse("2026-12-24T11:58:00.000Z").unwrap();
        next_times(all, hours, now, count)
            .into_iter()
            .map(format::iso)
            .collect()
    }

    #[test]
    fn hours_chosen_first_are_the_working_week() {
        let mut held = config(json!({ "schedules": [{ "id": "a", "since": "before" }] }));
        hold(&mut held, Some(json!({})), "now");
        assert_eq!(held["hours"]["days"], json!([1, 2, 3, 4, 5]));
        assert_eq!(held["hours"]["from"], "08:00");
        // Its schedules go from now, so what it held back never starts late.
        assert_eq!(held["schedules"][0]["since"], "now");
        // Changed, they stay on the clock they were on.
        held["hours"]["timezone"] = "Europe/Lisbon".into();
        hold(&mut held, Some(json!({ "from": "10:30" })), "later");
        assert_eq!(held["hours"]["from"], "10:30");
        assert_eq!(held["hours"]["timezone"], "Europe/Lisbon");
        assert_eq!(held["hours"]["to"], "20:00");
        hold(&mut held, None, "last");
        assert!(!held.contains_key("hours"));
        assert_eq!(held["schedules"][0]["since"], "last");
    }

    #[test]
    fn the_next_times_are_those_it_will_start_at() {
        let weekly = schedule(json!({ "every": "weeks", "at": "07:00", "days": [1, 5] }));
        assert_eq!(
            next(&[weekly], None, 3),
            [
                "2026-12-25T07:00:00.000Z",
                "2026-12-28T07:00:00.000Z",
                "2027-01-01T07:00:00.000Z"
            ]
        );
        let often = schedule(json!({ "every": "minutes", "interval": 15 }));
        assert_eq!(
            next(std::slice::from_ref(&often), None, 2),
            ["2026-12-24T12:00:00.000Z", "2026-12-24T12:15:00.000Z"]
        );
        // What its hours hold back is not among them, nor is one that is off or has no day.
        let hours: Hours = serde_json::from_value(json!({
            "days": [5], "from": "10:00", "to": "20:00", "timezone": "UTC",
        }))
        .unwrap();
        assert_eq!(
            next(&[often], Some(&hours), 1),
            ["2026-12-25T10:00:00.000Z"]
        );
        assert!(next(&[schedule(json!({ "enabled": false }))], None, 1).is_empty());
        assert!(
            next(
                &[schedule(json!({ "every": "weeks", "days": [] }))],
                None,
                1
            )
            .is_empty()
        );
    }

    #[test]
    fn what_is_rare_or_absurd_takes_no_time() {
        let fourth = schedule(json!({ "every": "weeks", "interval": 4, "days": [1, 3] }));
        let own = next(&[fourth], None, 3);
        assert_eq!(own.len(), 3);
        let at = |own: &String| format::parse(own).unwrap();
        assert_eq!(at(&own[1]) - at(&own[0]), 2 * DAY);
        assert_eq!(at(&own[2]) - at(&own[0]), 28 * DAY);
        for every in ["minutes", "hours", "days", "weeks"] {
            let never = schedule(json!({ "every": every, "interval": 9_007_199_254_740_991_u64 }));
            next(&[never], None, 3);
        }
    }

    #[test]
    fn two_schedules_take_turns() {
        let morning = schedule(json!({ "at": "07:00" }));
        let evening = schedule(json!({ "id": "b", "at": "19:00" }));
        assert_eq!(
            next(&[morning, evening], None, 3),
            [
                "2026-12-24T19:00:00.000Z",
                "2026-12-25T07:00:00.000Z",
                "2026-12-25T19:00:00.000Z"
            ]
        );
    }
}
