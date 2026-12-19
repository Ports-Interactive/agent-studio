#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{Chat, Fleet, Message, Properties, Provider, Settings, Status, new_id};
use studio_usage::*;

const NOW: u64 = 1_800_000_000_000;
fn sample(id: &str, hour: Option<f64>, week: Option<f64>, days: u64) -> UsageSnapshot {
    let mut windows = vec![];
    if let Some(pct) = hour {
        windows.push(window(300, pct, NOW / 1000 + 9000));
    }
    if let Some(pct) = week {
        windows.push(window(10080, pct, NOW / 1000 + days * 86400));
    }
    serde_json::from_value(json!({"provider":"codex","connectionId":id,"detail":"fixture","context":null,"checkedAt":NOW/1000,"windows":windows})).unwrap()
}

#[test]
fn compare_daily_guides_allowance_and_current_reading() {
    let mut cases = vec![];
    for minutes in [300, 1440, 1441, 10080] {
        for distance in [0, 9_000, 85_999, 86_400, 86_401, 302_400, 604_800, 604_801] {
            for used in [0.0, 42.8, 45.0, 50.0, 55.0, 57.2, 85.0, 100.0] {
                let reset = NOW / 1000 + distance;
                let mut w: LimitWindow =
                    serde_json::from_value(window(minutes, used, reset)).unwrap();
                let snapshot = sample("a", None, None, 1);
                for (last, failed, renewing) in
                    [(None, false, false), (Some(NOW / 1000 - 3600), false, true)]
                {
                    w.checked_at = last;
                    cases.push((json!({"kind":"pace","snapshot":snapshot,"window":w,"now":NOW,"failed":failed,"renewing":renewing}),
                      json!(quota_pace(&w,Some(&snapshot),NOW,failed,renewing))));
                }
            }
        }
    }
    compare(cases);
    assert_eq!(days_until(NOW + 86400000, NOW), 1);
    assert_eq!(days_until(NOW + 86400001, NOW), 2);
    let s = sample("example", Some(55.0), None, 1);
    let pace = quota_pace(&s.windows[0], Some(&s), NOW, false, false);
    assert_eq!(pace.state, PaceState::OnTrack);
    assert_eq!(recommendation(&pace, NOW), "recommended 50%");
    assert_eq!(
        quota_pace(&s.windows[0], Some(&s), NOW, true, false).state,
        PaceState::Unknown
    );
}

#[test]
fn compare_balance_priority_ties_missing_denied_and_expired() {
    let s = Settings::default();
    let mut cases = vec![];
    let mut seed = 9971_u64;
    let mut next = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) % n
    };
    for _ in 0..350 {
        let accounts=(0..(2+next(5))).map(|i|{
           let id=i.to_string();
           let mut percent=||[Some(0.0),Some(10.0),Some(25.0),Some(30.0),Some(39.0),Some(70.0),Some(93.0),Some(95.0),Some(100.0),None][next(10)as usize];
           let hour=percent();
           let week=percent();
           let mut snapshot=sample(&id,hour,week,next(8));
           if next(9)==0{snapshot.live=Some(json!({"limitStatus":{"status":"rejected","limitType":"five_hour","resetsAt":NOW/1000+12345}}));}
           if next(9)==0&&let Some(w)=snapshot.windows.first_mut(){w.resets_at=Value::Null;}
           BalanceCandidate{connection_id:id,snapshot:(next(20)!=0).then_some(snapshot),running:next(4)as usize,last_used:next(10)}
       }).collect::<Vec<_>>();
        let current = (next(3) != 0).then(|| next(5).to_string());
        let actual = balanced_account(&accounts, &s, NOW, current.as_deref());
        cases.push((
            json!({"kind":"balance","settings":s,"accounts":accounts,"current":current,"now":NOW}),
            json!(actual),
        ));
    }
    compare(cases);
}

