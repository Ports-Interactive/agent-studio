//! The user's accounts as this computer and the others say they stand: whether each is signed in,
//! the models it offers and how much of its limits it used. Every screen that names an account
//! reads it here, so each is asked for once.
mod lists;
mod told;

use super::{
    Device, HasModel as _, account_colors,
    link::Pairing,
    live_usage::{self, AccountUpdate, Gate, LiveAccount},
    message::{ChatSettings, Provider, Status},
    read::{each, maybe},
    workspace::{Told, Workspace},
};
use crate::{
    client::{Client, Host},
    format::{self, Millis},
};
use futures::{
    FutureExt,
    future::{Shared, join_all},
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, SharedString, Task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// How long a check of an account holds as the list of agents opens again.
const CHECKED: Duration = Duration::from_secs(10);
/// How often the other computers are asked how they stand, through the relay.
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// How often they are asked in vain before those that said nothing are taken to be offline.
const IN_VAIN: usize = 5;
/// How long a catalog of models counts as fresh.
const FRESH: Millis = 300_000;

/// What a CLI says of itself and its login (`ProviderStatus`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    #[serde(default)]
    pub id: SharedString,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub version: Option<SharedString>,
    /// `ready`, `login` or `unknown`.
    #[serde(default)]
    pub auth: SharedString,
    #[serde(default)]
    pub detail: SharedString,
    #[serde(default)]
    pub location: Option<SharedString>,
    /// The identity its CLI reports.
    #[serde(default)]
    pub account: Option<SharedString>,
    /// The check itself failed, as its detail says.
    #[serde(default)]
    pub check_failed: bool,
    #[serde(default)]
    pub sharing: Option<SharedString>,
    #[serde(default)]
    pub sharing_permission: bool,
}

impl ProviderStatus {
    pub fn is_ready(&self) -> bool {
        self.installed && self.auth == "ready"
    }

    pub fn needs_sign_in(&self) -> bool {
        self.installed && self.auth == "login"
    }

    fn failed(provider: Provider, error: String) -> Self {
        Self {
            id: provider.id().into(),
            auth: "unknown".into(),
            detail: error.into(),
            check_failed: true,
            ..Self::default()
        }
    }
}

/// Another computer as the relay knows it (`Presence` in src/lib/sync.ts).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub environment_id: SharedString,
    #[serde(default)]
    pub online: bool,
    #[serde(default, deserialize_with = "each")]
    pub connections: Vec<PeerConnection>,
    #[serde(default)]
    pub features: Vec<SharedString>,
    #[serde(default)]
    pub queues: bool,
    #[serde(default)]
    pub repositories: bool,
    /// It takes what is written to a sub-agent of the chats it runs.
    #[serde(default)]
    pub sub_agents: bool,
    /// The chats of its own whose Monitors keep them at work.
    #[serde(default)]
    pub monitoring: Vec<SharedString>,
    /// The replies under way there.
    #[serde(default)]
    pub running: Vec<SharedString>,
    /// What its CLIs told of their accounts, until those are taken in.
    #[serde(default, deserialize_with = "each")]
    account_updates: Vec<AccountUpdate>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerConnection {
    pub connection_id: SharedString,
    #[serde(flatten)]
    pub status: ProviderStatus,
}

/// A model an account offers (`ModelInfo`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub reasoning_levels: Vec<SharedString>,
    #[serde(default)]
    pub default_reasoning: SharedString,
    #[serde(default)]
    pub context_window: Option<u64>,
    #[serde(default)]
    pub context_source: Option<SharedString>,
    #[serde(default)]
    pub fast_mode: bool,
    #[serde(default)]
    pub fast_mode_detail: Option<SharedString>,
    /// Claude's word for why the account cannot use it.
    #[serde(default)]
    pub fast_mode_blocked: Option<SharedString>,
    /// It offers Codex's Persistent mode.
    #[serde(default)]
    pub persistent: bool,
    #[serde(default)]
    pub persistent_detail: Option<SharedString>,
}

/// The models of one agent, the CLI's own choice first.
pub type Catalog = Vec<ModelInfo>;

