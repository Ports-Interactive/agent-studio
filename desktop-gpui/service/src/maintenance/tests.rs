use super::*;
use std::sync::Arc;
use studio_domain::{Location, Message, iso};
use studio_workflow::WorkflowSummary;

fn limited(now: u64) -> Chat {
    let settings = Settings {
        provider: Provider::Codex,
        connection_id: Some("account".to_owned()),
        ..Default::default()
    };
    let mut chat = Chat::new(settings.clone(), None, now);
    let mut reply = Message::reply(settings, now);
    reply.finish(Status::Error, None, None);
    reply.extra.insert(
        "usageLimit".into(),
        json!({"text":"usage limit","revision":1}),
    );
    reply.extra.insert(
        "autoContinue".into(),
        json!({"at":iso(now),"changedAt":iso(now-5000)}),
    );
    chat.messages.push(reply.into());
    chat
}

#[test]
fn only_the_owning_computer_outside_a_workflow_can_resume() {
    let mut m = Maintenance::default();
    let mut chat = limited(millis());
    chat.settings.connection_id = None;
    chat.location = Some(Location {
        environment_id: "pc".into(),
        execution_environment_id: Some("linux".into()),
        ..Default::default()
    });
    let mut fleet = Fleet::default();
    fleet.environments.push(decode(json!({"id":"linux","computerId":"local","name":"Linux","platform":"wsl","discoveredOn":"pc"})).unwrap());
    assert!(!m.drives(&chat, &fleet, "pc"));
    let mut index = WorkflowIndex::default();
    m.workflows(&index);
    assert!(m.drives(&chat, &fleet, "pc"));
    assert!(!m.drives(&chat, &fleet, "remote"));
    for item in [
        WorkflowSummary {
            kind: "run".into(),
            conversations: vec![chat.id.clone()],
            ..Default::default()
        },
        WorkflowSummary {
            kind: "run".into(),
            listed: vec![chat.id.clone()],
            ..Default::default()
        },
        WorkflowSummary {
            kind: "definition".into(),
            chat: Some(chat.id.clone()),
            ..Default::default()
        },
    ] {
        index.summaries.insert("doc".into(), item);
        m.workflows(&index);
        assert!(!m.drives(&chat, &fleet, "pc"));
    }
    m.clear_workflows();
    assert!(!m.drives(&chat, &fleet, "pc"));
}

#[test]
fn account_changes_failures_and_cancelled_turns_defeat_delayed_usage_reads() {
    let now = millis();
    let mut chat = limited(now);
    let mut m = Maintenance::default();
    let command = || Poll {
        scope: scope(&chat.settings),
        revision: None,
        requested_at: now,
    };
    let response = |id: &str| {
        Ok(json!(quota::UsageSnapshot {
            provider: Provider::Codex,
            connection_id: Some(id.into()),
            checked_at: now / 1000,
            detail: "ready".into(),
            ..Default::default()
        }))
    };
    let account = "account";
    for stale in [
        response("other"),
        Err("offline".into()),
        Ok(json!({"oops":true})),
    ] {
        m.pending.insert("probe".into(), command());
        assert!(m.answered("probe", &stale));
        assert_eq!(m.step(&chat, account, now), quota::ContinueStep::Read);
    }
    m.pending.insert("probe".into(), command());
    m.accounts_changed();
    assert!(!m.answered("probe", &response(account)));
    assert_eq!(m.step(&chat, account, now), quota::ContinueStep::Read);

    m.pending.insert("probe".into(), command());
    assert!(m.answered("probe", &response(account)));
    assert_eq!(m.step(&chat, account, now), quota::ContinueStep::Send);
    let id = chat.messages.last().unwrap().id.clone();
    m.track(&chat, now);
    assert!(m.limits.contains(&chat.id));
    assert!(quota::cancel_continue(&mut chat, &id, now + 1));
    m.track(&chat, now);
    assert!(!m.limits.contains(&chat.id));
    assert_eq!(m.step(&chat, account, now + 2), quota::ContinueStep::Wait);
    m.reset();
    assert!(m.checked.is_empty() && m.readings.raw().is_empty());
}

