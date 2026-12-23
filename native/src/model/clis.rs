//! The CLIs of this computer and of the WSL distributions it runs: which agents have one, where, and
//! the accounts that come with them (`refresh` in src/routes/+page.svelte). A look finds the
//! distributions, lists their CLIs and checks their logins; a CLI's own login becomes an account
//! while its agent has none there, and the accounts of Windows join its distributions. It is done as
//! the window opens and comes back in front, and when the user asks, whatever page shows.
use super::{
    accounts::{Accounts, ProviderStatus},
    fleet::{self, Discovery, identity, registry},
    message::Provider,
    settings::Environment,
    workspace::{Told, Workspace, new_id},
};
use crate::client::{Client, Host};
use agent_studio_core::server::{self, Identities};
use futures::{
    FutureExt,
    future::{Shared, join_all},
};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, SharedString, Task, WeakEntity,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// The CLI of an agent, and where it is if it is installed (`CliInstallation`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Installed {
    pub id: SharedString,
    #[serde(default)]
    pub path: Option<SharedString>,
}

/// The CLIs of an environment, as the last look found them (`CliInventory`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    /// None until a look answered.
    pub entries: Option<Vec<Installed>>,
    /// Why the last look found nothing out.
    pub error: Option<SharedString>,
    pub checking: bool,
}

impl Inventory {
    pub fn entry(&self, provider: Provider) -> Option<&Installed> {
        let mut entries = self.entries.iter().flatten();
        entries.find(|entry| entry.id == provider.id())
    }
}

/// A look ended, whatever it found.
pub struct Looked;

impl EventEmitter<Looked> for Clis {}

type Work = Shared<Task<()>>;
/// The CLI of an agent in an environment.
type Place = (SharedString, Provider);

pub struct Clis {
    client: Client,
    workspace: Entity<Workspace>,
    accounts: Entity<Accounts>,
    inventories: HashMap<SharedString, Inventory>,
    /// The WSL distributions Windows has, once it answered.
    pub found: Option<Discovery>,
    /// Why they could not be found, or what Windows warns of.
    pub trouble: Option<SharedString>,
    finding: Option<Work>,
    looking: Option<Work>,
    /// What the logins of the CLIs inside the distributions said, for this start of the app.
    logins: HashMap<Place, ProviderStatus>,
    installing: HashSet<Place>,
    install_errors: HashMap<Place, SharedString>,
    /// Windows is being asked to let the accounts share its two files (`shareClaudeFiles`).
    pub allowing: bool,
    pub allow_error: Option<SharedString>,
}

