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
/// Same presentation IDs as the computer picker. Avoid constructing the
/// picker and every computer's environment list on each composer redraw.
pub(super) fn offline_name<'a>(
    fleet: &'a Fleet,
    current: &str,
    online: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    if current.is_empty() {
        return None;
    }
    let mut native = false;
    let mut distributions = false;
    for e in &fleet.environments {
        if view(e) == current {
            if online(&e.id) {
                return None;
            }
            if e.computer_id != current {
                return fleet
                    .computers
                    .iter()
                    .any(|c| c.id == e.computer_id)
                    .then_some(&e.name);
            }
            native = true;
        } else if e.computer_id == current {
            distributions = true;
        }
    }
    if !native && distributions {
        return None;
    }
    fleet
        .computers
        .iter()
        .find(|c| c.id == current)
        .map(|c| c.name.as_str())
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
/// Validate the source binding before following any share into WSL.
/// `inside` is the pure 1.x path transform, which accepts stale paths.
/// Applying it before checking ownership could turn a stale computer ID
/// into a valid destination on another computer.
pub(super) fn for_new_chat(fleet: &Fleet, location: Location) -> Location {
    if target(fleet, &location).is_none() {
        return location;
    }
    inside(fleet, location)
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

#[cfg(test)]
mod tests {
    use super::{Fleet, computers, offline_name};
    use serde_json::json;

    #[test]
    fn offline_matches_the_selected_computer_including_distributions() {
        let mut fleet: Fleet = serde_json::from_value(json!({
            "computers":[{"id":"pc","name":"Desktop"},{"id":"mac","name":"Laptop"},{"id":"bare","name":"Other"}],
            "environments":[
                {"id":"win","computerId":"pc","platform":"windows","name":"Windows"},
                {"id":"old","computerId":"pc","platform":"linux","name":"Linux"},
                {"id":"dist","computerId":"pc","platform":"wsl","discoveredOn":"win","name":"Ubuntu"},
                {"id":"apple","computerId":"mac","platform":"macos","name":"macOS"}
            ],
            "accounts":[],"connections":[]
        })).unwrap();
        assert_eq!(
            offline_name(&fleet, "pc", |id| id == "apple"),
            Some("Desktop")
        );
        assert_eq!(offline_name(&fleet, "pc", |id| id == "old"), None);
        assert_eq!(offline_name(&fleet, "dist", |_| false), Some("Ubuntu"));
        for _ in 0..2 {
            for live in ["win", "old", "dist", "apple", ""] {
                for current in ["pc", "mac", "dist", "bare", "", "removed"] {
                    let expected = computers(&fleet)
                        .into_iter()
                        .find(|c| c.id == current && !c.environments.iter().any(|e| e.id == live))
                        .map(|c| c.name);
                    assert_eq!(offline_name(&fleet, current, |id| id == live), expected);
                }
            }
            fleet
                .environments
                .retain(|e| e.id != "win" && e.id != "old");
        }
    }
}