/// What an account offers until its CLI lists it (`fallbackModels`).
pub fn fallback_models(provider: Provider) -> Catalog {
    let automatic = ModelInfo {
        name: "CLI default".into(),
        ..ModelInfo::default()
    };
    let named = |id: &str, name: &str, levels: &[&str]| ModelInfo {
        id: id.to_owned().into(),
        name: name.to_owned().into(),
        reasoning_levels: levels
            .iter()
            .map(|level| (*level).to_owned().into())
            .collect(),
        ..ModelInfo::default()
    };
    let levels = ["low", "medium", "high", "xhigh", "max"];
    match provider {
        Provider::Claude => vec![
            automatic,
            named("opus", "Opus", &levels),
            named("sonnet", "Sonnet", &levels),
            named("fable", "Fable", &levels),
            named("haiku", "Haiku", &[]),
        ],
        _ => vec![automatic],
    }
}

/// The models an account offers, `current` after them where it lists no such one (`modelChoices`).
pub fn model_choices(models: &[ModelInfo], current: &str) -> Catalog {
    let mut choices = models.to_vec();
    if models.iter().all(|model| model.id != current) {
        let name = if current.is_empty() {
            "CLI default"
        } else {
            current
        };
        choices.push(ModelInfo {
            id: current.to_owned().into(),
            name: name.to_owned().into(),
            ..ModelInfo::default()
        });
    }
    choices
}

/// One of an account's limits (`LimitWindow`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitWindow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<f64>,
    #[serde(default)]
    pub id: SharedString,
    #[serde(default)]
    pub label: SharedString,
    #[serde(default)]
    pub used_percent: Option<f64>,
    /// A time as text, or in seconds since 1970.
    #[serde(default)]
    pub resets_at: Value,
    #[serde(default)]
    pub window_minutes: Option<f64>,
    #[serde(default)]
    pub model: Option<SharedString>,
    #[serde(default)]
    pub bucket: SharedString,
}

/// What an account said of its limits (`UsageSnapshot`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits_checked_at: Option<f64>,
    /// Made from live updates alone, which name only the limits they concern.
    #[serde(default)]
    pub partial: bool,
    /// Read in an earlier start of the app.
    #[serde(default)]
    pub kept: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<LiveAccount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<SharedString>,
    #[serde(default)]
    pub provider: SharedString,
    /// In seconds since 1970.
    #[serde(default)]
    pub checked_at: f64,
    #[serde(default, deserialize_with = "each")]
    pub windows: Vec<LimitWindow>,
    #[serde(default, deserialize_with = "maybe")]
    pub context: Option<UsageContext>,
    #[serde(default)]
    pub credits: Value,
    #[serde(default)]
    pub detail: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageContext {
    pub model: SharedString,
    pub tokens: f64,
    pub source: SharedString,
}

/// What an account is asked about: its agent, itself, and a model whose limits differ.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct UsageKey {
    pub provider: Provider,
    pub connection: Option<SharedString>,
    pub model: SharedString,
}

impl UsageKey {
    pub fn of(settings: &ChatSettings) -> Self {
        Self {
            provider: settings.provider,
            connection: settings.connection_id.clone(),
            model: settings.model.clone(),
        }
    }
}

/// Something asked for, and how that stands.
#[derive(Clone, Debug, Default)]
pub struct Asked<T> {
    pub value: Option<T>,
    pub loading: bool,
    pub error: Option<SharedString>,
    /// When it last answered.
    pub at: Millis,
}

/// A reading of an account's limits came: one of all of them, or what a CLI at work told of some.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub key: UsageKey,
    pub whole: bool,
}

impl EventEmitter<Reading> for Accounts {}

type Scope = (Provider, Option<SharedString>);

pub struct Accounts {
    client: Client,
    workspace: Entity<Workspace>,
    /// This computer's connections, by id.
    statuses: HashMap<SharedString, ProviderStatus>,
    /// This computer's CLIs with their own logins.
    pub clis: Vec<ProviderStatus>,
    checks: HashMap<SharedString, Shared<Task<()>>>,
    /// When each connection's last check began.
    checked: HashMap<SharedString, Instant>,
    cli_check: Option<Shared<Task<()>>>,
    presence: Vec<Presence>,
    /// The other computers answered at least once.
    pub heard: bool,
    /// How often they were asked in vain before that.
    in_vain: usize,
    models: HashMap<Scope, Asked<Catalog>>,
    device: Entity<Device>,
    /// What this device kept of the models from before this start.
    kept: HashMap<Scope, Catalog>,
    usage: HashMap<UsageKey, Asked<UsageSnapshot>>,
    /// The newest that each account's CLIs told of it.
    told: Gate,
    /// This computer's connections whose login changed, read again once they are checked.
    moved: HashSet<SharedString>,
    /// How often what is known of each connection changed, and of all else.
    changes: HashMap<SharedString, u64>,
    others: u64,
    _looks: Task<()>,
}

