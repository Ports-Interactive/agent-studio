//! Compacting an idle Claude chat before its prompt cache expires, by the rules of
//! src/lib/idle-compact.ts, which the window followed before the app took it over
//! (docs/decisions/one-core.md) and still shows the time by. Change both together.
use crate::background_work::OwnTurns;
use crate::cut_off;
use crate::relay_sync::json::{get, number, same_opt, text, time, truthy};
use serde_json::Value;

/// Only the hour's cache outlasts a reader's pause; five minutes pass before a compaction pays.
const HOUR: f64 = 3600.0;
/// How far into the cache's lifetime an idle chat compacts, as Claude Code's own does.
const DUE: f64 = 0.9;
/// The latest a compaction starts before the cache lapses: its request must read the cache first,
/// and the cache was refreshed moments before the reading's time, as the request began.
const MARGIN_MS: f64 = 3.0 * 60_000.0;

/// When an idle chat compacts, in milliseconds: from `due`, until `until`, after which its cache
/// may be gone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub due: i64,
    pub until: i64,
}

impl Plan {
    /// Whether a compaction planned so starts now (`idleCompactDue`).
    pub fn now(&self, now: i64) -> bool {
        now >= self.due && now < self.until
    }
}

/// What a chat is like between replies, as far as compacting it goes.
pub struct Chat<'a> {
    pub archived: bool,
    /// A rewind of it can still be undone.
    pub rewound: bool,
    pub settings: &'a Value,
    /// Its last message.
    pub last: &'a Value,
}

/// The prompt cache a reply left: when its request began, in milliseconds, and how long the cache
/// lasts from then, in seconds (`cacheOf`).
fn cache_of(usage: Option<&Value>) -> Option<(f64, f64)> {
    let cache = get(usage?, "cache")?;
    let at = time(text(cache, "at"));
    let ttl = number(cache.get("ttl")).filter(|ttl| *ttl > 0.0)?;
    at.is_finite().then_some((at, ttl))
}

/// The prompt cache of a chat as its last reply left it, or as the turns its CLI began by itself
/// since then did (`chatCache`). A compaction replaced whatever was cached before it.
fn cache(last: &Value, own: Option<&OwnTurns>) -> Option<(f64, f64)> {
    let left = if truthy(last.get("compact")) || own.is_some_and(|own| own.compacted) {
        None
    } else {
        cache_of(get(last, "usage"))
    };
    let requested = time(own.and_then(|own| own.requested.as_deref()));
    let ttl = own
        .and_then(|own| own.ttl)
        .filter(|ttl| *ttl > 0)
        .map(|ttl| ttl as f64)
        .or(left.map(|(_, ttl)| ttl));
    // Only a request after the reply's: those turns are forgotten as a reply begins.
    let since = left.map_or_else(|| time(text(last, "createdAt")), |(at, _)| at);
    match ttl {
        Some(ttl) if requested > since => Some((requested, ttl)),
        _ => left,
    }
}

