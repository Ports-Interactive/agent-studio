//! Where chats work: the folder of each, the environment that runs its CLI, and what the pickers and
//! the lists make of both (src/lib/locations.ts).
use super::{
    chat::Row,
    message::{Location, Provider},
    settings::{Connection, Environment, Fleet, Head, Installation, Preferences},
};
use gpui_kit::SharedString;
use std::collections::HashSet;

impl Location {
    /// What names a place among the others (`locationKey`).
    pub fn key(&self) -> String {
        format!(
            "{}/{}/{}/{}",
            self.computer_id,
            self.execution(),
            self.environment_id,
            self.path
        )
    }

    /// The environment that runs its CLI.
    pub fn execution(&self) -> &SharedString {
        self.execution_environment_id
            .as_ref()
            .unwrap_or(&self.environment_id)
    }

    /// Its computer, with no folder: where a Standalone chat works.
    pub fn standalone(environment: &Environment) -> Self {
        Self {
            computer_id: environment.computer_id.clone(),
            environment_id: environment.id.clone(),
            ..Self::default()
        }
    }

    pub fn has_folder(&self) -> bool {
        !self.path.is_empty()
    }
}

/// A path's last part (`folderName`).
pub fn folder_name(path: &str) -> &str {
    let mut parts = path.rsplit(['/', '\\']);
    parts.find(|part| !part.is_empty()).unwrap_or(path)
}

/// The distribution and the path inside it of a `\\wsl.localhost\<distribution>\…` path.
fn wsl_share(path: &str) -> Option<(&str, String)> {
    let rest = path.strip_prefix(r"\\")?;
    let (server, rest) = rest.split_once('\\')?;
    if !server.eq_ignore_ascii_case("wsl.localhost") && !server.eq_ignore_ascii_case("wsl$") {
        return None;
    }
    let (distribution, within) = rest.split_once('\\').unwrap_or((rest, ""));
    (!distribution.is_empty()).then(|| (distribution, format!("/{}", within.replace('\\', "/"))))
}

impl Fleet {
    /// The environment that runs the CLIs of `location`, while both are of its computer
    /// (`locationExecutionEnvironment`).
    pub fn execution_of(&self, location: &Location) -> Option<&Environment> {
        let of = |id: &str| {
            let found = self.environment(id);
            found.filter(|place| place.computer_id == location.computer_id)
        };
        let folder = of(&location.environment_id)?;
        let execution = of(location.execution())?;
        let from_windows = execution.platform == "windows"
            && folder.platform == "wsl"
            && folder.discovered_on.as_ref() == Some(&execution.id);
        (folder.id == execution.id || from_windows).then_some(execution)
    }

    /// Where a new chat in this folder runs: one inside a WSL distribution runs inside it
    /// (`insideDistribution`).
    pub fn inside_distribution(&self, location: Location) -> Location {
        let folder = self.environment(&location.environment_id);
        if let Some(windows) = folder.filter(|folder| folder.platform == "windows")
            && let Some((name, path)) = wsl_share(&location.path)
        {
            let mut places = self.environments.iter();
            let inside = places.find(|place| {
                place.discovered_on.as_ref() == Some(&windows.id)
                    && place
                        .distribution
                        .as_ref()
                        .is_some_and(|known| known.eq_ignore_ascii_case(name))
            });
            if let Some(inside) = inside {
                return Location {
                    path: path.into(),
                    ..Location::standalone(inside)
                };
            }
        }
        let distribution = folder.filter(|folder| {
            folder.platform == "wsl" && folder.discovered_on.as_ref() == Some(location.execution())
        });
        match distribution {
            Some(_) => Location {
                execution_environment_id: None,
                ..location
            },
            None => location,
        }
    }

    /// The accounts connected where `location` runs its CLIs (`locationConnections`).
    pub fn connections_at(
        &self,
        location: &Location,
        provider: Option<Provider>,
    ) -> Vec<&Connection> {
        let Some(environment) = self.execution_of(location) else {
            return Vec::new();
        };
        let mine = |connection: &&Connection| {
            let account = self.account(&connection.account_id);
            connection.environment_id == environment.id
                && account.is_some_and(|account| provider.is_none_or(|of| of == account.provider))
        };
        self.connections.iter().filter(mine).collect()
    }

    /// The computer a place shows as in the pickers (`locationComputerId`).
    pub fn computer_of(&self, location: &Location) -> SharedString {
        self.execution_of(location)
            .map_or(&location.computer_id, Environment::view_id)
            .clone()
    }

