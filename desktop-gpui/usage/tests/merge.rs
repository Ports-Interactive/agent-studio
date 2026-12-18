//! The preference store is asynchronous on native and on the Viewer.
use std::collections::{HashMap, HashSet};
use studio_domain::{Provider, Settings};
use studio_usage::{UsageReadings, UsageSnapshot};

fn settings(id: &str, model: &str) -> Settings {
    Settings {
        connection_id: Some(id.into()),
        provider: Provider::Codex,
        model: model.into(),
        ..Default::default()
    }
}
fn sample(checked_at: u64) -> UsageSnapshot {
    UsageSnapshot {
        provider: Provider::Codex,
        checked_at,
        ..Default::default()
    }
}
fn cache() -> UsageReadings {
    let known: HashSet<String> = HashSet::from(["one".into(), "two".into()]);
    let mut r = UsageReadings::default();
    for id in &known {
        for model in ["model-a", "model-b"] {
            r.insert(&settings(id, model), sample(1_805_500_000));
        }
    }
    let saved = r.cache(&known).unwrap();
    UsageReadings::from_cache(&saved, &known)
}
#[test]
fn a_slow_restore_cannot_mix_another_model_into_fresh_data() {
    let mut r = UsageReadings::default();
    let one = settings("one", "model-a");
    r.insert(&one, sample(1_805_499_999));
    r.restore_missing(cache());
    assert_eq!(r.raw().len(), 3);
    assert!(!r.get(&one).unwrap().kept);
    assert!(r.get(&settings("two", "model-a")).unwrap().kept);
    assert!(r.get(&settings("two", "model-b")).unwrap().kept);
    assert_eq!(
        r.get(&settings("one", "model-b")).unwrap().checked_at,
        1_805_499_999
    );
}

#[test]
fn pruning_respects_account_removal_and_provider_replacement() {
    let mut r = cache();
    assert_eq!(r.raw().len(), 4);
    let one = HashMap::from([("one".into(), Provider::Codex)]);
    assert!(r.retain_connections(&one));
    assert!(!r.retain_connections(&one));
    assert_eq!(r.raw().len(), 2);
    assert!(r.retain_connections(&HashMap::from([("one".into(), Provider::Claude)])));
    assert!(r.raw().is_empty());
}
