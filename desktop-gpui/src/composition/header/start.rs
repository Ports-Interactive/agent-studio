//! Resolve a new scratch against one computer. A newly paired Viewer
//! may know a computer before a folder or Standalone has been chosen.
//! Do not let an unrelated ready account decide the execution host.
use super::*;
use studio_domain::Fleet;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Start<'a> {
    Viewer,
    Computer(&'a str),
    Account(&'a str),
}

fn place(fleet: &Fleet, recent: &[Location], start: Start<'_>) -> (String, Option<Location>) {
    // The selected account is tied to an environment. An explicit name
    // always wins over a more recently used folder on a different host.
    let recent = recent
        .iter()
        .cloned()
        .map(|l| location::for_new_chat(fleet, l))
        .find(|l| {
            location::target(fleet, l).is_some_and(|env| match start {
                Start::Account(id) => env.id == id,
                _ => location::environment_allowed(fleet, &env.id),
            })
        });
    if let Some(recent) = recent {
        return (
            location::computer_id(fleet, &recent).to_owned(),
            Some(recent),
        );
    }
    match start {
        Start::Viewer => (first(fleet), None),
        Start::Computer(id) => {
            let computer = location::computers(fleet).into_iter().find(|c| c.id == id);
            (id.to_owned(), computer.and_then(|c| c.standalone()))
        }
        Start::Account(environment) => fleet.environment(environment).map_or_else(
            || (String::new(), None),
            |e| {
                (
                    location::view(e).to_string(),
                    Some(Location {
                        environment_id: e.id.clone(),
                        computer_id: e.computer_id.clone(),
                        ..Default::default()
                    }),
                )
            },
        ),
    }
}
fn first(fleet: &Fleet) -> String {
    location::computers(fleet)
        .first()
        .map_or_else(String::new, |c| c.id.to_owned())
}

impl Workspace {
    pub(in crate::workspace) fn initial_computer(&self) -> String {
        let fleet = &self.store.meta.fleet;
        if cfg!(target_family = "wasm") {
            first(fleet)
        } else {
            fleet
                .environment(&self.environment)
                .map_or_else(String::new, |env| location::view(env).to_owned())
        }
    }

    pub(in crate::workspace) fn chat_scratch(
        &self,
        connection: Option<&str>,
        opening: bool,
    ) -> Result<Scratch, String> {
        let meta = &self.store.meta;
        let fleet = &meta.fleet;
        let mut settings = meta.settings();
        let initial;
        let start = if let Some(id) = connection {
            let provider = self
                .provider(id)
                .ok_or("This connection is no longer available.")?;
            let env = fleet
                .connection(id)
                .and_then(|c| fleet.environment(&c.environment_id))
                .ok_or("This computer is no longer available.")?;
            settings = meta.defaults_for(provider);
            settings.connection_id = Some(id.into());
            Start::Account(&env.id)
        } else if opening && cfg!(target_family = "wasm") {
            Start::Viewer
        } else if opening || self.fresh.computer_id.is_empty() {
            initial = self.initial_computer();
            Start::Computer(&initial)
        } else {
            Start::Computer(&self.fresh.computer_id)
        };
        let prefs = &self.writing.header.prefs;
        let saved: Vec<Location>;
        let places = if prefs.recent.is_empty() && opening {
            saved = serde_json::from_value(meta.preferences["recentLocations"].clone())
                .unwrap_or_default();
            &saved
        } else {
            &prefs.recent
        };
        let (computer_id, location) = place(fleet, places, start);
        if connection.is_none() {
            if let Some(place) = &location {
                settings =
                    meta.at_location(&settings, place, |id| self.status(id)["installed"] == true)
            } else {
                settings.connection_id = None;
            }
        }
        Ok(Scratch {
            computer_id,
            location,
            settings: Some(settings),
            created_at: millis(),
            ..Scratch::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::reference::fixture;
    use super::{Fleet, Location, Start, place};

    fn at(host: &str, env: &str, path: &str) -> Location {
        Location {
            computer_id: host.into(),
            environment_id: env.into(),
            path: path.into(),
            ..Default::default()
        }
    }

    #[test]
    fn pairing_and_explicit_new_chat_have_different_defaults() {
        let fleet = fixture();
        assert_eq!(place(&fleet, &[], Start::Viewer), ("win".into(), None));
        assert_eq!(
            place(&fleet, &[], Start::Computer("win")),
            ("win".into(), Some(at("win", "windows", "")))
        );
        assert_eq!(
            place(&fleet, &[], Start::Computer("empty")),
            ("empty".into(), None)
        );
        assert_eq!(
            place(&fleet, &[], Start::Account("distro")),
            ("distro".into(), Some(at("win", "distro", "")))
        );
        assert_eq!(
            place(&Fleet::default(), &[], Start::Viewer),
            (String::new(), None)
        );
    }

    #[test]
    fn recent_places_follow_their_environment_and_remember_standalone() {
        let fleet = fixture();
        let project = at("cloud", "linux", "/work");
        let recent = [
            at("cloud", "windows", "/wrong"),
            at("win", "other", "/no-accounts"),
            project.clone(),
            at("win", "windows", r"\\wsl.localhost\Ubuntu\home\alice"),
            at("win", "windows", ""),
        ];
        for intent in [Start::Viewer, Start::Computer("win")] {
            assert_eq!(
                place(&fleet, &recent, intent),
                ("cloud".into(), Some(project.clone()))
            );
            assert_eq!(
                place(&fleet, &recent[4..], intent),
                ("win".into(), Some(at("win", "windows", "")))
            );
        }
        assert_eq!(
            place(&fleet, &recent, Start::Account("windows")),
            ("win".into(), Some(at("win", "windows", "")))
        );
        assert_eq!(
            place(&fleet, &recent, Start::Account("distro")),
            ("distro".into(), Some(at("win", "distro", "/home/alice")))
        );
    }
}
