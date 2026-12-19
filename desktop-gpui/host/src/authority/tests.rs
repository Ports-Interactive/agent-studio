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
