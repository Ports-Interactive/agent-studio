#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};
use studio_domain::{Chat, Fleet, Message, Provider, Settings, Status};
use studio_usage::*;

const WEEK: u64 = 1_792_598_400_000;

fn fleet() -> Fleet {
    serde_json::from_value(json!({
        "computers":[],"environments":[],
        "accounts":[
            {"id":"a","name":"Work ","provider":"claude","purpose":""},
            {"id":"b","name":"Lab","provider":"claude","purpose":""},
            {"id":"c","name":" Work","provider":"claude","purpose":""},
            {"id":"d","name":"Work","provider":"codex","purpose":""}
        ],
        "connections":[
            {"id":"c1","accountId":"a","environmentId":"win","profile":"p1"},
            {"id":"c2","accountId":"a","environmentId":"wsl","profile":"p2"},
            {"id":"c3","accountId":"b","environmentId":"other","profile":"p3"},
            {"id":"c4","accountId":"c","environmentId":"other","profile":"p4"},
            {"id":"c5","accountId":"d","environmentId":"other","profile":"p5"}
        ]
    }))
    .unwrap()
}
fn point(at: u64, pct: f64, reset: u64) -> Observation {
    let mut reading = window(10080, pct, reset);
    reading["id"] = json!("seven_day");
    serde_json::from_value(json!({"checkedAt":at,"windows":[reading]})).unwrap()
}
fn record(id: usize, t: u64, before: f64, after: f64, reset: u64) -> ReplyRecord {
    ReplyRecord {
        run: format!("r{id}"),
        conversation_id: format!("chat-{}", id % 4),
        connection_id: Some("c1".into()),
        account_label: None,
        provider: Provider::Claude,
        model: "claude-opus-5-5".into(),
        start: t as f64,
        end: Some((t + 100) as f64),
        waits: vec![],
        timed: false,
        weight: Some(1.),
        before: Some(point(t, before, reset)),
        after: Some(point(t + 100, after, reset)),
    }
}
fn bar() -> LimitWindow {
    LimitWindow {
        id: "seven_day".into(),
        resets_at: json!(WEEK),
        ..Default::default()
    }
}
fn case(records: Vec<ReplyRecord>, live: &[UsageSnapshot]) -> (Value, Value) {
    let records = records.into_iter().map(Arc::new).collect::<Vec<_>>();
    let mut parts = Vec::new();
    let estimate = estimate_limit_use(&records, &fleet(), live, 20_000_000, Some(&mut parts));
    let parts = parts
        .iter()
        .map(|p| {
            let mut value = json!(p);
            value["record"] = json!(p.record.run);
            value
        })
        .collect::<Vec<_>>();
    let mut shares = Vec::new();
    let mut rows = json!({});
    for (chat, uses) in &estimate.by_chat {
        shares.push((chat, window_share(uses, "claude:work", &bar())));
        let totals = limit_totals(uses);
        let multi = totals
            .iter()
            .map(|t| &t.account)
            .collect::<HashSet<_>>()
            .len()
            > 1;
        let rendered = totals
            .iter()
            .map(|t| {
                let mut row = json!({"key":t.key(),"label":t.name(multi),"value":t.value()});
                if let Some(title) = t.title() {
                    row["title"] = title.into();
                }
                row
            })
            .collect::<Vec<_>>();
        rows[chat] = json!(rendered);
    }
    (
        json!({"kind":"estimate","records":records,"fleet":fleet(),"live":live,"now":20_000_000,"bar":bar()}),
        json!({"estimate":estimate,"parts":parts,"shares":shares,"rows":rows}),
    )
}

