//! The screens of every computer as a tree (src/lib/screen-groups.ts): under each computer its groups
//! by name, each holding its own groups and then its screens as the computer lists them, the newest
//! first, and after them the screens in no group. The computer that keeps screens keeps their groups.
use super::calls::{Group, Listed, Regroup};
use crate::format::by_name_and_number as by_name;
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};

/// A group with what it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub group: Group,
    /// Its name after those of the groups it is in, from the top.
    pub path: Vec<SharedString>,
    pub groups: Vec<Node>,
    pub screens: Vec<Listed>,
}

/// A computer, as the lists name one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    pub id: SharedString,
    pub name: SharedString,
}

/// A computer's part of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub computer: Computer,
    pub groups: Vec<Node>,
    /// Its screens in no group.
    pub screens: Vec<Listed>,
}

/// The groups by their ids.
struct Known<'a>(HashMap<&'a str, &'a Group>);

impl<'a> Known<'a> {
    fn of(groups: &'a [Group]) -> Self {
        Self(groups.iter().map(|group| (&*group.id, group)).collect())
    }

    /// The groups `id` is in, from the nearest, each once however they lead to each other.
    fn above(&self, id: &str) -> Vec<&'a Group> {
        let (mut above, mut seen) = (Vec::new(), HashSet::new());
        let mut next = self.0.get(id).and_then(|group| group.parent.as_deref());
        while let Some(found) = next.and_then(|id| self.0.get(id)).copied()
            && seen.insert(&found.id)
        {
            above.push(found);
            next = found.parent.as_deref();
        }
        above
    }

    /// The group it shows in: its parent, where that holds the same environment's screens and is not
    /// inside it.
    fn parent(&self, group: &Group) -> Option<&'a Group> {
        let parent = self.0.get(group.parent.as_deref()?).copied()?;
        let circles = || {
            self.above(&group.id)
                .iter()
                .any(|above| above.id == group.id)
        };
        (parent.environment_id == group.environment_id && !circles()).then_some(parent)
    }

    fn holds(&self, screen: &Listed) -> Option<&'a Group> {
        let group = self.0.get(screen.group.as_deref()?).copied()?;
        (group.environment_id == screen.environment_id).then_some(group)
    }
}

/// The group a group shows in, or none at the top of its computer.
pub fn parent_of(groups: &[Group], group: &Group) -> Option<SharedString> {
    let parent = Known::of(groups).parent(group);
    parent.map(|parent| parent.id.clone())
}

/// The group a screen shows in, or none at the top of its computer.
pub fn group_of(groups: &[Group], screen: &Listed) -> Option<SharedString> {
    let group = Known::of(groups).holds(screen);
    group.map(|group| group.id.clone())
}

/// Whether the group `id` is the group `outer` or lies inside it.
pub fn is_inside(groups: &[Group], id: &str, outer: &str) -> bool {
    let above = Known::of(groups).above(id);
    id == outer || above.iter().any(|group| group.id == outer)
}

/// The group `id` and those it is in.
pub fn with_those_above(groups: &[Group], id: &str) -> Vec<SharedString> {
    let above = Known::of(groups).above(id);
    let above = above.into_iter().map(|group| group.id.clone());
    std::iter::once(id.to_owned().into()).chain(above).collect()
}

/// What each group holds, and what each computer has at its top.
struct Held<'a> {
    groups: HashMap<&'a str, Vec<&'a Group>>,
    screens: HashMap<&'a str, Vec<&'a Listed>>,
    search: String,
}

impl Held<'_> {
    fn finds(&self, screen: &Listed) -> bool {
        let text = [&*screen.title, &*screen.description, &*screen.project];
        self.search.is_empty() || text.join(" ").to_lowercase().contains(&self.search)
    }

    /// The group with what the search finds in it: all it holds where its own name or that of one it
    /// is in is found, or none where nothing is.
    fn node(&self, group: &Group, path: &[SharedString], found: bool) -> Option<Node> {
        let found = found || group.name.to_lowercase().contains(&self.search);
        let path: Vec<SharedString> = path.iter().chain([&group.name]).cloned().collect();
        let screens = self.screens.get(&*group.id).into_iter().flatten();
        let screens = screens.filter(|screen| found || self.finds(screen));
        let screens: Vec<Listed> = screens.map(|screen| (*screen).clone()).collect();
        let groups = self.groups.get(&*group.id).map(Vec::as_slice);
        let groups = self.nodes(groups.unwrap_or_default(), &path, found);
        (found || !groups.is_empty() || !screens.is_empty()).then(|| Node {
            group: group.clone(),
            path,
            groups,
            screens,
        })
    }

    fn nodes(&self, groups: &[&Group], path: &[SharedString], found: bool) -> Vec<Node> {
        let mut groups = groups.to_vec();
        groups.sort_by(|one, other| by_name(&one.name, &other.name));
        let nodes = groups.into_iter();
        nodes
            .filter_map(|group| self.node(group, path, found))
            .collect()
    }
}

