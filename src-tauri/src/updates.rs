//! Signed application updates published on GitHub Releases. See docs/promises/updates.md.
//!
//! Release installations check in the background and keep a verified package in memory.
//! Installing replaces the running app, so it waits for an explicit restart or an idle
//! close and never interrupts a reply running on this computer. Each device follows a
//! channel of its own: Stable, GitHub's latest release, or Beta, the newest release with
//! pre-releases included.
use crate::interface::CoreExt;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{utils::config::BundleType, AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt};

const EVENT: &str = "studio-app-update";
const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
const SETTINGS_FILE: &str = "updates.json";
/// The configured feed reads GitHub's latest release, which is never a pre-release.
const STABLE_FEED: &str = "/releases/latest/download/";
/// The release whose `latest.json` the release workflow replaces with the newest release's,
/// beta or stable, at every publish (docs/promises/updates.md).
const BETA_FEED: &str = "/releases/download/beta-channel/";
const NOT_READY: &str = "No update is ready to install.";
const INSTALLING: &str = "Installing the update…";
const NO_BETA: &str = "This copy has no beta releases to follow.";
const REPLY_RUNNING: &str =
    "Wait for running replies and screen jobs to finish, then restart to update.";
const INSTALL_FAILED: &str =
    "The update could not be installed. Try again, or download it from GitHub Releases.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// This build cannot replace itself, such as a development or Linux package build.
    Unavailable,
    Idle,
    Checking,
    Current,
    Downloading,
    Ready,
    Installing,
    Failed,
}

/// Which releases this device installs, chosen in Settings and never synced.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// GitHub's latest release.
    #[default]
    Stable,
    /// The newest release, pre-releases included, from the beta feed.
    Beta,
}

/// This device's choices, kept in app data as `updates.json`.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    channel: Channel,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    current_version: String,
    phase: Phase,
    channel: Channel,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    downloaded: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checked_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'static str>,
    /// The channel's newest release is older than this copy, as after leaving Beta: the
    /// copy keeps its version until the channel passes it, since updates never go back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ahead: bool,
    /// Restarting now would interrupt a reply running on this computer.
    replies_running: bool,
}

/// A downloaded package whose signature and signed version were verified.
pub struct Package {
    update: Update,
    bytes: Vec<u8>,
}

struct Inner {
    status: Status,
    package: Option<Box<Package>>,
    /// Moves on with each change of channel, so a check or download begun for the channel
    /// before leaves the status alone.
    generation: u64,
}

pub struct Updates {
    inner: Mutex<Inner>,
    checking: tokio::sync::Mutex<()>,
    /// Ends a download begun for the channel before.
    stop: tokio::sync::Notify,
}

impl Updates {
    pub fn new(current_version: String) -> Self {
        let bundle = tauri::utils::platform::bundle_type();
        // A server's releases are installed by the service that runs it (docs/standards/vps.md).
        let availability = if crate::server::active() {
            Err("This server's releases are installed by its updater.")
        } else {
            availability(cfg!(debug_assertions), bundle)
        };
        Self::with(current_version, availability)
    }
    fn with(current_version: String, availability: Result<(), &'static str>) -> Self {
        let (phase, message) = match availability {
            Ok(()) => (Phase::Idle, None),
            Err(reason) => (Phase::Unavailable, Some(reason)),
        };
        Self {
            inner: Mutex::new(Inner {
                status: Status {
                    current_version,
                    phase,
                    channel: Channel::Stable,
                    version: None,
                    notes: None,
                    downloaded: None,
                    total: None,
                    checked_at: None,
                    message,
                    ahead: false,
                    replies_running: false,
                },
                package: None,
                generation: 0,
            }),
            checking: tokio::sync::Mutex::new(()),
            stop: tokio::sync::Notify::new(),
        }
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Only installed release packages can replace themselves. Linux distribution packages
/// need a package manager, and unbundled binaries have no installer to run.
fn availability(debug: bool, bundle: Option<BundleType>) -> Result<(), &'static str> {
    if debug {
        return Err("Updates are off in development builds.");
    }
    match bundle {
        Some(BundleType::Nsis | BundleType::Msi | BundleType::AppImage | BundleType::App) => Ok(()),
        Some(BundleType::Deb | BundleType::Rpm) => Err(
            "Linux packages update with a new download. Use the AppImage for automatic updates.",
        ),
        _ => Err("This copy was not installed from a release package, so it cannot update itself."),
    }
}

/// Installing is allowed only for a verified package while no local reply is running.
fn install_gate(phase: Phase, replies_running: bool) -> Result<(), &'static str> {
    if phase != Phase::Ready {
        Err(NOT_READY)
    } else if replies_running {
        Err(REPLY_RUNNING)
    } else {
        Ok(())
    }
}