#[test]
fn idle_cache_requires_the_local_setting_and_follows_the_parked_process() {
    let now = millis();
    let settings = Settings {
        provider: Provider::Claude,
        connection_id: Some(new_id()),
        ..Default::default()
    };
    let mut chat = Chat::new(settings.clone(), None, now);
    let mut reply = Message::reply(settings, now);
    reply.finish(Status::Complete, None, None);
    reply.extra.insert(
        "usage".into(),
        json!({"contextInput":200000,"cache":{"at":iso(now-3_245_000),"ttl":3600}}),
    );
    chat.messages.push(reply.into());
    let mut m = Maintenance::default();
    m.track(&chat, now);
    assert!(m.next.is_none());
    m.threshold = Some(200_000);
    m.track(&chat, now);
    assert!(m.plan(&chat).unwrap().ready(now));
    assert!(m.idle.contains(&chat.id) && m.next.is_some());
    for busy in [json!({"running":true}), json!({"compacted":true})] {
        m.background(&chat, &busy);
        assert!(m.plan(&chat).is_none());
        assert!(!m.idle.contains(&chat.id));
    }
    m.background(&chat, &json!({"requested":iso(now),"ttl":3600}));
    assert!(!m.plan(&chat).unwrap().ready(now));
    m.background(&chat, &Value::Null);
    assert!(m.plan(&chat).unwrap().ready(now));
    Arc::make_mut(chat.messages.last_mut().unwrap())
        .extra
        .insert("compact".into(), true.into());
    m.track(&chat, now);
    assert!(!m.idle.contains(&chat.id));
    m.remove(&chat.id);
    assert!(m.own.is_empty());
}

#[test]
fn changed_account_cannot_continue_via_an_old_probe_but_its_peer_can() {
    let now = millis();
    let mut m = Maintenance::default();
    let chat = limited(now);
    let mut peer = chat.clone();
    peer.settings.connection_id = Some("peer".into());
    for owner in [&chat, &peer] {
        let id = owner.settings.connection_id.clone().unwrap();
        m.pending.insert(
            id.clone(),
            Poll {
                scope: scope(&owner.settings),
                revision: None,
                requested_at: now,
            },
        );
        m.attempted.insert(id.clone(), now);
        m.checked.insert(id.clone(), now);
        m.readings.insert(
            &scope(&owner.settings),
            quota::UsageSnapshot {
                provider: Provider::Codex,
                connection_id: Some(id),
                checked_at: now / 1000,
                ..Default::default()
            },
        );
    }
    let response = |id: &str| {
        Ok(json!(quota::UsageSnapshot {
            provider: Provider::Codex,
            connection_id: Some(id.into()),
            checked_at: now / 1000,
            detail: "New reading".into(),
            ..Default::default()
        }))
    };
    m.retire_login("account");
    assert!(!m.answered("account", &response("account")));
    assert!(m.answered("peer", &response("peer")));
    assert!(!m.checked.contains_key("account") && !m.attempted.contains_key("account"));
    assert!(m.checked.contains_key("peer") && m.attempted.contains_key("peer"));
    assert!(m.readings.get(&scope(&chat.settings)).is_none());
    assert_eq!(m.step(&chat, "account", now), quota::ContinueStep::Read);
    assert_eq!(m.step(&peer, "peer", now), quota::ContinueStep::Send);
}

fn queue_probe(m: &mut Maintenance, chat: &Chat, key: &str, now: u64) {
    let conn = chat.settings.connection_id.as_deref().unwrap();
    m.pending.insert(
        key.into(),
        Poll {
            scope: scope(&chat.settings),
            revision: m.readings.revision(conn).cloned(),
            requested_at: now,
        },
    );
    m.attempted.insert(conn.into(), now);
    m.requests
        .insert(chat.id.clone(), quota::ResetTarget::capture(chat).unwrap());
}

fn ready(conn: &str, now: u64) -> Answer {
    Ok(json!(quota::UsageSnapshot {
        provider: Provider::Codex,
        connection_id: Some(conn.into()),
        checked_at: now / 1000,
        detail: "checked".into(),
        ..Default::default()
    }))
}

#[test]
fn consecutive_account_changes_and_reconnect_do_not_reuse_service_attempts() {
    let now = millis();
    let mut chat = limited(now);
    let id = chat.id.clone();
    let a = new_id();
    let b = new_id();
    chat.settings.connection_id = Some(a.clone());
    let mut store = studio_domain::Store::default();
    store.load(chat, Vec::new()).unwrap();
    let mut m = Maintenance::default();
    for (key, next) in [("a1", &b), ("b1", &a), ("a2", &b), ("b2", &a)] {
        let before = store.get(&id).unwrap();
        let conn = before.settings.connection_id.clone().unwrap();
        queue_probe(&mut m, before, key, now);
        m.reconcile_reads(&store);
        assert!(m.pending.contains_key(key));
        store.edit(&id).unwrap().settings.connection_id = Some(next.clone());
        m.reconcile_reads(&store);
        assert!(!m.attempted.contains_key(&conn));
    }
    let chat = store.get(&id).unwrap();
    queue_probe(&mut m, chat, "disconnected", now);
    m.reset();
    queue_probe(&mut m, chat, "current", now);
    for key in ["a1", "a2", "b1", "b2", "disconnected"] {
        assert!(!m.answered(key, &ready(&a, now)));
        assert!(m.pending.contains_key("current"));
        assert_eq!(m.step(chat, &a, now), quota::ContinueStep::Read);
    }
    assert!(m.answered("current", &ready(&a, now)));
    assert_eq!(m.step(chat, &a, now), quota::ContinueStep::Send);
    assert!(m.requests.is_empty());
    queue_probe(&mut m, chat, "cancel", now);
    let reply = chat.messages.last().unwrap().id.clone();
    let chat = store.edit(&id).unwrap();
    assert!(quota::cancel_continue(chat, &reply, now));
    m.track(chat, now);
    assert!(!m.answered("cancel", &ready(&a, now)));
    assert_eq!(m.step(chat, &a, now), quota::ContinueStep::Wait);
}

