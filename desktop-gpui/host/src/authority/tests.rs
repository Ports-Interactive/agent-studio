use super::*;
use serde_json::json;

fn fleet() -> Value {
    json!({
        "accounts":[{"id":"one","name":"Alpha","provider":"codex"},{"id":"two","name":"Bravo","provider":"claude"}],
        "environments":[{"id":"here","platform":"windows","computerId":"pc"},
            {"id":"there","platform":"wsl","computerId":"pc","discoveredOn":"here","distribution":"Demo"}],
        "connections":[
           {"id":"terminal","accountId":"one","profile":"isolated","terminalLogin":true,"sharedContext":"none","environmentId":"here"},
           {"id":"managed","accountId":"two","profile":"isolated","environmentId":"here"},
           {"id":"linux","accountId":"one","profile":"isolated","environmentId":"there"}
        ]
    })
}

#[test]
fn revocation_is_permanent_and_scoped_to_the_connection() {
    let directory = Directory::default();
    let initial = fleet();
    let issue = |key: &str| directory.permit(&initial, &initial, key).unwrap();
    let primary = issue("terminal");
    let extra = issue("terminal");
    let secondary = issue("managed");
    let related = Scope(vec![secondary.clone(), extra.clone()]);
    assert!(related.current());
    directory.retain(|id| id != "terminal");
    let replacement = issue("terminal");
    assert!(replacement.current() && secondary.current());
    assert!(!primary.current() && !extra.current() && !related.current());
    directory.retain(|id| id != "managed");
    assert!(replacement.current() && !secondary.current());
}

#[test]
fn conflicting_fleet_changes_block_old_resolvers_but_not_labels() {
    let directory = Directory::default();
    let initial = fleet();
    let mut labels = initial.clone();
    labels["accounts"][1]["name"] = json!("New label");
    labels["accounts"][1]["color"] = json!(3);
    labels["connections"][1]["lastSeen"] = json!("recent");
    let unchanged = directory.permit(&initial, &labels, "managed").unwrap();
    let other = directory.permit(&initial, &labels, "terminal").unwrap();
    directory.publish(&initial, &labels);
    assert!(unchanged.current() && other.current());
    for (collection, index, key, to) in [
        ("connections", 1, "profile", json!("existing")),
        ("connections", 1, "accountId", json!("one")),
        ("connections", 1, "environmentId", json!("there")),
        ("connections", 1, "sharedContext", json!("none")),
        (
            "connections",
            1,
            "sharedContextConnectionId",
            json!("source"),
        ),
        ("connections", 1, "terminalLogin", json!(true)),
        ("accounts", 1, "provider", json!("codex")),
        ("accounts", 1, "id", json!("third")),
    ] {
        let mut moved = labels.clone();
        moved[collection][index][key] = to;
        let old = directory.permit(&initial, &labels, "managed").unwrap();
        directory.publish(&labels, &moved);
        directory.publish(&moved, &labels);
        assert!(!old.current() && other.current(), "{collection}.{key}");
        assert!(directory.permit(&labels, &moved, "managed").is_err());
    }
    let mut duplicate = initial.clone();
    duplicate["connections"]
        .as_array_mut()
        .unwrap()
        .push(initial["connections"][1].clone());
    let old = directory.permit(&initial, &labels, "managed").unwrap();
    directory.publish(&labels, &duplicate);
    assert!(!old.current() && other.current());
    assert!(directory.permit(&duplicate, &duplicate, "managed").is_err());
    directory.publish(&duplicate, &Value::Null);
    assert!(!other.current());
}

#[test]
fn duplicated_owner_retires_both_the_missing_account_and_the_ambiguous_one() {
    let directory = Directory::default();
    let initial = fleet();
    let first = directory.permit(&initial, &initial, "managed").unwrap();
    let second = directory.permit(&initial, &initial, "terminal").unwrap();
    let mut moved = initial.clone();
    moved["accounts"][1]["id"] = json!("one");
    directory.publish(&initial, &moved);
    assert!(!first.current() && !second.current());
    for name in ["managed", "terminal"] {
        assert!(directory.permit(&moved, &moved, name).is_err());
    }
}

#[test]
fn distribution_and_lender_are_part_of_launch_ownership() {
    let directory = Directory::default();
    let initial = fleet();
    let local = directory.permit(&initial, &initial, "managed").unwrap();
    let mut moved = initial.clone();
    moved["environments"][1]["distribution"] = json!("Other");
    let linux = directory.permit(&initial, &initial, "linux").unwrap();
    directory.publish(&initial, &moved);
    assert!(!linux.current() && local.current());
    let waiting = directory.permit(&moved, &moved, "linux").unwrap();
    let mut lender = moved.clone();
    lender["connections"][0]["terminalLogin"] = json!(false);
    directory.publish(&moved, &lender);
    assert!(!waiting.current() && local.current());
}

