//! Going on with a chat a usage limit stopped, once the limit resets: the rules of
//! src/lib/auto-continue.ts, src/lib/limit-resets.ts (`namedReset`) and src/lib/workflow-usage.ts
//! (`exhaustedUntil`), which the window followed before the app took it over
//! (docs/decisions/one-core.md) and still shows the plans by. Change both together.
//!
//! The computer that runs the chat plans when it goes on, from the account's usage reading and the
//! provider's own line, reads the account's usage again when the time comes, and sends `CONTINUE`
//! as the chat's next message. The plan is saved with the reply that stopped, so every device shows
//! it and any of them can cancel it, and a chat the user moved to History or snoozed while it waits
//! is held for them instead.
use super::request::blank;
use crate::relay_sync::json::{get, list, text, time, truthy};
use crate::usage::{LimitWindow, UsageSnapshot};
use jiff::{civil, tz::TimeZone, Timestamp};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

/// What the chat is sent once its limit resets (`continueText`).
pub const CONTINUE: &str = "Continue where you left off.";
/// How long after a reset the chat goes on, so the provider counts the new window by then.
const SETTLE: i64 = 60_000;
/// How long a plan waits for a reading of the account's usage when nothing else names a reset.
const READING_WAIT: i64 = 10 * 60_000;
/// A reset the line names a moment before the reply stopped had not been counted yet.
const GRACE: i64 = 5 * 60_000;

/// What an account's readings say of its limits: the newest one of each, and what Claude last
/// refused over.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    /// When the newest of them was taken, in seconds since the epoch.
    pub checked_at: u64,
    pub windows: Vec<LimitWindow>,
    /// The model the account's CLI runs by default, where a reading names it.
    pub default_model: Option<String>,
    /// The account-wide limit Claude refused a request over, until when, in seconds.
    pub refused: Option<u64>,
}

impl Reading {
    /// An account's readings as one (`snapshotFor` with `mergeLiveUsage`): its newest complete one
    /// with what its chats' CLIs reported since, window by window.
    pub fn of(
        readings: &[UsageSnapshot],
        live: Option<&crate::live_usage::Update>,
    ) -> Option<Self> {
        let newest = readings.iter().max_by_key(|reading| reading.checked_at);
        if newest.is_none() && live.is_none() {
            return None;
        }
        let mut reading = Self {
            checked_at: newest.map_or(0, |newest| newest.checked_at),
            windows: newest.map_or_else(Vec::new, |newest| newest.windows.clone()),
            default_model: readings
                .iter()
                .find_map(|reading| reading.context.as_ref())
                .map(|context| context.model.clone()),
            refused: None,
        };
        let Some(live) = live else {
            return Some(reading);
        };
        let read_at = reading.checked_at;
        for window in &live.snapshot.windows {
            let at = window.checked_at.unwrap_or(live.snapshot.checked_at);
            match reading.windows.iter_mut().find(|held| held.id == window.id) {
                Some(held) => {
                    if at < held.checked_at.unwrap_or(read_at) {
                        continue;
                    }
                    if window.used_percent.is_some() {
                        held.used_percent = window.used_percent;
                        held.checked_at = Some(at);
                    }
                    if !window.resets_at.is_null() {
                        held.resets_at = window.resets_at.clone();
                    }
                }
                None => reading.windows.push(window.clone()),
            }
        }
        reading.checked_at = reading.checked_at.max(live.snapshot.checked_at);
        reading.refused = live
            .limit_status
            .as_ref()
            .filter(|limit| {
                limit.status == "rejected"
                    && matches!(limit.limit_type.as_deref(), Some("five_hour" | "seven_day"))
            })
            .and_then(|limit| limit.resets_at);
        Some(reading)
    }