impl Accounts {
    pub fn new(
        client: &Client,
        workspace: &Entity<Workspace>,
        device: &Entity<Device>,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(workspace, |accounts, _, told, cx| {
                if matches!(told, Told::Opened) {
                    accounts.take_lists(cx);
                }
                if matches!(told, Told::Opened | Told::Settings) {
                    accounts.check_new(cx);
                    accounts.color_new(cx);
                }
                if matches!(told, Told::Opened) {
                    accounts.hear_told(cx);
                }
            })
            .detach();
            cx.subscribe(client.events(), |accounts, _, told, cx| {
                if &*told.event == "studio-account-update"
                    && let Some(update) = told.read()
                {
                    accounts.hear(update, &Host::Here, cx);
                }
            })
            .detach();
            let looks = cx.spawn(async move |accounts, cx| {
                loop {
                    let Ok(asked) = accounts.update(cx, |accounts: &mut Self, cx| {
                        let ready = accounts.workspace.read(cx).is_ready();
                        ready.then(|| {
                            accounts
                                .client
                                .call::<Heard>("relay_devices", json!({ "awaiting": [] }))
                        })
                    }) else {
                        break;
                    };
                    let heard = match asked {
                        Some(asked) => asked.await.ok(),
                        None => None,
                    };
                    let told = accounts.update(cx, |accounts, cx| {
                        let answered = heard.is_some();
                        let mut peers = heard.map(|heard| heard.peers).unwrap_or_default();
                        if !peers.is_empty() && !std::mem::replace(&mut accounts.heard, true) {
                            accounts.changed(None, cx);
                        }
                        if answered && !accounts.heard && accounts.in_vain < IN_VAIN {
                            accounts.in_vain += 1;
                            accounts.changed(None, cx);
                        }
                        for peer in &mut peers {
                            let host = Host::Other(peer.environment_id.clone());
                            for update in std::mem::take(&mut peer.account_updates) {
                                accounts.hear(update, &host, cx);
                            }
                        }
                        accounts.take_presence(peers, cx);
                    });
                    if told.is_err() {
                        break;
                    }
                    cx.background_executor().timer(LOOK_EVERY).await;
                }
            });
            Self {
                client: client.clone(),
                workspace: workspace.clone(),
                statuses: HashMap::new(),
                clis: Vec::new(),
                checks: HashMap::new(),
                checked: HashMap::new(),
                cli_check: None,
                presence: Vec::new(),
                heard: false,
                in_vain: 0,
                models: HashMap::new(),
                device: device.clone(),
                kept: HashMap::new(),
                usage: HashMap::new(),
                told: Gate::default(),
                moved: HashSet::new(),
                changes: HashMap::new(),
                others: 0,
                _looks: looks,
            }
        })
    }

    /// What is known of `connection` changed, or of what is none's.
    pub(super) fn changed(&mut self, connection: Option<&SharedString>, cx: &mut Context<Self>) {
        match connection {
            Some(id) => *self.changes.entry(id.clone()).or_default() += 1,
            None => self.others += 1,
        }
        cx.notify();
    }

    /// Takes what the other computers say of themselves.
    fn take_presence(&mut self, peers: Vec<Presence>, cx: &mut Context<Self>) {
        if self.presence == peers {
            return;
        }
        // What runs there comes and goes all the time, and nothing of an account with it.
        let accounts = |peers: &[Presence]| -> Vec<Presence> {
            let peers = peers.iter().map(|peer| Presence {
                running: Vec::new(),
                monitoring: Vec::new(),
                ..peer.clone()
            });
            peers.collect()
        };
        let same = accounts(&self.presence) == accounts(&peers);
        self.presence = peers;
        match same {
            true => cx.notify(),
            false => self.changed(None, cx),
        }
    }

    /// Gives every account that has no color one that sets it apart (account_colors.rs), which it
    /// keeps on every device.
    fn color_new(&self, cx: &mut Context<Self>) {
        if account_colors::wanting(self.workspace.read(cx).settings()) {
            self.workspace.update(cx, |workspace, cx| {
                workspace.change_settings(account_colors::assign, cx);
            });
        }
    }

    /// Checks each connection of this computer whose status is not known yet.
    pub(super) fn check_new(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.read(cx);
        let new: Vec<SharedString> = workspace
            .settings()
            .fleet
            .connections
            .iter()
            .filter(|connection| {
                !self.statuses.contains_key(&connection.id)
                    && workspace.host_of(Some(&connection.id)) == Host::Here
            })
            .map(|connection| connection.id.clone())
            .collect();
        for id in new {
            self.check(&id, cx);
        }
        if self.clis.is_empty() {
            self.check_clis(cx);
        }
    }

    /// Checks every connection of this computer again, and its CLIs.
    pub fn check_all(&mut self, cx: &mut Context<Self>) {
        let workspace = self.workspace.read(cx);
        let connections = workspace.settings().fleet.connections.iter();
        let own: Vec<SharedString> = connections
            .filter(|connection| workspace.host_of(Some(&connection.id)) == Host::Here)
            .map(|connection| connection.id.clone())
            .collect();
        for id in own {
            self.check(&id, cx);
        }
        self.check_clis(cx);
    }

    /// Checks the connection `id` again as the list of agents opens, since a login can lapse between
    /// two looks at it: one of this computer whose provider tells of its login, at most every
    /// `CHECKED`.
    pub fn recheck(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let workspace = self.workspace.read(cx);
        let account = workspace.settings().fleet.account_of(id);
        let tells = account
            .is_some_and(|account| matches!(account.provider, Provider::Claude | Provider::Codex));
        let last = self.checked.get(id);
        let fresh = last.is_some_and(|last| cx.background_executor().now() - *last < CHECKED);
        if tells && !fresh && workspace.host_of(Some(id)) == Host::Here {
            self.check(id, cx);
        }
    }

    /// Asks this computer's CLIs how they stand. One asking runs at a time.
    pub fn check_clis(&mut self, cx: &mut Context<Self>) {
        if self.cli_check.is_some() {
            return;
        }
        let found = self
            .client
            .call::<Vec<ProviderStatus>>("detect_providers", json!({}));
        let check = cx.spawn(async move |accounts, cx| {
            let found = found.await;
            let _ = accounts.update(cx, |accounts, cx| {
                accounts.cli_check = None;
                if let Ok(found) = found {
                    accounts.clis = found;
                    accounts.changed(None, cx);
                }
            });
        });
        self.cli_check = Some(check.shared());
    }

    /// Asks how the connection `id`, one of this computer's, stands. One check of it runs at a time.
    pub fn check(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if self.checks.contains_key(id) {
            return;
        }
        let provider = self.workspace.read(cx).settings().fleet.account_of(id);
        let Some(provider) = provider.map(|account| account.provider) else {
            return;
        };
        let now = cx.background_executor().now();
        self.checked.insert(id.clone(), now);
        let arguments = json!({ "provider": provider.id(), "connectionId": id });
        // An account just connected must reach the app before its CLI is asked.
        let new = !self.statuses.contains_key(id);
        let saved = new.then(|| self.workspace.read(cx).saved());
        let client = self.client.clone();
        let of = id.clone();
        let check = cx.spawn(async move |accounts, cx| {
            if let Some(saved) = saved {
                saved.await;
            }
            let asked = client.call::<ProviderStatus>("detect_connection", arguments);
            let status = asked.await;
            let status = status.unwrap_or_else(|error| ProviderStatus::failed(provider, error));
            let _ = accounts.update(cx, |accounts, cx| {
                accounts.checks.remove(&of);
                accounts.statuses.insert(of.clone(), status);
                if accounts.moved.remove(&of) {
                    accounts.read_moved(&of, cx);
                }
                accounts.changed(Some(&of), cx);
            });
        });
        self.checks.insert(id.clone(), check.shared());
        self.changed(Some(id), cx);
    }

    /// Checks the connection `id` once more, after any check of it under way, which may have
    /// asked before what changed since.
    pub fn check_again(&mut self, id: &SharedString, cx: &mut Context<Self>) -> Task<()> {
        let under_way = self.checks.get(id).cloned();
        let id = id.clone();
        cx.spawn(async move |accounts, cx| {
            if let Some(under_way) = under_way {
                under_way.await;
            }
            let check = accounts.update(cx, |accounts, cx| {
                accounts.check(&id, cx);
                accounts.checks.get(&id).cloned()
            });
            if let Ok(Some(check)) = check {
                check.await;
            }
        })
    }

    /// Ends once every check under way has answered.
    pub fn all_checked(&self) -> impl Future<Output = ()> + use<> {
        let checks = self.checks.values().chain(&self.cli_check).cloned();
        join_all(checks.collect::<Vec<_>>()).map(|_| ())
    }

    /// How the connection `id` stands, on this computer or on another that is online.
    pub fn status(&self, id: &str, cx: &App) -> Option<&ProviderStatus> {
        match self.workspace.read(cx).host_of(Some(id)) {
            Host::Here => self.statuses.get(id),
            Host::Other(host) => {
                let peer = self.peer(&host).filter(|peer| peer.online)?;
                let mut connections = peer.connections.iter();
                let found = connections.find(|connection| connection.connection_id == id);
                found.map(|connection| &connection.status)
            }
        }
    }

    /// Whether its CLI says the account is signed out (`needsSignIn`), as it also does once a reply or
    /// a reading could not renew an expired login.
    pub fn needs_sign_in(&self, id: &str, cx: &App) -> bool {
        let status = self.status(id, cx);
        status.is_some_and(ProviderStatus::needs_sign_in)
    }

    /// Whether a chat can be given the account (`canChooseConnection`). One of this computer can be
    /// chosen while its first check runs; sending still waits for the check.
    pub fn can_choose(&self, id: &str, cx: &App) -> bool {
        if let Some(status) = self.status(id, cx) {
            return status.installed;
        }
        let workspace = self.workspace.read(cx);
        workspace.settings().fleet.connection(id).is_some()
            && workspace.host_of(Some(id)) == Host::Here
    }

    /// The CLI of `provider` was updated in `environment`: it can offer other models, and a check made
    /// while its files were replaced may have found none there.
    pub fn updated(&mut self, provider: Provider, environment: &str, cx: &mut Context<Self>) {
        let fleet = &self.workspace.read(cx).settings().fleet;
        let there = |id: &SharedString| {
            let connection = fleet.connection(id);
            connection.is_some_and(|connection| connection.environment_id == environment)
        };
        let of_it = |connection: &SharedString| {
            let account = fleet.account_of(connection);
            there(connection) && account.is_some_and(|account| account.provider == provider)
        };
        let ids = fleet.connections.iter().map(|connection| &connection.id);
        let updated: Vec<SharedString> = ids.filter(|id| of_it(id)).cloned().collect();
        self.models.retain(|(of, connection), _| {
            *of != provider || connection.as_ref().is_some_and(|id| !there(id))
        });
        for id in updated {
            // One under way may have read what was there before.
            self.checks.remove(&id);
            self.check(&id, cx);
        }
        self.changed(None, cx);
    }

    /// What the end of a reply says of the account it ran on, one of this computer's: one that
    /// completed proves its sign-in, and one its CLI refused for that asks for another.
    pub fn replied(
        &mut self,
        settings: &ChatSettings,
        status: Status,
        error: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let known = match &settings.connection_id {
            Some(id) => self.statuses.get_mut(id),
            None => {
                let mut clis = self.clis.iter_mut();
                clis.find(|cli| cli.id == settings.provider.id())
            }
        };
        let Some(known) = known else { return };
        let refused = |why: &str| error.is_some_and(|error| error.contains(why));
        if status == Status::Complete {
            known.auth = "ready".into();
            known.detail = "Connection verified by a completed response.".into();
        } else if refused("login needs attention") {
            known.auth = "login".into();
            known.detail = "Sign in through the CLI, then send another message.".into();
        } else if refused("Gemini connection could not be verified") {
            known.auth = "unknown".into();
        } else {
            return;
        }
        self.changed(settings.connection_id.as_ref(), cx);
    }

    /// What is known of this computer's connection `id`, for whoever learnt it otherwise.
    pub fn learn(&mut self, id: &SharedString, status: ProviderStatus, cx: &mut Context<Self>) {
        self.statuses.insert(id.clone(), status);
        self.changed(Some(id), cx);
    }

    /// Forgets how the connection `id` stood, which is gone.
    pub fn forget(&mut self, id: &str, cx: &mut Context<Self>) {
        self.statuses.remove(id);
        self.changed(None, cx);
    }

    fn peer(&self, installation: &str) -> Option<&Presence> {
        let mut peers = self.presence.iter();
        peers.find(|peer| peer.environment_id == installation)
    }

    /// The other computers, as the relay last knew them.
    pub fn presence(&self) -> &[Presence] {
        &self.presence
    }

    /// Asks the app now what the other computers say of themselves, rather than at the next look.
    /// Answers whether they were heard.
    pub fn look_at_peers(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let heard = self
            .client
            .call::<Heard>("relay_devices", json!({ "awaiting": [] }));
        cx.spawn(async move |accounts, cx| {
            let Ok(heard) = heard.await else { return false };
            let taken = accounts.update(cx, |accounts, cx| {
                if !heard.peers.is_empty() && accounts.presence != heard.peers {
                    accounts.heard = true;
                    accounts.take_presence(heard.peers, cx);
                }
            });
            taken.is_ok()
        })
    }

    /// Whether another computer nobody told of is offline. Right after a start the relay has yet to say.
    pub fn knows_others(&self, cx: &App) -> bool {
        let link = cx.model().link.read(cx);
        let told = match link.pairing() {
            Pairing::Restoring => false,
            Pairing::None => true,
            Pairing::Paired(_) => self.heard || self.in_vain >= IN_VAIN,
        };
        told || link.error.is_some()
    }

    /// Whether the environment `id` can be asked anything now.
    pub fn is_online(&self, environment: &str, cx: &App) -> bool {
        match self.workspace.read(cx).host_of_environment(environment) {
            Host::Here => true,
            Host::Other(host) => self.peer(&host).is_some_and(|peer| peer.online),
        }
    }

    /// Whether the account can answer: installed, signed in, and its computer online.
    pub fn can_ask(&self, provider: Provider, connection: Option<&str>, cx: &App) -> bool {
        match connection {
            Some(id) => self.status(id, cx).is_some_and(ProviderStatus::is_ready),
            None => {
                let mut clis = self.clis.iter();
                clis.any(|cli| cli.id == provider.id() && cli.is_ready())
            }
        }
    }

    /// Whether this computer's CLIs were looked at, which tells how each one's own sign-in stands.
    pub fn knows_clis(&self) -> bool {
        !self.clis.is_empty()
    }

    /// The models of an account: what its CLI listed, or what every one of its agent has. Asked for
    /// again once what is held of them is old.
    pub fn models(
        &mut self,
        provider: Provider,
        connection: Option<&SharedString>,
        cx: &mut Context<Self>,
    ) -> Catalog {
        let scope = (provider, connection.cloned());
        let held = self.models.get(&scope);
        let fresh = held.is_some_and(|held| held.loading || format::now() - held.at < FRESH);
        if !fresh && self.can_ask(provider, connection.map(|id| id.as_ref()), cx) {
            self.ask_models(provider, connection.cloned(), cx);
        }
        // Until an account said its own, they are those it had before, or those of another of its agent.
        let beside = || {
            let now = self.models.iter();
            let now = now.filter_map(|(scope, held)| Some((scope, held.value.as_ref()?)));
            let mut others = now.chain(&self.kept);
            others.find_map(|((of, _), list)| (*of == provider).then_some(list))
        };
        let known = self.known(provider, connection).or_else(beside);
        known.cloned().unwrap_or_else(|| fallback_models(provider))
    }

    /// The models of an account as they are held, asking nothing.
    pub fn listed(
        &self,
        provider: Provider,
        connection: Option<&SharedString>,
    ) -> Option<&Catalog> {
        let scope = (provider, connection.cloned());
        self.models.get(&scope)?.value.as_ref()
    }

    /// When an account that can answer last failed to list its models, unless it has since.
    pub fn models_failed(&self, key: &UsageKey, cx: &App) -> Option<Millis> {
        let connection = key.connection.as_deref();
        let held = self.models.get(&(key.provider, key.connection.clone()))?;
        let failed = held.error.is_some() && !held.loading;
        (failed && self.can_ask(key.provider, connection, cx)).then_some(held.at)
    }

    /// The context window of an account's model, where its CLI said it.
    pub fn context_window(
        &self,
        provider: Provider,
        connection: Option<&SharedString>,
        model: &str,
    ) -> Option<u64> {
        let mut listed = self.listed(provider, connection)?.iter();
        listed.find(|listed| listed.id == model)?.context_window
    }

    /// Asks for the models of an account now.
    pub fn ask_models(
        &mut self,
        provider: Provider,
        connection: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let scope = (provider, connection.clone());
        self.models.entry(scope.clone()).or_default().loading = true;
        let host = self.workspace.read(cx).host_of(connection.as_deref());
        let arguments = json!({ "provider": provider.id(), "connectionId": connection });
        // An account just connected must reach the app before it is asked.
        let saved = self.workspace.read(cx).saved();
        let client = self.client.clone();
        cx.spawn(async move |accounts, cx| {
            saved.await;
            let listed = client.at::<Value>(&host, "list_models", arguments).await;
            let _ = accounts.update(cx, |accounts, cx| {
                let of = scope.1.clone();
                let held = accounts.models.entry(scope).or_default();
                held.loading = false;
                held.at = format::now();
                match listed {
                    Ok(listed) => {
                        // Some hosts answer each agent's, others the one asked for.
                        let own = listed.get(provider.id()).cloned().unwrap_or(listed);
                        held.value = serde_json::from_value(own).ok();
                        held.error = None;
                        accounts.keep_lists(cx);
                    }
                    Err(error) => held.error = Some(error.into()),
                }
                accounts.changed(of.as_ref(), cx);
            });
        })
        .detach();
    }

    /// What is held of an account's limits, whichever of its models each reading was asked with
    /// (`live_usage::latest`), with the context capacity of this one, and whether another reading
    /// is under way. Whether the account can be read is the same for all its models.
    pub fn usage(&self, key: &UsageKey) -> Asked<UsageSnapshot> {
        let exact = self.usage.get(key);
        let own = exact.and_then(|exact| exact.value.as_ref());
        let others = self.usage.iter().filter(|(known, _)| {
            known.provider == key.provider && known.connection == key.connection && *known != key
        });
        let others = others.map(|(_, held)| held);
        let values = others.clone().filter_map(|held| held.value.as_ref());
        let value = live_usage::latest(own.into_iter().chain(values)).map(|latest| UsageSnapshot {
            context: own.and_then(|own| own.context.clone()),
            ..latest
        });
        Asked {
            value,
            loading: exact.is_some_and(|exact| exact.loading),
            error: exact
                .into_iter()
                .chain(others)
                .find_map(|held| held.error.clone()),
            at: exact.map_or(0, |exact| exact.at),
        }
    }

    /// Every reading held, by what was asked.
    pub fn readings(&self) -> impl Iterator<Item = (&UsageKey, &Asked<UsageSnapshot>)> {
        self.usage.iter()
    }

    /// Reads an account's limits, unless a reading is under way. `force` reads past what its
    /// computer keeps.
    pub fn read_usage(&mut self, key: &UsageKey, force: bool, cx: &mut Context<Self>) {
        let connection = key.connection.as_deref();
        if self.usage.get(key).is_some_and(|held| held.loading)
            || !self.can_ask(key.provider, connection, cx)
        {
            return;
        }
        self.usage.entry(key.clone()).or_default().loading = true;
        let host = self.workspace.read(cx).host_of(connection);
        let arguments = json!({
            "provider": key.provider.id(), "model": key.model, "force": force,
            "connectionId": key.connection,
        });
        let client = self.client.clone();
        // An account just connected must reach the app before it is asked.
        let saved = self.workspace.read(cx).saved();
        let told = self.told(key).cloned();
        let (key, of) = (key.clone(), key.connection.clone());
        cx.spawn(async move |accounts, cx| {
            saved.await;
            let read = client.at::<Option<UsageSnapshot>>(&host, "read_usage", arguments);
            let read = read.await;
            let _ = accounts.update(cx, |accounts, cx| {
                accounts.take_read(key, read, told.as_ref(), cx);
            });
        })
        .detach();
        self.changed(of.as_ref(), cx);
    }

    /// The account of `key` answered: that a reading of it failed before, for whichever model, says
    /// nothing of it any more.
    fn could_be_read(&mut self, key: &UsageKey) {
        let own = self.usage.iter_mut().filter(|(known, _)| {
            known.provider == key.provider && known.connection == key.connection
        });
        own.for_each(|(_, held)| held.error = None);
    }

    /// Takes what reading an account answered, where its CLIs last `told` that when it was asked.
    fn take_read(
        &mut self,
        key: UsageKey,
        read: Result<Option<UsageSnapshot>, String>,
        told: Option<&live_usage::Mark>,
        cx: &mut Context<Self>,
    ) {
        let read = read.and_then(|read| read.ok_or("Usage was not reported by this CLI.".into()));
        let now = self.told(&key).cloned();
        // What its CLIs told meanwhile is newer than what was read.
        let overtaken = now.as_ref() != told;
        let live = self.usage(&key).value.and_then(|held| held.live);
        let held = self.usage.entry(key.clone()).or_default();
        held.loading = false;
        held.at = format::now();
        match read {
            Ok(_) if overtaken => {}
            Ok(snapshot) => {
                held.value = Some(UsageSnapshot {
                    connection_id: key.connection.clone(),
                    live,
                    ..snapshot
                });
                self.could_be_read(&key);
                cx.emit(Reading {
                    key: key.clone(),
                    whole: true,
                });
            }
            Err(error) => {
                if !overtaken {
                    held.error = Some(error.into());
                }
                // Reading it renews an expired login first, so a failure can mean it lapsed.
                if let Some(id) = &key.connection
                    && self.workspace.read(cx).host_of(Some(id)) == Host::Here
                {
                    self.check(id, cx);
                }
            }
        }
        if now.is_some_and(|now| now.moved_since(told)) {
            self.read_usage(&key, true, cx);
        }
        self.changed(key.connection.as_ref(), cx);
    }

    /// Takes a reading this device kept from an earlier start, unless a newer one came since.
    pub fn take_kept(&mut self, key: UsageKey, snapshot: UsageSnapshot, cx: &mut Context<Self>) {
        let of = key.connection.clone();
        let held = self.usage.entry(key).or_default();
        let newer = |held: &UsageSnapshot| held.checked_at >= snapshot.checked_at;
        if !held.value.as_ref().is_some_and(newer) {
            held.value = Some(UsageSnapshot {
                kept: true,
                ..snapshot
            });
            self.changed(of.as_ref(), cx);
        }
    }
}

