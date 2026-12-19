use serde_json::{Value, json};
use std::sync::Arc;
use studio_domain::*;

fn fixture() -> (Store, String, String) {
    let system = new_id();
    let env = new_id();
    let mut store = Store::default();
    let mut chat_ids = vec![];
    let fleet = &mut store.meta_mut().fleet;
    fleet.computers.push(Computer {
        id: system.clone(),
        name: "Local".into(),
        extra: Fields::new(),
    });
    fleet.environments.push(Environment {
        id: env.clone(),
        name: "Local".into(),
        computer_id: system.clone(),
        platform: "windows".into(),
        extra: Fields::new(),
    });
    for provider in [Provider::Codex, Provider::Claude] {
        let account = Account {
            id: new_id(),
            name: provider.name().into(),
            provider,
            purpose: "personal".into(),
            extra: Fields::new(),
        };
        let connection = Connection {
            id: new_id(),
            environment_id: env.clone(),
            account_id: account.id.clone(),
            profile: "isolated".into(),
            extra: Fields::new(),
        };
        let settings = Settings {
            provider,
            connection_id: Some(connection.id.clone()),
            ..Settings::default()
        };
        let chat = Chat::new(
            settings,
            Some(Location {
                computer_id: system.clone(),
                environment_id: env.clone(),
                path: "C:\\project".into(),
                ..Location::default()
            }),
            0,
        );
        store.meta_mut().fleet.accounts.push(account);
        store.meta_mut().fleet.connections.push(connection);
        chat_ids.push(chat.id.clone());
        store.insert(chat).unwrap();
    }
    (store, chat_ids.remove(0), chat_ids.remove(0))
}
#[test]
fn remember_the_model_heading_at_dispatch_for_each_connection_and_queued_reply() {
    let (mut store, codex, claude) = fixture();
    store.meta_mut().fleet.computers[0].name = "Bench".into();
    let id = store
        .get(&codex)
        .unwrap()
        .settings
        .connection_id
        .clone()
        .unwrap();
    let peer = store
        .get(&claude)
        .unwrap()
        .settings
        .connection_id
        .clone()
        .unwrap();
    let revision = store.revision();
    store
        .models
        .insert(id, vec![json!({"id":"","name":"CLI default · GPT-5.4"})]);
    store.models.insert(
        peer.clone(),
        vec![
            json!({"id":"","name":"CLI default · Sonnet 5"}),
            json!({"id":"other","name":"Unselected account choice"}),
        ],
    );
    assert_eq!(store.revision(), revision);
    let a = send(&mut store, &codex);
    let b = send(&mut store, &claude);
    assert_eq!(
        a.chat.messages[1].string("executionLabel"),
        "Codex · Bench / Local"
    );
    assert_eq!(a.chat.messages[1].string("modelName"), "GPT-5.4");
    assert_eq!(b.chat.messages[1].string("modelName"), "Sonnet 5");
    let item = store
        .enqueue(&claude, "Follow-up".into(), &new_id(), 3)
        .unwrap();
    store.models.get_mut(&peer).unwrap()[0]["name"] = json!("CLI default · Opus 5");
    store
        .finish(&b.run_id, Status::Complete, None, None, 4)
        .unwrap();
    store.meta_mut().fleet.accounts[1].name = "Renamed".into();
    let next = store.start_queued(&item, 5).unwrap();
    assert_eq!(
        next.chat.messages[1].string("executionLabel"),
        "Claude · Bench / Local"
    );
    assert_eq!(
        next.chat.messages[3].string("executionLabel"),
        "Renamed · Bench / Local"
    );
    assert_eq!(next.chat.messages[1].string("modelName"), "Sonnet 5");
    assert_eq!(next.chat.messages[3].string("modelName"), "Opus 5");
    let disk = store.export().unwrap();
    assert!(!disk.to_string().contains("Unselected account choice"));
    let saved = disk["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == claude)
        .unwrap();
    assert_eq!(saved["messages"][1]["modelName"], "Sonnet 5");
    assert_eq!(saved["messages"][3]["modelName"], "Opus 5");
}

#[test]
fn idle_compaction_is_identified_on_both_messages_and_does_not_reorder_the_chat() {
    let (mut store, _, id) = fixture();
    let original = send(&mut store, &id);
    store
        .finish(&original.run_id, Status::Complete, None, None, 50)
        .unwrap();
    let at = store.get(&id).unwrap().updated_at.clone();
    let run = store
        .start(
            &id,
            Some(Input::from("/compact")),
            RunOptions {
                compact: true,
                idle: true,
                ..Default::default()
            },
            100_000,
        )
        .unwrap();
    assert_eq!(run.request().unwrap()["compact"], true);
    assert!(run.chat.messages[2..].iter().all(|m| m.flag("idleCompact")));
    assert!(run.chat.messages[3].flag("compact"));
    assert_eq!(run.chat.updated_at, at);
    store
        .finish(&run.run_id, Status::Complete, None, None, 100_250)
        .unwrap();
    assert_eq!(store.get(&id).unwrap().updated_at, at);
}

fn observed() -> (Store, String, String, UnclaimedReplies) {
    let (mut store, id, _) = fixture();
    let host = store.meta.fleet.environments[0].id.clone();
    let chat = store.edit(&id).unwrap();
    let mut message = Message::reply(chat.settings.clone(), 100);
    message.extra.insert("backgroundWait".into(), json!(55));
    message.extra.insert("resting".into(), json!({"until":200}));
    chat.messages.push(Arc::new(message));
    let mut watch = UnclaimedReplies::default();
    watch.observe(chat);
    (store, id, host, watch)
}

#[test]
fn abandoned_reply_needs_two_definitive_checks_after_the_last_interruption() {
    use std::time::Duration;
    let (mut store, id, host, mut watch) = observed();
    let t = web_time::Instant::now();
    let at = |ms| t + Duration::from_millis(ms);
    let check = watch.due(&store, &host, None, t, |_| false).pop().unwrap();
    assert!(watch.due(&store, &host, None, t, |_| false).is_empty());
    let before = store.revision();
    assert!(watch.checked(check, true, &mut store, &host, t).is_none());
    assert!(
        watch
            .due(&store, &host, None, at(19999), |_| false)
            .is_empty()
    );
    let missed = watch
        .due(&store, &host, None, at(20000), |_| false)
        .pop()
        .unwrap();
    assert!(
        watch
            .checked(missed, false, &mut store, &host, at(20001))
            .is_none()
    );
    let first = watch
        .due(&store, &host, None, at(22500), |_| false)
        .pop()
        .unwrap();
    assert!(
        watch
            .checked(first, true, &mut store, &host, at(22500))
            .is_none()
    );
    // A poll of the same chat leaves the proof intact.
    watch.observe(store.get(&id).unwrap());
    let second = watch
        .due(&store, &host, None, at(42500), |_| false)
        .pop()
        .unwrap();
    assert_eq!(store.revision(), before);
    assert_eq!(
        watch
            .checked(second, true, &mut store, &host, at(42500))
            .unwrap()
            .chat,
        id
    );
    let message = &store.get(&id).unwrap().messages[0];
    assert_eq!(message.status, Status::Cancelled);
    assert_eq!(message.string("error"), ABANDONED);
    assert!(message.get("resting").is_null() && message.get("backgroundWait").is_null());
    assert!(store.revision() > before);
}

#[test]
fn stop_supersedes_an_earlier_check_but_never_an_owner_or_replacement() {
    let t = web_time::Instant::now();
    for case in ["missing", "live", "other-host", "replaced", "failed"] {
        let (mut store, id, host, mut watch) = observed();
        let pending = watch.due(&store, &host, None, t, |_| false).pop().unwrap();
        let urgent = watch
            .due(&store, &host, Some(&id), t, |_| false)
            .pop()
            .unwrap();
        assert!(watch.checked(pending, true, &mut store, &host, t).is_none());
        let run = urgent.key.run.clone();
        match case {
            "live" => store.follow(&id, &run).unwrap(),
            "other-host" => {
                store.meta_mut().fleet.environments[0]
                    .extra
                    .insert("discoveredOn".into(), json!(new_id()));
            }
            "replaced" => Arc::make_mut(&mut store.edit(&id).unwrap().messages[0]).id = new_id(),
            _ => {}
        }
        let result = watch.checked(urgent, case != "failed", &mut store, &host, t);
        assert_eq!(result.is_some(), case == "missing", "{case}");
        assert_eq!(
            store.get(&id).unwrap().active_run().is_none(),
            case == "missing",
            "{case}"
        );
    }
}

#[test]
fn unowned_checks_are_scoped_to_the_execution_computer_and_original_settings() {
    let t = web_time::Instant::now();
    let (mut store, id, host, mut watch) = observed();
    assert!(
        watch
            .due(&store, &new_id(), Some(&id), t, |_| false)
            .is_empty()
    );
    let parent = new_id();
    store.meta_mut().fleet.environments[0]
        .extra
        .insert("discoveredOn".into(), json!(parent));
    let chat = store.edit(&id).unwrap();
    chat.location = None;
    chat.settings.connection_id = None;
    watch.observe(chat);
    assert!(watch.due(&store, &parent, None, t, |_| true).is_empty());
    assert_eq!(watch.due(&store, &parent, None, t, |_| false).len(), 1);
    assert!(watch.due(&store, &host, Some(&id), t, |_| false).is_empty());
}

fn send(s: &mut Store, id: &str) -> Run {
    s.start(id, Some(Input::from("Hello")), RunOptions::default(), 2)
        .unwrap()
}
#[test]
fn rejected_events_do_not_detach_a_saved_reply_or_open_an_untrusted_page() {
    let (mut store, chat, _) = fixture();
    let run = send(&mut store, &chat).run_id;
    let page = new_id();
    let record = |revision, url: &str| {
        json!({"kind":"publishedartifact","open":true,"live":true,
            "publishedArtifact":{"revision":revision,"id":page,"title":"Page","url":url}})
    };
    let good = record(1, &format!("https://claude.ai/code/artifact/{page}"));
    assert_eq!(
        store.apply(&run, Event::from_wire(good.clone()).unwrap()),
        Update::ShowArtifact {
            id: page.clone(),
            live: true,
            published: true
        }
    );
    let initial = store.snapshot(&chat).unwrap();
    let revision = store.revision();
    store.saved(revision);
    for malformed in [
        record(2, "https://example.org/code/artifact/untrusted"),
        json!({"kind":"artifact","open":true,"artifact":{"id":"page","revision":2,"language":"svg","title":"Page","source":"\0"}}),
        json!({"kind":"question","question":{"id":new_id(),"revision":1,"status":"pending","questions":[]}}),
        json!({"kind":"tool","tool":{"id":"a","revision":1,"category":"tool","name":"Read","status":"complete","output":{"lines":3,"bytes":-2}}}),
        json!({"kind":"usage","revision":1,"cachedInput":"untrusted"}),
        json!({"kind":"untrusted"}),
        json!({"kind":"text","text":{"untrusted":"value"}}),
    ] {
        let error = Event::from_wire(malformed).unwrap_err();
        assert!(
            !error.contains("untrusted"),
            "Do not echo raw data on failure."
        );
    }
    let other = new_id();
    for receipt in [
        json!({"kind":"timespent","timeSpent":{"version":1,"revision":1,"runId":other,"spent":{"tool":1}}}),
        json!({"kind":"accountusage","accountUsage":{"version":1,"revision":2,"runId":other,"before":null,"after":null}}),
        json!({"kind":"steering","steering":{"id":new_id(),"runId":other,"sequence":1,"text":"Wait"}}),
        json!({"kind":"elicitation","elicitation":{"id":new_id(),"runId":other,"revision":1,"mode":"form","status":"pending","serverName":"Test"}}),
        json!({"kind":"sentfiles","sentFiles":{"id":"group","runId":other,"revision":1,"toolId":"call","files":[{"index":0,"name":"Test","mediaType":"image/png","bytes":2}]}}),
    ] {
        assert_eq!(
            store.apply(&run, Event::from_wire(receipt).unwrap()),
            Update::Ignored
        );
        assert!(Arc::ptr_eq(&initial, &store.snapshot(&chat).unwrap()));
    }
    assert!(!store.unsaved());
    assert_eq!(store.revision(), revision);
    assert_eq!(
        store.apply(&run, Event::from_wire(good.clone()).unwrap()),
        Update::Ignored
    );
    assert_eq!(
        store
            .get(&chat)
            .unwrap()
            .running()
            .unwrap()
            .list("publishedArtifacts"),
        [good["publishedArtifact"].clone()]
    );
    assert_eq!(
        store.apply(
            &run,
            Event::from_wire(json!({"kind":"text","text":"Still live"})).unwrap()
        ),
        Update::Changed
    );
}

#[test]
fn private_tool_and_form_data_never_leave_the_live_transport() {
    let (mut store, chat, _) = fixture();
    let run = send(&mut store, &chat).run_id;
    let call = json!({"kind":"tool","tool":{"category":"tool","id":"action","status":"complete",
        "revision":1,"name":"Read","output":{"lines":3,"bytes":420,"raw":"not-for-saving"},"extra":"not-for-saving"}});
    let receipt = json!({"kind":"elicitation","elicitation":{"id":new_id(),"runId":run,"status":"accepted",
        "revision":2,"serverName":"Server","mode":"form","values":{"x":"not-for-saving"}}});
    for event in [call, receipt] {
        assert_eq!(
            store.apply(&run, Event::from_wire(event).unwrap()),
            Update::Changed
        );
    }
    let saved = serde_json::to_string(&store.export().unwrap()).unwrap();
    assert!(!saved.contains("not-for-saving"));
    let message = store.get(&chat).unwrap().running().unwrap();
    assert_eq!(
        message.blocks[0].tool().unwrap()["output"],
        json!({"lines":3,"bytes":420})
    );
    assert_eq!(message.list("elicitations")[0]["status"], "accepted");
}

#[test]
fn writing_a_question_does_not_detach_an_in_flight_snapshot() {
    let (mut s, _, id) = fixture();
    let run = send(&mut s, &id).run_id;
    let initial = s.snapshot(&id).unwrap();
    let revision = s.revision();
    s.saved(revision);
    let draft = |n| {
        serde_json::from_value::<Event>(json!({
            "kind":"questiondraft",
            "questionDraft":{"id":"tool","revision":n,"questions":[{"question":"Writing"}]}
        }))
        .unwrap()
    };
    for n in 1..=20 {
        assert!(matches!(s.apply(&run, draft(n)), Update::QuestionDraft {
            details: Some(item), ..
        } if item["revision"] == n));
        assert!(Arc::ptr_eq(&initial, &s.snapshot(&id).unwrap()));
    }
    for signal in [Event::SkillsChanged, Event::Takeover] {
        let update = s.apply(&run, signal);
        assert!(!update.persisted() && update != Update::Ignored);
    }
    assert!(!s.unsaved());
    assert_eq!(s.revision(), revision);
    assert!(Arc::ptr_eq(&initial, &s.snapshot(&id).unwrap()));
    assert_eq!(s.apply(&new_id(), draft(21)), Update::Ignored);

    let receipt = json!({"id":new_id(),"revision":1,"status":"pending","questions":[]});
    let event = Event::Question {
        question: receipt,
        draft: Some("tool".into()),
    };
    assert_eq!(s.apply(&run, event), Update::Changed);
    assert!(s.unsaved_chat(&id));
    assert!(!Arc::ptr_eq(&initial, &s.snapshot(&id).unwrap()));
    let saved = s.get(&id).unwrap().running().unwrap();
    assert_eq!(saved.list("questions").len(), 1);
    assert!(!serde_json::to_string(saved).unwrap().contains("Writing"));
    s.finish(&run, Status::Cancelled, None, None, 10).unwrap();
    assert_eq!(s.apply(&run, draft(22)), Update::Ignored);
}

#[test]
fn snoozes_wait_for_a_new_start_and_are_invalidated_by_the_last_message() {
    let (mut s, id, other) = fixture();
    assert!(!s.set_snooze(&id, Some(1)));
    let run = send(&mut s, &id);
    s.edit(&id)
        .unwrap()
        .extra
        .insert("archived".into(), json!(true));
    assert!(!s.set_snooze(&id, Some(3)));
    s.finish(&run.run_id, Status::Complete, None, None, 4)
        .unwrap();
    let unknown = new_id();
    s.meta_mut().extra.insert(
        "snoozes".into(),
        json!([{"conversationId":unknown,"at":iso(4)}]),
    );
    assert!(s.set_snooze(&id, Some(5)));
    assert_eq!(s.snooze(&id, 5), Some(Snooze::Waiting));
    assert_eq!(s.snooze(&id, 6), Some(Snooze::Due));
    s.edit(&other)
        .unwrap()
        .extra
        .insert("archived".into(), json!(true));
    s.set_snooze(&other, Some(7));
    assert_eq!(s.due_snoozes(8), vec![other.as_str(), id.as_str()]);
    s.set_snooze(&id, Some(9));
    assert_eq!(s.due_snoozes(9), vec![other.as_str()]);
    send(&mut s, &id);
    assert_eq!(s.snooze(&id, u64::MAX), None);
    assert!(s.set_snooze(&other, None));
    assert_eq!(
        s.meta.list("snoozes"),
        &[json!({"conversationId":unknown,"at":iso(4)})]
    );
}

#[test]
fn history_uses_message_time_and_stable_ties_instead_of_rename_time() {
    let (mut s, id, _) = fixture();
    let time = timestamp("2026-04-16T00:30:00-03:00").unwrap();
    assert_eq!(iso(time), "2026-04-16T03:30:00.000Z");
    assert_eq!(timestamp(""), None);
    s.meta_mut().extra.insert(
        "appSessions".into(),
        json!([
            {"id":"after","startedAt":iso(time+5)},
            {"id":"same-b","startedAt":iso(time)},
            {"id":"same-a","startedAt":iso(time)}
        ]),
    );
    let chat = s.edit(&id).unwrap();
    chat.created_at = iso(time - 7);
    chat.updated_at = iso(time + 80);
    assert!(Timeline::new(&s.meta).used(s.get(&id).unwrap()).is_none());
    s.start(&id, Some(Input::from("Hello")), RunOptions::default(), time)
        .unwrap();
    let timeline = Timeline::new(&s.meta);
    assert_eq!(timeline.latest(), time + 5);
    assert_eq!(timeline.used(s.get(&id).unwrap()).unwrap().id, "same-b");
}

#[test]
fn resuming_a_limit_marks_only_the_generated_turn_and_clears_archive_and_rewind() {
    let (mut s, id, _) = fixture();
    let c = s.edit(&id).unwrap();
    c.extra.insert("archived".into(), json!(true));
    c.extra.insert("rewind".into(), json!({"at":2}));
    let run = s
        .start(
            &id,
            Some(Input::from("Continue where you left off.")),
            RunOptions {
                sent_by: studio_domain::TurnSource::Limit,
                ..Default::default()
            },
            10,
        )
        .unwrap();
    assert_eq!(run.chat.messages[0].string("sentBy"), "limit");
    assert!(!run.chat.archived() && !run.chat.extra.contains_key("rewind"));
    assert!(
        s.finish(&run.run_id, Status::Complete, None, Some(10), 20)
            .is_some()
    );
    let chat = send(&mut s, &id).chat;
    assert_eq!(chat.messages.len(), 4);
    assert!(chat.messages[2].get("sentBy").is_null());
}

#[test]
fn driver_turns_are_attributed_and_the_next_human_turn_keeps_its_own_scope() {
    let (mut s, id, other) = fixture();
    let from = s
        .get(&id)
        .unwrap()
        .location
        .as_ref()
        .unwrap()
        .environment_id
        .clone();
    s.edit(&id)
        .unwrap()
        .settings
        .extra
        .insert("persistent".into(), json!(true));
    let mission = json!({"runId":new_id(),"role":"orchestrator"});
    let driver = RunOptions {
        mission: Some(mission.clone()),
        sent_by: studio_domain::TurnSource::Workflow,
        ..Default::default()
    };
    let first = s
        .start(
            &id,
            Some(Input::from("Questions for the next meeting")),
            driver,
            0,
        )
        .unwrap();
    assert_eq!(first.chat.messages[0].string("sentBy"), "workflow");
    assert!(
        !first
            .chat
            .running()
            .unwrap()
            .settings
            .as_ref()
            .unwrap()
            .flag("persistent")
    );
    assert!(first.chat.settings.flag("persistent"));
    assert_eq!(first.request().unwrap()["mission"], mission);
    let queued = s
        .enqueue(&id, Input::from("Invite the team"), &from, 1)
        .unwrap();
    assert!(s.start_queued(&queued, 2).is_err());
    assert_eq!(s.queue(&id).count(), 1);
    assert!(
        s.finish(&first.run_id, Status::Complete, None, None, 3)
            .is_some()
    );
    let next = s
        .start_queued_with(
            &queued,
            RunOptions {
                mission: Some(mission.clone()),
                ..Default::default()
            },
            4,
        )
        .unwrap();
    assert_eq!(next.request().unwrap()["mission"], mission);
    assert_eq!(next.chat.messages[2].text(), "Invite the team");
    assert!(next.chat.messages[2].get("sentBy").is_null());
    assert_eq!(s.queue(&id).count(), 0);
    let assistant = s
        .start(
            &other,
            Some(Input::from("Change step two")),
            RunOptions {
                workflow_assistant: true,
                ..Default::default()
            },
            5,
        )
        .unwrap();
    assert_eq!(assistant.request().unwrap()["workflowAssistant"], true);
    assert!(assistant.request().unwrap().get("mission").is_none());
    assert!(!assistant.chat.messages[0].extra.contains_key("sentBy"));
}

#[test]
fn codex_proposal_requires_the_completed_last_turn_and_an_explicit_action() {
    let (mut store, id, other) = fixture();
    for chat in [&id, &other] {
        store
            .edit(chat)
            .unwrap()
            .settings
            .extra
            .insert("planMode".into(), json!(true));
        let run = send(&mut store, chat);
        let reply = run.chat.running().unwrap().id.clone();
        let proposal =
            json!({"id":new_id(),"revision":1,"text":"Review and change","complete":true});
        store.apply(
            &run.run_id,
            Event::ProposedPlan {
                proposed_plan: proposal,
            },
        );
        assert!(store.implement_plan(chat, &reply, 4).is_err());
        store.finish(&run.run_id, Status::Complete, None, None, 5);
        assert!(store.implement_plan(chat, "older", 6).is_err());
        assert!(store.get(chat).unwrap().settings.flag("planMode"));
        if *chat == other {
            assert!(store.implement_plan(chat, &reply, 7).is_err());
            continue;
        }
        let actual = store.implement_plan(chat, &reply, 7).unwrap();
        assert_eq!(actual.chat.messages[2].text(), "Please implement the plan.");
        assert!(
            actual.chat.messages[1]
                .settings
                .as_ref()
                .unwrap()
                .flag("planMode")
        );
        assert!(!actual.chat.settings.flag("planMode"));
        assert!(
            !actual.chat.messages[3]
                .settings
                .as_ref()
                .unwrap()
                .flag("planMode")
        );
        assert!(store.implement_plan(chat, &reply, 8).is_err());
    }
}
fn event(v: Value) -> Event {
    decode(v).unwrap()
}
fn answer(s: &mut Store, run: &Run, text: &str) {
    s.apply(
        &run.run_id,
        Event::Text {
            text: text.to_owned(),
        },
    );
}

#[test]
fn events_are_per_run_and_dispatch_is_frozen() {
    let (mut s, a, b) = fixture();
    let first = send(&mut s, &a);
    let second = send(&mut s, &b);
    assert!(
        s.start(&a, Some("blocked".into()), RunOptions::default(), 9)
            .is_err()
    );
    answer(&mut s, &first, "A");
    answer(&mut s, &second, "B");
    answer(&mut s, &first, "A中🦀");
    answer(&mut s, &second, "");
    assert_eq!(s.get(&a).unwrap().running().unwrap().text(), "A中🦀");
    assert_eq!(s.get(&b).unwrap().running().unwrap().text(), "");
    assert_eq!(s.get(&b).unwrap().running().unwrap().blocks.len(), 1);
    let next = s.get(&b).unwrap().settings.clone();
    s.edit(&a).unwrap().settings = next;
    assert_eq!(
        first.args().unwrap()["request"]["agent"]["provider"],
        "codex"
    );
    s.finish(&first.run_id, Status::Complete, None, Some(100), 102);
    answer(&mut s, &first, "late");
    let third = send(&mut s, &a);
    let request = third.request().unwrap();
    assert_eq!(request["accountSwitch"], true);
    assert_eq!(request["lastReply"]["runId"], first.run_id);
    assert_eq!(request["messages"][1]["text"], "A中🦀");
    assert_eq!(request["agent"]["provider"], "claude");
    assert_eq!(request["claudeInstructions"], DEFAULT_CLAUDE_INSTRUCTIONS);
}

#[test]
fn unverified_selection_or_wrong_folders_never_mutate_a_chat() {
    let (mut s, id, b) = fixture();
    s.edit(&id)
        .unwrap()
        .extra
        .insert("archived".into(), json!(true));
    let wrong = s.get(&b).unwrap().settings.connection_id.clone();
    s.edit(&id).unwrap().settings.connection_id = wrong;
    let before = s.export().unwrap();
    assert!(
        s.start(&id, Some("test".into()), RunOptions::default(), 0)
            .is_err()
    );
    assert_eq!(s.export().unwrap(), before);
    s.edit(&id).unwrap().settings.provider = Provider::Claude;
    s.edit(&id).unwrap().location.as_mut().unwrap().computer_id = new_id();
    assert!(
        s.start(&id, Some("test".into()), RunOptions::default(), 0)
            .is_err()
    );
    assert!(s.get(&id).unwrap().archived());
}

#[test]
fn old_patch_never_acknowledges_new_data_and_light_restores_only_matching_work() {
    let (mut s, id, b) = fixture();
    let before = s.patch().unwrap();
    let run = send(&mut s, &id);
    s.apply(
        &run.run_id,
        event(json!({"kind":"reasoning","id":"x","revision":1,"text":"Private","truncated":false})),
    );
    answer(&mut s, &run, "Read this");
    s.finish(&run.run_id, Status::Complete, None, Some(200), 202);
    s.saved(before.revision);
    let next = s.patch().unwrap();
    assert_eq!(next.upsert.len(), 1);
    assert_eq!(next.upsert[0].id, id);
    assert!(Arc::ptr_eq(&before.upsert[1], &s.snapshot(&b).unwrap()));
    assert!(before.upsert[0].messages.is_empty());
    assert!(!s.release_work(&id));
    s.saved(next.revision);
    let whole = s.get(&id).unwrap().clone();
    assert!(s.release_work(&id));
    assert!(s.export().is_err());
    assert!(
        s.start(&id, Some("unloaded".into()), RunOptions::default(), 0)
            .is_err()
    );
    s.edit(&id).unwrap().title = "New name".into();
    assert_eq!(
        s.patch().unwrap().args()["restore"][&id][0],
        whole.messages[1].id
    );
    let mut other = whole.clone();
    Arc::make_mut(&mut other.messages[1]).run_id = Some(new_id());
    assert!(s.hydrate(other).is_err());
    assert!(s.is_light(&id));
    s.hydrate(whole).unwrap();
    assert_eq!(s.get(&id).unwrap().messages[1].blocks.len(), 2);
    assert_eq!(s.get(&id).unwrap().title, "New name");
    let next = send(&mut s, &id);
    assert!(!next.request().unwrap().to_string().contains("Private"));
}
#[test]
fn takeover_changes_no_history_or_queue_until_the_ack_and_keeps_each_stream_on_its_own_message() {
    for earlier_finished in [false, true] {
        let (mut s, _, id) = fixture();
        let first = send(&mut s, &id);
        let old = first.run_id.as_str();
        let item = s
            .queue_input(&id, "Take over".into(), &new_id(), 40)
            .unwrap();
        assert!(
            s.propose_takeover(&id, &item, RunOptions::default(), 42)
                .is_err()
        );
        s.apply(
            old,
            Event::Text {
                text: "Waiting for the report.".into(),
            },
        );
        s.apply(old, Event::BackgroundWait { wait: Some(5) });
        assert_eq!(
            s.queue_actions(|_| QueueOwner::All).takeover,
            [(id.clone(), item.clone())]
        );
        s.edit(&id).unwrap().settings.model = "another".into();
        let rev = s.revision();
        let run = s
            .propose_takeover(&id, &item, RunOptions::default(), 43)
            .unwrap();
        let request = run.request().unwrap();
        assert_eq!(request["takeOver"]["runId"], old);
        assert_eq!(request["takeOver"]["wait"], 5);
        assert_eq!(
            request["takeOver"]["messages"][0]["blocks"][0]["text"],
            "Take over"
        );
        assert_eq!(
            request["takeOver"]["messages"][1]["tookOver"],
            first.chat.messages[1].id
        );
        assert_eq!(request["messages"][1]["role"], "assistant");
        assert_eq!(request["messages"][1]["text"], "Waiting for the report.");
        assert_eq!(request["messages"][2]["text"], "Take over");
        assert_eq!(s.revision(), rev);
        assert_eq!(s.get(&id).unwrap().messages.len(), 2);
        assert!(s.get(&id).unwrap().messages[1].running());
        assert_eq!(s.queue(&id).count(), 1);
        if earlier_finished {
            s.finish_message(old, Status::Complete, None, Some(25), 47)
                .unwrap();
        }
        let proposed: Takeover = decode(request["takeOver"].clone()).unwrap();
        let mut invalid = proposed.clone();
        Arc::make_mut(&mut invalid.messages[1])
            .extra
            .insert("tookOver".into(), json!(new_id()));
        let before = s.revision();
        assert!(
            s.join_takeover(&id, &run.run_id, &invalid, Some(&item))
                .is_err()
        );
        assert_eq!(s.revision(), before);
        assert!(
            s.join_takeover(&id, &run.run_id, &proposed, Some(&item))
                .unwrap()
        );
        assert!(
            !s.join_takeover(&id, &run.run_id, &proposed, Some(&item))
                .unwrap()
        );
        assert_eq!(s.queue(&id).count(), 0);
        if !earlier_finished {
            s.apply(
                old,
                Event::Text {
                    text: "First final".into(),
                },
            );
            s.finish_message(old, Status::Complete, None, Some(49), 60)
                .unwrap();
        }
        assert_eq!(s.get(&id).unwrap().active_run(), Some(run.run_id.as_str()));
        s.apply(
            &run.run_id,
            Event::Text {
                text: "Follow-up answer".into(),
            },
        );
        s.finish_message(&run.run_id, Status::Complete, None, Some(45), 90)
            .unwrap();
        let chat = s.get(&id).unwrap();
        assert_eq!(chat.messages.len(), 4);
        assert_eq!(
            chat.messages[1].text(),
            if earlier_finished {
                "Waiting for the report."
            } else {
                "First final"
            }
        );
        assert_eq!(chat.messages[2].text(), "Take over");
        assert_eq!(chat.messages[3].text(), "Follow-up answer");
        chat.validate().unwrap();
    }
}

#[test]
fn an_idle_stretch_is_specific_to_the_account_and_process_and_ends_when_work_restarts() {
    let (mut s, _, id) = fixture();
    let first = send(&mut s, &id);
    let item = s
        .queue_input(&id, "Take over".into(), &new_id(), 20)
        .unwrap();
    s.apply(&first.run_id, Event::BackgroundWait { wait: Some(4) });
    let base = s.get(&id).unwrap().settings.clone();
    for (key, value) in [
        ("fastMode", json!(false)),
        ("planMode", json!(true)),
        ("autoCompactTokens", json!(250000)),
        ("fallbackModel", json!("other")),
        ("outputSchema", json!("{}")),
    ] {
        let mut changed = base.clone();
        changed.extra.insert(key.into(), value);
        s.edit(&id).unwrap().settings = changed;
        assert!(s.get(&id).unwrap().waiting_turn().is_none(), "{key}");
        assert!(s.queue_actions(|_| QueueOwner::All).takeover.is_empty());
    }
    let mut other = base.clone();
    other.connection_id = Some(new_id());
    assert!(!base.keeps_claude_process(&other));
    s.edit(&id).unwrap().settings = base;
    s.apply(&first.run_id, Event::BackgroundWait { wait: None });
    assert!(s.get(&id).unwrap().waiting_turn().is_none());
    assert!(
        s.propose_takeover(&id, &item, RunOptions::default(), 32)
            .is_err()
    );
    s.apply(&first.run_id, Event::BackgroundWait { wait: Some(5) });
    assert_eq!(
        s.get(&id).unwrap().waiting_turn(),
        Some((first.run_id.as_str(), 5))
    );
    s.finish_message(&first.run_id, Status::Complete, None, None, 43)
        .unwrap();
    assert_eq!(s.queue_actions(|_| QueueOwner::All).send, [(id, item)]);
}

#[test]
fn only_the_execution_computer_dispatches_unless_the_peer_predates_shared_queues() {
    let (mut s, id, _) = fixture();
    let desktop = s.meta.fleet.environments[0].id.clone();
    let phone = new_id();
    let peer = new_id();
    let first = send(&mut s, &id);
    let one = s.queue_input(&id, " one ".into(), &phone, 28).unwrap();
    let two = s.queue_input(&id, "two".into(), &desktop, 28).unwrap();
    let three = s.queue_input(&id, "three".into(), &peer, 12).unwrap();
    let items = s.queue(&id).collect::<Vec<_>>();
    assert_eq!(
        items.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["one", "two", "three"]
    );
    assert_eq!(items[1].at, iso(29));
    assert_eq!(items[2].at, iso(30));
    let chat = s.get(&id).unwrap();
    let owner = |device, native, queues| {
        QueueOwner::for_chat(&s.meta.fleet, chat, device, native, |host| {
            assert_eq!(host, desktop);
            queues
        })
    };
    for support in [None, Some(false), Some(true)] {
        assert_eq!(owner(&desktop, true, support), QueueOwner::All);
    }
    for device in [&peer, &phone] {
        for native in [false, true] {
            assert_eq!(owner(device, native, None), QueueOwner::None);
            assert_eq!(owner(device, native, Some(true)), QueueOwner::None);
            let legacy = owner(device, native, Some(false));
            assert!(
                items
                    .iter()
                    .all(|item| legacy.sends(item) == (item.from == *device))
            );
        }
    }
    assert_eq!(
        s.queue_actions(|_| QueueOwner::All),
        QueueActions::default()
    );
    s.finish_message(&first.run_id, Status::Complete, None, None, 42)
        .unwrap();
    // A stored list can arrive out of order after syncing.
    s.meta_mut().queued_messages.as_mut().unwrap().reverse();
    assert_eq!(
        s.queue_actions(|_| QueueOwner::None),
        QueueActions::default()
    );
    assert_eq!(
        s.queue_actions(|_| QueueOwner::Origin(&peer)).send,
        [(id.clone(), three)]
    );
    assert_eq!(
        s.queue_actions(|_| QueueOwner::All).send,
        [(id.clone(), one.clone())]
    );
    let next = s.start_queued(&one, 48).unwrap();
    assert_eq!(
        s.queue_actions(|_| QueueOwner::All),
        QueueActions::default()
    );
    assert!(s.start_queued(&one, 55).is_err());
    s.finish_message(&next.run_id, Status::Complete, None, None, 56)
        .unwrap();
    assert_eq!(s.queue_actions(|_| QueueOwner::All).send, [(id, two)]);
}

#[test]
fn a_rejected_account_mention_holds_only_that_message_and_returns_to_its_device() {
    let (mut s, id, other) = fixture();
    let origin = new_id();
    let from = new_id();
    let account = s.get(&id).unwrap().settings.connection_id.clone();
    let mention = json!({"token":"@file","kind":"file","name":"file","path":"/project/file"});
    let image = json!({"id": new_id(),"name":"project.png","hash":"ab".repeat(32),"mediaType":"image/png","bytes":51});
    let first = send(&mut s, &id);
    let one = s
        .queue_input(
            &id,
            Input {
                text: "Check @file".into(),
                mentions: vec![mention.clone()],
                mention_connection_id: account.clone(),
                images: vec![image.clone()],
                ..Default::default()
            },
            &origin,
            101,
        )
        .unwrap();
    let two = s.queue_input(&id, "then".into(), &from, 102).unwrap();
    let next_settings = s.get(&other).unwrap().settings.clone();
    s.edit(&id).unwrap().settings = next_settings;
    s.finish_message(&first.run_id, Status::Complete, None, None, 200)
        .unwrap();
    let actions = s.queue_actions(|_| QueueOwner::All);
    assert_eq!(actions.send, [(id.clone(), two.clone())]);
    assert_eq!(actions.hold, [one.clone()].into());
    s.hold_items(&actions.hold);
    let next = s.start_queued(&two, 210).unwrap();
    assert_eq!(next.chat.messages[2].text(), "then");
    let rev = s.revision();
    assert!(s.take_held(&id, &from).is_empty());
    assert!(s.take_held(&other, &origin).is_empty());
    assert_eq!(rev, s.revision());
    let held = s.take_held(&id, &origin);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].id, one);
    let input = Input::from(&held[0]);
    assert_eq!(input.mention_connection_id, account);
    assert_eq!(input.mentions, [mention]);
    assert_eq!(input.images, [image]);
    assert!(s.take_held(&id, &origin).is_empty());
}

