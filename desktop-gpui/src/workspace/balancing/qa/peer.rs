//! Private QA Codex fixture extension. Reads deterministic percentages only
//! from a freshly prepared, marked test profile. Has no product imports.
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf, time::SystemTime};

pub(super) fn limits() -> Option<Value> {
    let program = env::current_exe().ok()?;
    let directory = program.parent()?;
    if directory.file_name()?.to_str()? != "cli" {
        return None;
    }
    let profile = directory.parent()?.join("profile").canonicalize().ok()?;
    if !profile.join(".studio-qa").is_file() {
        return None;
    }
    let config = PathBuf::from(env::var_os("CODEX_HOME")?)
        .canonicalize()
        .ok()?;
    if !config.starts_with(profile.join("profiles").join("codex")) {
        return None;
    }
    let account = config.file_name()?.to_str()?;
    let data: Value =
        serde_json::from_slice(&fs::read(profile.join(".balance-qa.json")).ok()?).ok()?;
    let rates = data.get(account)?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(json!({"rateLimits":{
        "primary":{"windowDurationMins":300,"usedPercent":rates[0].as_u64()?,"resetsAt":now+9000},
        "secondary":{"windowDurationMins":10080,"usedPercent":rates[1].as_u64()?,"resetsAt":now+432000}
    }}))
}
