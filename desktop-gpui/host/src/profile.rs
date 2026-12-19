//! The host has its own HOME and application identity. The explicit installed CLI
//! verification mode restores the default terminal home only in provider processes.
//!
//! The caller chooses a profile explicitly. A 1.x data directory has no marker and is
//! refused before any of its contents are opened. The lock is held by the process that
//! writes the files, so even a second installation cannot start a competing writer.
use std::{
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
pub(crate) mod repository;
pub(crate) mod revisions;
const MARKER: &str = ".studio-gpui";
const FORMAT: &str = "agent-studio/2";
const QA: &str = ".studio-qa";
const NATIVE: &str = ".studio-native";
const SERVICE: &str = ".studio-service";
const INSTALLED: &str = ".studio-installed-clis";
const WRONG: &str = "Choose a new directory or an existing Agent Studio 2.0 profile.";
const BUSY: &str = "This Agent Studio 2.0 profile is already open.";
const CANNOT_OPEN: &str = "Cannot open the Agent Studio 2.0 profile.";
static FIXTURES: OnceLock<PathBuf> = OnceLock::new();
static ROOT: OnceLock<PathBuf> = OnceLock::new();
static WINDOW: OnceLock<u32> = OnceLock::new();
const ENABLE_UPDATES: &str = "STUDIO_GPUI_PACKAGED_DESKTOP";
static LIVE_UPDATES: OnceLock<bool> = OnceLock::new();
#[cfg(unix)]
pub(super) static FOLDER_HOME: OnceLock<PathBuf> = OnceLock::new();

pub(super) fn scoped() -> bool {
    ROOT.get().is_some()
}

/// Without an OS-verified profile lock, no system directory is available.
pub(super) fn mode(root: &Path) -> Option<Mode> {
    if cfg!(test) || ROOT.get().is_none_or(|owner| owner != root) {
        return None;
    }
    Some(if crate::installed::active() {
        Mode::Installed
    } else if cli_directory().is_some() {
        Mode::Fixtures
    } else {
        Mode::Private
    })
}

/// Only the folder picker uses the real Home. Provider programs, model
/// context, session imports and their child processes retain the isolated
/// HOME, USERPROFILE, APPDATA and XDG environment prepared below.
pub(crate) fn browser_home() -> Option<PathBuf> {
    #[cfg(test)]
    if !scoped() {
        // Legacy native_listing unit tests have no helper process. Test
        // launchers create the disposable home under their temporary root.
        return Some(env::temp_dir().join("home"));
    }
    let root = ROOT.get()?;
    browser_target(mode(root), root, || {
        // FOLDERID_Profile resolves the shell user's Home independently of
        // this worker's deliberately different USERPROFILE.
        #[cfg(windows)]
        {
            dirs::home_dir()
        }
        #[cfg(unix)]
        {
            FOLDER_HOME.get().cloned()
        }
        #[cfg(not(any(unix, windows)))]
        None
    })
}

fn browser_target(
    mode: Option<Mode>,
    root: &Path,
    resolve: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    match mode {
        Some(Mode::Private) => resolve().filter(|path| path.is_absolute()),
        Some(Mode::Fixtures) => Some(root.join("home")),
        Some(Mode::Installed) | None => None,
    }
}

pub(crate) fn check_listing(path: &Path) -> Result<(), String> {
    if let Some(root) = ROOT.get() {
        match mode(root) {
            Some(Mode::Fixtures) => repository::directories(root, path)?,
            Some(Mode::Private) => {}
            Some(Mode::Installed) | None => return Err("Folder browser unavailable.".into()),
        }
    }
    Ok(())
}

/// The helper manages CLI processes but its parent owns the window, renderer,
/// dialogs and any web content surfaces. Attribute both to the application.
pub(super) fn owns_window(pid: u32) -> bool {
    WINDOW.get().is_some_and(|window| *window == pid)
}

/// Codex profiles with an explicit account directory already force file storage
/// in profiles::configure. Apply the same rule to the isolated computer default.
pub(super) fn configure_login(command: &mut tokio::process::Command, provider: &str) {
    if crate::installed::configure_login(command, provider) {
        return;
    }
    if scoped() && provider == "codex" {
        let profile = crate::profiles::current();
        if profile.provider != provider || profile.root.is_none() {
            command.args(["-c", "cli_auth_credentials_store=\"file\""]);
        }
    }
}

pub(super) fn cli_directory() -> Option<&'static Path> {
    FIXTURES.get().map(PathBuf::as_path)
}

