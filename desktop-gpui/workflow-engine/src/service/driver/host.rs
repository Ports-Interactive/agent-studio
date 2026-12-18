//! A read-only view of the execution environment. No provider, storage or network calls.
use super::*;
use studio_domain::{Connection, Fleet};
use studio_relay::ConnectionStatus;
use studio_usage::{
    AccountActivity, account_activity, balance_candidates, balanced_account, excluded_connections,
    workflow_candidates,
};

#[derive(Default)]
pub(in crate::service) struct Catalogue {
    pub definitions: HashMap<String, WorkflowDoc>,
    pub runs: HashMap<String, (u64, WorkflowRun)>,
}

pub(in crate::service) struct Host<'a> {
    pub world: &'a World,
    pub local: &'a str,
    pub catalogue: &'a Catalogue,
    pub now: u64,
    pub activity: std::cell::RefCell<Option<HashMap<String, AccountActivity>>>,
    pub reserved: std::cell::RefCell<HashMap<String, usize>>,
}

pub(in crate::service) struct Blocked {
    pub reason: String,
    pub account: bool,
}

impl<'a> Host<'a> {
    pub fn new(world: &'a World, local: &'a str, catalogue: &'a Catalogue, now: u64) -> Self {
        Self {
            world,
            local,
            catalogue,
            now,
            activity: Default::default(),
            reserved: Default::default(),
        }
    }
    pub fn fleet(&self) -> &Fleet {
        &self.world.meta.fleet
    }
    pub fn local_location(&self) -> Location {
        Location {
            computer_id: self
                .fleet()
                .environment(self.local)
                .map_or_else(|| self.local.into(), |e| e.computer_id.clone()),
            environment_id: self.local.into(),
            ..Default::default()
        }
    }
    pub fn name(&self, env: &str) -> &str {
        let Some(e) = self.fleet().environment(env) else {
            return "its computer";
        };
        if e.platform == "wsl" && !e.string("discoveredOn").is_empty() {
            return &e.name;
        }
        self.fleet()
            .computers
            .iter()
            .find(|c| c.id == e.computer_id)
            .map_or(&e.name, |c| c.name.as_str())
    }
    pub fn account_name(&self, connection: &str) -> &str {
        self.fleet()
            .owner(connection)
            .map_or("its account", |a| a.name.as_str())
    }
    pub fn owner<'b>(&'b self, id: &'b str) -> &'b str {
        self.fleet()
            .environment(id)
            .and_then(|e| e.get("discoveredOn").as_str())
            .unwrap_or(id)
    }
    pub fn presence(&self, id: &str) -> Option<&Presence> {
        let owner = self.owner(id);
        self.world
            .presence
            .iter()
            .find(|p| p.environment_id == owner)
    }
    pub fn online(&self, env: &str) -> Option<bool> {
        if self.owner(env) == self.local {
            return Some(true);
        }
        self.presence(env).map(|p| p.online)
    }
    pub fn server(&self, id: &str) -> bool {
        self.presence(id)
            .is_some_and(|p| p.features.iter().any(|f| f == "server"))
    }
    pub fn auth(&self, c: &Connection) -> Option<&ConnectionStatus> {
        self.presence(&c.environment_id)
            .filter(|p| p.online)?
            .connections
            .iter()
            .find(|a| a.connection_id == c.id)
    }
    pub fn chat(&self, id: &str) -> Option<&Chat> {
        self.world.chats.get(id).map(AsRef::as_ref)
    }
    pub fn exhausted(&self, settings: &Settings) -> Option<u64> {
        let snapshot = self.world.usage.get(settings);
        studio_usage::exhausted_until(snapshot.as_ref(), settings, self.now)
    }
    pub fn readiness(
        &self,
        settings: &Settings,
        location: Option<&Location>,
    ) -> Result<(), Blocked> {
        let connection = settings
            .connection_id
            .as_deref()
            .and_then(|id| self.fleet().connection(id));
        let env = location
            .map(Location::target)
            .or_else(|| connection.map(|c| c.environment_id.as_str()))
            .unwrap_or(self.local);
        if self.online(env) != Some(true) {
            return Err(Blocked {
                reason: format!("Waiting for {}", self.name(env)),
                account: false,
            });
        }
        let Some(c) = connection else {
            let may = self.candidates(env, settings.provider, |_| true);
            let login = may
                .iter()
                .find(|c| self.auth(c).is_some_and(|a| a.auth == "login"));
            return Err(Blocked {
                reason: if settings.connection_id.is_some() {
                    "Its account is no longer connected".into()
                } else if let Some(c) = login {
                    format!("{} needs sign-in", self.account_name(&c.id))
                } else if let Some(c) = may.first() {
                    format!("Waiting for {}", self.account_name(&c.id))
                } else {
                    format!(
                        "No {} account on {}",
                        settings.provider.name(),
                        self.name(env)
                    )
                },
                account: true,
            });
        };
        if c.environment_id != env
            || self
                .fleet()
                .owner(&c.id)
                .is_none_or(|a| a.provider != settings.provider)
        {
            return Err(Blocked {
                reason: "Its account is no longer connected".into(),
                account: true,
            });
        }
        let auth = self.auth(c);
        if auth.is_some_and(|a| a.auth == "login") {
            return Err(Blocked {
                reason: format!("{} needs sign-in", self.account_name(&c.id)),
                account: true,
            });
        }
        if auth.is_none_or(|a| !a.installed || a.auth != "ready") {
            return Err(Blocked {
                reason: format!("Waiting for {}", self.account_name(&c.id)),
                account: false,
            });
        }
        Ok(())
    }

