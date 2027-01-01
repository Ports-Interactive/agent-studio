//! Usage as workflows read it: an account at a limit makes its agents wait until
//! the limit resets, and never stops a workflow (`Reading::exhausted_until`). Here is what the
//! orchestrator reads of an account's limits, and which of a computer's accounts a step that names
//! none takes: the rules of src/lib/workflow-usage.ts, src/lib/pace.ts (`quotaPace`) and
//! src/lib/account-balance.ts (`balancedAccount`). Change both together.
use super::js::{self, Answer};
use crate::{
    sends::limits::{reset_time, Reading},
    usage::LimitWindow,
};

const DAY: f64 = 86_400_000.0;

/// An account's limits as the orchestrator reads them: used share, reset and pace (`usageReport`).
pub fn report(reading: Option<&Reading>, provider: &str, model: &str, now: i64) -> Answer {
    let Some(reading) = reading else {
        return Answer::List(Vec::new());
    };
    let limits = reading.limits(provider, model);
    Answer::list(limits.into_iter().map(|window| {
        let pace = pace(window, reading.checked_at, now);
        let reset = reset_time(&window.resets_at);
        Answer::fields([
            ("limit", Some(window.label.clone().into())),
            ("usedPercent", Some(window.used_percent.into())),
            ("resetsAt", Some(reset.map(js::iso).into())),
            ("pace", Some(pace.into())),
        ])
    }))
}

/// How a limit's share used compares with what is expected of it at its reading (`quotaPace`), or
/// none for a reading that can no longer tell.
fn pace(window: &LimitWindow, read_at: u64, now: i64) -> Option<&'static str> {
    let now = now as f64;
    let used = window.used_percent.filter(|used| used.is_finite())?;
    let measured = window.checked_at.unwrap_or(read_at) as f64 * 1000.0;
    let reset = reset_time(&window.resets_at).map(|at| at as f64);
    // More than three minutes old, or read before a reset that passed.
    if now - measured > 180_000.0 || reset.is_some_and(|reset| now >= reset && measured < reset) {
        return None;
    }
    // Nothing left until its reset is used up, also where nobody can tell what is expected.
    if used >= 100.0 && reset.is_none_or(|reset| now < reset) {
        return Some("Used up");
    }
    let reset = reset?;
    let duration = window.window_minutes.unwrap_or(0) as f64 * 60_000.0;
    if duration <= 0.0
        || measured > now + 60_000.0
        || measured < reset - duration
        || measured >= reset
        || used < 0.0
    {
        return None;
    }
    let start = reset - duration;
    let share = |time: f64| (time - start) / duration * 100.0;
    let (over, under) = if duration > DAY {
        // The days until the reset, today's included, each ending at the reset's time of day. The
        // whole numbers one reads decide: 29% used where 29% is expected is neither.
        let until = reset - (days_until(reset, measured) - 1.0) * DAY;
        let (from, to) = (share(start.max(until - DAY)), share(until));
        (used.round() > to.round(), used.round() < from.round())
    } else {
        let off = used - share(measured);
        (off > 5.0 + 1e-6, off < -5.0 - 1e-6)
    };
    Some(if over {
        "Over pace"
    } else if under {
        "Under pace"
    } else {
        "On pace"
    })
}

/// The days from `time` until `reset`, the one under way included, each ending at the reset's time
/// of day.
fn days_until(reset: f64, time: f64) -> f64 {
    ((reset - time) / DAY).ceil().max(1.0)
}

// ---- The least used account ----------------------------------------------------------------------

/// Accounts whose room differs by no more than this many percentage points of share left count as
/// level and take turns.
const LEVEL_POINTS: f64 = 5.0;
/// An account on the last day of its week comes first while it has used less than this much of it.
const LAST_DAY_USED: f64 = 95.0;
/// What it must have left of its 5-hour limit for the new chat, in points, to come first.
const LAST_DAY_SHARE: f64 = 30.0;

/// An account a chat may start on.
#[derive(Clone, Debug, Default)]
pub struct Candidate {
    pub connection: String,
    /// The account's latest usage reading, when it has one.
    pub reading: Option<Reading>,
    /// Replies running on the account now, which go on using what is left of its limits.
    pub running: u64,
    /// When a reply last started on the account, in milliseconds, or 0 when none did.
    pub last_used: i64,
}

struct Standing<'a> {
    candidate: &'a Candidate,
    /// 0 is on the last day of its week with room, 1 has room, 2 reports no usage to compare, 3 has
    /// used a limit up.
    group: u8,
    /// What is left of the weekly limit, counted for the days until it resets, times the share of
    /// the 5-hour limit the new chat would have.
    room: f64,
    /// How far below the most room an account is still level.
    tolerance: f64,
    /// What is left of the 5-hour limit for the new chat, in points; unlimited without one.
    five_hour: f64,
    /// When a limit that is used up begins again.
    resumes: f64,
}

