//! What the lists hold now, worked out from the chats, the drafts and the workflows, and kept until
//! something it depends on changes: a reply that streams changes neither which chats are listed nor
//! where. `lines.rs` lays it out.
use super::{
    faces::Compared,
    groups::{self, By, Draft, Entry, Folder, Group, Groups},
    lines, mail,
    order::Order,
    sessions,
    snoozes::{self, Standing},
    state::{Scope, folder_key, section_key},
    subchats::{self, Known, PlacedRun, Places},
};
use crate::{
    format::{self, Millis},
    look,
    model::{
        HasModel, Location, Message, Row, Workspace,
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
    rc::Rc,
    sync::Arc,
};

/// A chat as the board last read it, by which it knows that it changed.
#[derive(Clone)]
struct Seen {
    head: Arc<Head>,
    newest: Option<Arc<Message>>,
    began: Option<Millis>,
    used: Option<Millis>,
}

impl Seen {
    fn of(row: &Row) -> Self {
        Self {
            head: row.head().clone(),
            newest: row.newest().cloned(),
            began: format::parse(&row.created_at),
            used: sessions::last_used(row),
        }
    }
}

/// What the groups are made with beside the chats: they are worked out again once it differs.
#[derive(Clone, Default, PartialEq)]
struct Inputs {
    fleet: Fleet,
    here: Option<SharedString>,
    sessions: Vec<AppSession>,
    snoozed: Vec<SharedString>,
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

#[derive(Clone, Default)]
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
    /// The chats that are back, atop Active, by project: in each the snoozed ones whose time came, and after
    /// them those a usage limit let go of, which are marked.
    pub backs: Rc<[Vec<(SharedString, bool)>]>,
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

/// The chats of History that are snoozed and where each stands, the one snoozed last first.
fn snoozed(workspace: &Workspace) -> Vec<(SharedString, Standing)> {
    let settings = workspace.settings();
    let started = sessions::latest(&settings.app_sessions);
    let all = settings.snoozes.iter().filter_map(|snooze| {
        let row = workspace.row(&snooze.conversation_id)?;
        let last = row.last().map(|last| last.id.as_ref());
        let standing = snoozes::standing(snooze, last, started).filter(|_| row.archived)?;
        Some((snoozes::most_recent(snooze), (row.id.clone(), standing)))
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, own)| own).collect()
}

/// Whether `search`, in lowercase, is in one of these or runs from one into the next.
fn holds(search: &str, parts: &[&str]) -> bool {
    parts.join(" ").to_lowercase().contains(search)
}

impl Board {
    /// Takes in what changed, with `search` looked for in History. Everything but the grouping is read
    /// anew, which costs little.
    pub fn look(&mut self, search: &SharedString, cx: &App) {
        let model = cx.model().clone();
        let workspace = model.workspace.read(cx);
        let settings = workspace.settings();
        let now = cx.now();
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
        let snoozed = snoozed(workspace);
        let drafts: Vec<Draft> = drafts
            .into_iter()
            .map(|draft| Draft {
                id: draft.id.clone(),
                location: match &draft.location {
                    Some(location) => Some(settings.fleet.inside_distribution(location.clone())),
                    None => settings.fleet.standalone_at(&draft.computer),
                },
                created: draft.created_at,
            })
            .collect();
        let inputs = Inputs {
            fleet: settings.fleet.clone(),
            here: workspace.installation().map(|here| here.id.clone()),
            sessions: settings.app_sessions.clone(),
            snoozed: snoozed.iter().map(|(id, _)| id.clone()).collect(),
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
        self.runs(cx);
        self.cards(&snoozed, now, cx);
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
                self.seen.insert(row.id.clone(), Seen::of(row));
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
            let is = Seen::of(row);
            let (before, after) = (&seen.head, &is.head);
            changed |= seen.used != is.used
                || before.title != after.title
                || before.archived != after.archived
                || before.updated_at != after.updated_at
                || before.created_at != after.created_at
                || before.location != after.location
                || before.worktree != after.worktree
                || before.started_by != after.started_by
                || before.settings.connection_id != after.settings.connection_id
                || before.settings.provider != after.settings.provider;
            *seen = is;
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
        let began = workspace
            .rows()
            .filter(|row| !self.hidden.contains(&row.id))
            .filter_map(|row| Some((self.location(row, cx), self.seen.get(&row.id)?.began?)));
        self.order = Order {
            came: groups::came(began, &self.by.drafts, &self.icons),
            ..Order::new(&settings.sidebar_order)
        };
        let views = fleet.computer_views();
        let mut listed: Vec<&Row> = workspace
            .rows()
            .filter(|row| !self.compared.is_later_run(&row.id) && !self.hidden.contains(&row.id))
            .filter(|row| {
                !row.archived || query.is_empty() || {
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
        // Those that lead a tab have a row of their own there, whoever started them.
        let pinned = settings.pins.iter().map(|pin| &pin.conversation_id);
        let leads = pinned.chain(&self.by.snoozed).map(|id| id.as_ref());
        let leads: HashSet<&str> = leads.collect();
        self.under = if self.by.nests {
            started::under(
                heads,
                &self.starters,
                |id| self.matched.contains(id),
                |id| leads.contains(id) || self.hidden.contains(id),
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
            snoozed: &self.by.snoozed,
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
        self.order.settle(&mut folders, |own| &own.0);
        self.folders = folders.into_iter().map(|own| own.1).collect();
        self.past = lines::whole(&self.groups.history, &self.order);
    }

    /// Where the lists show a chat: a comparison's row stands in the folder it was made in.
    pub fn location(&self, row: &Row, cx: &App) -> Option<Location> {
        let workspace = cx.model().workspace.read(cx);
        let fleet = &workspace.settings().fleet;
        let compared = self.compared.of(&row.id);
        let made = compared.and_then(|comparison| comparison.location.clone());
        made.or_else(|| row.listed_at(fleet, workspace.installation()))
    }

    /// The chats that wait atop Active for the user to open, snooze again or go on with.
    fn cards(&mut self, snoozed: &[(SharedString, Standing)], now: Millis, cx: &App) {
        let workspace = cx.model().workspace.read(cx);
        let waits = |id: &SharedString| {
            let mut waits = snoozed.iter().filter(|own| own.1 == Standing::Snoozed);
            waits.any(|own| own.0 == *id)
        };
        let mut reset: Vec<(Millis, &Row)> = workspace
            .rows()
            .filter(|row| row.archived)
            .filter_map(|row| Some((limits::held_until(row)?, row)))
            .filter(|(_, row)| !self.hidden.contains(&row.id))
            .filter(|(at, _)| *at <= now)
            .filter(|(_, row)| !waits(&row.id))
            .collect();
        reset.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let due = snoozed.iter().filter(|own| own.1 == Standing::Due);
        let due = due.filter_map(|own| workspace.row(&own.0));
        // One whose limit reset waits with those instead.
        let due = due.filter(|due| !reset.iter().any(|(_, row)| row.id == due.id));
        let due = due.map(|row| (row, false));
        let backs = due.chain(reset.iter().map(|(_, row)| (*row, true)));
        let backs = backs.map(|(row, reset)| {
            let folder = groups::folder_id(self.location(row, cx).as_ref());
            (folder, (row.id.clone(), reset))
        });
        self.backs = groups::by_project(backs, &self.order).into();
    }

    /// The runs in progress and where their chats lie, and the workflows of the other mode.
    fn runs(&mut self, cx: &App) {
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
            .collect();
        atop.sort_by_key(|run| std::cmp::Reverse(run.began));
        self.runs = atop.into_iter().map(|run| run.id.clone()).collect();
        self.workflows = saved
            .into_iter()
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
}

/// Where the lists show a chat.
pub struct PlaceOf {
    pub scope: Scope,
    /// What its section and its folder there are folded by, and what the folder is known by itself.
    pub section: SharedString,
    pub folder: SharedString,
    pub of: SharedString,
    /// The chat under whose row it lies.
    pub host: Option<SharedString>,
    /// It stands under Snoozed instead of those.
    pub snoozed: bool,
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
        // One listed under another's row shows there.
        let host = self.under.hosts.get(&lead);
        let row = workspace.row(host.unwrap_or(&lead))?;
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
        let of = groups::folder_id(location.as_ref());
        Some(PlaceOf {
            scope,
            folder: folder_key(&section, &of),
            section,
            of,
            host: host.cloned(),
            snoozed: self.by.snoozed.contains(&row.id),
        })
    }
}