    fn candidates(
        &self,
        env: &str,
        provider: Provider,
        filter: impl Fn(&Connection) -> bool,
    ) -> Vec<&Connection> {
        let fleet = self.fleet();
        let here = fleet
            .connections
            .iter()
            .filter(|c| {
                c.environment_id == env
                    && fleet
                        .account(&c.account_id)
                        .is_some_and(|a| a.provider == provider)
            })
            .collect::<Vec<_>>();
        let prefs = &self.world.meta.preferences;
        let left = if prefs["balanceAccounts"] == true {
            excluded_connections(prefs, fleet)
        } else {
            HashSet::new()
        };
        workflow_candidates(&here, &left, filter)
    }
    pub fn least_used(
        &self,
        settings: &Settings,
        location: Option<&Location>,
        excluded: &[String],
    ) -> (Option<String>, Vec<String>) {
        let env = location.map_or(self.local, Location::target);
        let fleet = self.fleet();
        let mut eligible = self.candidates(env, settings.provider, |c| {
            !excluded.contains(&c.id)
                && self
                    .auth(c)
                    .is_none_or(|a| a.installed && a.auth != "login")
        });
        let ready = |c: &&Connection| {
            self.auth(c)
                .is_some_and(|a| a.installed && a.auth == "ready")
        };
        if eligible.iter().any(ready) {
            eligible.retain(ready);
        }
        if eligible.is_empty() {
            return (None, vec![]);
        }
        let mut activity = self.activity.borrow_mut();
        let previous = activity.get_or_insert_with(|| {
            account_activity(self.world.chats.values().map(AsRef::as_ref), fleet)
        });
        let mut candidates = balance_candidates(
            eligible.iter().copied(),
            settings.provider,
            &self.world.usage,
            previous,
        );
        let reserved = self.reserved.borrow();
        let mut refresh = vec![];
        for (reading, connection) in candidates.iter_mut().zip(eligible) {
            reading.running += reserved.get(&connection.account_id).copied().unwrap_or(0);
            if reading.snapshot.is_none() {
                refresh.push(connection.id.clone());
            }
        }
        (
            balanced_account(&candidates, settings, self.now, None),
            refresh,
        )
    }

    pub fn reserve(&self, connection_id: Option<&str>) {
        if let Some(c) = connection_id.and_then(|id| self.fleet().connection(id)) {
            *self
                .reserved
                .borrow_mut()
                .entry(c.account_id.clone())
                .or_default() += 1;
        }
    }
}

impl Driver {
    pub(super) fn least_used(
        &mut self,
        host: &Host<'_>,
        settings: &Settings,
        location: Option<&Location>,
        excluded: &[String],
    ) -> Option<String> {
        let (connection, refresh) = host.least_used(settings, location, excluded);
        for id in refresh {
            self.refresh_usage(Some(&id), settings.provider);
        }
        connection
    }

    pub(super) fn refresh_usage(&mut self, connection: Option<&str>, provider: Provider) {
        if let Some(id) = connection
            && !self.refresh.insert(id.to_owned())
        {
            return;
        }
        self.notify(
            "refreshUsage",
            json!({"connectionId":connection,"provider":provider}),
        );
    }

    pub(super) fn workflow_account(
        &self,
        host: &Host<'_>,
        provider: Provider,
        location: &Location,
    ) -> Option<String> {
        let mut assistant = None;
        let mut source = None;
        let mut seen = HashSet::new();
        let mut run = &self.run;
        let mut id = &self.id;
        while seen.insert(id) {
            if run.mode == "dynamic" {
                if let Some(session) = run
                    .sessions
                    .iter()
                    .rev()
                    .find(|s| s.ended_at.is_none())
                    .or_else(|| run.sessions.last())
                {
                    source = host
                        .chat(&session.conversation_id)
                        .and_then(|c| c.settings.connection_id.as_deref())
                        .or(session.connection_id.as_deref());
                    if source.is_some() {
                        break;
                    }
                }
            } else if assistant.is_none()
                && let Some(definition) = run
                    .definition
                    .as_ref()
                    .and_then(|d| host.catalogue.definitions.get(&d.id))
            {
                assistant = host
                    .chat(text(&definition.body["assistant"]["conversationId"]))
                    .and_then(|c| c.settings.connection_id.as_deref());
            }
            let Some(parent) = &run.parent else {
                break;
            };
            id = &parent.run_id;
            let Some((_, ancestor)) = host.catalogue.runs.get(id) else {
                break;
            };
            run = ancestor;
        }
        let account = host.fleet().owner(source.or(assistant)?)?;
        if account.provider != provider {
            return None;
        }
        host.fleet()
            .connections
            .iter()
            .find(|c| c.account_id == account.id && c.environment_id == location.target())
            .map(|c| c.id.clone())
    }
}