    /// When an account at one of its limits can answer again, in milliseconds, or none when it has
    /// room for a chat of this agent and model (`exhaustedUntil`, over the limits `visibleLimits`
    /// shows).
    pub fn exhausted_until(&self, provider: &str, model: &str, now: i64) -> Option<i64> {
        let mut until = 0;
        for window in self.limits(provider, model) {
            if window.used_percent.is_none_or(|used| used < 100.0) {
                continue;
            }
            let reset = reset_time(&window.resets_at);
            // A window that ended since its reading began again.
            if reset.is_some_and(|reset| reset <= now) {
                continue;
            }
            until = until.max(reset.unwrap_or(now + 15 * 60_000));
        }
        if let Some(refused) = self.refused.map(|at| at as i64 * 1000) {
            if refused > now {
                until = until.max(refused);
            }
        }
        (until > now).then_some(until)
    }

    /// The limits that bind a chat of this agent and model: its account's 5-hour and weekly ones, or
    /// one of another length in the place of either, as the 30 days of an account without a
    /// subscription, and Fable's weekly one for a Fable model, each as its reading reports it.
    pub fn limits(&self, provider: &str, model: &str) -> Vec<&LimitWindow> {
        let mut windows: Vec<&LimitWindow> = self.windows.iter().collect();
        if provider == "codex" {
            let spark = |name: &str| name.to_lowercase().contains("spark");
            let scoped: Vec<&LimitWindow> = windows
                .iter()
                .copied()
                .filter(|window| spark(model) && window.model.as_deref().is_some_and(spark))
                .collect();
            windows = if scoped.is_empty() {
                windows
                    .into_iter()
                    .filter(|window| window.bucket == "codex")
                    .collect()
            } else {
                scoped
            };
        }
        let runs = if model.is_empty() {
            self.default_model.as_deref().unwrap_or("")
        } else {
            model
        };
        let fable = provider == "claude" && runs.to_lowercase().contains("fable");
        const DAY: u64 = 24 * 60;
        [(300, false), (10_080, false), (10_080, true)]
            .into_iter()
            .filter(|(_, scoped)| !scoped || fable)
            .filter_map(|(minutes, scoped)| {
                let mut own = windows.iter().copied().filter(|window| {
                    let model = window.model.as_deref();
                    window.used_percent.is_some()
                        && match scoped {
                            true => model.is_some_and(|model| model.eq_ignore_ascii_case("fable")),
                            false => model.is_none_or(str::is_empty) || provider == "codex",
                        }
                });
                let usual = own
                    .clone()
                    .find(|window| window.window_minutes == Some(minutes));
                // One of hours stands for one of hours, and one of days for one of days.
                let alike = |long: u64| !scoped && long > 0 && (long <= DAY) == (minutes <= DAY);
                usual.or_else(|| own.find(|window| window.window_minutes.is_some_and(alike)))
            })
            .collect()
    }
}

/// When a limit resets, in milliseconds: a time in seconds, or a date (`resetTime`).
pub fn reset_time(value: &Value) -> Option<i64> {
    let at = match value {
        Value::Number(seconds) => seconds.as_f64()? * 1000.0,
        Value::String(date) if !date.is_empty() => time(Some(date)),
        _ => return None,
    };
    (at.is_finite() && at > 0.0).then_some(at as i64)
}

/// The usage limit's line that stopped a reply that has not completed, in the provider's words.
/// The window also finds one in replies saved before 2026-09-30, which no plan to go on ever had.
pub fn limit_line(reply: &Value) -> Option<&str> {
    if text(reply, "role") != Some("assistant") || text(reply, "status") == Some("complete") {
        return None;
    }
    get(reply, "usageLimit").and_then(|limit| text(limit, "text"))
}

/// Whether this message, a chat's last, is a reply a usage limit stopped (`limitedReply`).
pub fn limited(last: &Value) -> bool {
    text(last, "status") == Some("error") && limit_line(last).is_some()
}

/// The plan a chat whose last message this is waits to go on by, its time known or not, or held for
/// the user: none once it is off.
pub fn plan(last: &Value) -> Option<&Value> {
    if !limited(last) {
        return None;
    }
    get(last, "autoContinue").filter(|plan| !truthy(plan.get("off")))
}

/// Whether a plan waits for the user, who put its chat away.
pub fn held(plan: &Value) -> bool {
    truthy(plan.get("held"))
}

