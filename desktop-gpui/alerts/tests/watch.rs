//! No host is linked. Tests inspect inert effects and synthetic replies only.
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};
use studio_alerts::{Desktop, Kind, watch::*};
use studio_domain::{Chat, Message, Settings, Status, iso};
use studio_usage::AutoContinue;

const NOW: u64 = 1_755_555_555_000;

fn chat(status: Status, plan: Value) -> Chat {
    let mut c = Chat::new(Settings::default(), None, NOW);
    let mut m = Message::reply(Settings::default(), NOW);
    m.status = status;
    if !plan.is_null() {
        m.extra.insert(
            "usageLimit".into(),
            json!({"revision":1,"text":"You've hit your limit"}),
        );
        m.extra.insert("autoContinue".into(), plan);
    }
    c.messages.push(Arc::new(m));
    c
}

#[test]
fn local_runs_queued_work_and_planned_continuations_are_distinct() {
    let here = chat(Status::Running, Value::Null);
    let there = chat(Status::Running, Value::Null);
    let failed = chat(Status::Error, Value::Null);
    let limited = chat(Status::Error, json!({"at":iso(NOW+RESET_WAIT_MS+60_000)}));
    let remote = chat(Status::Error, json!({}));
    let held = chat(Status::Error, json!({"held":true}));
    let weekly = chat(Status::Error, json!({"at":iso(NOW+RESET_WAIT_MS+120_000)}));
    let unknown = chat(Status::Error, json!({}));
    let cancelled = chat(Status::Cancelled, Value::Null);
    let done = chat(Status::Complete, Value::Null);
    let queued = chat(Status::Error, json!({}));
    let all = [
        &here, &there, &failed, &limited, &remote, &held, &weekly, &unknown, &cancelled, &done,
        &queued,
    ];
    let running = [here.id.as_str(), here.id.as_str(), "from-a-phone"];
    let get = |now| {
        unfinished_chats(
            all,
            running,
            |c| [&there.id, &failed.id, &cancelled.id, &queued.id].contains(&&c.id),
            |c| c.running().is_some(),
            |c| c.id != remote.id,
            now,
        )
    };
    let mut expected = HashSet::from([
        here.id.as_str(),
        there.id.as_str(),
        "from-a-phone",
        limited.id.as_str(),
        unknown.id.as_str(),
    ]);
    assert_eq!(get(NOW), expected);
    expected.insert(weekly.id.as_str());
    assert_eq!(get(NOW + 60_000), expected);
}

#[test]
fn five_hours_is_inclusive_and_counts_from_reset_before_settle() {
    let mut plan = AutoContinue::default();
    assert!(continues_soon(&plan, NOW));
    plan.off = true;
    assert!(!continues_soon(&plan, NOW));
    plan.off = false;
    plan.held = true;
    assert!(!continues_soon(&plan, NOW));
    plan.held = false;
    assert_eq!(RESET_WAIT_MS, 18_000_000);
    for (ms, yes) in [
        (0, true),
        (60_000, true),
        (RESET_WAIT_MS, true),
        (RESET_WAIT_MS + 1, false),
    ] {
        plan.at = Some(iso(NOW + ms + 60_000));
        assert_eq!(continues_soon(&plan, NOW), yes);
    }
}

#[test]
fn waiting_labels_and_clock_follow_countdown() {
    for (chats, workflows, label) in [
        (0, 0, ""),
        (1, 0, "Waiting for 1 chat"),
        (0, 1, "Waiting for 1 workflow"),
        (2, 2, "Waiting for 2 chats and 2 workflows"),
    ] {
        assert_eq!(Waiting { chats, workflows }.text(), label);
    }
    for (left, clock) in [(60_000, "1:00"), (42_300, "0:43"), (1, "0:01"), (0, "0:00")] {
        assert_eq!(time_left(NOW + left, NOW), clock);
    }
    assert_eq!(time_left(NOW, NOW + 5_000), "0:00");
}

fn host(e: Vec<Effect>) -> Ticket {
    let [Effect::Host(t)] = e.as_slice() else {
        panic!("{e:?}")
    };
    t.clone()
}
fn prepare(e: Vec<Effect>) -> Ticket {
    let [Effect::Prepare(t)] = e.as_slice() else {
        panic!("{e:?}")
    };
    t.clone()
}
fn ready() -> Result<Value, String> {
    Ok(json!({"armed":true,"running":[]}))
}
fn idle(_: &[String]) -> Option<Waiting> {
    Some(Waiting::default())
}
fn arm() -> Watch {
    let mut w = Watch::default();
    let t = host(w.toggle());
    assert!(w.finish(t, ready(), NOW, true, idle).is_empty());
    assert_eq!(
        w.phase(),
        Phase::Counting {
            until: NOW + 60_000
        }
    );
    w
}

