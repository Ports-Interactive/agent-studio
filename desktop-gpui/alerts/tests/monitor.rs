use serde_json::json;
use std::sync::Arc;
use studio_alerts::*;
use studio_domain::{Chat, Message, Settings, Status, new_id};
const NOW: u64 = 1_755_555_555_000;
fn live() -> Chat {
    let mut chat = Chat::new(Settings::default(), None, NOW);
    chat.messages
        .push(Arc::new(Message::reply(Settings::default(), NOW)));
    chat
}
fn end(chat: &mut Chat) {
    Arc::make_mut(chat.messages.last_mut().unwrap()).status = Status::Complete;
}
fn heartbeat<'a>(at: u64, id: &'a str, online: bool, monitoring: &'a [String]) -> Heartbeat<'a> {
    Heartbeat {
        id,
        at,
        online,
        monitoring,
        start: None,
    }
}

#[test]
fn the_combined_badge_and_alert_wait_for_the_right_owner_then_follow_relay_time() {
    for skew in [-3_600_000i64, 3_600_000] {
        let chat = live();
        let id = chat.id.clone();
        let ids = [id.clone()];
        let peer = "host";
        let here = "reader";
        let base = NOW.saturating_add_signed(skew);
        let mut tracker = Tracker::new(NOW);
        let mut m = MonitorWatch::new(NOW);
        assert!(!m.hear(
            [
                heartbeat(base, here, true, &ids),
                heartbeat(base, peer, true, &[])
            ],
            here,
            NOW
        ));
        tracker.observe([&chat], &Signals::default(), NOW);
        let mut done = chat.clone();
        end(&mut done);
        let candidate = Completion::incoming(Some(&chat), &done, NOW).unwrap();
        assert!(!candidate.matches(&chat));
        assert!(candidate.matches(&done));
        assert!(Completion::incoming(Some(&done), &done, NOW).is_none());
        assert!(Completion::incoming(None, &done, NOW + 86_400_000).is_none());
        assert!(Completion::incoming(Some(&chat), &done, NOW + 86_400_000).is_some());
        m.completes(&done, Some(peer), NOW);
        assert_eq!(m.next(NOW), Some(NOW + 15_000));
        let observe = |tracker: &mut Tracker, m: &MonitorWatch, now| {
            tracker.observe(
                [&done],
                &Signals {
                    checking: m.checking(),
                    monitored: m.monitored(now),
                    ..Default::default()
                },
                now,
            )
        };
        let held = observe(&mut tracker, &m, NOW);
        assert!(held.notices.is_empty() && held.pending == 0 && !tracker.unseen(&id));
        // A different computer changes. The relevant report is still old.
        assert!(!m.hear(
            [
                heartbeat(base + 1, here, true, &[]),
                heartbeat(base + 1, "other", true, &[]),
                heartbeat(base, peer, true, &[])
            ],
            here,
            NOW + 1
        ));
        assert!(m.checking().contains(id.as_str()));
        assert!(m.hear(
            [
                heartbeat(base + 3, here, true, &[]),
                heartbeat(base + 2, peer, true, &ids)
            ],
            here,
            NOW + 3
        ));
        assert!(m.checking().is_empty());
        assert_eq!(m.keeper(&id, NOW + 3), Some(peer));
        // Last word includes a watch even after a lost poll or offline transition.
        assert!(!m.unheard());
        assert!(!m.hear([heartbeat(base + 1, peer, false, &[])], here, NOW + 4));
        let due = NOW + 2 + 300_000;
        assert_eq!(m.next(NOW + 5), Some(due));
        let held = observe(&mut tracker, &m, due - 1);
        assert!(held.notices.is_empty() && held.pending == 0 && !tracker.unseen(&id));
        assert_eq!(m.keeper(&id, due), None);
        assert_eq!(m.next(due), None);
        let sent = observe(&mut tracker, &m, due);
        assert_eq!(sent.notices.len(), 1);
        assert_eq!(sent.pending, 1);
        assert!(tracker.unseen(&id));
        assert!(observe(&mut tracker, &m, due + 1).notices.is_empty());
    }
}

#[test]
fn prior_update_dots_wait_for_monitor_reports_but_errors_still_need_the_reader() {
    let mut c = live();
    let mut other = live();
    let mut tracker = Tracker::new(NOW);
    let id = c.id.clone();
    let peer = other.id.clone();
    let group = [id.as_str(), peer.as_str()];
    let mut signals = Signals::default();
    tracker.observe([&c, &other], &signals, NOW);
    // A message arrived during the turn. Keep that dot while replying.
    Arc::make_mut(c.messages.last_mut().unwrap())
        .extra
        .insert("interim".into(), json!([{}]));
    tracker.observe([&c, &other], &signals, NOW + 1);
    assert!(tracker.shows_dot(&group, true, false));
    assert!(!tracker.shows_dot(&[peer.as_str()], false, false));
    end(&mut c);
    signals.checking.insert(id.as_str());
    tracker.observe([&c, &other], &signals, NOW + 2);
    assert!(tracker.unseen(&id));
    assert!(!tracker.shows_dot(&group, false, false));
    signals.checking.clear();
    signals.monitored.insert(peer.as_str());
    tracker.observe([&c, &other], &signals, NOW + 3);
    assert!(!tracker.shows_dot(&group, false, false));
    assert!(tracker.shows_dot(&[id.as_str()], false, false));
    Arc::make_mut(other.messages.last_mut().unwrap()).status = Status::Error;
    tracker.observe([&c, &other], &signals, NOW + 4);
    assert!(tracker.shows_dot(&group, false, false));
    assert!(tracker.shows_dot(&[peer.as_str()], false, false));
    assert!(!tracker.shows_dot(&group, false, true));
}