/// When a plan goes on, in milliseconds, once its time is known.
pub fn planned_at(plan: &Value) -> Option<i64> {
    let at = time(text(plan, "at"));
    at.is_finite().then_some(at as i64)
}

/// The plan a reply that just stopped at a usage limit begins with, until its time is known.
pub fn started_plan(now: i64) -> Value {
    json!({"changedAt": iso(now)})
}

pub fn iso(at: i64) -> String {
    crate::diagnostics::rfc3339(at.max(0) as u64)
}

/// Whether a reply did anything before it stopped: reasoning, an answer, a comment or a call.
fn worked(reply: &Value) -> bool {
    !blank(&crate::relay_sync::json::message_text(reply))
        || list(reply, "blocks").iter().any(|block| {
            text(block, "type") != Some("activity")
                || get(block, "tool").is_some()
                || get(block, "progress").is_some()
        })
}

/// How many times in a row, at the chat's end, going on by itself came to nothing: the reply to the
/// message sent stopped at a limit again before doing anything. Each makes the next wait twice as
/// long past the reset, so a provider still refusing after it is not asked every minute. `message`
/// gives the chat's messages from its last on.
pub fn fruitless(mut message: impl FnMut(usize) -> Option<Value>) -> u32 {
    let mut count = 0;
    let mut index = 0;
    while let (Some(reply), Some(sent)) = (message(index), message(index + 1)) {
        if text(&sent, "role") != Some("user")
            || text(&sent, "sentBy") != Some("limit")
            || limit_line(&reply).is_none()
            || worked(&reply)
        {
            break;
        }
        count += 1;
        index += 2;
    }
    count
}

/// What the computer running a chat does next for the reply a usage limit stopped.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Nothing to do now.
    Wait,
    /// Read the usage of the account the chat's next message goes to, then decide again.
    Read,
    /// Save this plan with the reply.
    Plan(Value),
    /// Send the chat its next message.
    Send,
}

/// The next step for a chat that ends in `last`, whose next message goes to an account of
/// `provider` and `model`, given what that account's readings say and whether one was just taken
/// for this (`read`), as `continueStep` decides it. Until the plan has a time, it takes the later of
/// the reading's reset and the line's; a reading since the stop that names none, or none within ten
/// minutes, leaves nothing to wait for. Once the time comes, a reading since then that still shows
/// a limit used up moves the time to that limit's reset; otherwise the chat goes on, unless it is
/// held for the user, who continues it.
pub fn step(
    last: &Value,
    fruitless: u32,
    provider: &str,
    model: &str,
    reading: Option<&Reading>,
    now: i64,
    read: bool,
) -> Step {
    let (Some(plan), Some(line)) = (plan(last), limit_line(last)) else {
        return Step::Wait;
    };
    let checked = reading.map_or(0, |reading| reading.checked_at as i64 * 1000);
    let known = |at: Option<&str>| {
        let at = time(at);
        (at.is_finite() && at != 0.0).then_some(at as i64)
    };
    // A plan begins as its reply stops.
    let stopped = known(text(plan, "changedAt"))
        .or_else(|| known(text(last, "createdAt")))
        .unwrap_or(now);
    let exhausted = reading.and_then(|reading| reading.exhausted_until(provider, model, now));
    let after = |reset: i64| {
        let delay = SETTLE * (1_i64 << fruitless.min(5));
        let mut next = Map::new();
        next.insert("at".into(), iso(reset.max(stopped) + delay).into());
        // A plan held for the user stays held through each change of its time.
        if held(plan) {
            next.insert("held".into(), true.into());
        }
        next.insert("changedAt".into(), iso(now).into());
        Step::Plan(Value::Object(next))
    };
    let Some(at) = planned_at(plan) else {
        if let Some(reset) = exhausted
            .into_iter()
            .chain(named_reset(line, provider, stopped))
            .max()
        {
            return after(reset);
        }
        if checked >= stopped || now - stopped >= READING_WAIT {
            return Step::Plan(json!({"off": true, "changedAt": iso(now)}));
        }
        return if read { Step::Wait } else { Step::Read };
    };
    if now < at {
        return Step::Wait;
    }
    if checked < at && !read {
        return Step::Read;
    }
    match exhausted {
        Some(until) => after(until),
        // A chat held for the user waits for them once its limit reset.
        None if held(plan) => Step::Wait,
        None => Step::Send,
    }
}

