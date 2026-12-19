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
