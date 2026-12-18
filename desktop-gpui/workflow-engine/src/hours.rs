//! Clock rules of automated triggers. Use the same IANA zones in the browser and host.
use crate::*;
use jiff::{Timestamp, Zoned, tz::TimeZone};

pub(crate) fn local_clock(ms: u64, timezone: &str) -> Option<Zoned> {
    Some(
        Timestamp::from_millisecond(i64::try_from(ms).ok()?)
            .ok()?
            .to_zoned(TimeZone::get(timezone).unwrap_or(TimeZone::UTC)),
    )
}
pub(crate) fn minutes_of(s: &str) -> u16 {
    if !clock_valid(s) {
        return 0;
    }
    let b = s.as_bytes();
    let two = |i: usize| u16::from(b[i] - b'0') * 10 + u16::from(b[i + 1] - b'0');
    two(0) * 60 + two(3)
}
pub fn within_hours(hours: Option<&TriggerHours>, at: u64) -> bool {
    let Some(hours) = hours.filter(|h| h.valid()) else {
        return true;
    };
    let Some(clock) = local_clock(at, &hours.timezone) else {
        return false;
    };
    let day = clock.weekday().to_sunday_zero_offset() as u8;
    let minute = clock.hour() as u16 * 60 + clock.minute() as u16;
    let from = minutes_of(&hours.from);
    let to = minutes_of(&hours.to);
    let today = hours.days.contains(&day);
    match from.cmp(&to) {
        std::cmp::Ordering::Equal => today,
        std::cmp::Ordering::Less => today && (from..to).contains(&minute),
        std::cmp::Ordering::Greater => {
            (today && minute >= from) || (hours.days.contains(&((day + 6) % 7)) && minute < to)
        }
    }
}
pub fn held_back(def: &WorkflowDefinition, node_id: Option<&str>, at: u64) -> &'static str {
    if def.automatic == Some(false) {
        return "Automatic runs off";
    }
    let hours = def
        .graph
        .nodes
        .iter()
        .find(|n| Some(n.id.as_str()) == node_id && n.kind == "start")
        .and_then(|n| node_config("start", &n.config).ok())
        .and_then(|c| studio_domain::decode::<TriggerHours>(c["hours"].clone()).ok());
    if within_hours(hours.as_ref(), at) {
        ""
    } else {
        "Outside its days and hours"
    }
}
pub fn starts_by_itself(def: &WorkflowDefinition, node_id: Option<&str>, at: u64) -> bool {
    held_back(def, node_id, at).is_empty()
}
pub fn hours_label(hours: &TriggerHours) -> String {
    let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let chosen = [1, 2, 3, 4, 5, 6, 0].map(|n| hours.days.contains(&n));
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < 7 {
        if !chosen[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < 7 && chosen[i] {
            i += 1;
        }
        match i - start {
            7 => ranges.push("Every day".into()),
            3..=6 => ranges.push(format!("{}–{}", names[start], names[i - 1])),
            _ => ranges.extend(names[start..i].iter().map(|s| s.to_string())),
        }
    }
    let days = if ranges.is_empty() {
        "No days".into()
    } else {
        ranges.join(", ")
    };
    if hours.from == hours.to {
        days
    } else {
        format!("{days} {}–{}", hours.from, hours.to)
    }
}
pub fn restart_schedules(def: &mut WorkflowDefinition, at: &str) {
    for node in def.graph.nodes.iter_mut().filter(|n| n.kind == "start") {
        if let Some(schedules) = node
            .config
            .get_mut("schedules")
            .and_then(|v| v.as_array_mut())
        {
            for schedule in schedules.iter_mut().filter(|s| s.is_object()) {
                schedule["since"] = at.into();
            }
        }
    }
}
