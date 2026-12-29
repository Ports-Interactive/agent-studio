//! Signed updates of the app, from the releases 1.x follows (docs/promises/updates.md): the same
//! feeds on GitHub Releases, Stable or Beta as this device chose (app data `updates.json`), the
//! same key and the same installers, so 1.x updates itself to 2.0 and 2.0 to what follows it.
//!
//! An installed release checks in the background and keeps a verified package in memory. Installing
//! replaces the running app, so it waits for an explicit restart or an idle close, and never
//! interrupts a reply running on this computer. The work runs on the core's runtime, and the window
//! hears each change of the status.
mod bundle;
mod install;
mod release;

use crate::identity;
use agent_studio_core::{App as Core, Storage, panics, runner::Runs, runtime, screens::Screens};
use bundle::Bundle;
use release::Release;
use reqwest::header::{ACCEPT, HeaderValue};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use url::Url;

const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// A server that says nothing for this long has gone.
const SILENCE: Duration = Duration::from_secs(60);
const FILE: &str = "updates.json";
/// The configured feed reads GitHub's latest release, which is never a pre-release.
const STABLE_FEED: &str = "/releases/latest/download/";
/// The release whose `latest.json` the release workflow replaces with the newest release's, beta
/// or stable, at every publish.
const BETA_FEED: &str = "/releases/download/beta-channel/";
const NOT_READY: &str = "No update is ready to install.";
const INSTALLING: &str = "Installing the update…";
const NO_BETA: &str = "This copy has no beta releases to follow.";
const REPLY_RUNNING: &str =
    "Wait for running replies and screen jobs to finish, then restart to update.";
const INSTALL_FAILED: &str =
    "The update could not be installed. Try again, or download it from GitHub Releases.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// This build cannot replace itself, such as a development build.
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

/// This device's choices, kept in app data as 1.x keeps them.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Settings {
    channel: Channel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub channel: Channel,
    /// The release found, once there is one newer than this copy.
    pub version: Option<Version>,
    pub notes: Option<String>,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    /// When it last checked, in milliseconds since 1970.
    pub checked_at: Option<u64>,
    pub message: Option<&'static str>,
    /// The channel's newest release is older than this copy, as after leaving Beta: the copy
    /// keeps its version until the channel passes it, since updates never go back.
    pub ahead: bool,
}

/// A downloaded package whose signature and signed version were verified.
pub struct Package {
    version: Version,
    bytes: Vec<u8>,
}

struct Inner {
    status: Status,
    package: Option<Box<Package>>,
    /// Moves on with each change of channel, so a check or download begun for the channel before
    /// leaves the status alone.
    generation: u64,
}

/// Where releases are described, and who signs them.
struct Feed {
    current: Version,
    /// What this copy is replaced with, or why nothing can.
    bundle: Result<Bundle, &'static str>,
    stable: Vec<Url>,
    key: &'static str,
}

/// The app's updates. Cloned freely, each the same.
#[derive(Clone)]
pub struct Updates(Arc<Shared>);

struct Shared {
    core: Core,
    feed: Feed,
    inner: Mutex<Inner>,
    checking: tokio::sync::Mutex<()>,
    /// Ends a download begun for the channel before.
    stop: tokio::sync::Notify,
    /// Hears each change of the status.
    changed: Box<dyn Fn(Status) + Send + Sync>,
}

