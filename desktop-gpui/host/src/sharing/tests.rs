use super::*;
#[test]
fn synthetic_prompt_only_touches_staging() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    for name in ["home/.codex", "home/.claude", "tmp"] {
        std::fs::create_dir_all(data.join(name)).unwrap();
    }
    for name in [".studio-qa", ".studio-gpui"] {
        std::fs::File::create_new(data.join(name)).unwrap();
    }
    for kind in [&linking::CLAUDE, &linking::CODEX] {
        let links = stage::Prepared::new(data, kind).unwrap();
        links.dry_run(data).unwrap();
        std::fs::File::create_new(data.join(".studio-native")).unwrap();
        assert!(links.dry_run(data).is_err());
        std::fs::remove_file(data.join(".studio-native")).unwrap();
        drop(links);
        for path in [data.join("tmp"), source(data, kind)] {
            assert!(std::fs::read_dir(path).unwrap().next().is_none());
        }
    }
}

#[test]
fn only_the_selected_local_windows_profile_is_eligible() {
    use serde_json::json;
    let id = || Uuid::new_v4().to_string();
    let env = id();
    let intent = Intent {
        provider: "codex".into(),
        account: id(),
        connection: id(),
    };
    let fleet = json!({
        "environments":[{"id":env,"platform":"windows"}],
        "accounts":[{"id":intent.account,"provider":"codex"}],
        "connections":[{"id":intent.connection,"accountId":intent.account,"profile":"isolated","environmentId":env}]
    });
    intent.check(&fleet, &env).unwrap();
    for (field, value) in [
        ("id", json!(id())),
        ("profile", json!("existing")),
        ("accountId", json!(id())),
        ("environmentId", json!(id())),
        ("sharedContextConnectionId", json!(id())),
        ("sharedContext", json!("none")),
        ("terminalLogin", json!(true)),
    ] {
        let mut changed = fleet.clone();
        changed["connections"][0][field] = value;
        assert!(intent.check(&changed, &env).is_err(), "{field}");
    }
    for collection in ["environments", "accounts", "connections"] {
        let mut changed = fleet.clone();
        changed[collection]
            .as_array_mut()
            .unwrap()
            .push(fleet[collection][0].clone());
        assert!(intent.check(&changed, &env).is_err(), "{collection}");
    }
    let mut wsl = fleet.clone();
    wsl["environments"][0]["discoveredOn"] = json!(id());
    assert!(intent.check(&wsl, &env).is_err());
    wsl["environments"][0]["discoveredOn"] = Value::Null;
    wsl["environments"][0]["platform"] = json!("linux");
    assert!(intent.check(&wsl, &env).is_err());
    let mut changed = fleet.clone();
    changed["accounts"][0]["provider"] = json!("claude");
    assert!(intent.check(&changed, &env).is_err());
    assert!(serde_json::from_value::<Intent>(
        json!({"account":id(),"connection":id(),"provider":"codex","source":"other"})
    )
    .is_err());
}

#[test]
fn no_arbitrary_path_or_extra_parameter_reaches_the_helper() {
    let id = Uuid::new_v4().to_string();
    for words in [
        vec![],
        vec!["codex"],
        vec!["other", &id],
        vec!["codex", "../../test"],
        vec!["claude", &id, "extra"],
        vec!["--source", &id],
    ] {
        assert!(enter(words.into_iter().map(Into::into)).is_err());
    }
    assert!(uuid("AAAA0000-0000-4000-a000-000000000000").is_err());
    assert!(uuid(&id.replace('-', "")).is_err());
}
