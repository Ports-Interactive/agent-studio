//! How the user's computers and accounts stand, in the words of FleetManager.svelte: what the page
//! and its dialogs draw, worked out from the model for one frame.
use crate::{
    format,
    model::{
        HasModel, Provider,
        accounts::{Accounts, PeerConnection, Presence, ProviderStatus},
        clis::Clis,
        fleet::{ALONE, COMPUTER, identity},
        settings::{Account, ComputerView, Connection, Environment, Fleet, Installation},
    },
};
use gpui_kit::{App, SharedString};

/// How an account stands on one of its environments (`connectionStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Checking,
    Connected,
    CheckFailed,
    NoCli,
    SignInNeeded,
    /// Its CLI is there and answers neither way.
    Unsure,
    Offline,
    /// Signed out on a computer that takes no sign-in from here.
    SignInNeededThere,
    NeedsAttention,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Self::Checking => "Checking…",
            Self::Connected => "Connected",
            Self::CheckFailed => "Could not check this account",
            Self::NoCli => "Install the CLI",
            Self::SignInNeeded => "Sign-in needed",
            Self::Unsure => "Sign in or refresh",
            Self::Offline => "Offline",
            Self::SignInNeededThere => "Sign-in needed on its computer",
            Self::NeedsAttention => "Needs attention on host",
        }
    }

    /// Whether it asks for the user, as an account to sign in to does.
    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::SignInNeeded | Self::SignInNeededThere | Self::NeedsAttention
        )
    }

    /// Why the account's usage cannot be read, or none while it can.
    pub fn unread(self) -> Option<&'static str> {
        Some(match self {
            Self::Connected => return None,
            Self::Offline => "Computer offline.",
            Self::SignInNeeded | Self::Unsure => "Sign in to read usage.",
            Self::Checking => "Checking…",
            Self::NoCli => "Install the CLI to read usage.",
            Self::CheckFailed => "Refresh to read usage.",
            Self::SignInNeededThere | Self::NeedsAttention => {
                "Connect the account on its computer to read usage."
            }
        })
    }
}

/// The model, read for one frame.
pub struct Standing<'a> {
    pub fleet: &'a Fleet,
    pub here: Option<&'a Installation>,
    accounts: &'a Accounts,
    pub clis: &'a Clis,
    /// The relay joins this computer with the others.
    pub paired: bool,
    /// A reply runs on this computer.
    pub running: bool,
    cx: &'a App,
}

impl<'a> Standing<'a> {
    pub fn of(cx: &'a App) -> Self {
        let model = cx.model();
        let workspace = model.workspace.read(cx);
        Self {
            fleet: &workspace.settings().fleet,
            here: workspace.installation(),
            accounts: model.accounts.read(cx),
            clis: model.clis.read(cx),
            paired: model.link.read(cx).is_paired(),
            running: model.replies.read(cx).count() > 0,
            cx,
        }
    }

