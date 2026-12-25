//! The usage limit that stopped a chat (src/lib/usage-limits.ts, limit-resets.ts and
//! auto-continue.ts): its words, until when it holds the chat back, when the chat goes on by itself,
//! and what is said of it. Until then a chat waits for its limit rather than for its user: its row
//! shows the limit's icon, and no pending count counts it.
use super::{
    AutoContinue, Block, ChatSettings, HasModel, Message, Provider, Row, Status,
    accounts::{UsageKey, UsageSnapshot},
};
use crate::format::{self, Look, Millis};
use agent_studio_core::{
    protocol::usage_limit::{SYNTHETIC_MODEL, claude_line},
    sends::limits::{Reading, named_reset},
    usage::LimitWindow,
};
use gpui_kit::{App, SharedString};

/// How long after a reset a chat goes on, so the provider counts the new window by then.
const SETTLE: Millis = 60_000;
/// A chat that has not gone on this long after its plan's time waits for something other than its
/// limit: its account to be signed in, or its computer to be on.
const LATE: Millis = 5 * 60_000;
/// Until something nobody knows the time of.
pub const FOREVER: Millis = Millis::MAX;

/// What an account said of its limits, as the core reads it.
pub fn reading(snapshot: &UsageSnapshot) -> Reading {
    let windows = snapshot.windows.iter().map(|window| LimitWindow {
        checked_at: window.checked_at.map(|at| at as u64),
        id: window.id.to_string(),
        label: window.label.to_string(),
        used_percent: window.used_percent,
        resets_at: window.resets_at.clone(),
        window_minutes: window.window_minutes.map(|minutes| minutes as u64),
        model: window.model.as_ref().map(ToString::to_string),
        bucket: window.bucket.to_string(),
    });
    let refused = snapshot.live.as_ref();
    let refused = refused.and_then(|live| live.limit_status.as_ref());
    // Over a limit of one model alone, the account still takes chats with another.
    let refused = refused.filter(|refused| {
        let limit = refused.limit_type.as_deref();
        refused.status == "rejected" && matches!(limit, Some("five_hour" | "seven_day"))
    });
    let refused = refused.and_then(|refused| refused.resets_at);
    Reading {
        checked_at: snapshot.checked_at as u64,
        windows: windows.collect(),
        default_model: snapshot.context.as_ref().map(|it| it.model.to_string()),
        refused: refused.map(|at| at as u64),
    }
}

/// Until when the account of `settings` has no room for a chat of theirs, as it last said
/// (`exhaustedUntil`).
pub fn exhausted_until(settings: &ChatSettings, cx: &App) -> Option<Millis> {
    let of = UsageKey {
        provider: settings.provider,
        connection: settings.connection_id.clone(),
        ..UsageKey::default()
    };
    let read = cx.model().accounts.read(cx).usage(&of).value?;
    let provider = settings.provider.id();
    reading(&read).exhausted_until(provider, &settings.model, format::now())
}

/// Whether a block is Claude Code's line about a limit, which replies saved before 2026-09-30 kept
/// as a comment (`savedLimitComment`).
pub fn is_saved_line(block: &Block) -> bool {
    matches!(block, Block::Activity(activity)
        if activity.progress.is_some() && claude_line(activity.text.trim()))
}

/// The limit that stopped a reply which has not completed, in its provider's words
/// (`replyUsageLimit`). Replies saved before 2026-09-30 name none, but kept Claude Code's line about
/// it, and the model it names its own messages with.
pub fn limit_of(message: &Message) -> Option<SharedString> {
    if !message.is_reply() || message.status == Status::Complete {
        return None;
    }
    if let Some(limit) = &message.usage_limit {
        return Some(limit.text.clone());
    }
    if message.usage.as_ref()?.model.as_deref() != Some(SYNTHETIC_MODEL) {
        return None;
    }
    let mut blocks = message.blocks.iter().rev();
    match blocks.find(|block| is_saved_line(block))? {
        Block::Activity(activity) => Some(activity.text.trim().to_owned().into()),
        _ => None,
    }
}