    /// Where a Standalone chat works on the computer `view` (`standaloneLocation`).
    pub fn standalone_at(&self, view: &str) -> Option<Location> {
        let views = self.computer_views();
        let found = views.iter().find(|computer| computer.id == view)?;
        found.environments.first().map(Location::standalone)
    }
}

impl Head {
    /// The project folder it belongs to: for a chat in a worktree, the one it was started in
    /// (`projectLocation`).
    pub fn project(&self) -> Option<Location> {
        let location = self.location.clone()?;
        Some(match &self.worktree {
            Some(worktree) => Location {
                path: worktree.folder.clone(),
                ..location
            },
            None => location,
        })
    }

    /// Where the lists show it (`conversationLocation`).
    pub fn listed_at(&self, fleet: &Fleet, here: Option<&Installation>) -> Option<Location> {
        if self.location.is_some() {
            return self.project();
        }
        let environment = match &self.settings.connection_id {
            Some(id) => &fleet.connection(id)?.environment_id,
            None => &here?.id,
        };
        fleet.environment(environment).map(Location::standalone)
    }
}

/// The folders chats on the computer `view` worked in, the last chosen first (`knownLocations`).
pub fn known<'a>(
    fleet: &Fleet,
    preferences: &Preferences,
    chats: impl Iterator<Item = &'a Row>,
    view: &str,
) -> Vec<Location> {
    let views = fleet.computer_views();
    let Some(computer) = views.iter().find(|computer| computer.id == view) else {
        return Vec::new();
    };
    let of_chats = chats
        .filter_map(|chat| chat.project())
        .filter(Location::has_folder);
    // Thousands of chats work in some tens of folders, on a few environments: each is asked of once.
    let mut seen = HashSet::new();
    let is_new = |location: &Location| {
        let place = [&location.computer_id, location.execution()].map(Clone::clone);
        let folder = [&location.environment_id, &location.path].map(Clone::clone);
        seen.insert((place, folder))
    };
    let recent = preferences.recent_locations.iter().cloned();
    recent
        .chain(of_chats)
        .filter(is_new)
        .filter(|location| {
            let mut places = computer.environments.iter();
            places.any(|place| {
                place.id == *location.execution() && place.computer_id == location.computer_id
            }) && !fleet.connections_at(location, None).is_empty()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fleet() -> Fleet {
        serde_json::from_value(json!({
            "computers": [{ "id": "pc", "name": "Desktop" }],
            "environments": [
                { "id": "win", "computerId": "pc", "name": "Windows", "platform": "windows" },
                { "id": "wsl", "computerId": "pc", "name": "WSL · Ubuntu", "platform": "wsl",
                    "distribution": "Ubuntu", "discoveredOn": "win" },
            ],
            "accounts": [{ "id": "a", "name": "Work", "provider": "codex", "purpose": "work" }],
            "connections": [
                { "id": "c1", "environmentId": "win", "accountId": "a", "profile": "existing" },
            ],
        }))
        .unwrap()
    }

    fn at(environment: &str, path: &str) -> Location {
        Location {
            computer_id: "pc".into(),
            environment_id: environment.to_owned().into(),
            path: path.to_owned().into(),
            ..Location::default()
        }
    }

    #[test]
    fn a_folder_inside_a_distribution_runs_there() {
        let fleet = fleet();
        let shared = at("win", r"\\wsl.localhost\Ubuntu\home\me\atlas");
        assert_eq!(
            fleet.inside_distribution(shared),
            at("wsl", "/home/me/atlas")
        );
        let run_by_windows = Location {
            execution_environment_id: Some("win".into()),
            ..at("wsl", "/home/me")
        };
        assert_eq!(fleet.execution_of(&run_by_windows).unwrap().id, "win");
        assert_eq!(
            fleet.inside_distribution(run_by_windows),
            at("wsl", "/home/me")
        );
        let folder = at("win", r"C:\Projects\atlas");
        assert_eq!(fleet.inside_distribution(folder.clone()), folder);
        assert_eq!(fleet.connections_at(&folder, None).len(), 1);
        assert!(
            fleet
                .connections_at(&folder, Some(Provider::Claude))
                .is_empty()
        );
        assert_eq!(fleet.computer_of(&at("wsl", "")), "wsl");
        assert_eq!(fleet.standalone_at("wsl"), Some(at("wsl", "")));
    }

    #[test]
    fn a_folder_goes_by_its_last_part() {
        assert_eq!(folder_name(r"C:\Projects\atlas\"), "atlas");
        assert_eq!(folder_name("/home/me"), "me");
        assert_eq!(folder_name("/"), "/");
    }
}