#[test]
fn a_live_account_change_drops_the_inflight_check_without_dropping_other_logins() {
    let now = millis() / 1000 * 1000;
    let mut chat = limited(now);
    let id = new_id();
    chat.settings.connection_id = Some(id.clone());
    let peer = limited(now);
    let fleet: Fleet = decode(json!({
        "computers":[{"id":"pc","name":"Local"}],
        "environments":[{"id":"local","computerId":"pc","platform":"linux","name":"Local"}],
        "accounts":[{"id":"owner","name":"Fixture","provider":"codex","purpose":"work"}],
        "connections":[{"id":id,"environmentId":"local","accountId":"owner","profile":"isolated"}]
    }))
    .unwrap();
    let mut m = Maintenance::default();
    queue_probe(&mut m, &chat, "old", now);
    queue_probe(&mut m, &peer, "peer", now);
    let mut update = json!({"connectionId":id,"epoch":new_id(),"revision":2,"accountChanged":1,"authMode":"login","planType":null,"limitStatus":null,"creditsCheckedAt":null,
        "snapshot":{"provider":"codex","checkedAt":now/1000,"windows":[],"credits":null,"context":null,"detail":"account"}});
    assert_eq!(m.live(&update, &fleet), Some(true));
    assert!(!m.answered("old", &ready(&id, now)));
    assert!(!m.attempted.contains_key(&id));
    assert_eq!(m.step(&chat, &id, now), quota::ContinueStep::Read);
    assert!(m.answered("peer", &ready("account", now)));
    assert_eq!(m.step(&peer, "account", now), quota::ContinueStep::Send);
    assert_eq!(m.live(&update, &fleet), None);
    update["revision"] = json!(3);
    assert_eq!(m.live(&update, &fleet), Some(false));
    queue_probe(&mut m, &chat, "new", now);
    assert!(m.answered("new", &ready(&id, now)));
    assert_eq!(m.step(&chat, &id, now), quota::ContinueStep::Send);
}

#[test]
fn a_rewound_user_continuation_rejects_a_pending_reset_check_on_the_executor() {
    let now = millis();
    let (pc, env, account, conn) = (new_id(), new_id(), new_id(), new_id());
    let mut store = studio_domain::Store::default();
    store.meta_mut().fleet = decode(json!({
        "computers":[{"id":pc,"name":"Fixture"}],
        "environments":[{"id":env,"computerId":pc,"platform":"linux","name":"Local"}],
        "accounts":[{"id":account,"name":"Fixture","provider":"codex","purpose":"work"}],
        "connections":[{"id":conn,"environmentId":env,"accountId":account,"profile":"isolated"}],
    }))
    .unwrap();
    let mut chat = limited(now);
    chat.settings.connection_id = Some(conn.clone());
    Arc::make_mut(&mut chat.messages[0]).settings = Some(chat.settings.clone());
    chat.messages
        .insert(0, Arc::new(Message::user("Original".into(), now - 100)));
    let id = chat.id.clone();
    let mut m = Maintenance::default();
    m.track(&chat, now);
    assert!(m.limits.contains(&id));
    queue_probe(&mut m, &chat, "old", now);
    store.insert(chat).unwrap();

    let run = store
        .start(
            &id,
            Some(Input::from("Replacement")),
            RunOptions::default(),
            now + 1,
        )
        .unwrap();
    store
        .finish(&run.run_id, Status::Complete, None, Some(200), now + 201)
        .unwrap();
    store.saved(store.revision());

    // Receive the phone's newer history before the next maintenance tick.
    // A request key that checked only the last reply id would match again.
    let mut remote = store.get(&id).unwrap().clone();
    let removed = remote.messages.split_off(2);
    remote.extra.insert("historyRevision".into(), json!(1));
    remote
        .extra
        .insert("rewind".into(), json!({"removed": removed}));
    store
        .receive(None, vec![Arc::new(remote)], &[], Default::default(), true)
        .unwrap();
    let rewound = store.get(&id).unwrap();
    assert_eq!(rewound.messages.len(), 2);
    assert_eq!(rewound.messages[1].get("autoContinue")["off"], true);
    m.track(rewound, now + 500);
    assert!(!m.answered("old", &ready(&conn, now + 501)));
    assert!(!m.limits.contains(&id));
    assert_eq!(m.step(rewound, &conn, now + 501), quota::ContinueStep::Wait);
}