fn is_limited(reply: &Message) -> bool {
    reply.status == Status::Error && limit_of(reply).is_some()
}

/// The reply a chat waits to go on after: its last message, stopped by a usage limit.
pub fn limited_reply(chat: &Row) -> Option<&Message> {
    chat.last().filter(|last| is_limited(last))
}

fn on(plan: &AutoContinue) -> bool {
    plan.off != Some(true)
}

fn held(plan: &AutoContinue) -> bool {
    plan.held == Some(true)
}

/// When a plan goes on, once its time is known.
fn planned(plan: &AutoContinue) -> Option<Millis> {
    format::parse(plan.at.as_ref()?)
}

/// When a reply stopped.
fn stopped(reply: &Message) -> Option<Millis> {
    let began = format::parse(&reply.created_at)?;
    Some(began + reply.duration_ms.unwrap_or(0.) as Millis)
}

/// When the limit that stopped a reply resets, as its plan reckons it or the provider's line names
/// it. `provider` is its chat's, for a reply that did not record its own.
fn reset(reply: &Message, provider: Provider) -> Option<Millis> {
    if let Some(planned) = reply.auto_continue.as_ref().and_then(planned) {
        return Some(planned - SETTLE);
    }
    let agent = reply.settings.as_ref().map_or(provider, |own| own.provider);
    named_reset(&limit_of(reply)?, agent.id(), stopped(reply)?)
}

/// A chat's wait for the limit that stopped its reply: from then until it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wait {
    pub from: Millis,
    pub until: Millis,
}

/// The wait of a reply a usage limit stopped, which the limit's icon shows running out: until its
/// chat goes on by itself or, where it will not, until the limit resets (`limitWait`). None where
/// neither its plan nor the provider's line says when.
pub fn wait(reply: &Message, provider: Provider) -> Option<Wait> {
    let from = stopped(reply)?;
    let reset = reset(reply, provider)?;
    let goes_on = reply
        .auto_continue
        .as_ref()
        .is_some_and(|plan| on(plan) && !held(plan));
    Some(Wait {
        from,
        until: if goes_on { reset + SETTLE } else { reset },
    })
}

impl Wait {
    /// How much of it is left, in whole percent: some of it until it is over (`limitLeft`).
    pub fn left(self, now: Millis) -> u32 {
        if now >= self.until {
            return 0;
        }
        let left = 100. * (self.until - now) as f64 / (self.until - self.from) as f64;
        left.ceil().clamp(1., 100.) as u32
    }
}

/// Until when a usage limit holds a chat back, or none where none does (`limitedUntil`). One that
/// goes on by itself is held back until it does, or until it is late, and one that will not waits
/// for its user from the reset: one put away, one whose continuing was cancelled, a fork, and one
/// stopped in a /compact. Where nothing names a reset, a chat in use is held back until its user
/// goes on with it (`FOREVER`), as is one whose time is still being worked out.
pub fn limited_until(chat: &Row) -> Option<Millis> {
    let reply = limited_reply(chat)?;
    // A compaction run while the chat was idle leaves it as the reply before it did.
    if reply.idle_compact {
        return None;
    }
    if let Some(plan) = reply.auto_continue.as_ref().filter(|plan| on(plan)) {
        return Some(match planned(plan) {
            None => FOREVER,
            Some(at) if held(plan) => at - SETTLE,
            Some(at) => at + LATE,
        });
    }
    if chat.archived {
        return None;
    }
    Some(reset(reply, chat.settings.provider).unwrap_or(FOREVER))
}

/// Whether a usage limit holds the chat back now.
pub fn at_limit(chat: &Row, now: Millis) -> bool {
    limited_until(chat).is_some_and(|until| until > now)
}

/// The plan of a chat whose last message is `reply`, unless it was turned off.
fn plan(reply: &Message) -> Option<&AutoContinue> {
    let plan = reply.auto_continue.as_ref().filter(|plan| on(plan));
    plan.filter(|_| is_limited(reply))
}

/// When a chat goes on after the limit that stopped its last reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoesOn {
    pub at: Millis,
    /// Its user had put it away, and has it go on.
    pub held: bool,
}