/// An explicitly staged test program. Its distinct name is intentional. Never
/// find an installed WSL executable on PATH when a fixture disappears.
pub(super) fn inventory_fixture() -> Option<PathBuf> {
    let directory = cli_directory()?;
    let binary = directory.join("wsl-fixture.exe");
    (cfg!(windows) && directory.is_absolute() && plain(directory, true) && plain(&binary, false))
        .then_some(binary)
}

pub(super) fn update_mode(mode: Mode) -> studio_updates::Mode {
    if crate::server::active() {
        studio_updates::Mode::Server
    } else if mode != Mode::Private
        || cfg!(test)
        || [
            "STUDIO_GPUI_PROFILE",
            "STUDIO_GPUI_TEST_CLI_DIR",
            "STUDIO_GPUI_VERIFY_INSTALLED",
        ]
        .iter()
        .any(|key| env::var_os(key).is_some())
    {
        studio_updates::Mode::Verification
    } else if env::var("AGENT_STUDIO_SERVER").is_ok_and(|enabled| enabled.trim() == "1") {
        studio_updates::Mode::Server
    } else {
        studio_updates::Mode::Native
    }
}

pub(crate) fn live_cli_updates() -> bool {
    LIVE_UPDATES.get().copied().unwrap_or(false)
}

/// The test worker reads only its own scenario selector. A missing or
/// malformed selector never falls through to the installed update code.
pub(crate) fn cli_update_fixture() -> Option<PathBuf> {
    let dir = cli_directory()?;
    let path = dir.join(".studio-cli-updates");
    (mode(ROOT.get()?) == Some(Mode::Fixtures)
        && dir.is_absolute()
        && plain(dir, true)
        && plain(&path, false))
    .then_some(path)
}

pub(super) fn plain(path: &Path, directory: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }
}

fn ensure_dir(root: &Path) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|_| CANNOT_OPEN)?;
    if !plain(root, true) {
        return Err(WRONG.into());
    }
    #[cfg(windows)]
    crate::startup::verify_profile(root)?;
    Ok(())
}

fn selected_profile() -> Option<PathBuf> {
    if let Some(path) = env::var_os("STUDIO_GPUI_PROFILE") {
        let path = PathBuf::from(path);
        return path.is_absolute().then_some(path);
    }
    // Environment variables inherited from a packaged parent can themselves
    // refer to a redirected directory. Ask for the unredirected Known Folder.
    #[cfg(windows)]
    let root = crate::startup::data_root("AgentStudio2").ok()?;
    #[cfg(not(windows))]
    let root = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?
        .join("AgentStudio2");
    root.is_absolute().then(|| root.join("profile"))
}

pub(crate) fn startup_probe() -> Result<PathBuf, String> {
    let root = selected_profile().ok_or(WRONG)?;
    ensure_dir(&root)?;
    Ok(root)
}

/// Resolve the separate desktop profile before loading device or appearance
/// settings. A redirected path or a populated unmarked destination cannot be
/// treated as a GPUI profile. The writer validates it again when opening it.
pub fn desktop_profile() -> Option<PathBuf> {
    let root = startup_probe().ok()?;
    inspected(root)
}

/// Server state cannot silently become a desktop's or a 1.x installation's.
/// Tests supply a disposable, independently marked profile and fixture folder.
pub(super) fn service_profile() -> Option<PathBuf> {
    let mut root = selected_profile()?;
    if env::var_os("STUDIO_GPUI_PROFILE").is_none() {
        root.set_file_name("server");
    }
    ensure_dir(&root).ok()?;
    inspected(root)
}

