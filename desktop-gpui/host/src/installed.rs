//! Narrow, explicit verification of the installed CLIs with their terminal logins.
//!
//! No workspace, settings, credentials or existing transcripts are imported. The host,
//! including all direct filesystem access in the 1.x backend, keeps its private HOME.
//! Only an authorized provider's *own process* receives the OS user's home directory.
use crate::{profiles, AppHandle};
use serde_json::{json, Value};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

pub(super) const ARG: &str = "--installed-clis";
const HOME: &str = "STUDIO_INSTALLED_CLI_HOME";
const REFUSED: &str = "Use a local terminal account in the installed CLI test profile.";
const INVALID_HOME: &str = "Cannot identify the default terminal home.";
static TERMINAL: OnceLock<PathBuf> = OnceLock::new();

fn valid(home: &Path, root: &Path) -> Result<(), String> {
    if !home.is_absolute() || home.starts_with(root) || home.parent().is_none() {
        return Err(INVALID_HOME.into());
    }
    #[cfg(windows)]
    if !matches!(home.components().next(),Some(std::path::Component::Prefix(prefix))
        if matches!(prefix.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(INVALID_HOME.into());
    }
    Ok(())
}

/// Applied after env_clear. Ignore provider-specific account overrides and API keys.
pub(super) fn select(command: &mut Command, root: &Path) -> Result<(), String> {
    let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .ok_or(INVALID_HOME)?;
    valid(&home, root)?;
    command
        .arg(ARG)
        .env(HOME, home)
        .env("COMPUTERNAME", "Local")
        .env("HOSTNAME", "Local");
    Ok(())
}

pub(super) fn enter(root: &Path) -> Result<(), String> {
    let home = env::var_os(HOME).map(PathBuf::from).ok_or(INVALID_HOME)?;
    valid(&home, root)?;
    TERMINAL
        .set(home)
        .map_err(|_| "A terminal home is already selected.".into())
}

pub(super) fn active() -> bool {
    TERMINAL.get().is_some()
}

pub(super) fn search_dirs() -> Vec<PathBuf> {
    // Use exclusively the absolute paths supplied by the launcher. Never rediscover
    // executables under this profile's synthetic HOME, app data or working directory.
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|path| path.is_absolute())
        .filter(|path| !env::current_dir().is_ok_and(|root| path.starts_with(root)))
        .collect()
}

/// Only an existing, local, unshared terminal login can reach the installation.
pub(super) fn account(provider: &str) -> bool {
    let p = profiles::current();
    !p.id.is_empty()
        && p.provider == provider
        && matches!(provider, "codex" | "claude" | "gemini")
        && !p.isolated
        && p.root.is_none()
        && p.lender.is_none()
        && p.distribution.is_none()
        && p.folder_distribution.is_none()
        && p.shared_source.is_none()
        && p.shared_error.is_none()
}

/// Keep Claude's normal renewal grace. The existing shutdown code only checks the
/// timestamp on the CLI's lock, never an authentication file or its contents.
pub(super) fn renewal_lock() -> Option<PathBuf> {
    TERMINAL
        .get()
        .map(|home| home.join(".claude/.oauth_refresh.lock"))
}

pub(super) fn configure_login(command: &mut tokio::process::Command, provider: &str) -> bool {
    let Some(home) = TERMINAL.get().filter(|_| account(provider)) else {
        return false;
    };
    command
        .env_remove(HOME)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("AGY_CLI_FORCE_FILE_TOKEN_STORAGE")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("DISABLE_TELEMETRY", "1")
        .env("DISABLE_ERROR_REPORTING", "1")
        .env("DO_NOT_TRACK", "1")
        .env("AGY_CLI_DISABLE_TELEMETRY", "true")
        .env("GEMINI_TELEMETRY_ENABLED", "false");
    if provider == "codex" {
        for setting in [
            "check_for_update_on_startup=false",
            "analytics.enabled=false",
            "web_search=\"disabled\"",
            "features.shell_tool=false",
            "features.apps=false",
            "features.hooks=false",
            "mcp_servers={}",
            "notify=[]",
        ] {
            command.args(["-c", setting]);
        }
    }
    true
}