#[test]
fn an_interrupted_remote_reply_holds_even_late_messages_on_the_host_and_never_resends_them() {
    for status in [Status::Cancelled, Status::Error] {
        let (mut s, id, _) = fixture();
        let origin = new_id();
        let peer = new_id();
        let run = send(&mut s, &id);
        s.queue_input(&id, "first".into(), &origin, 10).unwrap();
        s.finish_message(&run.run_id, status, None, None, 100)
            .unwrap();
        s.queue_input(&id, "other".into(), &peer, 11).unwrap();
        s.queue_input(&id, "second".into(), &origin, 12).unwrap();
        assert_eq!(
            s.queue_actions(|_| QueueOwner::None),
            QueueActions::default()
        );
        let required = s.queue_actions(|_| QueueOwner::All);
        assert_eq!(required.hold.len(), 3);
        assert!(required.send.is_empty());
        s.hold_items(&required.hold);
        let run = send(&mut s, &id);
        s.finish_message(&run.run_id, Status::Complete, None, None, 180)
            .unwrap();
        assert_eq!(
            s.queue_actions(|_| QueueOwner::All),
            QueueActions::default()
        );
        s.meta_mut().queued_messages.as_mut().unwrap().reverse();
        let messages = s.take_held(&id, &origin);
        assert_eq!(
            messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert!(s.take_held(&id, &origin).is_empty());
        assert_eq!(s.queue(&id).count(), 1);
        assert_eq!(s.take_held(&id, &peer)[0].text, "other");
    }
}

#[test]
fn queue_never_disappears_after_errors_and_remains_per_chat() {
    let (mut s, a, b) = fixture();
    let from = new_id();
    let first = send(&mut s, &a);
    let q = s.enqueue(&a, "tomorrow".into(), &from, 12).unwrap();
    s.enqueue(&a, "today".into(), &from, 11).unwrap();
    s.enqueue(&b, "now".into(), &from, 13).unwrap();
    assert!(s.start_queued(&q, 120).is_err());
    assert_eq!(s.queue(&a).next().unwrap().text, "today");
    s.finish(&first.run_id, Status::Cancelled, None, Some(100), 102);
    assert!(s.queue(&a).all(|q| q.flag("held")));
    assert!(s.queue(&b).all(|q| !q.flag("held")));
    let next = s.start_queued(&q, 150).unwrap();
    assert_eq!(next.request().unwrap()["messages"][1]["text"], "tomorrow");
    s.finish(&next.run_id, Status::Error, Some("refused"), None, 250);
    assert_eq!(s.queue(&a).count(), 1);
    assert_eq!(s.queue(&b).count(), 1);
}
#[test]
fn revisions_ignore_replays_and_foreign_payloads() {
    let (mut s, id, _) = fixture();
    let r = send(&mut s, &id);
    for rev in [1, 4, 2, 3, 1] {
        s.apply(
            &r.run_id,
            event(json!({"kind":"progress","id":"p","text":rev.to_string(),"revision":rev})),
        );
    }
    s.apply(
        &r.run_id,
        event(json!({"kind":"tool","tool":{"id":"p","name":"a","revision":2,"status":"complete"}})),
    );
    s.apply(
        &r.run_id,
        event(json!({"kind":"tool","tool":{"id":"p","name":"a","revision":3,"status":"running"}})),
    );
    s.apply(&r.run_id,event(json!({"kind":"steering","steering":{"id":new_id(),"runId":new_id(),"sequence":1,"text":"x"}})));
    let receipt = json!({"id":new_id(),"runId":r.run_id,"sequence":2,"text":"OK"});
    for _ in 0..2 {
        s.apply(
            &r.run_id,
            event(json!({"kind":"steering","steering":receipt})),
        );
    }
    let m = s.get(&id).unwrap().running().unwrap();
    assert_eq!(m.blocks.len(), 2);
    assert_eq!(m.blocks[0].text(), "4");
    assert_eq!(m.blocks[1].tool().unwrap()["status"], "complete");
    assert_eq!(m.list("steering").len(), 1);
    assert_eq!(m.list("steeringPlaces")[0]["after"], 2);
}
#[test]
fn shared_state_never_leaks_local_preferences_and_unknown_fields_round_trip() {
    let (mut s, _, _) = fixture();
    s.meta_mut().extra.insert("future".into(), json!({"x":0}));
    s.meta_mut().extra.insert("legacyAgents".into(), json!([]));
    let saved = s.export().unwrap();
    assert_eq!(Store::open(saved.clone()).unwrap().export().unwrap(), saved);
    let shared = s.meta.shared();
    assert_eq!(shared, json!({"fleet":s.meta.fleet}));
    let mut changed = shared.clone();
    changed["preferences"] = json!({"lastProvider":"claude"});
    s.meta_mut().apply_shared(&changed).unwrap();
    assert_eq!(s.export().unwrap(), saved);
    let mut bad = saved.clone();
    bad["version"] = json!(4);
    assert!(Store::open(bad).is_err());
    let mut dup = saved.clone();
    dup["conversations"][1]["id"] = saved["conversations"][0]["id"].clone();
    assert!(Store::open(dup).is_err());
}