#[test]
fn startup_recovers_only_an_active_host_and_honors_background_cooldown() {
    let mut w = Watch::default();
    let t = host(w.start());
    assert!(
        w.finish(t, Ok(json!({"armed":false,"running":[]})), NOW, false, idle)
            .is_empty()
    );
    assert!(!w.on());
    let t = host(w.start());
    let events = w.finish(t, ready(), NOW, false, idle);
    assert!(matches!(&events[..],[Effect::Notify(n)] if n.kind==Kind::Shutdown));
    assert_eq!(w.next_wake(), Some(NOW + 1000));
    assert!(w.tick(NOW + 999).is_empty());
    let t = host(w.tick(NOW + 1000));
    assert!(w.tick(NOW + 2000).is_empty());
    let running = Ok(json!({"armed":true,"running":["a","b","a"]}));
    assert!(w.finish(t, running, NOW + 1000, false, idle).is_empty());
    assert_eq!(w.waiting().chats, 2);
    assert_eq!(w.phase(), Phase::Watching);
    assert_eq!(w.next_wake(), Some(NOW + 3000));
    let t = host(w.tick(NOW + 3000));
    assert!(w.finish(t, ready(), NOW + 3000, false, idle).is_empty());
    assert_eq!(
        w.phase(),
        Phase::Counting {
            until: NOW + 63_000
        }
    );
    let t = host(w.tick(NOW + 60_000));
    assert!(
        w.finish(t, ready(), NOW + 60_000, false, |_| Some(Waiting {
            chats: 0,
            workflows: 2
        }))
        .is_empty()
    );
    let t = host(w.tick(NOW + 62_000));
    assert!(matches!(
        w.finish(t, ready(), NOW + 62_000, false, idle).as_slice(),
        [Effect::Notify(_)]
    ));
}

#[test]
fn a_poll_or_job_registry_error_prevents_shutdown_even_at_zero() {
    let mut w = arm();
    let t = host(w.tick(NOW + 60_000));
    assert!(
        w.finish(t, Err("offline".into()), NOW + 60_000, true, idle)
            .is_empty()
    );
    assert_eq!(w.phase(), Phase::Watching);
    let t = host(w.tick(NOW + 62_000));
    assert!(
        w.finish(t, ready(), NOW + 62_000, true, |_| None)
            .is_empty()
    );
    assert_eq!(w.phase(), Phase::Watching);
    let t = host(w.tick(NOW + 64_000));
    assert!(w.finish(t, ready(), NOW + 64_000, true, idle).is_empty());
    assert_eq!(
        w.phase(),
        Phase::Counting {
            until: NOW + 124_000
        }
    );
    let t = host(w.tick(NOW + 124_000));
    assert!(
        w.finish(
            t,
            Ok(json!({"armed":false,"running":[]})),
            NOW + 124_000,
            true,
            idle
        )
        .is_empty()
    );
    assert_eq!(w.phase(), Phase::Off);
}

#[test]
fn host_commands_require_enabled_integration_and_are_single_dispatch() {
    let mut w = Watch::default();
    let isolated = Desktop::default();
    let enabled = Desktop::new(true);
    let t = host(w.toggle());
    assert!(w.request(&t, &isolated).is_none());
    let r = w.request(&t, &enabled).unwrap();
    assert_eq!(r.command, "set_shutdown_watch");
    assert_eq!(r.args, json!({"armed":true}));
    assert!(w.request(&t, &enabled).is_none());
    assert!(w.finish(t, ready(), NOW, true, idle).is_empty());
    let t = host(w.tick(NOW + 59_999));
    assert!(w.finish(t, ready(), NOW + 59_999, true, idle).is_empty());
    assert_eq!(w.next_wake(), Some(NOW + 60_000));
    let t = host(w.tick(NOW + 60_000));
    let p = prepare(w.finish(t, ready(), NOW + 60_000, true, idle));
    assert_eq!(w.phase(), Phase::Shutting { asked: false });
    assert!(w.request(&p, &enabled).is_none());
    let t = host(w.finish(p, Ok(Value::Null), NOW + 60_010, true, idle));
    assert!(w.request(&t, &isolated).is_none());
    assert_eq!(w.request(&t, &enabled).unwrap().command, "shutdown_watch");
    let s = host(w.finish(t, ready(), NOW + 60_020, true, idle));
    assert!(w.request(&s, &isolated).is_none());
    assert_eq!(
        w.request(&s, &enabled).unwrap().command,
        "shut_down_computer"
    );
    assert!(w.request(&s, &enabled).is_none());
    assert!(
        w.finish(s, Ok(json!("shuttingDown")), NOW + 60_030, true, idle)
            .is_empty()
    );
    assert_eq!(w.phase(), Phase::Shutting { asked: true });
    assert!(w.cancel().is_empty());
    assert!(w.tick(NOW + 180_029).is_empty());
    assert_eq!(
        w.tick(NOW + 180_030),
        vec![Effect::Failed("This computer did not shut down.".into())]
    );
    assert!(!w.on());
}

