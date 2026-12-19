#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use jiff::tz::TimeZone;
use serde_json::json;
use std::sync::Arc;
use studio_domain::{
    Block, Chat, Fleet, Location, Message, Provider, Revision, Settings, Status, iso,
};
use studio_usage::*;

const NOON: u64 = 1792681200000;
const RESET: u64 = NOON + 110 * 60_000;
const NOTICE: &str = "You've hit your session limit · resets 1:50pm (America/Sao_Paulo)";

fn limited(plan: Option<AutoContinue>, notice: &str, attempts: usize) -> Chat {
    let s = Settings {
        provider: Provider::Claude,
        model: "opus".into(),
        ..Default::default()
    };
    let mut chat = Chat::new(s.clone(), None, NOON);
    for i in 0..=attempts {
        let mut sent = Message::user("hello".into(), NOON - 30 * 60_000);
        if i != 0 {
            sent.extra.insert("sentBy".into(), "limit".into());
        }
        chat.messages.push(sent.into());
        let mut reply = Message::reply(s.clone(), NOON - 30 * 60_000);
        reply.finish(Status::Error, Some(notice), Some(30 * 60_000));
        reply
            .extra
            .insert("usageLimit".into(), json!({"text":notice,"revision":1}));
        if let Some(plan) = &plan {
            reply.extra.insert("autoContinue".into(), json!(plan));
        }
        chat.messages.push(reply.into());
    }
    chat
}

#[test]
fn compare_reset_notices_timezones_and_dst() {
    assert_eq!(iso(NOON), "2026-10-22T15:00:00.000Z");
    assert_eq!(named_reset(NOTICE, Provider::Claude, NOON), Some(RESET));
    let mut cases = vec![];
    for (provider, text) in [
        (Provider::Claude, NOTICE),
        (Provider::Claude, "resets 2pm (America/Sao_Paulo)"),
        (Provider::Claude, "resets Oct 25, 3pm (America/Sao_Paulo)"),
        (Provider::Claude, "resets Jan 3, 2027, 1:30am (UTC)"),
        (
            Provider::Claude,
            "resets Dec 31, 11:29pm (Pacific/Auckland)",
        ),
        (Provider::Claude, "resets Mar 8, 3:30am (America/New_York)"),
        (
            Provider::Claude,
            "resets Mar 8, 2026, 2:30am (America/New_York)",
        ),
        (Provider::Claude, "resets 13:50pm (UTC)"),
        (Provider::Claude, "resets at 1:50pm (Moon/Nowhere)"),
        (Provider::Codex, "Try again at 3:05 PM."),
        (Provider::Codex, "Try again at Oct 25th, 2026 3:05 PM."),
        (Provider::Codex, "Try again later."),
        (Provider::Gemini, NOTICE),
    ] {
        for when in [NOON, RESET + 120_000, RESET + 360_000] {
            cases.push((
                json!({"kind":"reset","provider":provider,"text":text,"now":when}),
                json!(named_reset_in(text, provider, when, &TimeZone::UTC)),
            ));
        }
    }
    compare(cases);
}

#[test]
fn compare_hold_cancel_backoff_expiry_and_failed_refresh() {
    let start = started_plan(NOON);
    let scheduled = AutoContinue {
        at: Some(iso(RESET + SETTLE)),
        ..start.clone()
    };
    let held = held_plan(scheduled.clone());
    let off = AutoContinue {
        off: true,
        ..scheduled.clone()
    };
    let mut reading:UsageSnapshot=serde_json::from_value(json!({
        "provider":"claude","checkedAt":NOON/1000,"context":null,"detail":"","windows":[window(300,100.0,(RESET+600_000)/1000)]
    })).unwrap();
    reading.windows[0].bucket = "claude".into();
    let mut cases = Vec::new();
    for plan in [None, Some(start), Some(scheduled), Some(held), Some(off)] {
        for attempts in [0, 1, 7] {
            for notice in [NOTICE, "You've hit your limit."] {
                let chat = limited(plan.clone(), notice, attempts);
                let last = chat.messages.last().unwrap();
                for (now, snapshot, read) in [
                    (NOON, None, false),
                    (NOON, Some(&reading), false),
                    (NOON, None, true),
                    (RESET, None, false),
                    (RESET + SETTLE, None, false),
                    (RESET + SETTLE, Some(&reading), true),
                    (RESET + 600_000, None, true),
                ] {
                    let wait = limit_wait(last, Some(chat.settings.provider));
                    let actual = json!({"step":continue_step(&chat,snapshot,now,read),"active":goes_on_by_itself(&chat),
                        "waiting":waiting_plan(&chat),"held":held_until(&chat),"fruitless":fruitless_continues(&chat.messages),
                        "limited":at_limit(&chat,now),"wait":wait,"percent":wait.map(|w|limit_left(&w,now))});
                    cases.push((json!({"kind":"continue","chat":chat,"snapshot":snapshot,"now":now,"read":read}),actual));
                }
            }
        }
    }
    compare(cases);
}

