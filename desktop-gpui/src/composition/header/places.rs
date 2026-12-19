//! Project and computer identities shared by the two views of the sidebar.
//! Build the computer list once while regrouping. A saved conversation keeps
//! its execution host. A new draft in a Linux folder runs in its distribution.
use super::*;
use studio_domain::{Fleet, Meta};

fn pinned(s: &Scratch) -> bool {
    // Even a removed connection is the identity of a saved draft. A new
    // profile under the same label cannot silently replace that login.
    s.settings
        .as_ref()
        .is_some_and(|v| v.connection_id.is_some())
        || s.extra.contains_key("workflow")
}

fn restore(meta: &Meta, saved: &Scratch, installed: impl Fn(&str) -> bool) -> Scratch {
    let mut next = saved.clone();
    if pinned(saved) {
        return next;
    }
    // Do not turn an unplaced Viewer draft into an implicit first send.
    // Its sidebar heading can still group it under the chosen computer.
    next.location = next
        .location
        .map(|l| location::for_new_chat(&meta.fleet, l));
    let moved = next.location != saved.location;
    if moved && let Some(location) = &next.location {
        next.computer_id = location::computer_id(&meta.fleet, location).to_owned();
    }
    if moved || next.settings.is_none() {
        let mut settings = next.settings.take().unwrap_or_else(|| meta.settings());
        settings.connection_id = None;
        if let Some(l) = next
            .location
            .as_ref()
            .filter(|l| location::target(&meta.fleet, l).is_some())
        {
            settings = meta.at_location(&settings, l, installed);
        }
        next.settings = Some(settings);
    }
    next
}

pub(in crate::workspace) struct Places<'a> {
    fleet: &'a Fleet,
    by_id: std::collections::HashMap<&'a str, location::Computer<'a>>,
}

