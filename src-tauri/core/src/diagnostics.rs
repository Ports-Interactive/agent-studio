//! The reports this computer keeps in app data `diagnostics/`, which never leave it: the desktop
//! window's watchdog's (src-tauri/src/watchdog.rs) and a panic's (panics.rs). See
//! docs/standards/diagnostics.md.
use serde::Serialize;
use std::{path::Path, time::Duration};

/// The folder of app data that holds them.
pub const FOLDER: &str = "diagnostics";
/// How many reports it keeps, the newest.
const KEEP_REPORTS: usize = 30;
/// How the name of a record of the window's last minutes ends: such records are kept apart from
/// the reports (src-tauri/src/window_health.rs).
pub const RECORD: &str = "-windowMinutes.json";

/// Writes a report of `kind` as `<stamp>-<kind>.json` in `folder`, keeping the newest reports:
/// the watchdog's, and a panic's (panics.rs).
pub fn save(folder: &Path, stamp: &str, kind: &str, report: &impl Serialize) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|_| "Cannot create the diagnostics folder")?;
    let bytes = serde_json::to_vec_pretty(report).map_err(|_| "Cannot encode the report")?;
    std::fs::write(folder.join(format!("{stamp}-{kind}.json")), bytes)
        .map_err(|_| "Cannot write the report")?;
    prune(folder, KEEP_REPORTS, is_report);
    Ok(())
}

pub fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(millis)
        .unwrap_or(0)
}

pub fn rfc3339(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}

/// A file name prefix that sorts by time.
pub fn stamp(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|at| at.format("%Y-%m-%dT%H-%M-%S-%3fZ").to_string())
        .unwrap_or_else(|| "unknown".into())
}

/// A report's file, rather than a dump or a record of the window's last minutes, which are kept
/// apart.
pub fn is_report(name: &str) -> bool {
    name.ends_with(".json") && !name.ends_with(RECORD)
}

/// Keeps the newest `keep` files of a kind. Each name starts with its time, so names sort by it.
pub fn prune(folder: &Path, keep: usize, kind: impl Fn(&str) -> bool) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut names: Vec<_> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| kind(name))
        .collect();
    names.sort();
    let extra = names.len().saturating_sub(keep);
    for name in &names[..extra] {
        let _ = std::fs::remove_file(folder.join(name));
    }
}
