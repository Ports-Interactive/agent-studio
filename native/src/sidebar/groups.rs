//! What the sidebar lists where (`groupConversations` in src/lib/locations.ts): the chats of Active
//! by computer and folder, and those of History by app session and folder, or by day where they were
//! last used before sessions were recorded. Folders keep their places whatever their chats do
//! (order.rs). Unsent drafts are listed in Active only, first in their folder. Pinned chats lead the tab
//! they are in instead of their folder, the snoozed ones of History lead all others there, by project, and
//! chats the reader moved keep the place they gave them, after those never moved.
use super::{
    order::{Came, Order, Ranks, arrange},
    sessions::{self, Start},
};
use crate::{
    format::{self, Look, Millis},
    model::{
        Location,
        folder_icons::FolderIcons,
        folder_name,
        settings::{AppSession, ComputerView, Fleet, Pin},
    },
};
use gpui_kit::SharedString;
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

/// A chat as its group reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: SharedString,
    pub archived: bool,
    /// Where the lists show it.
    pub location: Option<Location>,
    /// When it was last used.
    pub used: Option<Millis>,
}

/// An unsent draft as its folder reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub id: SharedString,
    pub location: Option<Location>,
    pub created: Millis,
}

/// A chat pinned atop its tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Pinned {
    pub id: SharedString,
    pub location: Option<Location>,
    /// Its folder, where the chat opened after it leaves Active stays.
    pub folder: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub id: SharedString,
    pub name: SharedString,
    pub detail: SharedString,
    pub computer: SharedString,
    pub computer_name: SharedString,
    pub location: Option<Location>,
    pub chats: Vec<SharedString>,
    pub drafts: Vec<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Computer,
    /// A start of the app its chats were last used in.
    Session,
    /// For chats last used before sessions were recorded.
    Day,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub kind: Kind,
    pub id: SharedString,
    pub name: SharedString,
    pub detail: SharedString,
    /// The computers of its folders, which name theirs where there are several.
    pub computers: usize,
    pub folders: Vec<Folder>,
}

/// A tab's chats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub count: usize,
    /// Those that are snoozed, pinned or not, by project (`by_project`): History's alone.
    pub snoozed: Vec<Vec<SharedString>>,
    pub pinned: Vec<Pinned>,
    pub sections: Vec<Section>,
}

impl Group {
    /// Whether the chat `id` stands atop the tab, out of its folder.
    pub fn leads(&self, id: &str) -> bool {
        self.is_snoozed(id) || self.pinned.iter().any(|own| own.id == id)
    }

    pub fn is_snoozed(&self, id: &str) -> bool {
        self.snoozed.iter().flatten().any(|own| own == id)
    }

    /// Which of the projects of its snoozed chats begins with the chat `id`.
    pub fn begins(&self, id: &str) -> Option<usize> {
        let mut projects = self.snoozed.iter();
        projects.position(|own| own.first().is_some_and(|first| first == id))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Groups {
    pub active: Group,
    pub history: Group,
}

/// What the groups are made with beside the chats.
pub struct By<'a> {
    pub fleet: &'a Fleet,
    pub sessions: &'a [AppSession],
    /// The chats of History that are snoozed, the one snoozed last first.
    pub snoozed: &'a [SharedString],
    pub pins: &'a [Pin],
    pub order: &'a Order,
    pub now: Millis,
}

/// Folders in the order they came up, each found by its id at once.
#[derive(Default)]
struct Folders {
    list: Vec<Folder>,
    places: HashMap<SharedString, usize>,
}

struct Grouping<'a> {
    fleet: &'a Fleet,
    views: Vec<ComputerView>,
}

/// The id of the folder of chats that work nowhere this device knows.
const UNASSIGNED: &str = "unassigned";

pub fn folder_id(location: Option<&Location>) -> SharedString {
    location.map_or(UNASSIGNED.into(), |location| location.key().into())
}

/// What the folder of chats at `location` is called.
pub fn called(location: Option<&Location>) -> SharedString {
    match location.map_or("", |location| location.path.as_ref()) {
        "" => "Standalone".into(),
        path => folder_name(path).to_owned().into(),
    }
}

