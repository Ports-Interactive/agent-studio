use crate::{
    Fact, HoldKind, Names, Phase, Run, Scope, Snapshot, Task, Turn, Weight, bytes, elapsed,
    short_label,
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Measuring,
    Build,
    Tests,
    Game,
    Train,
    Turn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkKind {
    Reserving,
    Waiting,
    Build,
    Tests,
    Game,
    Train,
    Turn,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Active {
    pub id: String,
    pub kind: Kind,
    pub heading: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    pub tasks: Vec<Task>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
    pub facts: Vec<Fact>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub kind: MarkKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measuring: Option<bool>,
    pub title: String,
}

/// Other sidebar states compete for one activity glyph. The envelope,
/// plan count, answer marker and timer have their own positions.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct RowState {
    pub asking: bool,
    pub compacting: bool,
    pub snoozed: bool,
    pub limited: bool,
    pub monitored: bool,
    pub resting: bool,
}
impl RowState {
    pub fn broker_mark(self, marks: &[Mark]) -> Option<&Mark> {
        if self.asking || self.compacting || self.snoozed || self.limited {
            return None;
        }
        if let Some(active) = marks.iter().find(|mark| match mark.kind {
            MarkKind::Reserving => mark.measuring == Some(true),
            MarkKind::Waiting | MarkKind::Turn => false,
            _ => true,
        }) {
            return Some(active);
        }
        let standing = marks.first()?;
        (!(self.monitored || self.resting && standing.kind == MarkKind::Turn)).then_some(standing)
    }
}

impl Task {
    pub fn kind(&self) -> Kind {
        match (self.weight, self.run) {
            (Weight::Run, Some(Run::Tests)) => Kind::Tests,
            (Weight::Run, _) => Kind::Game,
            _ => Kind::Build,
        }
    }
}
impl Snapshot {
    /// A measurement owns its subtasks. Other concurrent work is grouped by kind.
    pub fn active(&self, chat: &str) -> Vec<Active> {
        let mut active = vec![];
        let tasks = self.works.iter().filter(|t| t.conversation_id == chat);
        if let Some((first, queued)) = self
            .reservations
            .split_first()
            .filter(|(r, _)| r.conversation_id == chat && r.phase == Phase::Open)
        {
            let mut facts = vec![];
            if let Some(minutes) = first.minutes.filter(|v| *v != 0.) {
                facts.push(Fact::text(
                    "Takes about",
                    format!("{} min", minutes.round()),
                ))
            }
            if first.scope == Scope::Gpu {
                facts.push(Fact::text("Holds", "GPU work only"))
            }
            facts.extend(Fact::others("Waiting for it", chat, self.waiting.iter()));
            facts.extend(Fact::others(
                "In line after it",
                chat,
                queued.iter().map(|r| &r.conversation_id),
            ));
            active.push(Active {
                id: first.id.clone(),
                kind: Kind::Measuring,
                heading: "Measuring".into(),
                purpose: Some(first.purpose.clone()),
                since: first.opened_at.or(Some(first.asked_at)),
                tasks: tasks.cloned().collect(),
                turn: None,
                facts,
            });
        } else {
            for kind in [Kind::Build, Kind::Tests, Kind::Game] {
                let run: Vec<_> = tasks
                    .clone()
                    .filter(|t| t.kind() == kind)
                    .cloned()
                    .collect();
                if run.is_empty() {
                    continue;
                }
                let slotted = run.iter().any(|t| t.weight == Weight::Build);
                let (id, heading) = match kind {
                    Kind::Build if !slotted => ("build", "Building a few files"),
                    Kind::Build => ("build", "Building"),
                    Kind::Tests => ("tests", "Running tests"),
                    Kind::Game if run.iter().all(|t| t.run == Some(Run::Editor)) => {
                        ("game", "Running an editor")
                    }
                    Kind::Game => ("game", "Running a game"),
                    _ => continue,
                };
                let mut facts = vec![];
                let only = (run.len() == 1).then(|| &run[0]);
                if let Some(n) = only.and_then(|t| t.bytes) {
                    facts.push(Fact::text("Memory", format!("{} set aside", bytes(n))))
                }
                if let Some(slots) = self.build_slots.filter(|n| slotted && *n > 0) {
                    let building = self
                        .works
                        .iter()
                        .filter(|t| t.weight == Weight::Build)
                        .count()
                        + self.builds.as_ref().map_or(0, |b| {
                            b.running
                                .iter()
                                .filter(|r| {
                                    r.conversation_id.as_deref().unwrap_or_default().is_empty()
                                })
                                .count()
                        });
                    facts.push(Fact::text(
                        "Build slots",
                        format!("{} of {slots} in use", (building as u64).min(slots)),
                    ));
                }
                if let Some(waited) = only.and_then(|t| t.waited_ms) {
                    facts.push(Fact::text("Waited", elapsed(waited)))
                }
                facts.extend(Fact::others(
                    "Waiting for room",
                    chat,
                    self.slots
                        .iter()
                        .filter(|s| {
                            s.granted != Some(true)
                                && (slotted
                                    || matches!(
                                        s.why.as_deref(),
                                        Some("memory" | "compilers" | "room")
                                    ))
                        })
                        .map(|s| &s.conversation_id),
                ));
                active.push(Active {
                    id: id.into(),
                    kind,
                    heading: heading.into(),
                    purpose: None,
                    since: run.iter().map(|t| t.since).min(),
                    tasks: run,
                    turn: None,
                    facts,
                });
            }
        }
        for train in &self.trains {
            let Some(car) = train
                .cars
                .iter()
                .find(|c| c.riding == Some(true) && c.conversation_id == chat)
            else {
                continue;
            };
            let mut facts = vec![
                Fact::text("Branch", format!("`{}`", car.branch)),
                Fact::text("Lands on", &train.repository),
            ];
            if let Some(n) = self
                .works
                .iter()
                .find(|t| t.conversation_id == train.id)
                .and_then(|t| t.bytes)
            {
                facts.push(Fact::text("Memory", format!("{} set aside", bytes(n))));
            }
            for (label, riding) in [
                ("On the train with it", true),
                ("Waiting for the next", false),
            ] {
                facts.extend(Fact::others(
                    label,
                    chat,
                    train
                        .cars
                        .iter()
                        .filter(|c| c.riding.unwrap_or(false) == riding)
                        .map(|c| &c.conversation_id),
                ));
            }
            active.push(Active {
                id: train.id.clone(),
                kind: Kind::Train,
                heading: "Landing on the merge train".into(),
                purpose: Some(car.purpose.clone()),
                since: train.started_at.or(Some(car.queued_at)),
                tasks: vec![],
                turn: None,
                facts,
            });
        }
        for turn in self
            .turns
            .iter()
            .filter(|t| t.conversation_id == chat && t.granted_at.is_some())
        {
            let mut facts = vec![];
            if turn.landing {
                facts.push(Fact::turn(turn))
            }
            let key = turn.key();
            facts.extend(Fact::others(
                "Waiting for it",
                chat,
                self.turns
                    .iter()
                    .filter(|t| t.granted_at.is_none() && t.key() == key)
                    .map(|t| &t.conversation_id),
            ));
            active.push(Active {
                id: turn.id.clone(),
                kind: Kind::Turn,
                heading: format!("Holding {}", turn.name()),
                purpose: Some(turn.purpose.clone()),
                since: turn.granted_at,
                tasks: vec![],
                turn: Some(turn.clone()),
                facts,
            });
        }
        active
    }

    pub fn marks(&self, chats: &[&str], names: &Names) -> Vec<Mark> {
        let mut marks: Vec<Mark> = vec![];
        let mut add = |kind: MarkKind, title: String, measuring: Option<bool>| {
            if let Some(same) = marks.iter_mut().find(|m| m.kind == kind) {
                same.title.push_str(" · ");
                same.title.push_str(&title)
            } else {
                marks.push(Mark {
                    kind,
                    title,
                    measuring,
                })
            }
        };
        let (turns, mut running): (Vec<_>, Vec<_>) = chats
            .iter()
            .flat_map(|chat| self.active(chat))
            .partition(|a| a.kind == Kind::Turn);
        running.sort_by_key(|a| a.since.unwrap_or_default());
        for a in running {
            let kind = match a.kind {
                Kind::Measuring => {
                    add(
                        MarkKind::Reserving,
                        format!("Measuring: {}", a.purpose.unwrap_or_default()),
                        Some(true),
                    );
                    continue;
                }
                Kind::Build => MarkKind::Build,
                Kind::Tests => MarkKind::Tests,
                Kind::Game => MarkKind::Game,
                Kind::Train => MarkKind::Train,
                Kind::Turn => continue,
            };
            let mut what = a.purpose.unwrap_or_else(|| {
                let label = short_label(a.tasks.first().map_or("", |t| &t.label));
                let mut pieces = label.split('`');
                let first = pieces.next().unwrap_or_default().trim();
                if first.is_empty() {
                    pieces.next().unwrap_or_default().trim().into()
                } else {
                    first.into()
                }
            });
            if a.tasks.len() > 1 {
                if !what.is_empty() {
                    what.push_str(", ")
                }
                what.push_str(&format!("{} more", a.tasks.len() - 1))
            }
            add(
                kind,
                if what.is_empty() {
                    a.heading
                } else {
                    format!("{}: {what}", a.heading)
                },
                None,
            );
        }
        if let Some(first) = self
            .reservations
            .first()
            .filter(|r| r.phase != Phase::Open && chats.contains(&r.conversation_id.as_str()))
        {
            add(
                MarkKind::Reserving,
                format!("Reserving the computer: {}", first.purpose),
                None,
            );
        }
        for chat in chats {
            if let Some(hold) = self
                .hold(chat, names)
                .filter(|h| h.kind != HoldKind::Window)
            {
                add(
                    MarkKind::Waiting,
                    format!("{}: {}", hold.heading, hold.detail),
                    None,
                );
            }
        }
        for a in turns {
            if let Some(t) = a.turn {
                let note = if t.kept_until.is_some() {
                    ": its reply ended, and it waits a few minutes for the next"
                } else if t.stalled_at.is_some() {
                    ": the work it runs uses no CPU and may have stalled"
                } else {
                    ""
                };
                add(MarkKind::Turn, format!("{}{note}", a.heading), None);
            }
        }
        marks
    }
}