#[test]
fn moved_redirected_or_ambiguous_lenders_invalidate_the_borrowers_usage_scope() {
    let mut original = fleet();
    original["connections"][0]["terminalLogin"] = json!(false);
    let mut renamed = original.clone();
    renamed["environments"][0]["name"] = json!("Work PC");
    for field in ["computerId", "platform", "discoveredOn", "duplicate"] {
        let directory = Directory::default();
        let grant = directory.permit(&original, &renamed, "linux").unwrap();
        let previous = grant.login().epoch("").to_owned();
        let mut changed = renamed.clone();
        if field == "duplicate" {
            let mut duplicate = original["connections"][0].clone();
            duplicate["id"] = json!("duplicate");
            changed["connections"]
                .as_array_mut()
                .unwrap()
                .push(duplicate);
        } else {
            changed["environments"][0][field] = json!("elsewhere");
        }
        assert!(directory.permit(&original, &changed, "linux").is_err());
        assert!(directory.permit(&changed, &changed, "linux").is_err());
        directory.publish(&original, &changed);
        assert!(!grant.current() && !grant.login().current());
        let restored = directory.permit(&original, &original, "linux").unwrap();
        assert_ne!(restored.login().epoch(""), previous);
    }
}

#[test]
fn concurrent_late_parking_cannot_reactivate_a_retired_generation() {
    let initial = fleet();
    let directory = Directory::default();
    let meeting = std::sync::Barrier::new(2);
    let old = directory.permit(&initial, &initial, "terminal").unwrap();
    let unrelated = directory.permit(&initial, &initial, "managed").unwrap();
    std::thread::scope(|scope| {
        let child = scope.spawn(|| {
            let scope = Scope(vec![old.clone()]);
            meeting.wait();
            meeting.wait();
            assert!(!scope.current());
        });
        meeting.wait();
        directory.retain(|id| id != "terminal");
        let next = directory.permit(&initial, &initial, "terminal").unwrap();
        meeting.wait();
        child.join().unwrap();
        assert!(next.current() && unrelated.current());
    });
}

async fn synthetic_process(permit: Permit) -> pool::Process {
    use crate::providers::Executable;
    use std::process::Stdio;
    let exe = Executable {
        provider: "codex".into(),
        program: if cfg!(windows) {
            "powershell.exe".into()
        } else {
            "sh".into()
        },
        prefix: vec![],
        wsl: None,
    };
    let mut command = exe.command();
    if cfg!(windows) {
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "while ($null -ne [Console]::ReadLine()) {}",
        ]);
    } else {
        command.args(["-c", "cat >/dev/null"]);
    }
    let child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let profile = profiles::Profile {
        permit,
        ..Default::default()
    };
    profiles::scope(profile, async move {
        pool::Process::new_observed(exe, child, "test".into(), "session".into(), None).unwrap()
    })
    .await
}

#[tokio::test]
async fn stale_callback_and_late_repark_cannot_claim_the_replacement() {
    let directory = Directory::default();
    let initial = fleet();
    let permit = |key: &str| directory.permit(&initial, &initial, key).unwrap();
    let pool = pool::Pool::default();
    let parked = synthetic_process(permit("terminal")).await;
    let old = parked.serial;
    let delayed = synthetic_process(permit("terminal")).await;
    let unrelated = synthetic_process(permit("managed")).await;
    let other = unrelated.serial;
    pool.park("a", parked).await;
    pool.park("b", unrelated).await;
    directory.retain(|id| id != "terminal");
    assert!(
        pool.take_serving("a", old).is_none(),
        "A spontaneous turn must still own this account"
    );
    let mut retired = pool.take_revoked();
    assert_eq!(retired.len(), 1);
    let child = retired.pop().unwrap();
    assert_eq!(child.serial, old);
    child.finish().await;
    let replacement = synthetic_process(permit("terminal")).await;
    let fresh = replacement.serial;
    pool.park("a", replacement).await;
    pool.park("a", delayed).await;
    assert!(pool.take_revoked().is_empty());
    assert!(pool.take_serving("a", old).is_none());
    pool.take_serving("a", fresh).unwrap().finish().await;
    pool.take_serving("b", other).unwrap().finish().await;
    assert_eq!(pool.len(), 0);
}

