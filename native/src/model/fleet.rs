//! How the registry of the user's computers and accounts changes here, on its JSON as it is saved
//! (src/lib/fleet.ts and src/lib/locations.ts): the distributions Windows found, the accounts that
//! join them, an account given a name of its own on one computer, and which files a profile shares.
//! What a server with no window needs of it too is the core's (server/fleet.rs).
use super::{
    accounts::ProviderStatus,
    message::Provider,
    settings::{Connection, Fleet, Installation, list_of},
};
use agent_studio_core::server::{self, Identities};
use gpui_kit::SharedString;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// A WSL distribution of this Windows computer (`discover_wsl`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Distribution {
    pub id: SharedString,
    pub name: SharedString,
    /// None where Windows does not say.
    #[serde(default)]
    pub running: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Discovery {
    pub distributions: Vec<Distribution>,
    #[serde(default)]
    pub warning: Option<SharedString>,
}

/// The computer's own CLI context, as the source of what a profile shares.
pub const COMPUTER: &str = "computer";
/// A profile that shares nothing.
pub const ALONE: &str = "";

/// The registry within the settings as they are saved.
pub fn registry(raw: &mut Map<String, Value>) -> &mut Value {
    raw.entry("fleet").or_insert_with(|| json!({}))
}

/// The list `name` of the registry, to change in place.
pub fn entries<'a>(fleet: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    if !fleet.is_object() {
        *fleet = json!({});
    }
    let fleet = fleet.as_object_mut().expect("it was made an object");
    list_of(fleet, name)
}

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    value[name].as_str()
}

fn list<'a>(fleet: &'a Value, name: &str) -> &'a [Value] {
    fleet[name].as_array().map_or(&[], Vec::as_slice)
}

fn provider_of<'a>(fleet: &'a Value, connection: &Value) -> Option<&'a str> {
    let account = text(connection, "accountId")?;
    let mut accounts = list(fleet, "accounts").iter();
    text(accounts.find(|known| known["id"] == account)?, "provider")
}

/// The account a CLI says it is signed in to (`loginIdentity`): none while that is not known, while
/// it is signed out, and where it names none.
pub fn identity(status: Option<&ProviderStatus>) -> Option<&str> {
    let status = status.filter(|status| status.auth != "unknown" && status.auth != "login")?;
    let account = status.account.as_deref()?.trim();
    (!account.is_empty()).then_some(account)
}

/// Whether an account is known to be another login here than elsewhere (`anotherLogin`): both
/// report who they are and share nobody.
pub fn another_login(here: &[Option<&str>], elsewhere: &[Option<&str>]) -> bool {
    let named = |logins: &[Option<&str>]| logins.iter().any(Option::is_some);
    let shared = |login: &Option<&str>| login.is_some() && here.contains(login);
    named(here) && named(elsewhere) && !elsewhere.iter().any(shared)
}

/// Names the distributions Windows has among the computers (`registerWslEnvironments`), each as one
/// this computer runs. One that is gone for now stays, with the accounts connected there.
pub fn register_distributions(fleet: &mut Value, here: &Installation, found: &Discovery) {
    let environments = list(fleet, "environments");
    let host = environments.iter().find(|place| place["id"] == *here.id);
    let Some(host) = host.filter(|_| here.platform == "windows") else {
        return;
    };
    let (host, computer) = (host["id"].clone(), host["computerId"].clone());
    // They stay with their Windows as the user groups that under another computer.
    for place in entries(fleet, "environments") {
        if place["discoveredOn"] == host {
            place["computerId"] = computer.clone();
        }
    }
    server::reconcile_discovered_wsl(fleet);
    for distribution in &found.distributions {
        let named = |place: &Value| {
            let name = text(place, "distribution");
            text(place, "platform") == Some("wsl")
                && place["computerId"] == computer
                && name.is_some_and(|name| name.to_lowercase() == distribution.name.to_lowercase())
        };
        let environments = entries(fleet, "environments");
        let mut known = false;
        for place in environments.iter_mut() {
            if place["id"] == *distribution.id || named(place) {
                place["discoveredOn"] = host.clone();
                known = true;
            }
        }
        if !known {
            environments.push(json!({
                "id": distribution.id, "computerId": computer, "platform": "wsl",
                "name": format!("WSL · {}", distribution.name),
                "distribution": distribution.name, "discoveredOn": host,
            }));
        }
    }
    server::reconcile_discovered_wsl(fleet);
}