/// Only installed release packages can replace themselves. Linux distribution packages need a
/// package manager, and a build run as it is has no installer.
fn available(debug: bool, bundle: Option<Bundle>) -> Result<Bundle, &'static str> {
    if debug {
        return Err("Updates are off in development builds.");
    }
    match bundle {
        Some(Bundle::Linux) => Err("Linux packages update with a new download."),
        Some(bundle) => Ok(bundle),
        None => {
            Err("This copy was not installed from a release package, so it cannot update itself.")
        }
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

/// What a check or a download fails with.
#[derive(Debug)]
enum Failure {
    /// The connection, or a server that answered with an error.
    Network,
    /// The feed answered something else than a release.
    Unreadable,
    /// The release has nothing for this copy.
    NoPackage,
    /// The package is not the one it was signed as.
    Untrusted,
}

impl From<reqwest::Error> for Failure {
    fn from(_: reqwest::Error) -> Self {
        Self::Network
    }
}

impl Failure {
    fn of_check(&self) -> &'static str {
        match self {
            Self::Network => {
                "Could not reach GitHub to check for updates. Agent Studio will try again later."
            }
            Self::NoPackage => "The latest release has no update for this computer yet.",
            Self::Unreadable => "The latest release information could not be read.",
            Self::Untrusted => "Could not check for updates.",
        }
    }

    fn of_download(&self) -> &'static str {
        match self {
            Self::Untrusted => {
                "The downloaded update failed signature verification and was discarded."
            }
            Self::Network => {
                "The update download did not finish. Agent Studio will try again later."
            }
            _ => "The update could not be downloaded.",
        }
    }
}

