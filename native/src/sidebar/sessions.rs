//! The starts of the desktop app, on any computer, which History groups chats by
//! (src/lib/app-sessions.ts): a chat belongs to the latest start at or before its newest message.
use crate::{
    format::{self, Look, Millis},
    model::{
        Row,
        settings::{AppSession, list_of},
    },
};
use gpui_kit::SharedString;
use serde_json::{Map, Value};
use std::{cmp::Ordering, collections::HashSet};

/// When a chat was last used: its newest message, or its creation for a fork not sent yet.
pub fn last_used(chat: &Row) -> Option<Millis> {
    let newest = chat.last().map(|message| &message.created_at);
    let times = [Some(&chat.created_at), newest];
    times
        .into_iter()
        .flatten()
        .filter_map(|time| format::parse(time))
        .max()
}

/// A start and when it was.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub at: Millis,
    pub session: AppSession,
}

/// The starts, the oldest first (`sessionTimeline`).
pub fn timeline(sessions: &[AppSession]) -> Vec<Start> {
    let starts = sessions.iter().filter_map(|session| {
        Some(Start {
            at: format::parse(&session.started_at)?,
            session: session.clone(),
        })
    });
    let mut starts: Vec<Start> = starts.collect();
    starts.sort_by(|a, b| {
        a.at.cmp(&b.at)
            .then_with(|| a.session.id.cmp(&b.session.id))
    });
    starts
}

/// The start a time belongs to: the latest at or before it.
pub fn at(starts: &[Start], time: Millis) -> Option<&Start> {
    let after = starts.partition_point(|start| start.at <= time);
    starts[..after].last()
}

/// The latest start of the app on any computer, or none before the first (`latestStart`).
pub fn latest(sessions: &[AppSession]) -> Option<Millis> {
    let starts = sessions.iter();
    starts
        .filter_map(|session| format::parse(&session.started_at))
        .max()
}

/// A start's heading: the day and time the app started.
pub fn label(at: Millis, now: Millis) -> String {
    format!("{}, {}", format::day(at, now), format::time(at, Look::Time))
}

/// Adds this start to the workspace's settings as they are saved (`recordAppSession`), `used` being
/// when each chat was last used. This installation's earlier starts that no chat was last used in
/// go, since History never shows them; another computer's stay, whose chats may still be on their
/// way.
pub fn record(
    raw: &mut Map<String, Value>,
    started: &AppSession,
    used: impl Iterator<Item = Millis>,
) {
    let sessions = list_of(raw, "appSessions");
    let known: Vec<AppSession> = sessions
        .iter()
        .filter_map(|session| serde_json::from_value(session.clone()).ok())
        .collect();
    if known.iter().any(|session| session.id == started.id) {
        return;
    }
    let starts = timeline(&known);
    let used: HashSet<&SharedString> = used
        .filter_map(|time| Some(&at(&starts, time)?.session.id))
        .collect();
    let empty: HashSet<&str> = known
        .iter()
        .filter(|session| {
            session.environment_id == started.environment_id && !used.contains(&session.id)
        })
        .map(|session| session.id.as_ref())
        .collect();
    sessions.retain(|session| {
        let id = session["id"].as_str();
        id.is_none_or(|id| !empty.contains(id))
    });
    sessions.extend(serde_json::to_value(started).ok());
    // Every device stores them in the same order, so equal lists compare equal as text.
    sessions.sort_by(|a, b| in_order(a).cmp(&in_order(b)));
}

fn in_order(session: &Value) -> impl Ord {
    let text = |name: &str| session[name].as_str().unwrap_or_default().to_owned();
    (format::parse(&text("startedAt")), text("id"))
}

/// The order of History's sections: the latest first, and what names no time last.
pub fn latest_first(a: Option<Millis>, b: Option<Millis>) -> Ordering {
    b.cmp(&a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, at: &str, computer: &str) -> AppSession {
        AppSession {
            id: id.to_owned().into(),
            environment_id: computer.to_owned().into(),
            started_at: at.to_owned().into(),
        }
    }

    #[test]
    fn a_time_belongs_to_the_latest_start_before_it() {
        let first = session("a", "2026-09-24T09:00:00.000Z", "pc");
        let second = session("b", "2026-09-25T09:00:00.000Z", "pc");
        let starts = timeline(&[second.clone(), first.clone()]);
        let id = |time: &str| {
            let time = format::parse(time).unwrap();
            at(&starts, time).map(|start| start.session.id.to_string())
        };
        assert_eq!(id("2026-09-25T11:00:00.000Z").as_deref(), Some("b"));
        assert_eq!(id("2026-09-24T09:00:00.000Z").as_deref(), Some("a"));
        assert_eq!(id("2026-09-24T23:59:00.000Z").as_deref(), Some("a"));
        assert_eq!(id("2026-09-23T20:00:00.000Z"), None);
        assert_eq!(
            latest(&[second, first]),
            format::parse("2026-09-25T09:00:00Z")
        );
        assert_eq!(latest(&[]), None);
    }

    #[test]
    fn a_start_is_recorded_once_and_empty_ones_before_it_go() {
        let used = session("used", "2026-09-24T09:00:00.000Z", "pc");
        let empty = session("empty", "2026-09-24T18:00:00.000Z", "pc");
        let elsewhere = session("elsewhere", "2026-09-24T20:00:00.000Z", "vps");
        let started = session("started", "2026-09-25T09:00:00.000Z", "pc");
        let mut raw = Map::new();
        raw.insert(
            "appSessions".into(),
            json!([elsewhere, empty, used, { "later": true }]),
        );
        let chat = format::parse("2026-09-24T09:05:00.000Z").unwrap();
        record(&mut raw, &started, [chat].into_iter());
        let ids = |raw: &Map<String, Value>| {
            let sessions = raw["appSessions"].as_array().unwrap().iter();
            sessions
                .filter_map(|session| session["id"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&raw), ["used", "elsewhere", "started"]);
        assert_eq!(raw["appSessions"].as_array().unwrap().len(), 4);
        // The same start again changes nothing.
        let before = raw.clone();
        record(&mut raw, &started, std::iter::empty());
        assert_eq!(raw, before);
        let mut none = Map::new();
        record(&mut none, &started, std::iter::empty());
        assert_eq!(ids(&none), ["started"]);
    }

    #[test]
    fn a_heading_names_the_day_and_the_time() {
        format::set_locale("en-US");
        let now = format::parse("2026-09-25T15:30:00Z").unwrap();
        let at = now - 2 * 3_600_000;
        assert_eq!(
            label(at, now),
            format!("Today, {}", format::time(at, Look::Time))
        );
        assert!(label(now - 24 * 3_600_000, now).starts_with("Yesterday, "));
    }
}
