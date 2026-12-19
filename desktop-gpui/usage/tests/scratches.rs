#![cfg(not(target_family = "wasm"))]
mod common;
use common::{compare, window};
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{Connection, Settings};
use studio_usage::*;

const NOW: u64 = 1_800_000_000_000;
fn accounts() -> [Connection; 3] {
    ["a","b","c"].map(|id|serde_json::from_value(json!({"id":id,"environmentId":"here","accountId":id,"profile":format!("profile-{id}")})).unwrap())
}

fn candidate(id: &str, used: u8) -> BalanceCandidate {
    let snapshot = if used <= 100 {
        Some(serde_json::from_value(json!({"provider":"codex","connectionId":id,"checkedAt":NOW/1000,
            "detail":"sample","windows":[window(300,f64::from(used),NOW/1000+3600)],"context":null})).unwrap())
    } else {
        None
    };
    BalanceCandidate {
        connection_id: id.to_string(),
        snapshot,
        ..Default::default()
    }
}

#[test]
fn carries_text_into_the_first_pick_but_never_moves_a_mention_or_edited_draft() {
    let mut drafts = BalanceDrafts::default();
    let mut selected = Settings {
        connection_id: Some("a".into()),
        ..Default::default()
    };
    let initial = [candidate("a", 80), candidate("b", 25)];
    let mut state = BalanceState {
        filled: true,
        mentions: true,
        ..Default::default()
    };
    assert_eq!(
        drafts.choose("scratch", state, &selected, &initial, NOW),
        None
    );
    assert!(!drafts.settled("scratch"));
    state.picking = true;
    state.mentions = false;
    assert_eq!(
        drafts.choose("scratch", state, &selected, &initial, NOW),
        None
    );
    assert!(!drafts.settled("scratch"));
    state.picking = false;
    selected.connection_id = drafts.choose("scratch", state, &selected, &initial, NOW);
    assert_eq!(selected.connection_id.as_deref(), Some("b"));
    assert!(drafts.settled("scratch"));
    let reversal = [candidate("a", 10), candidate("b", 90)];
    assert_eq!(
        drafts.choose("scratch", state, &selected, &reversal, NOW),
        None
    );
    state.filled = false;
    assert_eq!(
        drafts
            .choose("scratch", state, &selected, &reversal, NOW)
            .as_deref(),
        Some("a")
    );
    assert_eq!(
        drafts.choose(
            "scratch",
            state,
            &selected,
            &[candidate("a", 10), candidate("b", 14)],
            NOW
        ),
        None
    );
    drafts.afresh("scratch");
    assert!(!drafts.settled("scratch"));
    assert_eq!(
        drafts
            .choose(
                "scratch",
                state,
                &selected,
                &[candidate("a", 10), candidate("b", 14)],
                NOW
            )
            .as_deref(),
        Some("a")
    );
}

#[test]
fn pending_refresh_can_move_once_then_waits_unless_current_connection_becomes_ineligible() {
    let mut drafts = BalanceDrafts::default();
    let accounts = accounts();
    assert_eq!(drafts.refresh("one", &accounts).len(), 3);
    assert!(drafts.refresh("one", &accounts).is_empty());
    assert_eq!(drafts.refresh("one", accounts.iter().rev()).len(), 3);
    assert_eq!(drafts.refresh("two", accounts.iter().rev()).len(), 3);
    assert!(drafts.refresh("two", std::iter::empty()).is_empty());
    assert_eq!(drafts.refresh("two", accounts.iter().rev()).len(), 3);
    let mut settings = Settings {
        connection_id: Some("a".into()),
        ..Default::default()
    };
    let state = BalanceState {
        waiting: true,
        ..Default::default()
    };
    let initial = [candidate("a", 101), candidate("b", 101)];
    assert_eq!(drafts.choose("one", state, &settings, &initial, NOW), None);
    settings.connection_id = drafts.choose(
        "one",
        state,
        &settings,
        &[candidate("a", 101), candidate("b", 70)],
        NOW,
    );
    assert_eq!(settings.connection_id.as_deref(), Some("b"));
    assert!(!drafts.settled("one"));
    assert_eq!(
        drafts.choose(
            "one",
            state,
            &settings,
            &[candidate("a", 0), candidate("b", 70)],
            NOW
        ),
        None
    );
    assert_eq!(
        drafts
            .choose("one", state, &settings, &[candidate("a", 0)], NOW)
            .as_deref(),
        Some("a")
    );
    assert_eq!(
        drafts
            .choose("one", BalanceState::default(), &settings, &initial, NOW)
            .as_deref(),
        Some("a")
    );
    assert!(drafts.settled("one"));
    assert!(!drafts.settled("two"));
    let omitted = HashSet::from(["a".into(), "b".into(), "c".into()]);
    let empty = balance_pool(&accounts, &omitted, |_| {
        panic!("excluded account inspected")
    });
    assert!(empty.is_empty());
}

