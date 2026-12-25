//! Accounts and the CLIs they run on: finding them and their logins, signing in, their models and
//! usage, the CLIs' updates, this installation and its WSL distributions.
use super::{arguments, entries, json, Answer, Call, Entry};
use crate::{
    cli_updates, folders, live_usage, panics, profiles, providers, requests, sends, server,
    sign_in, wsl, App,
};

pub(super) const CALLS: &[Entry] = entries![
    Reads detect_providers,
    Reads detect_connection,
    Reads detect_environment_login,
    Reads list_models,
    Reads read_usage,
    Reads live_account_updates,
    Acts manage_account,
    Acts sign_in,
    Reads sign_ins,
    Acts sign_in_code,
    Reads cancel_sign_in,
    Reads cli_update_status,
    Reads set_cli_auto_update,
    Acts check_cli_updates,
    Acts install_cli,
    Acts share_claude_files,
    Reads get_installation,
    Reads discover_wsl,
    Acts set_wsl_running,
    Reads inspect_environment_clis,
];

async fn detect_providers(_app: App, _call: Call) -> Result<Answer, String> {
    let (a, b, c) = tokio::join!(
        providers::detect_one("codex"),
        providers::detect_one("claude"),
        providers::detect_one("gemini")
    );
    json(Ok(vec![a, b, c]))
}

async fn detect_connection(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, provider: String, connection_id: String);
    json(sends::accounts::check(&app, &provider, Some(&connection_id)).await)
}

/// Read-only check of one environment's existing CLI login, used before a connection exists so the
/// app can tell whether that login is already connected through another profile.
async fn detect_environment_login(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, provider: String, environment_id: String);
    let profile = profiles::environment_profile(&app, &provider, &environment_id)?;
    json(Ok(profiles::scope(
        profile,
        providers::detect_one(&provider),
    )
    .await))
}

async fn list_models(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, provider: Option<String>, connection_id: Option<String>);
    let provider = provider.as_deref().unwrap_or("codex");
    json(requests::models(&app, provider, connection_id.as_deref()).await)
}

async fn read_usage(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        model: String,
        force: bool,
        connection_id: Option<String>,
    );
    json(requests::usage(app, &provider, &model, force, connection_id.as_deref()).await)
}

async fn live_account_updates(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(app.state::<live_usage::LiveUsage>().snapshots()))
}

async fn manage_account(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, connection_id: String, input: live_usage::Action);
    json(requests::account(&app, &connection_id, input).await)
}

/// Signs in to the selected profile's CLI. Claude Code and Codex sign in without a terminal: their
/// sign-in page opens in the browser, and interfaces follow the sign-in through `sign_in::EVENT`
/// until the CLI reports its end. Antigravity keeps its terminal and returns no sign-in to follow.
async fn sign_in(app: App, call: Call) -> Result<Answer, String> {
    arguments!(
        call,
        provider: String,
        connection_id: Option<String>,
        remote: Option<bool>,
    );
    json(requests::sign_in(app, provider, connection_id, remote.unwrap_or(false)).await)
}

/// The sign-ins waiting for the browser, for an interface that opens or reloads.
async fn sign_ins(app: App, _call: Call) -> Result<Answer, String> {
    json(Ok(app.state::<sign_in::SignIns>().list()))
}

/// Sends the code a Claude sign-in page showed to the CLI waiting for it.
async fn sign_in_code(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, id: String, code: String);
    let sign_ins = app.state::<sign_in::SignIns>();
    json(sign_ins.code(&id, &code, &sign_in::notifier(&app)).await)
}

async fn cancel_sign_in(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, id: String);
    app.state::<sign_in::SignIns>().cancel(&id);
    json(Ok(()))
}

async fn cli_update_status(app: App, _call: Call) -> Result<Answer, String> {
    json(cli_updates::cli_update_status(app).await)
}

async fn set_cli_auto_update(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, provider: String, automatic: bool);
    json(cli_updates::set_cli_auto_update(app, provider, automatic).await)
}

/// Checks every installation now, including a WSL distribution the automatic check skipped because
/// it was not running.
async fn check_cli_updates(app: App, _call: Call) -> Result<Answer, String> {
    json(cli_updates::check_cli_updates(app).await)
}

/// Installs Claude Code or Codex inside one of this computer's WSL distributions.
async fn install_cli(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, provider: String, environment_id: String);
    json(cli_updates::install_cli(app, provider, environment_id).await)
}

/// Asks Windows to link the shared files of every profile that still lacks them, as Allow in
/// Connections does.
async fn share_claude_files(app: App, _call: Call) -> Result<Answer, String> {
    json(share_files(&app, true).await)
}

/// Asks Windows once to link the two shared files of every separate profile on this computer that
/// shares its directory of its agent and still lacks them (`linking`): Claude's settings.json and
/// CLAUDE.md, Codex's config.toml and AGENTS.md. An automatic request asks at most once per profile
/// in a run of the app; an explicit one, as Allow in Connections makes, asks again. The request
/// belongs to the window of the interface the app runs in, where it has one.
pub async fn share_files(app: &App, explicit: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use crate::{context, linking};
        static ASKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        static ASKED: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
        let _one = ASKING.lock().await;
        let mut pending: Vec<(&'static linking::Shared, std::path::PathBuf, Vec<String>)> = vec![];
        for (kind, id, root) in profiles::directory_sharing(app)? {
            let Some(source) = context::native_default_root(kind.provider) else {
                continue;
            };
            if linking::ensure_of(kind, root.clone(), source.clone()).await
                != linking::State::NeedsPermission
            {
                continue;
            }
            let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
            if explicit || !asked.contains(&root) {
                asked.push(root);
                match pending
                    .iter_mut()
                    .find(|(seen, ..)| seen.provider == kind.provider)
                {
                    Some((_, _, ids)) => ids.push(id),
                    None => pending.push((kind, source, vec![id])),
                }
            }
        }
        if pending.is_empty() {
            return Ok(());
        }
        let owner = app.interface().window_handle().unwrap_or(0);
        let result = panics::spawn_blocking(move || linking::request_permission(&pending, owner))
            .await
            .map_err(|_| "Could not ask Windows for permission")?;
        // Whatever Windows allowed is each profile's state for this run from now on.
        for (kind, _, root) in profiles::directory_sharing(app)? {
            if let Some(source) = context::native_default_root(kind.provider) {
                linking::ensure_of(kind, root, source).await;
            }
        }
        result
    }
    #[cfg(not(windows))]
    {
        let _ = (app, explicit);
        Ok(())
    }
}

async fn get_installation(app: App, _call: Call) -> Result<Answer, String> {
    let mut installation = panics::spawn_blocking(move || profiles::installation(&app))
        .await
        .map_err(|_| "Cannot read the installation identity")??;
    installation.server = server::active();
    json(Ok(installation))
}

async fn discover_wsl(app: App, _call: Call) -> Result<Answer, String> {
    json(wsl::discover(&profiles::installation(&app)?.id).await)
}

/// Starts the WSL distribution an environment is, or ends all that runs in it.
async fn set_wsl_running(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String, running: bool);
    let distribution = folders::environment_distribution(&app, &environment_id)?;
    let distribution = distribution.ok_or("This computer is no WSL distribution.")?;
    json(wsl::set_running(&distribution, running).await)
}

async fn inspect_environment_clis(app: App, call: Call) -> Result<Answer, String> {
    arguments!(call, environment_id: String);
    json(
        match folders::environment_distribution(&app, &environment_id)? {
            Some(distribution) => wsl::installations(&distribution).await,
            None => Ok(providers::native_installations()),
        },
    )
}
