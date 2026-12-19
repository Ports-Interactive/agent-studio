use serde_json::{Value, json};
use std::sync::Arc;
use studio_alerts::*;
use studio_domain::{
    ABANDONED, Block, COPIED, Chat, INTERRUPTED, Message, Settings, Status, iso, new_id,
};

const NOW: u64 = 1_755_555_555_000;

fn chat() -> Chat {
    let mut chat = Chat::new(Settings::default(), None, NOW);
    chat.title = "  Test\n  project ".into();
    chat.messages
        .push(Arc::new(Message::reply(Settings::default(), NOW)));
    chat
}
fn last(chat: &mut Chat) -> &mut Message {
    Arc::make_mut(chat.messages.last_mut().unwrap())
}
fn tool(name: &str, parent: Option<&str>) -> Arc<Block> {
    Arc::new(
        serde_json::from_value(
            json!({"type":"activity","text":"Tool","tool":{"name":name,"parentId":parent}}),
        )
        .unwrap(),
    )
}
fn progress(id: &str, text: &str) -> Arc<Block> {
    Arc::new(
        serde_json::from_value(
            json!({"type":"activity","text":text,"progress":{"id":id,"revision":1}}),
        )
        .unwrap(),
    )
}

#[test]
fn baseline_and_known_history_are_quiet_even_after_reopen() {
    let mut tracker = Tracker::new(NOW);
    let mut c = chat();
    last(&mut c).status = Status::Complete;
    let mut watch = |c: &Chat| tracker.observe([c], &Default::default(), NOW);
    assert!(watch(&c).notices.is_empty());
    last(&mut c).status = Status::Running;
    assert!(watch(&c).notices.is_empty());
    last(&mut c).status = Status::Complete;
    assert!(watch(&c).notices.is_empty());
    let mut old = chat();
    last(&mut old).created_at = iso(NOW - 61_000);
    last(&mut old).status = Status::Complete;
    assert!(watch(&old).notices.is_empty());
    let mut future = chat();
    last(&mut future).created_at = iso(NOW + 1);
    last(&mut future).status = Status::Complete;
    assert!(watch(&future).notices.is_empty());
    assert!(tracker.unread().is_empty());
}

#[test]
fn a_newly_received_reply_can_last_for_days_and_alert_exactly_once() {
    let mut tracker = Tracker::new(NOW);
    let mut c = chat();
    let id = c.active_run().unwrap().to_owned();
    tracker.observe([], &Default::default(), NOW);
    last(&mut c)
        .blocks
        .push(Arc::new(Block::markdown("## Result\n**Saved**.".into())));
    last(&mut c).status = Status::Complete;
    let later = NOW + 9 * 86_400_000;
    let batch = tracker.observe([&c], &Default::default(), later);
    assert_eq!(batch.pending, 1);
    assert_eq!(batch.notices.len(), 1);
    assert_eq!(
        serde_json::to_value(&batch.notices[0]).unwrap(),
        json!({
            "kind":"complete","tag":format!("{id}:terminal"),"conversationId":c.id,"title":"Test project","body":"Result: Saved."
        })
    );
    assert!(tracker.unseen(&c.id));
    let original = c.messages.last().unwrap().clone();
    assert_eq!(
        Arc::strong_count(&original),
        2,
        "tracker must not keep message content"
    );
    c.messages
        .push(Arc::new(Message::reply(Settings::default(), later)));
    last(&mut c).extra.insert("idleCompact".into(), json!(true));
    let batch = tracker.observe([&c], &Default::default(), later + 1);
    assert!(batch.notices.is_empty());
    assert_eq!(batch.pending, 1);
    assert!(tracker.unseen(&c.id));
    assert!(tracker.mark_read(&c.id));
    assert!(!tracker.unseen(&c.id));
    assert_eq!(
        tracker
            .observe([&c], &Default::default(), later + 2)
            .pending,
        1
    );
    c.messages.pop();
    assert!(
        tracker
            .observe([&c], &Default::default(), later + 3)
            .notices
            .is_empty()
    );
}

