use super::*;
use domain::{Location, OrderIndex, OrderSpace, Timeline};
use movement::folder_id;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Header {
    Pinned,
    Computer,
    Session,
    Folder,
}
pub(super) enum Entry {
    Group {
        kind: Header,
        key: String,
        name: String,
        place: Option<Box<Location>>,
        source: String,
        scope: String,
    },
    Conversation {
        id: String,
        scope: String,
        pinned: Option<String>,
    },
    Scratch(String),
    Heading(&'static str),
    Workflow(String),
    Reminder {
        id: String,
        reset: bool,
    },
}
impl Entry {
    pub(super) fn id(&self) -> &str {
        match self {
            Self::Group { key, .. } => key,
            Self::Heading(title) => title,
            Self::Conversation { id, .. }
            | Self::Scratch(id)
            | Self::Workflow(id)
            | Self::Reminder { id, .. } => id,
        }
    }
    pub(super) fn movement(&self) -> Option<(OrderSpace, &str, &str)> {
        match self {
            Self::Group {
                kind: Header::Computer,
                source,
                scope,
                ..
            } => Some((OrderSpace::Computers, scope, source)),
            Self::Group {
                kind: Header::Folder,
                source,
                scope,
                ..
            } => Some((OrderSpace::Folders, scope, source)),
            Self::Conversation { id, scope, pinned } => Some((
                if pinned.is_some() {
                    OrderSpace::Pinned
                } else {
                    OrderSpace::Chats
                },
                scope,
                id,
            )),
            _ => None,
        }
    }
}

pub(super) struct Navigation {
    pub(super) rows: Vec<Entry>,
    pub(super) count: [usize; 2],
    pub(super) geometry: RefCell<Option<Rc<geometry::Layout>>>,
    stamp: (u64, u64, bool),
    pub(super) expires: u64,
}
#[derive(Default)]
pub(in crate::workspace) struct Index(RefCell<Option<Rc<Navigation>>>);
impl Index {
    pub(super) fn current_label(&self, i: usize) -> Option<String> {
        let current = self.0.borrow();
        let Entry::Group { name, .. } = current.as_ref()?.rows.get(i)? else {
            return None;
        };
        Some(name.clone())
    }
    pub(in crate::workspace) fn clear(&self) {
        self.0.replace(None);
    }
}

#[derive(Default)]
struct Bucket {
    key: String,
    name: String,
    time: u64,
    computer: Option<Location>,
    folders: Vec<Folder>,
    index: HashMap<String, usize>,
}
struct Folder {
    key: String,
    machine: String,
    title: String,
    place: Option<Location>,
    chats: Vec<String>,
    drafts: Vec<String>,
}
impl Bucket {
    fn insert(&mut self, place: Option<Location>, machine: String, id: &str, draft: bool) {
        let key = folder_id(place.as_ref());
        let ix = *self.index.entry(key.clone()).or_insert_with(|| {
            let i = self.folders.len();
            self.folders.push(Folder {
                key,
                title: folder_name(place.as_ref()),
                place,
                machine,
                drafts: vec![],
                chats: vec![],
            });
            i
        });
        let folder = &mut self.folders[ix];
        if draft {
            folder.drafts.push(id.into())
        } else {
            folder.chats.push(id.into())
        }
    }
}
fn folder_name(location: Option<&Location>) -> String {
    let Some(path) = location
        .map(|l| l.path.as_str())
        .filter(|path| !path.is_empty())
    else {
        return "Standalone".into();
    };
    path.rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_string()
}

impl Workspace {
    fn machine<'a>(&'a self, place: Option<&'a Location>) -> (&'a str, &'a str) {
        let fleet = &self.store.meta.fleet;
        if let Some(l) = place
            && let Some(exe) = fleet
                .environment(l.target())
                .filter(|e| e.computer_id == l.computer_id)
            && exe.platform == "wsl"
            && exe.get("discoveredOn").as_str().is_some()
        {
            return (&exe.id, &exe.name);
        }
        let id = place.map_or("unassigned", |l| l.computer_id.as_str());
        let name = fleet
            .computers
            .iter()
            .find(|c| c.id == id)
            .map_or("Unavailable computer", |c| c.name.as_str());
        (id, name)
    }