#[test]
fn failure_omission_replacement_timeout_and_signout_release_only_applicable_holds() {
    let mut done = live();
    end(&mut done);
    let mut second = live();
    end(&mut second);
    let mut watch = MonitorWatch::new(NOW);
    let ids = [second.id.clone()];
    watch.hear(
        [
            heartbeat(NOW, "old", true, &ids),
            heartbeat(NOW, "remote", true, &[]),
        ],
        "self",
        NOW,
    );
    watch.completes(&done, Some("remote"), NOW);
    watch.completes(&second, Some("old"), NOW);
    assert!(watch.hear([heartbeat(NOW, "old", true, &ids)], "self", NOW + 2));
    assert_eq!(watch.checking().len(), 1);
    assert!(watch.checking().contains(second.id.as_str()));
    assert!(watch.unheard());
    assert_eq!(watch.keeper(&second.id, NOW + 2), Some("old"));
    assert!(watch.checking().is_empty());
    assert!(watch.hear(
        [Heartbeat {
            start: Some("new-app"),
            ..heartbeat(NOW + 4, "old", true, &[])
        }],
        "self",
        NOW + 4
    ));
    assert_eq!(watch.keeper(&second.id, NOW + 4), None);
    watch.completes(&done, Some("remote"), NOW + 5);
    watch.prune(NOW + 15_004, |_| Some(&done));
    assert_eq!(watch.checking().len(), 1);
    watch.prune(NOW + 15_005, |_| Some(&done));
    assert_eq!(watch.checking().len(), 0);
    watch.completes(&done, None, NOW + 20_000);
    watch.prune(NOW + 20_001, |_| None);
    assert!(watch.checking().is_empty());
    let initial = Completion::incoming(None, &done, NOW).unwrap();
    watch.completes(&done, None, NOW + 20_002);
    Arc::make_mut(done.messages.last_mut().unwrap()).run_id = Some(new_id());
    watch.prune(NOW + 20_002, |_| Some(&done));
    assert!(watch.checking().is_empty());
    assert!(!initial.matches(&done));
    watch.completes(&done, None, NOW + 20_002);
    Arc::make_mut(done.messages.last_mut().unwrap()).id = new_id();
    watch.prune(NOW + 20_003, |_| Some(&done));
    assert!(watch.checking().is_empty());
    watch.hear(
        [heartbeat(NOW + 22_000, "old", true, &ids)],
        "self",
        NOW + 22_000,
    );
    watch.completes(&done, None, NOW + 22_000);
    assert!(watch.forget(NOW + 22_001));
    assert!(watch.monitored(NOW + 22_002).is_empty());
    assert!(watch.checking().is_empty());
}

#[test]
fn only_the_grid_suppresses_sibling_questions_and_only_an_authoring_assistant_alerts() {
    for grid in [true, false] {
        let mut tracker = Tracker::new(NOW);
        let lead = live();
        let mut companion = live();
        let mut assistant = live();
        let mut worker = live();
        let lead_id = lead.id.clone();
        let assistant_id = assistant.id.clone();
        let worker_id = worker.id.clone();
        let groups = [json!({"runs":[{"conversationId":lead.id},{"conversationId":companion.id}]})];
        let signals = Signals {
            open: Some(&lead_id),
            foreground: true,
            comparisons: &groups,
            single: !grid,
            hidden: [assistant_id.as_str(), worker_id.as_str()].into(),
            assistants: [assistant_id.as_str()].into(),
            ..Default::default()
        };
        tracker.observe([&lead, &companion, &assistant, &worker], &signals, NOW);
        for chat in [&mut companion, &mut assistant, &mut worker] {
            Arc::make_mut(chat.messages.last_mut().unwrap())
                .extra
                .insert(
                    "questions".into(),
                    json!([{"id":new_id(),"status":"pending"}]),
                );
        }
        let batch = tracker.observe([&lead, &companion, &assistant, &worker], &signals, NOW + 1);
        assert_eq!(batch.notices.len(), if grid { 1 } else { 2 });
        assert_eq!(batch.pending, 1);
        assert!(batch.notices.iter().all(|n| n.kind == Kind::Attention));
        end(&mut assistant);
        end(&mut worker);
        let batch = tracker.observe([&lead, &companion, &assistant, &worker], &signals, NOW + 2);
        assert!(batch.notices.is_empty());
    }
}
#[test]
fn a_resumed_window_expires_an_offline_report_even_if_its_timer_was_suspended() {
    let mut watch = MonitorWatch::new(NOW);
    let ids = [new_id()];
    assert!(watch.hear([heartbeat(NOW, "peer", true, &ids)], "self", NOW));
    assert!(!watch.hear([heartbeat(NOW, "peer", false, &ids)], "self", NOW + 299_999));
    assert!(watch.hear([heartbeat(NOW, "peer", false, &ids)], "self", NOW + 300_000));
    assert!(watch.monitored(NOW + 300_000).is_empty());
    assert!(!watch.hear([heartbeat(NOW, "peer", false, &ids)], "self", NOW + 300_001));
}
