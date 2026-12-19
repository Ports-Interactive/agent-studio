#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{Provider, Settings, new_id};
use studio_usage::*;

fn settings(provider: Provider, model: &str, id: &str) -> Settings {
    Settings {
        provider,
        model: model.into(),
        connection_id: Some(id.into()),
        ..Default::default()
    }
}

fn baseline(id: &str) -> UsageSnapshot {
    let regular = window(10080, 95.0, 605800);
    let mut spark = regular.clone();
    spark["bucket"] = "spark".into();
    spark["model"] = "Spark".into();
    spark["id"] = "spark-primary".into();
    spark["usedPercent"] = 0.into();
    serde_json::from_value(json!({
        "connectionId":id,"provider":"codex","checkedAt":1000,
        "windows":[regular,spark],"context":null,"detail":"Read",
        "credits":{"kind":"codex","balance":5,"hasCredits":true,"unlimited":false,"resetCredits":2}
    }))
    .unwrap()
}

#[test]
fn compare_limit_visibility_and_model_scopes() {
    let id = new_id();
    let mut cases = Vec::new();
    let snapshot = baseline(&id);
    let mut alternate = snapshot.clone();
    alternate.windows[0].used_percent = Some(100.0);
    alternate.windows[0].resets_at = Value::Null;
    alternate.live =
        Some(json!({"limitStatus":{"status":"rejected","limitType":"seven_day","resetsAt":9000}}));
    let mut claude = snapshot.clone();
    claude.provider = Provider::Claude;
    claude.windows[1].model = Some("Fable".into());
    claude.windows[1].used_percent = Some(100.0);
    claude.windows[1].resets_at = "2026-12-10T00:00:00Z".into();
    let mut partial = claude.clone();
    partial.windows.remove(0);
    partial.partial = true;
    partial.context = Some(json!({"model":"claude-fable","tokens":64000,"source":"test"}));
    for reading in [
        Some(&snapshot),
        Some(&alternate),
        Some(&claude),
        Some(&partial),
        None,
    ] {
        let provider = reading.map_or(Provider::Claude, |s| s.provider);
        for model in ["", "Fable 5", "sonnet", "spark 1"] {
            let s = settings(provider, model, &id);
            for checking in [true, false] {
                let expected = &[LimitSlot::Weekly, LimitSlot::FableWeekly];
                let now = 2_000_000;
                cases.push((json!({"kind":"windows","snapshot":reading,"settings":s,"checking":checking,"expected":expected,"now":now}),
                json!({"visible":visible_limits(reading,&s,checking,Some(expected)),
                       "account":account_limits(reading,provider,checking),
                       "exhausted":exhausted_until(reading,&s,now),
                       "eligible":can_reset_usage(reading)})));
            }
        }
    }
    compare(cases);
}

fn event(id: &str, epoch: &str) -> Value {
    json!({"connectionId":id,"epoch":epoch,"revision":1,"accountChanged":0,"authMode":null,"planType":null,
        "creditsCheckedAt":null,"limitStatus":null,"snapshot":{"provider":"codex","checkedAt":2000,
        "context":null,"credits":null,"detail":"Live","windows":[window(10080,97.0,605800)]}})
}

#[test]
fn compare_partial_updates_account_changes_and_epoch_retirement() {
    let id = new_id();
    let s = settings(Provider::Codex, "", &id);
    let snapshot = baseline(&id);
    let mut a = event(&id, &new_id());
    let w = &mut a["snapshot"]["windows"][0];
    w["windowMinutes"] = Value::Null;
    w["label"] = "Usage window".into();
    w["resetsAt"] = Value::Null;
    let mut b = a.clone();
    b["revision"] = 2.into();
    b["snapshot"]["windows"][0]["usedPercent"] = Value::Null;
    b["snapshot"]["credits"] =
        json!({"kind":"codex","balance":0,"hasCredits":false,"unlimited":null,"resetCredits":null});
    b["creditsCheckedAt"] = 2000.into();
    let mut wrong = b.clone();
    wrong["revision"] = 5.into();
    wrong["snapshot"]["windows"][0]["usedPercent"] = 101.into();
    let mut c = event(&id, &new_id());
    c["accountChanged"] = 1.into();
    let mut d = a.clone();
    d["revision"] = 100.into();
    let events = vec![a.clone(), a, b, wrong, c, d];
    let mut cases = Vec::new();
    for baseline in [Some(&snapshot), None] {
        let mut readings = UsageReadings::default();
        if let Some(item) = baseline {
            assert!(readings.insert(&s, item.clone()));
        }
        let results = events
            .iter()
            .map(|v| match readings.update(v.clone()) {
                Ok(true) => json!(readings.get(&s)),
                Ok(false) => json!(false),
                Err(_) => json!("invalid"),
            })
            .collect::<Vec<_>>();
        let mut input = json!({"kind":"live","events":events});
        if let Some(item) = baseline {
            input["reading"] = json!(item);
        }
        cases.push((input, json!(results)));
    }
    compare(cases);
}