#[test]
fn compare_overall_and_hold_last_round() {
    let mut cases = vec![];
    let a = PoolReading {
        connection_id: Some("a".into()),
        snapshot: Some(sample("a", Some(5.0), Some(50.0), 3)),
        ..Default::default()
    };
    let mut b = PoolReading {
        connection_id: Some("b".into()),
        snapshot: Some(sample("b", None, Some(30.0), 1)),
        ..Default::default()
    };
    for partial in [true, false] {
        b.snapshot.as_mut().unwrap().partial = partial;
        for failed in [true, false] {
            b.failed = failed;
            for snapshot in [Some(b.snapshot.clone().unwrap()), None] {
                let item = PoolReading {
                    snapshot,
                    loading: true,
                    expected: Some(vec![LimitSlot::Weekly]),
                    ..b.clone()
                };
                for readings in [
                    vec![a.clone(), item.clone(), PoolReading::default()],
                    vec![item],
                ] {
                    let actual = pool_usage(Provider::Codex, &readings, NOW);
                    cases.push((
                        json!({"kind":"pool","readings":readings,"provider":"codex","now":NOW}),
                        json!(actual),
                    ));
                }
            }
        }
    }
    compare(cases);
    let mut hold = PoolHold::default();
    let mut readings = vec![a, b];
    let start = hold.update(Provider::Codex, &readings, NOW).to_vec();
    readings[0].snapshot = None;
    readings[1].pending = true;
    assert_eq!(hold.update(Provider::Codex, &readings, NOW), start);
    readings[1].pending = false;
    assert_ne!(hold.update(Provider::Codex, &readings, NOW), start);
}

#[test]
fn compare_credits_without_consuming_them() {
    let mut cases = vec![];
    let mut s = sample("a", None, None, 2);
    for amount in [
        None,
        Some(-1.0),
        Some(0.0),
        Some(0.01),
        Some(1.15),
        Some(2_500.0),
        Some(25_000.0),
        Some(4322.4487),
        Some(999.9999985),
    ] {
        for provider in Provider::ALL {
            s.provider = provider;
            s.credits = Some(match provider {
                Provider::Codex => {
                    json!({"kind":"codex","balance":amount,"hasCredits":false,"resetCredits":2})
                }
                _ => {
                    json!({"kind":"claude","enabled":true,"currency":"USD","used":amount,"limit":120,"usedPercent":amount})
                }
            });
            cases.push((
                json!({"kind":"credits","snapshot":s,"provider":provider}),
                json!(credit_reading(provider, Some(&s))),
            ));
        }
    }
    compare(cases);
    assert_eq!(compact_tokens(35223), "35.2K");
    assert_eq!(compact_tokens(1_000_000), "1M");
    assert_eq!(percentage(42.25), "42.3%");
}