fn check_error(error: &Error) -> &'static str {
    match error {
        Error::Reqwest(_) | Error::Network(_) | Error::Http(_) => {
            "Could not reach GitHub to check for updates. Agent Studio will try again later."
        }
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => {
            "The latest release has no update for this computer yet."
        }
        Error::ReleaseNotFound | Error::Serialization(_) | Error::Semver(_) => {
            "The latest release information could not be read."
        }
        _ => "Could not check for updates.",
    }
}

fn download_error(error: &Error) -> &'static str {
    match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => {
            "The downloaded update failed signature verification and was discarded."
        }
        Error::Reqwest(_) | Error::Network(_) | Error::Http(_) => {
            "The update download did not finish. Agent Studio will try again later."
        }
        _ => "The update could not be downloaded.",
    }
}

/// Release notes are shown as plain text, whole.
fn notes(body: &str) -> Option<String> {
    let text: String = body
        .trim()
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    let text = text.trim_end().to_string();
    (!text.is_empty()).then_some(text)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// The beta feed beside a stable feed on GitHub Releases, or on a server laid out like it.
fn beta_endpoint(stable: &str) -> Option<Url> {
    stable
        .contains(STABLE_FEED)
        .then(|| stable.replacen(STABLE_FEED, BETA_FEED, 1))
        .and_then(|feed| Url::parse(&feed).ok())
}

/// The beta feeds of the endpoints this build's configuration names; none where its feed is
/// not laid out like GitHub Releases, so such a build follows Stable alone.
fn beta_endpoints(app: &AppHandle) -> Vec<Url> {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|updater| updater.get("endpoints"))
        .and_then(|endpoints| endpoints.as_array())
        .into_iter()
        .flatten()
        .filter_map(|endpoint| endpoint.as_str().and_then(beta_endpoint))
        .collect()
}

/// The updater for a channel. It notes in `ahead` whether the channel's newest release is
/// older than this copy, while keeping the plugin's rule of installing only newer versions.
fn updater(app: &AppHandle, channel: Channel, ahead: Arc<Mutex<bool>>) -> Result<Updater, Error> {
    let mut builder = app
        .updater_builder()
        .version_comparator(move |current, release| {
            *ahead.lock().unwrap_or_else(PoisonError::into_inner) = release.version < current;
            release.version > current
        });
    if channel == Channel::Beta {
        builder = builder.endpoints(beta_endpoints(app))?;
    }
    builder.build()
}

/// The newer release a channel has for this copy, if any.
async fn newest(
    app: &AppHandle,
    channel: Channel,
    ahead: &Arc<Mutex<bool>>,
) -> Result<Option<Update>, Error> {
    updater(app, channel, ahead.clone())?.check().await
}

/// Whether a channel's newest release has no package for this system, as a beta made for Windows
/// alone has none for a Mac. Its copy goes on with Stable then, which it would otherwise miss for as
/// long as such betas are the newest.
fn goes_by_stable(channel: Channel, error: &Error) -> bool {
    channel == Channel::Beta
        && matches!(error, Error::TargetNotFound(_) | Error::TargetsNotFound(_))
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, &'static str> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "Cannot locate the update settings")?
        .join(SETTINGS_FILE))
}

fn parse_settings(bytes: &[u8]) -> Settings {
    if bytes.len() > 10_000 {
        return Settings::default();
    }
    serde_json::from_slice(bytes).unwrap_or_default()
}

async fn save_settings(app: &AppHandle, settings: Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    crate::panics::spawn_blocking(move || -> Result<(), String> {
        let root = path.parent().ok_or("Cannot locate the update settings")?;
        std::fs::create_dir_all(root).map_err(|_| "Cannot save the update settings")?;
        let mut file =
            tempfile::NamedTempFile::new_in(root).map_err(|_| "Cannot save the update settings")?;
        file.write_all(
            &serde_json::to_vec(&settings).map_err(|_| "Cannot encode the update settings")?,
        )
        .map_err(|_| "Cannot save the update settings")?;
        file.as_file()
            .sync_all()
            .map_err(|_| "Cannot save the update settings")?;
        file.persist(path)
            .map_err(|_| "Cannot finish saving the update settings")?;
        Ok(())
    })
    .await
    .map_err(|_| "Cannot save the update settings")?
}

