//! What the graph, the settings and a run's history call things (src/lib/workflow-view.ts, and the
//! labels of src/lib/workflow-model.ts and workflow-schedule.ts).
use crate::{
    format::{self, Look, Millis},
    model::Provider,
};
use gpui_kit::SharedString;
use agent_studio_core::workflows::{
    js,
    model::Hours,
};

pub const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// The days as the settings show them, from Monday.
pub const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];

fn weekday(day: u8) -> &'static str {
    WEEKDAYS.get(usize::from(day)).copied().unwrap_or_default()
}

/// A trigger's days and hours in a few words: Mon–Fri 08:00–20:00, or Every day 22:00–06:00.
pub fn hours_label(hours: &Hours) -> String {
    let place = |day: u8| WEEK.iter().position(|known| *known == day);
    let chosen: Vec<u8> = WEEK
        .into_iter()
        .filter(|day| hours.days.contains(day))
        .collect();
    // Consecutive days from Monday read as a span once there are three of them.
    let mut spans: Vec<Vec<u8>> = Vec::new();
    for day in &chosen {
        let last = spans.last_mut();
        match last.filter(|span| {
            let before = span.last().and_then(|day| place(*day));
            before.map(|before| before + 1) == place(*day)
        }) {
            Some(span) => span.push(*day),
            None => spans.push(vec![*day]),
        }
    }
    let days = match chosen.len() {
        7 => "Every day".to_owned(),
        0 => "No days".to_owned(),
        _ => {
            let words = spans.iter().flat_map(|span| match span.as_slice() {
                [first, .., last] if span.len() >= 3 => {
                    vec![format!("{}–{}", weekday(*first), weekday(*last))]
                }
                days => days.iter().map(|day| weekday(*day).to_owned()).collect(),
            });
            words.collect::<Vec<_>>().join(", ")
        }
    };
    if hours.from == hours.to {
        days
    } else {
        format!("{days} {}–{}", hours.from, hours.to)
    }
}

/// A time of day as one says it: 7:00 rather than 07:00.
pub fn clock(at: Millis) -> String {
    let time = js::clock(at);
    match time.strip_prefix('0') {
        Some(rest) if !rest.starts_with(':') => rest.to_owned(),
        _ => time,
    }
}

/// When a run started or ended: its time today, else its day by name in the last week, or its date.
pub fn run_time(at: Option<&str>, now: Millis) -> String {
    let Some(at) = at.and_then(format::parse) else {
        return String::new();
    };
    let time = clock(at);
    let days = (format::start_of_day(now) - format::start_of_day(at)) as f64 / 86_400_000.;
    match days.round() as i64 {
        0 => time,
        1..=6 => format!("{} {time}", format::day(at, now)),
        _ => format!("{}, {time}", format::time(at, Look::MonthDay)),
    }
}

/// Who the ids a step names are.
pub trait Names {
    fn computer(&self, environment: &str) -> Option<String>;
    /// Whether it is this computer.
    fn is_here(&self, environment: &str) -> bool;
    fn account(&self, connection: &str) -> Option<String>;
    fn workflow(&self, id: &str) -> Option<String>;
    /// What a provider's model is called.
    fn model(&self, provider: Provider, id: &str) -> SharedString;
    /// The icon a folder was given, and its name.
    fn folder(
        &self,
        place: &agent_studio_core::sends::places::Place,
    ) -> Option<(Option<SharedString>, SharedString)>;
    fn chat(&self, id: &str) -> Option<String>;
    fn screen(&self, environment: &str, id: &str) -> Option<String>;
}

/// Nobody: every name falls back to what a thing is.
#[cfg(test)]
pub struct Nameless;

#[cfg(test)]
impl Names for Nameless {
    fn computer(&self, _: &str) -> Option<String> {
        None
    }
    fn is_here(&self, _: &str) -> bool {
        false
    }
    fn account(&self, _: &str) -> Option<String> {
        None
    }
    fn workflow(&self, _: &str) -> Option<String> {
        None
    }
    fn model(&self, _: Provider, id: &str) -> SharedString {
        id.to_owned().into()
    }
    fn folder(
        &self,
        _: &agent_studio_core::sends::places::Place,
    ) -> Option<(Option<SharedString>, SharedString)> {
        None
    }
    fn chat(&self, _: &str) -> Option<String> {
        None
    }
    fn screen(&self, _: &str, _: &str) -> Option<String> {
        None
    }
}

/// `parts` with a dot between those that say something.
pub fn dotted(parts: impl IntoIterator<Item = String>) -> String {
    let said: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    said.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hours(days: &[u8], from: &str, to: &str) -> String {
        hours_label(&Hours {
            days: days.to_vec(),
            from: from.into(),
            to: to.into(),
            timezone: "UTC".into(),
        })
    }

    #[test]
    fn a_run_is_told_by_its_day_while_that_is_near() {
        format::set_locale("en-US");
        let day = 24 * 60 * 60 * 1000;
        let now = format::start_of_day(format::parse("2026-12-24T12:00:00.000Z").unwrap()) + day / 2;
        let at = |back: i64| run_time(Some(&format::iso(now - back)), now);
        assert_eq!(at(5 * 60 * 60 * 1000), "7:00");
        assert_eq!(at(day), "Yesterday 12:00");
        assert_eq!(at(3 * day), "Monday 12:00");
        assert_eq!(at(8 * day), "Dec 16, 12:00");
        assert_eq!(run_time(None, now), "");
    }

    #[test]
    fn days_and_hours_read_as_spans() {
        assert_eq!(
            hours(&[1, 2, 3, 4, 5], "08:00", "20:00"),
            "Mon–Fri 08:00–20:00"
        );
        assert_eq!(
            hours(&[0, 1, 2, 3, 4, 5, 6], "22:00", "06:00"),
            "Every day 22:00–06:00"
        );
        assert_eq!(hours(&[0, 6, 1], "09:00", "09:00"), "Mon, Sat, Sun");
        assert_eq!(
            hours(&[1, 3, 4, 5], "09:00", "10:00"),
            "Mon, Wed–Fri 09:00–10:00"
        );
        assert_eq!(hours(&[], "09:00", "10:00"), "No days 09:00–10:00");
    }

}
