//! What the lists hold now, worked out from the chats, the drafts and the workflows, and kept until
//! something it depends on changes: a reply that streams changes neither which chats are listed nor
//! where. `lines.rs` lays it out.
use super::{
    faces::Compared,
    groups::{self, By, Draft, Entry, Folder, Group, Groups},
    lines, mail,
    order::{Order, arrange},
    sessions,
    snoozes::{self, Standing},
    state::{Scope, folder_key, section_key},
    subchats::{self, Known, PlacedRun, Places},
};
use crate::{
    format::{self, Millis},
    look,
    model::{
        HasModel, Location, Message, Row,
        folder_icons::FolderIcons,
        limits,
        settings::{AppSession, Comparison, Fleet, FolderIcon, Head, Pin, SidebarOrder},
        started::{self, Starters, Under},
    },
    reservations, workflows,
};
use gpui_kit::{App, SharedString};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// A chat as the board last read it, by which it knows that it changed.
struct Seen {
    head: Arc<Head>,
    newest: Option<Arc<Message>>,
    used: Option<Millis>,
}

/// What the groups are made with beside the chats: they are worked out again once it differs.
#[derive(Clone, Default, PartialEq)]
struct Inputs {
    fleet: Fleet,
    here: Option<SharedString>,
    sessions: Vec<AppSession>,
    pins: Vec<Pin>,
    order: SidebarOrder,
    comparisons: Vec<Comparison>,
    icons: Vec<FolderIcon>,
    today: Millis,
    search: String,
    /// Chats lie under the row of the chat they were started for.
    nests: bool,
    hidden: HashSet<SharedString>,
    drafts: Vec<Draft>,
}

#[derive(Default)]
pub struct Board {
    seen: HashMap<SharedString, Seen>,
    by: Inputs,
    /// Which chats are listed, by the search.
    pub matched: HashSet<SharedString>,
    pub groups: Groups,
    /// The folders of Active as one list, whichever computer each is on, by the places of its section and
    /// its own there. And those of History, each with its chats of every session.
    pub folders: Vec<(usize, usize)>,
    pub past: Vec<Folder>,
    pub compared: Compared,
    pub starters: Starters,
    pub under: Under,
    pub icons: FolderIcons,
    pub order: Order,
    pub hidden: HashSet<SharedString>,
    /// The snoozed chats whose time came, and those a usage limit let go of, atop Active.
    pub due: Vec<SharedString>,
    pub reset: Vec<SharedString>,
    pub places: Places,
    /// The runs atop Active, the newest first.
    pub runs: Vec<SharedString>,
    pub listed: HashMap<SharedString, workflows::Listed>,
    /// The Workflow mode's rows: each workflow, and its run in progress.
    pub workflows: Vec<(workflows::Listed, Option<workflows::Listed>)>,
    pub mail: HashMap<SharedString, Vec<reservations::Message>>,
    /// How often the groups were worked out, which a test counts.
    pub grouped: usize,
}

/// Whether `search`, in lowercase, is in one of these or runs from one into the next.
fn holds(search: &str, parts: &[&str]) -> bool {
    parts.join(" ").to_lowercase().contains(search)
}

impl Board {
    /// Takes in what changed. Everything but the grouping is read anew, which costs little.
    pub fn look(&mut self, search: &SharedString, cx: &App) {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let settings = workspace.settings();
        let now = model.clock.read(cx).now();
        let nests = look::settings(cx).subchats != "off";
        let changed = self.read(workspace.rows());
        let hidden = workspace.rows().filter(|row| workflows::owns(&row.id, cx));
        let hidden = hidden.map(|row| row.id.clone()).collect();
        let mut drafts: Vec<_> = model
            .next
            .read(cx)
            .scratches()
            .iter()
            .filter(|draft| draft.filled && draft.flow.is_none())
            .collect();
        drafts.sort_by_key(|draft| std::cmp::Reverse(draft.created_at));
        let query = search.to_lowercase();
        let views = settings.fleet.computer_views();
        let computer = |id: &str| {
            let known = views.iter().find(|view| view.id == id);
            known.map_or("", |view| view.name.as_ref())
        };
        let drafts: Vec<Draft> = drafts
            .into_iter()
            .filter(|draft| {
                let location = draft.location.as_ref();
                let place = location.map(|location| settings.fleet.computer_of(location));
                let place = computer(place.as_ref().unwrap_or(&draft.computer));
                let path = location.map_or("", |location| location.path.as_ref());
                holds(&query, &[&draft.title, path, place])
            })
            .map(|draft| Draft {
                id: draft.id.clone(),
                location: match &draft.location {
                    Some(location) => Some(settings.fleet.inside_distribution(location.clone())),
                    None => settings.fleet.standalone_at(&draft.computer),
                },
            })
            .collect();
        let inputs = Inputs {
            fleet: settings.fleet.clone(),
            here: workspace.installation().map(|here| here.id.clone()),
            sessions: settings.app_sessions.clone(),
            pins: settings.pins.clone(),
            order: settings.sidebar_order.clone(),
            comparisons: settings.comparisons.clone(),
            icons: settings.folder_icons.clone(),
            today: format::start_of_day(now),
            search: query.clone(),
            nests,
            hidden,
            drafts,
        };
        if changed || inputs != self.by {
            self.by = inputs;
            self.group(&query, now, cx);
        }
        self.runs(&query, cx);
        self.cards(now, cx);
        self.mail = mail::by_reader(&reservations::messages(cx));
    }

