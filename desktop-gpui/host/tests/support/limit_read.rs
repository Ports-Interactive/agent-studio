//! Marker-scoped, two-login CLI fixture. The first answer from each account
//! reports free capacity, but only after the user has already changed plans.
//! A replacement query reports the actual exhausted period instead.
use serde_json::{json, Value};
use std::{
    env, fs, io,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) fn read() -> Option<Value> {
    let root = super::super::home().parent()?.to_owned();
    if !root.join(".studio-qa").is_file() {
        return None;
    }
    if let Some(reply) = picker(&root) {
        return Some(reply);
    }
    let dir = root.join("fixture-limit-switch");
    let request: Value = serde_json::from_slice(&fs::read(dir.join("active.json")).ok()?).ok()?;
    let current = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis();
    if current < u128::from(request["due"].as_u64()?) {
        return None;
    }
    let phase = match request["phase"].as_str()? {
        "switch" => "switch",
        "cancel" => "cancel",
        _ => return None,
    };
    let home = PathBuf::from(env::var_os("CODEX_HOME")?);
    let which = ["first", "second"].into_iter().find(|key| {
        request[*key]
            .as_str()
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .is_some_and(|id| home == root.join("profiles/codex").join(id.to_string()))
    })?;
    let signal = |kind: &str| dir.join(phase).join(format!("{which}-{kind}"));
    let original = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(signal("started"))
    {
        Ok(_) => true,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => false,
        Err(err) => panic!("Cannot mark synthetic limit query: {err}"),
    };
    if original {
        let start = Instant::now();
        while !signal("release").is_file() {
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "Limit test did not release this query"
            );
            std::thread::sleep(Duration::from_millis(15));
        }
        fs::write(signal("answered"), "20").unwrap();
    } else {
        fs::write(signal("replacement"), "100").unwrap();
    }
    Some(json!({"rateLimits":{"primary":{
       "windowDurationMins":300,"usedPercent":if original{20}else{100},
       "resetsAt":request["reset"].as_u64()?
    }}}))
}

// Only an explicitly staged secondary CLI can be delayed. The first reply
// omits the five-hour bucket after its pending bar has already been shown.
fn picker(root: &std::path::Path) -> Option<Value> {
    let id = fs::read_to_string(root.join(".fixture-picker-account")).ok()?;
    let account = uuid::Uuid::parse_str(&id).ok()?;
    let home = PathBuf::from(env::var_os("CODEX_HOME")?);
    if home != root.join("profiles/codex").join(account.to_string()) {
        return None;
    }
    let signal = root.join(".fixture-picker-release");
    if !signal.is_file() {
        fs::write(root.join(".fixture-picker-waiting"), "").unwrap();
        let start = Instant::now();
        while !signal.is_file() {
            assert!(
                start.elapsed() < Duration::from_secs(120),
                "Picker test did not release the secondary reading"
            );
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    let reset = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() + 86400;
    Some(json!({"rateLimits":{"primary":{
      "windowDurationMins":10080,"usedPercent":18,"resetsAt":reset
    }}}))
}