/// Release notes are shown as plain text, whole.
fn plain(notes: &str) -> Option<String> {
    let text: String = notes
        .trim()
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    let text = text.trim_end();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The beta feed beside a stable feed on GitHub Releases, or on a server laid out like it.
fn beta(stable: &Url) -> Option<Url> {
    let stable = stable.as_str();
    stable
        .contains(STABLE_FEED)
        .then(|| stable.replacen(STABLE_FEED, BETA_FEED, 1))
        .and_then(|feed| feed.parse().ok())
}

impl Feed {
    fn of_this_copy() -> Self {
        Self {
            current: identity::VERSION.parse().expect("Cargo's own version"),
            bundle: available(cfg!(debug_assertions), bundle::kind()),
            stable: identity::UPDATER_ENDPOINTS
                .split(' ')
                .filter_map(|endpoint| endpoint.parse().ok())
                .collect(),
            key: identity::UPDATER_KEY,
        }
    }

    /// Where a channel's newest release is described. None for Beta where the feed is not laid out
    /// like GitHub Releases, so such a build follows Stable alone.
    fn endpoints(&self, channel: Channel) -> Vec<Url> {
        match channel {
            Channel::Stable => self.stable.clone(),
            Channel::Beta => self.stable.iter().filter_map(beta).collect(),
        }
    }
}

fn client() -> Result<reqwest::Client, Failure> {
    let client = reqwest::Client::builder()
        .user_agent("agent-studio-updater")
        .connect_timeout(SILENCE)
        .read_timeout(SILENCE);
    Ok(client.build()?)
}

/// The newest release the first endpoint that answers describes.
async fn newest(endpoints: &[Url]) -> Result<Release, Failure> {
    let client = client()?;
    let mut failure = Failure::Network;
    for endpoint in endpoints {
        let asked = client
            .get(endpoint.clone())
            .header(ACCEPT, HeaderValue::from_static("application/json"));
        match asked
            .send()
            .await
            .and_then(|answer| answer.error_for_status())
        {
            Ok(answer) => match serde_json::from_slice(&answer.bytes().await?) {
                Ok(release) => return Ok(release),
                Err(_) => failure = Failure::Unreadable,
            },
            Err(error) => failure = error.into(),
        }
    }
    Err(failure)
}

fn read(folder: &Path) -> Settings {
    std::fs::read(folder.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(folder: &Path, settings: Settings) -> Result<(), String> {
    const UNSAVED: &str = "Cannot save the update settings";
    let bytes = serde_json::to_vec(&settings).map_err(|_| UNSAVED)?;
    std::fs::create_dir_all(folder).map_err(|_| UNSAVED)?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|_| UNSAVED)?;
    file.write_all(&bytes).map_err(|_| UNSAVED)?;
    file.as_file().sync_all().map_err(|_| UNSAVED)?;
    file.persist(folder.join(FILE)).map_err(|_| UNSAVED)?;
    Ok(())
}

impl Updates {
    /// This copy's updates, with the channel this device chose. `changed` hears each change of
    /// their status, on any thread.
    pub fn new(core: &Core, changed: impl Fn(Status) + Send + Sync + 'static) -> Self {
        Self::with(core, Feed::of_this_copy(), changed)
    }

    fn with(core: &Core, feed: Feed, changed: impl Fn(Status) + Send + Sync + 'static) -> Self {
        let folder = core.path().app_local_data_dir().ok();
        let mut channel = folder.as_deref().map(read).unwrap_or_default().channel;
        // A build whose feed has no beta counterpart, such as a QA build, follows its own feed.
        if feed.endpoints(channel).is_empty() {
            channel = Channel::Stable;
        }
        let (phase, message) = match feed.bundle {
            Ok(_) => (Phase::Idle, None),
            Err(reason) => (Phase::Unavailable, Some(reason)),
        };
        let status = Status {
            phase,
            message,
            ..Status::nothing(channel)
        };
        Self(Arc::new(Shared {
            core: core.clone(),
            feed,
            inner: Mutex::new(Inner {
                status,
                package: None,
                generation: 0,
            }),
            checking: tokio::sync::Mutex::new(()),
            stop: tokio::sync::Notify::new(),
            changed: Box::new(changed),
        }))
    }

    /// Checks once shortly after startup and then periodically, sooner after a failure.
    pub fn start(&self) {
        if self.status().phase == Phase::Unavailable {
            return;
        }
        let updates = self.clone();
        runtime::spawn(async move {
            tokio::time::sleep(FIRST_CHECK).await;
            loop {
                let phase = updates.check().await.phase;
                let failed = phase == Phase::Failed;
                tokio::time::sleep(if failed { RETRY_AFTER } else { CHECK_EVERY }).await;
            }
        });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    fn set(&self, change: impl FnOnce(&mut Inner)) {
        let status = {
            let mut inner = self.lock();
            change(&mut inner);
            inner.status.clone()
        };
        (self.0.changed)(status);
    }

    /// Changes the status only while the channel it was begun for is still chosen.
    fn set_for(&self, generation: u64, change: impl FnOnce(&mut Inner)) {
        self.set(|inner| {
            if inner.generation == generation {
                change(inner);
            }
        });
    }

    /// Whether replies, or jobs screens started, run on this computer: an update waits for both.
    pub fn replies_running(&self) -> bool {
        let core = &self.0.core;
        core.state::<Runs>()
            .0
            .lock()
            .map(|runs| !runs.is_empty())
            .unwrap_or(true)
            || core.state::<Arc<Screens>>().jobs.running() > 0
    }

    /// Checks the chosen channel, or reports a check already running.
    pub async fn check(&self) -> Status {
        let Ok(_checking) = self.0.checking.try_lock() else {
            return self.status();
        };
        self.check_now().await
    }

    /// Checks the chosen channel; the caller holds `checking`.
    async fn check_now(&self) -> Status {
        let mut begun = None;
        self.set(|inner| {
            if !matches!(
                inner.status.phase,
                Phase::Unavailable | Phase::Ready | Phase::Installing
            ) {
                inner.status.phase = Phase::Checking;
                inner.status.message = None;
                begun = Some((inner.status.channel, inner.generation));
            }
        });
        let (Some((channel, generation)), Ok(bundle)) = (begun, self.0.feed.bundle) else {
            return self.status();
        };
        let current = &self.0.feed.current;
        let package = |release: &Release| {
            let package = release.package(&release::system(), bundle.name());
            package.cloned()
        };
        let mut found = newest(&self.0.feed.endpoints(channel)).await;
        // A beta may have no package for this system, as one made for Windows alone has none for a
        // Mac: its copy goes on with Stable, which it would otherwise miss for as long.
        if channel == Channel::Beta
            && let Ok(release) = &found
            && release.version > *current
            && package(release).is_none()
        {
            found = newest(&self.0.feed.endpoints(Channel::Stable)).await;
        }
        let checked_at = Some(agent_studio_core::diagnostics::now_ms());
        match found {
            Ok(release) if release.version > *current => match package(&release) {
                Some(package) => {
                    self.download(release, package, checked_at, generation)
                        .await;
                }
                None => self.fail(generation, Failure::NoPackage.of_check()),
            },
            Ok(release) => self.set_for(generation, |inner| {
                inner.status = Status {
                    phase: Phase::Current,
                    checked_at,
                    ahead: release.version < *current,
                    ..Status::nothing(channel)
                };
            }),
            Err(failure) => self.fail(generation, failure.of_check()),
        }
        self.status()
    }

    fn fail(&self, generation: u64, message: &'static str) {
        self.set_for(generation, |inner| {
            inner.status.phase = Phase::Failed;
            inner.status.message = Some(message);
            inner.status.downloaded = None;
            inner.status.total = None;
        });
    }

    async fn download(
        &self,
        release: Release,
        package: release::Package,
        checked_at: Option<u64>,
        generation: u64,
    ) {
        // Registered before the channel is looked at, so a change from here on ends the download.
        let stopped = self.0.stop.notified();
        tokio::pin!(stopped);
        if self.lock().generation != generation {
            return;
        }
        let version = release.version;
        self.set_for(generation, |inner| {
            inner.status = Status {
                phase: Phase::Downloading,
                version: Some(version.clone()),
                notes: release.notes.as_deref().and_then(plain),
                downloaded: Some(0),
                checked_at,
                ..Status::nothing(inner.status.channel)
            };
        });
        let result = tokio::select! {
            result = self.fetch(&package, &version, generation) => result,
            // Another channel was chosen; its own check follows.
            () = &mut stopped => return,
        };
        match result {
            Ok(bytes) => self.set_for(generation, |inner| {
                let size = Some(bytes.len() as u64);
                inner.status.phase = Phase::Ready;
                inner.status.downloaded = size;
                inner.status.total = size;
                inner.package = Some(Box::new(Package { version, bytes }));
            }),
            Err(failure) => self.fail(generation, failure.of_download()),
        }
    }

    /// The package's bytes, once their signature and signed version were verified.
    async fn fetch(
        &self,
        package: &release::Package,
        version: &Version,
        generation: u64,
    ) -> Result<Vec<u8>, Failure> {
        let answer = client()?.get(package.url.clone()).send().await?;
        let mut answer = answer.error_for_status()?;
        let total = answer.content_length();
        let mut bytes = Vec::new();
        let mut reported = Instant::now();
        while let Some(chunk) = answer.chunk().await? {
            bytes.extend_from_slice(&chunk);
            if reported.elapsed() >= PROGRESS_EVERY {
                reported = Instant::now();
                self.set_for(generation, |inner| {
                    inner.status.downloaded = Some(bytes.len() as u64);
                    inner.status.total = total;
                });
            }
        }
        let (signature, key, version) =
            (package.signature.clone(), self.0.feed.key, version.clone());
        // Hashing a hundred megabytes holds up no other work.
        let checked = panics::spawn_blocking(move || {
            release::verify(&bytes, &signature, key, &version).map(|()| bytes)
        });
        checked
            .await
            .map_err(|_| Failure::Untrusted)?
            .map_err(|_| Failure::Untrusted)
    }

    /// Whether Restart to update is already stopping work before its installer runs.
    pub fn installing(&self) -> bool {
        self.status().phase == Phase::Installing
    }

    /// Takes a ready update to install while an idle app closes. Closing during a reply keeps the
    /// ordinary close; the next start downloads the update again.
    pub fn take_for_close(&self) -> Option<Box<Package>> {
        let running = self.replies_running();
        let mut inner = self.lock();
        install_gate(inner.status.phase, running).ok()?;
        let package = inner.package.take()?;
        inner.status.phase = Phase::Installing;
        Some(package)
    }

    /// Installs during a close, without starting the app again. Returns whether the app should end
    /// at once; a failure drops the package, so that the window can close as usual.
    pub fn install_on_close(&self, package: Box<Package>) -> bool {
        if self.apply(package, false).is_ok() {
            return true;
        }
        let generation = self.lock().generation;
        self.fail(generation, INSTALL_FAILED);
        false
    }

    /// Takes the ready update to install now, or says why it must wait. `install` or `put_back`
    /// follows.
    pub fn take(&self) -> Result<Box<Package>, String> {
        let running = self.replies_running();
        let mut taken = Err(NOT_READY.to_owned());
        self.set(|inner| {
            taken = install_gate(inner.status.phase, running)
                .map_err(str::to_owned)
                .and_then(|()| inner.package.take().ok_or_else(|| NOT_READY.to_owned()));
            if taken.is_ok() {
                inner.status.phase = Phase::Installing;
                inner.status.message = None;
            }
        });
        taken
    }

    /// Installs the update taken, once the app's own work was released. On success the app ends
    /// within the call.
    pub fn install(&self, package: Box<Package>) -> Result<(), String> {
        // A reply may have started while background work stopped; the update is kept for later.
        if self.replies_running() {
            self.put_back(package, None);
            return Err(REPLY_RUNNING.into());
        }
        match self.apply(package, true) {
            Ok(()) => std::process::exit(0),
            Err(package) => {
                self.put_back(package, Some(INSTALL_FAILED));
                Err(INSTALL_FAILED.into())
            }
        }
    }

    fn put_back(&self, package: Box<Package>, message: Option<&'static str>) {
        self.set(|inner| {
            inner.status.phase = Phase::Ready;
            inner.status.message = message;
            inner.package = Some(package);
        });
    }

    fn apply(&self, package: Box<Package>, relaunch: bool) -> Result<(), Box<Package>> {
        // An atomic save of the workspace under way finishes before the app ends.
        drop(self.0.core.state::<Storage>().0.lock());
        install::run(&package.bytes, &package.version, relaunch).map_err(|_| package)
    }

    /// Follows another channel from now on: what was found or downloaded for the one before is
    /// dropped, so Restart to update never installs it, and the new channel is checked at once.
    pub async fn follow(&self, channel: Channel) -> Result<(), String> {
        let status = self.status();
        if status.channel == channel {
            return Ok(());
        }
        match status.phase {
            Phase::Unavailable => return Err(status.message.unwrap_or(NOT_READY).into()),
            Phase::Installing => return Err(INSTALLING.into()),
            _ => {}
        }
        if self.0.feed.endpoints(channel).is_empty() {
            return Err(NO_BETA.into());
        }
        let folder = self.0.core.path().app_local_data_dir();
        let folder = folder.map_err(|_| "Cannot locate the update settings")?;
        panics::spawn_blocking(move || write(&folder, Settings { channel }))
            .await
            .map_err(|_| "Cannot save the update settings")??;
        self.set(|inner| {
            // Restart to update began meanwhile: it installs what it took, and the next start
            // follows the channel saved.
            if inner.status.phase == Phase::Installing {
                inner.status.channel = channel;
                return;
            }
            inner.generation += 1;
            inner.package = None;
            inner.status = Status {
                checked_at: inner.status.checked_at,
                ..Status::nothing(channel)
            };
        });
        self.0.stop.notify_waiters();
        let updates = self.clone();
        runtime::spawn(async move {
            // Waits for a check of the channel before to end, then checks this one.
            let _checking = updates.0.checking.lock().await;
            updates.check_now().await;
        });
        Ok(())
    }
}

impl Status {
    /// Nothing known yet of the releases of `channel`.
    pub fn nothing(channel: Channel) -> Self {
        Self {
            phase: Phase::Idle,
            channel,
            version: None,
            notes: None,
            downloaded: None,
            total: None,
            checked_at: None,
            message: None,
            ahead: false,
        }
    }
}

#[cfg(test)]
mod tests;
