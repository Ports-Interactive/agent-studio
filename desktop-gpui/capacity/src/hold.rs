use crate::{Names, Phase, Reservation, Scope, Slot, Snapshot, Turn, Weight, bytes, plural};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HoldKind {
    Computer,
    Window,
    Line,
    Slot,
    Room,
    Turn,
    Train,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chats: Vec<String>,
}

impl Fact {
    pub fn text(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: Some(value.into()),
            wide: None,
            chats: vec![],
        }
    }
    fn wide(label: &str, value: impl Into<String>) -> Self {
        Self {
            wide: Some(true),
            ..Self::text(label, value)
        }
    }
    pub(crate) fn others<'a>(
        label: &str,
        own: &str,
        all: impl Iterator<Item = &'a String>,
    ) -> Option<Self> {
        let mut seen = std::collections::HashSet::new();
        let chats: Vec<_> = all
            .filter(|id| id.as_str() != own && seen.insert(*id))
            .cloned()
            .collect();
        if chats.is_empty() {
            None
        } else {
            Some(Self {
                label: label.into(),
                value: None,
                wide: None,
                chats,
            })
        }
    }
    pub(crate) fn turn(t: &Turn) -> Self {
        if t.landing {
            Self::text(
                "Lands on",
                t.name.strip_prefix("the landing of ").unwrap_or(&t.name),
            )
        } else {
            Self::text("Name", &t.name)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hand_over: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Holder {
    pub conversation_id: String,
    pub does: String,
    pub purpose: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Measure {
    pub phase: Phase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holds_at: Option<u64>,
    pub scope: Scope,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hold {
    pub kind: HoldKind,
    pub heading: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Holder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measure: Option<Measure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<Turn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub work: Vec<Work>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_heading: Option<String>,
    pub facts: Vec<Fact>,
}

impl Hold {
    fn new(kind: HoldKind, heading: &str, detail: impl Into<String>, since: Option<u64>) -> Self {
        Self {
            kind,
            heading: heading.into(),
            detail: detail.into(),
            since,
            ready: None,
            holder: None,
            measure: None,
            turn: None,
            reason: None,
            work: vec![],
            work_heading: None,
            facts: vec![],
        }
    }
    fn work(&mut self, heading: &str, items: impl Iterator<Item = Work>) {
        self.work = items.collect();
        if !self.work.is_empty() {
            self.work_heading = Some(heading.into());
        }
    }
    fn window(&mut self, first: &Reservation) {
        self.measure = Some(Measure {
            phase: first.phase,
            opened_at: first.opened_at,
            minutes: first.minutes,
            holds_at: first.holds_at,
            scope: first.scope,
        });
        if first.phase != Phase::Open {
            self.work(
                "Its measurement waits for",
                first.waiting_for.iter().map(|b| Work {
                    conversation_id: Some(b.conversation_id.clone()),
                    label: b.label.clone(),
                    since: b.since,
                    hand_over: b.hand_over.filter(|v| *v),
                    bytes: None,
                }),
            );
        }
        if self.kind != HoldKind::Window {
            self.holder = Some(Holder {
                conversation_id: first.conversation_id.clone(),
                does: if first.scope == Scope::Gpu {
                    "reserved the GPU to measure"
                } else {
                    "reserved the computer to measure"
                }
                .into(),
                purpose: first.purpose.clone(),
                since: first.opened_at.or(Some(first.asked_at)),
            });
        }
    }
}

impl Snapshot {
    pub fn slot_reason(&self, index: usize) -> Option<String> {
        let slot = self.slots.get(index)?;
        if slot.granted == Some(true) {
            return None;
        }
        let need = || slot.need.map(bytes).unwrap_or_else(|| "more".into());
        match slot.why.as_deref()?{
            "line"=>{
                let count=self.slots[..index].iter().filter(|s|s.weight==Weight::Build && s.granted!=Some(true)).count();
                Some(format!("{} ahead of it",plural(count.max(1),"build waits","builds wait")))
            }
            "slots"=>Some(match self.builds.as_ref().map(|b|b.slots){
                None=>"Every build slot is taken".into(),
                Some(1)=>"One build runs at a time here".into(),
                Some(n)=>format!("All {n} build slots are taken"),
            }),
            "memory"=>Some(format!("A build beside others needs {} of free memory",need())),
            "ramp"=>Some("The last build started is still taking its memory".into()),
            "compilers"=>Some("It waits a few minutes for memory for two compilers, then starts with what there is".into()),
            "room"=>Some(format!("It needs {} of free memory to start",need())),
            _=>None,
        }
    }

    pub fn hold(&self, chat: &str, names: &Names) -> Option<Hold> {
        if let Some(h) = self.measure_hold(chat, names) {
            return Some(h);
        }
        if let Some((index, slot)) = self
            .slots
            .iter()
            .enumerate()
            .find(|(_, s)| s.conversation_id == chat)
        {
            return Some(self.slot_hold(index, slot));
        }
        if let Some((index, t)) = self
            .turns
            .iter()
            .enumerate()
            .find(|(_, t)| t.conversation_id == chat && t.granted_at.is_none())
        {
            let key = t.key();
            let holder = self
                .turns
                .iter()
                .find(|other| other.granted_at.is_some() && other.key() == key);
            let ahead = self.turns[..index]
                .iter()
                .filter(|other| other.granted_at.is_none() && other.key() == key)
                .count();
            let detail = holder.map_or_else(
                || t.name().into(),
                |other| {
                    format!(
                        "{} holds {}: {}",
                        names.title(&other.conversation_id),
                        t.name(),
                        other.purpose
                    )
                },
            );
            let mut h = Hold::new(
                HoldKind::Turn,
                "Waiting for its turn",
                detail,
                Some(t.asked_at),
            );
            h.holder = holder.map(|other| Holder {
                conversation_id: other.conversation_id.clone(),
                does: format!("holds {}", t.name()),
                purpose: other.purpose.clone(),
                since: other.granted_at,
            });
            h.turn = holder.cloned();
            h.facts.push(Fact::turn(t));
            h.facts.push(Fact::text(
                "Place",
                if ahead == 0 {
                    "Next".into()
                } else {
                    format!("{ahead} ahead")
                },
            ));
            if !t.purpose.is_empty() {
                h.facts.push(Fact::wide("For", &t.purpose))
            }
            return Some(h);
        }
        for train in &self.trains {
            let Some((ahead, car)) = train
                .cars
                .iter()
                .filter(|c| c.riding != Some(true))
                .enumerate()
                .find(|(_, c)| c.conversation_id == chat)
            else {
                continue;
            };
            let place = if ahead > 0 {
                format!("{ahead} ahead in line")
            } else if train.started_at.is_some() {
                "Next, after the train running now".into()
            } else {
                "Next".into()
            };
            let mut h = Hold::new(
                HoldKind::Train,
                "Waiting for the merge train",
                format!("{place} · {} · {}", car.branch, train.repository),
                Some(car.queued_at),
            );
            h.reason = Some(
                if train.started_at.is_some() {
                    "A train is landing other branches now"
                } else {
                    "The train waits for the landing turn and a build slot"
                }
                .into(),
            );
            h.work(
                "On the train now",
                train
                    .cars
                    .iter()
                    .filter(|c| c.riding == Some(true))
                    .map(|c| Work {
                        conversation_id: Some(c.conversation_id.clone()),
                        label: format!("`{}` · {}", c.branch, c.purpose),
                        since: train.started_at,
                        hand_over: None,
                        bytes: None,
                    }),
            );
            h.facts = vec![
                Fact::text("Branch", format!("`{}`", car.branch)),
                Fact::text("Repository", &train.repository),
                Fact::text("Place", place),
            ];
            return Some(h);
        }
        None
    }

    fn measure_hold(&self, chat: &str, names: &Names) -> Option<Hold> {
        let (first, queued) = self.reservations.split_first()?;
        let mut h = if first.conversation_id == chat && first.phase != Phase::Open {
            let mut h = Hold::new(
                HoldKind::Window,
                if first.phase == Phase::Lull {
                    "Waiting for a lull to measure"
                } else {
                    "Waiting for other chats to finish"
                },
                &first.purpose,
                Some(first.asked_at),
            );
            h.facts.push(Fact::wide("To measure", &first.purpose));
            if first.scope == Scope::Gpu {
                h.facts.push(Fact::text("Holds", "GPU work only"));
            }
            if first.held > 0 {
                h.facts
                    .push(Fact::text("Chats waiting", first.held.to_string()));
            }
            h
        } else if let Some((pos, mine)) = queued
            .iter()
            .enumerate()
            .find(|(_, r)| r.conversation_id == chat)
        {
            let place = if pos == 0 {
                "Next".into()
            } else {
                format!("{} ahead", pos + 1)
            };
            let mut h = Hold::new(
                HoldKind::Line,
                "In line to reserve the computer",
                format!(
                    "{place}, behind {}: {}",
                    names.title(&first.conversation_id),
                    first.purpose
                ),
                Some(mine.asked_at),
            );
            h.facts.push(Fact::text("Place", place));
            h.facts.push(Fact::wide("To measure", &mine.purpose));
            h
        } else if self.waiting.iter().any(|id| id == chat) {
            let wait = self.waits.iter().find(|w| w.conversation_id == chat);
            let others = self.waiting.iter().filter(|id| id.as_str() != chat).count();
            let mut h = Hold::new(
                HoldKind::Computer,
                "Waiting for the computer",
                format!(
                    "{} reserved it: {}",
                    names.title(&first.conversation_id),
                    first.purpose
                ),
                wait.map(|w| w.since),
            );
            if let Some(label) = wait
                .and_then(|w| w.label.as_ref())
                .filter(|s| !s.is_empty())
            {
                h.facts.push(Fact::wide("Waiting to run", label))
            }
            if others > 0 {
                h.facts
                    .push(Fact::text("Also waiting", plural(others, "chat", "chats")))
            }
            h
        } else {
            return None;
        };
        if !queued.is_empty() && h.kind != HoldKind::Line {
            h.facts.push(Fact::text(
                "In line after it",
                plural(queued.len(), "chat", "chats"),
            ))
        }
        h.window(first);
        Some(h)
    }

    fn slot_hold(&self, index: usize, slot: &Slot) -> Hold {
        let free = slot.granted == Some(true);
        let room = slot.weight != Weight::Build;
        let memory = room || matches!(slot.why.as_deref(), Some("memory" | "compilers"));
        let heading = match (free, slot.weight) {
            (true, Weight::Run) => "Room for its run is free",
            (true, _) => "A build slot is free",
            (_, Weight::Run) => "Waiting for room for a game or test run",
            (_, Weight::Light) => "Waiting for room for a build of a few files",
            (_, Weight::Build) => "Waiting for a build slot",
        };
        let place = if index == 0 {
            "First".into()
        } else {
            format!("{index} ahead")
        };
        let mut h = Hold::new(
            if room { HoldKind::Room } else { HoldKind::Slot },
            heading,
            format!("{place} in line · {}", slot.label.replace('`', "")),
            Some(slot.since),
        );
        if free {
            h.ready = Some(true);
            h.reason = Some("Kept for it for two minutes".into());
            h.facts.push(Fact::wide("Runs", &slot.label));
            return h;
        }
        h.reason = self.slot_reason(index);
        h.facts.push(Fact::wide("Waiting to run", &slot.label));
        h.facts.push(Fact::text("Place", place));
        if memory {
            if let Some(available) = self.builds.as_ref().and_then(|b| b.available) {
                h.facts.push(Fact::text("Free now", bytes(available)));
            }
            h.work(
                "Memory held by",
                self.grants
                    .iter()
                    .filter(|g| g.conversation_id != slot.conversation_id)
                    .map(|g| Work {
                        conversation_id: Some(g.conversation_id.clone()),
                        label: g.label.clone().unwrap_or_else(|| {
                            match g.weight {
                                Weight::Build => "A build",
                                Weight::Light => "A build of a few files",
                                Weight::Run => "A game or test run",
                            }
                            .into()
                        }),
                        since: Some(g.since),
                        hand_over: None,
                        bytes: Some(g.bytes),
                    }),
            );
        } else if let Some(builds) = &self.builds {
            h.work(
                "Builds running",
                builds.running.iter().map(|b| Work {
                    conversation_id: b.conversation_id.clone(),
                    label: b.label.clone(),
                    since: None,
                    hand_over: None,
                    bytes: None,
                }),
            );
        }
        h
    }
}
