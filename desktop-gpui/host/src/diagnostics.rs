//! Window and service diagnostics are local to the marked profile. Use
//! anonymous file locations for GPUI panics. Do not include the message,
//! which can contain user input, paths, credentials or document contents.
use crate::{memory, profile, watchdog, AppHandle, Manager};
use serde_json::{json, Value};
use std::{panic, path::Path, sync::Once};

fn report(root: &Path, kind: &str, at: u64, mut details: Value) {
    let Some(folder) = profile::diagnostics(root) else {
        return;
    };
    let pid = std::process::id();
    details["kind"] = json!(kind);
    details["detectedAt"] = json!(watchdog::rfc3339(at));
    details["processId"] = json!(pid);
    details["version"] = json!(env!("CARGO_PKG_VERSION"));
    // The renderer and its child can both recover in one millisecond.
    // Keep the timestamp prefix used by the watchdog's shared retention.
    let stamp = format!("{}-{}-{}", watchdog::stamp(at), pid, uuid::Uuid::new_v4());
    let _ = watchdog::save(&folder, &stamp, kind, &details);
}

fn window_panic(root: &Path, file: &str, line: u32) {
    let location = crate::source_file(file);
    report(
        root,
        "panic",
        watchdog::now_ms(),
        json!({
            "thread":"window",
            "panic":format!("Window panic ({location}:{line})"),
        }),
    );
}

pub(crate) fn install(root: &Path) {
    static INSTALL: Once = Once::new();
    // run_helper installs the existing command/turn hook in the child.
    if profile::scoped() {
        return;
    }
    INSTALL.call_once(|| {
        let root = root.to_path_buf();
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |incident| {
            let (file, line) = incident
                .location()
                .map_or(("unknown", 0), |at| (at.file(), at.line()));
            window_panic(&root, file, line);
            previous(incident);
        }));
    });
}

fn memory_wait(root: &Path, visible: bool, waits: memory::WaitReport) {
    report(
        root,
        "memoryWait",
        watchdog::now_ms(),
        json!({
            "visible":visible,"afterMs":waits.longest_ms,
            "memory":{
                "waits":waits.waits,
                "refused":waits.refused,
                "largestBytes":waits.largest_bytes,
                "committedBytes":waits.commit.committed,
                "commitLimitBytes":waits.commit.limit,
            }
        }),
    );
}

pub(crate) fn window_memory(root: &Path, visible: bool) {
    if let Some(waits) = memory::take_waits() {
        memory_wait(root, visible, waits);
    }
}
pub(crate) fn host_memory(app: &AppHandle, visible: bool) {
    if let Some(waits) = memory::take_waits() {
        if let Ok(root) = app.path().app_local_data_dir() {
            crate::panics::spawn_blocking(move || memory_wait(&root, visible, waits));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_are_reported_only_in_an_established_profile() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let report = || {
            memory_wait(
                root,
                true,
                memory::WaitReport {
                    waits: 2,
                    refused: 1,
                    longest_ms: 200,
                    largest_bytes: 8192,
                    commit: memory::Commit {
                        committed: 60000,
                        limit: 65536,
                    },
                },
            )
        };
        report();
        assert!(!root.join("diagnostics").exists());
        profile::prepare(root).unwrap();
        report();
        assert!(!root.join("diagnostics").exists());
        let qa = root.join(".studio-qa");
        std::fs::File::create_new(&qa).unwrap();
        report();
        let directory = root.join("diagnostics");
        let first = std::fs::read_dir(&directory)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let data: Value = serde_json::from_slice(&std::fs::read(first.path()).unwrap()).unwrap();
        assert_eq!(data["kind"], "memoryWait");
        assert_eq!(data["visible"], true);
        assert_eq!(data["afterMs"], 200);
        assert_eq!(
            data["memory"],
            json!({"waits":2,"refused":1,"largestBytes":8192,"committedBytes":60000,"commitLimitBytes":65536})
        );
        std::fs::File::create_new(root.join(".studio-native")).unwrap();
        report();
        assert_eq!(std::fs::read_dir(directory).unwrap().count(), 1);
    }
}