#[test]
fn local_exclusions_and_account_activity_do_not_mix_hosts() {
    let mut fleet = Fleet::default();
    fleet
        .computers
        .push(serde_json::from_value(json!({"id":"pc","name":"Local"})).unwrap());
    for environment in ["wsl", "windows"] {
        fleet.environments.push(serde_json::from_value(json!({"id":environment,"computerId":"pc","platform":environment,"name":environment,"discoveredOn":"windows"})).unwrap());
    }
    for id in ["a", "b"] {
        fleet.accounts.push(
            serde_json::from_value(json!({"id":id,"name":id,"provider":"codex","purpose":"work"}))
                .unwrap(),
        );
        for env in &fleet.environments {
            fleet.connections.push(serde_json::from_value(json!({"id":format!("{}-{id}",env.id),"accountId":id,"environmentId":env.id,"profile":new_id()})).unwrap());
        }
    }
    let groups = balance_groups(&fleet);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].environment_id, "windows");
    assert_eq!(groups[1].environment_id, "wsl");
    assert_eq!(fleet.environments[0].string("discoveredOn"), "windows");
    let both = excluded_connections(&json!({"balanceExcluded":["a"]}), &fleet);
    assert_eq!(both.len(), 2);
    let one = excluded_connections(
        &json!({"balanceExcluded":["a"],"balanceExcludedConnections":["wsl-a"]}),
        &fleet,
    );
    assert_eq!(one, HashSet::from(["wsl-a".to_string()]));
    let candidates = workflow_candidates(&groups[1].connections, &one, |_| true);
    assert_eq!(candidates[0].id, "wsl-b");
    assert!(workflow_candidates(&groups[1].connections, &one, |c| c.id != "wsl-b").is_empty());
    let settings = |id: &str| Settings {
        connection_id: Some(id.into()),
        ..Default::default()
    };
    let mut chat = Chat::new(settings("windows-a"), None, NOW);
    let mut previous = Message::reply(settings("wsl-b"), NOW - 1200);
    previous.finish(Status::Complete, None, None);
    chat.messages.push(previous.into());
    chat.messages
        .push(Message::reply(settings("windows-a"), NOW + 20).into());
    chat.messages
        .push(Message::user("hi".into(), NOW + 40).into());
    let activity = account_activity([&chat], &fleet);
    assert_eq!(activity.len(), 1);
    assert_eq!(
        activity["a"],
        AccountActivity {
            running: 1,
            last_used: NOW + 20
        }
    );
    let selected = balance_candidates(
        groups[1].connections.iter().copied(),
        Provider::Codex,
        &UsageReadings::default(),
        &activity,
    );
    assert_eq!(selected[0].connection_id, "wsl-a");
    assert_eq!(selected[0].running, 1);
}

#[test]
fn an_in_place_login_replacement_forgets_only_the_affected_aggregate() {
    let settings = |id: &str| Settings {
        provider: Provider::Codex,
        connection_id: Some(id.into()),
        ..Default::default()
    };
    let reading = |all: &UsageReadings, id: &str, pending: bool| PoolReading {
        connection_id: Some(id.into()),
        snapshot: all.get(&settings(id)),
        pending,
        loading: pending,
        ..Default::default()
    };
    let mut all = UsageReadings::default();
    for (id, amount) in [("a", 90.), ("b", 30.), ("c", 10.)] {
        assert!(all.insert(&settings(id), sample(id, Some(amount), None, 5)));
    }
    let mut local = PoolHold::default();
    let mut remote = PoolHold::default();
    let readings =
        |all: &UsageReadings, id, pending| [reading(all, id, pending), reading(all, "b", false)];
    let initial = local
        .update(Provider::Codex, &readings(&all, "a", false), NOW)
        .to_vec();
    let other = remote
        .update(Provider::Codex, &readings(&all, "c", false), NOW)
        .to_vec();
    assert_eq!(initial[0].used_percent, Some(60.));
    assert_eq!(other[0].used_percent, Some(20.));
    // No account change. Preserve the old averages while each group waits.
    assert!(all.insert(&settings("b"), sample("b", Some(40.), None, 5)));
    assert_eq!(
        local.update(Provider::Codex, &readings(&all, "a", true), NOW),
        initial
    );
    assert_eq!(
        remote.update(Provider::Codex, &readings(&all, "c", true), NOW),
        other
    );

    // The UI still knows the connection id while the replacement login
    // is being checked. Only the surviving account should contribute.
    all.forget_connection("a");
    local.forget_connection("a");
    remote.forget_connection("a");
    assert!(local.limits().is_empty());
    assert_eq!(remote.limits(), other);
    let next = local.update(Provider::Codex, &readings(&all, "a", true), NOW);
    assert_eq!(
        next[0].used_percent,
        Some(40.),
        "A revoked login remained in the average"
    );
    assert_eq!((next[0].counted, next[0].unread), (1, 1));
    assert_eq!(
        remote.update(Provider::Codex, &readings(&all, "c", true), NOW),
        other
    );
    assert!(all.insert(&settings("a"), sample("a", Some(4.), None, 5)));
    let next = local.update(Provider::Codex, &readings(&all, "a", false), NOW);
    assert_eq!((next[0].used_percent, next[0].counted), (Some(22.), 2));
}