    fn reminders(
        &self,
        rows: &mut Vec<Entry>,
        latest: u64,
        now: u64,
        expires: &mut u64,
        matched: &HashSet<&str>,
        cx: &App,
    ) {
        let listed = |id: &str| {
            self.repos.index.listed(id)
                && !self.owned_by_flow(id, cx)
                && (self.query.is_empty() || matched.contains(id))
        };
        let mut limits = Vec::new();
        for chat in self.planned_chats() {
            if chat.archived()
                && listed(&chat.id)
                && self.store.snooze(&chat.id, latest) != Some(domain::Snooze::Waiting)
                && let Some(at) = studio_usage::held_until(chat).and_then(domain::timestamp)
            {
                if at <= now {
                    limits.push((at, chat.id.as_str()))
                } else {
                    *expires = (*expires).min(at)
                }
            }
        }
        let reset = limits.iter().map(|(_, id)| *id).collect::<HashSet<_>>();
        let mut first = true;
        for id in self.store.due_snoozes(latest) {
            if listed(id) && !reset.contains(id) {
                if first {
                    rows.push(Entry::Heading("Snoozed"));
                    first = false;
                }
                rows.push(Entry::Reminder {
                    id: id.to_owned(),
                    reset: false,
                });
            }
        }
        if !limits.is_empty() {
            rows.push(Entry::Heading("Limit reset"));
            limits.sort_unstable_by(|a, b| b.cmp(a));
            rows.extend(limits.into_iter().map(|(_, id)| Entry::Reminder {
                id: id.to_owned(),
                reset: true,
            }));
        }
        if let Some(view) = self.workflow_view() {
            let mut runs = view
                .read(cx)
                .active_runs()
                .filter(|run| {
                    self.query.is_empty() || run.title.to_lowercase().contains(&self.query)
                })
                .peekable();
            if runs.peek().is_some() {
                rows.push(Entry::Heading("Workflows"));
                rows.extend(runs.map(|run| Entry::Workflow(run.id.clone())));
            }
        }
    }

