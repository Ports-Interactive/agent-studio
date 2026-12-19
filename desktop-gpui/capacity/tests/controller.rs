//! All outputs are inspected as data. No process, tray, notification or power APIs.
use serde_json::{Value, json};
use studio_capacity::{
    Controller, Names, Output, Page, Settings, Snapshot,
    resources::{self, Style},
    shutdown::{COUNTDOWN_MS, Continue, RESET_WAIT_MS, State, Waiting, Work},
};

fn request(c: &mut Controller, expected: &str) -> (u64, Value) {
    let mut events = c.take();
    assert_eq!(events.len(), 1, "Expected only {expected}, got {events:?}");
    match events.pop().unwrap() {
        Output::Request { id, method, args } => {
            assert_eq!(method, expected);
            (id, args)
        }
        other => panic!("Expected {expected}, got {other:?}"),
    }
}
fn new_host() -> (Controller, u64, u64) {
    let mut c = Controller::default();
    c.meters(0, Style::Off);
    c.start(0);
    let events = c.take();
    let [
        Output::Request {
            id: snapshot,
            method: "pc_state",
            ..
        },
        Output::Request {
            id: restore,
            method: "shutdown_watch",
            ..
        },
    ] = events[..]
    else {
        panic!("Bad boot: {events:?}")
    };
    (c, snapshot, restore)
}
fn restored(now: u64) -> Controller {
    let (mut c, _, id) = new_host();
    c.accept(now, id, Ok(json!({"armed":true,"running":[]})));
    c
}
fn check(c: &mut Controller, now: u64, expected: &[&str], chats: usize, workflows: usize) {
    let events = c.take();
    let [Output::CheckWork { id, running }] = &events[..] else {
        panic!("Missing local check: {events:?}")
    };
    assert_eq!(running, expected);
    assert!(c.work(now, *id, Waiting { chats, workflows }));
    assert!(!c.work(now, *id, Waiting::default()));
}
fn poll(c: &mut Controller, now: u64, running: &[&str]) {
    c.tick(now);
    let (id, _) = request(c, "shutdown_watch");
    assert!(c.accept(now, id, Ok(json!({"armed":true,"running":running}))));
}
fn prepare(c: &mut Controller) -> u64 {
    let events = c.take();
    let [Output::PrepareShutdown { id }] = events[..] else {
        panic!("Missing prepare: {events:?}")
    };
    id
}
#[test]
fn viewer_or_stopped_client_has_no_requests_and_rejects_previous_host() {
    let (mut c, initial, restore) = new_host();
    c.stop();
    for mut viewer in [Controller::default(), c] {
        viewer.toggle();
        viewer.cancel();
        viewer.finish_now();
        viewer.show(0, Some(Page::Resources));
        viewer.read_settings();
        viewer.save_settings(3.);
        viewer.visibility(0, true, true);
        viewer.read_history();
        assert!(!viewer.tick(5000));
        assert!(!viewer.accept(6000, initial, Ok(json!({"reservations":[]}))));
        assert!(!viewer.accept(6000, restore, Ok(json!({"armed":true,"running":[]}))));
        assert!(viewer.take().is_empty());
        assert!(viewer.due().is_none());
        assert!(!viewer.snapshot(0, json!({"revision":1,"reservations":[]})));
    }
}

#[test]
fn a_server_keeps_its_reservation_state_but_never_controls_power() {
    let mut c = Controller::default();
    c.start_server();
    request(&mut c, "pc_state");
    c.toggle();
    c.cancel();
    c.finish_now();
    c.start(0);
    c.visibility(0, true, true);
    c.show(0, Some(Page::Resources));
    assert!(!c.tick(5000));
    assert!(c.take().is_empty());
    assert_eq!(c.page(), None);
    c.show(5000, Some(Page::Reservations));
    request(&mut c, "pc_history");
}

