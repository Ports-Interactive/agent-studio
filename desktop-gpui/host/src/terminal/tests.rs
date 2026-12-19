use super::*;
use serde_json::json;
use uuid::Uuid;

fn fleet() -> (Value, String, String) {
    let environment = Uuid::new_v4().to_string();
    let account = Uuid::new_v4().to_string();
    let id = Uuid::new_v4().to_string();
    let fleet = json!({
        "environments":[{"id":environment,"platform":"windows"}],
        "accounts":[{"id":account,"provider":"codex"}],
        "connections":[{"id":id,"accountId":account,"environmentId":environment,
        "terminalLogin":true,"profile":"isolated","sharedContext":"none"}]
    });
    (fleet, environment, id)
}

#[test]
fn antigravity_console_gets_home_as_data() {
    let path = Path::new("C:\\Users\\Sampler '’ & $(Exit)\\case");
    let script = console_home(path, "Invoke the original sign-in").unwrap();
    assert!(!script.contains("Sampler") && !script.contains("$(Exit)"));
    assert!(script.contains("$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE = $null"));
    assert!(script.ends_with("\nInvoke the original sign-in"));
}

#[test]
fn a_synced_marker_is_never_authority() {
    let (fleet, host, id) = fleet();
    let row = &fleet["connections"][0];
    assert!(resolve(&host, row, "codex", &id).is_err());
    assert!(resolve(&host, &json!({"profile":"isolated"}), "codex", &id)
        .unwrap()
        .is_none());
    assert!(home(std::path::Path::new("missing")).is_err());
}

#[test]
fn approval_is_local_unique_and_confined_to_one_unshared_connection() {
    let (fleet, host, id) = fleet();
    let approved = Approval::current(&fleet, &host, &id).unwrap();
    assert!(Approval::current(&fleet, &Uuid::new_v4().to_string(), &id).is_err());
    for (field, value) in [
        ("profile", json!("existing")),
        ("sharedContext", json!("computer")),
        ("terminalLogin", Value::Null),
        (
            "sharedContextConnectionId",
            json!(Uuid::new_v4().to_string()),
        ),
        ("accountId", json!(Uuid::new_v4().to_string())),
        ("environmentId", json!(Uuid::new_v4().to_string())),
        ("id", json!(Uuid::new_v4().to_string())),
    ] {
        let mut changed = fleet.clone();
        changed["connections"][0][field] = value;
        assert!(Approval::current(&changed, &host, &id).is_err(), "{field}");
    }
    let mut wsl = fleet.clone();
    wsl["environments"][0]["platform"] = json!("wsl");
    assert!(Approval::current(&wsl, &host, &id).is_err());
    wsl["environments"][0]["platform"] = json!("future");
    assert!(Approval::current(&wsl, &host, &id).is_err());
    wsl["environments"][0]["platform"] = json!("linux");
    wsl["accounts"][0]["provider"] = json!("gemini");
    assert!(Approval::current(&wsl, &host, &id).is_err());
    let mut other = fleet.clone();
    other["accounts"][0]["provider"] = json!("claude");
    assert!(!approved.matches(&Approval::current(&other, &host, &id).unwrap()));
    for key in ["environments", "accounts", "connections"] {
        let mut duplicate = fleet.clone();
        duplicate[key]
            .as_array_mut()
            .unwrap()
            .push(fleet[key][0].clone());
        assert!(Approval::current(&duplicate, &host, &id).is_err());
    }
}

#[test]
fn only_a_still_registered_approval_survives_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let (mut fleet, host, id) = fleet();
    let registry = Registry::open(root.path());
    let expected = Approval::current(&fleet, &host, &id).unwrap();
    assert_eq!(registry.get(&id).unwrap(), None);
    registry.set(id.clone(), Some(expected.clone())).unwrap();
    let other = Uuid::new_v4().to_string();
    assert!(registry.set(other, Some(expected.clone())).is_err());
    let registry = Registry::open(root.path());
    fleet["accounts"][0]["name"] = json!("Renamed");
    registry.reconcile(Some(&fleet));
    assert_eq!(registry.get(&id).unwrap(), Some(expected));
    let data = std::fs::read_to_string(root.path().join(FILE)).unwrap();
    assert!(!data.contains("Renamed") && !data.contains("HOME") && !data.contains("token"));
    fleet["connections"] = json!([]);
    registry.reconcile(Some(&fleet));
    assert_eq!(registry.get(&id).unwrap(), None);
    assert_eq!(Registry::open(root.path()).get(&id).unwrap(), None);
}