#[test]
fn only_top_level_question_tools_and_recorded_attention_count() {
    let mut c = chat();
    let reply = last(&mut c);
    reply
        .blocks
        .push(Arc::new(Block::markdown("Should I proceed?".into())));
    reply.blocks.push(tool("AskUserQuestion", Some("subagent")));
    assert!(!requests_attention(reply));
    for name in [
        "CLAUDE:askUserQuestion",
        "studio.Request_User_Input",
        "functions/request_user_input_async",
    ] {
        reply.blocks.push(tool(name, None));
        assert!(requests_attention(reply));
        assert!(!awaiting_answer(reply));
        reply.blocks.pop();
    }
    reply.blocks.push(tool("AskUserQuestion", None));
    reply
        .extra
        .insert("questions".into(), json!([{"status":"answered"}]));
    assert!(!requests_attention(reply));
    reply
        .extra
        .insert("elicitations".into(), json!([{"status":"pending"}]));
    assert!(requests_attention(reply) && awaiting_answer(reply));
}

#[test]
fn questions_wait_for_recorded_text_and_elicitations_hide_server_names() {
    let mut tracker = Tracker::new(NOW);
    let mut c = chat();
    let id = c.id.clone();
    let mut signals = Signals::default();
    signals.monitored.insert(&id);
    tracker.observe([&c], &signals, NOW);
    last(&mut c)
        .blocks
        .push(tool("studio.request_user_input", None));
    let batch = tracker.observe([&c], &signals, NOW + 8);
    assert!(batch.notices.is_empty() && batch.pending == 0);
    assert_eq!(batch.next_wake, Some(NOW + 5008));
    let a = new_id();
    let b = new_id();
    let form = new_id();
    last(&mut c).extra.insert(
        "questions".into(),
        json!([
            {"status":"pending","id":a,"questions":[{"question":"Pick **a**."}]},
            {"status":"pending","id":b,"questions":[{"question":"Pick b."}]}
        ]),
    );
    last(&mut c).extra.insert(
        "elicitations".into(),
        json!([{"status":"pending","id":form,"serverName":"Private server"}]),
    );
    let batch = tracker.observe([&c], &signals, NOW + 50);
    assert_eq!(batch.next_wake, None);
    assert_eq!(batch.pending, 1);
    assert_eq!(batch.notices.len(), 3);
    assert_eq!(
        batch.notices[0].body.as_deref(),
        Some("An MCP server requests your input.")
    );
    assert_eq!(batch.notices[1].body.as_deref(), Some("Question: Pick a."));
    assert_eq!(batch.notices[2].body.as_deref(), Some("Question: Pick b."));
    assert!(
        batch.notices[0]
            .tag
            .ends_with(&format!(":elicitation:{form}"))
    );
    assert!(batch.notices[1].tag.ends_with(":attention"));
    assert!(batch.notices[2].tag.ends_with(&format!(":attention:{b}")));
    assert!(
        tracker
            .observe([&c], &signals, NOW + 10_000)
            .notices
            .is_empty()
    );
}

#[test]
fn a_late_question_does_not_ring_again_after_the_grace() {
    let mut tracker = Tracker::new(NOW);
    let mut c = chat();
    tracker.observe([&c], &Default::default(), NOW);
    last(&mut c).blocks.push(tool("AskUserQuestion", None));
    let mut watch = |c: &Chat, after| tracker.observe([c], &Default::default(), NOW + after);
    assert_eq!(watch(&c, 0).next_wake, Some(NOW + 5000));
    assert_eq!(watch(&c, 4999).next_wake, Some(NOW + 5000));
    assert_eq!(
        watch(&c, 5000).notices[0].body.as_deref(),
        Some("Your agent asked for your input.")
    );
    last(&mut c).extra.insert(
        "questions".into(),
        json!([{"id":new_id(),"status":"pending","questions":[{"question":"Later"}]}]),
    );
    assert!(watch(&c, 5001).notices.is_empty());
}