#[test]
fn stream_wins_boot_race_and_tasks_reveal_without_a_poll() {
    let (mut c, initial, _) = new_host();
    let now = 1_770_000_000_000;
    let snapshot: Value = serde_json::from_str(include_str!("fixtures/snapshot.json")).unwrap();
    assert!(c.snapshot(now, snapshot.clone()));
    assert!(!c.snapshot(now, snapshot));
    assert!(!c.accept(now, initial, Ok(json!({"reservations":[],"revision":4}))));
    assert!(!c.snapshot(now, json!({"revision":60,"reservations":[null]})));
    assert_eq!(c.visible().revision, 31);
    assert!(c.visible().active("kit").is_empty());
    assert_eq!(c.visible().active("game").len(), 2);
    assert_eq!(c.due(), Some(now + 1000));
    assert!(!c.tick(now + 999));
    assert!(c.tick(now + 1000));
    assert_eq!(c.visible().active("kit")[0].heading, "Building a few files");
    assert!(c.take().is_empty());
    assert!(c.due().is_none());
    let names = Names {
        chats: [("bench".into(), "Timing".into())].into(),
        ..Default::default()
    };
    assert_eq!(
        c.visible().unread("ui", &names).as_deref(),
        Some("Message from Timing")
    );
    assert_eq!(
        c.visible().unread("game", &names).as_deref(),
        Some("2 messages from other chats")
    );
    assert_eq!(
        c.visible().arriving(&Default::default(), now),
        ["ui"].into()
    );
    assert!(c.visible().arriving(&[1].into(), now).is_empty());
    assert!(
        c.visible()
            .arriving(&Default::default(), now + 4000)
            .is_empty()
    );
}

