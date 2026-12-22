//! This computer and its accounts in the workspace's registry of computers and accounts (`fleet`),
//! which a window kept as it started and as it found the CLIs here (`registerInstallation` in
//! src/lib/fleet.ts, `ensureEnvironmentConnections` in src/lib/locations.ts, `refresh` in
//! src/routes/+page.svelte): a server with no window registers itself as it starts, then looks at
//! its CLIs and accounts, and again every five minutes while it runs nothing, adding the login of a
//! CLI no account of its agent connects here yet. The other devices see it and its accounts so, and
//! send it only to an account its heartbeat says is signed in, which these looks keep fresh.
//!
//! A server's WSL distributions are not looked at: Windows found and registered those through its
//! window (`registerWslEnvironments`), and a server is the computer that has none.
use crate::{
    chats,
    profiles::Installation,
    relay_sync::json::{list, text},
    sends::{accounts, places},
    workspace_file::Edited,
    App,
};
use serde_json::{json, Value};
use std::{collections::HashMap, time::Duration};

/// How often a server that runs nothing looks at its CLIs and accounts again.
const EVERY: Duration = Duration::from_secs(5 * 60);

/// What a CLI reports of its login, as Connections recognises one already connected elsewhere
/// (`loginIdentity` in src/lib/locations.ts): only an account it names counts.
fn identity(status: &crate::providers::ProviderStatus) -> Option<String> {
    if status.auth == "unknown" || status.auth == "login" {
        return None;
    }
    let account = status.account.as_deref()?.trim();
    (!account.is_empty()).then(|| account.to_owned())
}

/// The logins this computer's CLIs and accounts report (`LoginIdentities`).
#[derive(Default)]
pub(super) struct Identities {
    /// By environment and agent, its CLI's own login.
    pub logins: HashMap<(String, String), String>,
    /// By account connection.
    pub connections: HashMap<String, String>,
}

/// Registers this computer in the registry as the window did with each start: its environment,
/// and its computer when the registry has none of its id (`registerInstallation`).
pub(super) fn register_installation(fleet: &mut Value, installation: &Installation) {
    if !fleet.is_object() {
        *fleet = json!({});
    }
    for kind in ["computers", "environments", "accounts", "connections"] {
        if !fleet[kind].is_array() {
            fleet[kind] = json!([]);
        }
    }
    // As the window reads it: an empty one is none.
    let distribution = installation
        .distribution
        .as_deref()
        .filter(|distribution| !distribution.is_empty());
    if let Some(existing) = fleet["environments"]
        .as_array_mut()
        .and_then(|environments| {
            environments
                .iter_mut()
                .find(|environment| text(environment, "id") == Some(installation.id.as_str()))
        })
        .and_then(Value::as_object_mut)
    {
        if let Some(distribution) = distribution {
            existing.insert("distribution".into(), distribution.into());
            if existing.get("name").and_then(Value::as_str) == Some("WSL") {
                existing.insert("name".into(), format!("WSL \u{b7} {distribution}").into());
            }
        }
        existing.remove("discoveredOn");
        reconcile_discovered_wsl(fleet);
        return;
    }
    let computers = list(fleet, "computers");
    if !computers
        .iter()
        .any(|computer| text(computer, "id") == Some(installation.computer_id.as_str()))
    {
        push(
            fleet,
            "computers",
            json!({"id": installation.computer_id, "name": installation.name}),
        );
    }
    let name = match installation.platform.as_str() {
        "wsl" => match distribution {
            Some(distribution) => format!("WSL \u{b7} {distribution}"),
            None => "WSL".into(),
        },
        "windows" => "Windows".into(),
        "macos" => "macOS".into(),
        "preview" => "Browser preview".into(),
        _ => "Linux".into(),
    };
    let mut environment = json!({
        "id": installation.id,
        "computerId": installation.computer_id,
        "name": name,
        "platform": installation.platform,
    });
    if let Some(distribution) = distribution {
        environment["distribution"] = distribution.into();
    }
    push(fleet, "environments", environment);
}

fn push(fleet: &mut Value, kind: &str, item: Value) {
    if let Some(items) = fleet[kind].as_array_mut() {
        items.push(item);
    }
}