/// The chats that stand out of their folders, each given with the id of its own, those of one folder together:
/// the folders in the order the lists have them, and the chats of each in the one given.
pub fn by_project<T>(chats: impl Iterator<Item = (SharedString, T)>, order: &Order) -> Vec<Vec<T>> {
    let mut projects: Vec<(SharedString, Vec<T>)> = Vec::new();
    for (folder, chat) in chats {
        match projects.iter_mut().find(|own| own.0 == folder) {
            Some((_, own)) => own.push(chat),
            None => projects.push((folder, vec![chat])),
        }
    }
    order.settle(&mut projects, |own| &own.0);
    projects.into_iter().map(|(_, chats)| chats).collect()
}

/// Where each folder stands while nobody placed it, by its id. `chats` tell where each chat that the
/// lists may show works and when it began, archived, pinned and searched for or not: none of that has a
/// folder go elsewhere.
pub fn came(
    chats: impl Iterator<Item = (Option<Location>, Millis)>,
    drafts: &[Draft],
    icons: &FolderIcons,
) -> HashMap<SharedString, Came> {
    let mut all: HashMap<SharedString, Came> = HashMap::new();
    let mut begins = |location: Option<&Location>, unsent: bool, at: Millis| {
        let own = Came {
            standalone: !location.is_some_and(Location::has_folder),
            unsent,
            at,
        };
        let known = all.entry(folder_id(location)).or_insert_with(|| {
            // Its icon was chosen as its first chat began, and says when once that is deleted.
            let chosen = location.and_then(|location| icons.chosen_at(location));
            chosen.map_or(own, |at| Came {
                unsent: false,
                at,
                ..own
            })
        });
        *known = own.min(*known);
    };
    // There are many chats to a place, and its id is long to write out for each.
    let mut first: HashMap<Option<Location>, Millis> = HashMap::new();
    for (location, at) in chats {
        let known = first.entry(location).or_insert(at);
        *known = at.min(*known);
    }
    for (location, at) in first {
        begins(location.as_ref(), false, at);
    }
    for draft in drafts {
        begins(draft.location.as_ref(), true, draft.created);
    }
    all
}

/// The id of the section of Active that lists chats at `location`: their computer's.
pub fn computer_section(fleet: &Fleet, location: Option<&Location>) -> SharedString {
    location.map_or(UNASSIGNED.into(), |location| fleet.computer_of(location))
}

/// The id of the section of History that lists a chat last used at `used`: its app session's, else
/// its day's.
pub fn history_section(used: Option<Millis>, starts: &[Start]) -> SharedString {
    let start = used.and_then(|used| sessions::at(starts, used));
    match (start, used) {
        (Some(start), _) => start.session.id.clone(),
        (None, Some(used)) => format!("day:{}", format::start_of_day(used)).into(),
        (None, None) => "earlier".into(),
    }
}

impl Grouping<'_> {
    fn computer_name(&self, id: &str) -> SharedString {
        let known = self.views.iter().find(|view| view.id == id);
        known.map_or("Unavailable computer".into(), |view| view.name.clone())
    }

    /// The computer the lists show `location` under.
    fn computer_of(&self, location: Option<&Location>) -> SharedString {
        computer_section(self.fleet, location)
    }

    fn folder<'a>(&self, folders: &'a mut Folders, location: Option<&Location>) -> &'a mut Folder {
        let id = folder_id(location);
        let at = *folders.places.entry(id.clone()).or_insert_with(|| {
            folders.list.push(self.new_folder(id, location));
            folders.list.len() - 1
        });
        &mut folders.list[at]
    }

    fn new_folder(&self, id: SharedString, location: Option<&Location>) -> Folder {
        let environment = location.and_then(|location| {
            let known = self.fleet.environment(&location.environment_id);
            known.filter(|known| known.computer_id == location.computer_id)
        });
        let path = location.map_or("", |location| location.path.as_ref());
        let computer = self.computer_of(location);
        Folder {
            id,
            name: called(location),
            detail: format!(
                "{} · {}",
                environment.map_or("Unavailable environment", |place| &place.name),
                if path.is_empty() {
                    "Standalone chats without a project folder"
                } else {
                    path
                }
            )
            .into(),
            computer_name: self.computer_name(&computer),
            computer,
            location: location.cloned(),
            ..Folder::default()
        }
    }
}

fn arranged<T>(mut items: Vec<T>, ranks: &Ranks, id: impl Fn(&T) -> &SharedString) -> Vec<T> {
    arrange(&mut items, ranks, id);
    items
}