#[test]
fn history_requests_coalesce_and_cannot_reopen_closed_or_superseded_dialogs() {
    let (mut c, _, _) = new_host();
    c.snapshot(
        0,
        serde_json::from_str(include_str!("fixtures/snapshot.json")).unwrap(),
    );
    c.show(0, Some(Page::Reservations));
    let (stale, _) = request(&mut c, "pc_history");
    c.snapshot(0, json!({"reservations":[],"revision":32}));
    let (fresh, _) = request(&mut c, "pc_history");
    assert!(!c.accept(0, stale, Ok(json!([]))));
    c.accept(
        0,
        fresh,
        Ok(serde_json::from_str(include_str!("fixtures/history.json")).unwrap()),
    );
    assert_eq!(c.history().unwrap().totals.count, 2);
    c.read_history();
    let (retry, _) = request(&mut c, "pc_history");
    c.accept(0, retry, Err("cannot read".into()));
    assert!(c.history_failed());
    assert_eq!(c.history().unwrap().turns.len(), 1);
    c.read_history();
    let (late, _) = request(&mut c, "pc_history");
    c.show(0, None);
    assert!(!c.accept(0, late, Ok(json!([]))));
    assert!(c.history().is_none());
}
#[test]
fn no_spurious_refresh_new_reservation_alone_and_custom_settings() {
    let (mut c, _, _) = new_host();
    c.show(0, Some(Page::Reservations));
    let (first, _) = request(&mut c, "pc_history");
    c.accept(0, first, Ok(json!([])));
    let mut data: Value = serde_json::from_str(include_str!("fixtures/snapshot.json")).unwrap();
    c.snapshot(0, data.clone());
    data["reservations"][0]["phase"] = "open".into();
    c.snapshot(0, data);
    assert!(c.take().is_empty());
    c.show(0, Some(Page::Settings));
    let (id, _) = request(&mut c, "pc_settings");
    c.read_settings();
    assert!(c.take().is_empty());
    c.accept(0, id, Ok(json!({"lullMinutes":7.5})));
    let settings = c.settings().unwrap();
    assert_eq!(settings.choices(), [0., 1., 2., 3., 5., 7.5, 10., 15., 30.]);
    assert_eq!(Settings::label(0.), "At once");
    assert_eq!(Settings::label(1.), "1 minute");
    assert_eq!(Settings::label(7.5), "7.5 minutes");
    c.save_settings(-1.);
    c.save_settings(f64::INFINITY);
    c.save_settings(5.);
    c.save_settings(30.);
    let (save, args) = request(&mut c, "set_pc_settings");
    assert_eq!(args, json!({"settings":{"lullMinutes":5.0}}));
    c.accept(0, save, Err("read-only".into()));
    assert_eq!(c.settings(), Some(settings));
    assert_eq!(c.settings_error(), Some("read-only"));
    c.save_settings(1.);
    let (save, _) = request(&mut c, "set_pc_settings");
    c.accept(0, save, Ok(json!({"lullMinutes":1})));
    assert_eq!(
        c.settings().unwrap().choices(),
        [0., 1., 2., 3., 5., 10., 15., 30.]
    );
}
#[test]
fn resources_only_when_shown_and_one_request_at_a_time_even_on_failed_history() {
    let (mut c, _, _) = new_host();
    c.visibility(0, false, true);
    c.meters(5, Style::Compact);
    assert!(c.due().is_none());
    assert!(c.take().is_empty());
    c.visibility(6, true, true);
    let (first, query) = request(&mut c, "resource_usage");
    assert_eq!(query, json!({"history":true,"details":false}));
    c.show(10, Some(Page::Resources));
    c.tick(2300);
    c.tick(5000);
    assert!(c.take().is_empty());
    assert!(c.due().is_none());
    c.accept(5100, first, Err("hidden".into()));
    let (retry, query) = request(&mut c, "resource_usage");
    assert_eq!(query, json!({"history":true,"details":true}));
    let mut raw: Value = serde_json::from_str(include_str!("fixtures/resources.json")).unwrap();
    assert!(c.accept(5500, retry, Ok(raw.clone())));
    assert_eq!(c.tracker().meters.len(), 3);
    assert_eq!(c.tracker().tiles.len(), 3);
    assert_eq!(c.tracker().history.len(), 4);
    assert!(c.tracker().current.as_ref().unwrap().history.is_none());
    c.show(6000, None);
    assert!(c.tracker().tiles.is_empty());
    c.tick(7100);
    let (id, query) = request(&mut c, "resource_usage");
    assert_eq!(query, json!({"history":false,"details":false}));
    raw.as_object_mut().unwrap().remove("history");
    raw["at"] = 1_770_000_002_000_u64.into();
    c.accept(7600, id, Ok(raw));
    assert_eq!(c.tracker().history.len(), 5);
    c.visibility(7800, false, true);
    c.tick(15600);
    assert!(c.take().is_empty());
    assert!(c.due().is_none());
    c.meters(15700, Style::Off);
    c.visibility(15900, true, true);
    assert!(c.take().is_empty());
}
#[test]
fn gpu_chart_and_deduplication_preserve_gaps_and_memory_shares() {
    let mut usage: resources::Usage =
        serde_json::from_str(include_str!("fixtures/resources.json")).unwrap();
    let mut history = usage.history.take().unwrap();
    let point = usage.point();
    resources::append(&mut history, point);
    assert_eq!(history.len(), 4);
    usage.at += 10001;
    resources::append(&mut history, usage.point());
    usage.at += 2000;
    resources::append(&mut history, usage.point());
    let tiles = usage.tiles(&history);
    assert_eq!(tiles[0].runs.len(), 2);
    assert_eq!(tiles[2].runs[0].len(), 3);
    assert_eq!(tiles[2].runs[1].len(), 2);
    assert_eq!(tiles[1].other, "13.0 GB");
    assert_eq!(tiles[0].peak, "48%");
    usage.at += resources::SPAN_MS;
    resources::append(&mut history, usage.point());
    assert_eq!(history.len(), 2);
}
#[test]
fn local_ownership_and_limit_reset_horizon() {
    let now = 10_000;
    let mut work = Work {
        continues_here: true,
        plan: Some(Continue::default()),
        ..Default::default()
    };
    assert!(work.unfinished(now));
    for (reset, unfinished) in [
        (0, true),
        (now + RESET_WAIT_MS, true),
        (now + RESET_WAIT_MS + 1, false),
    ] {
        work.plan.as_mut().unwrap().reset = Some(reset);
        assert_eq!(work.unfinished(now), unfinished);
    }
    work.plan = Some(Continue {
        held: true,
        ..Default::default()
    });
    assert!(!work.unfinished(now));
    work.plan = Some(Continue {
        disabled: true,
        ..Default::default()
    });
    assert!(!work.unfinished(now));
    work.plan = Some(Continue::default());
    work.continues_here = false;
    assert!(!work.unfinished(now));
    work.continues_here = true;
    work.queued = true;
    assert!(!work.unfinished(now));
    work.replying = true;
    assert!(work.unfinished(now));
}
#[test]
fn arm_wins_restore_race_and_cancel_invalidates_delayed_work() {
    let (mut c, _, restore) = new_host();
    c.toggle();
    c.toggle();
    let (arm, args) = request(&mut c, "set_shutdown_watch");
    assert_eq!(args, json!({"armed":true}));
    assert!(!c.watch().state.on());
    c.accept(0, arm, Ok(json!({"armed":true,"running":["one"]})));
    c.accept(0, restore, Ok(json!({"armed":false,"running":[]})));
    check(&mut c, 0, &["one"], 1, 1);
    assert_eq!(c.due(), Some(2000));
    assert_eq!(
        c.watch().title(),
        "Shut down when chats finish · Waiting for 1 chat and 1 workflow"
    );
    poll(&mut c, 2000, &[]);
    let [Output::CheckWork { id, .. }] = c.take()[..] else {
        panic!()
    };
    c.cancel();
    let (disarm, args) = request(&mut c, "set_shutdown_watch");
    assert_eq!(args, json!({"armed":false}));
    c.work(2000, id, Waiting::default());
    assert!(!c.watch().state.on());
    assert!(c.due().is_none());
    assert!(c.take().is_empty());
    c.accept(3000, disarm, Ok(json!({"armed":false,"running":[]})));
}
#[test]
fn hidden_countdown_throttles_notifications_and_waits_on_new_work_or_failed_status() {
    let mut c = restored(0);
    c.visibility(0, false, false);
    check(&mut c, 0, &[], 0, 0);
    assert_eq!(c.take(), [Output::Notify]);
    assert_eq!(
        c.watch().state.title(0).as_deref(),
        Some("Shutting down in 1:00")
    );
    assert_eq!(
        c.watch().state.title(59999).as_deref(),
        Some("Shutting down in 0:01")
    );
    poll(&mut c, 1000, &["run"]);
    check(&mut c, 1000, &["run"], 1, 0);
    assert_eq!(c.watch().state, State::Watching);
    poll(&mut c, 3000, &[]);
    check(&mut c, 3000, &[], 0, 0);
    assert!(c.take().is_empty());
    assert_eq!(c.watch().state, State::Counting { until: 63000 });
    c.tick(63000);
    let (id, _) = request(&mut c, "shutdown_watch");
    c.accept(63000, id, Err("host temporarily unavailable".into()));
    assert_eq!(c.watch().state, State::Watching);
    poll(&mut c, 65000, &[]);
    check(&mut c, 65000, &[], 0, 0);
    assert_eq!(c.take(), [Output::Notify]);
    assert_eq!(c.watch().state, State::Counting { until: 125000 });
}
#[test]
fn cancel_before_a_batch_is_dispatched_retires_the_pending_power_command() {
    let mut c = restored(0);
    check(&mut c, 0, &[], 0, 0);
    c.finish_now();
    let id = prepare(&mut c);
    assert!(c.prepared(1, id, Ok(())));
    check(&mut c, 1, &[], 0, 0);
    c.cancel();
    let (_, args) = request(&mut c, "set_shutdown_watch");
    assert_eq!(args, json!({"armed":false}));
    assert!(!c.watch().state.on());
    assert!(c.take().is_empty());
}

