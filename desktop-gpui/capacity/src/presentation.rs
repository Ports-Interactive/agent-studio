//! Draw-ready data for PC reservations. A projection is rebuilt only on
//! snapshot changes and task reveals, never once per rendered chat row.
use crate::{
    Active, Hold, HoldKind, Job, Kind, Mark, Names, Phase, Reservation, Scope, Snapshot, Turn,
    bytes, elapsed, plural,
};
use std::collections::{HashMap, HashSet};

#[derive(Default, Debug)]
pub struct Cards {
    pub hold: Option<Hold>,
    pub active: Vec<Active>,
    pub marks: Vec<Mark>,
    pub unread: Option<String>,
}
#[derive(Default, Debug)]
pub struct Projection {
    pub chats: HashMap<String, Cards>,
    pub title: String,
    pub busy: bool,
    pub measuring: bool,
}
impl Projection {
    pub fn new(s: &Snapshot, names: &Names) -> Self {
        let chats = s
            .targets()
            .into_iter()
            .map(|id| {
                let marks = s.marks(&[id], names);
                let cards = Cards {
                    hold: s.hold(id, names),
                    active: s.active(id),
                    marks,
                    unread: s.unread(id, names),
                };
                (id.into(), cards)
            })
            .collect();
        Self {
            chats,
            title: s.title(names),
            busy: s.busy(),
            measuring: s
                .reservations
                .first()
                .is_some_and(|r| r.phase == Phase::Open),
        }
    }
}
impl Snapshot {
    pub fn targets(&self) -> HashSet<&str> {
        self.reservations
            .iter()
            .map(|r| r.conversation_id.as_str())
            .chain(self.turns.iter().map(|t| t.conversation_id.as_str()))
            .chain(self.slots.iter().map(|s| s.conversation_id.as_str()))
            .chain(self.works.iter().map(|w| w.conversation_id.as_str()))
            .chain(self.waiting.iter().map(String::as_str))
            .chain(
                self.trains
                    .iter()
                    .flat_map(|t| t.cars.iter().map(|c| c.conversation_id.as_str())),
            )
            .chain(self.messages.iter().map(|m| m.to.as_str()))
            .collect()
    }
    pub fn participants(&self) -> HashSet<&str> {
        let mut ids = self.targets();
        ids.extend(
            self.reservations
                .iter()
                .flat_map(|r| r.waiting_for.iter().map(|b| b.conversation_id.as_str())),
        );
        ids.extend(self.messages.iter().map(|m| m.from.as_str()));
        ids.extend(self.waits.iter().map(|w| w.conversation_id.as_str()));
        ids.extend(self.grants.iter().map(|g| g.conversation_id.as_str()));
        ids.extend(self.builds.iter().flat_map(|b| {
            b.running
                .iter()
                .filter_map(|r| r.conversation_id.as_deref())
        }));
        ids
    }
}
impl Reservation {
    pub fn phase_text(&self) -> &'static str {
        match self.phase {
            Phase::Open => "Measuring",
            Phase::Draining => "Waiting to start",
            Phase::Lull => "Waiting for a lull",
            Phase::Queued => "In line",
        }
    }
    pub fn state_text(&self, time: impl Fn(u64) -> String) -> String {
        let held = if self.scope == Scope::Gpu {
            "Other chats' games, editors and browser tests wait"
        } else {
            "Other chats' new commands and tool calls wait"
        };
        match self.phase {
            Phase::Open => {
                let eta = self
                    .minutes
                    .filter(|m| *m != 0.)
                    .map(|m| format!(", in about {} min", m.round()))
                    .unwrap_or_default();
                format!("{held} until it releases the computer{eta}.")
            }
            Phase::Draining => format!("{held}. It measures once the work below ends."),
            _ => format!(
                "Other chats work on until none runs heavy work{}.",
                self.holds_at
                    .map(|at| format!(", or until {}", time(at)))
                    .unwrap_or_default()
            ),
        }
    }
}
impl Hold {
    pub fn measured(&self, now: u64, time: impl Fn(u64) -> String) -> Option<String> {
        let m = self.measure.as_ref()?;
        let until = m.holds_at.map(time);
        match (m.phase, self.kind) {
            (Phase::Open, _) => {
                let age = m
                    .opened_at
                    .map(|t| elapsed(now.saturating_sub(t)))
                    .unwrap_or_default();
                let eta = m
                    .minutes
                    .filter(|m| *m != 0.)
                    .map(|v| format!(" of about {} min", v.round()))
                    .unwrap_or_default();
                Some(format!("Measuring for {age}{eta}"))
            }
            (Phase::Lull, HoldKind::Window) => Some(format!(
                "Other chats work on until then{}",
                until.map(|t| format!(", or until {t}")).unwrap_or_default()
            )),
            (_, HoldKind::Window) => Some(
                if m.scope == Scope::Gpu {
                    "Other chats' games, editors and browser tests wait until it has measured"
                } else {
                    "Other chats' new work waits until it has measured"
                }
                .into(),
            ),
            (Phase::Lull, _) => Some(format!(
                "Not measuring yet: it waits for a lull{}",
                until
                    .map(|t| format!(", until {t} at most"))
                    .unwrap_or_default()
            )),
            _ if self.work.is_empty() => Some("Not measuring yet".into()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub mark: Option<Kind>,
    pub chat: Option<String>,
    pub label: Option<String>,
    pub since: Option<u64>,
    pub note: Option<String>,
}
impl Row {
    fn wait(chat: &str, label: Option<String>, since: Option<u64>, note: Option<String>) -> Self {
        Self {
            mark: None,
            chat: Some(chat.into()),
            label,
            since,
            note,
        }
    }
}
#[derive(Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub since: Option<u64>,
    pub rows: Vec<Row>,
}
#[derive(Debug, PartialEq)]
pub enum Source {
    Computer(Reservation),
    Builds,
    Turn(Option<Turn>),
    Train,
}
#[derive(Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub summary: Option<String>,
    pub source: Source,
    pub status: Option<String>,
    pub groups: Vec<Group>,
}
impl Section {
    fn new(title: impl Into<String>, source: Source) -> Self {
        Self {
            title: title.into(),
            source,
            groups: vec![],
            summary: None,
            status: None,
        }
    }
    fn group(&mut self, label: &str, since: Option<u64>, rows: impl Iterator<Item = Row>) {
        let rows: Vec<_> = rows.collect();
        if !rows.is_empty() {
            let name = if since.is_some() || label == "Its measurement waits for" {
                label.into()
            } else {
                format!("{label} · {}", rows.len())
            };
            self.groups.push(Group { name, since, rows });
        }
    }
}
pub fn turn_name(landing: bool, name: &str) -> String {
    if landing && let Some(repo) = name.strip_prefix("the landing of ") {
        return format!("Landing of {repo}");
    }
    name.into()
}
impl Snapshot {
    pub fn sections(&self, time: impl Fn(u64) -> String) -> Vec<Section> {
        let mut sections = Vec::new();
        if let Some((r, queue)) = self.reservations.split_first() {
            let mut section = Section::new("The computer", Source::Computer(r.clone()));
            section.status = Some(r.state_text(time));
            if r.phase != Phase::Open {
                section.group(
                    "Its measurement waits for",
                    None,
                    r.waiting_for.iter().map(|b| {
                        let hand = b.hand_over == Some(true);
                        Row {
                            mark: Some(Kind::Measuring),
                            chat: Some(b.conversation_id.clone()),
                            label: (!hand).then(|| b.label.clone()),
                            since: b.since,
                            note: hand.then(|| "Asked to hand over what it holds".into()),
                        }
                    }),
                );
            }
            if self.waits.is_empty() {
                section.group(
                    "Waiting for it",
                    None,
                    self.waiting
                        .iter()
                        .map(|id| Row::wait(id, None, None, None)),
                );
            } else {
                section.group(
                    "Waiting for it",
                    None,
                    self.waits.iter().map(|w| {
                        Row::wait(&w.conversation_id, w.label.clone(), Some(w.since), None)
                    }),
                );
            }
            section.group(
                "Next to reserve it",
                None,
                queue.iter().map(|r| {
                    Row::wait(
                        &r.conversation_id,
                        Some(r.purpose.clone()),
                        Some(r.asked_at),
                        None,
                    )
                }),
            );
            sections.push(section);
        }
        let mut builds = Section::new("Builds and runs", Source::Builds);
        let at_once = self.builds.as_ref().map(|b| b.slots).or(self.build_slots);
        if let Some(slots) = at_once.filter(|n| *n > 0) {
            let free = self
                .builds
                .as_ref()
                .and_then(|b| b.available)
                .map(|n| format!(" · {} free", bytes(n)))
                .unwrap_or_default();
            builds.summary = Some(format!(
                "{} at once{free}",
                plural(slots, "build", "builds")
            ));
        }
        let running = self.works.iter().map(|w| Row {
            mark: Some(w.kind()),
            chat: Some(w.conversation_id.clone()),
            label: (!matches!(Job::parse(&w.conversation_id), Some(Job::Train(_))))
                .then(|| w.label.clone()),
            since: Some(w.since),
            note: w.bytes.filter(|n| *n > 0).map(bytes),
        });
        let other = self
            .builds
            .iter()
            .flat_map(|b| &b.running)
            .filter(|r| {
                r.conversation_id
                    .as_ref()
                    .is_none_or(|id| !self.works.iter().any(|w| &w.conversation_id == id))
            })
            .map(|b| Row {
                mark: Some(Kind::Build),
                chat: b.conversation_id.clone(),
                label: Some(b.label.clone()),
                since: None,
                note: None,
            });
        builds.group("Running", None, running.chain(other));
        builds.group(
            "Waiting",
            None,
            self.slots.iter().enumerate().map(|(i, s)| {
                Row::wait(
                    &s.conversation_id,
                    Some(s.label.clone()),
                    Some(s.since),
                    if s.granted == Some(true) {
                        Some("Room kept for it".into())
                    } else {
                        self.slot_reason(i)
                    },
                )
            }),
        );
        if !builds.groups.is_empty() {
            sections.push(builds)
        }
        for group in self.turn_groups() {
            let first = group[0];
            let holder = group
                .iter()
                .find(|t| t.granted_at.is_some())
                .copied()
                .cloned();
            let mut section =
                Section::new(turn_name(first.landing, &first.name), Source::Turn(holder));
            section.group(
                "Waiting for it",
                None,
                group.iter().filter(|t| t.granted_at.is_none()).map(|t| {
                    Row::wait(
                        &t.conversation_id,
                        Some(t.purpose.clone()),
                        Some(t.asked_at),
                        None,
                    )
                }),
            );
            sections.push(section);
        }
        for train in &self.trains {
            let mut section = Section::new("Merge train", Source::Train);
            section.summary = Some(train.repository.clone());
            let riding = train.cars.iter().filter(|c| c.riding == Some(true)).count();
            section.status = Some(if train.started_at.is_some() {
                format!(
                    "Landing {}: one merge, one pipeline, one push.",
                    plural(riding, "branch", "branches")
                )
            } else {
                "The next train waits for the landing turn and a build slot.".into()
            });
            for on in [true, false] {
                section.group(
                    if on {
                        "On the train"
                    } else {
                        "Waiting for the next"
                    },
                    if on { train.started_at } else { None },
                    train
                        .cars
                        .iter()
                        .filter(|c| c.riding.unwrap_or(false) == on)
                        .map(|c| Row {
                            mark: on.then_some(Kind::Train),
                            chat: Some(c.conversation_id.clone()),
                            label: Some(format!("`{}` {}", c.branch, c.purpose)),
                            since: (!on).then_some(c.queued_at),
                            note: None,
                        }),
                );
            }
            sections.push(section)
        }
        sections
    }
}
impl crate::Record {
    pub fn key(&self) -> String {
        format!("{}:{}", self.asked_at, self.id)
    }
    pub fn spent(&self) -> u64 {
        self.waited()
            .saturating_add(self.window_ms.unwrap_or_default())
    }
}
impl crate::History {
    pub fn participants(&self) -> HashSet<&str> {
        let mut ids = HashSet::new();
        for t in &self.turns {
            ids.insert(t.conversation_id.as_str());
        }
        for r in &self.reservations {
            ids.insert(r.conversation_id.as_str());
            ids.extend(
                r.blockers
                    .iter()
                    .chain(&r.others)
                    .chain(&r.idle)
                    .chain(&r.held.causes)
                    .map(|t| t.conversation_id.as_str()),
            );
            ids.extend(r.asks.iter().map(|a| a.conversation_id.as_str()));
            ids.extend(
                r.stopped
                    .iter()
                    .flat_map(|a| [a.conversation_id.as_str(), a.by.as_str()]),
            );
            ids.extend(r.frozen.iter().map(|a| a.conversation_id.as_str()));
            for beside in &r.ran_beside {
                match beside {
                    crate::Beside::Work(t) => {
                        ids.insert(t.conversation_id.as_str());
                    }
                    crate::Beside::Program {
                        owner: crate::Owner::Chat { chat },
                        ..
                    } => {
                        ids.insert(chat.as_str());
                    }
                    _ => {}
                }
            }
            for p in r.machine.iter().flat_map(|m| &m.programs) {
                if let crate::Owner::Chat { chat } = &p.owner {
                    ids.insert(chat.as_str());
                }
            }
        }
        ids
    }
}