fn inspected(root: PathBuf) -> Option<PathBuf> {
    let marker = root.join(MARKER);
    if marker.try_exists().ok()? {
        if !plain(&marker, false) || fs::read_to_string(marker).ok()?.trim() != FORMAT {
            return None;
        }
    } else if fs::read_dir(&root).ok()?.next().is_some() {
        return None;
    }
    Some(root)
}

/// A profile can link individual settings to another account. It cannot redirect
/// the account directory or an ancestor into a different workspace.
pub(super) fn create_account(path: &Path) -> std::io::Result<()> {
    let Some(root) = ROOT.get() else {
        return fs::create_dir_all(path);
    };
    let refused = || std::io::Error::new(std::io::ErrorKind::InvalidInput, WRONG);
    let relative = path.strip_prefix(root).map_err(|_| refused())?;
    let mut current = root.clone();
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(refused());
        };
        current.push(part);
        if let Err(error) = fs::create_dir(&current) {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(error);
            }
        }
        if !plain(&current, true) {
            return Err(refused());
        }
    }
    Ok(())
}

fn validate_top_level(root: &Path) -> Result<(), String> {
    // Only a handful of indexes, settings and directory entries. Never walk per-
    // chat files or provider configuration on startup.
    for entry in fs::read_dir(root).map_err(|_| CANNOT_OPEN)? {
        let entry = entry.map_err(|_| CANNOT_OPEN)?;
        let kind = entry.file_type().map_err(|_| CANNOT_OPEN)?;
        if !plain(&entry.path(), kind.is_dir()) {
            return Err(WRONG.into());
        }
    }
    Ok(())
}

pub(super) fn create_export(path: &Path) -> std::io::Result<()> {
    create_account(path)?;
    if !plain(path, true) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// Never use an account selected in a QA workspace to start an installed CLI, or hand
/// a user's signed-in account to a fixture. Write this only after taking the writer lock.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Private,
    Fixtures,
    Installed,
}

fn mode_marker(mode: Mode) -> &'static str {
    match mode {
        Mode::Private if crate::server::active() => SERVICE,
        Mode::Private => NATIVE,
        Mode::Fixtures => QA,
        Mode::Installed => INSTALLED,
    }
}

fn bind_mode(root: &Path, mode: Mode) -> Result<(), String> {
    let expected = mode_marker(mode);
    for other in [NATIVE, QA, INSTALLED, SERVICE] {
        if expected != other && root.join(other).try_exists().map_err(|_| CANNOT_OPEN)? {
            return Err("Choose a separate profile for each CLI mode.".into());
        }
    }
    let marker = root.join(expected);
    if !marker.try_exists().map_err(|_| CANNOT_OPEN)? {
        if mode == Mode::Installed {
            // An older, unclassified directory might contain imports or session bindings
            // from elsewhere. Only a fresh profile can opt in.
            for entry in fs::read_dir(root).map_err(|_| CANNOT_OPEN)? {
                let name = entry.map_err(|_| CANNOT_OPEN)?.file_name();
                if !matches!(
                    name.to_str(),
                    Some(MARKER | "home" | "tmp" | "roaming" | "local" | "host.lock")
                ) {
                    return Err("Choose a new separate profile for installed CLIs.".into());
                }
            }
        }
        File::create_new(&marker)
            .and_then(|file| file.sync_all())
            .map_err(|_| CANNOT_OPEN)?;
    }
    if !plain(&marker, false) {
        return Err(WRONG.into());
    }
    Ok(())
}

pub(super) fn diagnostics(root: &Path) -> Option<PathBuf> {
    let marker = root.join(MARKER);
    if !plain(root, true)
        || !plain(&marker, false)
        || fs::read_to_string(marker).ok()?.trim() != FORMAT
    {
        return None;
    }
    let mut active = false;
    for name in [QA, NATIVE, INSTALLED, SERVICE] {
        let path = root.join(name);
        if path.try_exists().ok()? {
            if active || !plain(&path, false) {
                return None;
            }
            active = true;
        }
    }
    if !active {
        return None;
    }
    let folder = root.join("diagnostics");
    ensure_dir(&folder).ok()?;
    Some(folder)
}