#[test]
fn a_linked_or_corrupt_approval_file_cannot_be_read_or_replaced() {
    let root = tempfile::tempdir().unwrap();
    let private = root.path().join("other");
    let selected = root.path().join(FILE);
    std::fs::write(&private, b"{}").unwrap();
    std::fs::hard_link(&private, &selected).unwrap();
    let (fleet, host, id) = fleet();
    let registry = Registry::open(root.path());
    assert!(registry.get(&id).is_err());
    assert!(registry
        .set(
            id.clone(),
            Some(Approval::current(&fleet, &host, &id).unwrap())
        )
        .is_err());
    assert_eq!(std::fs::read(&private).unwrap(), b"{}");
    std::fs::remove_file(&selected).unwrap();
    std::fs::write(selected, b"{partial").unwrap();
    assert!(Registry::open(root.path()).get(&id).is_err());
}

#[test]
fn managed_accounts_keep_their_commands_and_terminal_changes_require_distinct_choices() {
    use crate::{mcp::Action as Mcp, plugins::Action as Plugin};
    let (fleet, host, id) = fleet();
    let mut profile = profiles::Profile::default();
    let install = Plugin::Install {
        id: "example".into(),
    };
    let login = Mcp::Login {
        name: "example".into(),
    };
    assert!(account_change(&profile).is_ok());
    assert!(plugin_action(&profile, &install).is_ok());
    assert!(mcp_action(&profile, &login).is_ok());
    for account_changes in [true, false] {
        for extension_changes in [true, false] {
            let mut a = Approval::current(&fleet, &host, &id).unwrap();
            a.permissions = TerminalPermissions {
                account_changes,
                extension_changes,
            };
            profile.terminal = Some(Login(a));
            assert!(context_source(profile.clone()).is_err());
            assert_eq!(account_change(&profile).is_ok(), account_changes);
            assert_eq!(plugin_action(&profile, &install).is_ok(), extension_changes);
            assert_eq!(mcp_action(&profile, &login).is_ok(), extension_changes);
            assert!(plugin_action(&profile, &Plugin::List).is_ok());
            assert!(mcp_action(&profile, &Mcp::Status).is_ok());
        }
    }
}

#[test]
fn explicit_wsl_approval_is_bound_to_one_registered_distribution_and_login() {
    let (mut data, host, id) = fleet();
    data["environments"][0]["computerId"] = json!(host);
    let name = "Example Linux";
    let env = crate::wsl::distribution_id(Uuid::parse_str(&host).unwrap(), name);
    data["environments"].as_array_mut().unwrap().push(json!({
        "platform":"wsl","distribution":name,"id":env,"computerId":host,"discoveredOn":host,
    }));
    let local = Approval::current(&data, &host, &id).unwrap();
    let nested = Uuid::new_v4().to_string();
    let mut connection = data["connections"][0].clone();
    connection["id"] = json!(nested);
    connection["environmentId"] = json!(env);
    data["connections"]
        .as_array_mut()
        .unwrap()
        .push(connection.clone());
    let allowed = Approval::current(&data, &host, &nested).unwrap();
    assert!(!local.matches(&allowed));
    assert!(!local.valid(&connection, &host, "codex", &nested));
    assert_eq!(allowed.distribution, Some((env.clone(), name.to_owned())));
    assert!(allowed.valid(&connection, &host, "codex", &nested));
    assert!(!allowed.valid(&connection, &env, "codex", &nested));
    let dir = tempfile::tempdir().unwrap();
    let registry = Registry::open(dir.path());
    registry.set(id.clone(), Some(local.clone())).unwrap();
    registry.set(nested.clone(), Some(allowed.clone())).unwrap();
    let replacement = Uuid::new_v4().to_string();
    assert!(registry.set(replacement, Some(allowed.clone())).is_err());
    for (key, wrong) in [
        ("discoveredOn", json!(env)),
        ("computerId", json!(env)),
        ("distribution", json!("Replacement")),
        ("distribution", json!("../Other")),
        ("platform", json!("linux")),
        ("id", json!(host)),
    ] {
        let mut moved = data.clone();
        moved["environments"][1][key] = wrong;
        assert!(Approval::current(&moved, &host, &nested).is_err(), "{key}");
    }
    registry.reconcile(Some(&data));
    let reopened = Registry::open(dir.path());
    assert_eq!(reopened.get(&nested).unwrap(), Some(allowed));
    data["environments"][1]["distribution"] = json!("Another Linux");
    reopened.reconcile(Some(&data));
    assert_eq!(reopened.get(&nested).unwrap(), None);
    assert_eq!(reopened.get(&id).unwrap(), Some(local));
}