/// Whether replies, or jobs screens started, run on this computer: an update waits for both.
fn replies_running(app: &AppHandle) -> bool {
    app.core()
        .state::<crate::runner::Runs>()
        .0
        .lock()
        .map(|runs| !runs.is_empty())
        .unwrap_or(true)
        || app
            .core()
            .state::<std::sync::Arc<crate::screens::Screens>>()
            .jobs
            .running()
            > 0
}

fn snapshot(app: &AppHandle) -> Status {
    let replies_running = replies_running(app);
    let mut status = app.state::<Updates>().lock().status.clone();
    status.replies_running = replies_running;
    status
}

fn set(app: &AppHandle, change: impl FnOnce(&mut Inner)) {
    change(&mut app.state::<Updates>().lock());
    let _ = app.emit(EVENT, snapshot(app));
}

/// Changes the status only while the channel it was begun for is still chosen.
fn set_for(app: &AppHandle, generation: u64, change: impl FnOnce(&mut Inner)) {
    set(app, |inner| {
        if inner.generation == generation {
            change(inner);
        }
    });
}

/// Reads this device's channel, then checks once shortly after startup and periodically,
/// retrying sooner after a failure. Runs before the window opens, so its first status
/// already names the channel.
pub fn start(app: &AppHandle) {
    let mut channel = settings_path(app)
        .ok()
        .and_then(|path| std::fs::read(path).ok())
        .map(|bytes| parse_settings(&bytes).channel)
        .unwrap_or_default();
    // A build whose feed has no beta counterpart, such as a QA build, follows its own feed.
    if channel == Channel::Beta && beta_endpoints(app).is_empty() {
        channel = Channel::Stable;
    }
    app.state::<Updates>().lock().status.channel = channel;
    if app.state::<Updates>().lock().status.phase == Phase::Unavailable {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let status = check(&app).await;
            let wait = if status.phase == Phase::Failed {
                RETRY_AFTER
            } else {
                CHECK_EVERY
            };
            tokio::time::sleep(wait).await;
        }
    });
}

async fn check(app: &AppHandle) -> Status {
    let updates = app.state::<Updates>();
    // A manual check during a background check reports the one already running.
    let Ok(_checking) = updates.checking.try_lock() else {
        return snapshot(app);
    };
    check_now(app).await
}

/// Checks the chosen channel; the caller holds `checking`.
async fn check_now(app: &AppHandle) -> Status {
    let (channel, generation) = {
        let updates = app.state::<Updates>();
        let mut inner = updates.lock();
        if matches!(
            inner.status.phase,
            Phase::Unavailable | Phase::Ready | Phase::Installing
        ) {
            drop(inner);
            return snapshot(app);
        }
        inner.status.phase = Phase::Checking;
        inner.status.message = None;
        (inner.status.channel, inner.generation)
    };
    let _ = app.emit(EVENT, snapshot(app));
    let ahead = Arc::new(Mutex::new(false));
    let found = match newest(app, channel, &ahead).await {
        Err(error) if goes_by_stable(channel, &error) => newest(app, Channel::Stable, &ahead).await,
        found => found,
    };
    let checked_at = Some(now());
    match found {
        Ok(Some(update)) => download(app, update, checked_at, generation).await,
        Ok(None) => {
            let ahead = *ahead.lock().unwrap_or_else(PoisonError::into_inner);
            set_for(app, generation, |inner| {
                let status = &mut inner.status;
                status.phase = Phase::Current;
                status.version = None;
                status.notes = None;
                status.downloaded = None;
                status.total = None;
                status.checked_at = checked_at;
                status.ahead = ahead;
            });
        }
        Err(error) => set_for(app, generation, |inner| {
            inner.status.phase = Phase::Failed;
            inner.status.message = Some(check_error(&error));
        }),
    }
    snapshot(app)
}

