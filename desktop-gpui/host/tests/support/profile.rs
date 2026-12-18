//! Host journey setup shared by the native application smoke drivers.
use crate::support::stage;
use serde_json::{json, Value};
use std::{fs, path::Path};

/// Provide a valid v3 fleet to the desktop tests using the synthetic host installation.
pub fn workspace(installation: &Value) -> Value {
    let mut fleet = json!({
        "computers":[{"id":installation["computerId"],"name":"Test computer"}],
        "environments":[{"id":installation["id"],"computerId":installation["computerId"],
            "name":"Local","platform":installation["platform"]}],
        "accounts":[],"connections":[]
    });
    let mut preferences = json!({"lastProvider":"codex","connectionByProvider":{},
        "modelByProvider":{"codex":"fixture"},"reasoningByProvider":{"codex":{"fixture":"medium"}}});
    for (provider, name) in [
        ("codex", "Codex QA"),
        ("codex", "Codex secondary"),
        ("claude", "Claude QA"),
        ("gemini", "Gemini QA"),
    ] {
        let account = crate::id();
        let connection = crate::id();
        fleet["accounts"].as_array_mut().unwrap().push(json!({
            "id":account,"provider":provider,"name":name,"purpose":"personal"
        }));
        fleet["connections"].as_array_mut().unwrap().push(json!({
            "id":connection,"environmentId":installation["id"],"accountId":account,
            "profile":"isolated","sharedContext":"none"
        }));
        if preferences["connectionByProvider"][provider].is_null() {
            preferences["connectionByProvider"][provider] = json!(connection);
        }
    }
    json!({"version":3,"preferences":preferences,"fleet":fleet,"conversations":[]})
}

pub fn prepare(area: &Path) {
    fs::create_dir_all(area).expect("cannot create fixture directory");
    assert!(
        fs::read_dir(area).unwrap().next().is_none(),
        "choose a new or empty fixture directory"
    );
    let (cli, root) = (area.join("cli"), area.join("profile"));
    stage(&cli);
    let host = studio_host::Client::start_with_cli_dir(&root, &cli).expect("test host");
    let installation = crate::call(&host, "get_installation", json!({}));
    let workspace = workspace(&installation);
    crate::call(&host, "save_workspace", json!({"workspace":workspace}));
    assert_eq!(crate::call(&host, "load_workspace", json!({})), workspace);
    let fleet = &workspace["fleet"];
    let mut connections = vec![];
    for entry in fleet["connections"].as_array().unwrap() {
        let account = fleet["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == entry["accountId"])
            .unwrap();
        let args = json!({"provider":account["provider"],"connectionId":entry["id"]});
        let status = crate::call(&host, "detect_connection", args.clone());
        assert_eq!(status["auth"], "ready", "Fixture CLI not ready: {status}");
        let models = crate::call(&host, "list_models", args);
        connections.push(
            json!({"id":entry["id"],"name":account["name"],"provider":account["provider"],
            "models":models[account["provider"].as_str().unwrap()]}),
        );
    }
    host.shutdown();
    println!(
        "{}",
        json!({"profile":root,"cli":cli,"connections":connections})
    );
}

pub fn records(dir: &Path, method: &str) -> Vec<Value> {
    fs::read_to_string(dir.join("fixture.jsonl"))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|v| v["method"] == method)
        .collect()
}