/// What a limit has for each day until it resets (`limitRoom`).
struct Room {
    minutes: Option<u64>,
    used: f64,
    reset: Option<f64>,
    weight: f64,
    /// A limit of several days is on the last of them.
    last_day: bool,
    room: f64,
}

fn limit_room(window: &LimitWindow, now: f64) -> Room {
    let reset = reset_time(&window.resets_at).map(|at| at as f64);
    let ended = reset.is_some_and(|reset| reset <= now);
    // A window that ended since its reading began again empty.
    let used = if ended {
        0.0
    } else {
        window.used_percent.unwrap_or(0.0)
    };
    let days = (window.window_minutes.unwrap_or(0) as f64 / 1440.0)
        .ceil()
        .max(1.0);
    let left = reset
        .filter(|_| !ended)
        .map(|reset| days.min(days_until(reset, now)));
    let weight = left.map_or(1.0, |left| days / left);
    Room {
        minutes: window.window_minutes,
        used,
        reset,
        weight,
        last_day: days > 1.0 && left == Some(1.0),
        room: (100.0 - used).max(0.0) * weight,
    }
}

fn standing<'a>(candidate: &'a Candidate, provider: &str, model: &str, now: f64) -> Standing<'a> {
    // The limits the chat's own usage bars show for this account and model.
    let limits: Vec<Room> = candidate
        .reading
        .iter()
        .flat_map(|reading| reading.limits(provider, model))
        .map(|window| limit_room(window, now))
        .collect();
    let five_hour = limits.iter().find(|limit| limit.minutes == Some(300));
    // The weekly limit the chat has least room on: a Claude Fable chat also has Fable's own.
    let weekly = limits
        .iter()
        .filter(|limit| limit.minutes == Some(10_080))
        .reduce(|least, limit| {
            if limit.room < least.room {
                limit
            } else {
                least
            }
        });
    let spent: Vec<&Room> = limits.iter().filter(|limit| limit.used >= 100.0).collect();
    // Claude also says so itself when it refuses a reply over an account-wide limit.
    let refused = candidate
        .reading
        .as_ref()
        .and_then(|reading| reading.refused)
        .map(|at| at as f64 * 1000.0)
        .filter(|at| *at > now);
    // What is left of the 5-hour limit is shared by the replies already running there and the new
    // chat.
    let sharing = candidate.running as f64 + 1.0;
    let five_hour_left = five_hour.map(|limit| limit.room / sharing);
    let share = five_hour_left.map_or(1.0, |left| left / 100.0);
    let last_day = weekly.is_some_and(|weekly| weekly.last_day && weekly.used < LAST_DAY_USED)
        && five_hour_left.is_none_or(|left| left >= LAST_DAY_SHARE);
    let known = five_hour.is_some() || weekly.is_some();
    Standing {
        candidate,
        group: if !spent.is_empty() || refused.is_some() {
            3
        } else if !known {
            2
        } else if last_day {
            0
        } else {
            1
        },
        room: if known {
            weekly.map_or(100.0, |weekly| weekly.room) * share
        } else {
            f64::NEG_INFINITY
        },
        tolerance: LEVEL_POINTS * weekly.map_or(1.0 / sharing, |weekly| weekly.weight * share),
        five_hour: five_hour_left.unwrap_or(f64::INFINITY),
        resumes: spent
            .iter()
            .map(|limit| limit.reset.unwrap_or(f64::INFINITY))
            .fold(refused.unwrap_or(0.0), f64::max),
    }
}

/// The account a new chat starts on, of those its agent has on its computer (`candidates`, in the
/// order the Agent picker lists them; `balancedAccount`): accounts on the last day of their week
/// while they have room, then the others with room, then those without a reading, then those with a
/// limit used up, of which the one that can answer again first. Accounts level with the one with
/// the most room take turns: the fewest replies running, then the most of the 5-hour limit left for
/// the chat, then the one used longest ago.
pub fn least_used<'a>(
    candidates: &'a [Candidate],
    provider: &str,
    model: &str,
    now: i64,
) -> Option<&'a str> {
    balanced(candidates, provider, model, now, None)
}