/// Each computer's groups and screens, the computers by name. A screen whose group is gone, or holds
/// another environment's screens, shows at the top of its computer, and so does a group whose parent
/// is. With a `search`, what stays are the screens it finds, and the groups that hold one or that it
/// finds, with all those hold.
pub fn tree(
    groups: &[Group],
    screens: &[Listed],
    computer_of: impl Fn(&str) -> Option<Computer>,
    search: &str,
) -> Vec<Section> {
    let known = Known::of(groups);
    let mut held = Held {
        groups: HashMap::new(),
        screens: HashMap::new(),
        search: search.trim().to_lowercase(),
    };
    let mut tops: Vec<(Computer, Vec<&Group>, Vec<&Listed>)> = Vec::new();
    let mut top = |environment: &str| {
        let computer = computer_of(environment)?;
        let at = tops.iter().position(|(top, ..)| top.id == computer.id);
        Some(at.unwrap_or_else(|| {
            tops.push((computer, Vec::new(), Vec::new()));
            tops.len() - 1
        }))
    };
    let of_groups: Vec<_> = groups
        .iter()
        .filter_map(|group| Some((top(&group.environment_id)?, group)))
        .collect();
    let of_screens: Vec<_> = screens
        .iter()
        .filter_map(|screen| Some((top(&screen.environment_id)?, screen)))
        .collect();
    for (at, group) in of_groups {
        match known.parent(group) {
            Some(parent) => held.groups.entry(&*parent.id).or_default().push(group),
            None => tops[at].1.push(group),
        }
    }
    for (at, screen) in of_screens {
        match known.holds(screen) {
            Some(group) => held.screens.entry(&*group.id).or_default().push(screen),
            None => tops[at].2.push(screen),
        }
    }
    let sections = tops.into_iter().map(|(computer, groups, screens)| {
        let screens = screens.into_iter().filter(|screen| held.finds(screen));
        Section {
            computer,
            groups: held.nodes(&groups, &[], false),
            screens: screens.cloned().collect(),
        }
    });
    let mut sections: Vec<Section> = sections
        .filter(|section| !section.groups.is_empty() || !section.screens.is_empty())
        .collect();
    sections.sort_by(|one, other| by_name(&one.computer.name, &other.computer.name));
    sections
}

/// A place a screen or a group can go: a group, or the top of its computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Destination {
    pub group: Option<SharedString>,
    pub name: SharedString,
    pub depth: usize,
}

/// Where something of `environment` can go, in the tree's order: the top of its computer, named `top`,
/// then each group there but `moving` and what that holds.
pub fn destinations(
    groups: &[Group],
    environment: &str,
    top: SharedString,
    moving: Option<&str>,
) -> Vec<Destination> {
    let known = Known::of(groups);
    let mut held: HashMap<Option<&str>, Vec<&Group>> = HashMap::new();
    for group in groups
        .iter()
        .filter(|own| own.environment_id == environment)
    {
        let parent = known.parent(group).map(|parent| &*parent.id);
        held.entry(parent).or_default().push(group);
    }
    for groups in held.values_mut() {
        groups.sort_by(|one, other| by_name(&other.name, &one.name));
    }
    let mut places = vec![Destination {
        group: None,
        name: top,
        depth: 0,
    }];
    let begins = held.remove(&None).unwrap_or_default();
    let mut next: Vec<(&Group, usize)> = begins.into_iter().map(|group| (group, 1)).collect();
    while let Some((group, depth)) = next.pop() {
        if moving == Some(&group.id) {
            continue;
        }
        places.push(Destination {
            group: Some(group.id.clone()),
            name: group.name.clone(),
            depth,
        });
        let within = held.remove(&Some(&*group.id)).unwrap_or_default();
        next.extend(within.into_iter().map(|group| (group, depth + 1)));
    }
    places
}

