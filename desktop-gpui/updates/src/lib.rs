//! Native signed app updates for the GPUI desktop. The existing release metadata
//! and public signing key stay authoritative. This library never signs anything.
mod actor;
mod config;
mod install;
mod release;
mod transport;

pub use actor::Updates;
pub use config::{Mode, VERSION};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

pub const EVENT: &str = "studio-app-update";
const NOT_READY: &str = "No update is ready to install.";
const BUSY: &str = "Wait for running replies and screen jobs to finish, then restart to update.";
const INSTALL_FAILED: &str =
    "The update could not be installed. Try again, or download it from GitHub Releases.";
const INVALID_SIGNATURE: &str =
    "The downloaded update failed signature verification and was discarded.";
const INVALID_MANIFEST: &str = "The latest release information could not be read.";
const CHECK_FAILED: &str =
    "Could not reach GitHub to check for updates. Agent Studio will try again later.";
const DOWNLOAD_FAILED: &str =
    "The update download did not finish. Agent Studio will try again later.";
const TARGET_MISSING: &str = "The latest release has no update for this computer yet.";
const STOPPED: &str = "The app updater stopped.";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Unavailable,
    Idle,
    Checking,
    Current,
    Downloading,
    Ready,
    Installing,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub current_version: &'static str,
    pub phase: Phase,
    pub channel: Channel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub downloaded: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ahead: bool,
    pub replies_running: bool,
}

impl Status {
    fn initial(channel: Channel, reason: Option<&'static str>) -> Self {
        Self {
            current_version: VERSION,
            phase: if reason.is_some() {
                Phase::Unavailable
            } else {
                Phase::Idle
            },
            channel,
            version: None,
            notes: None,
            downloaded: None,
            total: None,
            checked_at: None,
            message: reason,
            ahead: false,
            replies_running: false,
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub enum Action {
    Status,
    Check,
    SetChannel(Channel),
    Install { relaunch: bool },
}

/// Called on the updater's own worker. Fail closed on a disconnected host. The
/// host must freeze admission before releasing parked processes, and resume
/// only if applying the package failed. On success the caller should quit.
pub trait Owner: Send + Sync + 'static {
    fn active(&self) -> Result<bool, String>;
    fn prepare(&self) -> Result<(), String>;
    fn resume(&self);
    fn changed(&self, status: Status);
}

pub type Reply = Result<Option<Status>, String>;

impl Updates {
    /// A process launching a CLI worker can check the build and execution mode
    /// before passing any environment variables. The worker must still own and
    /// validate the profile before it opens an updater.
    pub fn packaged(mode: Mode) -> bool {
        config::Config::packaged(mode)
    }
    /// Check all profile markers and release metadata without starting a worker,
    /// reading preferences or making network requests.
    pub fn eligible(root: &Path, mode: Mode) -> bool {
        config::Config::installed(root, mode).is_ok()
    }

    /// Start only after the native child has locked and marked its profile. The
    /// host's startup worker may call this. Never call it from a window callback.
    pub fn start(root: &Path, mode: Mode, owner: Arc<dyn Owner>) -> Self {
        match config::Config::installed(root, mode) {
            Ok(config) => Self::enabled(root, owner, config),
            Err(reason) => Self::disabled(reason),
        }
    }
}

#[cfg(test)]
mod tests;