/// As `least_used`, for a chat that has the account `current` already: it keeps that one while no
/// other is better by more than the tolerance, so that it does not move with every reading.
pub fn balanced<'a>(
    candidates: &'a [Candidate],
    provider: &str,
    model: &str,
    now: i64,
    current: Option<&str>,
) -> Option<&'a str> {
    let standings: Vec<Standing> = candidates
        .iter()
        .map(|candidate| standing(candidate, provider, model, now as f64))
        .collect();
    let group = standings.iter().map(|standing| standing.group).min()?;
    let mut level: Vec<&Standing> = standings.iter().filter(|s| s.group == group).collect();
    if group <= 1 {
        let most = level
            .iter()
            .map(|s| s.room)
            .fold(f64::NEG_INFINITY, f64::max);
        level.retain(|s| s.room >= most - s.tolerance);
    }
    let own = |s: &&&Standing| current == Some(s.candidate.connection.as_str());
    if let Some(kept) = level.iter().find(own) {
        return Some(&kept.candidate.connection);
    }
    let keys = |s: &Standing| {
        if group == 3 {
            [s.resumes, 0.0, 0.0]
        } else {
            [
                s.candidate.running as f64,
                -s.five_hour,
                s.candidate.last_used as f64,
            ]
        }
    };
    let chosen = level.into_iter().reduce(|best, other| {
        let (a, b) = (keys(best), keys(other));
        // The first of equals, in the picker's order.
        match a.partial_cmp(&b) {
            Some(std::cmp::Ordering::Greater) => other,
            _ => best,
        }
    })?;
    Some(&chosen.candidate.connection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const NOW: i64 = 1_766_000_000_000;

    fn window(minutes: u64, used: f64, resets_in: i64, model: Option<&str>) -> LimitWindow {
        LimitWindow {
            checked_at: None,
            id: format!("{minutes}-{}", model.unwrap_or_default()),
            label: if minutes == 300 { "5-hour" } else { "Weekly" }.into(),
            used_percent: Some(used),
            resets_at: Value::from((NOW + resets_in * 3_600_000) / 1000),
            window_minutes: Some(minutes),
            model: model.map(Into::into),
            bucket: "claude".into(),
        }
    }
    fn reading(windows: Vec<LimitWindow>) -> Option<Reading> {
        Some(Reading {
            checked_at: (NOW / 1000) as u64,
            windows,
            ..Reading::default()
        })
    }
    fn candidate(name: &str, reading: Option<Reading>, running: u64, last_used: i64) -> Candidate {
        Candidate {
            connection: name.into(),
            reading,
            running,
            last_used,
        }
    }

    #[test]
    fn the_account_furthest_behind_in_its_week_is_taken_while_its_5_hour_limit_has_room() {
        let pick = |candidates: &[Candidate]| {
            least_used(candidates, "claude", "opus", NOW).map(str::to_owned)
        };
        let ahead = || {
            reading(vec![
                window(300, 10.0, 3, None),
                window(10_080, 80.0, 100, None),
            ])
        };
        let behind = || {
            reading(vec![
                window(300, 10.0, 3, None),
                window(10_080, 20.0, 100, None),
            ])
        };
        let two = [
            candidate("a", ahead(), 0, 0),
            candidate("b", behind(), 0, 0),
        ];
        assert_eq!(pick(&two).as_deref(), Some("b"));
        // Its replies share what is left of its 5-hour limit.
        let busy = [
            candidate("a", ahead(), 0, 0),
            candidate("b", behind(), 4, 0),
        ];
        assert_eq!(pick(&busy).as_deref(), Some("a"));
        // An account with a limit used up comes after one nothing is known of.
        let spent = reading(vec![window(300, 100.0, 3, None)]);
        let unknown = [
            candidate("a", spent.clone(), 0, 0),
            candidate("b", None, 2, 0),
        ];
        assert_eq!(pick(&unknown).as_deref(), Some("b"));
        let later = reading(vec![window(10_080, 100.0, 50, None)]);
        let both = [candidate("a", later, 0, 0), candidate("b", spent, 0, 0)];
        assert_eq!(pick(&both).as_deref(), Some("b"));
        // Level accounts take turns: the one that answered longest ago.
        let level = [
            candidate("a", behind(), 0, 9),
            candidate("b", behind(), 0, 5),
        ];
        assert_eq!(pick(&level).as_deref(), Some("b"));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn an_orchestrator_reads_each_limit_with_its_pace() {
        let reading = reading(vec![
            window(300, 90.0, 2, None),
            window(10_080, 10.0, 24, None),
        ])
        .unwrap();
        let report = report(Some(&reading), "claude", "", NOW).pretty();
        let report: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(
            report,
            json!([
                {"limit": "5-hour", "usedPercent": 90, "resetsAt": js::iso(NOW + 7_200_000), "pace": "Over pace"},
                {"limit": "Weekly", "usedPercent": 10, "resetsAt": js::iso(NOW + 86_400_000), "pace": "Under pace"},
            ])
        );
        // A reading more than three minutes old says nothing of the pace.
        let old = report_at(&reading, NOW + 200_000);
        assert_eq!(old[0]["pace"], Value::Null);
    }
    fn report_at(reading: &Reading, now: i64) -> Value {
        serde_json::from_str(&report(Some(reading), "claude", "", now).pretty()).unwrap()
    }
}