async fn download(app: &AppHandle, update: Update, checked_at: Option<u64>, generation: u64) {
    let updates = app.state::<Updates>();
    // Registered before the channel is looked at, so a change from here on ends the download.
    let stopped = updates.stop.notified();
    tokio::pin!(stopped);
    if updates.lock().generation != generation {
        return;
    }
    let version = update.version.clone();
    let notes = update.body.as_deref().and_then(notes);
    set_for(app, generation, |inner| {
        let status = &mut inner.status;
        status.phase = Phase::Downloading;
        status.version = Some(version);
        status.notes = notes;
        status.downloaded = Some(0);
        status.total = None;
        status.checked_at = checked_at;
        status.ahead = false;
    });
    let mut received = 0u64;
    let mut reported = Instant::now();
    // The plugin verifies the signature and signed version before returning the bytes.
    let downloading = update.download(
        |chunk, total| {
            received = received.saturating_add(chunk as u64);
            if reported.elapsed() >= PROGRESS_EVERY {
                reported = Instant::now();
                set_for(app, generation, |inner| {
                    inner.status.downloaded = Some(received);
                    inner.status.total = total;
                });
            }
        },
        || {},
    );
    let result = tokio::select! {
        result = downloading => result,
        // Another channel was chosen; its own check follows.
        () = &mut stopped => return,
    };
    match result {
        Ok(bytes) => set_for(app, generation, |inner| {
            let size = Some(bytes.len() as u64);
            inner.status.phase = Phase::Ready;
            inner.status.downloaded = size;
            inner.status.total = size;
            inner.package = Some(Box::new(Package { update, bytes }));
        }),
        Err(error) => set_for(app, generation, |inner| {
            inner.status.phase = Phase::Failed;
            inner.status.message = Some(download_error(&error));
            inner.status.downloaded = None;
            inner.status.total = None;
        }),
    }
}

/// Launch the verified installer. Windows ends this process inside `install`; other
/// platforms replace the app in place, then relaunch or leave the caller to exit.
fn apply(app: &AppHandle, package: Box<Package>, relaunch: bool) -> Result<(), Box<Package>> {
    // Let an in-flight atomic workspace save finish before the installer ends this process.
    drop(app.core().state::<crate::Storage>().0.lock());
    let Package { update, bytes } = *package;
    let update = update.restart_after_install(relaunch);
    match update.install(&bytes) {
        Ok(()) => {
            if relaunch {
                app.restart();
            }
            Ok(())
        }
        Err(_) => Err(Box::new(Package { update, bytes })),
    }
}

/// Whether Restart to update is already stopping work before its installer runs.
pub fn installing(app: &AppHandle) -> bool {
    app.state::<Updates>().lock().status.phase == Phase::Installing
}

/// Take a ready update to install while an idle app closes. Closing during a reply keeps
/// the ordinary close; the next launch downloads the update again.
pub fn take_for_close(app: &AppHandle) -> Option<Box<Package>> {
    let running = replies_running(app);
    let updates = app.state::<Updates>();
    let mut inner = updates.lock();
    install_gate(inner.status.phase, running).ok()?;
    let package = inner.package.take()?;
    inner.status.phase = Phase::Installing;
    Some(package)
}

/// Install during close without relaunching. Returns whether the app should exit; a
/// failure discards the package so the window can close normally.
pub fn install_on_close(app: &AppHandle, package: Box<Package>) -> bool {
    if apply(app, package, false).is_ok() {
        return true;
    }
    set(app, |inner| {
        inner.status.phase = Phase::Failed;
        inner.status.message = Some(INSTALL_FAILED);
        inner.status.downloaded = None;
        inner.status.total = None;
    });
    false
}

/// Moves to another channel: what was found or downloaded for the one before is dropped,
/// so Restart to update never installs it, and the new channel is checked at once.
fn switch_channel(inner: &mut Inner, channel: Channel) {
    inner.generation += 1;
    inner.package = None;
    let status = &mut inner.status;
    status.channel = channel;
    status.phase = Phase::Idle;
    status.version = None;
    status.notes = None;
    status.downloaded = None;
    status.total = None;
    status.message = None;
    status.ahead = false;
}

#[tauri::command]
pub async fn app_update_status(app: AppHandle) -> Result<Status, String> {
    crate::panics::caught(async move { Ok(snapshot(&app)) }).await
}

#[tauri::command]
pub async fn check_app_update(app: AppHandle) -> Result<Status, String> {
    crate::panics::caught(async move { Ok(check(&app).await) }).await
}