#[test]
fn compare_climbs_windows_and_run_copies_with_v1() {
    let mut cases = Vec::new();
    let first = record(0, 0, 20., 80., WEEK);
    let mut second = record(1, 1000, 40., 50., WEEK);
    second.connection_id = Some("c2".into());
    let mut third = record(2, 2000, 0., 0., WEEK);
    third.weight = Some(0.5);
    third.account_label = Some(" Work ".into());
    third.connection_id = Some("removed".into());
    cases.push(case(vec![first.clone(), second.clone()], &[]));
    assert_eq!(
        cases[0].1["shares"],
        json!([["chat-0", 30.0], ["chat-1", 10.0]])
    );
    let mut duplicate = first.clone();
    duplicate.conversation_id = "fork".into();
    cases.push(case(vec![first, second, third, duplicate], &[]));
    cases.push(case(
        vec![
            record(0, 1000, 80., 82., 2000),
            ReplyRecord {
                start: 1900.,
                before: Some(point(1900, 82., 2000)),
                ..record(1, 2000, 0., 4., 20_000)
            },
            record(2, 2200, 9., 11., 20_000),
        ],
        &[],
    ));
    let mut beginning = record(0, 0, 0., 3., 20_000);
    beginning.before.as_mut().unwrap().windows[0].resets_at = Value::Null;
    cases.push(case(vec![beginning], &[]));
    for mode in 0..16 {
        let mut a = record(0, 20, 10., 15., WEEK);
        let mut b = record(1, 20, 10., 15., WEEK);
        b.model = "claude-fable-5-2".into();
        b.connection_id = Some("c4".into());
        b.weight = Some(2.);
        for record in [&mut a, &mut b] {
            for point in record.before.iter_mut().chain(record.after.iter_mut()) {
                let weekly = point.windows[0].clone();
                for (id, label) in [
                    ("five_hour", "5-hour"),
                    ("fable-weekly", "fable · Fable weekly"),
                    ("monthly", "43200-minute"),
                ] {
                    point.windows.push(ObservedWindow {
                        id: id.into(),
                        label: label.into(),
                        ..weekly.clone()
                    });
                }
            }
        }
        match mode {
            0 => a.waits = vec![(20., 120.)],
            1 => b.waits = vec![(40., 70.)],
            2 => {
                a.waits = vec![(20., 120.)];
                b.waits = a.waits.clone();
            }
            3 => a.weight = None,
            4 => {
                a.weight = Some(0.);
                b.weight = Some(0.);
            }
            5 => {
                b.connection_id = Some("c3".into());
            }
            6 => {
                b.connection_id = Some("c5".into());
                b.provider = Provider::Codex;
            }
            7 => {
                b.connection_id = None;
                b.account_label = Some("Work".into());
            }
            8 => {
                b.after = None;
                b.end = None;
            }
            9 => {
                a.after = None;
                b.after = None;
                a.end = None;
                b.end = None;
            }
            10 => {
                b.after.as_mut().unwrap().windows[0].resets_at = json!(WEEK + 1_000_000);
            }
            11 => {
                a.after.as_mut().unwrap().windows[0].resets_at = json!(WEEK - 300_000);
            }
            12 => {
                a.connection_id = None;
                b.connection_id = None;
            }
            13 => {
                b.model = "haiku-5-5".into();
                b.start = 50.;
            }
            14 => {
                b.end = Some(20.);
                b.before = None;
            }
            _ => {}
        }
        let live = UsageSnapshot {
            provider: Provider::Claude,
            connection_id: Some("c1".into()),
            checked_at: 150,
            windows: vec![LimitWindow {
                label: "Weekly".into(),
                used_percent: Some(16.),
                checked_at: Some(139),
                ..bar()
            }],
            ..Default::default()
        };
        cases.push(case(vec![a, b], &[live]));
    }
    compare(cases);
}

