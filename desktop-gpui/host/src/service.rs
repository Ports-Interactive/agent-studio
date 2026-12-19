// Included inside the original server module. Reuse settings(), init(),
// read_pairing(), the server check banner and 1.x first-install names.
// Only the child that owns the relay connection needs to read the key file.

use crate::{profile, wire, Client};
use std::{env, io, path::Path};

const BAD_SERVICE: &str = "Supply a relay origin and pairing file for the unattended computer.";
const BAD_FIXTURE: &str = "Use a separate loopback-only service fixture.";

/// A service accepts relay jobs and supervises runs. It never offers the
/// local desktop actions of the interactive application.
pub(crate) fn interactive(command: &str) -> bool {
    matches!(
        command,
        "desktop_notification"
            | "set_desktop_notifications"
            | "shut_down_computer"
            | "set_shutdown_watch"
            | "relay_connect"
            | "relay_disconnect"
            | "run_in_console"
            | "save_artifact"
            | "native_window"
            | "native_reload"
            | "app_session"
            | "cli_update_status"
            | "check_cli_updates"
            | "set_cli_auto_update"
    )
}

/// A native service, before any window or platform integration has started.
/// Keep the configuration private. No CLI, command, log or GUI receives it.
pub struct Service {
    pub client: Client,
    pub profile: PathBuf,
    pub isolated: bool,
    pub renderer: Option<PathBuf>,
}

impl Service {
    /// Capture the service settings once, removing them from the environment
    /// before starting even the first worker or helper process. A regular
    /// desktop without the service switch proceeds normally.
    ///
    /// # Safety
    /// Call only in a fresh single-threaded process, before any other thread,
    /// runtime or library can inspect or mutate its environment.
    pub unsafe fn start_if_requested() -> Result<Option<Self>, String> {
        init();
        let Some(config) = server() else {
            return Ok(None);
        };
        if [ENABLE, RELAY, KEY_FILE, CREDENTIALS, NAME]
            .iter()
            .any(|name| env::var_os(name).is_some())
            || env::var_os("STUDIO_GPUI_VERIFY_INSTALLED").is_some()
        {
            return Err(BAD_SERVICE.into());
        }
        let renderer = env::var_os("STUDIO_GPUI_RENDERER").map(PathBuf::from);
        // SAFETY: this is the same single-threaded startup as server::init.
        unsafe { env::remove_var("STUDIO_GPUI_RENDERER") };
        let cli = env::var_os("STUDIO_GPUI_TEST_CLI_DIR").map(PathBuf::from);
        if cli.is_some() && env::var_os("STUDIO_GPUI_PROFILE").is_none() {
            return Err(BAD_FIXTURE.into());
        }
        validate(config, cli.as_deref())?;
        let profile =
            profile::service_profile().ok_or("Cannot open the unattended computer profile.")?;
        let client = match cli.as_deref() {
            Some(dir) => {
                if !profile::plain(&profile.join(".studio-qa"), false) {
                    return Err(BAD_FIXTURE.into());
                }
                Client::start_with_cli_dir(&profile, dir)?
            }
            None => Client::start(&profile)?,
        };
        Ok(Some(Self {
            client,
            profile,
            isolated: cli.is_some(),
            renderer,
        }))
    }
}