/// Leaves out a WSL distribution Windows found where the distribution registered itself since, and
/// no account connects to the one found (`reconcileDiscoveredWsl`).
fn reconcile_discovered_wsl(fleet: &mut Value) {
    let environments = list(fleet, "environments").to_vec();
    let connections = list(fleet, "connections");
    let lower = |value: &Value| text(value, "distribution").map(str::to_lowercase);
    let kept: Vec<Value> = environments
        .iter()
        .filter(|candidate| {
            text(candidate, "discoveredOn").is_none()
                || connections
                    .iter()
                    .any(|connection| text(connection, "environmentId") == text(candidate, "id"))
                || !environments.iter().any(|environment| {
                    text(environment, "discoveredOn").is_none()
                        && text(environment, "platform") == Some("wsl")
                        && text(environment, "computerId") == text(candidate, "computerId")
                        && lower(environment) == lower(candidate)
                })
        })
        .cloned()
        .collect();
    fleet["environments"] = Value::Array(kept);
}

/// The agent an account connection is of.
fn provider_of<'a>(fleet: &'a Value, connection: &Value) -> Option<&'a str> {
    let account = text(connection, "accountId")?;
    list(fleet, "accounts")
        .iter()
        .find(|candidate| text(candidate, "id") == Some(account))
        .and_then(|found| text(found, "provider"))
}

/// Whether an account of this agent is connected on the environment (`environmentOffers`).
fn offers(fleet: &Value, environment: &str, provider: &str) -> bool {
    list(fleet, "connections").iter().any(|connection| {
        text(connection, "environmentId") == Some(environment)
            && provider_of(fleet, connection) == Some(provider)
    })
}

/// Registers each found CLI's own login as an account connection while the environment has no
/// account of its agent yet (`ensureEnvironmentConnections`): one already connected there keeps the
/// login out for good, however the terminal signs in later. A login another environment connects
/// joins that account's name, and a default name left by a removed login is taken again. Answers
/// how many it added. `new_id` makes each id.
pub(super) fn ensure_environment_connections(
    fleet: &mut Value,
    environment_id: &str,
    detected: &[String],
    identities: &Identities,
    new_id: &mut dyn FnMut() -> String,
) -> usize {
    let Some(environment) = list(fleet, "environments")
        .iter()
        .find(|candidate| text(candidate, "id") == Some(environment_id))
        .cloned()
    else {
        return 0;
    };
    let discovered_on = text(&environment, "discoveredOn").map(str::to_owned);
    let mut added = 0;
    for provider in detected {
        let provider = provider.as_str();
        if text(&environment, "platform") == Some("wsl")
            && discovered_on.is_some()
            && provider == "gemini"
        {
            continue;
        }
        if offers(fleet, environment_id, provider) {
            continue;
        }
        if discovered_on
            .as_deref()
            .is_some_and(|host| offers(fleet, host, provider))
        {
            continue;
        }
        let login = identities
            .logins
            .get(&(environment_id.to_owned(), provider.to_owned()));
        let matched = login.and_then(|login| {
            list(fleet, "connections")
                .iter()
                .find(|connection| {
                    text(connection, "environmentId") != Some(environment_id)
                        && provider_of(fleet, connection) == Some(provider)
                        && text(connection, "id").and_then(|id| identities.connections.get(id))
                            == Some(login)
                })
                .and_then(|connection| text(connection, "accountId"))
                .map(str::to_owned)
        });
        let name = format!(
            "{} CLI login",
            match provider {
                "codex" => "Codex",
                "claude" => "Claude",
                _ => "Gemini",
            }
        );
        let accounts = list(fleet, "accounts");
        let connections = list(fleet, "connections");
        let existing = accounts
            .iter()
            .find(|account| matched.is_some() && text(account, "id") == matched.as_deref())
            .or_else(|| {
                accounts.iter().find(|account| {
                    text(account, "provider") == Some(provider)
                        && text(account, "name") == Some(name.as_str())
                        && !connections
                            .iter()
                            .any(|connection| text(connection, "accountId") == text(account, "id"))
                })
            })
            .and_then(|account| text(account, "id"))
            .map(str::to_owned);
        let account = match existing {
            Some(account) => account,
            None => {
                let account = new_id();
                push(
                    fleet,
                    "accounts",
                    json!({"id": account, "name": name, "provider": provider, "purpose": "personal"}),
                );
                account
            }
        };
        push(
            fleet,
            "connections",
            json!({
                "id": new_id(),
                "environmentId": environment_id,
                "accountId": account,
                "profile": "existing",
            }),
        );
        added += 1;
    }
    added
}

