use super::*;
use crate::Provider::{Claude, Codex, Gemini};

fn discovery() -> Discovery {
    serde_json::from_value(
        json!({"distributions":[{"id":"ubuntu","name":"Ubuntu","running":false}],"warning":null}),
    )
    .unwrap()
}

fn plain() -> Meta {
    Meta { fleet: serde_json::from_value(json!({
        "computers":[{"id":"pc","name":"Workstation"},{"id":"remote","name":"Laptop"}],
        "environments":[{"id":"win","name":"Windows","platform":"windows","computerId":"pc"},
            {"id":"other","name":"Elsewhere","platform":"windows","computerId":"remote"},
            {"id":"away","name":"Ubuntu","platform":"wsl","computerId":"remote","distribution":"Ubuntu","discoveredOn":"other"}],
        "accounts":[],"connections":[]
    })).unwrap(),..Default::default() }
}

fn with_distribution() -> Meta {
    let mut meta = plain();
    meta.fleet.environments = discovery().register(&meta.fleet, "win").unwrap().unwrap();
    meta
}

fn account(meta: &mut Meta, name: &str, provider: Provider, terminal: bool) -> String {
    meta.fleet.accounts.push(Account {
        id: name.into(),
        name: name.into(),
        provider,
        purpose: "personal".into(),
        extra: Fields::new(),
    });
    connect(&mut meta.fleet, "win", name.into(), terminal);
    meta.fleet.connections.last().unwrap().id.clone()
}

fn ready(name: &str) -> Value {
    json!({"installed":true,"auth":"ready","account":name})
}

#[test]
fn one_stable_distribution_per_computer_and_no_implicit_login() {
    let mut meta = with_distribution();
    let d = discovery();
    assert_eq!(
        d.state(meta.fleet.environment("ubuntu").unwrap())
            .unwrap()
            .running,
        Some(false)
    );
    assert!(d.register(&meta.fleet, "win").unwrap().is_none());
    assert!(
        Discovery::default()
            .register(&meta.fleet, "win")
            .unwrap()
            .is_none()
    );
    assert!(meta.fleet.connections.is_empty());
    assert_eq!(meta.fleet.host_of("away"), "other");
    assert!(managed_by(&meta.fleet, "win", "away").is_none());
    assert!(
        Additions::plan(
            &meta,
            "win",
            "away",
            &[Codex],
            &HashMap::new(),
            &HashMap::new()
        )
        .is_none()
    );
    meta.fleet.environments[0].computer_id = "regrouped".into();
    meta.fleet.environments = d.register(&meta.fleet, "win").unwrap().unwrap();
    assert_eq!(
        managed_by(&meta.fleet, "win", "ubuntu")
            .unwrap()
            .computer_id,
        "regrouped"
    );
    let mut wrong = d.clone();
    wrong.distributions[0].id = "away".into();
    assert!(wrong.register(&meta.fleet, "win").is_err());
    assert!(d.register(&meta.fleet, "ubuntu").is_err());
}

#[test]
fn reconcile_a_standalone_distribution_by_name_without_remapping_a_connected_one() {
    let mut meta = with_distribution();
    let mut standalone = meta.fleet.environment("ubuntu").unwrap().clone();
    standalone.id = "standalone".into();
    standalone
        .extra
        .insert("distribution".into(), json!("uBuNtu"));
    standalone.extra.remove("discoveredOn");
    meta.fleet.environments.push(standalone);
    let d = discovery();
    let fresh = d.register(&meta.fleet, "win").unwrap().unwrap();
    assert!(fresh.iter().all(|e| e.id != "ubuntu"));
    assert_eq!(
        fresh
            .iter()
            .find(|e| e.id == "standalone")
            .unwrap()
            .string("discoveredOn"),
        "win"
    );
    account(&mut meta, "Personal", Claude, false);
    connect(&mut meta.fleet, "ubuntu", "Personal".into(), true);
    let same = d.register(&meta.fleet, "win").unwrap().unwrap();
    assert!(same.iter().any(|e| e.id == "ubuntu"));
}

