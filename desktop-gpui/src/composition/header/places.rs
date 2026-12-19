//! Project and computer identities shared by the two views of the sidebar.
//! Build the computer list once while regrouping. A saved conversation keeps
//! its execution host. A new draft in a Linux folder runs in its distribution.
use super::*;
use studio_domain::Fleet;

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
    use super::{super::reference::fixture, Location, Places};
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