/// Groups `chats`, the most recently used first as each folder lists them, and `drafts`.
pub fn group(chats: &[Entry], drafts: &[Draft], by: &By) -> Groups {
    let grouping = Grouping {
        fleet: by.fleet,
        views: by.fleet.computer_views(),
    };
    let pins: HashMap<&str, Option<Millis>> = by
        .pins
        .iter()
        .map(|pin| (pin.conversation_id.as_ref(), format::parse(&pin.at)))
        .collect();
    // Those that are snoozed stand by themselves, whatever they would stand under else.
    let away: HashSet<&SharedString> = by.snoozed.iter().collect();
    let is_snoozed = |chat: &&Entry| chat.archived && away.contains(&chat.id);
    let (snoozed, others): (Vec<&Entry>, Vec<&Entry>) = chats.iter().partition(is_snoozed);
    let folder = |chat: &Entry| folder_id(chat.location.as_ref());
    let listed = snoozed.into_iter().map(|chat| (&chat.id, folder(chat)));
    let listed: HashMap<&SharedString, SharedString> = listed.collect();
    let snoozed = by.snoozed.iter();
    let snoozed = snoozed.filter_map(|chat| Some((listed.get(chat)?.clone(), chat.clone())));
    let snoozed = by_project(snoozed, by.order);
    let pinned = |archived: bool| {
        let chats = others.iter().filter(|chat| chat.archived == archived);
        let mut pinned: Vec<Pinned> = chats
            .filter(|chat| pins.contains_key(chat.id.as_ref()))
            .map(|chat| Pinned {
                id: chat.id.clone(),
                location: chat.location.clone(),
                folder: folder_id(chat.location.as_ref()),
            })
            .collect();
        pinned.sort_by_key(|chat| Reverse(pins[chat.id.as_ref()]));
        arranged(pinned, &by.order.pinned, |chat| &chat.id)
    };
    let own = |archived: bool| {
        let chats = others.iter().copied();
        let chats = chats.filter(move |chat| chat.archived == archived);
        chats.filter(|chat| !pins.contains_key(chat.id.as_ref()))
    };
    let count = |archived: bool| {
        chats
            .iter()
            .filter(|chat| chat.archived == archived)
            .count()
    };
    let in_place = |mut folders: Vec<Folder>| {
        by.order.settle(&mut folders, |folder| &folder.id);
        for folder in &mut folders {
            arrange(&mut folder.chats, &by.order.chats, |id| id);
        }
        folders
    };
    let mut computers: Vec<(SharedString, Folders)> = Vec::new();
    let mut places: HashMap<SharedString, usize> = HashMap::new();
    let mut computer_at = |computers: &mut Vec<(SharedString, Folders)>,
                           location: Option<&Location>| {
        let id = grouping.computer_of(location);
        *places.entry(id.clone()).or_insert_with(|| {
            computers.push((id, Folders::default()));
            computers.len() - 1
        })
    };
    for chat in own(false) {
        let at = computer_at(&mut computers, chat.location.as_ref());
        let folder = grouping.folder(&mut computers[at].1, chat.location.as_ref());
        folder.chats.push(chat.id.clone());
    }
    for draft in drafts {
        let at = computer_at(&mut computers, draft.location.as_ref());
        let folder = grouping.folder(&mut computers[at].1, draft.location.as_ref());
        folder.drafts.push(draft.id.clone());
    }
    let active = computers.into_iter().map(|(id, folders)| {
        let name = grouping.computer_name(&id);
        Section {
            kind: Kind::Computer,
            detail: name.clone(),
            name,
            computers: 1,
            folders: in_place(folders.list),
            id,
        }
    });
    let active = Group {
        count: count(false),
        snoozed: Vec::new(),
        pinned: pinned(false),
        sections: active.collect(),
    };
    let history = history(own(true), &grouping, by);
    let history = history.into_iter().map(|(section, folders)| {
        let folders = in_place(folders.list);
        let computers: HashSet<&SharedString> =
            folders.iter().map(|folder| &folder.computer).collect();
        Section {
            computers: computers.len(),
            folders,
            ..section
        }
    });
    let history = Group {
        count: count(true),
        snoozed,
        pinned: pinned(true),
        sections: history.collect(),
    };
    Groups { active, history }
}