#[test]
fn only_the_latest_recent_interim_alerts_and_every_key_is_consumed() {
    let mut tracker = Tracker::new(NOW);
    let mut c = chat();
    tracker.observe([&c], &Default::default(), NOW);
    let reply = last(&mut c);
    reply.blocks.extend([
        progress("one", "One"),
        progress("two", "Two!"),
        progress("late", "Stale"),
    ]);
    reply.extra.insert(
        "interim".into(),
        json!([
            {"id":"one","at":iso(NOW-20)},
            {"id":"two","at":iso(NOW-2)},
            {"id":"late","at":iso(NOW-600_000)},
            {"id":"unknown"}
        ]),
    );
    let batch = tracker.observe([&c], &Default::default(), NOW);
    assert_eq!(batch.notices.len(), 1);
    assert!(batch.notices[0].tag.ends_with(":message:two"));
    assert_eq!(batch.notices[0].body.as_deref(), Some("Two!"));
    assert!(tracker.mark_read(&c.id));
    assert!(
        tracker
            .observe([&c], &Default::default(), NOW + 1)
            .notices
            .is_empty()
    );
    let reply = last(&mut c);
    let unsafe_id = "opaque path/♟";
    reply.blocks.push(progress(unsafe_id, "Still working."));
    reply
        .extra
        .get_mut("interim")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(json!({"id":unsafe_id,"at":iso(NOW+1)}));
    let batch = tracker.observe([&c], &Default::default(), NOW + 2);
    assert!(!batch.notices[0].tag.contains(unsafe_id));
    assert_eq!(batch.notices[0].body.as_deref(), Some("Still working."));
    last(&mut c).status = Status::Complete;
    let batch = tracker.observe([&c], &Default::default(), NOW + 3);
    assert_eq!(batch.notices[0].body.as_deref(), Some("Still working."));
    assert!(batch.notices[0].tag.ends_with(":terminal"));
    tracker.observe([], &Default::default(), NOW + 4);
    assert!(tracker.unread().is_empty());
}

#[test]
fn failed_and_cancelled_replies_keep_the_correct_text() {
    let mut tracker = Tracker::new(NOW);
    tracker.observe([], &Default::default(), NOW);
    let mut c = chat();
    let msg = last(&mut c);
    msg.finish(Status::Error, Some("Error: Error:  Try again."), None);
    assert_eq!(
        tracker.observe([&c], &Default::default(), NOW).notices[0]
            .body
            .as_deref(),
        Some("Failed: Try again.")
    );
    c.messages
        .push(Arc::new(Message::reply(Settings::default(), NOW)));
    let msg = last(&mut c);
    msg.blocks.extend([
        progress("id", "Read [a](example)"),
        progress("studio-setup", "Private detail"),
    ]);
    msg.status = Status::Cancelled;
    assert_eq!(
        tracker.observe([&c], &Default::default(), NOW).notices[0]
            .body
            .as_deref(),
        Some("Stopped: Read a")
    );
    c.messages
        .push(Arc::new(Message::reply(Settings::default(), NOW)));
    let msg = last(&mut c);
    msg.extra.insert(
        "proposedPlans".into(),
        json!([{"text":"# Plan\n1. Add title"}]),
    );
    msg.status = Status::Complete;
    assert_eq!(
        tracker.observe([&c], &Default::default(), NOW).notices[0]
            .body
            .as_deref(),
        Some("Plan: Add title")
    );
}

#[test]
fn restored_interruptions_do_not_finish_until_reconciliation_and_replacement() {
    for reason in [ABANDONED, COPIED, INTERRUPTED] {
        let mut tracker = Tracker::new(NOW);
        let mut c = chat();
        tracker.observe([&c], &Default::default(), NOW);
        last(&mut c).finish(Status::Error, Some(reason), None);
        assert!(
            tracker
                .observe([&c], &Default::default(), NOW + 1)
                .notices
                .is_empty()
        );
        assert!(!tracker.unseen(&c.id));
        last(&mut c).extra.remove("error");
        last(&mut c).status = Status::Complete;
        assert_eq!(
            tracker
                .observe([&c], &Default::default(), NOW + 2)
                .notices
                .len(),
            1
        );
        assert!(tracker.unseen(&c.id));
        c.messages
            .push(Arc::new(Message::reply(Settings::default(), NOW + 3)));
        tracker.observe([&c], &Default::default(), NOW + 3);
        assert!(!tracker.unseen(&c.id));
    }
}