pub(super) const GUIDANCE:&str = "Respond to the supplied conversation only. Do not use tools, inspect files, execute commands, browse or delegate.";

/// Verification still exercises actual streaming, sessions, account reads and the
/// CLI transports. Keep external actions and unrestricted execution out of this mode.
pub(super) fn chat_command(
    cmd: &mut tokio::process::Command,
    request: &crate::providers::RunRequest,
    runtime: &Path,
) -> Result<(), String> {
    let provider = request.agent.provider.as_str();
    if !account(provider) {
        return Err(REFUSED.into());
    }
    match provider {
        "codex" => {
            cmd.args(["app-server", "--stdio"]);
        }
        "claude" => claude_command(cmd, request)?,
        "gemini" => {
            crate::providers::prepare_gemini_agent(runtime)?;
            cmd.args(["acp", "--agent", "agent-studio-chat"]);
        }
        _ => return Err(REFUSED.into()),
    }
    Ok(())
}

pub(super) fn literal_compact(request: &crate::providers::RunRequest) -> bool {
    request.compact
        && request.agent.provider == "claude"
        && request.messages.last().is_some_and(|m| {
            m.role == "user"
                && m.text == "/compact"
                && m.skills.is_empty()
                && m.images.is_empty()
                && m.mentions.is_empty()
                && m.artifacts.is_empty()
                && m.visualizations.is_empty()
                && m.interim.is_empty()
        })
}

fn claude_command(
    cmd: &mut tokio::process::Command,
    request: &crate::providers::RunRequest,
) -> Result<(), String> {
    // Safe mode suppresses custom commands. --disable-slash-commands
    // additionally suppresses Claude's own /compact. Permit only that
    // exact input in a separate, tool-free process on an existing session.
    if request.compact {
        if !literal_compact(request)
            || request
                .native_session
                .as_ref()
                .is_none_or(|session| !session.resumed)
            || !request.tools_enabled()
        {
            return Err("Use Compact context on an existing test chat.".into());
        }
    } else {
        cmd.arg("--disable-slash-commands");
    }
    cmd.args([
        "--safe-mode",
        "--strict-mcp-config",
        "--tools",
        "",
        "--permission-mode",
        "dontAsk",
        "--replay-user-messages",
        "--settings",
        &json!({"disableAllHooks":true,"cleanupPeriodDays":crate::retention::DAYS}).to_string(),
    ]);
    Ok(())
}

pub(super) fn allows(command: &str) -> bool {
    matches!(
        command,
        "get_installation"
            | "prepare_installed_workspace"
            | "app_session"
            | "native_window"
            | "native_reload"
            | "load_workspace"
            | "open_workspace"
            | "read_workspace_chats"
            | "read_saved_chats"
            | "unsynced_chats"
            | "save_workspace"
            | "stage_workspace_chats"
            | "save_workspace_patch"
            | "load_drafts"
            | "save_drafts"
            | "store_chat_image"
            | "read_chat_image"
            | "native_resource"
            | "detect_connection"
            | "list_models"
            | "read_usage"
            | "live_account_updates"
            | "run_agent"
            | "live_runs"
            | "follow_run"
            | "steer_run"
            | "cancel_run"
            | "answer_question"
            | "manage_elicitation"
            | "release_conversation"
            | "background_work"
            | "installed_fonts"
            | "desktop_notification_settings"
            | "shutdown_watch"
    )
}