#[test]
fn a_cancelled_plan_cannot_be_revived_by_a_late_read() {
    let mut chat = limited(None, NOTICE, 0);
    let id = chat.messages.last().unwrap().id.clone();
    assert!(!plan_continue(&mut chat, &id, NOON, true));
    assert!(!plan_continue(&mut chat, "other", NOON, false));
    assert!(plan_continue(&mut chat, &id, NOON, false));
    assert!(!plan_continue(&mut chat, &id, NOON, false));
    let ContinueStep::Plan(plan) = continue_step(&chat, None, NOON, false) else {
        panic!()
    };
    assert!(apply_plan(&mut chat, &id, plan.clone()));
    assert_eq!(waiting_plan(&chat), Some(iso(RESET + SETTLE).as_str()));
    assert!(hold_continue(&mut chat));
    assert!(!apply_plan(&mut chat, &id, plan.clone()));
    assert!(!goes_on_by_itself(&chat));
    assert!(cancel_continue(&mut chat, &id, NOON + 10));
    assert!(!apply_plan(&mut chat, &id, plan));
    assert_eq!(
        continue_step(&chat, None, RESET + SETTLE, true),
        ContinueStep::Wait
    );
    chat.messages
        .push(Arc::new(Message::user("another".into(), RESET + SETTLE)));
    assert!(limited_reply(&chat).is_none());
    assert!(!cancel_continue(&mut chat, &id, RESET + SETTLE));
}

#[test]
fn older_synthetic_messages_still_need_real_limit_wording() {
    let mut chat = limited(None, NOTICE, 1);
    let reply = Arc::make_mut(chat.messages.last_mut().unwrap());
    reply.extra.remove("usageLimit");
    reply
        .extra
        .insert("usage".into(), json!({"model":SYNTHETIC_MODEL}));
    reply.blocks.push(Arc::new(Block::Activity {
        text: "Almost there".into(),
        progress: Some(Revision {
            id: "note".into(),
            revision: 1,
        }),
        tool: None,
        order: None,
        extra: Default::default(),
    }));
    assert!(reply_usage_limit(reply).is_none());
    reply.blocks.push(Arc::new(Block::Activity {
        text: NOTICE.into(),
        progress: Some(Revision {
            id: "limit".into(),
            revision: 2,
        }),
        tool: None,
        order: None,
        extra: Default::default(),
    }));
    assert_eq!(reply_usage_limit(reply).unwrap().revision, 0);
    assert_eq!(fruitless_continues(&chat.messages), 0);
    assert!(limited_reply(&chat).is_some());
}

#[test]
fn viewer_missing_connection_and_workflow_never_drive_continuation() {
    let mut chat = limited(None, NOTICE, 0);
    chat.location = Some(Location {
        environment_id: "pc".into(),
        execution_environment_id: Some("linux".into()),
        ..Default::default()
    });
    let mut fleet = Fleet::default();
    fleet.environments.push(serde_json::from_value(json!({"id":"linux","computerId":"local","name":"Linux","platform":"wsl","discoveredOn":"pc"})).unwrap());
    assert!(!drives_continue(&chat, &fleet, None, false));
    assert!(!drives_continue(&chat, &fleet, Some("pc"), true));
    assert!(!drives_continue(&chat, &fleet, Some("other"), false));
    assert!(drives_continue(&chat, &fleet, Some("pc"), false));
    chat.settings.connection_id = Some("gone".into());
    assert!(!drives_continue(&chat, &fleet, Some("pc"), false));
}

#[test]
fn a_sparse_or_kept_notification_is_not_a_capacity_check_on_the_replacement_login() {
    let chat = limited(
        Some(AutoContinue {
            at: Some(iso(RESET)),
            ..started_plan(NOON)
        }),
        NOTICE,
        0,
    );
    for (partial, kept) in [(true, false), (false, true)] {
        let snapshot = UsageSnapshot {
            provider: Provider::Claude,
            checked_at: RESET / 1000,
            partial,
            kept,
            ..Default::default()
        };
        assert_eq!(
            scheduled_step(&chat, Some(&snapshot), RESET, false),
            ContinueStep::Read
        );
        // A real same-account attempt which could not report a reading
        // preserves the original due-time fallback.
        assert_eq!(
            scheduled_step(&chat, Some(&snapshot), RESET, true),
            ContinueStep::Send
        );
        let mut exhausted:UsageSnapshot=serde_json::from_value(json!({
            "provider":"claude","checkedAt":RESET/1000,"context":null,"detail":"","windows":[window(300,100.0,(RESET+600_000)/1000)]
        })).unwrap();
        exhausted.partial = partial;
        exhausted.kept = kept;
        exhausted.windows[0].bucket = "claude".into();
        assert!(matches!(
            scheduled_step(&chat, Some(&exhausted), RESET, false),
            ContinueStep::Plan(_)
        ));
    }
}

#[test]
fn each_reset_target_belongs_to_one_login_one_model_and_one_decision() {
    let mut chat = limited(Some(started_plan(NOON)), NOTICE, 0);
    assert!(ResetTarget::capture(&chat).is_none());
    chat.settings.connection_id = Some("home".into());
    chat.location = Some(Location {
        environment_id: "win".into(),
        execution_environment_id: Some("guest".into()),
        ..Default::default()
    });
    let request = ResetTarget::capture(&chat).unwrap();
    assert!(request.matches(&chat));
    assert_eq!(request.connection(), "home");
    for edit in 0..6 {
        let mut next = chat.clone();
        let reply = next.messages.last().unwrap().id.clone();
        match edit {
            0 => next.settings.connection_id = Some("other".into()),
            1 => next.settings.provider = Provider::Codex,
            2 => next.settings.model = "other".into(),
            3 => next.location.as_mut().unwrap().execution_environment_id = None,
            4 => assert!(apply_plan(&mut next, &reply, started_plan(NOON + 1))),
            _ => assert!(cancel_continue(&mut next, &reply, NOON + 1)),
        }
        assert!(!request.matches(&next), "edit {edit}");
    }
}