#[tauri::command]
pub async fn set_app_update_channel(app: AppHandle, channel: Channel) -> Result<Status, String> {
    crate::panics::caught(async move {
        {
            let updates = app.state::<Updates>();
            let inner = updates.lock();
            if inner.status.channel == channel {
                drop(inner);
                return Ok(snapshot(&app));
            }
            match inner.status.phase {
                Phase::Unavailable => {
                    return Err(inner.status.message.unwrap_or(NOT_READY).to_string())
                }
                Phase::Installing => return Err(INSTALLING.into()),
                _ => {}
            }
        }
        if channel == Channel::Beta && beta_endpoints(&app).is_empty() {
            return Err(NO_BETA.into());
        }
        save_settings(&app, Settings { channel }).await?;
        let updates = app.state::<Updates>();
        {
            let mut inner = updates.lock();
            // Restart to update began meanwhile: it installs what it took, and the next start
            // follows the channel saved.
            if inner.status.phase == Phase::Installing {
                inner.status.channel = channel;
                drop(inner);
                return Ok(snapshot(&app));
            }
            switch_channel(&mut inner, channel);
        }
        updates.stop.notify_waiters();
        let _ = app.emit(EVENT, snapshot(&app));
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let updates = handle.state::<Updates>();
            // Waits for a check of the channel before to end, then checks this one.
            let _checking = updates.checking.lock().await;
            check_now(&handle).await;
        });
        Ok(snapshot(&app))
    })
    .await
}