/// History's sections, the latest first, with the folders of each.
fn history<'a>(
    chats: impl Iterator<Item = &'a Entry>,
    grouping: &Grouping,
    by: &By,
) -> Vec<(Section, Folders)> {
    let starts = sessions::timeline(by.sessions);
    let recorders: HashSet<&SharedString> = by
        .sessions
        .iter()
        .map(|session| &session.environment_id)
        .collect();
    let mut sections: Vec<(Option<Millis>, Section, Folders)> = Vec::new();
    let mut places: HashMap<SharedString, usize> = HashMap::new();
    for chat in chats {
        let start = chat.used.and_then(|used| sessions::at(&starts, used));
        let id = history_section(chat.used, &starts);
        let at = *places.entry(id.clone()).or_insert_with(|| {
            let (at, section) = section(id, start, chat.used, grouping, recorders.len(), by.now);
            sections.push((at, section, Folders::default()));
            sections.len() - 1
        });
        let folder = grouping.folder(&mut sections[at].2, chat.location.as_ref());
        folder.chats.push(chat.id.clone());
    }
    sections.sort_by(|(a, ..), (b, ..)| sessions::latest_first(*a, *b));
    let sections = sections.into_iter();
    sections
        .map(|(_, section, folders)| (section, folders))
        .collect()
}

/// A section of History, and the time it stands for.
fn section(
    id: SharedString,
    start: Option<&Start>,
    used: Option<Millis>,
    grouping: &Grouping,
    recorders: usize,
    now: Millis,
) -> (Option<Millis>, Section) {
    let (at, kind, name, detail) = if let Some(start) = start {
        let environment = grouping.fleet.environment(&start.session.environment_id);
        let computer = environment.map(|place| grouping.computer_name(place.view_id()));
        let mut name = sessions::label(start.at, now);
        let mut detail = format!(
            "App session started {}",
            format::time(start.at, Look::FullDateTime)
        );
        if let Some(computer) = computer {
            if recorders > 1 {
                name.push_str(&format!(" · {computer}"));
            }
            detail.push_str(&format!(" on {computer}"));
        }
        (Some(start.at), Kind::Session, name, detail)
    } else if let Some(used) = used {
        let day = format::start_of_day(used);
        let detail = format!(
            "Last used {}, before app sessions were recorded",
            format::time(day, Look::FullDate)
        );
        (Some(day), Kind::Day, format::day(day, now), detail)
    } else {
        let detail = "Chats without a recorded time".to_owned();
        (None, Kind::Day, "Earlier".into(), detail)
    };
    let section = Section {
        kind,
        id,
        name: name.into(),
        detail: detail.into(),
        computers: 0,
        folders: Vec::new(),
    };
    (at, section)
}

impl Groups {
    /// The chat listed below `id` in its folder of Active, else the one above it there, to open as
    /// `id` leaves Active. A folder's pinned chats come first, in their order atop the tab. Without
    /// one, its folder gets a new chat rather than another folder's chat.
    pub fn next_active(&self, id: &str) -> Option<&SharedString> {
        let folders = self
            .active
            .sections
            .iter()
            .flat_map(|section| &section.folders);
        let holds = |folder: &&Folder| folder.chats.iter().any(|chat| chat == id);
        let mut pinned = self.active.pinned.iter();
        let home = pinned
            .find(|chat| chat.id == id)
            .map(|chat| &chat.folder)
            .or_else(|| folders.clone().find(holds).map(|folder| &folder.id))?;
        let pinned = self.active.pinned.iter();
        let listed: Vec<&SharedString> = pinned
            .filter(|chat| chat.folder == *home)
            .map(|chat| &chat.id)
            .chain(
                folders
                    .filter(|folder| folder.id == *home)
                    .flat_map(|folder| &folder.chats),
            )
            .collect();
        let at = listed.iter().position(|chat| *chat == id)?;
        let next = listed.get(at + 1);
        next.or_else(|| listed.get(at.checked_sub(1)?)).copied()
    }

    /// The section and the folder that list the chat `id`, where one does.
    #[cfg(test)]
    pub fn holding(&self, id: &str) -> Option<(&'static str, &Section, &Folder)> {
        let tabs = [("active", &self.active), ("history", &self.history)];
        tabs.into_iter().find_map(|(tab, group)| {
            group.sections.iter().find_map(|section| {
                let holds = |folder: &&Folder| {
                    let mut listed = folder.chats.iter().chain(&folder.drafts);
                    listed.any(|chat| chat == id)
                };
                let folder = section.folders.iter().find(holds)?;
                Some((tab, section, folder))
            })
        })
    }
}

#[cfg(test)]
mod tests;
