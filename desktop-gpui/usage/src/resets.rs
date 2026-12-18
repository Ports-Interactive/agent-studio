//! Provider reset notices. A Codex timestamp is on the execution host's
//! wall clock. A Claude timestamp may include its own IANA zone.
use crate::{
    AutoContinue, auto_continue, reply_usage_limit,
    windows::{date_ms, device_zone},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;
use studio_domain::{Chat, Message, Properties, Provider, Role, Status};

pub const SETTLE: u64 = 60_000;
const GRACE: u64 = 5 * 60_000;
const LATE: u64 = 5 * 60_000;
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
static CLAUDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bresets (?:at )?(?:([a-z]{3}) (\d{1,2})(?:, (\d{4}))?,? (?:at )?)?(\d{1,2})(?::(\d{2}))?\s?([ap]m)\b(?:\s*\(([\w+\-/]+)\))?").unwrap()
});
static CODEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\btry again at (?:([a-z]{3}) (\d{1,2})(?:st|nd|rd|th)?, (\d{4}) )?(\d{1,2}):(\d{2})\s?([ap]m)\b").unwrap()
});

fn wall_clock(zone: &TimeZone, year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Option<u64> {
    let first = Date::new(year, month, 1)
        .ok()?
        .at(hour, minute, 0, 0)
        .to_zoned(TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_second();
    let wanted = first + (day as i64 - 1) * 86_400;
    let mut instant = wanted;
    // The second offset lookup preserves 1.x's choice on a DST boundary.
    for _ in 0..2 {
        let offset = zone
            .to_offset(Timestamp::from_second(instant).ok()?)
            .seconds();
        instant = wanted - i64::from(offset);
    }
    (instant * 1000).try_into().ok()
}

pub fn named_reset(text: &str, provider: Provider, stopped: u64) -> Option<u64> {
    named_reset_in(text, provider, stopped, &device_zone())
}

pub fn named_reset_in(
    text: &str,
    provider: Provider,
    stopped: u64,
    device: &TimeZone,
) -> Option<u64> {
    let pattern = match provider {
        Provider::Claude => &*CLAUDE,
        Provider::Codex => &*CODEX,
        Provider::Gemini => return None,
    };
    let captures = pattern.captures(text)?;
    let group = |n| captures.get(n).map(|m| m.as_str());
    let zone = match group(7) {
        Some(zone) => TimeZone::get(zone).ok()?,
        None => device.clone(),
    };
    let twelve = group(4)?.parse::<i8>().ok()?;
    let minute = group(5).unwrap_or("0").parse::<i8>().ok()?;
    if !(1..=12).contains(&twelve) || minute > 59 {
        return None;
    }
    let hour = (twelve % 12)
        + if group(6)?.eq_ignore_ascii_case("pm") {
            12
        } else {
            0
        };
    let today = Timestamp::from_millisecond(stopped.try_into().ok()?)
        .ok()?
        .to_zoned(zone.clone());
    let wall = |year, month, day| wall_clock(&zone, year, month, day, hour, minute);
    let grace = stopped.saturating_sub(GRACE);
    if let Some(name) = group(1) {
        let month = (MONTHS.iter().position(|m| m.eq_ignore_ascii_case(name))? + 1) as i8;
        let day = group(2)?.parse::<i8>().ok()?;
        if !(1..=31).contains(&day) {
            return None;
        }
        let year = group(3)
            .map(|s| s.parse::<i16>().ok())
            .unwrap_or(Some(today.year()))?;
        let reset = wall(year, month, day)?;
        if group(3).is_some() || reset >= grace {
            Some(reset)
        } else {
            wall(year + 1, month, day)
        }
    } else {
        let reset = wall(today.year(), today.month(), today.day())?;
        if reset >= grace {
            Some(reset)
        } else {
            wall(today.year(), today.month(), today.day() + 1)
        }
    }
}

pub fn limited_reply(chat: &Chat) -> Option<&Message> {
    let reply = chat.messages.last()?;
    (reply.role == Role::Assistant
        && reply.status == Status::Error
        && reply_usage_limit(reply).is_some())
    .then_some(reply)
}

pub fn planned_reset(plan: &AutoContinue) -> Option<u64> {
    date_ms(plan.at.as_deref()?).map(|at| at.saturating_sub(SETTLE))
}

fn stopped_at(reply: &Message) -> Option<u64> {
    date_ms(&reply.created_at)?.checked_add(reply.get("durationMs").as_u64().unwrap_or(0))
}

fn reset_of(reply: &Message, provider: Option<Provider>) -> Option<u64> {
    if let Some(reset) = auto_continue(reply).as_ref().and_then(planned_reset) {
        return Some(reset);
    }
    let agent = reply.settings.as_ref().map(|s| s.provider).or(provider)?;
    named_reset(&reply_usage_limit(reply)?.text, agent, stopped_at(reply)?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LimitWait {
    pub from: u64,
    pub until: u64,
}

pub fn limit_wait(reply: &Message, provider: Option<Provider>) -> Option<LimitWait> {
    let from = stopped_at(reply)?;
    let reset = reset_of(reply, provider)?;
    let settle = auto_continue(reply).is_some_and(|p| !p.off && !p.held);
    Some(LimitWait {
        from,
        until: if settle {
            reset.saturating_add(SETTLE)
        } else {
            reset
        },
    })
}

pub fn limit_left(wait: &LimitWait, now: u64) -> u8 {
    if now >= wait.until {
        return 0;
    }
    if wait.from > wait.until {
        return 1;
    }
    if wait.from == wait.until {
        return 100;
    }
    (((wait.until - now) as u128 * 100).div_ceil((wait.until - wait.from) as u128)).clamp(1, 100)
        as u8
}

/// None means the chat is free. u64::MAX represents an unknown reset,
/// so alerts remain suppressed while the agent waits for a fresh reading.
pub fn limited_until(chat: &Chat) -> Option<u64> {
    let reply = limited_reply(chat)?;
    if reply.flag("idleCompact") {
        return None;
    }
    if let Some(plan) = auto_continue(reply).filter(|p| !p.off) {
        return Some(planned_reset(&plan).map_or(u64::MAX, |t| {
            if plan.held {
                t
            } else {
                t.saturating_add(SETTLE + LATE)
            }
        }));
    }
    if chat.archived() {
        return None;
    }
    Some(reset_of(reply, Some(chat.settings.provider)).unwrap_or(u64::MAX))
}

pub fn at_limit(chat: &Chat, now: u64) -> bool {
    limited_until(chat).is_some_and(|until| until > now)
}