impl Clis {
    pub fn new(
        client: &Client,
        workspace: &Entity<Workspace>,
        accounts: &Entity<Accounts>,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(workspace, |clis, _, told, cx| {
                if *told == Told::Opened {
                    drop(clis.look(false, cx));
                }
            })
            .detach();
            Self {
                client: client.clone(),
                workspace: workspace.clone(),
                accounts: accounts.clone(),
                inventories: HashMap::new(),
                found: None,
                trouble: None,
                finding: None,
                looking: None,
                logins: HashMap::new(),
                installing: HashSet::new(),
                install_errors: HashMap::new(),
                allowing: false,
                allow_error: None,
            }
        })
    }

    pub fn inventory(&self, environment: &str) -> Option<&Inventory> {
        self.inventories.get(environment)
    }

    /// Whether the last look found the CLI of `provider` there (`cliInstalled`).
    pub fn has(&self, environment: &str, provider: Provider) -> bool {
        let inventory = self.inventory(environment);
        let inventory = inventory.filter(|inventory| inventory.error.is_none());
        let entry = inventory.and_then(|inventory| inventory.entry(provider));
        entry.is_some_and(|entry| entry.path.is_some())
    }

    /// Whether the last look found it missing there (`cliMissing`), rather than nothing out.
    pub fn lacks(&self, environment: &str, provider: Provider) -> bool {
        let inventory = self.inventory(environment);
        let inventory = inventory.filter(|known| !known.checking && known.error.is_none());
        let entry = inventory.and_then(|inventory| inventory.entry(provider));
        entry.is_some_and(|entry| entry.path.is_none())
    }

    /// Looks at everything again, unless a look is under way.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        drop(self.look(true, cx));
    }

    /// As `refresh`, to wait for its end or that of the look under way.
    pub fn refreshed(&mut self, cx: &mut Context<Self>) -> impl Future<Output = ()> + use<> {
        self.look(true, cx)
    }

    /// `again` checks also the accounts that were checked before.
    fn look(&mut self, again: bool, cx: &mut Context<Self>) -> Work {
        if let Some(looking) = &self.looking {
            return looking.clone();
        }
        let look = cx.spawn(async move |clis, cx| {
            let _ = Self::look_through(&clis, again, cx).await;
            let _ = clis.update(cx, |clis, cx| {
                clis.looking = None;
                cx.emit(Looked);
                cx.notify();
            });
        });
        let look = look.shared();
        self.looking = Some(look.clone());
        cx.notify();
        look
    }

    async fn look_through(
        clis: &WeakEntity<Self>,
        again: bool,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        clis.update(cx, Self::find_distributions)?.await;
        clis.update(cx, Self::list_all)?.await;
        // The accounts say first who they are, so that a CLI's own login that is one of them joins
        // it rather than an account of its own.
        clis.update(cx, |clis, cx| clis.check_accounts(again, cx))?
            .await;
        // This computer's own logins are saved and checked before its distributions take its
        // accounts.
        clis.update(cx, |clis, cx| {
            clis.add_logins(cx);
            clis.check_accounts(false, cx)
        })?
        .await;
        for place in clis.update(cx, |clis, cx| clis.own_places(cx))? {
            if place.discovered_on.is_none() {
                continue;
            }
            clis.update(cx, |clis, cx| clis.ask_logins(&place.id, cx))?
                .await;
            clis.update(cx, |clis, cx| clis.join_distribution(&place.id, cx))?;
        }
        clis.update(cx, |clis, cx| clis.check_accounts(false, cx))?
            .await;
        Ok(())
    }

    /// The environments whose CLIs this computer runs.
    fn own_places(&self, cx: &App) -> Vec<Environment> {
        let workspace = self.workspace.read(cx);
        if workspace.installation().is_none() {
            return Vec::new();
        }
        let places = workspace.settings().fleet.environments.iter();
        let own = |place: &&Environment| workspace.host_of_environment(&place.id) == Host::Here;
        places.filter(own).cloned().collect()
    }

    /// Asks Windows for its WSL distributions (`refreshWsl`), which stand among the computers from
    /// then on. One asking runs at a time.
    pub fn find_distributions(&mut self, cx: &mut Context<Self>) -> Work {
        if let Some(finding) = &self.finding {
            return finding.clone();
        }
        let here = self.workspace.read(cx).installation().cloned();
        let Some(here) = here.filter(|here| here.platform == "windows") else {
            return Task::ready(()).shared();
        };
        let asked = self.client.call::<Discovery>("discover_wsl", json!({}));
        let finding = cx.spawn(async move |clis, cx| {
            let found = asked.await;
            let saved = clis.update(cx, |clis, cx| {
                clis.finding = None;
                let before = (clis.trouble.clone(), clis.found.clone());
                match found {
                    Ok(found) => {
                        clis.trouble = found.warning.clone();
                        clis.workspace.update(cx, |workspace, cx| {
                            workspace.change_settings(
                                |raw| fleet::register_distributions(registry(raw), &here, &found),
                                cx,
                            );
                        });
                        clis.found = Some(found);
                    }
                    Err(error) => clis.trouble = Some(error.into()),
                }
                // It is asked again and again, mostly for the same.
                if before != (clis.trouble.clone(), clis.found.clone()) {
                    cx.notify();
                }
                // A new one is looked into only once the app has it.
                clis.workspace.read(cx).saved()
            });
            if let Ok(saved) = saved {
                saved.await;
            }
        });
        let finding = finding.shared();
        self.finding = Some(finding.clone());
        finding
    }

    /// Lists the CLIs of each environment (`refreshCliInventories`).
    fn list_all(&mut self, cx: &mut Context<Self>) -> impl Future<Output = ()> + use<> {
        let places = self.own_places(cx).into_iter();
        let lists: Vec<_> = places.map(|place| self.list(place.id, cx)).collect();
        join_all(lists).map(|_| ())
    }

    fn list(&mut self, environment: SharedString, cx: &mut Context<Self>) -> Task<()> {
        let inventory = self.inventories.entry(environment.clone()).or_default();
        inventory.checking = true;
        cx.notify();
        let arguments = json!({ "environmentId": environment });
        let asked = self.client.call("inspect_environment_clis", arguments);
        cx.spawn(async move |clis, cx| {
            let listed = asked.await;
            let _ = clis.update(cx, |clis, cx| {
                let inventory = clis.inventories.entry(environment).or_default();
                inventory.checking = false;
                match listed {
                    Ok(entries) => (inventory.entries, inventory.error) = (Some(entries), None),
                    Err(error) => inventory.error = Some(error.into()),
                }
                cx.notify();
            });
        })
    }

    /// Checks the accounts this computer runs and its CLIs' own logins: all of them, or those not
    /// checked yet.
    fn check_accounts(
        &self,
        all: bool,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = ()> + use<> {
        self.accounts.update(cx, |accounts, cx| {
            if all {
                accounts.check_all(cx);
            } else {
                accounts.check_new(cx);
            }
            accounts.all_checked()
        })
    }

    /// The agents whose CLI the last look found in `environment`, or none where it found nothing
    /// out.
    fn detected(&self, environment: &str) -> Option<Vec<String>> {
        let inventory = self.inventory(environment)?;
        let entries = inventory
            .entries
            .as_ref()
            .filter(|_| inventory.error.is_none())?;
        let there = entries.iter().filter(|entry| entry.path.is_some());
        Some(there.map(|entry| entry.id.to_string()).collect())
    }

    /// Who every login says it is.
    fn identities(&self, cx: &App) -> Identities {
        let accounts = self.accounts.read(cx);
        let workspace = self.workspace.read(cx);
        let mut identities = Identities::default();
        if let Some(here) = workspace.installation() {
            for login in &accounts.clis {
                if let Some(name) = identity(Some(login)) {
                    let place = (here.id.to_string(), login.id.to_string());
                    identities.logins.insert(place, name.to_owned());
                }
            }
        }
        for ((environment, provider), login) in &self.logins {
            if let Some(name) = identity(Some(login)) {
                let place = (environment.to_string(), provider.id().to_owned());
                identities.logins.insert(place, name.to_owned());
            }
        }
        for connection in &workspace.settings().fleet.connections {
            if let Some(name) = identity(accounts.status(&connection.id, cx)) {
                let id = connection.id.to_string();
                identities.connections.insert(id, name.to_owned());
            }
        }
        identities
    }

    /// Makes an account of the login of each CLI of this computer whose agent has none here. Once an
    /// account is connected, a login removed stays so.
    fn add_logins(&mut self, cx: &mut Context<Self>) {
        let identities = self.identities(cx);
        let places = self.own_places(cx).into_iter();
        let found: Vec<_> = places
            .filter(|place| place.discovered_on.is_none())
            .filter_map(|place| Some((self.detected(&place.id)?, place.id)))
            .collect();
        self.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| {
                    for (detected, environment) in &found {
                        add_logins_of(registry(raw), environment, detected, &identities);
                    }
                },
                cx,
            );
        });
    }

    /// Has a place a new chat takes offer every agent (`ensureLocationConnections`): the login of
    /// one that has no account there yet becomes its account whether or not its CLI was found, which
    /// the account then says.
    pub fn offer(&mut self, environment: &str, cx: &mut Context<Self>) {
        let all = Provider::ALL.map(|provider| provider.id().to_owned());
        let identities = self.identities(cx);
        self.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| add_logins_of(registry(raw), environment, &all, &identities),
                cx,
            );
        });
    }

    /// Asks the CLIs inside a distribution whose logins they hold, where no account of their agent
    /// is connected there (`probeEnvironmentLogins`): only then does one become an account.
    fn ask_logins(
        &mut self,
        environment: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = ()> + use<> {
        let fleet = &self.workspace.read(cx).settings().fleet;
        let offers = |provider: Provider| {
            let mut connections = fleet.connections.iter();
            connections.any(|connection| {
                let account = fleet.account(&connection.account_id);
                connection.environment_id == *environment
                    && account.is_some_and(|account| account.provider == provider)
            })
        };
        let detected = self.detected(environment).unwrap_or_default();
        let missing = detected.iter().filter_map(|id| Provider::of(id));
        let missing: Vec<_> = missing.filter(|provider| !offers(*provider)).collect();
        let asked = missing.into_iter().map(|provider| {
            let arguments = json!({ "environmentId": environment, "provider": provider.id() });
            let asked = self
                .client
                .call::<ProviderStatus>("detect_environment_login", arguments);
            let place = (environment.clone(), provider);
            cx.spawn(async move |clis, cx| {
                // One that did not answer says of nobody.
                let login = asked.await.unwrap_or_default();
                let _ = clis.update(cx, |clis, _| clis.logins.insert(place, login));
            })
        });
        join_all(asked.collect::<Vec<_>>()).map(|_| ())
    }

    /// Has this computer's accounts join a distribution it runs (`addDistributionAccounts`), once
    /// each: this device remembers those that did.
    fn join_distribution(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        let Some(detected) = self.detected(environment) else {
            return;
        };
        let identities = self.identities(cx);
        let accounts = self.accounts.clone();
        let index = self.workspace.read(cx).settings();
        let connections = index.fleet.connections.iter();
        let signed_in: HashSet<_> = connections
            .filter(|connection| {
                let status = accounts.read(cx).status(&connection.id, cx);
                status.is_some_and(|status| status.auth == "ready")
            })
            .map(|connection| connection.id.clone())
            .collect();
        let remembered = &index.preferences.distribution_accounts;
        let mut known = remembered.get(&**environment).cloned().unwrap_or_default();
        self.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| {
                    let fleet = registry(raw);
                    for provider in detected.iter().filter_map(|id| Provider::of(id)) {
                        fleet::add_host_accounts(
                            fleet,
                            environment,
                            provider,
                            &mut known,
                            |id| signed_in.contains(id),
                            &identities,
                            new_id,
                        );
                    }
                    add_logins_of(fleet, environment, &detected, &identities);
                    fleet::remember_accounts(raw, environment, known);
                },
                cx,
            );
        });
    }

    pub fn is_installing(&self, environment: &str, provider: Provider) -> bool {
        self.installing
            .contains(&(environment.to_owned().into(), provider))
    }

    /// Why the last install there failed.
    pub fn install_error(&self, environment: &str, provider: Provider) -> Option<&SharedString> {
        self.install_errors
            .get(&(environment.to_owned().into(), provider))
    }

    /// Installs the CLI of `provider` in the distribution `environment` with its provider's own
    /// installer, then looks at everything again. Nothing else waits for it.
    pub fn install(
        &mut self,
        environment: &SharedString,
        provider: Provider,
        cx: &mut Context<Self>,
    ) {
        let place = (environment.clone(), provider);
        // Antigravity is not supported inside WSL.
        if provider == Provider::Gemini || !self.installing.insert(place.clone()) {
            return;
        }
        self.install_errors.remove(&place);
        let arguments = json!({ "provider": provider.id(), "environmentId": environment });
        let installed = self.client.call::<SharedString>("install_cli", arguments);
        cx.spawn(async move |clis, cx| {
            let installed = installed.await;
            if installed.is_ok() {
                // A look under way may have been there before the CLI was.
                let under_way = clis.update(cx, |clis, _| clis.looking.clone());
                if let Ok(Some(under_way)) = under_way {
                    under_way.await;
                }
                if let Ok(look) = clis.update(cx, Self::refreshed) {
                    look.await;
                }
            }
            let _ = clis.update(cx, |clis, cx| {
                clis.installing.remove(&place);
                if let Err(error) = installed {
                    clis.install_errors.insert(place, error.into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Has Windows ask the user once to let the separate accounts share this computer's two files
    /// with its own CLI (the core's linking.rs), then looks at everything again.
    pub fn allow_sharing(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.allowing, true) {
            return;
        }
        self.allow_error = None;
        let allowed = self.client.call::<()>("share_claude_files", json!({}));
        cx.spawn(async move |clis, cx| {
            let allowed = allowed.await;
            if allowed.is_ok()
                && let Ok(look) = clis.update(cx, Self::refreshed)
            {
                look.await;
            }
            let _ = clis.update(cx, |clis, cx| {
                clis.allowing = false;
                clis.allow_error = allowed.err().map(Into::into);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn add_logins_of(
    fleet: &mut serde_json::Value,
    environment: &str,
    detected: &[String],
    identities: &Identities,
) {
    let mut id = || new_id().to_string();
    server::ensure_environment_connections(fleet, environment, detected, identities, &mut id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HasModel, Model, staged::Staged};
    use gpui_kit::TestAppContext;
    use serde_json::Value;

    fn list(paths: &[(&str, Option<&str>)]) -> Value {
        let entries = paths.iter();
        let entries = entries.map(|(id, path)| json!({ "id": id, "path": path }));
        entries.collect()
    }

    /// A Windows computer with all three CLIs, and Ubuntu on it with Codex alone.
    fn stage(cx: &mut TestAppContext) -> (Staged, Model) {
        let workspace = json!({
            "installation": { "id": "win", "computerId": "pc", "name": "Desktop",
                "platform": "windows" },
            "fleet": {
                "computers": [{ "id": "pc", "name": "Desktop" }],
                "environments": [
                    { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                ],
                "accounts": [], "connections": [],
            },
            "accounts": {
                "clis": [
                    { "id": "codex", "installed": true, "auth": "ready" },
                    { "id": "claude", "installed": true, "auth": "ready", "account": "me@a.b" },
                ],
                "wsl": { "distributions": [{ "id": "u", "name": "Ubuntu", "running": true }],
                    "warning": null },
                "inventories": {
                    "win": list(&[("codex", Some("C:/codex.exe")), ("claude", Some("C:/claude.exe")),
                        ("gemini", None)]),
                    "u": list(&[("codex", Some("/usr/bin/codex")), ("claude", None),
                        ("gemini", None)]),
                },
            },
        });
        let staged = cx.update(|cx| Model::stage(workspace, 0, cx));
        staged.answers("detect_connection", |asked| {
            Ok(json!({ "id": asked["provider"], "installed": true, "auth": "ready" }))
        });
        cx.run_until_parked();
        (staged, cx.update(|cx| cx.model().clone()))
    }

    /// The accounts on each environment, by name and profile.
    fn accounts(model: &Model, cx: &mut TestAppContext) -> Vec<String> {
        model.workspace.read_with(cx, |workspace, _| {
            let fleet = &workspace.settings().fleet;
            let connections = fleet.connections.iter();
            let read = connections.map(|connection| {
                let account = fleet.account(&connection.account_id).unwrap();
                let place = &connection.environment_id;
                format!("{place}: {}, {}", account.name, connection.profile)
            });
            read.collect()
        })
    }

    fn look(model: &Model, cx: &mut TestAppContext) {
        model.clis.update(cx, |clis, cx| clis.refresh(cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_logins_found_as_the_app_starts_become_accounts_once(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        let found = [
            "win: Codex CLI login, existing",
            "win: Claude CLI login, existing",
            "u: Codex CLI login, isolated",
        ];
        assert_eq!(accounts(&model, cx), found);
        model.workspace.read_with(cx, |workspace, _| {
            let ubuntu = workspace.settings().fleet.environment("u").unwrap();
            assert_eq!(
                (&*ubuntu.name, &*ubuntu.computer_id),
                ("WSL · Ubuntu", "pc")
            );
            // Each has a color of its own from then on.
            let colors = workspace.settings().account_colors.iter();
            let colors: HashSet<_> = colors.map(|color| color.color.clone()).collect();
            assert_eq!(colors.len(), 2);
        });
        // Each new account was checked, once.
        assert_eq!(staged.asked("detect_connection").len(), 3);
        // Ubuntu's own login is asked for only while it has no account of the agent.
        assert_eq!(staged.asked("detect_environment_login").len(), 1);

        // One removed stays removed while another of its agent is there, whoever the terminal is.
        model.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| {
                    let fleet = registry(raw);
                    fleet::entries(fleet, "accounts").push(json!({
                        "id": "b", "name": "Second", "provider": "claude", "purpose": "personal",
                    }));
                    let connections = fleet::entries(fleet, "connections");
                    connections.remove(1);
                    connections.push(json!({
                        "id": "b-1", "environmentId": "win", "accountId": "b",
                        "profile": "isolated",
                    }));
                },
                cx,
            );
        });
        staged.answers("detect_providers", |_| {
            Ok(json!([{ "id": "claude", "installed": true, "auth": "ready",
                "account": "other@a.b" }]))
        });
        look(&model, cx);
        let left = [
            "win: Codex CLI login, existing",
            "u: Codex CLI login, isolated",
            "win: Second, isolated",
        ];
        assert_eq!(accounts(&model, cx), left);
    }

    #[gpui_kit::test]
    fn what_cannot_be_found_out_is_said_and_keeps_what_was_known(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        let clis = model.clis.clone();
        clis.read_with(cx, |clis, _| {
            assert!(clis.has("win", Provider::Claude) && !clis.has("win", Provider::Gemini));
            assert!(clis.lacks("u", Provider::Claude) && !clis.lacks("u", Provider::Codex));
        });
        let before = accounts(&model, cx);
        staged.answers("discover_wsl", |_| Err("WSL does not answer".into()));
        staged.answers("inspect_environment_clis", |_| {
            Err("Cannot look there".into())
        });
        look(&model, cx);
        clis.read_with(cx, |clis, _| {
            assert_eq!(clis.trouble.as_deref(), Some("WSL does not answer"));
            let windows = clis.inventory("win").unwrap();
            assert_eq!(windows.error.as_deref(), Some("Cannot look there"));
            let path = windows.entry(Provider::Codex).unwrap().path.as_deref();
            assert_eq!(path, Some("C:/codex.exe"));
            assert!(!clis.has("win", Provider::Codex) && !clis.lacks("u", Provider::Claude));
        });
        assert_eq!(accounts(&model, cx), before);
    }

    #[gpui_kit::test]
    fn a_cli_installs_in_a_distribution_whose_accounts_it_then_gets(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        let clis = model.clis.clone();
        let install = |cx: &mut TestAppContext| {
            clis.update(cx, |clis, cx| {
                clis.install(&"u".into(), Provider::Claude, cx)
            });
            cx.run_until_parked();
        };
        staged.answers("install_cli", |_| Err("curl is not installed.".into()));
        install(cx);
        let error = |cx: &mut TestAppContext| {
            clis.read_with(cx, |clis, _| {
                clis.install_error("u", Provider::Claude).cloned()
            })
        };
        assert_eq!(error(cx).as_deref(), Some("curl is not installed."));

        staged.holds("install_cli");
        install(cx);
        install(cx);
        assert!(clis.read_with(cx, |clis, _| clis.is_installing("u", Provider::Claude)));
        assert_eq!(error(cx), None);
        assert_eq!(
            staged.asked("install_cli").len(),
            2,
            "one install runs at a time"
        );
        staged.answers("inspect_environment_clis", |asked| {
            let root = if asked["environmentId"] == "u" {
                "/home/"
            } else {
                "C:/"
            };
            let [codex, claude] = ["codex", "claude"].map(|name| format!("{root}{name}"));
            Ok(list(&[("codex", Some(&codex)), ("claude", Some(&claude))]))
        });
        staged.answers("detect_environment_login", |asked| {
            Ok(json!({ "id": asked["provider"], "installed": true, "auth": "login" }))
        });
        // Its answer comes after the stage took another.
        assert_eq!(staged.asked("install_cli")[1]["environmentId"], "u");
        staged.release("install_cli", Ok("2.1.340".into()));
        cx.run_until_parked();
        clis.read_with(cx, |clis, _| {
            assert!(!clis.is_installing("u", Provider::Claude));
            assert!(clis.has("u", Provider::Claude));
        });
        // The Windows account signs in there by itself, as a profile of its own.
        assert_eq!(
            accounts(&model, cx).last().unwrap(),
            "u: Claude CLI login, isolated"
        );

        clis.update(cx, |clis, cx| {
            clis.install(&"u".into(), Provider::Gemini, cx)
        });
        assert_eq!(
            staged.asked("install_cli").len(),
            2,
            "Antigravity does not run inside WSL"
        );
    }

    #[gpui_kit::test]
    fn windows_is_asked_to_share_files_until_it_allows_it(cx: &mut TestAppContext) {
        let (staged, model) = stage(cx);
        let clis = model.clis.clone();
        let allow = |cx: &mut TestAppContext| {
            clis.update(cx, |clis, cx| clis.allow_sharing(cx));
            cx.run_until_parked();
            clis.read_with(cx, |clis, _| (clis.allowing, clis.allow_error.clone()))
        };
        staged.answers("share_claude_files", |_| {
            Err("Windows' permission was declined.".into())
        });
        let checks = staged.asked("detect_connection").len();
        assert_eq!(
            allow(cx),
            (false, Some("Windows' permission was declined.".into()))
        );
        assert_eq!(staged.asked("detect_connection").len(), checks);
        staged.answers("share_claude_files", |_| Ok(Value::Null));
        assert_eq!(allow(cx), (false, None));
        assert_eq!(staged.asked("detect_connection").len(), checks + 3);
    }
}