#[test]
fn terminal_reuses_confirmed_identity_then_an_unused_default_label() {
    let mut meta = plain();
    let id = account(&mut meta, "Personal", Claude, false);
    meta.fleet.connections[0].environment_id = "away".into();
    meta.fleet.accounts.push(Account {
        id: "label".into(),
        name: "Codex CLI login".into(),
        provider: Codex,
        purpose: "personal".into(),
        extra: Fields::new(),
    });
    let terminals = HashMap::from([(Claude, ready(" local@example.invalid "))]);
    let statuses = HashMap::from([(id, ready("local@example.invalid"))]);
    let additions =
        Additions::plan(&meta, "win", "win", &Provider::ALL, &terminals, &statuses).unwrap();
    additions.apply(&mut meta);
    assert_eq!(meta.fleet.accounts.len(), 3);
    assert_eq!(additions.connections()[0].account_id, "label");
    assert_eq!(additions.connections()[1].account_id, "Personal");
    assert_eq!(additions.connections()[2].profile, "existing");
    assert!(!json!(meta).to_string().contains("example.invalid"));
    assert!(Additions::plan(&meta, "win", "win", &Provider::ALL, &terminals, &statuses).is_none());
    additions.rollback(&mut meta);
    assert_eq!(meta.fleet.connections.len(), 1);
    assert_eq!(meta.fleet.accounts.len(), 2);
    assert_eq!(
        login(Some(&json!({"auth":"unknown","account":"old"}))),
        None
    );
    assert_eq!(login(Some(&json!({"auth":"login","account":"old"}))), None);
    assert_eq!(login(Some(&json!({"auth":"ready","account":"   "}))), None);
}

#[test]
fn distribution_terminal_uses_only_its_explicit_local_host_and_never_borrows() {
    use crate::accounts::Change;
    let mut m = with_distribution();
    let (_, parent) = Change::connect(&mut m, "win", None, "Other", Codex, false).unwrap();
    let owner = m.fleet.connection(&parent).unwrap().account_id.clone();
    assert!(
        Change::connect_distribution_terminal(&mut m, "other", "ubuntu", None, "Wrong", Codex)
            .is_err()
    );
    assert!(
        Change::connect_distribution_terminal(&mut m, "win", "win", None, "Host", Codex).is_err()
    );
    assert!(
        Change::connect_distribution_terminal(
            &mut m,
            "win",
            "ubuntu",
            None,
            "Unsupported",
            Provider::Gemini
        )
        .is_err()
    );
    let previous = m.fleet.clone();
    let (undo, distribution) =
        Change::connect_distribution_terminal(&mut m, "win", "ubuntu", Some(&owner), "", Codex)
            .unwrap();
    let selected = m.fleet.connection(&distribution).unwrap();
    assert!(selected.terminal_login());
    assert!(m.fleet.lender(selected).is_none());
    assert_eq!(m.fleet.login_owner(selected).id, distribution);
    assert!(!m.fleet.offers_distribution_terminal("win", "ubuntu", Codex));
    assert!(
        m.fleet
            .offers_distribution_terminal("win", "ubuntu", Provider::Claude)
    );
    assert!(m.fleet.offers_terminal("win", Codex));
    undo.rollback(&mut m);
    assert_eq!(m.fleet, previous);
}
#[test]
fn an_explicit_desktop_login_is_excluded_from_wsl_inheritance_and_lending() {
    use crate::accounts::Change;
    let mut meta = with_distribution();
    let old = meta.fleet.clone();
    let (rollback, host) =
        Change::connect_terminal(&mut meta, "win", None, "External", Codex).unwrap();
    assert!(Change::connect_terminal(&mut meta, "win", None, "Another", Codex).is_err());
    assert!(Change::connect_terminal(&mut meta, "ubuntu", None, "External", Codex).is_err());
    let f = meta.fleet.connection(&host).unwrap();
    assert!(f.terminal_login());
    assert_eq!(f.extra["sharedContext"], "none");
    let owner = f.account_id.clone();
    let mut mixed = meta.clone();
    let (_, distribution) =
        Change::connect(&mut mixed, "ubuntu", Some(&owner), "", Codex, false).unwrap();
    assert!(
        mixed
            .fleet
            .lender(mixed.fleet.connection(&distribution).unwrap())
            .is_none()
    );
    let status = HashMap::from([(host, ready("private"))]);
    let terminals = HashMap::from([(Codex, ready("private"))]);
    let additions = Additions::plan(&meta, "win", "ubuntu", &[Codex], &terminals, &status).unwrap();
    assert_eq!(additions.connections().len(), 1);
    assert_ne!(additions.connections()[0].account_id, owner);
    rollback.rollback(&mut meta);
    assert_eq!(meta.fleet, old);
}

