//! Presentation IDs are distinct from the machine and execution identities that go
//! back on the wire. Existing Windows chats can retain a Linux folder. Only a
//! freshly chosen project switches the selected environment to its distribution.
use super::paths;
use std::collections::HashMap;
use studio_domain::{Environment, Fleet, Location, Properties};

pub(super) struct Computer<'a> {
    pub computer_id: &'a str,
    pub id: &'a str,
    pub name: &'a str,
    pub environments: Vec<&'a Environment>,
    pub host_name: Option<&'a str>,
}
pub(super) fn view(environment: &Environment) -> &str {
    if environment.platform == "wsl" && !environment.string("discoveredOn").is_empty() {
        &environment.id
    } else {
        &environment.computer_id
    }
}
pub(super) fn computer_id<'a>(fleet: &'a Fleet, location: &'a Location) -> &'a str {
    target(fleet, location).map_or(&location.computer_id, view)
}
pub(super) fn computers(fleet: &Fleet) -> Vec<Computer<'_>> {
    let mut result = Vec::new();
    for computer in &fleet.computers {
        let (native, distributions): (Vec<_>, Vec<_>) = fleet
            .environments
            .iter()
            .filter(|e| e.computer_id == computer.id)
            .partition(|e| view(e) == computer.id);
        if !native.is_empty() || distributions.is_empty() {
            result.push(Computer {
                computer_id: &computer.id,
                id: &computer.id,
                name: &computer.name,
                environments: native,
                host_name: None,
            });
        }
        for linux in distributions {
            result.push(Computer {
                computer_id: &computer.id,
                id: &linux.id,
                name: &linux.name,
                environments: vec![linux],
                host_name: Some(&computer.name),
            });
        }
    }
    result
}
impl Computer<'_> {
    pub(super) fn folders<'a>(&self, fleet: &'a Fleet) -> Vec<&'a Environment> {
        fleet
            .environments
            .iter()
            .filter(|e| {
                self.environments.iter().any(|target| {
                    target.id == e.id
                        || (target.platform == "windows"
                            && e.platform == "wsl"
                            && e.string("discoveredOn") == target.id
                            && e.computer_id == target.computer_id)
                })
            })
            .collect()
    }
    pub(super) fn standalone(&self) -> Option<Location> {
        let e = self.environments.first()?;
        Some(Location {
            computer_id: e.computer_id.clone(),
            environment_id: e.id.clone(),
            ..Default::default()
        })
    }
}
pub(super) fn inside(fleet: &Fleet, mut location: Location) -> Location {
    let Some(env) = fleet.environment(&location.environment_id) else {
        return location;
    };
    if env.platform == "windows"
        && let Some((distribution, path)) = paths::share(&location.path)
        && let Some(inside) = fleet.environments.iter().find(|e| {
            e.platform == "wsl"
                && e.string("discoveredOn") == env.id
                && e.computer_id == env.computer_id
                && e.string("distribution").to_lowercase() == distribution.to_lowercase()
        })
    {
        return Location {
            computer_id: inside.computer_id.clone(),
            environment_id: inside.id.clone(),
            path,
            ..Default::default()
        };
    }
    if env.platform == "wsl" && location.target() != location.environment_id {
        location.execution_environment_id = None;
    }
    location
}
pub(super) fn key(location: &Location) -> String {
    format!(
        "{}/{}/{}/{}",
        location.computer_id,
        location.target(),
        location.environment_id,
        location.path
    )
}
pub(super) fn target<'a>(fleet: &'a Fleet, location: &Location) -> Option<&'a Environment> {
    let folder = fleet.environment(&location.environment_id)?;
    let execution = fleet.environment(location.target())?;
    (folder.computer_id == location.computer_id
        && execution.computer_id == location.computer_id
        && (folder.id == execution.id
            || (execution.platform == "windows"
                && folder.platform == "wsl"
                && folder.string("discoveredOn") == execution.id)))
        .then_some(execution)
}
pub(super) fn environment_allowed(fleet: &Fleet, id: &str) -> bool {
    fleet
        .connections
        .iter()
        .any(|c| c.environment_id == id && fleet.account(&c.account_id).is_some())
}
pub(super) fn known(
    fleet: &Fleet,
    computer: &str,
    recent: &[Location],
    chats: impl Iterator<Item = Location>,
) -> Vec<Location> {
    let mut positions = HashMap::<String, usize>::new();
    let mut result = Vec::new();
    for location in recent
        .iter()
        .cloned()
        .chain(chats.filter(|l| !l.path.is_empty()))
    {
        if target(fleet, &location)
            .is_some_and(|e| view(e) == computer && environment_allowed(fleet, &e.id))
        {
            // JS Map preserves the original insertion order while retaining
            // the final location, including legacy executionEnvironmentId.
            let index = *positions.entry(key(&location)).or_insert(result.len());
            if index == result.len() {
                result.push(location)
            } else {
                result[index] = location;
            }
        }
    }
    result
}
pub(super) fn remember(recent: &mut Vec<Location>, location: &Location) {
    let selected = key(location);
    recent.retain(|old| key(old) != selected);
    recent.insert(0, location.clone());
}