fn uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Registers this computer in the saved registry, as the window's start did before anything else:
/// the registry as it was saved, and as it is now.
pub(super) async fn register(
    app: &App,
    installation: &Installation,
) -> Result<(Value, Value), String> {
    let installation = installation.clone();
    let registered = chats::change_own(app, None, chats::By::App, move |_, index| {
        let mut index = index.clone();
        let before = index.get("fleet").cloned().unwrap_or(Value::Null);
        let mut after = before.clone();
        register_installation(&mut after, &installation);
        index.insert("fleet".into(), after.clone());
        Ok((
            Edited {
                text: None,
                index: Some(index),
            },
            (before, after),
        ))
    })
    .await?;
    match registered {
        Some(fleets) => Ok(fleets),
        // A workspace the app cannot change, such as one of an early release with images still
        // inside it: the start's changes read the registry as saved.
        None => {
            let fleet = saved_fleet(app);
            Ok((fleet.clone(), fleet))
        }
    }
}

fn saved_fleet(app: &App) -> Value {
    app.path()
        .app_local_data_dir()
        .ok()
        .and_then(|root| crate::saved::fleet(&root, "", "").ok())
        .unwrap_or(Value::Null)
}

/// Looks at this computer's CLIs and accounts, as the window's start and its server look did: each
/// account connected here is checked, and the login of a CLI found here that no account of its agent
/// connects yet joins the registry, then is checked too.
pub(super) async fn look(app: &App, installation: &Installation) -> Result<usize, String> {
    let host = installation.id.clone();
    let found = crate::panics::spawn_blocking(crate::providers::native_installations)
        .await
        .map_err(|_| "Cannot look for the CLIs")?;
    let detected: Vec<String> = found
        .into_iter()
        .filter(|cli| cli.path.is_some())
        .map(|cli| cli.id)
        .collect();
    let mut identities = Identities::default();
    let (codex, claude, gemini) = tokio::join!(
        crate::providers::detect_one("codex"),
        crate::providers::detect_one("claude"),
        crate::providers::detect_one("gemini")
    );
    for status in [codex, claude, gemini] {
        if let Some(login) = identity(&status) {
            identities.logins.insert((host.clone(), status.id), login);
        }
    }
    // Connected accounts report their own logins first, so a terminal login of an account connected
    // elsewhere here joins its name rather than a new one.
    for (connection, status) in check(app, &host, |_| true).await {
        if let Some(login) = identity(&status) {
            identities.connections.insert(connection, login);
        }
    }
    let added = chats::change_own(app, None, chats::By::App, move |_, index| {
        let mut index = index.clone();
        let mut fleet = index.get("fleet").cloned().unwrap_or(Value::Null);
        let added =
            ensure_environment_connections(&mut fleet, &host, &detected, &identities, &mut uuid);
        if added > 0 {
            index.insert("fleet".into(), fleet);
        }
        Ok((
            Edited {
                text: None,
                index: (added > 0).then_some(index),
            },
            added,
        ))
    })
    .await?
    .unwrap_or(0);
    if added > 0 {
        let accounts = &app.state::<crate::sends::Sends>().inner().accounts;
        check(app, &installation.id, |connection| {
            accounts.status(connection).is_none()
        })
        .await;
    }
    Ok(added)
}

/// Checks the accounts this computer connects that `which` names, four at a time as a window did
/// with each CLI, and answers what each reported.
async fn check(
    app: &App,
    host: &str,
    which: impl Fn(&str) -> bool,
) -> Vec<(String, crate::providers::ProviderStatus)> {
    let fleet = saved_fleet(app);
    let own: Vec<(String, String)> = list(&fleet, "connections")
        .iter()
        .filter(|connection| {
            text(connection, "environmentId")
                .is_some_and(|environment| places::execution_host(&fleet, environment) == host)
        })
        .filter_map(|connection| {
            let id = text(connection, "id")?;
            let provider = provider_of(&fleet, connection)?;
            which(id).then(|| (id.to_owned(), provider.to_owned()))
        })
        .collect();
    let mut found = Vec::new();
    for batch in own.chunks(4) {
        let checks = batch.iter().map(|(connection, provider)| {
            let (app, connection, provider) = (app.clone(), connection.clone(), provider.clone());
            crate::runtime::spawn(async move {
                let status = accounts::check(&app, &provider, Some(&connection)).await;
                status.ok().map(|status| (connection, status))
            })
        });
        for check in checks.collect::<Vec<_>>() {
            if let Ok(Some(checked)) = check.await {
                found.push(checked);
            }
        }
    }
    found
}

