//! Provider discovery is scoped to a computer, then an execution environment,
//! then a login profile. Terminal identity is transient. It can link two
//! connections to a label, but it never becomes account data.
use crate::{Account, Connection, Environment, Fields, Fleet, Meta, Properties, Provider, new_id};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Cli {
    pub id: Provider,
    pub path: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Distribution {
    pub id: String,
    pub name: String,
    pub running: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Discovery {
    pub distributions: Vec<Distribution>,
    pub warning: Option<String>,
}

fn same_distribution(env: &Environment, name: &str) -> bool {
    env.platform == "wsl"
        && !name.is_empty()
        && env.string("distribution").to_lowercase() == name.to_lowercase()
}

/// An unconnected discovery can be superseded by a standalone installation
/// that the user grouped with its Windows host. Keep registered accounts.
fn reconcile(fleet: &mut Fleet, host: &str, computer: &str) {
    let standalone: HashSet<_> = fleet
        .environments
        .iter()
        .filter(|env| {
            env.platform == "wsl"
                && env.computer_id == computer
                && env.string("discoveredOn").is_empty()
        })
        .map(|env| env.string("distribution").to_lowercase())
        .collect();
    fleet.environments.retain(|env| {
        env.string("discoveredOn") != host
            || !standalone.contains(&env.string("distribution").to_lowercase())
            || fleet.connections.iter().any(|c| c.environment_id == env.id)
    });
}

impl Discovery {
    pub fn state(&self, env: &Environment) -> Option<&Distribution> {
        self.distributions
            .iter()
            .find(|d| same_distribution(env, &d.name))
    }

    /// Return only the updated environment list. Empty or partial inventory
    /// never deletes an offline distribution. Never move an unrelated host.
    pub fn register(&self, fleet: &Fleet, host: &str) -> Result<Option<Vec<Environment>>, String> {
        let windows = fleet
            .environment(host)
            .filter(|env| env.platform == "windows" && env.string("discoveredOn").is_empty())
            .ok_or("Choose a Windows computer.")?;
        let computer = &windows.computer_id;
        let mut next = fleet.clone();
        for env in &mut next.environments {
            if env.platform == "wsl" && env.string("discoveredOn") == host {
                env.computer_id.clone_from(computer);
            }
        }
        reconcile(&mut next, host, computer);
        for entry in &self.distributions {
            if entry.id.is_empty() || entry.name.trim().is_empty() {
                return Err("Invalid WSL discovery.".into());
            }
            let mut matched = false;
            for env in &mut next.environments {
                let owner = env.string("discoveredOn");
                let owned = owner.is_empty() || owner == host;
                let same =
                    env.computer_id == *computer && owned && same_distribution(env, &entry.name);
                if env.id == entry.id && !same {
                    return Err("This distribution belongs to a different computer.".into());
                }
                if same {
                    env.extra.insert("discoveredOn".into(), json!(host));
                    matched = true;
                }
            }
            if matched {
                continue;
            }
            let mut extra = Fields::new();
            extra.insert("discoveredOn".into(), json!(host));
            extra.insert("distribution".into(), json!(entry.name));
            next.environments.push(Environment {
                id: entry.id.clone(),
                name: format!("WSL · {}", entry.name),
                platform: "wsl".into(),
                computer_id: computer.clone(),
                extra,
            });
        }
        reconcile(&mut next, host, computer);
        Ok((next.environments != fleet.environments).then_some(next.environments))
    }
}

/// Only local Windows and this exact managed distribution support installation.
pub fn managed_by<'a>(fleet: &'a Fleet, host: &str, id: &str) -> Option<&'a Environment> {
    let env = fleet.environment(id)?;
    let windows = fleet.environment(host)?;
    (id != host
        && windows.platform == "windows"
        && windows.string("discoveredOn").is_empty()
        && env.platform == "wsl"
        && env.string("discoveredOn") == host
        && env.computer_id == windows.computer_id
        && !env.string("distribution").is_empty())
    .then_some(env)
}