#[test]
fn live_snapshots_and_poll_keys_follow_the_login_not_context_or_labels() {
    use crate::live_usage::LiveUsage;
    use crate::profiles::Profile;
    let directory = Directory::default();
    let id = "11111111-1111-4111-8111-111111111111";
    let mut selected = fleet();
    selected["connections"][0]["id"] = json!(id);
    let app = LiveUsage::default();
    let resolve = |fleet: &Value| Profile {
        id: id.into(),
        provider: "codex".into(),
        permit: directory.permit(fleet, fleet, id).unwrap(),
        ..Default::default()
    };
    let key = |p: &Profile| p.permit.login().cache_key(&p.id, "local", "codex", "model");
    let original = resolve(&selected);
    let before = key(&original).unwrap();
    assert!(before.starts_with(&format!("{id}:")));
    let report = json!({"method":"account/rateLimits/updated","params":{"rateLimits":{
        "limitId":"codex","primary":{"usedPercent":91,"windowDurationMins":10080,"resetsAt":9000},
        "credits":{"balance":"5.25","hasCredits":true,"unlimited":false}
    }}});
    let now = crate::usage::now();
    let first = app.observe(&original, "codex", &report, now).unwrap();
    assert_eq!(first.snapshot.windows.len(), 1);
    assert!(first.snapshot.credits.is_some());
    assert!(serde_json::to_value(&first).unwrap().get("login").is_none());
    assert_eq!(app.snapshots().len(), 1);

    let mut edit = selected.clone();
    edit["accounts"][0]["name"] = json!("Another label");
    edit["connections"][0]["sharedContext"] = json!("computer");
    directory.publish(&selected, &edit);
    assert!(!original.permit.current());
    let refreshed = resolve(&edit);
    assert_eq!(key(&refreshed).unwrap(), before);
    assert_eq!(app.revision(id), 1);
    assert_eq!(app.snapshots()[0].epoch, first.epoch);

    let mut new = edit.clone();
    new["connections"][0]["terminalLogin"] = json!(false);
    directory.publish(&edit, &new);
    assert!(key(&original).is_err() && key(&refreshed).is_err());
    assert_eq!(app.revision(id), 0);
    assert!(app.snapshots().is_empty());
    assert!(app.observe(&original, "codex", &report, now).is_none());
    let current = resolve(&new);
    assert_ne!(key(&current).unwrap(), before);
    let frame = json!({"method":"account/rateLimits/updated","params":{
        "rateLimits":{"limitId":"spark","primary":{"usedPercent":2,"windowDurationMins":300}}}});
    let updated = app.observe(&current, "codex", &frame, now).unwrap();
    assert_ne!(updated.epoch, first.epoch);
    assert_eq!(updated.revision, 1);
    assert_eq!(updated.snapshot.windows.len(), 1);
    assert_eq!(updated.snapshot.windows[0].used_percent, Some(2.));
    assert!(updated.snapshot.credits.is_none());
    assert!(app.observe(&refreshed, "codex", &report, now).is_none());
    assert_eq!(app.snapshots()[0].epoch, updated.epoch);

    directory.retain(|key| key != id);
    assert!(app.snapshots().is_empty() && key(&current).is_err());
    assert_ne!(key(&resolve(&new)).unwrap(), before);
}

#[test]
fn a_borrower_loses_its_readings_when_the_owner_reuses_a_different_profile() {
    let directory = Directory::default();
    let mut initial = fleet();
    initial["connections"][0]["terminalLogin"] = json!(false);
    let borrower = directory.permit(&initial, &initial, "linux").unwrap();
    let other = directory.permit(&initial, &initial, "managed").unwrap();
    let mut next = initial.clone();
    next["connections"][0]["profile"] = json!("existing");
    directory.publish(&initial, &next);
    assert!(!borrower.current() && !borrower.login().current());
    assert!(other.current() && other.login().current());
}