/// Has the accounts of `provider` that Windows is signed in to join the distribution `environment`
/// it manages (`addHostAccounts`), under the same names: each a separate profile there, which
/// signs in once, since a login never moves between computers. While the distribution has no
/// account of the agent, its terminal login joins as the account it reports, and an account
/// another connection there reports already is left out. `known` holds every account the
/// distribution has had and the Windows connections they joined from, so that one removed there
/// never comes back by itself, nor joins twice one that was given another name.
pub fn add_host_accounts(
    fleet: &mut Value,
    environment: &str,
    provider: Provider,
    known: &mut Vec<SharedString>,
    signed_in: impl Fn(&str) -> bool,
    identities: &Identities,
    mut new_id: impl FnMut() -> SharedString,
) {
    let mut places = list(fleet, "environments").iter();
    let host = places.find(|place| place["id"] == environment);
    let host = host.and_then(|place| text(place, "discoveredOn"));
    let Some(host) = host.filter(|_| provider != Provider::Gemini) else {
        return;
    };
    let host = host.to_owned();
    let connections = list(fleet, "connections").iter();
    let here: Vec<Value> = connections
        .filter(|connection| connection["environmentId"] == environment)
        .cloned()
        .collect();
    for account in here.iter().filter_map(|own| text(own, "accountId")) {
        remember(known, account);
    }
    let offers = |own: &Value| provider_of(fleet, own) == Some(provider.id());
    let login = (environment.to_owned(), provider.id().to_owned());
    let login = identities.logins.get(&login);
    let login = login.filter(|_| !here.iter().any(offers));
    let reports = |own: &Value| identities.connections.get(text(own, "id")?);
    let mut added: Vec<Value> = Vec::new();
    for connection in list(fleet, "connections") {
        let (Some(id), Some(account)) = (text(connection, "id"), text(connection, "accountId"))
        else {
            continue;
        };
        let has_login = connection["profile"] == "isolated" || signed_in(id);
        if connection["environmentId"] != host || !offers(connection) || !has_login {
            continue;
        }
        if known.iter().any(|known| known == account || known == id) {
            remember(known, id);
            continue;
        }
        let own = reports(connection);
        let mut there = here.iter().chain(&added);
        if own.is_some() && there.any(|other| reports(other) == own) {
            continue;
        }
        let mut there = here.iter().chain(&added);
        let terminal =
            login.is_some() && login == own && !there.any(|other| other["profile"] == "existing");
        added.push(json!({
            "id": new_id(), "environmentId": environment, "accountId": account,
            "profile": if terminal { "existing" } else { "isolated" },
        }));
        remember(known, account);
        remember(known, id);
    }
    entries(fleet, "connections").extend(added);
}

fn remember(known: &mut Vec<SharedString>, id: &str) {
    if !known.iter().any(|known| known == id) {
        known.push(id.to_owned().into());
    }
}

/// Keeps on this device which accounts the distribution `environment` has had, without those that are
/// gone.
pub fn remember_accounts(
    raw: &mut Map<String, Value>,
    environment: &str,
    mut known: Vec<SharedString>,
) {
    let fleet = registry(raw);
    let there = |id: &SharedString| {
        let mut all = list(fleet, "accounts")
            .iter()
            .chain(list(fleet, "connections"));
        all.any(|entry| entry["id"] == **id)
    };
    known.retain(there);
    let preferences = raw.entry("preferences").or_insert_with(|| json!({}));
    let remembered = &preferences["distributionAccounts"][environment];
    let before = remembered.as_array().map_or(&[][..], Vec::as_slice);
    if !before.iter().eq(known.iter().map(|id| &**id)) {
        preferences["distributionAccounts"][environment] = json!(known);
    }
}

