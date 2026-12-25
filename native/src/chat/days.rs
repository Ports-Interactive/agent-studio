//! The days a chat goes on (src/lib/chat-days.ts): a line above the first message of each names it
//! from today, and the times its messages show.
use crate::{
    format::{self, Look, Millis},
    model::Message,
};
use gpui_kit::SharedString;

/// A day a chat goes on: its name from today, and its date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub name: SharedString,
    pub date: SharedString,
}

/// The day the message at `at` begins, or none where the one before it is of the same. The first is
/// compared with today, so a chat of another day opens with its day. A message without a readable
/// time belongs to the day before it.
pub fn day_at(messages: &[Message], at: usize, today: Millis) -> Option<Day> {
    let day = |message: &Message| Some(format::start_of_day(format::parse(&message.created_at)?));
    let own = day(messages.get(at)?)?;
    let before = messages[..at].iter().rev().find_map(day);
    if before.unwrap_or_else(|| format::start_of_day(today)) == own {
        return None;
    }
    Some(Day {
        name: format::day(own, today).into(),
        date: format::time(own, Look::FullDate).into(),
    })
}

/// The time of a message, as its heading shows it.
pub fn clock(at: &str) -> Option<SharedString> {
    Some(format::time(format::parse(at)?, Look::Time2).into())
}

/// When a message was written, with its day unless that is the one of `now`.
pub fn said_at(at: &str, now: Millis) -> Option<SharedString> {
    let time = format::parse(at)?;
    let clock = format::time(time, Look::Time2);
    if format::start_of_day(time) == format::start_of_day(now) {
        return Some(clock.into());
    }
    Some(format!("{}, {clock}", format::time(time, Look::MonthDay)).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};
    use serde_json::json;

    fn at(day: u32, hour: u32) -> String {
        let time = Local.with_ymd_and_hms(2026, 12, day, hour, 0, 0);
        format::iso(time.unwrap().timestamp_millis())
    }

    fn days(times: &[String], today: &str) -> Vec<Option<String>> {
        format::set_locale("en-US");
        let message = |time: &String| -> Message {
            serde_json::from_value(json!({ "id": "m", "role": "user", "createdAt": time })).unwrap()
        };
        let messages: Vec<Message> = times.iter().map(message).collect();
        let today = format::parse(today).unwrap();
        let named = |place| day_at(&messages, place, today).map(|day| day.name.to_string());
        (0..messages.len()).map(named).collect()
    }

    #[test]
    fn each_day_a_chat_goes_on_is_named_once() {
        let now = at(22, 15);
        assert_eq!(days(&[at(22, 9), at(22, 23)], &now), [None, None]);
        let all = [
            at(15, 9),
            at(15, 23),
            at(21, 1),
            "no time".into(),
            at(22, 1),
        ];
        let named = days(&all, &now);
        let named: Vec<_> = named.iter().map(Option::as_deref).collect();
        assert_eq!(
            named,
            [
                Some("Tue, Dec 15"),
                None,
                Some("Yesterday"),
                None,
                Some("Today")
            ]
        );
    }
}