// Only stage a pre-defined isolated marker from the upstream test fixture.
// A changed login must not hit or restore the old generation's cache entry.
#[test]
fn wsl_account_drops_cached_lender_on_replacement_even_with_the_same_connection_id() {
    let directory = Directory::default();
    let mut original = fleet();
    let id = uuid::Uuid::new_v4().to_string();
    original["connections"][0]["id"] = json!(id);
    original["connections"][0]["terminalLogin"] = json!(false);
    let resolve = |doc: &Value| profiles::Profile {
        id: id.clone(),
        provider: "codex".into(),
        isolated: true,
        permit: directory.permit(doc, doc, &id).unwrap(),
        ..Default::default()
    };
    let first = resolve(&original);
    crate::lending::fixture::lend(&first, "synthetic");
    assert!(crate::lending::cached_lender(&id, first.permit.login()));
    let account = |profile: &profiles::Profile| crate::lending::lent_account(profile);
    assert_eq!(account(&first).as_deref(), Some("synthetic"));

    let mut renamed = original.clone();
    renamed["accounts"][0]["name"] = json!("Renamed");
    directory.publish(&original, &renamed);
    assert!(first.permit.current());
    assert_eq!(account(&resolve(&renamed)).as_deref(), Some("synthetic"));

    let mut edited = renamed.clone();
    edited["connections"][0]["sharedContext"] = json!("computer");
    directory.publish(&renamed, &edited);
    let current = resolve(&edited);
    assert!(!first.permit.current() && first.permit.login().current());
    assert_eq!(account(&current).as_deref(), Some("synthetic"));

    let mut changed = edited.clone();
    changed["connections"][0]["profile"] = json!("existing");
    directory.publish(&edited, &changed);
    directory.publish(&changed, &edited);
    let replacement = resolve(&edited);
    assert!(!current.permit.login().current());
    assert!(!crate::lending::cached_lender(&id, current.permit.login()));
    assert!(
        account(&replacement).is_none(),
        "the prior login was still lent to a new generation"
    );
    assert!(account(&current).is_none());
    crate::lending::fixture::lend(&replacement, "replacement");
    assert_eq!(account(&replacement).as_deref(), Some("replacement"));
    assert!(account(&current).is_none());
    directory.retain(|_| false);
    assert!(account(&replacement).is_none());
}

#[tokio::test]
async fn a_delayed_cache_fill_requires_both_original_endpoints() {
    let directory = Directory::default();
    let mut original = fleet();
    original["connections"][0]["terminalLogin"] = json!(false);
    let issue = |id: &str| profiles::Profile {
        id: id.into(),
        provider: "codex".into(),
        isolated: true,
        permit: directory.permit(&original, &original, id).unwrap(),
        ..Default::default()
    };
    let lender = issue("terminal");
    let borrower = issue("linux");
    let mut cache = HashMap::new();
    let request = profiles::scope(borrower, async { Loan::capture(&lender) }).await;
    request.insert(&mut cache, "live").unwrap();
    directory.retain(|id| id != "linux");
    assert!(request.get(&cache).is_none());
    assert!(request.insert(&mut cache, "late guest").is_err());
    let restored = profiles::scope(issue("linux"), async { Loan::capture(&lender) }).await;
    assert_eq!(restored.get(&cache), Some(&"live"));
    directory.retain(|id| id != "terminal");
    assert!(restored.insert(&mut cache, "late lender").is_err());
    let replacement = Loan::capture(&issue("terminal"));
    // Deliberately leave the old marker here to also test key isolation.
    assert!(replacement.get(&cache).is_none());
    replacement.insert(&mut cache, "new").unwrap();
    assert_eq!(replacement.get(&cache), Some(&"new"));
    assert!(restored.get(&cache).is_none());
    assert_eq!(cache.len(), 2);
}

#[tokio::test]
async fn a_redirected_windows_operation_requires_the_originating_wsl_connection() {
    let directory = Directory::default();
    let mut doc = fleet();
    doc["connections"][0]["terminalLogin"] = json!(false);
    let source = profiles::Profile {
        id: "terminal".into(),
        provider: "codex".into(),
        isolated: true,
        permit: directory.permit(&doc, &doc, "terminal").unwrap(),
        ..Default::default()
    };
    let request = directory.permit(&doc, &doc, "linux").unwrap();
    let borrow = || {
        managed_lender(&doc, "linux", &request, Some("terminal"), |_| {
            Ok(source.clone())
        })
    };
    let loan = borrow().unwrap().unwrap();
    let in_flight = profiles::scope(*loan, async { Scope::capture() }).await;
    assert!(in_flight.current());
    directory.retain(|key| key != "linux");
    assert!(!in_flight.current() && source.permit.current());
    assert!(borrow().is_err());
    let restored = directory.permit(&doc, &doc, "linux").unwrap();
    let bad = managed_lender(&doc, "linux", &restored, Some("terminal"), |_| {
        Err("details stay local".into())
    });
    assert!(bad.err().is_some_and(
        |error| error.contains("Connections") && !error.contains("details stay local")
    ));
    let mismatched = managed_lender(&doc, "linux", &restored, Some("managed"), |_| {
        panic!("must not resolve another account")
    });
    assert!(mismatched.is_err());
}

struct BorrowingProfile {
    directory: Directory,
    fleet: Value,
    state: crate::live_usage::LiveUsage,
}