fn validate(config: &Server, cli: Option<&Path>) -> Result<(), &'static str> {
    let origin =
        url::Url::parse(config.relay.as_deref().ok_or(BAD_SERVICE)?).map_err(|_| BAD_SERVICE)?;
    let key = config.key_file.as_ref().ok_or(BAD_SERVICE)?;
    if origin.host().is_none()
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.query().is_some()
        || origin.fragment().is_some()
        || origin.path() != "/"
        || (origin.scheme() != "https"
            && !(origin.scheme() == "http"
                && matches!(origin.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
    {
        return Err(BAD_SERVICE);
    }
    if let Some(dir) = cli {
        let files = dir.join("service");
        if !dir.is_absolute()
            || !profile::plain(dir, true)
            || !profile::plain(&files, true)
            || !profile::plain(&files.join(".studio-service-fixture"), false)
            || key != &files.join(CREDENTIAL)
            || !profile::plain(key, false)
            || !matches!(origin.host_str(), Some("127.0.0.1" | "[::1]"))
            || origin.scheme() != "http"
            || origin.port().is_none_or(|p| p == 0)
        {
            return Err(BAD_FIXTURE);
        }
    }
    Ok(())
}

// The anonymous pipe carries only the path, origin and display name. Sending
// it before the startup frame is safe because neither side has started any
// reader or worker yet. The path is resolved before the child's cwd changes.
pub(crate) fn send(out: &mut impl io::Write) -> io::Result<()> {
    if let Some(config) = server() {
        let key_file = config
            .key_file
            .as_ref()
            .map(std::path::absolute)
            .transpose()?;
        wire::write(out, &(&config.relay, key_file, &config.name))?;
    }
    Ok(())
}

pub(crate) fn receive(root: &Path, cli: Option<&Path>) -> Result<(), String> {
    if !root.is_absolute()
        || (cli.is_some() && !profile::plain(&root.join(".studio-qa"), false))
        || [ENABLE, RELAY, KEY_FILE, CREDENTIALS, NAME]
            .iter()
            .any(|name| env::var_os(name).is_some())
    {
        return Err(BAD_SERVICE.into());
    }
    let (relay, key_file, name) = wire::read(&mut io::stdin().lock())
        .map_err(|_| BAD_SERVICE)?
        .ok_or(BAD_SERVICE)?;
    let config = Server {
        relay,
        key_file,
        name,
    };
    validate(&config, cli)?;
    SERVER
        .set(Some(config))
        .map_err(|_| BAD_SERVICE.to_string())
}

#[cfg(test)]
mod fixture_boundaries {
    use super::*;

    #[test]
    fn interactive_commands_never_reach_service_handlers() {
        for action in [
            "desktop_notification",
            "set_desktop_notifications",
            "shut_down_computer",
            "set_shutdown_watch",
            "relay_connect",
            "relay_disconnect",
            "run_in_console",
            "save_artifact",
            "native_window",
            "native_reload",
            "app_session",
            "cli_update_status",
            "check_cli_updates",
            "set_cli_auto_update",
        ] {
            assert!(interactive(action), "{action}");
        }
        for action in [
            "relay_resume",
            "relay_request",
            "run_agent",
            "upload_chat_images",
            "detect_connection",
            "sign_in",
            "list_remote_files",
        ] {
            assert!(!interactive(action), "{action}");
        }
    }

    #[test]
    fn service_fixtures_require_local_files_and_a_literal_loopback_listener() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path();
        let folder = cli.join("service");
        std::fs::create_dir(&folder).unwrap();
        let key = folder.join(CREDENTIAL);
        std::fs::write(&key, "synthetic").unwrap();
        let mut config = Server {
            relay: Some("http://127.0.0.1:35813".to_owned()),
            key_file: Some(key.clone()),
            name: None,
        };
        assert_eq!(validate(&config, Some(cli)), Err(BAD_FIXTURE));
        std::fs::write(folder.join(".studio-service-fixture"), "").unwrap();
        validate(&config, Some(cli)).unwrap();
        config.key_file = Some(cli.join(CREDENTIAL));
        assert_eq!(validate(&config, Some(cli)), Err(BAD_FIXTURE));
        config.key_file = Some(key);
        for bad in [
            "http://127.0.0.1",
            "http://localhost:35813",
            "https://example.invalid",
            "https://example.invalid/path",
            "http://[::1]:1234/#x",
            "http://x@127.0.0.1:35813",
            "http://127.0.0.1:35813/?a=b",
        ] {
            config.relay = Some(bad.to_string());
            assert!(validate(&config, Some(cli)).is_err());
        }
        config.relay = Some("http://[::1]:35813/".into());
        validate(&config, Some(cli)).unwrap();
        config.relay = Some("https://example.invalid".into());
        validate(&config, None).unwrap();
    }
}