/// Gives `connections` an account of their own (`separateAccount`), so that its name is theirs
/// alone and the other computers keep the one they had. It stands beside that one, and what this
/// device remembers by account counts for it too.
pub fn separate_account(
    raw: &mut Map<String, Value>,
    connections: &[SharedString],
    account: Value,
) {
    let id = account["id"].clone();
    let moves = |connection: &Value| {
        let own = text(connection, "id");
        own.is_some_and(|own| connections.iter().any(|moved| moved == own))
    };
    let mut left: Vec<Value> = Vec::new();
    let fleet = registry(raw);
    for connection in entries(fleet, "connections") {
        if moves(connection) {
            left.push(std::mem::replace(&mut connection["accountId"], id.clone()));
        }
    }
    let accounts = entries(fleet, "accounts");
    let beside = accounts
        .iter()
        .position(|known| left.contains(&known["id"]));
    accounts.insert(beside.map_or(0, |at| at + 1), account);
    let Some(preferences) = raw.get_mut("preferences") else {
        return;
    };
    let remember = |ids: &mut Value| {
        if let Some(ids) = ids.as_array_mut()
            && ids.iter().any(|known| left.contains(known))
        {
            ids.push(id.clone());
        }
    };
    if let Some(excluded) = preferences.get_mut("balanceExcluded") {
        remember(excluded);
    }
    let distributions = preferences.get_mut("distributionAccounts");
    let distributions = distributions.and_then(Value::as_object_mut);
    distributions
        .into_iter()
        .flat_map(Map::values_mut)
        .for_each(remember);
}

/// Gives the account `account` the color the user chose (`withAccountColor`).
pub fn choose_color(raw: &mut Map<String, Value>, account: &str, color: &str, at: &str) {
    let colors = list_of(raw, "accountColors");
    colors.retain(|known| known["accountId"] != account);
    colors.push(json!({ "accountId": account, "color": color, "chosenAt": at }));
    // As every device stores them, so that equal lists compare equal.
    colors.sort_by(|a, b| text(a, "accountId").cmp(&text(b, "accountId")));
}

/// Names this computer, and puts it with its distributions under the computer `group`.
pub fn group_computer(fleet: &mut Value, here: &str, name: &str, group: &str) {
    let mut places = list(fleet, "environments").iter();
    let own = places.find(|place| place["id"] == here);
    let Some(own) = own.map(|place| place["computerId"].clone()) else {
        return;
    };
    for computer in entries(fleet, "computers") {
        if computer["id"] == own {
            computer["name"] = name.into();
        }
    }
    if own == group {
        return;
    }
    for place in entries(fleet, "environments") {
        if place["id"] == here || place["discoveredOn"] == here {
            place["computerId"] = group.into();
        }
    }
    server::reconcile_discovered_wsl(fleet);
}

/// Has a connection share the files of `source` (`applySharedContextChoice`): this computer's,
/// another account's by its connection, or nobody's. A terminal login that shares nothing becomes
/// a separate profile of the same account, and the terminal keeps its login and files.
pub fn choose_shared(connection: &mut Value, source: &str) {
    let Some(connection) = connection.as_object_mut() else {
        return;
    };
    connection.remove("sharedContextConnectionId");
    connection.remove("sharedContext");
    match source {
        COMPUTER => {}
        ALONE => {
            if connection.get("profile").and_then(Value::as_str) == Some("existing") {
                connection.insert("profile".into(), "isolated".into());
                connection.insert("fromTerminalLogin".into(), true.into());
            }
            connection.insert("sharedContext".into(), "none".into());
        }
        other => {
            connection.insert("sharedContextConnectionId".into(), other.into());
        }
    }
}

impl Connection {
    /// Whose files it shares (`sharedContextChoice`): `COMPUTER`, `ALONE`, or a connection. A
    /// terminal login is this computer's context by itself.
    pub fn shares(&self) -> SharedString {
        match &self.shared_context_connection_id {
            Some(source) => source.clone(),
            None if self.shared_context.as_deref() == Some("none") => ALONE.into(),
            None => COMPUTER.into(),
        }
    }

