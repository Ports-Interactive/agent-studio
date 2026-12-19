//! Plan an automatic continuation. Only the native executor applies the
//! returned actions, and only while the same conversation and account remain.
use crate::{
    DateLabels, DateStyle, SETTLE, UsageSnapshot, display::local, exhausted_until, limited_reply,
    named_reset, pace::DAY, windows::date_ms,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use studio_domain::{Block, Chat, Fleet, Message, Properties, Role, Status, iso};

mod target;
pub use target::{ResetTarget, scheduled_step};

pub const CONTINUE_TEXT: &str = "Continue where you left off.";
pub const SYNTHETIC_MODEL: &str = "<synthetic>";
const READING_WAIT: u64 = 10 * 60_000;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct UsageLimit {
    pub revision: u64,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoContinue {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_at: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

pub fn claude_limit_line(text: &str) -> bool {
    let line = text.trim().replace('’', "'");
    [
        "You've hit your",
        "You've reached your",
        "You're out of usage credits",
        "You're out of extra usage",
        "Your org is out of usage",
        "Your seat type doesn't include usage",
        "Your seat type doesn't include extra usage",
        "Your usage allocation has been disabled",
        "Your group's usage limit is set to",
    ]
    .iter()
    .any(|s| line.starts_with(s))
        || line.starts_with("Fable ")
            && line
                .chars()
                .take(64)
                .collect::<String>()
                .contains(" requires usage credits.")
}

pub fn reply_usage_limit(message: &Message) -> Option<UsageLimit> {
    if message.role != Role::Assistant || message.status == Status::Complete {
        return None;
    }
    if let Some(limit) = message.get("usageLimit").as_object() {
        let revision = limit.get("revision")?.as_u64()?;
        let text = limit.get("text")?.as_str()?.to_owned();
        return (!text.is_empty() && revision <= 9_007_199_254_740_991)
            .then_some(UsageLimit { revision, text });
    }
    if message.get("usage")["model"] != SYNTHETIC_MODEL {
        return None;
    }
    message.blocks.iter().rev().find_map(|block| {
        if let Block::Activity {
            text,
            progress: Some(_),
            ..
        } = block.as_ref()
            && claude_limit_line(text)
        {
            Some(UsageLimit {
                revision: 0,
                text: text.trim().to_owned(),
            })
        } else {
            None
        }
    })
}

pub fn auto_continue(message: &Message) -> Option<AutoContinue> {
    serde_json::from_value(message.get("autoContinue").clone()).ok()
}

pub fn started_plan(now: u64) -> AutoContinue {
    AutoContinue {
        changed_at: Some(iso(now)),
        ..Default::default()
    }
}
pub fn waiting_plan(chat: &Chat) -> Option<&str> {
    let value = limited_reply(chat)?.get("autoContinue");
    value["at"]
        .as_str()
        .filter(|s| !s.is_empty() && value["off"] != true && value["held"] != true)
}
pub fn held_until(chat: &Chat) -> Option<&str> {
    let value = limited_reply(chat)?.get("autoContinue");
    value["at"]
        .as_str()
        .filter(|s| !s.is_empty() && value["off"] != true && value["held"] == true)
}
pub fn goes_on_by_itself(chat: &Chat) -> bool {
    limited_reply(chat)
        .and_then(auto_continue)
        .is_some_and(|plan| !plan.off && !plan.held)
}
pub fn held_plan(mut plan: AutoContinue) -> AutoContinue {
    if !plan.off {
        plan.held = true;
    }
    plan
}

pub fn drives_continue(
    chat: &Chat,
    fleet: &Fleet,
    local_environment: Option<&str>,
    workflow_chat: bool,
) -> bool {
    let Some(local) = local_environment else {
        return false;
    };
    if workflow_chat {
        return false;
    }
    let place = if let Some(connection) = chat.settings.connection_id.as_deref() {
        fleet
            .connection(connection)
            .map(|c| c.environment_id.as_str())
    } else {
        chat.location.as_ref().map(|l| l.target())
    };
    place.is_some_and(|id| {
        fleet
            .environment(id)
            .and_then(|e| e.get("discoveredOn").as_str())
            .unwrap_or(id)
            == local
    })
}

/// Guard mutations against a late callback for an earlier reply. The owning
/// application still marks the chat dirty after a successful change.
pub fn apply_plan(chat: &mut Chat, reply_id: &str, plan: AutoContinue) -> bool {
    let Some(reply) = limited_reply(chat).filter(|r| r.id == reply_id) else {
        return false;
    };
    let old = auto_continue(reply);
    if old.as_ref().is_some_and(|p| {
        p.off || (!plan.off && (p.held && !plan.held || p.changed_at > plan.changed_at))
    }) || old.as_ref() == Some(&plan)
    {
        return false;
    }
    let reply = Arc::make_mut(chat.messages.last_mut().unwrap());
    reply.extra.insert("autoContinue".into(), json!(plan));
    true
}
pub fn plan_continue(chat: &mut Chat, reply_id: &str, now: u64, workflow_chat: bool) -> bool {
    if workflow_chat
        || limited_reply(chat)
            .is_none_or(|r| r.flag("compact") || r.get("autoContinue").is_object())
    {
        return false;
    }
    apply_plan(chat, reply_id, started_plan(now))
}
pub fn hold_continue(chat: &mut Chat) -> bool {
    let Some(reply) = limited_reply(chat) else {
        return false;
    };
    let Some(plan) = auto_continue(reply) else {
        return false;
    };
    let id = reply.id.clone();
    apply_plan(chat, &id, held_plan(plan))
}
pub fn cancel_continue(chat: &mut Chat, reply_id: &str, now: u64) -> bool {
    let Some(mut plan) = limited_reply(chat).and_then(auto_continue) else {
        return false;
    };
    plan.off = true;
    plan.changed_at = Some(iso(now));
    apply_plan(chat, reply_id, plan)
}

pub fn fruitless_continues(messages: &[Arc<Message>]) -> usize {
    messages
        .rchunks_exact(2)
        .take_while(|pair| {
            let (sent, reply) = (&pair[0], &pair[1]);
            sent.role == Role::User
                && sent.string("sentBy") == "limit"
                && reply_usage_limit(reply).is_some()
                && reply.blocks.iter().all(|b| {
                    matches!(
                        b.as_ref(),
                        Block::Activity {
                            tool: None,
                            progress: None,
                            ..
                        }
                    )
                })
        })
        .count()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContinueStep {
    Wait,
    Read,
    Plan(AutoContinue),
    Send,
}

impl Serialize for ContinueStep {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ContinueStep::Wait => json!({"kind":"wait"}),
            ContinueStep::Read => json!({"kind":"read"}),
            ContinueStep::Send => json!({"kind":"send"}),
            ContinueStep::Plan(plan) => json!({"kind":"plan","plan":plan}),
        }
        .serialize(serializer)
    }
}

pub fn continue_step(
    chat: &Chat,
    snapshot: Option<&UsageSnapshot>,
    now: u64,
    read: bool,
) -> ContinueStep {
    let Some(reply) = limited_reply(chat) else {
        return ContinueStep::Wait;
    };
    let Some(plan) = auto_continue(reply).filter(|p| !p.off) else {
        return ContinueStep::Wait;
    };
    let checked = snapshot.map_or(0, |s| s.checked_at.saturating_mul(1000));
    let stopped = plan
        .changed_at
        .as_deref()
        .and_then(date_ms)
        .filter(|t| *t != 0)
        .or_else(|| date_ms(&reply.created_at).filter(|t| *t != 0))
        .unwrap_or(now);
    let after = |reset: u64| {
        let delay = SETTLE << fruitless_continues(&chat.messages).min(5);
        ContinueStep::Plan(AutoContinue {
            at: Some(iso(reset.max(stopped).saturating_add(delay))),
            held: plan.held,
            ..started_plan(now)
        })
    };
    let Some(at) = plan.at.as_deref().and_then(date_ms) else {
        let notice = reply_usage_limit(reply)
            .and_then(|v| named_reset(&v.text, chat.settings.provider, stopped));
        if let Some(reset) = exhausted_until(snapshot, &chat.settings, now).max(notice) {
            return after(reset);
        }
        if checked >= stopped || now.saturating_sub(stopped) >= READING_WAIT {
            return ContinueStep::Plan(AutoContinue {
                off: true,
                ..started_plan(now)
            });
        }
        return if read {
            ContinueStep::Wait
        } else {
            ContinueStep::Read
        };
    };
    if now < at {
        return ContinueStep::Wait;
    }
    if checked < at && !read {
        return ContinueStep::Read;
    }
    if let Some(until) = exhausted_until(snapshot, &chat.settings, now) {
        after(until)
    } else if plan.held {
        ContinueStep::Wait
    } else {
        ContinueStep::Send
    }
}

pub fn continue_label(at: &str, now: u64) -> String {
    let waiting = "Waiting to continue";
    let Some(time) = date_ms(at).filter(|at| *at > now) else {
        return waiting.into();
    };
    let (Some(date), Some(today)) = (local(time), local(now)) else {
        return waiting.into();
    };
    let labels = DateLabels::default();
    let clock = labels.zoned(&date, DateStyle::Time);
    if date.date() == today.date() {
        return format!("Continues at {clock}");
    }
    let day = labels.zoned(
        &date,
        if time - now < 6 * DAY {
            DateStyle::Weekday
        } else {
            DateStyle::MonthDay
        },
    );
    format!("Continues {day} at {clock}")
}
pub fn limit_notes(chat: &Chat, now: u64) -> Vec<String> {
    let mut notes = vec!["Usage limit reached".into()];
    if let Some(at) = waiting_plan(chat) {
        notes.push(continue_label(at, now));
    }
    notes
}