/// When the chat whose last message is `reply` goes on, where its plan says (`waitingPlan`,
/// `heldUntil`).
pub fn continuation(reply: &Message) -> Option<GoesOn> {
    let plan = plan(reply)?;
    Some(GoesOn {
        at: planned(plan)?,
        held: held(plan),
    })
}

/// Whether a chat waits to go on by itself after the limit that stopped its last reply, its time
/// known or not yet: a start of the app leaves it in Active, since only its user puts it away.
pub fn goes_on(chat: &Row) -> bool {
    let plan = chat.last().and_then(plan);
    plan.is_some_and(|plan| !held(plan))
}

/// Whether the chat goes on by itself once a limit resets within `within`, or as soon as that time
/// is worked out, which takes a moment.
pub fn goes_on_within(chat: &Row, within: Millis, now: Millis) -> bool {
    let plan = chat.last().and_then(plan).filter(|plan| !held(plan));
    plan.is_some_and(|plan| planned(plan).is_none_or(|at| at - SETTLE - now <= within))
}

/// When a chat held for its user can go on: from then it waits for them to continue or dismiss it.
pub fn held_until(chat: &Row) -> Option<Millis> {
    let goes_on = chat.last().and_then(continuation)?;
    goes_on.held.then_some(goes_on.at)
}

/// What a limit is called in few words, as `Fable weekly limit`, where its provider's text says it as
/// those do.
pub fn named(text: &str) -> Option<String> {
    let line = text.lines().next()?;
    let from = ["hit your ", "reached your "].into_iter().find_map(|before| {
        line.find(before).map(|at| at + before.len())
    })?;
    let name = line[from..].split(" limit").next().filter(|name| name.len() < 30)?;
    if line[from..].len() == name.len() || name.is_empty() {
        return None;
    }
    let mut letters = name.chars();
    let first = letters.next()?.to_uppercase();
    Some(format!("{first}{} limit", letters.as_str()))
}

/// What the limit that stopped a chat's last reply is called.
pub fn called(chat: &Row) -> String {
    let limit = chat.last().and_then(limit_of);
    let name = limit.and_then(|text| named(&text));
    name.unwrap_or("Usage limit".into())
}

/// What a chat's row says of its limit, in full.
pub fn notes(chat: &Row, now: Millis) -> Vec<String> {
    let goes_on = chat.last().and_then(continuation);
    let goes_on = goes_on.filter(|goes_on| !goes_on.held);
    let mut notes = vec![format!("{} reached", called(chat))];
    notes.extend(goes_on.map(|goes_on| continue_label(goes_on.at, now)));
    notes
}