/// Looks at this computer's CLIs and accounts now, then every five minutes while it runs nothing for
/// itself or another device, for the app's life.
pub(super) fn keep_looking(app: &App, installation: Installation) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        loop {
            // A look that fails or panics is followed by the next (panics.rs).
            let _ = crate::panics::caught(look(&app, &installation)).await;
            loop {
                tokio::time::sleep(EVERY).await;
                if idle(&app) {
                    break;
                }
            }
        }
    });
}

/// Whether this computer runs no reply and no request of another device's.
fn idle(app: &App) -> bool {
    let runs = app.state::<crate::runner::Runs>();
    runs.0.lock().is_ok_and(|runs| runs.is_empty())
        && app
            .try_state::<crate::devices::Devices>()
            .is_none_or(|devices| devices.work().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installation(id: &str, platform: &str, distribution: Option<&str>) -> Installation {
        Installation {
            id: id.into(),
            computer_id: format!("computer-{id}"),
            name: "VPS".into(),
            platform: platform.into(),
            distribution: distribution.map(str::to_owned),
            server: true,
        }
    }

    fn counter() -> impl FnMut() -> String {
        let mut made = 0;
        move || {
            made += 1;
            format!("new-{made}")
        }
    }

    #[test]
    fn registers_a_computer_once_and_names_its_environment_by_its_system() {
        let mut fleet = Value::Null;
        register_installation(&mut fleet, &installation("server", "linux", None));
        assert_eq!(
            fleet,
            json!({
                "computers": [{"id": "computer-server", "name": "VPS"}],
                "environments": [{"id": "server", "computerId": "computer-server", "name": "Linux", "platform": "linux"}],
                "accounts": [],
                "connections": [],
            })
        );
        let registered = fleet.clone();
        register_installation(&mut fleet, &installation("server", "linux", None));
        assert_eq!(fleet, registered);
        // Another environment of a known computer joins it.
        let mut wsl = installation("ubuntu", "wsl", Some("Ubuntu"));
        wsl.computer_id = "computer-server".into();
        register_installation(&mut fleet, &wsl);
        assert_eq!(list(&fleet, "computers").len(), 1);
        assert_eq!(fleet["environments"][1]["name"], "WSL \u{b7} Ubuntu");
        assert_eq!(fleet["environments"][1]["distribution"], "Ubuntu");
        for (platform, name) in [
            ("windows", "Windows"),
            ("macos", "macOS"),
            ("preview", "Browser preview"),
        ] {
            let mut alone = Value::Null;
            register_installation(&mut alone, &installation("x", platform, None));
            assert_eq!(alone["environments"][0]["name"], name);
        }
    }

    #[test]
    fn a_distribution_windows_found_becomes_the_one_registered() {
        let mut fleet = json!({
            "computers": [{"id": "pc", "name": "Desk"}],
            "environments": [
                {"id": "windows", "computerId": "pc", "name": "Windows", "platform": "windows"},
                {"id": "found", "computerId": "pc", "name": "WSL", "platform": "wsl", "discoveredOn": "windows"},
                {"id": "kept", "computerId": "pc", "name": "WSL · Debian", "platform": "wsl", "distribution": "debian", "discoveredOn": "windows"},
                {"id": "unused", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl", "distribution": "ubuntu", "discoveredOn": "windows"},
            ],
            "accounts": [{"id": "a", "name": "Work", "provider": "claude", "purpose": "work"}],
            "connections": [{"id": "c", "environmentId": "kept", "accountId": "a", "profile": "isolated"}],
        });
        let mut found = installation("found", "wsl", Some("Ubuntu"));
        found.computer_id = "pc".into();
        register_installation(&mut fleet, &found);
        let environments = list(&fleet, "environments");
        let ids: Vec<&str> = environments.iter().filter_map(|e| text(e, "id")).collect();
        // The registered one takes the distribution's name; the other copy of Ubuntu that Windows
        // found and no account uses goes, and one an account connects to stays.
        assert_eq!(ids, ["windows", "found", "kept"]);
        assert_eq!(environments[1]["name"], "WSL \u{b7} Ubuntu");
        assert!(environments[1].get("discoveredOn").is_none());
    }

    fn fleet_with(connections: Value, accounts: Value) -> Value {
        json!({
            "computers": [{"id": "pc", "name": "VPS"}, {"id": "desk", "name": "Desk"}],
            "environments": [
                {"id": "server", "computerId": "pc", "name": "Linux", "platform": "linux"},
                {"id": "windows", "computerId": "desk", "name": "Windows", "platform": "windows"},
            ],
            "accounts": accounts,
            "connections": connections,
        })
    }

    #[test]
    fn adds_a_found_cli_s_login_while_no_account_of_its_agent_connects_here() {
        let mut fleet = fleet_with(json!([]), json!([]));
        let detected = ["codex".to_owned(), "claude".to_owned()];
        let added = ensure_environment_connections(
            &mut fleet,
            "server",
            &detected,
            &Identities::default(),
            &mut counter(),
        );
        assert_eq!(added, 2);
        assert_eq!(
            fleet["accounts"],
            json!([
                {"id": "new-1", "name": "Codex CLI login", "provider": "codex", "purpose": "personal"},
                {"id": "new-3", "name": "Claude CLI login", "provider": "claude", "purpose": "personal"},
            ])
        );
        assert_eq!(
            fleet["connections"],
            json!([
                {"id": "new-2", "environmentId": "server", "accountId": "new-1", "profile": "existing"},
                {"id": "new-4", "environmentId": "server", "accountId": "new-3", "profile": "existing"},
            ])
        );
        // Once connected, never again.
        let again = fleet.clone();
        assert_eq!(
            ensure_environment_connections(
                &mut fleet,
                "server",
                &detected,
                &Identities::default(),
                &mut counter()
            ),
            0
        );
        assert_eq!(fleet, again);
        // An environment the registry does not hold gets nothing.
        assert_eq!(
            ensure_environment_connections(
                &mut fleet,
                "gone",
                &detected,
                &Identities::default(),
                &mut counter()
            ),
            0
        );
    }

    #[test]
    fn a_login_connected_elsewhere_joins_its_account_and_a_left_name_is_taken_again() {
        let accounts = json!([
            {"id": "work", "name": "Work", "provider": "claude", "purpose": "work"},
            {"id": "left", "name": "Codex CLI login", "provider": "codex", "purpose": "personal"},
        ]);
        let connections = json!([{"id": "desk-work", "environmentId": "windows", "accountId": "work", "profile": "isolated"}]);
        let mut fleet = fleet_with(connections, accounts);
        let mut identities = Identities::default();
        identities
            .logins
            .insert(("server".into(), "claude".into()), "me@example.com".into());
        identities
            .connections
            .insert("desk-work".into(), "me@example.com".into());
        let detected = ["codex".to_owned(), "claude".to_owned()];
        ensure_environment_connections(
            &mut fleet,
            "server",
            &detected,
            &identities,
            &mut counter(),
        );
        assert_eq!(list(&fleet, "accounts").len(), 2);
        assert_eq!(
            fleet["connections"][1],
            json!({"id": "new-1", "environmentId": "server", "accountId": "left", "profile": "existing"})
        );
        assert_eq!(
            fleet["connections"][2],
            json!({"id": "new-2", "environmentId": "server", "accountId": "work", "profile": "existing"})
        );
    }

    #[test]
    fn only_an_account_a_cli_names_is_a_login() {
        let status = |auth: &str, account: Option<&str>| crate::providers::ProviderStatus {
            id: "claude".into(),
            installed: true,
            version: None,
            auth: auth.into(),
            detail: String::new(),
            location: None,
            account: account.map(str::to_owned),
            sharing: None,
            sharing_permission: false,
        };
        assert_eq!(
            identity(&status("ready", Some(" me@example.com "))).as_deref(),
            Some("me@example.com")
        );
        assert_eq!(identity(&status("ready", Some("  "))), None);
        assert_eq!(identity(&status("ready", None)), None);
        assert_eq!(identity(&status("login", Some("me@example.com"))), None);
        assert_eq!(identity(&status("unknown", Some("me@example.com"))), None);
    }
}
