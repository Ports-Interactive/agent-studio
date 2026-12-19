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

pub(super) fn unavailable() -> bool {
    target().is_some_and(|(stage, _)| stage.with_extension("refuse").is_file())
}

pub(super) fn limits() -> Option<Value> {
    let (stage, _) = target()?;
    let spent = stage.with_extension("redeemed").is_file();
    let changed = stage.with_extension("change").is_file();
    // Use the same reset instants on both sides of a turn and across
    // paired clients. The first period is near its end, the other spans
    // several days. A redemption starts fresh quota windows.
    let anchor: u64 = fs::read_to_string(stage.with_extension("anchor"))
        .ok()?
        .parse()
        .ok()?;
    let (used, week, five_reset, week_reset) = if stage.with_extension("exhausted").is_file() {
        (100, 24, anchor + 2520, anchor + 3 * 86_400)
    } else if spent {
        (20, 5, anchor + 18_000, anchor + 604_800)
    } else {
        (
            if changed { 95 } else { 91 },
            if changed { 24 } else { 19 },
            anchor + 2520,
            anchor + 3 * 86_400,
        )
    };
    Some(json!({"rateLimits":{
        "primary":{"windowDurationMins":300,"usedPercent":used,"resetsAt":five_reset},
        "secondary":{"windowDurationMins":10080,"usedPercent":week,"resetsAt":week_reset},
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

// Send both a foreign thread on the same turn and an old turn on the
// correct thread after the genuine reading. Neither can contribute tokens
// to what the host attributes to this parent response.
pub(super) fn unrelated(thread: &str, turn: &str) {
    assert!(target().is_some());
    let foreign = uuid::Uuid::new_v4().to_string();
    for (root, current, n) in [
        (foreign.as_str(), turn, 9000),
        (thread, foreign.as_str(), 10000),
    ] {
        let counts = json!({"inputTokens":n,"outputTokens":n,"totalTokens":n*2});
        super::super::send(json!({"method":"thread/tokenUsage/updated","params":{
            "threadId":root,"turnId":current,"tokenUsage":{"total":counts,"last":counts,"modelContextWindow":999999}
        }}));
    }
}
pub(super) fn thread_usage(thread: &str) -> Option<Value> {
    target()?;
    Some(json!({"threadUsage":{"threadId":thread,
        "estimatedUsageCreditsMicros":3125150,"estimatedUsageUsdMicros":125006}}))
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