/// When a chat goes on by itself, in words (`continueLabel`).
pub fn continue_label(at: Millis, now: Millis) -> String {
    if at <= now {
        return "Waiting to continue".into();
    }
    let clock = format::time(at, Look::Time);
    if format::start_of_day(at) == format::start_of_day(now) {
        return format!("Continues at {clock}");
    }
    // Within the week a weekday names the day without doubt; further on, the date does.
    let near = at - now < 6 * 86_400_000;
    let day = format::time(at, if near { Look::Weekday } else { Look::MonthDay });
    format!("Continues {day} at {clock}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const MINUTE: Millis = 60_000;
    const LINE: &str = "You've hit your session limit · resets 1:50pm (America/Sao_Paulo)";

    /// 12:00 in São Paulo, three hours behind UTC all year.
    fn noon() -> Millis {
        format::parse("2026-10-22T15:00:00Z").unwrap()
    }

    /// 13:50 there, when the line says the limit resets.
    fn reset_at() -> Millis {
        format::parse("2026-10-22T16:50:00Z").unwrap()
    }

    fn chat(messages: Value, archived: bool) -> Row {
        let chat = json!({
            "id": "a", "title": "Map generator", "archived": archived,
            "settings": { "provider": "claude", "model": "opus" },
            "messages": messages,
        });
        Row::read(serde_json::from_value(chat).unwrap())
    }

    fn said() -> Value {
        json!({ "id": "u", "role": "user", "createdAt": format::iso(noon() - 30 * MINUTE) })
    }

    /// It began half an hour before noon, where it stopped.
    fn limited(plan: Value, line: &str) -> Value {
        let mut reply = json!({
            "id": "r", "role": "assistant", "status": "error", "runId": "run",
            "createdAt": format::iso(noon() - 30 * MINUTE), "durationMs": 30 * MINUTE,
            "usageLimit": { "revision": 1, "text": line },
        });
        if !plan.is_null() {
            reply["autoContinue"] = plan;
        }
        reply
    }

    fn planned_plan() -> Value {
        json!({ "at": format::iso(reset_at() + MINUTE), "changedAt": format::iso(noon()) })
    }

    fn with(mut plan: Value, field: &str) -> Value {
        plan[field] = true.into();
        plan
    }

    fn until(plan: Value, archived: bool) -> Option<Millis> {
        limited_until(&chat(json!([said(), limited(plan, LINE)]), archived))
    }

    #[test]
    fn a_limit_is_named_by_the_reply_it_stopped() {
        let reply = |more: Value| -> Message {
            let mut reply = limited(Value::Null, LINE);
            let more = more.as_object().unwrap().clone();
            reply.as_object_mut().unwrap().extend(more);
            serde_json::from_value(reply).unwrap()
        };
        assert_eq!(limit_of(&reply(json!({}))).as_deref(), Some(LINE));
        assert_eq!(limit_of(&reply(json!({ "status": "complete" }))), None);
        // Before 2026-09-30 it was the last comment of Claude Code's own.
        let saved = json!({
            "usageLimit": null, "usage": { "model": "<synthetic>" },
            "blocks": [{ "type": "activity", "text": LINE.replace('\'', "’"),
                "progress": { "id": "p", "revision": 1 } }],
        });
        let line = limit_of(&reply(saved.clone())).unwrap();
        assert!(line.starts_with("You’ve hit"), "{line}");
        let mut ran = saved;
        ran["usage"]["model"] = "claude-opus-5".into();
        assert_eq!(limit_of(&reply(ran)), None);
    }

    #[test]
    fn a_limit_holds_a_chat_back_until_it_goes_on() {
        let waiting = chat(json!([said(), limited(planned_plan(), LINE)]), false);
        assert!(at_limit(&waiting, reset_at() + MINUTE));
        // Its computer reads the account's usage again first, which takes a moment.
        assert_eq!(limited_until(&waiting), Some(reset_at() + 6 * MINUTE));
        assert!(!at_limit(&waiting, reset_at() + 6 * MINUTE));
        assert!(goes_on(&waiting));
        let wait = reset_at() - noon();
        assert!(goes_on_within(&waiting, wait, noon()));
        assert!(!goes_on_within(&waiting, wait - 1, noon()));
        let unknown = json!([said(), limited(json!({ "changedAt": "x" }), LINE)]);
        assert!(goes_on_within(&chat(unknown, false), 0, noon()));
        // Until its time is worked out, nothing says how long that is.
        assert_eq!(until(json!({ "changedAt": "x" }), false), Some(FOREVER));
        // Sent on, or written to by the user, it is as any other chat.
        for sent_by in [json!("limit"), Value::Null] {
            let next = json!({ "id": "n", "role": "user", "sentBy": sent_by });
            let row = chat(json!([said(), limited(planned_plan(), LINE), next]), false);
            assert_eq!(limited_until(&row), None);
        }
    }

    #[test]
    fn one_that_will_not_go_on_waits_only_for_the_reset() {
        let off = with(planned_plan(), "off");
        assert_eq!(until(off, false), Some(reset_at()));
        // Cancelled before its time was worked out, or never planned, the line names the reset.
        let early = json!({ "off": true, "changedAt": "x" });
        assert_eq!(until(early.clone(), false), Some(reset_at()));
        assert_eq!(until(Value::Null, false), Some(reset_at()));
        // A reply that ran for hours stopped after a time of day the line names again tomorrow.
        let mut long = limited(Value::Null, LINE);
        long["durationMs"] = (4 * 60 * MINUTE).into();
        let row = chat(json!([said(), long]), false);
        assert_eq!(limited_until(&row), Some(reset_at() + 24 * 60 * MINUTE));
        // Where nothing names one, it is held back until its user goes on.
        let unnamed = "You've reached your Fable limit. Switch to another model to continue.";
        for plan in [Value::Null, early] {
            let row = chat(json!([said(), limited(plan, unnamed)]), false);
            assert_eq!(limited_until(&row), Some(FOREVER));
        }
    }

    #[test]
    fn one_put_away_waits_for_its_user_from_the_reset() {
        let held = with(planned_plan(), "held");
        assert_eq!(until(held.clone(), true), Some(reset_at()));
        let unknown = json!({ "changedAt": "x", "held": true });
        assert_eq!(until(unknown, true), Some(FOREVER));
        // Dismissed, or ended at a limit long ago, a chat in History waits for nothing.
        assert_eq!(until(with(held.clone(), "off"), true), None);
        assert_eq!(until(Value::Null, true), None);
        let row = chat(json!([said(), limited(held, LINE)]), true);
        assert_eq!(held_until(&row), Some(reset_at() + MINUTE));
        assert!(!goes_on(&row));
        // What its card says of it, unless the user turned it off.
        let goes_on = |plan: Value| {
            let row = chat(json!([said(), limited(plan, LINE)]), false);
            continuation(row.last().unwrap()).map(|goes_on| (goes_on.at, goes_on.held))
        };
        let at = reset_at() + MINUTE;
        assert_eq!(goes_on(planned_plan()), Some((at, false)));
        assert_eq!(goes_on(with(planned_plan(), "held")), Some((at, true)));
        assert_eq!(goes_on(with(planned_plan(), "off")), None);
    }

    #[test]
    fn the_wait_runs_out_from_when_the_reply_stopped() {
        let wait_of = |plan: Value| {
            let row = chat(json!([said(), limited(plan, LINE)]), false);
            wait(row.last().unwrap(), Provider::Claude).unwrap()
        };
        let goes_on = Wait {
            from: noon(),
            until: reset_at() + MINUTE,
        };
        assert_eq!(wait_of(planned_plan()), goes_on);
        // Its time is the one the provider's line names until its computer worked it out.
        assert_eq!(wait_of(json!({ "changedAt": "x" })), goes_on);
        for plan in [
            with(planned_plan(), "off"),
            with(planned_plan(), "held"),
            Value::Null,
        ] {
            let stays = Wait {
                until: reset_at(),
                ..goes_on
            };
            assert_eq!(wait_of(plan), stays);
        }
        let wait = Wait {
            from: 0,
            until: 1000,
        };
        assert_eq!(
            [-5, 0, 1, 500, 999, 1000, 2000].map(|now| wait.left(now)),
            [100, 100, 100, 50, 1, 0, 0]
        );
    }

    #[test]
    fn a_row_says_when_its_chat_goes_on() {
        format::set_locale("en-US");
        let now = noon();
        let clock = |at: Millis| format::time(at, Look::Time);
        let row = chat(json!([said(), limited(planned_plan(), LINE)]), false);
        assert_eq!(
            notes(&row, now),
            [
                "Session limit reached".to_owned(),
                format!("Continues at {}", clock(reset_at() + MINUTE))
            ]
        );
        assert_eq!(notes(&row, reset_at() + MINUTE)[1], "Waiting to continue");
        let later = now + 2 * 86_400_000;
        assert_eq!(
            continue_label(later, now),
            format!("Continues Saturday at {}", clock(later))
        );
        let far = now + 11 * 86_400_000;
        assert_eq!(
            continue_label(far, now),
            format!("Continues Nov 2 at {}", clock(far))
        );
        // One held for its user, or cancelled, says no time.
        for field in ["held", "off"] {
            let plan = with(planned_plan(), field);
            let row = chat(json!([said(), limited(plan, LINE)]), false);
            assert_eq!(notes(&row, now), ["Session limit reached"]);
        }
    }
}
