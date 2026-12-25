//! What each computer keeps of screens, as it last listed them, for the app's life (`refreshScreens` and
//! `regroupOnHost` in src/routes/+page.svelte). The sidebar's tree, a page's head and what groups a menu
//! offers all read it here. This computer's own are read from the start, the
//! others' once the tab opens, and a computer that cannot be reached shows them as last read.
use super::{
    calls::{self, Group, Grouped, Kept, Listed, Regroup},
    groups::{self, Computer, Section},
    page,
};
use crate::model::{Event, HasModel, Replies, ReplyTold, Told, Workspace};
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use serde_json::json;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// A list read this recently is not read again as the tab opens.
const FRESH: Duration = Duration::from_secs(15);

/// What one computer keeps.
#[derive(Default)]
struct Shelf {
    screens: Vec<Listed>,
    /// None on a computer of a release before groups.
    groups: Option<Vec<Group>>,
    loading: bool,
    /// Something of it changed while it was read, so it is read once more.
    again: bool,
    checked: Option<Instant>,
    /// Why it could not be read last.
    error: Option<SharedString>,
    /// How often its groups were changed: only the last change's answer shows.
    changes: u64,
}

/// A computer's part of the tree, and what can be changed there now.
pub struct Shown {
    pub section: Section,
    /// The environment whose screens a new group at its top holds.
    pub environment: Option<SharedString>,
    /// It is this computer itself.
    pub here: bool,
    /// Its Agent Studio groups screens.
    pub groups: bool,
    pub online: bool,
}

impl Shown {
    /// Whether its screens and groups can be moved now.
    pub fn is_usable(&self) -> bool {
        self.groups && self.online
    }
}

/// A list that could not be read, and whose.
pub struct Problem {
    pub computer: SharedString,
    pub error: SharedString,
}

#[derive(Default)]
pub struct Shelves {
    /// By the computer, named by its own environment, in the order they were first read.
    computers: Vec<(SharedString, Shelf)>,
    /// The revisions of screens other computers' replies saved, for which their lists were read again.
    heard: HashMap<SharedString, u64>,
    /// The tab shows them now.
    pub shows: bool,
    /// Told apart from the workspaces before it, whose answers no longer count.
    session: u64,
}

struct Own(Entity<Shelves>);

impl Global for Own {}

/// The computer that keeps the screens of `environment`, named by its own environment.
pub fn host_of(environment: &str, cx: &App) -> Option<SharedString> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    fleet.environment(environment)?;
    Some(fleet.execution_host(environment).to_owned().into())
}

/// Every computer that answers for screens, by its own environment.
fn hosts(cx: &App) -> Vec<SharedString> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let mut hosts: Vec<SharedString> = Vec::new();
    for environment in &fleet.environments {
        let host = fleet.execution_host(&environment.id);
        if fleet.environment(host).is_some() && !hosts.iter().any(|known| known == host) {
            hosts.push(host.to_owned().into());
        }
    }
    hosts
}

/// The name of the computer that `environment` is on, as the lists name it.
pub fn computer_of(environment: &str, cx: &App) -> Option<Computer> {
    let fleet = &cx.model().workspace.read(cx).settings().fleet;
    let found = fleet.environment(environment)?;
    let id = found.view_id();
    let mut views = fleet.computer_views().into_iter();
    let name = views.find(|view| view.id == *id).map(|view| view.name);
    Some(Computer {
        id: id.clone(),
        name: name.unwrap_or_else(|| found.name.clone()),
    })
}

pub fn is_online(environment: &str, cx: &App) -> bool {
    cx.model().accounts.read(cx).is_online(environment, cx)
}

/// Why something was refused, in words. A computer of a release before it could `do` that knows no such
/// request.
pub fn told(error: String, does: &str) -> SharedString {
    if error.contains("unknown variant") {
        return format!("This computer’s Agent Studio does not {does} screens yet.").into();
    }
    error.into()
}

impl Shelves {
    /// The app's own, which begins as something first needs it.
    pub fn of(cx: &mut App) -> Entity<Self> {
        match Self::get(cx) {
            Some(own) => own,
            None => Self::begin(cx),
        }
    }

    pub fn get(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Own>().map(|own| own.0.clone())
    }