#[test]
fn reject_cross_account_out_of_order_and_expired_updates() {
    let id = new_id();
    let mut readings = UsageReadings::default();
    let item = event(&id, &new_id());
    let rejected = |_: &str, _| false;
    let expected = |connection: &str, provider| connection == id && provider == Provider::Codex;
    assert!(
        !readings
            .update_from(item.clone(), 2_000_000, rejected)
            .unwrap()
    );
    assert!(
        !readings
            .update_from(item.clone(), 2_180_001, expected)
            .unwrap()
    );
    assert!(
        !readings
            .update_from(item.clone(), 1_939_999, expected)
            .unwrap()
    );
    assert!(
        readings
            .update_from(item.clone(), 2_000_000, expected)
            .unwrap()
    );
    assert!(!readings.update(item).unwrap());
    assert!(!readings.insert_if_current(&settings(Provider::Codex, "", &id), baseline(&id), None));
    assert!(!readings.insert(&settings(Provider::Codex, "", &new_id()), baseline(&id)));
    assert!(!readings.insert(&settings(Provider::Claude, "", &id), baseline(&id)));
    assert!(readings.cache(&HashSet::from([id])).is_none());
}

#[test]
fn compare_device_cache_and_keep_model_context_separate() {
    let id = new_id();
    let s = settings(Provider::Codex, "spark", &id);
    let other = settings(Provider::Codex, "regular", &id);
    let known = HashSet::from([id.clone()]);
    let mut snapshot = baseline(&id);
    snapshot.context = Some(json!({"tokens":1_000_000,"model":"spark","source":"fixture"}));
    let mut entries =
        json!({usage_key(&s):snapshot,"claude:other":snapshot,"codex:malformed":{"checkedAt":99}});
    entries[usage_key(&s)]["live"] = json!({"authMode":"fixture"});
    entries[usage_key(&s)]["future"] = true.into();
    let saved = json!({"version":1,"readings":entries}).to_string();
    let mut readings = UsageReadings::from_cache(&saved, &known);
    assert!(readings.get(&s).unwrap().kept);
    assert!(readings.get(&other).unwrap().context.is_none());
    let raw = readings.cache(&known).unwrap();
    assert!(!raw.contains("live"));
    assert!(!raw.contains("kept"));
    assert!(readings.cache(&HashSet::new()).is_none());
    let loaded = readings
        .raw()
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect::<serde_json::Map<_, _>>();
    compare(vec![(
        json!({"kind":"cache","known":known,"saved":saved}),
        json!({"loaded":loaded,"saved":serde_json::from_str::<Value>(&raw).unwrap()}),
    )]);
    let mut later = baseline(&id);
    later.checked_at += 50;
    later.partial = true;
    later.windows.remove(1);
    assert!(readings.insert(&other, later));
    let combined = readings.get(&s).unwrap();
    assert!(!combined.partial);
    assert_eq!(combined.windows[1].checked_at, Some(1000));
    assert_eq!(combined.context, snapshot.context);
    assert!(readings.get(&other).unwrap().context.is_none());
    assert_eq!(usage_cache_key("desktop"), "agent-studio.usage-readings");
    assert_eq!(usage_cache_key("scope"), "scope:usage");
}

#[test]
fn slot_layout_remembers_empty_readings_and_prunes_removed_connections() {
    let mut shown = ShownLimits::from_cache(
        r#"{"first":{"provider":"codex","limits":["weekly","invalid","weekly"]}}"#,
    );
    assert_eq!(
        shown.expected(Provider::Codex, "another"),
        Some(vec![LimitSlot::Weekly])
    );
    assert_eq!(shown.expected(Provider::Claude, "first"), None);
    assert!(shown.remember(Provider::Codex, "new", &[], None));
    assert_eq!(shown.expected(Provider::Codex, "new"), Some(vec![]));
    assert!(shown.remember(Provider::Codex, "new", &[], Some(&HashSet::new())));
    assert!(!shown.remember(Provider::Codex, "new", &[], None));
    let cached = ShownLimits::from_cache(&shown.cache());
    assert_eq!(cached.expected(Provider::Codex, "another"), Some(vec![]));
}