    pub(super) fn navigation_rows(&self, history: bool, cx: &App) -> Rc<Navigation> {
        let drafts = if history {
            0
        } else if self.query.is_empty() {
            self.drafts.navigation_revision()
        } else {
            self.drafts.revision()
        };
        let stamp = (self.store.navigation_revision(), drafts, history);
        let now = millis();
        if let Some(v) = self.nav_index.0.borrow().as_ref()
            && v.stamp == stamp
            && now < v.expires
        {
            return v.clone();
        }
        let search = !self.query.is_empty();
        let meta = &self.store.meta;
        let fleet = &meta.fleet;
        let timeline = Timeline::new(meta);
        let sessions = meta
            .list("appSessions")
            .iter()
            .filter_map(|v| Some((v["id"].as_str()?, v["environmentId"].as_str()?)))
            .collect::<HashMap<_, _>>();
        let multi = sessions.values().collect::<HashSet<_>>().len() > 1;
        let mut output = Navigation {
            rows: vec![],
            count: [0, 0],
            geometry: Default::default(),
            stamp,
            expires: self.calendar.next_day(now).unwrap_or(u64::MAX),
        };
        let rows = &mut output.rows;

        let matched = self
            .search_results
            .iter()
            .map(|id| self.repos.index.lead(id))
            .collect::<HashSet<_>>();
        if !history {
            self.reminders(
                rows,
                timeline.latest(),
                now,
                &mut output.expires,
                &matched,
                cx,
            )
        }
        let visible = |key: &str| search || !self.closed_groups.contains(key);
        let mut chats = Vec::new();
        for c in self
            .store
            .chats()
            .filter(|c| self.repos.index.listed(&c.id) && !self.owned_by_flow(&c.id, cx))
        {
            if search && !matched.contains(c.id.as_str()) {
                continue;
            }
            output.count[usize::from(c.archived())] += 1;
            if history == c.archived() {
                chats.push(c)
            }
        }
        chats.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        let marks = meta
            .list("pins")
            .iter()
            .filter_map(|record| Some((record["conversationId"].as_str()?, record["at"].as_str()?)))
            .collect::<HashMap<_, _>>();
        let mut pinned = Vec::new();
        let mut sections = Vec::<Bucket>::new();
        let mut indices = HashMap::new();
        let mut insert = |id: &str, location: Option<Location>, used: Option<u64>| {
            let (computer, name) = self.machine(location.as_ref());
            let computer_id = computer.to_owned();
            let machine = name.to_owned();
            let session = used.and_then(|ms| timeline.at(ms));
            let key = if !history {
                computer_id
            } else if let Some(session) = session {
                session.id.to_string()
            } else {
                used.filter(|&ms| ms != 0)
                    .and_then(|ms| self.calendar.local(ms))
                    .map(|d| format!("day:{}", d.date()))
                    .unwrap_or_else(|| "earlier".into())
            };
            let index = *indices.entry(key.clone()).or_insert_with(|| {
                let i = sections.len();
                let mut bucket = Bucket {
                    key,
                    ..Default::default()
                };
                if !history {
                    bucket.name = machine.clone();
                    bucket.computer = location.as_ref().map(|l| Location {
                        computer_id: l.computer_id.clone(),
                        environment_id: l.target().to_owned(),
                        ..Default::default()
                    });
                } else {
                    bucket.time = session.map(|s| s.start).or(used).unwrap_or_default();
                    bucket.name = if bucket.time == 0 {
                        "Earlier".to_string()
                    } else {
                        self.calendar
                            .session_title(bucket.time, now, session.is_some())
                    };
                    if multi
                        && let Some(e) = session
                            .and_then(|s| sessions.get(s.id))
                            .and_then(|id| fleet.environment(id))
                    {
                        let place = Location {
                            environment_id: e.id.clone(),
                            computer_id: e.computer_id.clone(),
                            ..Default::default()
                        };
                        bucket
                            .name
                            .push_str(&format!(" · {}", self.machine(Some(&place)).1));
                    }
                }
                sections.push(bucket);
                i
            });
            sections[index].insert(location, machine, id, used.is_none())
        };
        for chat in chats {
            let location = self.chat_place(chat);
            if let Some(at) = marks.get(chat.id.as_str()) {
                pinned.push((&chat.id, *at, folder_name(location.as_ref())));
            } else {
                insert(&chat.id, location, Some(chat.last_used()))
            }
        }
        if !history {
            let mut drafts = self
                .unsent_scratches()
                .filter(|d| {
                    d.scratch.as_ref().is_some_and(|s| {
                        if s.extra.contains_key("workflow") {
                            return false;
                        }
                        if !search {
                            return true;
                        }
                        let path = s.location.as_ref().map(|l| l.path.as_str()).unwrap_or("");
                        let computer = self
                            .store
                            .meta
                            .fleet
                            .computers
                            .iter()
                            .find(|c| c.id == s.computer_id)
                            .map_or("", |c| c.name.as_str());
                        [self.scratch_title(d).as_str(), path, computer]
                            .join(" ")
                            .to_lowercase()
                            .contains(&self.query)
                    })
                })
                .collect::<Vec<_>>();
            // A HashMap can rebucket on an unrelated draft insertion.
            // Preserve a stable order even for simultaneous creation times.
            drafts.sort_by(|a, b| {
                let time = |d: &domain::Draft| d.scratch.as_ref().map_or(0, |s| s.created_at);
                time(b).cmp(&time(a)).then_with(|| a.id().cmp(b.id()))
            });
            for d in drafts {
                let Some(s) = d.scratch.as_ref() else {
                    continue;
                };
                let place = s.location.clone().or_else(|| {
                    fleet
                        .environments
                        .iter()
                        .find(|e| e.computer_id == s.computer_id)
                        .map(|e| Location {
                            computer_id: e.computer_id.clone(),
                            environment_id: e.id.clone(),
                            ..Default::default()
                        })
                });
                insert(d.id(), place, None);
            }
        }
        if !pinned.is_empty() {
            pinned.sort_by(|a, b| b.1.cmp(a.1));
            OrderIndex::new(meta, OrderSpace::Pinned).arrange(&mut pinned, |p| p.0, |_| false);
            let key = format!("pinned-{history}");
            rows.push(Entry::Group {
                kind: Header::Pinned,
                key: key.clone(),
                name: "Pinned".into(),
                place: None,
                source: String::new(),
                scope: String::new(),
            });
            if visible(&key) {
                rows.extend(
                    pinned
                        .into_iter()
                        .map(|(id, _, folder)| Entry::Conversation {
                            id: id.clone(),
                            scope: key.clone(),
                            pinned: Some(folder),
                        }),
                );
            }
        }
        if history {
            sections.sort_by_key(|b| std::cmp::Reverse(b.time))
        } else {
            OrderIndex::new(meta, OrderSpace::Computers).arrange(
                &mut sections,
                |b| &b.key,
                |b| b.folders.iter().all(|f| f.chats.is_empty()),
            )
        }
        let folders = OrderIndex::new(meta, OrderSpace::Folders);
        let order = OrderIndex::new(meta, OrderSpace::Chats);
        for mut section in sections {
            let scope = format!("section-{}", section.key);
            rows.push(Entry::Group {
                kind: if history {
                    Header::Session
                } else {
                    Header::Computer
                },
                key: scope.clone(),
                name: section.name,
                place: section.computer.map(Box::new),
                source: section.key,
                scope: String::new(),
            });
            if !visible(&scope) {
                continue;
            }
            let several = history
                && section
                    .folders
                    .iter()
                    .map(|f| self.machine(f.place.as_ref()).0)
                    .collect::<HashSet<_>>()
                    .len()
                    > 1;
            folders.arrange(
                &mut section.folders,
                |f| &f.key,
                |f| !history && f.chats.is_empty(),
            );
            for mut folder in section.folders {
                let key = format!("{}-{}", scope, folder.key);
                if several {
                    folder.title.push_str(&format!(" · {}", folder.machine))
                }
                rows.push(Entry::Group {
                    kind: Header::Folder,
                    key: key.clone(),
                    source: folder.key,
                    scope: scope.clone(),
                    name: folder.title,
                    place: folder.place.map(Box::new),
                });
                if !visible(&key) {
                    continue;
                }
                rows.extend(folder.drafts.into_iter().map(Entry::Scratch));
                order.arrange(&mut folder.chats, String::as_str, |_| false);
                rows.extend(folder.chats.into_iter().map(|id| Entry::Conversation {
                    id,
                    scope: key.clone(),
                    pinned: None,
                }));
            }
        }
        let result = Rc::new(output);
        self.nav_index.0.replace(Some(result.clone()));
        result
    }
}