    /// Reads the chats that changed since the last look. Answers whether one did in what groups go
    /// by.
    fn read<'a>(&mut self, rows: impl Iterator<Item = &'a Row> + Clone) -> bool {
        let mut changed = false;
        let mut count = 0;
        for row in rows.clone() {
            count += 1;
            let known = self.seen.get_mut(&row.id);
            let Some(seen) = known else {
                changed = true;
                let seen = Seen {
                    head: row.head().clone(),
                    newest: row.newest().cloned(),
                    used: sessions::last_used(row),
                };
                self.seen.insert(row.id.clone(), seen);
                continue;
            };
            let newest = match (&seen.newest, row.newest()) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if Arc::ptr_eq(&seen.head, row.head()) && newest {
                continue;
            }
            let used = sessions::last_used(row);
            let (before, after) = (&seen.head, row.head());
            changed |= seen.used != used
                || before.title != after.title
                || before.archived != after.archived
                || before.updated_at != after.updated_at
                || before.created_at != after.created_at
                || before.location != after.location
                || before.worktree != after.worktree
                || before.started_by != after.started_by
                || before.settings.connection_id != after.settings.connection_id
                || before.settings.provider != after.settings.provider;
            *seen = Seen {
                head: row.head().clone(),
                newest: row.newest().cloned(),
                used,
            };
        }
        if count != self.seen.len() {
            changed = true;
            let left: HashSet<&str> = rows.map(|row| row.id.as_ref()).collect();
            self.seen.retain(|id, _| left.contains(id.as_ref()));
        }
        changed
    }

    fn group(&mut self, query: &str, now: Millis, cx: &App) {
        self.grouped += 1;
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let settings = workspace.settings();
        let fleet = &settings.fleet;
        let here = workspace.installation();
        let find = |id: &str| workspace.row(id);
        let heads = workspace.rows().map(|row| &**row.head());
        self.compared = Compared::new(&settings.comparisons);
        self.starters = Starters::new(heads.clone());
        self.hidden = self.starters.with_theirs(self.by.hidden.clone());
        self.icons = FolderIcons::new(&settings.folder_icons);
        self.order = Order::new(&settings.sidebar_order);
        let views = fleet.computer_views();
        let mut listed: Vec<&Row> = workspace
            .rows()
            .filter(|row| !self.compared.is_later_run(&row.id) && !self.hidden.contains(&row.id))
            .filter(|row| {
                query.is_empty() || {
                    let location = self.location(row, cx);
                    let place = location.as_ref().filter(|_| row.location.is_some());
                    let id = place.map(|location| fleet.computer_of(location));
                    let view = views.iter().find(|view| Some(&view.id) == id.as_ref());
                    let folder = row.worktree.as_ref().map(|worktree| &worktree.folder);
                    let path = row.location.as_ref().map(|location| &location.path);
                    let text = |part: Option<&SharedString>| {
                        part.map(|part| part.to_string()).unwrap_or_default()
                    };
                    holds(
                        query,
                        &[
                            &row.title,
                            row.settings.provider.name(),
                            &text(path),
                            &text(folder),
                            &text(view.map(|view| &view.name)),
                        ],
                    )
                }
            })
            .collect();
        listed.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        self.matched = listed.iter().map(|row| row.id.clone()).collect();
        let pinned: HashSet<&str> = settings
            .pins
            .iter()
            .map(|pin| pin.conversation_id.as_ref())
            .collect();
        self.under = if self.by.nests {
            started::under(
                heads,
                &self.starters,
                |id| self.matched.contains(id),
                |id| pinned.contains(id) || self.hidden.contains(id),
                |id| self.compared.row(id),
            )
        } else {
            Under::default()
        };
        let entries: Vec<Entry> = listed
            .into_iter()
            .filter(|row| !self.under.hosts.contains_key(&row.id))
            .map(|row| {
                let voice = self.compared.voice(row, find, now);
                let own = self.seen.get(&row.id).and_then(|seen| seen.used);
                Entry {
                    id: row.id.clone(),
                    archived: row.archived,
                    location: self
                        .location(row, cx)
                        .or_else(|| row.listed_at(fleet, here)),
                    used: if voice.id == row.id {
                        own
                    } else {
                        sessions::last_used(voice)
                    },
                }
            })
            .collect();
        let by = By {
            fleet,
            sessions: &settings.app_sessions,
            pins: &settings.pins,
            order: &self.order,
            now,
        };
        self.groups = groups::group(&entries, &self.by.drafts, &by);
        let sections = &self.groups.active.sections;
        let mut folders: Vec<(SharedString, (usize, usize))> = Vec::new();
        for (at, section) in sections.iter().enumerate() {
            let own = section.folders.iter().enumerate();
            folders.extend(own.map(|(place, folder)| (folder.id.clone(), (at, place))));
        }
        arrange(&mut folders, &self.order.folders, |own| &own.0);
        self.folders = folders.into_iter().map(|own| own.1).collect();
        self.past = lines::whole(&self.groups.history);
    }

    /// Where the lists show a chat: a comparison's row stands in the folder it was made in.
    fn location(&self, row: &Row, cx: &App) -> Option<Location> {
        let workspace = cx.model().workspace.read(cx);
        let fleet = &workspace.settings().fleet;
        let compared = self.compared.of(&row.id);
        let made = compared.and_then(|comparison| comparison.location.clone());
        made.or_else(|| row.listed_at(fleet, workspace.installation()))
    }

    /// The chats that wait atop Active for the user to open, snooze again or go on with.
    fn cards(&mut self, now: Millis, cx: &App) {
        let workspace = cx.model().workspace.read(cx);
        let settings = workspace.settings();
        let started = sessions::latest(&settings.app_sessions);
        let standing = |row: &Row| {
            let mut snoozes = settings.snoozes.iter();
            let snooze = snoozes.find(|snooze| snooze.conversation_id == row.id)?;
            let last = row.last().map(|last| last.id.as_ref());
            Some((snooze, snoozes::standing(snooze, last, started)?))
        };
        let mut reset: Vec<(Millis, &Row)> = workspace
            .rows()
            .filter(|row| row.archived)
            .filter_map(|row| Some((limits::held_until(row)?, row)))
            .filter(|(_, row)| !self.hidden.contains(&row.id))
            .filter(|(at, _)| *at <= now)
            .filter(|(_, row)| standing(row).is_none_or(|(_, now)| now != Standing::Snoozed))
            .collect();
        reset.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let mut due: Vec<_> = settings
            .snoozes
            .iter()
            .filter_map(|snooze| {
                let row = workspace.row(&snooze.conversation_id)?;
                let last = row.last().map(|last| last.id.as_ref());
                let due = snoozes::standing(snooze, last, started) == Some(Standing::Due);
                // One whose limit reset waits with those instead.
                let resets = reset.iter().any(|(_, reset)| reset.id == row.id);
                (due && !resets).then_some((snoozes::most_recent(snooze), row))
            })
            .collect();
        due.sort_by_key(|(at, _)| *at);
        let matches = |row: &Row| self.by.search.is_empty() || self.matched.contains(&row.id);
        let (due, reset): (Vec<_>, Vec<_>) = (
            due.into_iter()
                .map(|(_, row)| row)
                .filter(|row| matches(row))
                .map(|row| row.id.clone())
                .collect(),
            reset
                .into_iter()
                .map(|(_, row)| row)
                .filter(|row| matches(row))
                .map(|row| row.id.clone())
                .collect(),
        );
        self.due = due;
        self.reset = reset;
    }

    /// The runs in progress and where their chats lie, and the workflows of the other mode.
    fn runs(&mut self, query: &str, cx: &App) {
        let (saved, running) = (workflows::listed(cx), workflows::running(cx));
        let workspace = cx.model().workspace.read(cx);
        let mut going: HashMap<SharedString, workflows::Listed> = HashMap::new();
        for run in &running {
            if let Some(definition) = &run.definition {
                let known = going
                    .entry(definition.clone())
                    .or_insert_with(|| run.clone());
                if run.began > known.began {
                    *known = run.clone();
                }
            }
        }
        let rows: HashMap<SharedString, Option<SharedString>> = saved
            .iter()
            .map(|workflow| (workflow.id.clone(), workflow.chat.clone()))
            .collect();
        // The chats their agents started go along with a run's own.
        let owned = |run: &workflows::Listed| -> Vec<SharedString> {
            let chats = run.chats.iter();
            chats
                .flat_map(|chat| [vec![chat.clone()], self.starters.from(chat)].concat())
                .collect()
        };
        let placed: Vec<PlacedRun> = running
            .iter()
            .map(|run| PlacedRun {
                id: run.id.clone(),
                dynamic: run.dynamic,
                parent: run.parent.clone(),
                caller: run.caller.clone(),
                definition: run.definition.clone(),
                chat: run.chat.clone(),
                created_at: run.began.map(format::iso).unwrap_or_default().into(),
                chats: owned(run),
            })
            .collect();
        let known = Known {
            yours: &|id| workspace.row(id).is_some() && !self.hidden.contains(id),
            held: &|id| workspace.row(id).is_some(),
            row: &|id| self.under.hosts.get(id).unwrap_or(id).clone(),
            rows: &rows,
        };
        self.places = subchats::place(&placed, &known);
        let by_id: HashMap<SharedString, workflows::Listed> = saved
            .iter()
            .chain(&running)
            .map(|listed| (listed.id.clone(), listed.clone()))
            .collect();
        let mut atop: Vec<&workflows::Listed> = self
            .places
            .atop
            .iter()
            .chain(self.places.placed.iter().filter(|id| {
                // With nothing listed under rows, those that work in the background for their chat
                // show only while they wait for the user.
                !self.by.nests
                    && by_id
                        .get(*id)
                        .is_some_and(|run| run.asks || !run.background)
            }))
            .filter_map(|id| by_id.get(id))
            .filter(|run| query.is_empty() || run.title.to_lowercase().contains(query))
            .collect();
        atop.sort_by_key(|run| std::cmp::Reverse(run.began));
        self.runs = atop.into_iter().map(|run| run.id.clone()).collect();
        self.workflows = saved
            .into_iter()
            .filter(|workflow| query.is_empty() || workflow.title.to_lowercase().contains(query))
            .map(|workflow| {
                let own = running.iter().find(|run| run.id == workflow.id);
                let run = own.or_else(|| going.get(&workflow.id)).cloned();
                (workflow, run)
            })
            .collect();
        self.listed = by_id;
    }

    /// The chats of a tab.
    pub fn group_of(&self, scope: Scope) -> &Group {
        match scope {
            Scope::History => &self.groups.history,
            _ => &self.groups.active,
        }
    }

    /// How many runs in progress work for no other: those the Workflow tab counts.
    pub fn in_progress(&self) -> usize {
        self.places.roots.len()
    }

    /// Whether a run waits for the user to answer something.
    pub fn asks(&self) -> bool {
        self.listed.values().any(|run| run.asks)
    }
}