pub fn offers(fleet: &Fleet, env: &str, provider: Provider) -> bool {
    fleet.connections.iter().any(|c| {
        c.environment_id == env
            && fleet
                .account(&c.account_id)
                .is_some_and(|a| a.provider == provider)
    })
}

pub(crate) fn login(state: Option<&Value>) -> Option<&str> {
    let state = state.filter(|v| v["auth"] == "ready" && v["checkFailed"] != true)?;
    state["account"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn remember(ids: &mut Vec<String>, id: &str) {
    if !ids.iter().any(|v| v == id) {
        ids.push(id.to_owned())
    }
}

/// Discovery adds labels and connections. Applying a plan does not replace
/// metadata, an active chat, the user's provider choice, or other preferences.
#[derive(Debug)]
pub struct Additions {
    environment: String,
    remembered: Option<(Option<Value>, Value)>,
    accounts: Vec<Account>,
    connections: Vec<Connection>,
}

impl Additions {
    pub fn connections(&self) -> &[Connection] {
        &self.connections
    }

    /// Plan a single environment against the current fleet. Recheck the
    /// caller's scope after every asynchronous inventory and account probe.
    pub fn plan(
        meta: &Meta,
        host: &str,
        environment: &str,
        detected: &[Provider],
        terminals: &HashMap<Provider, Value>,
        statuses: &HashMap<String, Value>,
    ) -> Option<Self> {
        let place = meta.fleet.environment(environment)?;
        let managed = managed_by(&meta.fleet, host, environment).is_some();
        if !managed && (environment != host || !place.string("discoveredOn").is_empty()) {
            return None;
        }
        // Future versions can add new preference shapes. Never overwrite an
        // unrecognised remembrance list or reconnect accounts it may cover.
        if managed
            && let Some(data) = meta.preferences.get("distributionAccounts")
            && !data.is_null()
            && (!data.is_object()
                || data.get(environment).is_some_and(|row| {
                    row.as_array()
                        .is_none_or(|items| items.iter().any(|id| !id.is_string()))
                }))
        {
            return None;
        }
        let mut fleet = meta.fleet.clone();
        let before = meta.preferences["distributionAccounts"].get(environment);
        let mut known = before
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect::<Vec<_>>();
        let previous = known.clone();
        let detected = detected
            .iter()
            .copied()
            .filter(|p| !managed || *p != Provider::Gemini);
        if managed {
            for provider in detected.clone() {
                inherit(
                    &mut fleet,
                    environment,
                    host,
                    provider,
                    &mut known,
                    login(terminals.get(&provider)),
                    statuses,
                );
            }
            known.retain(|id| fleet.account(id).is_some() || fleet.connection(id).is_some());
        }
        for provider in detected {
            // A desktop terminal grant is neither a Windows lender nor
            // a reason to hide the distribution's own independent login.
            let inherits = managed
                && fleet.connections.iter().any(|c| {
                    c.environment_id == host
                        && !c.terminal_login()
                        && fleet
                            .account(&c.account_id)
                            .is_some_and(|a| a.provider == provider)
                });
            if offers(&fleet, environment, provider) || inherits {
                continue;
            }
            let account = terminal_account(
                &mut fleet,
                environment,
                provider,
                login(terminals.get(&provider)),
                statuses,
            );
            connect(&mut fleet, environment, account, true);
        }
        let connections = fleet.connections.split_off(meta.fleet.connections.len());
        let remembered = (managed && previous != known).then(|| (before.cloned(), json!(known)));
        if connections.is_empty() && remembered.is_none() {
            return None;
        }
        Some(Self {
            environment: environment.to_owned(),
            remembered,
            accounts: fleet.accounts.split_off(meta.fleet.accounts.len()),
            connections,
        })
    }

    pub fn apply(&self, meta: &mut Meta) {
        meta.fleet.accounts.extend(self.accounts.iter().cloned());
        meta.fleet
            .connections
            .extend(self.connections.iter().cloned());
        if let Some((_, known)) = &self.remembered {
            meta.preferences["distributionAccounts"][&self.environment] = known.clone();
        }
    }

    /// A storage failure may arrive after another computer changed an account.
    /// Roll back only the new records still identical to this failed edit.
    pub fn rollback(self, meta: &mut Meta) {
        meta.fleet
            .connections
            .retain(|c| !self.connections.contains(c));
        meta.fleet.accounts.retain(|a| {
            !self.accounts.contains(a)
                || meta.fleet.connections.iter().any(|c| c.account_id == a.id)
        });
        if let Some((was, known)) = self.remembered
            && let Some(current) = meta.preferences["distributionAccounts"].as_object_mut()
            && current.get(&self.environment) == Some(&known)
        {
            if let Some(was) = was {
                current.insert(self.environment, was);
            } else {
                current.remove(&self.environment);
            }
        }
    }
}

fn connect(fleet: &mut Fleet, env: &str, account_id: String, terminal: bool) {
    fleet.connections.push(Connection {
        id: new_id(),
        environment_id: env.into(),
        account_id,
        profile: if terminal { "existing" } else { "isolated" }.into(),
        extra: Fields::new(),
    });
}

fn terminal_account(
    fleet: &mut Fleet,
    env: &str,
    p: Provider,
    identity: Option<&str>,
    statuses: &HashMap<String, Value>,
) -> String {
    if let Some(identity) = identity
        && let Some(matched) = fleet.connections.iter().find(|c| {
            c.environment_id != env
                && !c.terminal_login()
                && fleet
                    .account(&c.account_id)
                    .is_some_and(|a| a.provider == p)
                && login(statuses.get(&c.id)) == Some(identity)
        })
    {
        return matched.account_id.clone();
    }
    let name = format!("{} CLI login", p.name());
    if let Some(label) = fleet.accounts.iter().find(|a| {
        a.provider == p && a.name == name && fleet.account_connections(&a.id).next().is_none()
    }) {
        return label.id.clone();
    }
    let id = new_id();
    fleet.accounts.push(Account {
        id: id.clone(),
        name,
        provider: p,
        purpose: "personal".into(),
        extra: Fields::new(),
    });
    id
}

fn inherit(
    fleet: &mut Fleet,
    env: &str,
    host: &str,
    provider: Provider,
    known: &mut Vec<String>,
    identity: Option<&str>,
    statuses: &HashMap<String, Value>,
) {
    for c in &fleet.connections {
        if c.environment_id == env {
            remember(known, &c.account_id);
        }
    }
    let identity = identity.filter(|_| !offers(fleet, env, provider));
    // Iterate only the host's existing connections, in the user's order.
    for i in 0..fleet.connections.len() {
        let c = &fleet.connections[i];
        if c.environment_id != host
            || c.terminal_login()
            || !fleet
                .account(&c.account_id)
                .is_some_and(|a| a.provider == provider)
            || c.profile != "isolated"
                && !statuses
                    .get(&c.id)
                    .is_some_and(|state| state["auth"] == "ready" && state["checkFailed"] != true)
        {
            continue;
        }
        if known.contains(&c.account_id) || known.contains(&c.id) {
            remember(known, &c.id);
            continue;
        }
        let account = login(statuses.get(&c.id));
        let mut here = fleet
            .connections
            .iter()
            .filter(|other| other.environment_id == env);
        if account.is_some()
            && here
                .clone()
                .any(|other| login(statuses.get(&other.id)) == account)
        {
            continue;
        }
        let terminal = identity.is_some()
            && identity == account
            && !here.any(|other| other.profile == "existing");
        remember(known, &c.account_id);
        remember(known, &c.id);
        connect(fleet, env, c.account_id.clone(), terminal);
    }
}

#[cfg(test)]
mod tests;