#[test]
fn countdown_cancellable_through_prepare_and_do_not_submit_on_save_failure() {
    let mut c = restored(0);
    check(&mut c, 0, &[], 0, 0);
    poll(&mut c, COUNTDOWN_MS, &[]);
    check(&mut c, COUNTDOWN_MS, &[], 0, 0);
    let id = prepare(&mut c);
    assert!(c.watch().state.can_cancel());
    c.cancel();
    request(&mut c, "set_shutdown_watch");
    c.prepared(61000, id, Ok(()));
    assert!(c.take().is_empty());
    let mut c = restored(0);
    check(&mut c, 0, &[], 0, 0);
    c.finish_now();
    let id = prepare(&mut c);
    c.prepared(0, id, Err("Error: Drafts unavailable".into()));
    assert!(
        matches!(&c.take()[..],[Output::Request{method:"set_shutdown_watch",args,..},Output::Warning(message)] if args["armed"]==false && message=="Drafts unavailable")
    );
    assert_eq!(c.watch().state, State::Off);
}
#[test]
fn local_and_final_host_interlocks_and_unconfirmed_outcome() {
    let mut c = restored(0);
    check(&mut c, 0, &[], 0, 0);
    c.finish_now();
    let id = prepare(&mut c);
    assert!(!c.accept(0, id, Ok(Value::Null)));
    c.prepared(100, id, Ok(()));
    check(&mut c, 100, &[], 0, 1);
    assert!(c.take().is_empty());
    assert_eq!(c.watch().state, State::Watching);
    for (now, outcome) in [(3000, "running"), (6000, "shuttingDown")] {
        if now == 3000 {
            poll(&mut c, now, &[])
        }
        check(&mut c, now, &[], 0, 0);
        c.finish_now();
        let id = prepare(&mut c);
        c.prepared(now, id, Ok(()));
        check(&mut c, now, &[], 0, 0);
        let (id, args) = request(&mut c, "shut_down_computer");
        assert_eq!(args, json!({}));
        c.accept(now, id, Ok(json!(outcome)));
        if outcome == "running" {
            assert_eq!(c.watch().state, State::Watching);
            let (id, _) = request(&mut c, "shutdown_watch");
            c.accept(now + 2500, id, Ok(json!({"armed":true,"running":[]})));
        }
    }
    assert_eq!(c.watch().state, State::Shutting { asked: true });
    c.cancel();
    assert!(c.take().is_empty());
    c.tick(125999);
    assert!(c.take().is_empty());
    c.tick(126000);
    assert_eq!(
        c.take(),
        [Output::Warning("This computer did not shut down.".into())]
    );
    assert_eq!(c.watch().state, State::Off);
}
#[test]
fn malformed_owners_and_host_extensions_never_expose_fake_chats() {
    let mut d: Value = serde_json::from_str(include_str!("fixtures/resources.json")).unwrap();
    d["details"]["owners"][0]["owner"] = json!({"chat":"screen:s1:j2"});
    assert!(
        resources::Usage::parse(d.clone())
            .unwrap()
            .details
            .unwrap()
            .owners[0]
            .owner
            .chat()
            .is_none()
    );
    d["details"]["owners"][0]["owner"] = "unknown".into();
    assert!(resources::Usage::parse(d).is_none());
    let mut snapshot = Snapshot::default();
    assert!(snapshot.accept(json!({"revision":2,"reservations":[],"turns":"broken"})));
    assert!(!snapshot.accept(json!({"revision":1,"reservations":[]})));
    assert_eq!(snapshot.revision, 2);
}