/// Where the lists show a chat.
pub struct PlaceOf {
    pub scope: Scope,
    pub section: SharedString,
    pub folder: SharedString,
    /// The chat whose row it lies under, which is where the rest names.
    pub host: Option<SharedString>,
}

impl Board {
    /// Where the lists show the chat `id`, whatever is searched for or folded now: nowhere for a
    /// workflow's own.
    pub fn place_of(&self, id: &SharedString, cx: &App) -> Option<PlaceOf> {
        let workspace = cx.model().workspace.read(cx);
        let settings = workspace.settings();
        let lead = self.compared.row(id);
        if self.hidden.contains(&lead) {
            return None;
        }
        let host = self.under.hosts.get(&lead).cloned();
        let row = workspace.row(host.as_ref().unwrap_or(&lead))?;
        let location = self.location(row, cx);
        let (scope, section) = if row.archived {
            let starts = sessions::timeline(&settings.app_sessions);
            let used = self.seen.get(&row.id).and_then(|seen| seen.used);
            (Scope::History, groups::history_section(used, &starts))
        } else {
            let fleet = &settings.fleet;
            (
                Scope::Active,
                groups::computer_section(fleet, location.as_ref()),
            )
        };
        let section = section_key(scope, &section);
        Some(PlaceOf {
            scope,
            folder: folder_key(&section, &groups::folder_id(location.as_ref())),
            section,
            host,
        })
    }
}
