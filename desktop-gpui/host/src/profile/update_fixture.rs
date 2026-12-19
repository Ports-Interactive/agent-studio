// Included inside the generated cli_updates module. All non-release profiles
// stop before executable discovery, WSL, network checks or an update command.
// An explicitly marked synthetic profile can drive the real status stream,
// manual command, per-device preferences and check serialization.
use super::{record, snapshot, AppHandle, CliUpdates, Manager, Phase, Snapshot, Status};

pub(super) async fn check(app: &AppHandle, forced: bool) -> Snapshot {
    let Some(path) = crate::profile::cli_update_fixture().filter(|_| forced) else {
        return snapshot(app);
    };
    let updates = app.state::<CliUpdates>();
    let Ok(_checking) = updates.checking.try_lock() else {
        return snapshot(app);
    };
    let Ok(host) = crate::profiles::installation(app) else {
        return snapshot(app);
    };
    let scenario = tokio::fs::read_to_string(path).await.unwrap_or_default();
    for (id, outcome) in [
        ("claude", Phase::Current),
        (
            "codex",
            if scenario.trim() == "updated" {
                Phase::Updated
            } else {
                Phase::Failed
            },
        ),
        ("gemini", Phase::Managed),
    ] {
        record(app, Status::new(id, host.id.clone(), Phase::Checking));
        let mut status = Status::new(id, host.id.clone(), outcome);
        status.checked_at = Some(super::now());
        status.version = Some("1.0.0".into());
        match status.phase {
            Phase::Failed => status.message = Some("Test installer unavailable.".into()),
            Phase::Updated => {
                status.previous = status.version.replace("1.1.0".into());
            }
            Phase::Managed => status.message = Some("Managed by a package manager.".into()),
            _ => {}
        }
        record(app, status);
    }
    snapshot(app)
}