#[tauri::command]
pub async fn install_app_update(app: AppHandle) -> Result<(), String> {
    crate::panics::caught(async move {
        let running = replies_running(&app);
        let package = {
            let updates = app.state::<Updates>();
            let mut inner = updates.lock();
            install_gate(inner.status.phase, running)?;
            let package = inner.package.take().ok_or(NOT_READY)?;
            inner.status.phase = Phase::Installing;
            inner.status.message = None;
            package
        };
        let _ = app.emit(EVENT, snapshot(&app));
        // The window's last minutes, as for any quit (window_health.rs).
        crate::watchdog::keep_minutes(&app, crate::window_health::Reason::Update);
        // Nothing the app sends by itself begins meanwhile, and what is due goes if it stays.
        let _paused = crate::sends::pause(app.core());
        let _stopping = crate::cut_off::stopping(app.core(), crate::cut_off::By::Quit);
        crate::release_owned_work(app.core()).await;
        // A reply may have started while background work stopped; keep the update for later.
        if replies_running(&app) {
            set(&app, |inner| {
                inner.status.phase = Phase::Ready;
                inner.package = Some(package);
            });
            return Err(REPLY_RUNNING.into());
        }
        apply(&app, package, true).map_err(|package| {
            set(&app, |inner| {
                inner.status.phase = Phase::Ready;
                inner.status.message = Some(INSTALL_FAILED);
                inner.package = Some(package);
            });
            INSTALL_FAILED.to_string()
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_release_packages_update_themselves() {
        for bundle in [
            BundleType::Nsis,
            BundleType::Msi,
            BundleType::AppImage,
            BundleType::App,
        ] {
            assert!(availability(false, Some(bundle.clone())).is_ok());
            assert!(availability(true, Some(bundle)).is_err());
        }
        for bundle in [Some(BundleType::Deb), Some(BundleType::Rpm)] {
            assert!(availability(false, bundle)
                .unwrap_err()
                .contains("AppImage"));
        }
        assert!(availability(false, None).is_err());
        let updates = Updates::with("1.2.3".into(), availability(true, None));
        let status = updates.lock().status.clone();
        assert_eq!(status.phase, Phase::Unavailable);
        assert!(status.message.is_some());
        let updates = Updates::with("1.2.3".into(), Ok(()));
        assert_eq!(updates.lock().status.phase, Phase::Idle);
    }

    #[test]
    fn installing_requires_a_ready_package_and_no_running_reply() {
        assert!(install_gate(Phase::Ready, false).is_ok());
        assert_eq!(install_gate(Phase::Ready, true), Err(REPLY_RUNNING));
        for phase in [
            Phase::Unavailable,
            Phase::Idle,
            Phase::Checking,
            Phase::Current,
            Phase::Downloading,
            Phase::Installing,
            Phase::Failed,
        ] {
            assert_eq!(install_gate(phase, false), Err(NOT_READY));
        }
    }

    #[test]
    fn failures_map_to_bounded_messages_without_raw_details() {
        let network = Error::Network("secret://internal detail".into());
        assert!(check_error(&network).contains("Could not reach GitHub"));
        assert!(download_error(&network).contains("did not finish"));
        assert!(check_error(&Error::TargetNotFound("linux-x86_64".into())).contains("no update"));
        assert!(check_error(&Error::ReleaseNotFound).contains("could not be read"));
        for error in [
            Error::MissingSignedVersion,
            Error::SignedVersionMismatch {
                signed: "0.1.0".into(),
                announced: "9.9.9".into(),
            },
        ] {
            assert!(download_error(&error).contains("signature verification"));
        }
        assert_eq!(
            check_error(&Error::InsecureTransportProtocol),
            "Could not check for updates."
        );
    }

    #[test]
    fn a_beta_without_a_package_for_this_system_leaves_its_copy_with_stable() {
        let targets = || Error::TargetsNotFound(vec!["darwin-aarch64-app".into()]);
        assert!(goes_by_stable(Channel::Beta, &targets()));
        assert!(goes_by_stable(
            Channel::Beta,
            &Error::TargetNotFound("darwin-aarch64".into())
        ));
        // Stable has nowhere else to look, and what failed otherwise is tried again later.
        assert!(!goes_by_stable(Channel::Stable, &targets()));
        let network = Error::Network("offline".into());
        assert!(!goes_by_stable(Channel::Beta, &network));
    }

    #[test]
    fn release_notes_are_plain_whole_text() {
        assert_eq!(notes(" \n\t "), None);
        assert_eq!(
            notes("- Fix\tsync\r\n- Add updates\u{7}\n").as_deref(),
            Some("- Fix sync\n- Add updates")
        );
        let long = notes(&"é".repeat(10_000)).unwrap();
        assert_eq!(long.chars().count(), 10_000);
    }

    #[test]
    fn status_serializes_camel_case_without_empty_fields() {
        let updates = Updates::with("1.2.3".into(), Ok(()));
        let mut status = updates.lock().status.clone();
        status.phase = Phase::Downloading;
        status.version = Some("1.3.0".into());
        status.downloaded = Some(10);
        status.checked_at = Some(5);
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "currentVersion": "1.2.3",
                "phase": "downloading",
                "channel": "stable",
                "version": "1.3.0",
                "downloaded": 10,
                "checkedAt": 5,
                "repliesRunning": false,
            })
        );
        status.phase = Phase::Current;
        status.channel = Channel::Beta;
        status.ahead = true;
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["channel"], "beta");
        assert_eq!(value["ahead"], true);
    }

    #[test]
    fn the_beta_feed_sits_beside_the_stable_one() {
        let config: serde_json::Value = serde_json::from_slice(
            &std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let stable = config["plugins"]["updater"]["endpoints"][0]
            .as_str()
            .unwrap();
        assert_eq!(
            beta_endpoint(stable).unwrap().as_str(),
            "https://github.com/Ports-Interactive/agent-studio/releases/download/beta-channel/latest.json"
        );
        // A QA server laid out like GitHub Releases has a beta feed too; any other has none.
        assert_eq!(
            beta_endpoint("http://127.0.0.1:1471/releases/latest/download/latest.json")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:1471/releases/download/beta-channel/latest.json"
        );
        assert_eq!(beta_endpoint("http://127.0.0.1:1471/latest.json"), None);
    }

    #[test]
    fn the_channel_is_stable_unless_this_device_chose_beta() {
        assert_eq!(parse_settings(b"").channel, Channel::Stable);
        assert_eq!(parse_settings(b"{}").channel, Channel::Stable);
        assert_eq!(
            parse_settings(br#"{"channel":"beta"}"#).channel,
            Channel::Beta
        );
        assert_eq!(
            parse_settings(br#"{"channel":"nightly"}"#).channel,
            Channel::Stable
        );
        let large = format!(r#"{{"channel":"beta","pad":"{}"}}"#, "x".repeat(10_000));
        assert_eq!(parse_settings(large.as_bytes()).channel, Channel::Stable);
        assert_eq!(
            serde_json::to_string(&Settings {
                channel: Channel::Beta
            })
            .unwrap(),
            r#"{"channel":"beta"}"#
        );
    }

    #[test]
    fn switching_channel_drops_what_the_channel_before_found() {
        let updates = Updates::with("1.2.3".into(), Ok(()));
        let mut inner = updates.lock();
        inner.status.phase = Phase::Downloading;
        inner.status.version = Some("1.3.0".into());
        inner.status.downloaded = Some(10);
        inner.status.total = Some(100);
        inner.status.message = Some(NOT_READY);
        inner.status.ahead = true;
        switch_channel(&mut inner, Channel::Beta);
        assert_eq!(inner.generation, 1);
        assert!(inner.package.is_none());
        let status = &inner.status;
        assert_eq!(status.channel, Channel::Beta);
        assert_eq!(status.phase, Phase::Idle);
        assert_eq!(status.version, None);
        assert_eq!(status.downloaded, None);
        assert_eq!(status.total, None);
        assert_eq!(status.message, None);
        assert!(!status.ahead);
    }
}
