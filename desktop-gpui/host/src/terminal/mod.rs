//! A normal desktop can authorize an *individual* connection to ask its
//! installed CLI for its default terminal login. The workspace marker is
//! never authority. The approval is private, scoped to this host, account,
//! connection and agent, and not accepted over ordinary IPC or the relay.
//!
//! Native instructions, context readers, retention and lending never acquire
//! the terminal folder. Copying a chat across that boundary requires a
//! separate, one-shot local choice. Service, QA and installed-verification
//! profiles remain distinct.
mod policy;
mod registry;
#[cfg(test)]
mod tests;
pub(crate) mod transfer;

use crate::{history, profile, profiles, AppHandle};
pub(crate) use policy::{account_change, mcp_action, plugin_action};
pub(crate) use registry::verified_distribution;
use registry::{Approval, Registry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio::process::Command;

pub(crate) const COMMAND: &str = "native_terminal_login";
const UNAVAILABLE: &str = "Terminal login is unavailable on this computer.";
const INVALID: &str = "Choose this computer’s terminal account.";
const APPROVE: &str = "Allow this terminal login in Connections on its computer.";
const DENIED: &str = "Use a separate account for this context.";
const STORAGE: &str = "Cannot save terminal login approvals.";
const FILE: &str = "terminal-logins.json";
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalPermissions {
    pub account_changes: bool,
    pub extension_changes: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Action {
    Listen,
    Transfer {
        ticket: String,
        choice: transfer::TransferDecision,
    },
    Get {
        connection: String,
    },
    Set {
        connection: String,
        account: String,
        provider: String,
        distribution: Option<(String, String)>,
        permissions: Option<TerminalPermissions>,
    },
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub(super) fn enter(root: &Path) {
    if !crate::server::active()
        && matches!(
            profile::mode(root),
            Some(profile::Mode::Private | profile::Mode::Fixtures)
        )
    {
        REGISTRY
            .set(Registry::open(root))
            .unwrap_or_else(|_| panic!("duplicate terminal registry"));
    }
}

fn local() -> Result<&'static Registry> {
    REGISTRY.get().ok_or_else(|| UNAVAILABLE.into())
}

/// Called only after a local user action or for a previously approved login.
/// QA cannot resolve an OS directory, supplied name, link or junction.
fn home(root: &Path) -> Result<PathBuf> {
    let path = match profile::mode(root) {
        Some(profile::Mode::Private) => profile::browser_home()
            .filter(|path| !path.starts_with(root))
            .ok_or(UNAVAILABLE)?,
        Some(profile::Mode::Fixtures) => root.join("terminal-test-home"),
        _ => return Err(UNAVAILABLE.into()),
    };
    if !history::directory(&path) {
        return Err(UNAVAILABLE.into());
    }
    Ok(path)
}

pub(super) fn dispatch(app: &AppHandle, value: Value) -> Result<Value> {
    let action: Action = serde_json::from_value(value).map_err(|_| INVALID)?;
    let registry = local()?;
    use crate::Manager;
    match action {
        Action::Listen => {
            app.state::<transfer::Pending>().listen();
            return Ok(Value::Null);
        }
        Action::Transfer { ref ticket, choice } => {
            app.state::<transfer::Pending>().respond(ticket, choice)?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    let fleet = crate::saved::fleet(&registry.root, INVALID, INVALID)?;
    let installation = profiles::installation(app)?;
    match action {
        Action::Listen | Action::Transfer { .. } => unreachable!(),
        Action::Get { connection } => {
            let account = Approval::current(&fleet, &installation.id, &connection)?;
            let approved = registry
                .get(&connection)?
                .filter(|entry| entry.matches(&account));
            serde_json::to_value(approved.map(|a| a.permissions)).map_err(|_| INVALID.into())
        }
        Action::Set {
            connection,
            account,
            provider,
            distribution,
            permissions,
        } => {
            let mut expected = Approval::current(&fleet, &installation.id, &connection)?;
            if expected.account != account
                || expected.provider != provider
                || expected.distribution != distribution
            {
                return Err(INVALID.into());
            }
            if let Some(permissions) = permissions {
                if distribution.is_none() {
                    home(&registry.root)?;
                }
                expected.permissions = permissions;
                registry.set(connection, Some(expected))?;
            } else {
                registry.set(connection, None)?;
            }
            Ok(Value::Null)
        }
    }
}

/// Keep the writer's current fleet as the source of truth, including remote
/// disconnects. Avoid a second workspace read or a scan without approvals.
pub(crate) fn reconcile(root: &Path, fleet: Option<&Value>) {
    if let Some(registry) = REGISTRY.get().filter(|registry| registry.root == root) {
        registry.reconcile(fleet);
    }
}

/// Opaque, per-resolution marker. No home directory is stored on a profile.
#[derive(Clone)]
pub(crate) struct Login(Approval);

pub(crate) fn resolve(
    environment: &str,
    connection: &Value,
    provider: &str,
    id: &str,
) -> Result<Option<Login>> {
    if connection["terminalLogin"] != true {
        return Ok(None);
    }
    let approval = local()?.get(id)?.ok_or(APPROVE)?;
    if !approval.valid(connection, environment, provider, id) {
        return Err(INVALID.into());
    }
    Ok(Some(Login(approval)))
}

pub(crate) fn scoped_login(
    environment: &str,
    connection: &Value,
    provider: &str,
    id: &str,
    distribution: Option<&str>,
) -> Result<Option<Login>> {
    let login = resolve(environment, connection, provider, id)?;
    if login
        .as_ref()
        .is_some_and(|s| s.0.distribution.as_ref().map(|(_, name)| name.as_str()) != distribution)
    {
        return Err(INVALID.into());
    }
    Ok(login)
}

pub(crate) fn context_source(source: profiles::Profile) -> Result<profiles::Profile> {
    if source.terminal.is_some() {
        return Err(DENIED.into());
    }
    Ok(source)
}

fn target(profile: &profiles::Profile, provider: &str) -> Result<PathBuf> {
    let selected = profile.terminal.as_ref().ok_or(INVALID)?;
    if profile.provider != provider
        || profile.distribution.is_some()
        || profile.shared_source.is_some()
        || profile.lender.is_some()
        || profile.shared_error.is_some()
    {
        return Err(INVALID.into());
    }
    let registry = local()?;
    registry
        .get(&profile.id)?
        .filter(|entry| entry == &selected.0)
        .ok_or(APPROVE)?;
    home(&registry.root)
}

pub(crate) fn check(provider: &str) -> Result<()> {
    let profile = profiles::current();
    if let Some(login) = profile.terminal.as_ref() {
        if let Some(name) = profile.distribution.as_deref() {
            if profile.provider != provider
                || profile.lender.is_some()
                || profile.shared_source.is_some()
                || profile.shared_error.is_some()
                || login.0.distribution.as_ref().map(|(_, v)| v.as_str()) != Some(name)
                || local()?.get(&profile.id)?.as_ref() != Some(&login.0)
            {
                return Err(APPROVE.into());
            }
        } else {
            target(&profile, provider)?;
        }
    }
    Ok(())
}

pub(crate) fn configure(command: &mut Command, provider: &str) -> bool {
    let profile = profiles::current();
    if profile.terminal.is_none() {
        return false;
    }
    match target(&profile, provider) {
        Ok(home) => child(command, &home, provider),
        Err(_) => {
            // Executable::command is infallible in 1.x. Never fall back to
            // the synthetic default after a late disconnect or revocation.
            *command = Command::new("");
        }
    }
    true
}

/// The native Antigravity sign-in is the one CLI child that isn't
/// created by Executable::command. Its console gets the same HOME. Encode
/// the path as data so quotes and shell metacharacters never become script.
#[cfg(windows)]
pub(crate) fn console(script: String) -> Result<String> {
    let profile = profiles::current();
    if profile.terminal.is_none() {
        return Ok(script);
    }
    account_change(&profile)?;
    let home = target(&profile, "gemini")?;
    console_home(&home, &script)
}

#[cfg(any(windows, test))]
fn console_home(home: &Path, script: &str) -> Result<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let data = STANDARD.encode(home.to_str().ok_or(UNAVAILABLE)?);
    Ok(format!(
        "$env:USERPROFILE = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{data}'))\n$env:HOME = $env:USERPROFILE\n$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE = $null\n$env:AGY_CLI_DISABLE_TELEMETRY = 'true'\n{script}"
    ))
}

fn child(command: &mut Command, home: &Path, provider: &str) {
    command
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("AGY_CLI_FORCE_FILE_TOKEN_STORAGE")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_ERROR_REPORTING", "1")
        .env("DO_NOT_TRACK", "1")
        .env("AGY_CLI_DISABLE_TELEMETRY", "true")
        .env("GEMINI_TELEMETRY_ENABLED", "false");
    if provider == "codex" {
        command.args([
            "-c",
            "check_for_update_on_startup=false",
            "-c",
            "analytics.enabled=false",
        ]);
    }
}
