// Exercise the real 1.x resolver including its native directory preparation,
// without launching a distribution or looking up an existing profile.
#[test]
fn wsl_account_requires_its_bound_managed_login_but_can_have_its_own() {
    use serde_json::json;
    let owner = uuid::Uuid::new_v4();
    let windows = owner.to_string();
    let distribution = crate::wsl::distribution_id(owner, "Synthetic");
    let account = uuid::Uuid::new_v4().to_string();
    let local = Installation {
        id: windows.clone(),
        computer_id: "synthetic".into(),
        name: "Synthetic".into(),
        platform: "windows".into(),
        distribution: None,
        server: false,
    };
    let data = tempfile::tempdir().unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let guest = uuid::Uuid::new_v4().to_string();
    let mut fleet = json!({
        "accounts": [{"id":account, "provider":"codex"}],
        "environments": [
           {"id":windows,"computerId":"synthetic","platform":"windows"},
           {"id":distribution,"computerId":"synthetic","platform":"wsl","distribution":"Synthetic","discoveredOn":windows}
        ],
        "connections": [
            {"id":guest, "profile":"isolated","sharedContext":"none","accountId":account,"environmentId":distribution},
            {"id":id, "profile":"isolated","sharedContext":"none","accountId":account,"environmentId":windows}
        ]
    });
    let resolve = |fleet: &serde_json::Value| {
        resolve_in("synthetic", &local, data.path(), fleet, "codex", &guest)
    };
    let expected = data.path().join("profiles/codex").join(&id);
    let profile = resolve(&fleet).unwrap();
    let lender = profile.lender.expect("the matching local login");
    assert_eq!(lender.id, id);
    assert_eq!(lender.root.as_deref(), Some(expected.as_path()));
    std::fs::remove_dir(&expected).unwrap();
    std::fs::write(&expected, "occupied").unwrap();
    let failure = resolve(&fleet)
        .err()
        .expect("a broken Windows profile cannot switch to the guest");
    assert!(failure.contains("Windows") && failure.contains("Connections"));
    assert_eq!(std::fs::read_to_string(&expected).unwrap(), "occupied");
    fleet["connections"][1]["id"] = json!("invalid");
    assert!(resolve(&fleet).is_err());

    // A terminal permission is not permission to lend its login to a
    // distribution. Leave the separate guest profile on its own login.
    fleet["connections"][1]["id"] = json!(id);
    fleet["connections"][1]["terminalLogin"] = json!(true);
    assert!(resolve(&fleet).unwrap().lender.is_none());
    fleet["connections"].as_array_mut().unwrap().pop();
    assert!(resolve(&fleet).unwrap().lender.is_none());
}