#[test]
fn monitor_completion_waits_for_an_authoritative_report_and_manual_archiving_is_quiet() {
    for manual in [true, false] {
        let mut tracker = Tracker::new(NOW);
        let mut c = chat();
        let id = c.id.clone();
        tracker.observe([&c], &Default::default(), NOW);
        last(&mut c).status = Status::Complete;
        let mut signals = Signals::default();
        signals.checking.insert(&id);
        assert!(tracker.observe([&c], &signals, NOW + 1).notices.is_empty());
        signals.checking.clear();
        signals.monitored.insert(&id);
        let batch = tracker.observe([&c], &signals, NOW + 2);
        assert!(batch.notices.is_empty() && batch.pending == 0);
        c.extra.insert("archived".into(), json!(true));
        if manual {
            c.updated_at = iso(NOW + 3);
        }
        signals.monitored.clear();
        let batch = tracker.observe([&c], &signals, NOW + 3);
        assert_eq!(batch.notices.len(), usize::from(!manual));
        assert_eq!(tracker.unseen(&c.id), !manual);
    }
}

#[test]
fn comparison_siblings_and_workflow_chats_suppress_only_their_own_events() {
    let mut tracker = Tracker::new(NOW);
    let mut lead = chat();
    let mut second = chat();
    let mut hidden = chat();
    let hidden_id = hidden.id.clone();
    let groups = [json!({"runs":[{"conversationId":lead.id},{"conversationId":second.id}]})];
    let mut signals = Signals {
        comparisons: &groups,
        ..Default::default()
    };
    signals.hidden.insert(&hidden_id);
    tracker.observe([&lead, &second, &hidden], &signals, NOW);
    last(&mut lead).status = Status::Complete;
    last(&mut hidden).status = Status::Complete;
    let batch = tracker.observe([&lead, &second, &hidden], &signals, NOW);
    assert!(batch.notices.is_empty() && batch.pending == 0);
    last(&mut second).extra.insert(
        "questions".into(),
        json!([{"id":new_id(),"status":"pending"}]),
    );
    let batch = tracker.observe([&lead, &second, &hidden], &signals, NOW);
    assert_eq!(batch.notices[0].kind, Kind::Attention);
    assert_eq!(batch.pending, 1);
    let lead_id = lead.id.clone();
    signals.open = Some(&lead_id);
    signals.foreground = true;
    last(&mut second).status = Status::Complete;
    let batch = tracker.observe([&lead, &second, &hidden], &signals, NOW);
    assert!(batch.notices.is_empty() && batch.pending == 1);
    assert!(!tracker.unseen(&lead.id));
    signals.foreground = false;
    signals.open = None;
    signals.hidden.clear();
    let batch = tracker.observe([&lead, &second, &hidden], &signals, NOW + 1);
    assert!(batch.notices.is_empty() && batch.pending == 2);
}

#[test]
fn a_more_recent_job_status_and_limits_affect_badges_without_reading_a_chat() {
    let mut c = chat();
    let id = c.id.clone();
    let run = c.active_run().unwrap().to_owned();
    let mut signals = Signals::default();
    signals.monitored.insert(&id);
    for (status, count) in [
        ("waiting", 1),
        ("complete", 0),
        ("running", 0),
        ("error", 1),
        ("reserved", 0),
    ] {
        signals.run_status.insert(&run, status);
        assert_eq!(listed_pending([&c], &signals, NOW), count);
    }
    let msg = last(&mut c);
    msg.status = Status::Error;
    msg.extra.insert(
        "usageLimit".into(),
        json!({"revision":1,"text":"Limit reached."}),
    );
    msg.extra
        .insert("autoContinue".into(), json!({"at":iso(NOW+60_000)}));
    assert_eq!(listed_pending([&c], &signals, NOW), 0);
    assert_eq!(listed_pending([&c], &signals, NOW + 361_000), 1);
}

