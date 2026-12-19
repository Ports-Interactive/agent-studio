//! Fault injection for the isolated helper executable only. No command,
//! argument, relay record or saved workspace can turn it on. A QA driver
//! must explicitly stage both the mode marker and each per-call trigger.
use super::{cli_directory, mode, plain, Mode, ROOT};
use std::{fs, path::Path, sync::OnceLock, time::Duration};

pub(super) fn handover_wait() {
    if let Some(dir) = cli_directory()
        .filter(|d| d.is_absolute() && plain(d, true) && plain(&d.join(".studio-recovery"), false))
    {
        let _ = fs::File::create_new(dir.join("waiting-for-retirement"));
    }
}

pub(crate) struct Fault {
    dir: &'static Path,
    command: &'static str,
}

pub(crate) fn fixture(command: &str) -> Option<Fault> {
    let dir = cli_directory()?;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    let enabled = ENABLED.get_or_init(|| {
        mode(ROOT.get().expect("initialized host")) == Some(Mode::Fixtures)
            && dir.is_absolute()
            && plain(dir, true)
            && plain(&dir.join(".studio-recovery"), false)
    });
    if !enabled {
        return None;
    }
    let command = [
        "native_window",
        "save_drafts",
        "save_workspace_patch",
        "open_workspace",
        "get_installation",
        "run_agent",
    ]
    .into_iter()
    .find(|name| *name == command)?;
    Some(Fault { dir, command })
}

impl Fault {
    fn take(&self, kind: &str) -> bool {
        let path = self.dir.join(format!("{}-{}", kind, self.command));
        plain(&path, false) && fs::remove_file(path).is_ok()
    }

    pub(crate) async fn before(&self) -> Result<(), String> {
        if self.command == "run_agent" {
            fs::File::create_new(self.dir.join(format!("turn-{}", uuid::Uuid::new_v4())))
                .map_err(|_| "Cannot record a fixture invocation")?;
        }
        let hold = self.dir.join(format!("hold-{}", self.command));
        if plain(&hold, false) {
            let _ = fs::File::create_new(self.dir.join(format!("held-{}", self.command)));
            while plain(&hold, false) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
        if self.take("fail") {
            return Err("Synthetic host failure".into());
        }
        if self.take("panic") {
            panic!("Synthetic host panic");
        }
        Ok(())
    }

    pub(crate) fn after(&self) {
        // Simulate loss of the acknowledgement *after* a real commit or
        // a completed fixture turn. Exit this disposable child alone.
        if self.take("lose") {
            std::process::exit(86);
        }
    }
}