/// When an idle chat compacts before its prompt cache expires, or none when it does not
/// (`idleCompactPlan`): an Active Claude chat whose last message is a reply that ended, not a
/// compaction nor one a stop cut off, which its chat goes on from, with at least `tokens` of context and the hour's cache, whose next message would go
/// out with exactly that reply's settings, since another process, model or thinking budget misses
/// the cache. The turns its CLI began by itself since that reply (`own`) count as its requests do;
/// a chat whose CLI is in one is not idle, and one that compacted left a smaller context than the
/// reply measured.
pub fn plan(chat: &Chat, tokens: f64, own: Option<&OwnTurns>) -> Option<Plan> {
    if chat.archived || chat.rewound || text(chat.settings, "provider") != Some("claude") {
        return None;
    }
    if own.is_some_and(|own| own.running || own.compacted) {
        return None;
    }
    let last = chat.last;
    let input = get(last, "usage")
        .and_then(|usage| number(usage.get("contextInput")))
        .unwrap_or(0.0);
    if text(last, "role") != Some("assistant")
        || truthy(last.get("compact"))
        || cut_off::of(last).is_some()
        || !matches!(text(last, "status"), Some("complete" | "cancelled"))
        || get(last, "settings").is_none()
        || !same_opt(last.get("settings"), Some(chat.settings))
        || input < tokens
    {
        return None;
    }
    let (at, ttl) = cache(last, own)?;
    (ttl >= HOUR).then_some(Plan {
        due: (at + ttl * 1000.0 * DUE) as i64,
        until: (at + ttl * 1000.0 - MARGIN_MS) as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sends::limits::iso;
    use serde_json::json;

    const MINUTE: i64 = 60_000;
    /// 2026-12-06T15:00:00Z.
    const AT: i64 = 1_796_569_200_000;

    fn settings() -> Value {
        json!({"provider": "claude", "model": "opus", "reasoning": "high", "instructions": "", "connectionId": "one"})
    }
    fn reply() -> Value {
        json!({
            "role": "assistant", "status": "complete", "createdAt": iso(AT - 5 * MINUTE),
            "settings": settings(),
            "usage": {"contextInput": 250_000, "cache": {"at": iso(AT), "ttl": 3600}},
        })
    }
    fn with(change: impl FnOnce(&mut Value)) -> Value {
        let mut reply = reply();
        change(&mut reply);
        reply
    }
    fn planned(last: &Value, tokens: f64, own: Option<&OwnTurns>) -> Option<Plan> {
        let settings = settings();
        plan(
            &Chat {
                archived: false,
                rewound: false,
                settings: &settings,
                last,
            },
            tokens,
            own,
        )
    }
    fn own(requested: Option<i64>) -> OwnTurns {
        OwnTurns {
            running: false,
            requested: requested.map(iso),
            ttl: Some(3600),
            compacted: false,
        }
    }

    #[test]
    fn a_chat_compacts_between_54_and_57_minutes_after_its_last_request() {
        let plan = planned(&reply(), 200_000.0, None).unwrap();
        assert_eq!(
            plan,
            Plan {
                due: AT + 54 * MINUTE,
                until: AT + 57 * MINUTE
            }
        );
        assert!(!plan.now(AT + 53 * MINUTE) && plan.now(AT + 54 * MINUTE));
        assert!(plan.now(AT + 56 * MINUTE) && !plan.now(AT + 57 * MINUTE));
        // The context Settings names.
        assert!(planned(&reply(), 250_000.0, None).is_some());
        assert!(planned(&reply(), 300_000.0, None).is_none());
    }

    #[test]
    fn only_an_active_claude_chat_at_rest_compacts() {
        for (last, compacts) in [
            (with(|r| r["status"] = "cancelled".into()), true),
            (with(|r| r["status"] = "running".into()), false),
            (with(|r| r["status"] = "error".into()), false),
            (with(|r| r["compact"] = true.into()), false),
            (
                with(|r| r["cutOff"] = json!({"at": iso(AT), "by": "computer", "saved": true})),
                false,
            ),
            (with(|r| r["role"] = "user".into()), false),
            (with(|r| r["settings"] = Value::Null), false),
            (with(|r| r["settings"]["model"] = "sonnet".into()), false),
            (with(|r| r["settings"]["fastMode"] = true.into()), false),
            (with(|r| r["usage"]["cache"]["ttl"] = 300.into()), false),
            (with(|r| r["usage"]["cache"] = Value::Null), false),
            (with(|r| r["usage"]["contextInput"] = Value::Null), false),
        ] {
            assert_eq!(planned(&last, 1.0, None).is_some(), compacts, "{last}");
        }
        let settings = settings();
        let last = reply();
        for (archived, rewound) in [(true, false), (false, true)] {
            let chat = Chat {
                archived,
                rewound,
                settings: &settings,
                last: &last,
            };
            assert!(plan(&chat, 1.0, None).is_none());
        }
        let mut codex = settings.clone();
        codex["provider"] = "codex".into();
        let last = with(|r| r["settings"] = codex.clone());
        let chat = Chat {
            archived: false,
            rewound: false,
            settings: &codex,
            last: &last,
        };
        assert!(plan(&chat, 1.0, None).is_none());
    }

    #[test]
    fn the_turns_a_cli_begins_by_itself_count_as_its_requests_do() {
        // Each of their requests refreshes the cache.
        let later = own(Some(AT + 47 * MINUTE));
        assert_eq!(
            planned(&reply(), 1.0, Some(&later)).unwrap().due,
            AT + 101 * MINUTE
        );
        // Requests from before the reply's latest, or none yet, leave the reply's.
        for earlier in [own(Some(AT - MINUTE)), own(None)] {
            assert_eq!(
                planned(&reply(), 1.0, Some(&earlier)).unwrap().due,
                AT + 54 * MINUTE
            );
        }
        // One that wrote nothing keeps the lifetime the reply's gave.
        let unwritten = OwnTurns {
            ttl: None,
            ..own(Some(AT + 47 * MINUTE))
        };
        assert_eq!(
            planned(&reply(), 1.0, Some(&unwritten)).unwrap().due,
            AT + 101 * MINUTE
        );
        // A chat whose CLI works by itself is not idle, and one such a turn compacted is done.
        for stops in [
            OwnTurns {
                running: true,
                ..own(None)
            },
            OwnTurns {
                compacted: true,
                ..own(Some(AT + MINUTE))
            },
            OwnTurns {
                ttl: Some(300),
                ..own(Some(AT + MINUTE))
            },
        ] {
            assert!(planned(&reply(), 1.0, Some(&stops)).is_none());
        }
    }
}