impl<'a> Places<'a> {
    fn new(fleet: &'a Fleet) -> Self {
        Self {
            fleet,
            by_id: location::computers(fleet)
                .into_iter()
                .map(|c| (c.id, c))
                .collect(),
        }
    }
    pub(in crate::workspace) fn name(&self, id: &str) -> &'a str {
        self.by_id
            .get(id)
            .map_or("Unavailable computer", |c| c.name)
    }
    pub(in crate::workspace) fn computer<'b>(&'b self, place: Option<&'b Location>) -> &'b str {
        place.map_or("unassigned", |l| location::computer_id(self.fleet, l))
    }
    pub(in crate::workspace) fn recorder(&self, env: &studio_domain::Environment) -> &'a str {
        self.name(location::view(env))
    }
    pub(in crate::workspace) fn saved(&self, draft: &Scratch) -> Option<Location> {
        if draft.location.is_some() && pinned(draft) {
            return draft.location.clone();
        }
        self.scratch(&draft.computer_id, draft.location.as_ref())
    }
    pub(in crate::workspace) fn scratch(
        &self,
        id: &str,
        saved: Option<&Location>,
    ) -> Option<Location> {
        match saved {
            Some(l) => Some(location::for_new_chat(self.fleet, l.clone())),
            None => self.by_id.get(id)?.standalone(),
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn sidebar_places(&self) -> Places<'_> {
        Places::new(&self.store.meta.fleet)
    }
    pub(in crate::workspace) fn restore_scratch(&self, saved: &Scratch) -> Scratch {
        restore(&self.store.meta, saved, |id| {
            self.status(id)["installed"] == true
        })
    }
    pub(in crate::workspace) fn can_start_in(&self, place: &Location) -> bool {
        self.ready
            && self.writing.header.pending.is_none()
            && location::target(&self.store.meta.fleet, place).is_some()
    }
    pub(in crate::workspace) fn scratch_at(&self, location: Location) -> Scratch {
        let meta = &self.store.meta;
        let location = location::for_new_chat(&meta.fleet, location);
        let settings = meta.at_location(&meta.settings(), &location, |id| {
            self.status(id)["installed"] == true
        });
        Scratch {
            computer_id: location::computer_id(&meta.fleet, &location).to_owned(),
            location: Some(location),
            settings: Some(settings),
            created_at: millis(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::reference::fixture, Location, Meta, Places, Scratch, restore};
    use studio_domain::Settings;

    #[test]
    fn only_unpinned_legacy_scratch_may_move_to_the_distribution() {
        let mut meta = Meta {
            fleet: fixture(),
            ..Meta::default()
        };
        let account = |id: &str| Settings {
            connection_id: Some(id.to_owned()),
            ..Settings::default()
        };
        let mut saved = Scratch {
            computer_id: "win".into(),
            location: Some(Location {
                computer_id: "win".into(),
                environment_id: "distro".into(),
                execution_environment_id: Some("windows".into()),
                path: "/home/test".into(),
                ..Default::default()
            }),
            settings: Some(account("1")),
            ..Default::default()
        };
        let check = |meta: &Meta| {
            let visible = Places::new(&meta.fleet);
            let actual = restore(meta, &saved, |_| true);
            assert_eq!(actual, saved);
            assert_eq!(visible.saved(&saved), actual.location);
            assert_eq!(visible.computer(actual.location.as_ref()), "win");
        };
        check(&meta);
        meta.fleet.connections.retain(|c| c.id != "1");
        check(&meta);
        saved.settings = None;
        let target = restore(&meta, &saved, |_| true);
        assert_eq!(target.computer_id, "distro");
        assert_eq!(target.location.as_ref().unwrap().target(), "distro");
        assert_eq!(target.settings.unwrap().connection_id.as_deref(), Some("2"));
        assert_eq!(Places::new(&meta.fleet).saved(&saved), target.location);
        saved.location = None;
        let unplaced = restore(&meta, &saved, |_| true);
        assert!(unplaced.location.is_none());
        assert!(unplaced.settings.unwrap().connection_id.is_none());
    }
    #[test]
    fn group_plus_preserves_the_view_and_folder_plus_resolves_the_distribution() {
        let mut fleet = fixture();
        let second = studio_domain::Environment {
            id: "second".into(),
            name: "Second".into(),
            ..fleet.environments[0].clone()
        };
        fleet.environments.push(second);
        let places = Places::new(&fleet);
        let project = Location {
            computer_id: "win".into(),
            environment_id: "second".into(),
            path: r"C:\Users\Projects".into(),
            ..Default::default()
        };
        let view = places.computer(Some(&project));
        let standalone = places.scratch(view, None).unwrap();
        assert_eq!(view, "win");
        assert_eq!(standalone.environment_id, "windows");
        assert!(standalone.path.is_empty());
        assert_eq!(places.scratch(view, Some(&project)).unwrap(), project);
        let old = Location {
            computer_id: "win".into(),
            environment_id: "distro".into(),
            execution_environment_id: Some("windows".into()),
            path: "/home/project".into(),
            ..Default::default()
        };
        assert_eq!(places.name(places.computer(Some(&old))), "Local");
        let fresh = places.scratch(view, Some(&old)).unwrap();
        assert_eq!(fresh.target(), "distro");
        assert_eq!(places.name(places.computer(Some(&fresh))), "Distro 1");
        assert_eq!(places.scratch("distro", None).unwrap().target(), "distro");
        assert_eq!(old.target(), "windows");
        assert!(places.scratch("unknown", None).is_none());
        assert!(places.scratch("empty", None).is_none());
        let mut unc = project.clone();
        unc.environment_id = "windows".into();
        unc.path = r"\\wsl.localhost\Ubuntu\home\project".into();
        assert_eq!(places.scratch(view, Some(&unc)).unwrap(), fresh);
        unc.computer_id = "cloud".into();
        assert_eq!(
            places.scratch("cloud", Some(&unc)).unwrap(),
            unc,
            "an invalid computer cannot change hosts"
        );
    }
}