#[test]
fn dialog_groups_external_builds_legacy_waits_and_job_names() {
    let mut raw: Value = serde_json::from_str(include_str!("fixtures/snapshot.json")).unwrap();
    raw.as_object_mut().unwrap().remove("waits");
    let s = Snapshot::parse(raw).unwrap();
    let names = Names {
        workflows: [("w1".into(), "Automated checks".into())].into(),
        ..Default::default()
    };
    let tv = studio_capacity::Projection::new(&s, &names);
    assert!(tv.busy && !tv.measuring);
    assert_eq!(tv.chats["app"].active.len(), 2);
    assert!(tv.chats["map"].hold.is_some());
    assert_eq!(names.title("workflow:w1:j1"), "Automated checks");
    assert_eq!(names.title("screen:s1:j1"), "A screen");
    assert_eq!(names.title("train:team/site"), "Merge train of team/site");
    assert_eq!(s.participants().len(), s.targets().len());
    let sections = s.sections(|_| "12:23".into());
    assert_eq!(
        sections
            .iter()
            .map(|g| g.title.as_str())
            .collect::<Vec<_>>(),
        [
            "The computer",
            "Builds and runs",
            "Landing of team/site",
            "Fixtures",
            "Merge train"
        ]
    );
    assert_eq!(sections[0].groups[1].rows.len(), 3);
    assert_eq!(sections[1].groups[0].rows.len(), s.works.len() + 1);
    assert_eq!(
        sections[1].groups[0].rows.last().unwrap().label.as_deref(),
        Some("rustc.exe")
    );
    assert_eq!(sections[4].groups.len(), 2);
    assert!(
        sections[4]
            .status
            .as_deref()
            .unwrap()
            .contains("2 branches")
    );
    let history = studio_capacity::History::parse(
        serde_json::from_str(include_str!("fixtures/history.json")).unwrap(),
    );
    assert!(history.participants().contains("game"));
    assert_eq!(history.reservations[0].spent(), 184000);
}
