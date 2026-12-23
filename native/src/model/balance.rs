//! Which accounts new chats are balanced between (src/lib/account-balance.ts), as Settings chooses them:
//! on each computer apart, by the account's connection there.
use super::{
    HasModel,
    message::Provider,
    settings::{Fleet, Preferences},
};
use gpui_kit::{App, SharedString};
use std::collections::HashSet;

/// The accounts of an agent on one of the user's computers, where it has several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub provider: Provider,
    pub environment: SharedString,
    /// Their connections there, in the workspace's order.
    pub connections: Vec<SharedString>,
}

/// Where new chats are balanced between accounts (`balanceGroups`): agent by agent as the Agent
/// picker lists them, then computer by computer as Connections does, each WSL distribution apart.
pub fn groups(fleet: &Fleet) -> Vec<Group> {
    let views = fleet.computer_views();
    let places = views.iter().flat_map(|view| &view.environments);
    let places: Vec<&SharedString> = places.map(|place| &place.id).collect();
    let mut groups = Vec::new();
    for provider in Provider::ALL {
        for environment in &places {
            let here = fleet.connections.iter().filter(|connection| {
                let account = fleet.account(&connection.account_id);
                connection.environment_id == **environment
                    && account.is_some_and(|account| account.provider == provider)
            });
            let connections: Vec<_> = here.map(|connection| connection.id.clone()).collect();
            if connections.len() > 1 {
                groups.push(Group {
                    provider,
                    environment: (*environment).clone(),
                    connections,
                });
            }
        }
    }
    groups
}

/// The connections balancing leaves out (`excludedConnections`): those Settings left out, or, as
/// earlier releases kept them until the next change there, each one of an account left out.
pub fn excluded(preferences: &Preferences, fleet: &Fleet) -> HashSet<SharedString> {
    if let Some(connections) = &preferences.balance_excluded_connections {
        return connections.iter().cloned().collect();
    }
    let accounts = preferences.balance_excluded.as_deref().unwrap_or_default();
    let mut left_out = HashSet::new();
    for connection in &fleet.connections {
        if accounts.contains(&connection.account_id) {
            left_out.insert(connection.id.clone());
        }
    }
    left_out
}

/// Whether balancing may start new chats on the connection `id` (`takesPart`): one that is not among
/// those `left_out`, whose CLI there can answer for it.
pub fn takes_part(id: &str, left_out: &HashSet<SharedString>, cx: &App) -> bool {
    let accounts = cx.model().accounts.read(cx);
    !left_out.contains(id) && accounts.can_choose(id, cx) && !accounts.needs_sign_in(id, cx)
}

/// What is left out once `connection` takes part or no longer does, in the order it was left out:
/// one that is gone leaves the list with this change.
pub fn excluded_with(
    preferences: &Preferences,
    fleet: &Fleet,
    connection: &str,
    included: bool,
) -> Vec<SharedString> {
    let before = match &preferences.balance_excluded_connections {
        Some(connections) => connections.clone(),
        None => {
            let left_out = excluded(preferences, fleet);
            let connections = fleet.connections.iter().map(|known| known.id.clone());
            connections.filter(|id| left_out.contains(id)).collect()
        }
    };
    let known = |id: &SharedString| fleet.connection(id).is_some();
    let kept = before
        .into_iter()
        .filter(|id| id.as_ref() != connection && known(id));
    let added = (!included).then(|| connection.to_owned().into());
    kept.chain(added).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fleet() -> Fleet {
        let account = |id: &str, provider: &str| {
            json!({ "id": id, "name": id, "provider": provider,
            "purpose": "personal" })
        };
        let connection = |id: &str, environment: &str, account: &str| {
            json!({ "id": id, "environmentId": environment, "accountId": account,
                "profile": "existing" })
        };
        serde_json::from_value(json!({
            "computers": [{ "id": "pc", "name": "Desktop" }, { "id": "lap", "name": "Laptop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "mac", "computerId": "lap", "name": "macOS", "platform": "macos" },
                { "id": "wsl", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl",
                    "distribution": "Ubuntu", "discoveredOn": "win" },
            ],
            "accounts": [account("a", "claude"), account("b", "claude"), account("x", "codex"),
                account("y", "codex")],
            "connections": [
                connection("mac-b", "mac", "b"), connection("win-a", "win", "a"),
                connection("wsl-a", "wsl", "a"), connection("win-b", "win", "b"),
                connection("win-x", "win", "x"), connection("mac-a", "mac", "a"),
                connection("wsl-b", "wsl", "b"), connection("wsl-x", "wsl", "x"),
                connection("wsl-y", "wsl", "y"),
            ],
        }))
        .unwrap()
    }

    #[test]
    fn computers_with_several_accounts_of_an_agent_are_grouped() {
        let groups = groups(&fleet());
        let named: Vec<_> = groups
            .iter()
            .map(|group| (group.provider, group.environment.as_ref()))
            .collect();
        assert_eq!(
            named,
            [
                (Provider::Codex, "wsl"),
                (Provider::Claude, "win"),
                (Provider::Claude, "wsl"),
                (Provider::Claude, "mac"),
            ]
        );
        assert_eq!(groups[3].connections, ["mac-b", "mac-a"]);
    }

    #[test]
    fn an_account_is_left_out_on_one_computer() {
        let fleet = fleet();
        let mut preferences = Preferences::default();
        assert!(excluded(&preferences, &fleet).is_empty());
        // As earlier releases kept it, on every computer, until the next change.
        preferences.balance_excluded = Some(vec!["b".into()]);
        assert_eq!(excluded(&preferences, &fleet).len(), 3);
        let after = excluded_with(&preferences, &fleet, "mac-b", true);
        assert_eq!(after, ["win-b", "wsl-b"]);
        preferences.balance_excluded_connections = Some(vec!["gone".into(), "win-b".into()]);
        let after = excluded_with(&preferences, &fleet, "win-a", false);
        assert_eq!(after, ["win-b", "win-a"]);
        assert!(excluded_with(&preferences, &fleet, "win-b", true).is_empty());
    }
}