pub(super) mod recovery;

pub(super) fn prepare(root: &Path) -> Result<PathBuf, String> {
    if root.as_os_str().is_empty() {
        return Err(WRONG.into());
    }
    let root = std::path::absolute(root).map_err(|_| CANNOT_OPEN)?;
    ensure_dir(&root)?;
    let marker = root.join(MARKER);
    if !marker.exists() {
        if fs::read_dir(&root)
            .map_err(|_| CANNOT_OPEN)?
            .next()
            .is_some()
        {
            return Err(WRONG.into());
        }
        let mut file = File::create_new(&marker).map_err(|_| CANNOT_OPEN)?;
        file.write_all(FORMAT.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| CANNOT_OPEN)?;
    }
    if !plain(&marker, false) || fs::read_to_string(marker).map_err(|_| WRONG)?.trim() != FORMAT {
        return Err(WRONG.into());
    }
    for directory in [
        "home",
        "tmp",
        "roaming",
        "local",
        "home/.codex",
        "home/.claude",
        "home/.gemini",
    ] {
        ensure_dir(&root.join(directory))?;
    }
    #[cfg(windows)]
    prepare_local_app_data(&root.join("home"))?;
    Ok(root)
}

// Chromium resolves the system's Local AppData known folder to check that
// an explicit debugging profile is separate from the default one. A brand
// new USERPROFILE may not have the folder yet, even when LOCALAPPDATA is
// already set. Keep the provider directories and the browser sandbox intact.
#[cfg(windows)]
pub(super) fn prepare_local_app_data(home: &Path) -> Result<(), String> {
    let app_data = home.join("AppData");
    ensure_dir(&app_data)?;
    ensure_dir(&app_data.join("Local"))
}

/// The writer owns host.lock until it exits. Hold a second lease in the
/// desktop across a worker outage so a different launch cannot change this
/// workspace before the editor reconnects and flushes its pending patch.
pub(super) fn window_lease(root: &Path) -> Result<File, String> {
    let file = root.join("tmp").join("window.lock");
    if file.try_exists().map_err(|_| CANNOT_OPEN)? && !plain(&file, false) {
        return Err(WRONG.into());
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Other windows can test the lock. None can unlink an active lease.
        options.share_mode(3);
    }
    let lock = options.open(file).map_err(|_| CANNOT_OPEN)?;
    lock.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => BUSY,
        _ => CANNOT_OPEN,
    })?;
    Ok(lock)
}

pub(super) fn reopen(root: &Path, mode: Mode) -> Result<(), String> {
    let expected = mode_marker(mode);
    if !plain(root, true)
        || !plain(&root.join(MARKER), false)
        || !plain(&root.join(expected), false)
        || !plain(&root.join("installation.json"), false)
        || !plain(&root.join("tmp"), true)
        || !plain(&root.join("tmp/window.lock"), false)
        || prepare(root)? != root
    {
        return Err(WRONG.into());
    }
    validate_top_level(root)
}

/// Explicit, non-secret variables needed by the OS and session. Do not copy the parent's
/// environment wholesale, even temporarily. In particular it may contain API keys or
/// instructions that redirect a provider's user data to another computer's login.
fn basic_environment(command: &mut Command) {
    command.env_clear();
    for name in [
        "SystemRoot",
        "WINDIR",
        "COMSPEC",
        "COMPUTERNAME",
        "HOSTNAME",
        "OS",
        "PATHEXT",
        "PROCESSOR_ARCHITECTURE",
        "PROCESSOR_IDENTIFIER",
        "NUMBER_OF_PROCESSORS",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "CommonProgramFiles",
        "CommonProgramFiles(x86)",
        "CommonProgramW6432",
        "USERDOMAIN",
        "USERNAME",
        "USER",
        "LANG",
        "LC_ALL",
        "TZ",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
    ] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
}

