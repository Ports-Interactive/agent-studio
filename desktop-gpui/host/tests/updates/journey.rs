//! The client and worker run in their ordinary processes. The test fixture
//! supplies only outcomes, inside a fresh QA profile with an empty CLI path.
use crate::{call, error};
use serde_json::{json, Value};
use std::{fs, time::Duration};
use studio_host::Client;

pub fn journey() {
    let area = tempfile::tempdir().unwrap();
    let profile = area.path().join("test");
    let cli = area.path().join("empty");
    let marker = cli.join(".studio-cli-updates");
    let settings = profile.join("cli-updates.json");
    fs::create_dir(&cli).unwrap();
    let host = Client::start_with_cli_dir(&profile, &cli).unwrap();
    let change = |enabled| json!({"provider":"codex","automatic":enabled});
    let select = "set_cli_auto_update";
    let check = "check_cli_updates";
    let status = "cli_update_status";
    assert!(error(&host, check, json!({})).contains("isolated"));
    assert!(error(&host, status, json!({})).contains("isolated"));
    assert!(error(&host, select, change(false)).contains("isolated"));
    assert!(!settings.exists());
    fs::write(&marker, "failed").unwrap();
    let original = call(&host, status, json!({}));
    assert_eq!(original["statuses"], json!([]));
    assert_eq!(
        original["automatic"],
        json!({"claude":true,"codex":true,"gemini":true})
    );
    let events = host.events();
    let event = || {
        let (name, value) = events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(name, "studio-cli-update");
        value
    };
    let changed = call(&host, select, change(false));
    assert_eq!(changed["automatic"]["codex"], false);
    assert_eq!(event(), changed);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&settings).unwrap()).unwrap(),
        changed["automatic"]
    );
    assert!(error(&host, select, json!({"provider":"other","automatic":true})).contains("only"));
    let phases = |expected: &str| {
        let result = call(&host, check, json!({}));
        let items = result["statuses"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        let path = items.iter().find(|s| s["provider"] == "codex").unwrap();
        assert_eq!(path["phase"], expected);
        assert!(path["checkedAt"].is_u64());
        for provider in ["claude", "codex", "gemini"] {
            let start = event();
            assert!(start["statuses"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["provider"] == provider && s["phase"] == "checking"));
            let end = event();
            assert!(end["statuses"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["phase"] != "checking"));
        }
        result
    };
    let failed = phases("failed");
    fs::write(&marker, "updated").unwrap();
    let updated = phases("updated");
    assert_ne!(failed, updated);
    assert_eq!(updated["statuses"][1]["previous"], "1.0.0");
    assert_eq!(updated["statuses"][1]["version"], "1.1.0");
    assert_eq!(call(&host, status, json!({})), updated);
    assert_eq!(fs::read_dir(&cli).unwrap().count(), 1);
    host.shutdown();
    let reopened = Client::start_with_cli_dir(&profile, &cli).unwrap();
    let persisted = call(&reopened, status, json!({}));
    assert_eq!(persisted["automatic"], changed["automatic"]);
    assert_eq!(persisted["statuses"], json!([]));
    assert_eq!(
        call(&reopened, select, change(true))["automatic"],
        original["automatic"]
    );
    fs::remove_file(&marker).unwrap();
    assert!(error(&reopened, check, json!({})).contains("isolated"));
    assert!(!profile.join("updates.json").exists());
    reopened.shutdown();
}