    /// The computer this app runs on, as the registry has it.
    pub fn own_computer(&self) -> Option<&'a SharedString> {
        let own = self.fleet.environment(&self.here?.id)?;
        let computer = self.fleet.computer(&own.computer_id)?;
        Some(&computer.id)
    }

    /// The computers as the page lists them: this one first, the others by name.
    pub fn computers(&self) -> Vec<ComputerView> {
        let own = self.own_computer();
        let mut computers = self.fleet.computer_views();
        // This one with its distributions, then the others.
        computers.sort_by(|a, b| {
            let stands = |view: &ComputerView| match own {
                Some(own) if view.id == *own => 0,
                Some(own) if view.computer_id == *own => 1,
                _ => 2,
            };
            let names = || format::by_name(&a.name, &b.name);
            stands(a).cmp(&stands(b)).then_with(names)
        });
        computers
    }

    /// What stands for the computer `view`: a server, as Linux is, or a computer of a desk.
    pub fn icon(&self, view: &ComputerView) -> &'static str {
        let linux = view
            .environments
            .iter()
            .any(|place| place.platform == "linux");
        match view.wsl || linux || self.is_server(view) {
            true => "server",
            false => "laptop",
        }
    }

    pub fn computer(&self, id: &str) -> Option<ComputerView> {
        let mut views = self.fleet.computer_views().into_iter();
        views.find(|view| view.id == id)
    }

    /// Whether this computer runs the CLIs of the environment `id` (`localEnvironment`).
    pub fn is_here(&self, id: &str) -> bool {
        let here = self.here.map(|here| here.id.as_ref());
        here == Some(self.fleet.execution_host(id))
    }

    /// The other computer that runs the environment `id`, as the relay last knew it
    /// (`presenceFor`).
    fn peer(&self, id: &str) -> Option<&'a Presence> {
        let host = self.fleet.execution_host(id).to_owned();
        let mut peers = self.accounts.presence().iter();
        peers.find(|peer| peer.environment_id == host)
    }

    /// Whether another computer takes its accounts' sign-ins and setup from here
    /// (`managedRemotely`), as a server no one sits at does: while it is `online`, or as it last
    /// said.
    pub fn takes_sign_ins(&self, id: &str, online: bool) -> bool {
        let peer = self.peer(id);
        let takes = |peer: &Presence| {
            let mut features = peer.features.iter();
            features.any(|feature| feature == "signIn") && (!online || peer.online)
        };
        !self.is_here(id) && self.paired && peer.is_some_and(takes)
    }

    /// What another computer reports of one of its accounts (`reported`).
    fn reported(&self, connection: &str, environment: &str) -> Option<&'a ProviderStatus> {
        let peer = self.peer(environment).filter(|peer| peer.online)?;
        let mut connections = peer.connections.iter();
        let is_own = |known: &&PeerConnection| known.connection_id == connection;
        connections.find(is_own).map(|known| &known.status)
    }

    pub fn status_of(&self, connection: &str) -> Option<&'a ProviderStatus> {
        self.accounts.status(connection, self.cx)
    }

    /// How this computer's CLI of `provider` stands with its own login.
    pub fn own_login(&self, provider: Provider) -> Option<&'a ProviderStatus> {
        let mut clis = self.accounts.clis.iter();
        clis.find(|cli| cli.id == provider.id())
    }

    pub fn status(&self, connection: &Connection) -> Status {
        let (id, environment) = (&connection.id, &connection.environment_id);
        if self.is_here(environment) {
            return match self.status_of(id) {
                None => Status::Checking,
                Some(status) if status.auth == "ready" => Status::Connected,
                Some(status) if status.check_failed => Status::CheckFailed,
                Some(status) if !status.installed => Status::NoCli,
                Some(status) if status.auth == "login" => Status::SignInNeeded,
                Some(_) => Status::Unsure,
            };
        }
        if !self.paired || !self.peer(environment).is_some_and(|peer| peer.online) {
            return Status::Offline;
        }
        let managed = self.takes_sign_ins(environment, true);
        let place = self.fleet.environment(environment);
        match self.reported(id, environment) {
            // One just added there, before its computer has checked it.
            None if managed && place.is_some_and(|place| place.discovered_on.is_none()) => {
                Status::Checking
            }
            Some(status) if status.auth == "ready" => Status::Connected,
            Some(status) if status.needs_sign_in() && managed => Status::SignInNeeded,
            Some(status) if status.needs_sign_in() => Status::SignInNeededThere,
            _ => Status::NeedsAttention,
        }
    }

    /// Whether a sign-in of the account can be opened from here: on this computer, or on one that
    /// takes them from others.
    pub fn signs_in(&self, connection: &Connection, provider: Provider) -> bool {
        let environment = &connection.environment_id;
        self.is_here(environment)
            || (provider != Provider::Gemini && self.takes_sign_ins(environment, true))
    }

    /// Why it cannot be opened now (`signInUnavailable`). Only a check that found no CLI stops it:
    /// a sign-in waits for no check, and after a failed one it says itself what stops it.
    pub fn sign_in_blocked(&self, connection: &Connection, provider: Provider) -> Option<String> {
        let status = self.status_of(&connection.id);
        if self.is_here(&connection.environment_id) {
            return own_sign_in_blocked(status, provider);
        }
        let missing = status.is_some_and(|status| !status.installed);
        missing.then(|| {
            let name = provider.name();
            format!("Install the {name} CLI on its computer to sign in.")
        })
    }

    /// The login the account reports on Windows, to sign the same one in inside a distribution
    /// (`hostIdentity`). One that borrows that login signs in there instead.
    pub fn login_on_windows(&self, connection: &Connection) -> Option<&'a str> {
        let environment = self.fleet.environment(&connection.environment_id)?;
        let host = environment.discovered_on.as_ref()?;
        if self.fleet.lending(connection).is_some() {
            return None;
        }
        let mut connections = self.fleet.connections_of(&connection.account_id);
        let own = connections.find(|own| own.environment_id == *host)?;
        self.status_of(&own.id)?.account.as_deref()
    }

    /// Whether the environment `id` has the CLI of `provider` (`cliAvailable`): as this computer
    /// found it, or as the one that runs it says of its accounts.
    pub fn has_cli(&self, id: &str, provider: Provider) -> bool {
        if self.is_here(id) {
            return self.clis.has(id, provider);
        }
        let mut connections = self.fleet.connections.iter();
        self.takes_sign_ins(id, true)
            && connections.any(|connection| {
                let account = self.fleet.account(&connection.account_id);
                connection.environment_id == id
                    && account.is_some_and(|account| account.provider == provider)
                    && self
                        .reported(&connection.id, id)
                        .is_some_and(|status| status.installed)
            })
    }

    /// Whether an account of `provider` can be added in `environment` (`connectableProviders`).
    /// Antigravity keeps accounts apart on Windows alone, never inside WSL nor on a computer that
    /// signs in from here.
    fn takes(&self, environment: &Environment, provider: Provider) -> bool {
        let id = &environment.id;
        let here = self.is_here(id) && self.clis.has(id, provider);
        match provider {
            Provider::Gemini => here && environment.platform == "windows",
            _ => {
                let own = environment.discovered_on.is_none();
                here || (own && self.takes_sign_ins(id, true) && self.has_cli(id, provider))
            }
        }
    }

    /// The agents an account can be added of on the computer `view`.
    pub fn addable(&self, view: &str) -> Vec<Provider> {
        let environments = self.computer(view).map(|computer| computer.environments);
        let environments = environments.unwrap_or_default();
        let takes = |provider: &Provider| {
            let mut environments = environments.iter();
            environments.any(|environment| self.takes(environment, *provider))
        };
        Provider::ALL.into_iter().filter(takes).collect()
    }

    /// Where an account added on the computer `view` goes (`openAccount`): the environment this
    /// computer runs there, its own before one of its distributions, else one that takes sign-ins
    /// from here.
    pub fn environment_for(&self, view: &str) -> Option<&'a Environment> {
        let on = |place: &&Environment| place.view_id() == view;
        let places = || self.fleet.environments.iter().filter(on);
        let own = |place: &&Environment| place.discovered_on.is_none();
        let here = |place: &&Environment| self.is_here(&place.id);
        places()
            .filter(own)
            .find(here)
            .or_else(|| places().find(here))
            .or_else(|| {
                places()
                    .filter(own)
                    .find(|place| self.takes_sign_ins(&place.id, true))
            })
    }

    /// Where the account can also be connected while it has no connection there
    /// (`connectTargets`): this computer, a distribution of it that has the agent's CLI, which one
    /// removed there does not come back to by itself, and a computer that takes sign-ins from here.
    pub fn connectable(&self, account: &Account) -> Vec<ComputerView> {
        let (own, provider) = (self.own_computer(), account.provider);
        if self.here.is_none() {
            return Vec::new();
        }
        let mut computers = self.computers();
        computers.retain(|computer| {
            let mut places = computer.environments.iter();
            let offers = Some(&computer.id) == own
                || (provider != Provider::Gemini
                    && places.any(|place| {
                        let id = &place.id;
                        if computer.wsl && self.is_here(id) {
                            return self.clis.has(id, provider);
                        }
                        place.discovered_on.is_none()
                            && self.takes_sign_ins(id, true)
                            && self.has_cli(id, provider)
                    }));
            let mut connections = self.fleet.connections_of(&account.id);
            offers && !connections.any(|own| self.fleet.is_on(&own.environment_id, &computer.id))
        });
        computers
    }

    /// Whose files a connection may share (`sharedOptions`), by what each is chosen as: this
    /// computer's own, nobody's, or another account's of its agent there. One that others share
    /// from shares nobody else's.
    pub fn shareable(&self, connection: &Connection) -> Vec<(SharedString, SharedString)> {
        let mut connections = self.fleet.connections.iter();
        let is_source = connections
            .any(|other| other.shared_context_connection_id.as_ref() == Some(&connection.id));
        let provider = |own: &Connection| {
            let account = self.fleet.account(&own.account_id);
            account.map(|account| account.provider)
        };
        let others = self.fleet.connections.iter().filter(|other| {
            !is_source
                && other.id != connection.id
                && other.environment_id == connection.environment_id
                && other.shared_context_connection_id.is_none()
                && provider(other) == provider(connection)
        });
        let named = others.map(|other| {
            let account = self.fleet.account(&other.account_id);
            let name = account.map_or("Unavailable account".into(), |account| account.name.clone());
            (other.id.clone(), name)
        });
        let own = [
            (COMPUTER.into(), "This computer’s context".into()),
            (ALONE.into(), "This account only".into()),
        ];
        own.into_iter().chain(named).collect()
    }

    /// How the computer stands (`computerStatus`), and whether it can be reached.
    pub fn state(&self, computer: &ComputerView) -> (&'static str, bool) {
        let mut environments = computer.environments.iter();
        if computer.wsl && environments.any(|place| self.is_here(&place.id)) {
            return (self.distribution(&computer.environments[0]), true);
        }
        if Some(&computer.id) == self.own_computer() {
            let state = if self.running {
                "Working"
            } else {
                "This computer"
            };
            return (state, true);
        }
        let mut online = computer
            .environments
            .iter()
            .filter_map(|place| self.peer(&place.id))
            .filter(|peer| self.paired && peer.online)
            .peekable();
        if online.peek().is_none() {
            return ("Offline", false);
        }
        match online.any(|peer| !peer.running.is_empty()) {
            true => ("Working", true),
            false => ("Online", true),
        }
    }

    /// How a distribution stands in Windows (`distroState`), or nothing where that says nothing of
    /// it.
    fn distribution(&self, environment: &Environment) -> &'static str {
        let own = self.here.and_then(|here| self.fleet.environment(&here.id));
        let on_windows = self.here.is_some_and(|here| here.platform == "windows");
        let (Some(own), Some(name)) = (own, &environment.distribution) else {
            return "";
        };
        if own.computer_id != environment.computer_id || !on_windows {
            return "";
        }
        if self.clis.trouble.is_some() {
            return "WSL state unavailable";
        }
        let Some(found) = &self.clis.found else {
            return "Checking WSL…";
        };
        let mut distributions = found.distributions.iter();
        let known = distributions.find(|known| known.name.to_lowercase() == name.to_lowercase());
        match known.map(|known| known.running) {
            None => "Not detected in Windows",
            Some(None) => "WSL state unavailable",
            Some(Some(true)) => "WSL running",
            Some(Some(false)) => "WSL stopped",
        }
    }

    /// Whether it is a server no one sits at, as it says itself (`serverComputer`).
    pub fn is_server(&self, computer: &ComputerView) -> bool {
        let mut places = computer.environments.iter();
        places.any(|place| {
            let features = self.peer(&place.id).map(|peer| peer.features.iter());
            let mut features = features.into_iter().flatten();
            features.any(|feature| feature == "server")
        })
    }

    /// The accounts of `provider` connected on the computer `view` (`computerAccounts`).
    pub fn accounts_on(&self, view: &str, provider: Provider) -> Vec<&'a Account> {
        let accounts = self.fleet.accounts.iter();
        let there = |account: &&Account| {
            let mut connections = self.fleet.connections_of(&account.id);
            account.provider == provider
                && connections.any(|own| self.fleet.is_on(&own.environment_id, view))
        };
        accounts.filter(there).collect()
    }

    /// The accounts connected on no computer of the user's (`unassignedAccounts`).
    pub fn unassigned(&self) -> Vec<&'a Account> {
        let accounts = self.fleet.accounts.iter();
        let placed = |account: &&Account| {
            let mut connections = self.fleet.connections_of(&account.id);
            connections.any(|own| {
                let place = self.fleet.environment(&own.environment_id);
                place.is_some_and(|place| self.fleet.computer(&place.computer_id).is_some())
            })
        };
        accounts.filter(|account| !placed(account)).collect()
    }

    /// What the last look says of the CLI of `provider` in `environment` (`inventoryLabel`).
    pub fn installation(&self, environment: &str, provider: Provider) -> &'static str {
        let inventory = self.clis.inventory(environment);
        let entry = inventory.and_then(|inventory| inventory.entry(provider));
        match inventory {
            Some(known) if known.checking && entry.is_some() => "Updating…",
            Some(known) if known.checking => "Checking installation…",
            Some(known) if known.error.is_some() && entry.is_some() => "Last check",
            Some(known) if known.error.is_some() => "Installation unknown",
            _ => match entry.map(|entry| entry.path.is_some()) {
                Some(true) => "Installed",
                Some(false) => "Not installed",
                None => "Installation unknown",
            },
        }
    }

    /// The name of the environment `id` (`locationName`).
    pub fn place_name(&self, id: &str) -> SharedString {
        let place = self.fleet.environment(id);
        place.map_or("Unknown environment".into(), |place| place.name.clone())
    }

    /// The account's connections on the computer `view`, or all of them.
    pub fn connections_on(&self, account: &str, view: Option<&str>) -> Vec<&'a Connection> {
        let connections = self.fleet.connections.iter();
        let on = |own: &&Connection| {
            own.account_id == account
                && view.is_none_or(|view| self.fleet.is_on(&own.environment_id, view))
        };
        connections.filter(on).collect()
    }

    /// An account's connections that a name given on the computer `view` alone goes to, and its
    /// others (`splitByName`).
    pub fn split_by_name(
        &self,
        account: &str,
        view: Option<&str>,
    ) -> (Vec<&'a Connection>, Vec<&'a Connection>) {
        let here = self.connections_on(account, view);
        let here = self.fleet.named_together(&here);
        let all = self.connections_on(account, None).into_iter();
        let elsewhere = all.filter(|own| !here.iter().any(|named| named.id == own.id));
        let elsewhere = elsewhere.collect();
        (here, elsewhere)
    }

    /// Who the connection's login says it is.
    pub fn login_of(&self, connection: &Connection) -> Option<&'a str> {
        identity(self.status_of(&connection.id))
    }
}

/// As `Standing::sign_in_blocked`, for a login of this computer's.
pub fn own_sign_in_blocked(status: Option<&ProviderStatus>, provider: Provider) -> Option<String> {
    let missing = status.is_some_and(|status| !status.installed && !status.check_failed);
    missing.then(|| {
        let name = provider.name();
        format!("Install the {name} CLI on this computer, then refresh Connections to sign in.")
    })
}