impl BorrowingProfile {
    fn new() -> Self {
        let mut fleet = fleet();
        fleet["connections"][0]["terminalLogin"] = json!(false);
        for i in [0, 2] {
            fleet["connections"][i]["id"] = json!(uuid::Uuid::new_v4().to_string());
        }
        Self {
            directory: Directory::default(),
            fleet,
            state: Default::default(),
        }
    }

    fn update(&mut self, index: usize, field: &str, value: Value) {
        let mut edited = self.fleet.clone();
        edited["connections"][index][field] = value;
        self.directory.publish(&self.fleet, &edited);
        self.fleet = edited;
    }

    fn profile(&self) -> profiles::Profile {
        let profile = |n: usize| {
            let id = self.fleet["connections"][n]["id"].as_str().unwrap();
            profiles::Profile {
                id: id.to_owned(),
                provider: "codex".into(),
                isolated: true,
                permit: self.directory.permit(&self.fleet, &self.fleet, id).unwrap(),
                ..Default::default()
            }
        };
        let mut guest = profile(2);
        let owner = profile(0);
        guest.lender = managed_lender(
            &self.fleet,
            &guest.id,
            &guest.permit,
            Some(&owner.id),
            |_| Ok(owner.clone()),
        )
        .unwrap();
        guest
    }

    fn observe(
        &self,
        profile: &profiles::Profile,
        event: &str,
    ) -> Option<crate::live_usage::Update> {
        let value = match event {
            "in" => {
                json!({"method":"account/updated","params":{"authMode":"chatgptAuthTokens","planType":"pro"}})
            }
            "out" => json!({"method":"account/updated","params":{"authMode":null,"planType":null}}),
            "limits" => {
                json!({"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":22,"windowDurationMins":300}}}})
            }
            _ => unreachable!(),
        };
        self.state
            .observe(profile, "codex", &value, crate::usage::now())
    }
}

impl Drop for BorrowingProfile {
    fn drop(&mut self) {
        self.directory.retain(|_| false);
    }
}

#[test]
fn wsl_live_meter_replacement_preserves_the_first_reading_in_both_orders() {
    for limits_first in [true, false] {
        let mut app = BorrowingProfile::new();
        let first = app.profile();
        crate::lending::fixture::lend(first.lender.as_ref().unwrap(), "old");
        assert!(app.observe(&first, "in").is_none());
        let old = app.observe(&first, "limits").unwrap();
        app.update(0, "terminalLogin", json!(true));
        app.update(0, "terminalLogin", json!(false));
        assert!(app.state.snapshots().is_empty());
        let current = app.profile();
        crate::lending::fixture::lend(current.lender.as_ref().unwrap(), "new");
        for event in if limits_first {
            ["limits", "in"]
        } else {
            ["in", "limits"]
        } {
            let observed = app.observe(&current, event);
            if event == "limits" {
                let fresh = observed.unwrap();
                assert_ne!(fresh.epoch, old.epoch);
                assert_eq!(fresh.revision, 1);
            } else {
                assert!(
                    observed.is_none(),
                    "the new borrower inherited a different login's sign-in"
                );
            }
            for stale in ["in", "out", "limits"] {
                assert!(app.observe(&first, stale).is_none());
            }
        }
        assert!(app.observe(&current, "in").is_none());
        let snapshot = app.state.snapshots().pop().unwrap();
        assert_eq!(snapshot.account_changed, 0);
        assert_eq!(snapshot.snapshot.windows[0].used_percent, Some(22.));
    }
}

#[test]
fn wsl_live_meter_discards_retired_processes_but_keeps_usage_across_context_changes() {
    for index in [0, 2] {
        let mut app = BorrowingProfile::new();
        let first = app.profile();
        crate::lending::fixture::lend(first.lender.as_ref().unwrap(), "first");
        assert!(app.observe(&first, "in").is_none());
        let old = app.observe(&first, "limits").unwrap();
        app.update(index, "sharedContext", json!("computer"));
        let current = app.profile();
        for event in ["in", "out", "limits"] {
            assert!(
                app.observe(&first, event).is_none(),
                "accepted a retired process's {event} after a context change at index {index}"
            );
        }
        assert!(app.observe(&current, "in").is_none());
        let snapshot = app.state.snapshots().pop().unwrap();
        assert_eq!(snapshot.epoch, old.epoch);
        assert_eq!(snapshot.revision, old.revision);
        assert_eq!(snapshot.snapshot.windows[0].used_percent, Some(22.));
        // A genuinely changed loan under the same binding must still clear it.
        crate::lending::fixture::lend(current.lender.as_ref().unwrap(), "second");
        let changed = app.observe(&current, "in").unwrap();
        assert!(changed.account_changed > 0 && changed.snapshot.windows.is_empty());
    }
}