#[test]
fn disconnect_drops_only_stale_limit_slots_without_waiting_for_another_sample() {
    let mut shown = ShownLimits::from_cache(
        r#"{
            "removed":{"provider":"codex","limits":["weekly"]},
            "kept":{"provider":"codex","limits":[]},
            "replaced":{"provider":"claude","limits":["weekly"]}
        }"#,
    );
    assert_eq!(
        shown.expected(Provider::Codex, "new"),
        Some(vec![LimitSlot::Weekly])
    );
    let known = std::collections::HashMap::from([
        ("kept".into(), Provider::Codex),
        ("replaced".into(), Provider::Gemini),
    ]);
    assert!(shown.retain_connections(&known));
    assert!(!shown.retain_connections(&known));
    let encoded: Value = serde_json::from_str(&shown.cache()).unwrap();
    assert_eq!(encoded, json!({"kept":{"provider":"codex","limits":[]}}));
    assert_eq!(shown.expected(Provider::Codex, "new"), Some(vec![]));
    assert_eq!(shown.expected(Provider::Claude, "new"), None);
}

#[test]
fn retiring_one_login_drops_all_its_models_and_live_revisions_only() {
    let target = new_id();
    let peer = new_id();
    let mut readings = UsageReadings::default();
    for id in [&target, &peer] {
        for model in ["regular", "spark"] {
            assert!(readings.insert(&settings(Provider::Codex, model, id), baseline(id)));
        }
        assert!(readings.update(event(id, &new_id())).unwrap());
    }
    let stale = readings.revision(&target).unwrap().clone();
    let peer_revision = readings.revision(&peer).unwrap().clone();
    let scope = settings(Provider::Codex, "regular", &target);
    readings.forget_connection(&target);
    assert!(readings.revision(&target).is_none());
    assert!(readings.get(&scope).is_none());
    assert_eq!(readings.raw().len(), 2);
    assert!(
        readings
            .raw()
            .values()
            .all(|s| s.connection_id.as_ref() == Some(&peer))
    );
    assert_eq!(readings.revision(&peer), Some(&peer_revision));
    assert!(!readings.insert_if_current(&scope, baseline(&target), Some(&stale)));
    assert!(readings.insert_if_current(&scope, baseline(&target), None));
}

// Provider timestamps have one-second precision. A full account poll can
// return in the same second as the new login and a later reset in that
// second must supersede every model's older authorization.
#[test]
fn synchronized_limits_follow_the_last_complete_poll_without_moving_context() {
    let id = new_id();
    let model = settings(Provider::Codex, "regular", &id);
    let account = settings(Provider::Codex, "", &id);
    let mut readings = UsageReadings::default();
    for settings in [&model, &account] {
        assert!(readings.insert(settings, baseline(&id)));
    }

    let epoch = new_id();
    let mut login = event(&id, &epoch);
    login["accountChanged"] = 1.into();
    assert!(readings.update(login.clone()).unwrap());
    for settings in [&model, &account] {
        assert!(!can_reset_usage(readings.get(settings).as_ref()));
    }
    let mut full = baseline(&id);
    full.checked_at = 2000;
    full.context = Some(json!({"tokens":1000,"model":"regular","source":"fixture"}));
    assert!(readings.insert(&model, full.clone()));
    assert!(can_reset_usage(readings.get(&account).as_ref()));
    assert!(readings.get(&account).unwrap().context.is_none());

    let mut reset = full.clone();
    reset.windows[0].used_percent = Some(20.);
    reset.context = None;
    assert!(readings.insert(&account, reset));
    assert!(!can_reset_usage(readings.get(&model).as_ref()));
    assert_eq!(readings.get(&model).unwrap().context, full.context);

    assert!(readings.insert(&model, full));
    assert!(can_reset_usage(readings.get(&account).as_ref()));
    login["revision"] = 2.into();
    login["accountChanged"] = 2.into();
    assert!(readings.update(login).unwrap());
    for settings in [&model, &account] {
        let current = readings.get(settings).unwrap();
        assert!(!can_reset_usage(Some(&current)));
        assert!(current.context.is_none());
    }
}