/// Shows a move or a rename at once, before its computer answered, and tells whether it could. A new
/// group needs the id its computer gives it, and what a removed one held may join groups of the same
/// names.
pub fn regroup_at_once(screens: &mut [Listed], groups: &mut [Group], change: &Regroup) -> bool {
    match change {
        Regroup::MoveScreen { id, group } => {
            if let Some(screen) = screens.iter_mut().find(|screen| screen.id == *id) {
                screen.group.clone_from(group);
            }
        }
        Regroup::MoveGroup { group, parent } => {
            if let Some(group) = groups.iter_mut().find(|own| own.id == *group) {
                group.parent.clone_from(parent);
            }
        }
        Regroup::Rename { group, name } => {
            if let Some(group) = groups.iter_mut().find(|own| own.id == *group) {
                group.name = name.trim().to_owned().into();
            }
        }
        Regroup::Create { .. } | Regroup::Delete { .. } => return false,
    }
    true
}

/// Files `screens`, as a list read them, where `before` shows them.
pub fn keep_groups(screens: &mut [Listed], before: &[Listed]) {
    let before = before.iter().map(|screen| (&*screen.id, &screen.group));
    let before: HashMap<&str, &Option<SharedString>> = before.collect();
    for screen in screens {
        if let Some(group) = before.get(&*screen.id) {
            screen.group.clone_from(group);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(id: &str, name: &str, parent: Option<&str>, environment: &str) -> Group {
        Group {
            id: id.to_owned().into(),
            environment_id: environment.to_owned().into(),
            name: name.to_owned().into(),
            parent: parent.map(|parent| parent.to_owned().into()),
        }
    }

    fn screen(title: &str, group: Option<&str>, environment: &str) -> Listed {
        Listed {
            id: title.to_owned().into(),
            title: title.to_owned().into(),
            environment_id: environment.to_owned().into(),
            group: group.map(|group| group.to_owned().into()),
            ..Listed::default()
        }
    }

    fn groups() -> Vec<Group> {
        vec![
            group("1", "Unreal editors", None, "desk"),
            group("2", "Edvisor", None, "desk"),
            group("3", "Linear", Some("2"), "desk"),
            group("4", "archive", Some("2"), "desk"),
            group("5", "Empty", None, "desk"),
            group("6", "Edvisor", None, "wsl"),
        ]
    }

    fn screens() -> Vec<Listed> {
        vec![
            screen("NationGame editor", Some("1"), "desk"),
            screen("Bluevox editor", Some("1"), "desk"),
            screen("Ticket queue", Some("3"), "desk"),
            screen("Daily work log", Some("3"), "desk"),
            screen("Edvisor PR ranking", Some("2"), "desk"),
            screen("Scratch", None, "desk"),
            screen("Builds", Some("6"), "wsl"),
        ]
    }

    fn computer(environment: &str) -> Option<Computer> {
        let name = match environment {
            "desk" => "Desktop",
            "wsl" => "Ubuntu",
            _ => return None,
        };
        Some(Computer {
            id: environment.to_owned().into(),
            name: name.into(),
        })
    }

    /// Each computer's part as its names, those a group holds between brackets.
    fn outline(sections: &[Section]) -> Vec<String> {
        fn list(groups: &[Node], screens: &[Listed]) -> String {
            let groups = groups
                .iter()
                .map(|node| format!("{}({})", node.group.name, list(&node.groups, &node.screens)));
            let screens = screens.iter().map(|screen| screen.title.to_string());
            groups.chain(screens).collect::<Vec<_>>().join(", ")
        }
        let part = |section: &Section| list(&section.groups, &section.screens);
        sections.iter().map(part).collect()
    }

    #[test]
    fn each_computer_shows_its_groups_by_name_and_then_its_screens() {
        let shown = tree(&groups(), &screens(), computer, "");
        let names: Vec<_> = shown
            .iter()
            .map(|section| &*section.computer.name)
            .collect();
        assert_eq!(names, ["Desktop", "Ubuntu"]);
        assert_eq!(
            outline(&shown),
            [
                "Edvisor(archive(), Linear(Ticket queue, Daily work log), Edvisor PR ranking), \
                 Empty(), Unreal editors(NationGame editor, Bluevox editor), Scratch",
                "Edvisor(Builds)",
            ]
        );
        let linear = &shown[0].groups[0].groups[1];
        assert_eq!(linear.path, ["Edvisor", "Linear"]);
    }

    #[test]
    fn what_lost_its_group_shows_at_the_top() {
        let groups = [
            group("1", "Elsewhere", None, "wsl"),
            group("2", "Orphan", Some("99"), "desk"),
        ];
        let screens = [
            screen("Lost", Some("99"), "desk"),
            screen("Crossed", Some("1"), "desk"),
        ];
        let shown = tree(&groups, &screens, computer, "");
        assert_eq!(outline(&shown), ["Orphan(), Lost, Crossed", "Elsewhere()"]);
        // A circle of parents, which no change makes, begins at the top rather than vanishing.
        let circle = [
            group("1", "A", Some("2"), "desk"),
            group("2", "B", Some("1"), "desk"),
        ];
        assert_eq!(outline(&tree(&circle, &[], computer, "")), ["A(), B()"]);
        assert!(is_inside(&circle, "1", "2") && !is_inside(&circle, "1", "3"));
    }

    #[test]
    fn a_search_keeps_what_it_finds_with_the_groups_around_it() {
        let found = |search: &str| outline(&tree(&groups(), &screens(), computer, search));
        assert_eq!(found("ticket"), ["Edvisor(Linear(Ticket queue))"]);
        assert_eq!(
            found("unreal "),
            ["Unreal editors(NationGame editor, Bluevox editor)"]
        );
        assert_eq!(
            found("LINEAR"),
            ["Edvisor(Linear(Ticket queue, Daily work log))"]
        );
        assert!(found("nothing").is_empty());
        // Computers that are no longer the user's show nothing.
        assert!(tree(&groups(), &screens(), |_| None, "").is_empty());
    }

    #[test]
    fn a_group_never_goes_into_itself() {
        let names = |environment: &str, top: &'static str, moving: Option<&str>| {
            let places = destinations(&groups(), environment, top.into(), moving);
            let name = |place: Destination| format!("{}{}", "-".repeat(place.depth), place.name);
            places.into_iter().map(name).collect::<Vec<_>>()
        };
        assert_eq!(
            names("desk", "Desktop", None),
            [
                "Desktop",
                "-Edvisor",
                "--archive",
                "--Linear",
                "-Empty",
                "-Unreal editors"
            ]
        );
        assert_eq!(
            names("desk", "Desktop", Some("2")),
            ["Desktop", "-Empty", "-Unreal editors"]
        );
        assert_eq!(names("wsl", "Ubuntu", None), ["Ubuntu", "-Edvisor"]);
        let groups = groups();
        assert!(is_inside(&groups, "3", "2") && is_inside(&groups, "2", "2"));
        assert!(!is_inside(&groups, "2", "3"));
        assert_eq!(group_of(&groups, &screens()[2]), Some("3".into()));
        assert_eq!(
            group_of(&groups, &screen("Crossed", Some("6"), "desk")),
            None
        );
        assert_eq!(parent_of(&groups, &groups[2]), Some("2".into()));
        assert_eq!(parent_of(&groups, &groups[0]), None);
        assert_eq!(with_those_above(&groups, "3"), ["3", "2"]);
    }

    #[test]
    fn a_move_or_a_rename_shows_at_once() {
        let (mut screens, mut groups) = (screens(), groups());
        let mut change = |change: Regroup| regroup_at_once(&mut screens, &mut groups, &change);
        assert!(change(Regroup::MoveScreen {
            id: "Scratch".into(),
            group: Some("5".into())
        }));
        assert!(change(Regroup::MoveScreen {
            id: "Ticket queue".into(),
            group: None
        }));
        assert!(change(Regroup::Rename {
            group: "5".into(),
            name: " Later ".into()
        }));
        assert!(change(Regroup::MoveGroup {
            group: "5".into(),
            parent: Some("1".into())
        }));
        // A new group waits for its computer, and so does one that goes.
        assert!(!change(Regroup::Create {
            environment: "desk".into(),
            name: "New".into(),
            parent: None
        }));
        assert!(!change(Regroup::Delete { group: "2".into() }));
        assert_eq!(
            outline(&tree(&groups, &screens, computer, ""))[0],
            "Edvisor(archive(), Linear(Daily work log), Edvisor PR ranking), \
             Unreal editors(Later(Scratch), NationGame editor, Bluevox editor), Ticket queue"
        );
        // A list read before a change keeps the groups the change showed.
        let mut read = [screen("Scratch", None, "desk"), screen("New", None, "desk")];
        keep_groups(&mut read, &screens);
        assert_eq!(read[0].group, Some("5".into()));
        assert_eq!(read[1].group, None);
    }
}