    /// Begins with nothing read, over the model the app has now.
    pub fn begin(cx: &mut App) -> Entity<Self> {
        let model = cx.model().clone();
        let own = cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(&model.replies, Self::hear).detach();
            cx.subscribe(&model.workspace, Self::follow).detach();
            cx.observe(&model.accounts, |shelves, _, cx| {
                // A computer that is reached while its screens are on show is read for the first time.
                if shelves.shows {
                    let new = hosts(cx).into_iter().filter(|host| {
                        let shelf = shelves.shelf(host);
                        shelf.is_none_or(|shelf| shelf.checked.is_none())
                    });
                    shelves.refresh(&new.collect::<Vec<_>>(), false, cx);
                }
            })
            .detach();
            Self::default()
        });
        cx.set_global(Own(own.clone()));
        if model.workspace.read(cx).is_ready() {
            own.update(cx, Self::refresh_own);
        }
        own
    }

    fn shelf(&self, host: &str) -> Option<&Shelf> {
        let mut computers = self.computers.iter();
        let found = computers.find(|(computer, _)| computer == host);
        found.map(|(_, shelf)| shelf)
    }

    fn shelf_mut(&mut self, host: &SharedString) -> &mut Shelf {
        let at = self.computers.iter().position(|(known, _)| known == host);
        let at = at.unwrap_or_else(|| {
            self.computers.push((host.clone(), Shelf::default()));
            self.computers.len() - 1
        });
        &mut self.computers[at].1
    }

    /// Reads this computer's own.
    fn refresh_own(&mut self, cx: &mut Context<Self>) {
        let here = cx.model().workspace.read(cx).installation();
        let here = here.map(|here| here.id.clone());
        let own: Vec<_> = hosts(cx)
            .into_iter()
            .filter(|host| Some(host) == here.as_ref())
            .collect();
        self.refresh(&own, false, cx);
    }

    /// Reads every computer's, but those read moments ago.
    pub fn refresh_all(&mut self, cx: &mut Context<Self>) {
        self.refresh(&hosts(cx), false, cx);
    }

    /// Reads the lists of `computers` again: with `force` also one read moments ago.
    pub fn refresh(&mut self, computers: &[SharedString], force: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        for host in computers {
            if !is_online(host, cx) {
                continue;
            }
            let shelf = self.shelf_mut(host);
            if shelf.loading {
                shelf.again |= force;
                continue;
            }
            let read = shelf.checked;
            let fresh = read.is_some_and(|at| now.saturating_duration_since(at) < FRESH);
            if fresh && !force {
                continue;
            }
            (shelf.loading, shelf.again) = (true, false);
            let (changes, session, host) = (shelf.changes, self.session, host.clone());
            let asked = calls::ask::<Kept>(&host, json!({ "op": "list" }), cx);
            cx.spawn(async move |shelves, cx| {
                let answer = asked.await;
                let _ = shelves.update(cx, |shelves, cx| {
                    if shelves.session == session {
                        shelves.take(&host, changes, answer, cx);
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Takes the list of `host`, whose groups had been changed `changes` times as it was asked for. The
    /// list it gave before stays where it gives none now.
    fn take(
        &mut self,
        host: &SharedString,
        changes: u64,
        answer: Result<Kept, String>,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let shelf = self.shelf_mut(host);
        (shelf.loading, shelf.checked) = (false, Some(now));
        match answer {
            Ok(mut kept) => {
                shelf.error = None;
                if shelf.changes == changes {
                    shelf.groups = kept.groups;
                } else {
                    // A change sent meanwhile answers with the groups as they are then: those read
                    // here may be older.
                    groups::keep_groups(&mut kept.screens, &shelf.screens);
                }
                shelf.screens = kept.screens;
            }
            Err(error) => shelf.error = Some(error.into()),
        }
        if shelf.again {
            self.refresh(std::slice::from_ref(host), true, cx);
        }
        cx.notify();
    }

    /// Changes how the screens of the computer `environment` is on are grouped. A move or a rename shows
    /// at once, and its computer's answer then shows the groups as it keeps them, unless a later change
    /// was made meanwhile. One that is refused shows them as they were, and has the list read again.
    pub fn regroup(
        &mut self,
        environment: &str,
        change: &Regroup,
        cx: &mut Context<Self>,
    ) -> Task<Result<Grouped, SharedString>> {
        let Some(host) = host_of(environment, cx) else {
            let gone = "This screen’s computer is no longer in Connections.";
            return Task::ready(Err(gone.into()));
        };
        let asked = calls::ask::<Grouped>(environment, change.request(), cx);
        let session = self.session;
        let shelf = self.shelf_mut(&host);
        shelf.changes += 1;
        let changes = shelf.changes;
        let before = (shelf.screens.clone(), shelf.groups.clone());
        let mut groups = shelf.groups.clone().unwrap_or_default();
        let shown = groups::regroup_at_once(&mut shelf.screens, &mut groups, change);
        if shown {
            shelf.groups = Some(groups);
            cx.notify();
        }
        cx.spawn(async move |shelves, cx| {
            let answer = asked.await.map_err(|error| told(error, "group"));
            let _ = shelves.update(cx, |shelves, cx| {
                if shelves.session != session {
                    return;
                }
                let shelf = shelves.shelf_mut(&host);
                let latest = shelf.changes == changes;
                match &answer {
                    Ok(grouped) if latest => {
                        for screen in &mut shelf.screens {
                            screen.group = grouped.members.get(&screen.id).cloned();
                        }
                        shelf.groups = Some(grouped.groups.clone());
                    }
                    Ok(_) => {}
                    Err(_) => {
                        if latest && shown {
                            (shelf.screens, shelf.groups) = before;
                        }
                        shelves.refresh(&[host], true, cx);
                    }
                }
                cx.notify();
            });
            answer
        })
    }

    /// The screen `id`, as its computer last told of it.
    pub fn listed(&self, id: &str) -> Option<&Listed> {
        let mut screens = self.screens();
        screens.find(|screen| screen.id == id)
    }

    pub fn screens(&self) -> impl Iterator<Item = &Listed> {
        self.computers.iter().flat_map(|(_, shelf)| &shelf.screens)
    }

    /// Whether the computer of `environment` groups its screens, which one of an earlier release does not.
    pub fn is_grouped(&self, environment: &str, cx: &App) -> bool {
        let host = host_of(environment, cx);
        let shelf = host.and_then(|host| self.shelf(&host));
        shelf.is_some_and(|shelf| shelf.groups.is_some())
    }

    /// Every computer's groups.
    pub fn groups(&self) -> Vec<Group> {
        let groups = self
            .computers
            .iter()
            .filter_map(|(_, shelf)| shelf.groups.as_ref());
        groups.flatten().cloned().collect()
    }

    /// How many there are, once a computer answered: a list that was not read never says none.
    pub fn count(&self) -> Option<usize> {
        let read = |(_, shelf): &(SharedString, Shelf)| shelf.checked.is_some();
        self.computers
            .iter()
            .any(read)
            .then(|| self.screens().count())
    }

    pub fn is_loading(&self) -> bool {
        self.computers.iter().any(|(_, shelf)| shelf.loading)
    }

    /// The tree of what `search` finds, a part for each computer.
    pub fn tree(&self, search: &str, cx: &App) -> Vec<Shown> {
        let screens: Vec<Listed> = self.screens().cloned().collect();
        let of = |environment: &str| computer_of(environment, cx);
        let sections = groups::tree(&self.groups(), &screens, of, search);
        let workspace = cx.model().workspace.read(cx);
        let fleet = &workspace.settings().fleet;
        let here = workspace.installation().and_then(|own| of(&own.id));
        let shown = sections.into_iter().map(|section| {
            let mut places = fleet.environments.iter();
            // A new group at the top of a computer holds the screens of its own environment.
            let own = places.find(|place| *place.view_id() == section.computer.id);
            let shelf = own.and_then(|own| self.shelf(fleet.execution_host(&own.id)));
            let mut places = fleet.environments.iter();
            Shown {
                environment: own.map(|own| own.id.clone()),
                here: here
                    .as_ref()
                    .is_some_and(|here| here.id == section.computer.id),
                groups: shelf.is_some_and(|shelf| shelf.groups.is_some()),
                online: places.any(|place| {
                    *place.view_id() == section.computer.id && is_online(&place.id, cx)
                }),
                section,
            }
        });
        shown.collect()
    }

    /// The lists that could not be read, and whose they are.
    pub fn problems(&self, cx: &App) -> Vec<Problem> {
        let views = {
            let workspace = cx.model().workspace.read(cx);
            workspace.settings().fleet.computer_views()
        };
        let problem = |(host, shelf): &(SharedString, Shelf)| {
            let error = shelf.error.clone()?;
            let mut views = views.iter();
            let own = views.find(|view| view.environments.iter().any(|place| place.id == *host));
            let computer = own.map_or("A computer".into(), |view| view.name.clone());
            Some(Problem { computer, error })
        };
        self.computers.iter().filter_map(problem).collect()
    }

    /// Notes a screen as its computer answered it.
    pub fn note(&mut self, screen: Listed, cx: &mut Context<Self>) {
        let Some(host) = host_of(&screen.environment_id, cx) else {
            return;
        };
        let screens = &mut self.shelf_mut(&host).screens;
        match screens.iter_mut().find(|known| known.id == screen.id) {
            Some(known) => *known = screen,
            None => screens.insert(0, screen),
        }
        cx.notify();
    }

    /// Notes how many of a screen's jobs run, as its page learned.
    pub fn note_running(&mut self, id: &str, running: usize, cx: &mut Context<Self>) {
        let screens = self.computers.iter_mut();
        let mut screens = screens.flat_map(|(_, shelf)| &mut shelf.screens);
        let listed = screens.find(|screen| screen.id == id);
        if let Some(listed) = listed.filter(|listed| listed.running != running) {
            listed.running = running;
            cx.notify();
        }
    }

    /// The screen `id` is deleted.
    pub fn removed(&mut self, id: &str, cx: &mut Context<Self>) {
        for (_, shelf) in &mut self.computers {
            shelf.screens.retain(|screen| screen.id != id);
        }
        cx.notify();
    }

    /// A reply this computer runs saved a screen.
    fn hear(&mut self, _: Entity<Replies>, told: &ReplyTold, cx: &mut Context<Self>) {
        let ReplyTold::Heard { events, .. } = told else {
            return;
        };
        let saved = events.iter().filter_map(|event| match event {
            Event::Screen(card) => host_of(&card.environment_id, cx),
            _ => None,
        });
        let mut saved: Vec<SharedString> = saved.collect();
        saved.dedup();
        if !saved.is_empty() {
            self.refresh(&saved, true, cx);
        }
    }

    fn follow(&mut self, workspace: Entity<Workspace>, told: &Told, cx: &mut Context<Self>) {
        match told {
            Told::Opened => {
                *self = Self {
                    session: self.session + 1,
                    shows: self.shows,
                    ..Self::default()
                };
                page::close_all(cx);
                self.refresh_own(cx);
                if self.shows {
                    self.refresh_all(cx);
                }
            }
            Told::Taken(chats) => {
                // Replies of other computers tell of theirs by their chats alone.
                let workspace = workspace.read(cx);
                let rows = chats.iter().filter_map(|chat| workspace.row(chat));
                let cards = rows.flat_map(|row| row.tail().flat_map(|reply| &reply.screens));
                let news: Vec<(SharedString, SharedString, u64)> = cards
                    .map(|card| (card.environment_id.clone(), card.id.clone(), card.revision))
                    .collect();
                for (environment, id, revision) in news {
                    self.hear_of(&environment, id, revision, cx);
                }
            }
            Told::Read(_) | Told::Removed(_) | Told::Settings => {}
        }
    }

    /// A chat holds the card of the screen `id` at `revision`, which its computer's list may lack.
    fn hear_of(
        &mut self,
        environment: &str,
        id: SharedString,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        let listed = self.listed(&id).map(|listed| listed.revision);
        let known = listed.max(self.heard.get(&id).copied());
        if known.is_some_and(|known| known >= revision) {
            return;
        }
        self.heard.insert(id, revision);
        // A list never read is read once it is wanted.
        let read = host_of(environment, cx).filter(|host| {
            let shelf = self.shelf(host);
            shelf.is_some_and(|shelf| shelf.checked.is_some())
        });
        if let Some(host) = read {
            self.refresh(&[host], true, cx);
        }
    }
}