#[test]
fn cancel_invalidates_status_and_unfinished_draft_saves() {
    let mut w = arm();
    let t = host(w.tick(NOW + 1000));
    let p = prepare(w.shut_down_now());
    assert!(w.finish(t, ready(), NOW + 2000, true, idle).is_empty());
    let cancel = host(w.cancel());
    assert_eq!(
        w.request(&cancel, &Desktop::new(true)).unwrap().args,
        json!({"armed":false})
    );
    assert!(
        w.finish(p, Ok(Value::Null), NOW + 3000, true, idle)
            .is_empty()
    );
    assert!(
        w.finish(cancel, Ok(json!({"armed":false})), NOW + 3000, true, idle)
            .is_empty()
    );
    assert!(!w.on());
    assert_eq!(w.next_wake(), None);
}

#[test]
fn cancel_cannot_be_overtaken_by_in_flight_arm() {
    let mut w = Watch::default();
    let t = host(w.toggle());
    w.request(&t, &Desktop::new(true)).unwrap();
    assert!(w.cancel().is_empty());
    assert!(w.toggle().is_empty());
    let undo = host(w.finish(t, ready(), NOW, true, idle));
    assert_eq!(
        w.request(&undo, &Desktop::new(true)).unwrap().args,
        json!({"armed":false})
    );
    assert!(
        w.finish(undo, Ok(json!({"armed":false})), NOW, true, idle)
            .is_empty()
    );
    assert!(!w.on());
    assert!(!w.changing());
}

#[test]
fn error_aborts_and_disarms_and_a_saved_turn_must_still_be_idle() {
    let mut w = arm();
    let t = prepare(w.shut_down_now());
    let result = w.finish(t, Err("Error: Disk full".into()), NOW, true, idle);
    assert!(matches!(result.as_slice(),[Effect::Host(_),Effect::Failed(e)] if e=="Disk full"));
    assert!(!w.on());
    let mut w = arm();
    let t = prepare(w.shut_down_now());
    let t = host(w.finish(t, Ok(Value::Null), NOW, true, idle));
    assert!(
        w.finish(t, ready(), NOW, true, |_| Some(Waiting {
            chats: 0,
            workflows: 1
        }))
        .is_empty()
    );
    assert_eq!(w.phase(), Phase::Watching);
}

fn request_shutdown(w: &mut Watch) -> Ticket {
    let t = prepare(w.shut_down_now());
    let t = host(w.finish(t, Ok(Value::Null), NOW, true, idle));
    host(w.finish(t, ready(), NOW, true, idle))
}

#[test]
fn a_last_moment_cli_run_or_late_cancel_respects_the_hosts_final_say() {
    let mut w = arm();
    let t = request_shutdown(&mut w);
    assert!(
        w.finish(t, Ok(json!("running")), NOW, true, idle)
            .is_empty()
    );
    assert_eq!(w.phase(), Phase::Watching);
    let mut w = arm();
    let t = request_shutdown(&mut w);
    w.request(&t, &Desktop::new(true)).unwrap();
    let cancel = host(w.cancel());
    assert!(
        w.finish(cancel, Ok(json!({"armed":false})), NOW, true, idle)
            .is_empty()
    );
    assert!(w.toggle().is_empty());
    assert!(w.finish(t, Err("off".into()), NOW, true, idle).is_empty());
    assert!(!w.on());
    assert!(!w.changing());
    let mut w = arm();
    let t = request_shutdown(&mut w);
    w.stop();
    assert!(w.request(&t, &Desktop::new(true)).is_none());
    assert!(
        w.finish(t, Ok(json!("shuttingDown")), NOW, true, idle)
            .is_empty()
    );
    assert!(w.toggle().is_empty());
}