#[test]
fn badge_wakes_for_a_reset_without_a_continuation_or_workspace_change() {
    let limit = |plan: Value| {
        let mut chat = chat();
        let reply = last(&mut chat);
        reply.status = Status::Error;
        reply.extra.insert(
            "usageLimit".into(),
            json!({"revision":1,"text":"Limit reached."}),
        );
        reply.extra.insert("autoContinue".into(), plan);
        chat
    };
    let off = limit(json!({"off":true,"at":iso(NOW+61_000)}));
    let held = limit(json!({"held":true,"at":iso(NOW+70_000)}));
    let unknown = limit(json!({"off":true}));
    let mut tracker = Tracker::new(NOW);
    let mut at = |delta| tracker.observe([&held, &unknown, &off], &Signals::default(), NOW + delta);
    let waiting = at(0);
    assert_eq!(waiting.pending, 0);
    assert_eq!(waiting.next_wake, Some(NOW + 1_000));
    assert_eq!(at(999).pending, 0);
    let one = at(1_000);
    assert_eq!(one.pending, 1);
    assert_eq!(one.next_wake, Some(NOW + 10_000));
    assert!(one.notices.is_empty());
    let two = at(10_000);
    assert_eq!(two.pending, 2);
    assert_eq!(two.next_wake, None, "an unknown reset is not a timer");
    assert!(two.notices.is_empty());

    let comparisons = [json!({"runs":[{"conversationId":held.id},{"conversationId":off.id}]})];
    let signals = Signals {
        comparisons: &comparisons,
        ..Default::default()
    };
    let mut rows = |delta| tracker.observe([&held, &off], &signals, NOW + delta);
    assert_eq!(rows(0).next_wake, Some(NOW + 1_000));
    assert_eq!(rows(1_000).pending, 0, "another member is still limited");
    assert_eq!(rows(10_000).pending, 1);
}

#[test]
fn stale_heartbeats_and_a_new_host_session_have_distinct_meanings() {
    let mut reports = MonitorReports::new(NOW);
    assert_eq!(reports.state("desktop", NOW, None), ReportState::Awaited);
    reports.hear("desktop", ["a"], NOW, Some("first"));
    reports.hear("desktop", ["obsolete"], NOW - 1, None);
    assert_eq!(reports.start("desktop"), Some("first"));
    assert_eq!(reports.keeper("a", NOW), Some("desktop"));
    assert_eq!(reports.monitored(NOW).len(), 1);
    assert_eq!(
        reports.state("desktop", NOW, Some("first")),
        ReportState::Said
    );
    assert_eq!(
        reports.state("desktop", NOW, Some("previous")),
        ReportState::Anew
    );
    assert_eq!(
        reports.state("desktop", NOW + 300_000, None),
        ReportState::Silent
    );
    assert!(reports.monitored(NOW + 300_000).is_empty());
}

#[test]
fn isolated_desktop_is_silent_without_recording_a_badge() {
    let mut quiet = Desktop::default();
    assert!(
        quiet.test().is_none() && quiet.settings().is_none() && quiet.set(true, true).is_none()
    );
    assert!(quiet.badge(4).is_none());
    let mut live = Desktop::new(true);
    assert_eq!(live.badge(4), Some(4));
    assert_eq!(live.badge(4), None);
    assert_eq!(live.badge(0), Some(0));
    let prompt = live.test().unwrap();
    assert_eq!(prompt.command, "desktop_notification");
    assert_eq!(prompt.args["notice"]["kind"], "test");
    assert!(prompt.args["notice"].get("title").is_none());
    let run = new_id();
    let alert = json!({"kind":"question","title":"Workflow","id":"a-1","text":"Continue?"});
    assert!(live.workflow(&run, &alert, true).is_none());
    let ask = live.workflow(&run, &alert, false).unwrap().args;
    assert_eq!(ask["notice"]["body"], "Question: Continue?");
    assert_eq!(ask["notice"]["tag"], format!("{run}:workflow:a-1"));
    assert_eq!(
        serde_json::from_value::<DesktopSettings>(json!({"enabled":true,"sound":false}))
            .unwrap()
            .last_error,
        None
    );
    assert!(serde_json::from_value::<DesktopSettings>(Value::Null).is_err());
}