#[test]
fn terminal_identity_is_shared_once_and_removed_accounts_stay_removed() {
    let mut meta = with_distribution();
    let first = account(&mut meta, "Team", Claude, false);
    let second = account(&mut meta, "Personal", Claude, false);
    let third = account(&mut meta, "Development", Codex, false);
    account(&mut meta, "Google", Gemini, false);
    let terminals = HashMap::from([(Claude, ready("different"))]);
    let statuses = HashMap::from([
        (first.clone(), ready("other")),
        (second.clone(), ready("different")),
    ]);
    let join =
        |m: &Meta| Additions::plan(m, "win", "ubuntu", &Provider::ALL, &terminals, &statuses);
    let additions = join(&meta).unwrap();
    assert_eq!(additions.connections().len(), 3);
    additions.apply(&mut meta);
    let f = &meta.fleet;
    assert_eq!(f.lender(&additions.connections()[0]).unwrap().id, third);
    assert_eq!(additions.connections()[1].profile, "isolated");
    assert_eq!(additions.connections()[2].profile, "existing");
    assert!(f.lender(&additions.connections()[2]).is_none());
    assert!(!offers(f, "ubuntu", Gemini));
    assert!(join(&meta).is_none());
    let ids = meta.preferences["distributionAccounts"]["ubuntu"]
        .as_array()
        .unwrap();
    assert!(ids.contains(&json!(first)) && ids.contains(&json!(second)));
    assert!(meta.shared().get("distributionAccounts").is_none());
    meta.fleet
        .connections
        .retain(|c| c.environment_id != "ubuntu");
    assert!(join(&meta).is_none());
    // A local-only rename of the host account cannot undo a WSL removal.
    meta.fleet.accounts[0].id = "new-label".into();
    meta.fleet.connections[0].account_id = "new-label".into();
    let cleanup = join(&meta).unwrap();
    assert!(cleanup.connections().is_empty());
    cleanup.apply(&mut meta);
    assert!(join(&meta).is_none());
}

#[test]
fn a_host_terminal_joins_only_after_sign_in_and_a_local_wsl_login_fills_a_missing_provider() {
    let mut meta = with_distribution();
    let terminal = account(&mut meta, "Personal", Claude, true);
    let mut statuses = HashMap::new();
    let terminals = HashMap::new();
    let join = |m: &Meta, states: &HashMap<String, Value>| {
        Additions::plan(
            m,
            "win",
            "ubuntu",
            &[Claude, Codex, Gemini],
            &terminals,
            states,
        )
    };
    let own = join(&meta, &statuses).unwrap();
    assert_eq!(own.connections().len(), 1);
    assert_eq!(own.connections()[0].profile, "existing");
    own.apply(&mut meta);
    assert!(offers(&meta.fleet, "ubuntu", Codex));
    assert!(!offers(&meta.fleet, "ubuntu", Claude));
    statuses.insert(terminal, ready(""));
    let joined = join(&meta, &statuses).unwrap();
    assert_eq!(joined.connections()[0].account_id, "Personal");
    joined.apply(&mut meta);
    assert_eq!(joined.connections()[0].profile, "isolated");
    let original = joined.connections()[0].id.clone();
    meta.fleet
        .connections
        .last_mut()
        .unwrap()
        .extra
        .insert("sharedContext".into(), json!("none"));
    meta.preferences["distributionAccounts"]["ubuntu"] = json!(["other"]);
    joined.rollback(&mut meta);
    assert!(meta.fleet.connection(&original).is_some());
    assert_eq!(
        meta.preferences["distributionAccounts"]["ubuntu"],
        json!(["other"])
    );
}

#[test]
fn no_duplicate_of_an_existing_wsl_identity_and_no_cross_provider_labels() {
    let mut meta = with_distribution();
    let win = account(&mut meta, "Original", Claude, false);
    let native = account(&mut meta, "Existing", Claude, false);
    meta.fleet.connections.last_mut().unwrap().environment_id = "ubuntu".into();
    let statuses = HashMap::from([(win, ready("somebody")), (native, ready("somebody"))]);
    let terminals = HashMap::from([(Codex, ready("somebody"))]);
    let update = Additions::plan(
        &meta,
        "win",
        "ubuntu",
        &[Claude, Codex],
        &terminals,
        &statuses,
    )
    .unwrap();
    assert_eq!(update.connections().len(), 1);
    update.apply(&mut meta);
    assert_eq!(
        meta.fleet
            .owner(&update.connections()[0].id)
            .unwrap()
            .provider,
        Codex
    );
}

#[test]
fn unknown_removal_preferences_do_not_reconnect_a_host_account() {
    let mut meta = with_distribution();
    account(&mut meta, "Keep removed", Claude, false);
    for future in [
        json!("unknown"),
        json!({"ubuntu":{}}),
        json!({"ubuntu":[{}]}),
    ] {
        meta.preferences["distributionAccounts"] = future.clone();
        assert!(
            Additions::plan(
                &meta,
                "win",
                "ubuntu",
                &[Claude],
                &HashMap::new(),
                &HashMap::new()
            )
            .is_none()
        );
        assert_eq!(meta.preferences["distributionAccounts"], future);
    }
}