fn executable_path(fixtures: Option<&Path>) -> Result<OsString, String> {
    if let Some(dir) = fixtures {
        // Even a subprocess invoked by a fixture must not discover an installed
        // provider on the launcher's PATH. The OS, PowerShell and git remain usable.
        let mut paths = vec![dir.to_path_buf()];
        #[cfg(windows)]
        {
            if let Some(system) = env::var_os("SystemRoot") {
                let system = PathBuf::from(system);
                paths.extend([
                    system.join("System32"),
                    system.join("System32/WindowsPowerShell/v1.0"),
                    system,
                ]);
            }
            if let Some(programs) = env::var_os("ProgramFiles") {
                let programs = PathBuf::from(programs);
                paths.extend([programs.join("Git/cmd"), programs.join("PowerShell/7")]);
            }
        }
        #[cfg(not(windows))]
        paths.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
        return env::join_paths(paths).map_err(|_| "Invalid fixture search path".into());
    }
    let mut paths: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|path| path.is_absolute())
        .collect();
    // CLI locations are executable search paths only. Neither directory becomes HOME.
    if let Some(home) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        let home = PathBuf::from(home);
        paths.extend([home.join(".local/bin"), home.join(".cargo/bin")]);
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        paths.extend([
            local.join("Programs/OpenAI/Codex/bin"),
            local.join("agy/bin"),
        ]);
    }
    if let Some(roaming) = env::var_os("APPDATA") {
        paths.push(PathBuf::from(roaming).join("npm"));
    }
    env::join_paths(paths).map_err(|_| "Invalid native executable search path".into())
}

fn environment(root: &Path) -> Vec<(&'static str, PathBuf)> {
    let home = root.join("home");
    vec![
        ("USERPROFILE", home.clone()),
        ("HOME", home.clone()),
        ("CODEX_HOME", home.join(".codex")),
        ("CLAUDE_CONFIG_DIR", home.join(".claude")),
        ("XDG_CONFIG_HOME", home.join(".config")),
        ("XDG_CACHE_HOME", home.join(".cache")),
        ("XDG_DATA_HOME", home.join(".local/share")),
        ("APPDATA", root.join("roaming")),
        ("LOCALAPPDATA", root.join("local")),
        ("TMP", root.join("tmp")),
        ("TEMP", root.join("tmp")),
        ("TMPDIR", root.join("tmp")),
    ]
}

pub(super) fn configure(
    command: &mut Command,
    root: &Path,
    mode: Mode,
    cli_dir: Option<&Path>,
) -> Result<(), String> {
    basic_environment(command);
    command
        .current_dir(root)
        .arg(if crate::server::active() {
            crate::SERVICE_HELPER
        } else {
            crate::HELPER
        })
        .arg(root)
        .arg(std::process::id().to_string())
        .envs(environment(root))
        .env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1")
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    if studio_updates::Updates::packaged(update_mode(mode)) {
        command.env(ENABLE_UPDATES, "1");
        if let Some(value) = env::var_os("DISABLE_AUTOUPDATER") {
            command.env("DISABLE_AUTOUPDATER", value);
        }
    } else {
        command.env("DISABLE_AUTOUPDATER", "1");
    }
    if mode == Mode::Installed {
        crate::installed::select(command, root)?;
    }
    #[cfg(unix)]
    if mode == Mode::Private && !cfg!(test) {
        if let Some(home) = dirs::home_dir().filter(|path| path.is_absolute()) {
            command.arg(crate::HOME).arg(home);
        }
        // Resolve macOS Downloads or XDG_DOWNLOAD_DIR on the window's
        // startup worker before HOME is changed in the child process. Keep
        // this path out of the environment inherited by providers and tools.
        if let Some(path) = dirs::download_dir().filter(|path| path.is_absolute()) {
            command.arg(crate::DOWNLOADS).arg(path);
        }
    }
    if let Some(dir) = cli_dir {
        if dir.as_os_str().is_empty() {
            return Err("No CLI fixture directory".into());
        }
        let dir = std::path::absolute(dir).map_err(|_| "Cannot locate the CLI fixtures")?;
        if !plain(&dir, true) {
            return Err("No CLI fixture directory".to_owned());
        }
        repository::configure(command, root);
        command.env("PATH", executable_path(Some(&dir))?).arg(dir);
    } else {
        command.env("PATH", executable_path(None)?);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    Ok(())
}

/// The window lease refuses a second running app. This separate handover
/// serializes service processes when the *previous window* died before its
/// child could drain the persistence queue and release owned processes.
/// Rust drops fields in declaration order, releasing host.lock first.
pub(super) struct Writer {
    _profile: File,
    _handover: File,
}

fn handover(root: &Path) -> Result<File, String> {
    let path = root.join("tmp").join("retiring.lock");
    if path.try_exists().map_err(|_| CANNOT_OPEN)? && !plain(&path, false) {
        return Err(WRONG.into());
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3);
    }
    let lock = options.open(path).map_err(|_| CANNOT_OPEN)?;
    // Only this child, never the UI thread, may wait on the retiring owner.
    // A writer without this protocol must still fail the try_lock below.
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            recovery::handover_wait();
            lock.lock().map_err(|_| CANNOT_OPEN)?;
        }
        Err(_) => return Err(CANNOT_OPEN.into()),
    }
    Ok(lock)
}