/// What `relay_devices` answers.
#[derive(Deserialize)]
struct Heard {
    #[serde(default, deserialize_with = "each")]
    peers: Vec<Presence>,
}

#[cfg(any(test, feature = "pictures", feature = "checks"))]
impl Accounts {
    /// How this computer's connections, its CLIs, the other computers and the readings stand in a
    /// staged workspace: `statuses`, `clis`, `presence`, `models` and `usage`.
    pub fn stage(&mut self, value: &Value, cx: &mut Context<Self>) {
        fn part<T: serde::de::DeserializeOwned + Default>(value: &Value, name: &str) -> T {
            serde_json::from_value(value[name].clone()).unwrap_or_default()
        }
        self.statuses = part(value, "statuses");
        self.clis = part(value, "clis");
        self.presence = part(value, "presence");
        self.heard = true;
        for (id, catalog) in part::<HashMap<SharedString, Catalog>>(value, "models") {
            let account = self.workspace.read(cx).settings().fleet.account_of(&id);
            let Some(provider) = account.map(|account| account.provider) else {
                continue;
            };
            let asked = Asked {
                value: Some(catalog),
                at: format::now(),
                ..Asked::default()
            };
            self.models.insert((provider, Some(id)), asked);
        }
        for (id, snapshot) in part::<HashMap<SharedString, UsageSnapshot>>(value, "usage") {
            let account = self.workspace.read(cx).settings().fleet.account_of(&id);
            let Some(provider) = account.map(|account| account.provider) else {
                continue;
            };
            let key = UsageKey {
                provider,
                connection: Some(id.clone()),
                ..UsageKey::default()
            };
            let held = self.usage.entry(key.clone()).or_default();
            held.value = Some(UsageSnapshot {
                connection_id: Some(id),
                ..snapshot
            });
            cx.emit(Reading { key, whole: true });
        }
        self.changed(None, cx);
    }
}