pub(super) fn validate(command: &str, args: &Value) -> Result<(), String> {
    if command == "native_resource" && args["scheme"] != "studio-image" {
        return Err("Only chat images are available in this profile.".into());
    }
    if matches!(
        command,
        "run_agent" | "list_models" | "read_usage" | "detect_connection"
    ) {
        let provider = if command == "run_agent" {
            &args["request"]["agent"]["provider"]
        } else {
            &args["provider"]
        };
        if !matches!(provider.as_str(), Some("codex" | "claude" | "gemini"))
            || !args["connectionId"]
                .as_str()
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        {
            return Err(REFUSED.into());
        }
    }
    if command == "run_agent" {
        let request = &args["request"];
        if !request["conversationId"]
            .as_str()
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
            || args["job"] == true
            || [
                "location",
                "nativeSession",
                "mission",
                "workflow",
                "takeOver",
                "review",
                "goal",
            ]
            .iter()
            .any(|key| !request[key].is_null())
            || request["workflowAssistant"] == true
            || request["accountSwitch"] == true
            || request["forkedFrom"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
            || request["messages"].as_array().is_some_and(|messages| {
                messages
                    .iter()
                    .any(|msg| msg["skills"].as_array().is_some_and(|a| !a.is_empty()))
            })
        {
            return Err("Use a Standalone chat in this installed CLI test profile.".into());
        }
    }
    Ok(())
}

/// Run on the same FIFO storage worker as all other workspace writes. A second
/// bootstrap cannot replace an existing installation's conversations or identities.
pub(super) async fn prepare_workspace(app: AppHandle, args: &Value) -> Result<Value, String> {
    let providers = args["providers"]
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or("Choose the providers to verify.")?;
    if crate::load_workspace(app.clone()).await?.is_some() {
        return Err("This workspace is already initialized.".into());
    }
    let local = crate::get_installation(app.clone()).await?;
    let mut fleet = json!({
        "computers":[{"id":local.computer_id,"name":"Local"}],
        "environments":[{"id":local.id,"computerId":local.computer_id,"name":"Local","platform":local.platform}],
        "accounts":[],"connections":[]
    });
    let mut preferences = json!({"lastProvider":providers[0],"connectionByProvider":{},
        "modelByProvider":{},"reasoningByProvider":{}});
    for item in providers {
        let (provider, name) = match item.as_str() {
            Some("codex") => ("codex", "Codex"),
            Some("claude") => ("claude", "Claude"),
            Some("gemini") => ("gemini", "Gemini"),
            _ => return Err("Invalid local provider.".into()),
        };
        if !preferences["connectionByProvider"][provider].is_null() {
            return Err("A terminal login is already selected for this provider.".into());
        }
        let account = uuid::Uuid::new_v4();
        let id = uuid::Uuid::new_v4();
        fleet["accounts"].as_array_mut().unwrap().push(json!({
            "id":account,"provider":provider,"name":name,"purpose":"personal"
        }));
        fleet["connections"].as_array_mut().unwrap().push(json!({
            "id":id,"environmentId":local.id,"accountId":account,
            "profile":"existing","sharedContext":"none"
        }));
        preferences["connectionByProvider"][provider] = json!(id);
    }
    let workspace = json!({"version":3,"preferences":preferences,"fleet":fleet,"conversations":[]});
    crate::save_workspace(app, workspace.clone()).await?;
    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::RunRequest;

    fn request(text: &str, compact: bool) -> RunRequest {
        serde_json::from_value(json!({
            "runId":uuid::Uuid::new_v4(),
            "agent":{"provider":"claude","model":"haiku","instructions":""},
            "messages":[{"role":"user","text":text}],
            "compact":compact,
        }))
        .unwrap()
    }

    #[test]
    fn installed_compaction_requires_the_literal_control_and_a_bound_session() {
        assert!(literal_compact(&request("/compact", true)));
        for prompt in [
            "/compact notes",
            "/compact\n/help",
            " /compact",
            "/help",
            "text",
        ] {
            assert!(!literal_compact(&request(prompt, true)));
        }
        let mut ordinary = request("/compact", false);
        assert!(!literal_compact(&ordinary));
        let mut cmd = tokio::process::Command::new("unused");
        claude_command(&mut cmd, &ordinary).unwrap();
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|arg| arg.to_str().unwrap())
            .collect();
        for flag in [
            "--safe-mode",
            "--strict-mcp-config",
            "--disable-slash-commands",
        ] {
            assert!(args.contains(&flag));
        }
        assert!(args.windows(2).any(|p| p == ["--tools", ""]));
        assert!(args
            .windows(2)
            .any(|p| p == ["--permission-mode", "dontAsk"]));
        ordinary.compact = true;
        assert!(claude_command(&mut cmd, &ordinary).is_err());
        ordinary.messages[0].role = "assistant".into();
        assert!(!literal_compact(&ordinary));
        ordinary.messages[0].role = "user".into();
        ordinary.agent.provider = "codex".into();
        assert!(!literal_compact(&ordinary));
    }
}