/// Called before any workspace or CLI service starts. A manual invocation outside the
/// isolated child context cannot produce a host.
pub(super) fn enter(root: &Path, window: u32, cli_dir: Option<PathBuf>) -> Result<Writer, String> {
    if !root.is_absolute()
        || window == 0
        || window == std::process::id()
        || environment(root)
            .into_iter()
            .any(|(key, target)| env::var_os(key).as_deref() != Some(target.as_os_str()))
    {
        return Err("The native host needs a dedicated profile".to_owned());
    }
    let mode = if cli_dir.as_deref() == Some(Path::new(crate::installed::ARG)) {
        crate::installed::enter(root)?;
        Mode::Installed
    } else if let Some(dir) = cli_dir {
        if !dir.is_absolute() || !dir.is_dir() {
            return Err("Cannot open the CLI fixture directory".into());
        }
        FIXTURES
            .set(dir)
            .map_err(|_| "CLI fixtures are already set")?;
        Mode::Fixtures
    } else {
        Mode::Private
    };
    let root = prepare(root)?;
    let handover = handover(&root)?;
    let path = root.join("host.lock");
    if path.exists() && !plain(&path, false) {
        return Err(WRONG.into());
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| CANNOT_OPEN)?;
    lock.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => BUSY,
        _ => CANNOT_OPEN,
    })?;
    validate_top_level(&root)?;
    bind_mode(&root, mode)?;
    let live = mode == Mode::Private
        && env::var_os(ENABLE_UPDATES).is_some_and(|value| value == "1")
        && studio_updates::Updates::eligible(&root, update_mode(mode));
    LIVE_UPDATES
        .set(live)
        .map_err(|_| "A profile is already open")?;
    WINDOW.set(window).map_err(|_| "A window is already open")?;
    ROOT.set(root).map_err(|_| "A profile is already open")?;
    Ok(Writer {
        _profile: lock,
        _handover: handover,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn provider_location_matches_the_1x_checkpoint_in_standalone_and_ui_builds() {
        let profile = crate::profiles::Profile {
            namespace: "fixture".into(),
            ..Default::default()
        };
        let location = serde_json::from_str(
            r#"{"computerId":"test","environmentId":"desktop","path":"/project"}"#,
        )
        .unwrap();
        let actual = crate::profiles::scope(profile, async {
            crate::providers::sessions::location_scope("codex", Some(&location)).unwrap()
        })
        .await;
        let original = br#"{"distribution":null,"folderDistribution":null,"location":{"computerId":"test","environmentId":"desktop","executionEnvironmentId":null,"path":"/project"},"namespace":"fixture","provider":"codex"}"#;
        assert_eq!(
            actual,
            uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, original).to_string()
        );
    }

    #[test]
    fn choosing_home_only_consults_the_shell_for_a_normal_desktop() {
        let area = tempfile::tempdir().unwrap();
        let profile = area.path().join("profile");
        let shell = area.path().join("desktop-home");
        let blocked = || panic!("unexpected system Home lookup");
        assert_eq!(browser_target(None, &profile, blocked), None);
        assert_eq!(
            browser_target(Some(Mode::Installed), &profile, blocked),
            None
        );
        assert_eq!(
            browser_target(Some(Mode::Fixtures), &profile, blocked),
            Some(profile.join("home"))
        );
        assert_eq!(
            browser_target(Some(Mode::Private), &profile, || Some(shell.clone())),
            Some(shell)
        );
        assert_eq!(
            browser_target(Some(Mode::Private), &profile, || Some("relative".into())),
            None
        );
        for (name, path) in environment(&profile) {
            if matches!(name, "HOME" | "USERPROFILE") {
                assert_eq!(path, profile.join("home"));
            }
        }
    }
    #[test]
    fn opening_the_window_refuses_foreign_settings_before_the_writer_starts() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_owned();
        assert_eq!(inspected(root.clone()), Some(root.clone()));
        fs::write(root.join("workspace.json"), b"foreign").unwrap();
        assert_eq!(inspected(root.clone()), None);
        fs::write(root.join(MARKER), "old").unwrap();
        assert_eq!(inspected(root.clone()), None);
        fs::write(root.join(MARKER), FORMAT).unwrap();
        assert_eq!(inspected(root.clone()), Some(root.clone()));
        assert_eq!(fs::read(root.join("workspace.json")).unwrap(), b"foreign");
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }

    #[test]
    fn only_empty_or_explicitly_compatible_profiles_can_be_opened() {
        assert_eq!(prepare(Path::new("")).unwrap_err(), WRONG);
        let fresh = tempfile::tempdir().unwrap();
        let root = fresh.path();
        fs::write(root.join("workspace.json"), b"untouched").unwrap();
        assert_eq!(prepare(root).unwrap_err(), WRONG);
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
        assert_eq!(fs::read(root.join("workspace.json")).unwrap(), b"untouched");
        fs::write(root.join(MARKER), "someone else").unwrap();
        assert_eq!(prepare(root).unwrap_err(), WRONG);
        let profile = tempfile::tempdir().unwrap();
        prepare(profile.path()).unwrap();
        fs::write(profile.path().join("workspace.json"), b"saved").unwrap();
        prepare(profile.path()).unwrap();
        assert_eq!(
            fs::read(profile.path().join("workspace.json")).unwrap(),
            b"saved"
        );
    }

    #[cfg(windows)]
    #[test]
    fn fresh_profiles_seed_the_browser_known_folder_and_refuse_obstructions() {
        let area = tempfile::tempdir().unwrap();
        let root = prepare(area.path()).unwrap();
        let local = root.join("home/AppData/Local");
        assert!(plain(&local, true));
        fs::remove_dir(&local).unwrap();
        fs::write(&local, b"keep").unwrap();
        assert!(prepare(&root).is_err());
        assert_eq!(fs::read(&local).unwrap(), b"keep");
    }

    #[test]
    fn the_first_writer_binds_a_profile_to_its_provider_mode() {
        let modes = [Mode::Private, Mode::Fixtures, Mode::Installed];
        for mode in modes {
            let dir = tempfile::tempdir().unwrap();
            bind_mode(dir.path(), mode).unwrap();
            bind_mode(dir.path(), mode).unwrap();
            for other in modes {
                if other != mode {
                    assert!(bind_mode(dir.path(), other).is_err());
                }
            }
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("native-sessions")).unwrap();
        assert!(bind_mode(dir.path(), Mode::Installed).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cannot_redirect_a_workspace_index_or_its_data() {
        let area = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("other.json"), b"private").unwrap();
        for (source, target) in [
            (elsewhere.path().join("other.json"), "workspace.json"),
            (elsewhere.path().to_owned(), "chats"),
        ] {
            let link = area.path().join(target);
            std::os::unix::fs::symlink(source, &link).unwrap();
            assert!(validate_top_level(area.path()).is_err());
            fs::remove_file(link).unwrap();
        }
        assert_eq!(
            fs::read(elsewhere.path().join("other.json")).unwrap(),
            b"private"
        );
    }
}