#[test]
fn cross_validated_model_cost_weights_match_v1() {
    let mut cases = Vec::new();
    for mode in 0..4 {
        let mut records = Vec::new();
        let mut t = 0;
        for w in 0..16 {
            let reset = WEEK + w * 604_800_000;
            let mut level = 0.;
            for i in 0..6 {
                let weight = (1 + i % 3) as f64;
                let fable = i % 2 == 1;
                let rate = match mode {
                    0 if fable => 2.5,
                    1 if fable => 1.,
                    2 if fable == (w < 8) => 2.,
                    3 if !fable => 2.1,
                    _ => 1.,
                };
                let climb = weight * rate;
                let mut reply = record(records.len(), t, level, level + climb, reset);
                reply.connection_id = Some(if w % 2 == 0 { "c1" } else { "c3" }.into());
                if fable {
                    reply.model = "claude-fable-5-2".into();
                }
                reply.weight = Some(weight);
                records.push(reply);
                level += climb;
                t += 100;
            }
        }
        let first = record(records.len(), t, 0., 3., WEEK + 16 * 604_800_000);
        let mut second = first.clone();
        second.run = "run-fable".into();
        second.conversation_id = "chat-fable".into();
        second.model = "claude-fable-5-2".into();
        records.extend([first, second]);
        let input = case(records, &[]);
        if mode == 0 {
            assert!(
                input.1["estimate"]["weights"]["claude seven_day"]["fable"]
                    .as_f64()
                    .unwrap()
                    > 2.
            );
        }
        if mode == 1 {
            assert_eq!(input.1["estimate"]["weights"], json!({}));
        }
        cases.push(input);
    }
    compare(cases);
}

#[test]
fn incremental_estimate_handles_edited_usage_forks_and_deletion() {
    let settings = Settings {
        provider: Provider::Claude,
        connection_id: Some("c1".into()),
        model: "opus".into(),
        ..Default::default()
    };
    let mut chat = Chat::new(settings.clone(), None, 1000);
    let mut reply = Message::reply(settings, 0);
    reply.extra.insert(
        "usage".into(),
        json!({"model":"claude-opus-5-5","costUsd":2,"scope":"reply","costFrom":0}),
    );
    reply.extra.insert(
        "accountUsage".into(),
        json!({"before":point(0,10.,WEEK),"after":point(100,15.,WEEK)}),
    );
    reply.finish(Status::Complete, None, Some(100_000));
    let run = reply.run_id.clone().unwrap();
    chat.messages.push(Arc::new(reply));
    let mut estimator = LimitEstimator::default();
    let mut ui = LimitUseEstimate::default();
    let mut order = vec![chat.id.clone()];
    assert!(estimator.put(&chat));
    estimator
        .estimate(&order, &fleet(), &[], 100_000)
        .apply(&mut ui);
    assert_eq!(&ui, estimator.current());
    let held = ui.by_run[&run].clone();
    assert_eq!(ui.run(&run)[0].percent, 5.);
    assert!(!estimator.put(&chat));
    let unchanged = estimator.estimate(&order, &fleet(), &[], 110_000);
    assert!(unchanged.chats.is_empty() && unchanged.runs.is_empty());
    let mut fork = chat.clone();
    fork.id = "fork".into();
    order.push(fork.id.clone());
    assert!(estimator.put(&fork));
    let added = estimator.estimate(&order, &fleet(), &[], 110_000);
    assert!(added.runs.is_empty());
    assert_eq!(added.chats.len(), 1);
    added.apply(&mut ui);
    assert!(Arc::ptr_eq(&held, &ui.by_run[&run]));
    Arc::make_mut(&mut chat.messages[0]).extra.insert(
        "accountUsage".into(),
        json!({"before":point(0,10.,WEEK),"after":point(100,18.,WEEK)}),
    );
    assert!(estimator.put(&chat));
    estimator
        .estimate(&order, &fleet(), &[], 120_000)
        .apply(&mut ui);
    assert_eq!(ui.chat("fork")[0].percent, 8.);
    order.reverse();
    estimator
        .estimate(&order, &fleet(), &[], 120_000)
        .apply(&mut ui);
    assert_eq!(ui.chat(&chat.id)[0].percent, 5.);
    assert!(estimator.remove(&chat.id));
    assert!(estimator.remove(&fork.id));
    estimator
        .estimate(&[], &fleet(), &[], 120_000)
        .apply(&mut ui);
    assert_eq!(ui, LimitUseEstimate::default());
}