    /// The CLI's own login on its computer, rather than a profile of Agent Studio's.
    pub fn is_terminal_login(&self) -> bool {
        self.profile == "existing"
    }
}

impl Fleet {
    /// The connections that always share one name with `connections` (`namedTogether`): themselves,
    /// and around a Codex login every profile in WSL that borrows it, since the two find each
    /// other by their account.
    pub fn named_together(&self, connections: &[&Connection]) -> Vec<&Connection> {
        let login = |connection: &Connection| {
            let lending = self.lending(connection);
            lending
                .map_or(&connection.id, |lending| &lending.id)
                .clone()
        };
        let logins: Vec<_> = connections.iter().map(|own| login(own)).collect();
        let named = self.connections.iter();
        named.filter(|own| logins.contains(&login(own))).collect()
    }

    /// The connections of the account `account`.
    pub fn connections_of(&self, account: &str) -> impl Iterator<Item = &Connection> {
        let of = account.to_owned();
        let connections = self.connections.iter();
        connections.filter(move |connection| connection.account_id == of)
    }

    /// Whether the environment `id` shows as the computer `view` (`onComputer`).
    pub fn is_on(&self, id: &str, view: &str) -> bool {
        self.environment(id)
            .is_some_and(|place| place.view_id() == view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::settings::Index;
    use std::collections::HashMap;

    fn windows() -> Installation {
        Installation {
            id: "win".into(),
            computer_id: "pc".into(),
            name: "Desktop".into(),
            platform: "windows".into(),
            ..Installation::default()
        }
    }

    fn found(names: &[(&str, &str)]) -> Discovery {
        let distributions = names.iter().map(|(id, name)| Distribution {
            id: (*id).to_owned().into(),
            name: (*name).to_owned().into(),
            running: Some(true),
        });
        Discovery {
            distributions: distributions.collect(),
            warning: None,
        }
    }

    fn registered() -> Value {
        json!({
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
            ],
            "accounts": [], "connections": [],
        })
    }

    fn typed(fleet: &Value) -> Fleet {
        serde_json::from_value(fleet.clone()).unwrap()
    }

    #[test]
    fn a_distribution_joins_its_windows_once_and_stays_while_it_is_away() {
        let mut fleet = registered();
        for _ in 0..2 {
            register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        }
        let place = json!({
            "id": "u", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl",
            "distribution": "Ubuntu", "discoveredOn": "win",
        });
        assert_eq!(list(&fleet, "environments")[1..], [place]);
        assert!(list(&fleet, "connections").is_empty());
        register_distributions(&mut fleet, &windows(), &found(&[]));
        assert_eq!(list(&fleet, "environments").len(), 2);
        // A computer that is no Windows has none.
        let mut linux = registered();
        let other = Installation {
            platform: "linux".into(),
            ..windows()
        };
        register_distributions(&mut linux, &other, &found(&[("u", "Ubuntu")]));
        assert_eq!(linux, registered());
    }

    #[test]
    fn distributions_go_with_their_windows_to_another_computer() {
        let mut fleet = registered();
        register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        entries(&mut fleet, "computers").push(json!({ "id": "group", "name": "My desktop" }));
        group_computer(&mut fleet, "win", "Tower", "group");
        let computers: Vec<_> = list(&fleet, "environments")
            .iter()
            .map(|place| place["computerId"].clone())
            .collect();
        assert_eq!(computers, ["group", "group"]);
        assert_eq!(list(&fleet, "computers")[0]["name"], "Tower");
        // One grouped elsewhere comes along with the next discovery.
        entries(&mut fleet, "environments")[1]["computerId"] = "pc".into();
        register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        assert_eq!(list(&fleet, "environments")[1]["computerId"], "group");
    }

    #[test]
    fn a_distribution_that_ran_its_own_app_becomes_the_one_windows_runs() {
        let mut fleet = registered();
        register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        entries(&mut fleet, "computers").push(json!({ "id": "other", "name": "WSL host" }));
        entries(&mut fleet, "environments").push(json!({
            "id": "own", "computerId": "other", "name": "WSL · Ubuntu", "platform": "wsl",
            "distribution": "ubuntu",
        }));
        // Another computer's Ubuntu is another.
        register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        assert_eq!(list(&fleet, "environments").len(), 3);
        entries(&mut fleet, "environments")[2]["computerId"] = "pc".into();
        register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        let ids: Vec<_> = list(&fleet, "environments")
            .iter()
            .map(|place| place["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["win", "own"]);
        assert_eq!(list(&fleet, "environments")[1]["discoveredOn"], "win");
    }

    #[test]
    fn a_choice_of_shared_files_reads_as_it_was_made() {
        let connection = |profile: &str| {
            json!({
                "id": "c", "environmentId": "win", "accountId": "a", "profile": profile,
            })
        };
        let shares = |value: &Value| {
            let read: Connection = serde_json::from_value(value.clone()).unwrap();
            read.shares()
        };
        let mut separate = connection("isolated");
        let mut terminal = connection("existing");
        assert_eq!(
            (shares(&separate), shares(&terminal)),
            (COMPUTER.into(), COMPUTER.into())
        );
        choose_shared(&mut separate, "other");
        assert_eq!(shares(&separate), "other");
        assert!(separate.get("sharedContext").is_none());
        choose_shared(&mut separate, ALONE);
        assert!(separate.get("sharedContextConnectionId").is_none());
        assert_eq!(
            (shares(&separate), &separate["sharedContext"]),
            (ALONE.into(), &json!("none"))
        );
        choose_shared(&mut separate, COMPUTER);
        assert_eq!(separate, connection("isolated"));
        choose_shared(&mut terminal, COMPUTER);
        assert_eq!(terminal, connection("existing"));
        // Alone, a terminal login becomes a profile of its own for that account.
        choose_shared(&mut terminal, ALONE);
        assert_eq!(terminal["profile"], "isolated");
        assert_eq!(terminal["fromTerminalLogin"], true);
        assert_eq!(shares(&terminal), ALONE);
    }

    /// Windows and its Ubuntu, with these Claude accounts on Windows, each `(name, profile)`.
    fn with_accounts(accounts: &[(&str, &str)]) -> Value {
        let mut fleet = registered();
        register_distributions(&mut fleet, &windows(), &found(&[("u", "Ubuntu")]));
        for (name, profile) in accounts {
            on_windows(&mut fleet, name, profile);
        }
        fleet
    }

    fn on_windows(fleet: &mut Value, name: &str, profile: &str) {
        entries(fleet, "accounts").push(json!({
            "id": format!("a-{name}"), "name": name, "provider": "claude", "purpose": "personal",
        }));
        entries(fleet, "connections").push(json!({
            "id": format!("c-{name}"), "environmentId": "win", "accountId": format!("a-{name}"),
            "profile": profile,
        }));
    }

    fn names(fleet: &Value, environment: &str) -> Vec<(String, String)> {
        let typed = typed(fleet);
        let own = typed.connections.iter();
        let own = own.filter(|connection| connection.environment_id == environment);
        own.map(|connection| {
            let account = typed.account(&connection.account_id).unwrap();
            (account.name.to_string(), connection.profile.to_string())
        })
        .collect()
    }

    fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
        let own = |(name, profile): &(&str, &str)| (name.to_string(), profile.to_string());
        all.iter().map(own).collect()
    }

    fn join(
        fleet: &mut Value,
        known: &mut Vec<SharedString>,
        signed_in: &[&str],
        identities: &Identities,
    ) {
        let mut made = list(fleet, "connections").len();
        add_host_accounts(
            fleet,
            "u",
            Provider::Claude,
            known,
            |id| signed_in.contains(&id),
            identities,
            || {
                made += 1;
                format!("new-{made}").into()
            },
        );
    }

    #[test]
    fn windows_accounts_join_a_distribution_once() {
        let mut fleet = with_accounts(&[
            ("vinporb", "isolated"),
            ("gamer", "isolated"),
            ("Claude CLI login", "existing"),
        ]);
        let (mut known, nobody) = (Vec::new(), Identities::default());
        join(&mut fleet, &mut known, &[], &nobody);
        // Each signs in there once; the Windows login stays out while it is signed out.
        let both = [("vinporb", "isolated"), ("gamer", "isolated")];
        assert_eq!(names(&fleet, "u"), pairs(&both));
        // One removed there stays removed, while one added on Windows later joins too.
        entries(&mut fleet, "connections").retain(|connection| {
            connection["environmentId"] != "u" || connection["accountId"] != "a-gamer"
        });
        on_windows(&mut fleet, "third", "isolated");
        join(&mut fleet, &mut known, &[], &nobody);
        let two = [("vinporb", "isolated"), ("third", "isolated")];
        assert_eq!(names(&fleet, "u"), pairs(&two));
        entries(&mut fleet, "connections").retain(|own| own["environmentId"] != "u");
        join(&mut fleet, &mut known, &[], &nobody);
        assert!(names(&fleet, "u").is_empty());
        // The Windows login joins once it is signed in.
        join(&mut fleet, &mut known, &["c-Claude CLI login"], &nobody);
        assert_eq!(
            names(&fleet, "u"),
            pairs(&[("Claude CLI login", "isolated")])
        );
    }

    #[test]
    fn a_distribution_s_own_login_joins_as_the_account_it_reports() {
        let mut fleet = with_accounts(&[("vinporb", "isolated"), ("gamer", "isolated")]);
        let mut identities = Identities {
            logins: HashMap::from([(("u".into(), "claude".into()), "v@example.com".into())]),
            connections: HashMap::from([
                ("c-vinporb".into(), "v@example.com".into()),
                ("c-gamer".into(), "g@example.com".into()),
            ]),
        };
        join(&mut fleet, &mut Vec::new(), &[], &identities);
        let both = [("vinporb", "existing"), ("gamer", "isolated")];
        assert_eq!(names(&fleet, "u"), pairs(&both));
        // One an account there reports already is not added beside it.
        let mut other = with_accounts(&[("vinporb", "isolated"), ("gamer", "isolated")]);
        entries(&mut other, "accounts").push(json!({
            "id": "own", "name": "Ubuntu's", "provider": "claude", "purpose": "personal",
        }));
        entries(&mut other, "connections").push(json!({
            "id": "c-own", "environmentId": "u", "accountId": "own", "profile": "existing",
        }));
        let own = ("c-own".into(), "g@example.com".into());
        identities.connections.extend([own]);
        join(&mut other, &mut Vec::new(), &[], &identities);
        let both = [("Ubuntu's", "existing"), ("vinporb", "isolated")];
        assert_eq!(names(&other, "u"), pairs(&both));
    }

    #[test]
    fn an_account_given_a_name_of_its_own_does_not_join_again() {
        let mut fleet = with_accounts(&[("Work", "isolated"), ("Personal", "isolated")]);
        let mut known = Vec::new();
        join(&mut fleet, &mut known, &[], &Identities::default());
        let mut raw = json!({
            "fleet": fleet,
            "preferences": {
                "distributionAccounts": { "u": known },
                "balanceExcluded": ["a-Personal"],
            },
        });
        let raw = raw.as_object_mut().unwrap();
        let account = |id: &str, name: &str| json!({ "id": id, "name": name, "provider": "claude", "purpose": "personal" });
        let own = account("own", "Personal in Ubuntu");
        separate_account(raw, &["new-4".into()], own);
        separate_account(raw, &["c-Work".into()], account("desk", "Work on Desktop"));
        let index = Index::new(raw.clone());
        let excluded = index.preferences.balance_excluded.clone().unwrap();
        assert_eq!(excluded, ["a-Personal", "own"]);
        let mut known = index.preferences.distribution_accounts["u"].clone();
        assert!(known.contains(&"own".into()) && known.contains(&"desk".into()));
        let mut fleet = raw["fleet"].clone();
        join(&mut fleet, &mut known, &[], &Identities::default());
        let here = [("Work on Desktop", "isolated"), ("Personal", "isolated")];
        assert_eq!(names(&fleet, "win"), pairs(&here));
        let there = [("Work", "isolated"), ("Personal in Ubuntu", "isolated")];
        assert_eq!(names(&fleet, "u"), pairs(&there));
        // Each stands beside the one it came from.
        let listed: Vec<_> = index
            .fleet
            .accounts
            .iter()
            .map(|own| own.name.as_ref())
            .collect();
        let order = ["Work", "Work on Desktop", "Personal", "Personal in Ubuntu"];
        assert_eq!(listed, order);
    }

    #[test]
    fn a_codex_login_and_who_borrows_it_share_a_name() {
        let connection = |id: &str, environment: &str, profile: &str| json!({ "id": id, "environmentId": environment, "accountId": "a", "profile": profile });
        let fleet = |provider: &str| {
            typed(&json!({
                "environments": [
                    { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                    { "id": "u", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl",
                        "discoveredOn": "win" },
                    { "id": "mac", "computerId": "laptop", "name": "macOS", "platform": "macos" },
                ],
                "accounts": [
                    { "id": "a", "name": "Work", "provider": provider, "purpose": "work" },
                ],
                "connections": [
                    connection("desk", "win", "existing"), connection("lent", "u", "isolated"),
                    connection("away", "mac", "isolated"),
                ],
            }))
        };
        let together = |fleet: &Fleet, id: &str| {
            let own = fleet.connection(id).unwrap();
            let named = fleet.named_together(&[own]).into_iter();
            named.map(|own| own.id.to_string()).collect::<Vec<_>>()
        };
        let codex = fleet("codex");
        assert_eq!(together(&codex, "desk"), ["desk", "lent"]);
        assert_eq!(together(&codex, "lent"), ["desk", "lent"]);
        assert_eq!(together(&codex, "away"), ["away"]);
        // Claude signs in by itself inside WSL.
        let claude = fleet("claude");
        assert_eq!(together(&claude, "desk"), ["desk"]);
        assert_eq!(together(&claude, "lent"), ["lent"]);
    }

    #[test]
    fn another_login_is_known_only_where_both_say_who_they_are() {
        let (me, you) = (Some("me@example.com"), Some("you@example.com"));
        assert!(another_login(&[me], &[you]));
        assert!(another_login(&[me], &[None, you]));
        assert!(!another_login(&[me], &[you, me]));
        assert!(!another_login(&[None], &[you]));
        assert!(!another_login(&[me], &[None]));
        assert!(!another_login(&[], &[]));
        let status = |auth: &str, account: Option<&str>| ProviderStatus {
            auth: auth.to_owned().into(),
            account: account.map(|name| name.to_owned().into()),
            ..ProviderStatus::default()
        };
        assert_eq!(identity(None), None);
        assert_eq!(identity(Some(&status("unknown", me))), None);
        assert_eq!(identity(Some(&status("login", me))), None);
        assert_eq!(identity(Some(&status("ready", None))), None);
        assert_eq!(identity(Some(&status("ready", Some(" a@b ")))), Some("a@b"));
    }

    #[test]
    fn a_chosen_color_takes_the_place_of_the_one_it_had() {
        let mut raw = json!({ "accountColors": [
            { "accountId": "b", "color": "blue" }, { "accountId": "c", "color": "red" },
        ] });
        let raw = raw.as_object_mut().unwrap();
        choose_color(raw, "b", "brown", "2026-12-22T15:00:00.000Z");
        choose_color(raw, "a", "teal", "2026-12-22T15:00:00.000Z");
        let index = Index::new(raw.clone());
        let colors: Vec<_> = index.account_colors.iter().collect();
        let of = |at: usize| (&*colors[at].account_id, &*colors[at].color);
        assert_eq!(
            [of(0), of(1), of(2)],
            [("a", "teal"), ("b", "brown"), ("c", "red")]
        );
        assert!(colors[1].chosen_at.is_some() && colors[2].chosen_at.is_none());
    }
}
