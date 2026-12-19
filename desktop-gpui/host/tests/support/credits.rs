//! Isolated reset endpoint. The first consume records its opaque request id
//! and drops the reply. A retry can only look up that same recorded request.
use serde_json::{json, Value};
use std::{env, fs, path::PathBuf};

fn target() -> Option<(PathBuf, String)> {
    let root = super::super::home().parent()?.to_owned();
    if !root.join(".studio-qa").is_file() {
        return None;
    }
    let stage = root.join(".fixture-credits");
    let requested = fs::read_to_string(&stage).ok()?;
    let id = uuid::Uuid::parse_str(requested.trim()).ok()?.to_string();
    let codex = PathBuf::from(env::var_os("CODEX_HOME")?);
    if codex != root.join("profiles/codex").join(&id) {
        return None;
    }
    Some((stage, id))
}

pub(super) fn limits() -> Option<Value> {
    let (stage, _) = target()?;
    let spent = stage.with_extension("redeemed").is_file();
    Some(json!({"rateLimits":{
        "primary":{"windowDurationMins":300,"usedPercent":if spent{20}else{95},"resetsAt":2100000000_u64},
        "secondary":{"windowDurationMins":10080,"usedPercent":24,"resetsAt":2100100000_u64},
        "credits":{"balance":"31.75","hasCredits":true,"unlimited":false},
        "planType":"enterprise"
    },"rateLimitResetCredits":{"availableCount":if spent{1}else{2}}}))
}

// Drive a real account/updated while the user has a confirmation open.
// The signal and wait exist only in this controlled test executable.
pub(super) fn change_login() -> bool {
    let Some((stage, _)) = target() else {
        return false;
    };
    let mut params = limits().unwrap();
    params["rateLimits"]["limitId"] = json!("codex");
    super::super::send(json!({"method":"account/rateLimits/updated","params":params}));
    let start = std::time::Instant::now();
    while !stage.with_extension("change").is_file() {
        assert!(
            start.elapsed().as_secs() < 120,
            "The confirmation fixture did not signal"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    super::super::send(
        json!({"method":"account/updated","params":{"authMode":"chatgpt","planType":"enterprise"}}),
    );
    true
}

pub(super) fn notices() -> Value {
    if target().is_none() {
        return json!({});
    }
    json!({"featureEnabled":true,"messages":[
        {"messageId":"one","messageBody":"Review <script>plain text</script>"},
        {"messageId":"one","messageBody":"duplicate"},
        {"messageId":"archived","messageBody":"archived","archivedAt":1}
    ]})
}

pub(super) fn consume(params: &Value) -> Value {
    let Some((stage, id)) = target() else {
        return json!({});
    };
    let key = uuid::Uuid::parse_str(params["idempotencyKey"].as_str().unwrap()).unwrap();
    assert_eq!(params.as_object().unwrap().len(), 1);
    let original = stage.with_extension("redeemed");
    let record = json!({"connection":id, "key":key.to_string()});
    if !original.is_file() {
        fs::write(original, record.to_string()).unwrap();
        std::process::exit(0);
    }
    let same: Value = serde_json::from_slice(&fs::read(original).unwrap()).unwrap();
    assert_eq!(same, record);
    fs::write(stage.with_extension("confirmed"), record.to_string()).unwrap();
    json!({"outcome":"alreadyRedeemed"})
}