/// When a plan next asks something of this computer, in milliseconds: now while its time is not
/// known, then at that time. None for one that waits for the user, whose limit reset.
pub fn due(plan: &Value, now: i64) -> i64 {
    planned_at(plan).unwrap_or(now)
}

/// The instant the clocks of `zone` show this date and time; days past a month's end roll over
/// (`fromWallClock`).
fn from_wall(
    year: i16,
    month: i8,
    day: i64,
    hour: i64,
    minute: i64,
    zone: &TimeZone,
) -> Option<i64> {
    let first = civil::date(year, month, 1)
        .to_zoned(TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_millisecond();
    let wanted = first + ((day - 1) * 24 * 60 + hour * 60 + minute) * 60_000;
    let mut instant = wanted;
    // The zone's offset at a first guess, then again where that leads, which settles a guess that
    // fell on the other side of a change of offset.
    for _ in 0..2 {
        let offset = zone
            .to_offset(Timestamp::from_millisecond(instant).ok()?)
            .seconds();
        instant = wanted - i64::from(offset) * 1000;
    }
    Some(instant)
}

/// The zone of this computer's clock.
fn local_zone() -> TimeZone {
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

/// The reset the provider's line about a limit names, as the reply stopped at `stopped`: a time of
/// day is its next one, or one a moment before, which the provider had not counted yet
/// (`namedReset`). Claude Code names a time zone, and Codex writes this computer's time.
pub fn named_reset(line: &str, provider: &str, stopped: i64) -> Option<i64> {
    // "resets 1:50pm (America/Sao_Paulo)" within a day, "resets Oct 7, 1pm (America/Sao_Paulo)"
    // further on, with the year when it is another one.
    static CLAUDE: OnceLock<regex::Regex> = OnceLock::new();
    // "try again at 3:05 PM", or another day as "try again at Oct 25th, 2026 3:05 PM".
    static CODEX: OnceLock<regex::Regex> = OnceLock::new();
    let pattern = match provider {
        "claude" => CLAUDE.get_or_init(|| {
            regex::Regex::new(r"(?i)\bresets (?:at )?(?:([a-z]{3}) ([0-9]{1,2})(?:, ([0-9]{4}))?,? (?:at )?)?([0-9]{1,2})(?::([0-9]{2}))?\s?([ap]m)\b(?:\s*\(([A-Za-z0-9_+\-/]+)\))?")
                .expect("the pattern is valid")
        }),
        "codex" => CODEX.get_or_init(|| {
            regex::Regex::new(r"(?i)\btry again at (?:([a-z]{3}) ([0-9]{1,2})(?:st|nd|rd|th)?, ([0-9]{4}) )?([0-9]{1,2}):([0-9]{2})\s?([ap]m)\b")
                .expect("the pattern is valid")
        }),
        _ => return None,
    };
    let found = pattern.captures(line)?;
    let part = |index: usize| found.get(index).map(|part| part.as_str());
    let number = |index: usize| part(index).and_then(|part| part.parse::<i64>().ok());
    let zone = match part(7).filter(|_| provider == "claude") {
        Some(name) => TimeZone::get(name).ok()?,
        None => local_zone(),
    };
    let (twelve, minute) = (number(4)?, number(5).unwrap_or(0));
    if !(1..=12).contains(&twelve) || minute > 59 {
        return None;
    }
    let afternoon = part(6)?.eq_ignore_ascii_case("pm");
    let hour = twelve % 12 + if afternoon { 12 } else { 0 };
    let today = Timestamp::from_millisecond(stopped)
        .ok()?
        .to_zoned(zone.clone())
        .date();
    let Some(month) = part(1) else {
        let reset = from_wall(
            today.year(),
            today.month(),
            today.day().into(),
            hour,
            minute,
            &zone,
        )?;
        return if reset >= stopped - GRACE {
            Some(reset)
        } else {
            from_wall(
                today.year(),
                today.month(),
                i64::from(today.day()) + 1,
                hour,
                minute,
                &zone,
            )
        };
    };
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let month = MONTHS
        .iter()
        .position(|name| name.eq_ignore_ascii_case(month))? as i8
        + 1;
    let day = number(2).filter(|day| (1..=31).contains(day))?;
    let named = number(3);
    let year = match named {
        Some(year) => i16::try_from(year).ok()?,
        None => today.year(),
    };
    let reset = from_wall(year, month, day, hour, minute, &zone)?;
    if named.is_some() || reset >= stopped - GRACE {
        Some(reset)
    } else {
        from_wall(year + 1, month, day, hour, minute, &zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "You've hit your session limit · resets 1:50pm (America/Sao_Paulo)";
    const MINUTE: i64 = 60_000;

    /// `Date.UTC`, its month counted from 1.
    fn utc(year: i16, month: i8, day: i64, hour: i64, minute: i64) -> i64 {
        from_wall(year, month, day, hour, minute, &TimeZone::UTC).unwrap()
    }
    /// 12:00 in São Paulo, three hours behind UTC all year.
    fn noon() -> i64 {
        utc(2026, 10, 22, 15, 0)
    }
    /// 13:50 in São Paulo, when the line says the limit resets.
    fn reset() -> i64 {
        utc(2026, 10, 22, 16, 50)
    }
    fn limited_reply(plan: Option<Value>, line: &str) -> Value {
        let mut reply = json!({
            "id": "r", "role": "assistant", "status": "error", "error": line,
            "createdAt": iso(noon() - 30 * MINUTE),
            "blocks": [{"type": "activity", "text": "Reading the map.", "progress": {"id": "m", "revision": 1}}],
            "usageLimit": {"revision": 1, "text": line},
        });
        if let Some(plan) = plan {
            reply["autoContinue"] = plan;
        }
        reply
    }
    fn reading(checked_at: i64, used: f64, resets_at: i64) -> Reading {
        Reading {
            checked_at: (checked_at / 1000) as u64,
            windows: vec![LimitWindow {
                checked_at: None,
                id: "five-hour".into(),
                label: "5-hour".into(),
                used_percent: Some(used),
                resets_at: (resets_at / 1000).into(),
                window_minutes: Some(300),
                model: None,
                bucket: "claude".into(),
            }],
            ..Reading::default()
        }
    }
    fn next(last: &Value, reading: Option<&Reading>, now: i64, read: bool) -> Step {
        step(last, 0, "claude", "opus", reading, now, read)
    }
    fn planned(at: i64, now: i64) -> Step {
        Step::Plan(json!({"at": iso(at), "changedAt": iso(now)}))
    }

    #[test]
    fn claude_names_a_reset_in_the_time_zone_it_gives() {
        assert_eq!(named_reset(LINE, "claude", noon()), Some(reset()));
        // A time of day already past is the next day's...
        let later = utc(2026, 10, 22, 17, 0);
        assert_eq!(
            named_reset(LINE, "claude", later),
            Some(utc(2026, 10, 23, 16, 50))
        );
        // ...unless it passed a moment before the stop, which the provider had not counted yet.
        assert_eq!(
            named_reset(LINE, "claude", reset() + 2 * MINUTE),
            Some(reset())
        );
        for (line, stopped, at) in [
            (
                "You've hit your session limit · resets 2pm (America/Sao_Paulo)",
                noon(),
                utc(2026, 10, 22, 17, 0),
            ),
            (
                "You've hit your weekly limit · resets Oct 25, 3pm (America/Sao_Paulo) · progress saved",
                noon(),
                utc(2026, 10, 25, 18, 0),
            ),
            (
                "Your usage resets Jan 3, 2027, 1:30am (UTC)",
                noon(),
                utc(2027, 1, 3, 1, 30),
            ),
            // A date of the next year names no year when it is less than a year away.
            (
                "You’re out of usage credits · resets Jan 3, 1pm (UTC)",
                utc(2026, 12, 30, 0, 0),
                utc(2027, 1, 3, 13, 0),
            ),
            // A clock that moves forward in the night: 3:30 is the summer time's.
            (
                "resets Mar 8, 3:30am (America/New_York)",
                utc(2026, 3, 1, 0, 0),
                utc(2026, 3, 8, 7, 30),
            ),
            // The last day of a month is followed by the next month's first.
            (
                "You've hit your session limit · resets 1:50pm (America/Sao_Paulo)",
                utc(2026, 10, 31, 17, 0),
                utc(2026, 11, 1, 16, 50),
            ),
        ] {
            assert_eq!(named_reset(line, "claude", stopped), Some(at), "{line}");
        }
    }

    #[test]
    fn codex_names_a_reset_on_this_computer_s_clock() {
        let zone = local_zone();
        let local =
            |day: i64, hour: i64, minute: i64| from_wall(2026, 10, day, hour, minute, &zone);
        let morning = local(22, 10, 0).unwrap();
        assert_eq!(
            named_reset(
                "You’ve hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 3:05 PM.",
                "codex",
                morning,
            ),
            local(22, 15, 5)
        );
        assert_eq!(
            named_reset(
                "You've hit your usage limit. Try again at Oct 25th, 2026 3:05 PM.",
                "codex",
                morning,
            ),
            local(25, 15, 5)
        );
    }

    #[test]
    fn a_line_without_a_reset_names_none() {
        for (line, provider) in [
            (
                "You've reached your Fable limit. Switch to another model to continue.",
                "claude",
            ),
            ("Your org is out of usage · contact your admin", "claude"),
            ("You've hit your usage limit. Try again later.", "codex"),
            (LINE, "codex"),
            (LINE, "gemini"),
            (
                "You've hit your session limit · resets 1:50pm (Moon/Tranquility)",
                "claude",
            ),
            (
                "You've hit your session limit · resets 13:50pm (UTC)",
                "claude",
            ),
        ] {
            assert_eq!(named_reset(line, provider, noon()), None, "{line}");
        }
    }

    #[test]
    fn a_chat_goes_on_only_after_a_reply_a_limit_stopped_that_plans_to() {
        let plan = json!({"at": iso(reset() + MINUTE), "changedAt": iso(noon())});
        let late = reset() + 5 * MINUTE;
        for (change, value) in [
            ("status", json!("complete")),
            ("status", json!("cancelled")),
            ("usageLimit", Value::Null),
            ("autoContinue", json!({"at": plan["at"], "off": true})),
            ("autoContinue", Value::Null),
        ] {
            let mut last = limited_reply(Some(plan.clone()), LINE);
            last[change] = value;
            assert_eq!(next(&last, None, late, false), Step::Wait, "{change}");
        }
        assert_eq!(
            next(&limited_reply(Some(plan), LINE), None, late, true),
            Step::Send
        );
    }

    #[test]
    fn a_plan_takes_the_later_of_the_line_s_reset_and_the_reading_s() {
        let last = limited_reply(Some(started_plan(noon())), LINE);
        let now = noon() + 1000;
        assert_eq!(
            next(&last, None, now, false),
            planned(reset() + MINUTE, now)
        );
        // The weekly limit is used up as well: the reading names its later reset.
        let weekly = utc(2026, 10, 25, 18, 0);
        assert_eq!(
            next(
                &last,
                Some(&reading(noon() - MINUTE, 100.0, weekly)),
                now,
                false
            ),
            planned(weekly + MINUTE, now)
        );
        // A reading from before the limit, with room left, does not move the line's reset earlier.
        assert_eq!(
            next(
                &last,
                Some(&reading(noon() - 9 * MINUTE, 97.0, reset())),
                now,
                false
            ),
            planned(reset() + MINUTE, now)
        );
    }

    #[test]
    fn a_reading_is_asked_for_when_nothing_names_a_reset() {
        let fable = "You've reached your Fable limit. Switch to another model to continue.";
        let last = limited_reply(Some(started_plan(noon())), fable);
        let before = reading(noon() - MINUTE, 40.0, reset());
        assert_eq!(next(&last, Some(&before), noon() + 1000, false), Step::Read);
        // A reading under way: the next look decides.
        assert_eq!(next(&last, Some(&before), noon() + 1000, true), Step::Wait);
        let off = |now: i64| Step::Plan(json!({"off": true, "changedAt": iso(now)}));
        // A reading since the stop that shows every limit with room names nothing to wait for,
        // nor does one that never comes.
        let now = noon() + 6000;
        assert_eq!(
            next(
                &last,
                Some(&reading(noon() + 5000, 40.0, reset())),
                now,
                false
            ),
            off(now)
        );
        let given_up = noon() + 10 * MINUTE;
        assert_eq!(next(&last, None, given_up, false), off(given_up));
        // A used-up limit in that reading names its reset.
        assert_eq!(
            next(
                &last,
                Some(&reading(noon() + 5000, 100.0, reset())),
                now,
                false
            ),
            planned(reset() + MINUTE, now)
        );
    }

    #[test]
    fn the_usage_is_read_again_when_the_time_comes() {
        let at = reset() + MINUTE;
        let last = limited_reply(Some(json!({"at": iso(at), "changedAt": iso(noon())})), LINE);
        assert_eq!(next(&last, None, at - 1000, false), Step::Wait);
        let now = at + 1000;
        // An older reading cannot tell.
        let old = reading(noon(), 100.0, reset());
        assert_eq!(next(&last, Some(&old), now, false), Step::Read);
        // The window that was used up began again.
        assert_eq!(
            next(
                &last,
                Some(&reading(at + 500, 0.0, reset() + 300 * MINUTE)),
                now,
                false
            ),
            Step::Send
        );
        // Still used up: the plan moves to the reset that reading names.
        let weekly = utc(2026, 10, 25, 18, 0);
        assert_eq!(
            next(&last, Some(&reading(at + 1000, 100.0, weekly)), now, false),
            planned(weekly + MINUTE, now)
        );
        // A reading that failed leaves it to the provider.
        assert_eq!(next(&last, Some(&old), now, true), Step::Send);
        // Without a reading, the old window's reset passed and Claude's refusal named it.
        let refused = Reading {
            refused: Some((reset() / 1000) as u64),
            ..reading(noon(), 50.0, reset())
        };
        assert_eq!(next(&last, Some(&refused), now, true), Step::Send);
        let refused = Reading {
            refused: Some((weekly / 1000) as u64),
            ..reading(noon(), 50.0, reset())
        };
        assert_eq!(
            next(&last, Some(&refused), now, true),
            planned(weekly + MINUTE, now)
        );
    }

    #[test]
    fn a_chat_held_for_the_user_never_goes_on_by_itself() {
        let at = reset() + MINUTE;
        let held = limited_reply(
            Some(json!({"at": iso(at), "held": true, "changedAt": iso(noon())})),
            LINE,
        );
        let now = at + 1000;
        assert_eq!(next(&held, None, at - 1000, false), Step::Wait);
        assert_eq!(
            next(
                &held,
                Some(&reading(now, 0.0, reset() + 300 * MINUTE)),
                now,
                false
            ),
            Step::Wait
        );
        assert_eq!(next(&held, None, now, true), Step::Wait);
        // Still used up: its time moves to that limit's reset, and it stays held.
        let weekly = utc(2026, 10, 25, 18, 0);
        assert_eq!(
            next(&held, Some(&reading(now, 100.0, weekly)), now, false),
            Step::Plan(json!({"at": iso(weekly + MINUTE), "held": true, "changedAt": iso(now)}))
        );
        // Held before its time was known, it is planned as any other, and stays held.
        let early = limited_reply(Some(json!({"held": true, "changedAt": iso(noon())})), LINE);
        let now = noon() + 1000;
        assert_eq!(
            next(&early, None, now, false),
            Step::Plan(json!({"at": iso(reset() + MINUTE), "held": true, "changedAt": iso(now)}))
        );
    }

    #[test]
    fn each_time_going_on_came_to_nothing_doubles_the_wait() {
        let user = |sent_by: Option<&str>| {
            let mut message = json!({"role": "user", "status": "complete", "blocks": [{"type": "markdown", "text": CONTINUE}]});
            if let Some(by) = sent_by {
                message["sentBy"] = by.into();
            }
            message
        };
        let nothing = || {
            let mut reply = limited_reply(Some(started_plan(reset() + 2 * MINUTE)), LINE);
            reply["blocks"] = json!([{"type": "activity", "text": "Connected"}]);
            reply
        };
        let first = || limited_reply(Some(json!({"at": iso(reset() + MINUTE)})), LINE);
        let count = |messages: Vec<Value>| {
            fruitless(|back| {
                messages
                    .len()
                    .checked_sub(back + 1)
                    .map(|index| messages[index].clone())
            })
        };
        assert_eq!(count(vec![user(None), first()]), 0);
        assert_eq!(
            count(vec![user(None), first(), user(Some("limit")), nothing()]),
            1
        );
        assert_eq!(
            count(vec![
                user(None),
                first(),
                user(Some("limit")),
                nothing(),
                user(Some("limit")),
                nothing()
            ]),
            2
        );
        // A reply that did something before the next limit starts the count again, and so does a
        // message of the user's own.
        let mut answered = nothing();
        answered["blocks"] = json!([{"type": "markdown", "text": "Half of the map is done."}]);
        assert_eq!(
            count(vec![user(None), first(), user(Some("limit")), answered]),
            0
        );
        assert_eq!(count(vec![user(None), first(), user(None), nothing()]), 0);
        let now = reset() + 2 * MINUTE + 1000;
        assert_eq!(
            step(&nothing(), 1, "claude", "opus", None, now, false),
            planned(reset() + 4 * MINUTE, now)
        );
    }

    #[test]
    fn only_the_limits_that_bind_a_chat_hold_it_back() {
        let now = noon();
        let window =
            |id: &str, minutes: u64, model: Option<&str>, bucket: &str, used: f64| LimitWindow {
                checked_at: None,
                id: id.into(),
                label: id.into(),
                used_percent: Some(used),
                resets_at: iso(reset()).into(),
                window_minutes: Some(minutes),
                model: model.map(Into::into),
                bucket: bucket.into(),
            };
        let claude = Reading {
            checked_at: 1,
            windows: vec![
                window("five_hour", 300, None, "claude", 12.0),
                window("seven_day", 10_080, None, "claude", 40.0),
                window("fable-weekly", 10_080, Some("fable"), "claude", 100.0),
            ],
            ..Reading::default()
        };
        assert_eq!(claude.exhausted_until("claude", "opus", now), None);
        assert_eq!(
            claude.exhausted_until("claude", "fable", now),
            Some(reset())
        );
        assert_eq!(claude.exhausted_until("claude", "", now), None);
        let by_default = Reading {
            default_model: Some("claude-fable-5-2".into()),
            ..claude.clone()
        };
        assert_eq!(by_default.exhausted_until("claude", "", now), Some(reset()));
        // A window that ended since its reading began again.
        assert_eq!(claude.exhausted_until("claude", "fable", reset() + 1), None);
        let codex = Reading {
            checked_at: 1,
            windows: vec![
                window("codex-primary", 10_080, None, "codex", 30.0),
                window(
                    "spark-primary",
                    300,
                    Some("GPT-6-Codex-Spark"),
                    "spark",
                    100.0,
                ),
            ],
            ..Reading::default()
        };
        assert_eq!(codex.exhausted_until("codex", "gpt-6-codex", now), None);
        // An account whose only limit is of 30 days waits for that one.
        let month = Reading {
            windows: vec![window("codex-primary", 43_200, None, "codex", 100.0)],
            ..codex.clone()
        };
        let until = month.exhausted_until("codex", "gpt-6-codex", now);
        assert_eq!(until, Some(reset()));
        assert_eq!(
            codex.exhausted_until("codex", "gpt-6-codex-spark", now),
            Some(reset())
        );
        // Without a reset, the account is asked again in a quarter of an hour.
        let mut unnamed = reading(noon(), 100.0, reset());
        unnamed.windows[0].resets_at = Value::Null;
        assert_eq!(
            unnamed.exhausted_until("claude", "opus", now),
            Some(now + 15 * MINUTE)
        );
    }
}