#[test]
fn same_decisions_as_the_svelte_effect_through_auth_changes_errors_and_reopened_scratches() {
    let accounts = accounts();
    let mut drafts = BalanceDrafts::default();
    let mut seed = 771923_u64;
    let mut sample = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) % n
    };
    let ids = |cs: Vec<&Connection>| cs.into_iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    let mut steps = vec![];
    let mut results = vec![];
    let mut id = "one";
    let mut settings = Settings {
        connection_id: Some("a".to_string()),
        provider: studio_domain::Provider::Codex,
        ..Default::default()
    };
    for _ in 0..384 {
        if sample(5) == 0 {
            id = if id == "one" { "two" } else { "one" };
        }
        let afresh = sample(12) == 0;
        if afresh {
            drafts.afresh(id);
        }
        let excluded = accounts
            .iter()
            .filter(|_| sample(6) == 0)
            .map(|c| c.id.clone())
            .collect::<HashSet<_>>();
        let mut state = BalanceState {
            picking: sample(8) == 0,
            filled: sample(4) == 0,
            mentions: sample(8) == 0,
            waiting: false,
        };
        let choices = accounts.each_ref().map(|c| {
            let mut row = candidate(&c.id, [0, 42, 70, 96, 100, 101][sample(6) as usize]);
            row.running = sample(3) as usize;
            row.last_used = sample(7);
            let (status, name) = match sample(6) {
                0 => (BalanceStatus::Unknown, "unknown"),
                1 => (BalanceStatus::Known, "unverified"),
                2 => (BalanceStatus::Unavailable, "login"),
                3 => (BalanceStatus::Unavailable, "unavailable"),
                _ => (BalanceStatus::Ready, "ready"),
            };
            let readable = sample(5) != 0;
            let loading = sample(4) == 0;
            let failed = sample(5) == 0;
            let mut input = json!(row);
            input["status"] = json!(name);
            input["readable"] = json!(readable);
            input["loading"] = json!(loading);
            input["failed"] = json!(failed);
            let wait = status.waiting(readable, loading, row.snapshot.is_some(), failed);
            (status, readable, wait, row, input)
        });
        let at = |c: &Connection| choices.iter().find(|v| v.3.connection_id == c.id).unwrap();
        let pool = balance_pool(&accounts, &excluded, |c| at(c).0);
        state.waiting = pool.iter().any(|c| at(c).2);
        let refresh = if pool.is_empty() {
            vec![]
        } else {
            drafts.refresh(id, pool.iter().copied().filter(|c| at(c).1))
        };
        let candidates = pool.iter().map(|c| at(c).3.clone()).collect::<Vec<_>>();
        let choice = drafts.choose(id, state, &settings, &candidates, NOW);
        let inputs = choices.iter().map(|v| &v.4).collect::<Vec<&Value>>();
        steps.push(json!({"id":id,"settings":settings,"excluded":excluded,"afresh":afresh,"picking":state.picking,"filled":state.filled,"mentions":state.mentions,"candidates":inputs}));
        results.push(json!({"choice":choice,"waiting":state.waiting,"pool":ids(pool),"read":ids(refresh),"settled":drafts.settled(id)}));
        if choice.is_some() {
            settings.connection_id = choice;
        }
    }
    compare(vec![(
        json!({"kind":"balanceScratch","steps":steps,"now":NOW}),
        json!(results),
    )]);
}
