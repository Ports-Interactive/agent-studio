use crate::{
    Job, Jobs,
    jobs::{Listing, Output},
    tree,
    types::*,
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicUsize, Ordering},
};

mod panel;

/// Only the controller that issued this request may consume its result. Never
/// reuse a wire reply when the caller switches workspaces or replaces a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ticket(usize);

impl Ticket {
    fn fresh() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug)]
pub enum Effect {
    /// Send the request unchanged as manage_screen {request} locally or
    /// the relay's screens {environmentId, request} at its actual owner.
    Request {
        ticket: Ticket,
        environment: String,
        request: Value,
    },
    /// Document::screen receives this environment, detail and values.
    Open {
        computer: String,
        environment: String,
        id: String,
        detail: Value,
        values: Value,
    },
    /// A screen was deleted. Close only this computer's matching surface.
    Deleted {
        computer: String,
        id: String,
    },
    /// Focus at the resulting item, or its computer when no group remains.
    Focus {
        computer: String,
        item: Option<Item>,
    },
    Error {
        computer: String,
        message: String,
    },
    /// Schedule a single tick at this absolute time. Late wakeups are harmless.
    Wake {
        at_ms: u64,
    },
}

enum Operation {
    List,
    Change {
        edit: Edit,
        undo: Option<Edit>,
        focus: Option<Item>,
    },
    Read(String),
    Values {
        id: String,
        detail: Value,
    },
    Jobs,
    Output {
        job: String,
        after: u64,
        wait: bool,
    },
    Stop(String),
    Forget(String),
    Start,
}

impl Operation {
    fn panel(&self) -> bool {
        matches!(
            self,
            Self::Jobs | Self::Output { .. } | Self::Stop(_) | Self::Forget(_) | Self::Start
        )
    }
    fn opening(&self) -> bool {
        matches!(self, Self::Read(_) | Self::Values { .. })
    }
}

struct Pending {
    computer: String,
    environment: String,
    operation: Operation,
}

/// One library per workspace. The UI owns this object and delivers request
/// results without holding any file, browser, host, or network locks.
#[derive(Default)]
pub struct Library {
    shelves: Vec<Shelf>,
    folded: HashSet<String>,
    pending: HashMap<Ticket, Pending>,
    effects: Vec<Effect>,
    jobs: Option<Jobs>,
    wake: Option<u64>,
    suspended: bool,
}

fn parse<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|_| INVALID.to_string())
}

impl Library {
    pub fn shelves(&self) -> &[Shelf] {
        &self.shelves
    }
    pub fn shelf(&self, id: &str) -> Option<&Shelf> {
        self.shelves.iter().find(|s| s.computer.id == id)
    }
    fn shelf_mut(&mut self, id: &str) -> Option<&mut Shelf> {
        self.shelves.iter_mut().find(|s| s.computer.id == id)
    }
    pub fn effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    pub fn set_computers(&mut self, mut computers: Vec<Computer>) -> Result<(), String> {
        Computer::validate(&computers)?;
        computers.sort_by(|a, b| tree::by_name(&a.name, &b.name));
        let mut retired = HashSet::new();
        let mut disconnected = HashSet::new();
        let mut reconnect = false;
        for shelf in &self.shelves {
            let before = &shelf.computer;
            let after = computers.iter().find(|c| c.id == before.id);
            if after
                .is_none_or(|c| c.environment != before.environment || c.places != before.places)
            {
                retired.insert(before.id.clone());
            } else if let Some(next) = after
                && next.online != before.online
            {
                if !next.online {
                    disconnected.insert(next.id.clone());
                } else if self.jobs.as_ref().is_some_and(|j| j.computer == next.id) {
                    reconnect = true;
                }
            }
        }
        self.discard(|p| retired.contains(&p.computer) || disconnected.contains(&p.computer));
        self.effects.retain(|effect| match effect {
            Effect::Open { computer, .. }
            | Effect::Focus { computer, .. }
            | Effect::Deleted { computer, .. }
            | Effect::Error { computer, .. } => {
                !retired.contains(computer) && !disconnected.contains(computer)
            }
            _ => true,
        });
        let mut old: HashMap<_, _> = self
            .shelves
            .drain(..)
            .map(|s| (s.computer.id.clone(), s))
            .collect();
        self.shelves = computers
            .into_iter()
            .map(|computer| {
                if !retired.contains(&computer.id)
                    && let Some(mut shelf) = old.remove(&computer.id)
                {
                    shelf.computer = computer;
                    if !shelf.computer.online {
                        shelf.loading = false;
                        shelf.saving = false;
                        shelf.refresh_pending = false;
                    }
                    shelf
                } else {
                    Shelf::new(computer)
                }
            })
            .collect();
        if let Some(jobs) = &mut self.jobs {
            if retired.contains(&jobs.computer) {
                self.close_jobs();
            } else if disconnected.contains(&jobs.computer) {
                jobs.online = false;
                jobs.busy = false;
                jobs.list_due = None;
                jobs.read_due = None;
                self.schedule();
            } else if reconnect {
                jobs.online = true;
                self.refresh_jobs();
            }
        }
        Ok(())
    }

    pub fn tree(&self, query: &str) -> Vec<Row> {
        let query = query.trim().to_lowercase();
        let mut rows = Vec::new();
        for shelf in &self.shelves {
            shelf.rows(&query, &self.folded, &mut rows);
        }
        rows
    }

    pub fn folded(&self) -> &HashSet<String> {
        &self.folded
    }

    pub fn set_folded(&mut self, keys: impl IntoIterator<Item = String>) {
        self.folded = keys
            .into_iter()
            .filter(|key| key.starts_with("screens/"))
            .collect();
    }

    pub fn toggle(&mut self, computer: &str, group: Option<&str>) {
        let key = tree::key(computer, group);
        if !self.folded.remove(&key) {
            self.folded.insert(key);
        }
    }

    pub fn reveal(&mut self, computer: &str, group: Option<&str>) {
        self.folded.remove(&tree::key(computer, None));
        if let Some(shelf) = self.shelves.iter().find(|s| s.computer.id == computer) {
            for entry in shelf.path(group) {
                self.folded.remove(&tree::key(computer, Some(&entry.id)));
            }
        }
    }

    pub fn destinations(&self, computer: &str, item: &Item) -> Vec<Destination> {
        self.shelf(computer)
            .map(|s| s.destinations(item))
            .unwrap_or_default()
    }

    pub fn accepts(&self, from: &str, item: &Item, into: &str, group: Option<&str>) -> bool {
        from == into && self.shelf(from).is_some_and(|s| s.accepts(item, group))
    }

    fn issue(&mut self, computer: &str, environment: &str, request: Value, operation: Operation) {
        let ticket = Ticket::fresh();
        self.pending.insert(
            ticket,
            Pending {
                computer: computer.into(),
                environment: environment.into(),
                operation,
            },
        );
        self.effects.push(Effect::Request {
            ticket,
            environment: environment.into(),
            request,
        });
    }

    fn discard(&mut self, matches: impl Fn(&Pending) -> bool) {
        let dropped = self
            .pending
            .iter()
            .filter(|(_, p)| matches(p))
            .map(|(t, _)| *t)
            .collect::<HashSet<_>>();
        for key in &dropped {
            if let Some(Pending {
                computer,
                operation:
                    Operation::Change {
                        undo: Some(inverse),
                        ..
                    },
                ..
            }) = self.pending.remove(key)
                && let Some(shelf) = self.shelf_mut(&computer)
            {
                shelf.preview(&inverse);
            }
        }
        self.effects.retain(
            |effect| !matches!(effect,Effect::Request{ticket,..} if dropped.contains(ticket)),
        );
    }

    pub fn refresh(&mut self) {
        let online = self
            .shelves
            .iter()
            .filter(|s| s.computer.online)
            .map(|s| s.computer.id.clone())
            .collect::<Vec<_>>();
        for id in online {
            self.refresh_one(&id);
        }
    }

    /// A list arriving during an edit could put the old parent back. Delay a
    /// refresh instead, applying the host's group result atomically first.
    pub fn refresh_one(&mut self, computer: &str) {
        let Some(shelf) = self.shelf_mut(computer) else {
            return;
        };
        if !shelf.computer.online || shelf.loading {
            return;
        }
        if shelf.saving {
            shelf.refresh_pending = true;
            return;
        }
        shelf.loading = true;
        let environment = shelf.computer.environment.clone();
        self.issue(
            computer,
            &environment,
            json!({"op":"list"}),
            Operation::List,
        );
    }

    pub fn change(&mut self, computer: &str, edit: Edit) -> Result<(), String> {
        self.edit(computer, edit, None)
    }

    fn edit(&mut self, computer: &str, mut edit: Edit, focus: Option<Item>) -> Result<(), String> {
        let shelf = self.shelf_mut(computer).ok_or(OFFLINE)?;
        let environment = shelf.validate(&mut edit)?;
        let request = edit.request(&environment);
        let undo = shelf.preview(&edit);
        let focus = focus.or_else(|| match &edit {
            Edit::Rename { group, .. } => Some(Item::Group(group.clone())),
            Edit::Move { item, .. } => Some(item.clone()),
            Edit::Ungroup { group } => shelf.group(group)?.parent.clone().map(Item::Group),
            _ => None,
        });
        shelf.error = None;
        shelf.saving = true;
        shelf.refresh_pending |= shelf.loading;
        shelf.loading = false;
        self.discard(|p| p.computer == computer && matches!(p.operation, Operation::List));
        if let Edit::Move { parent, .. } = &edit {
            self.reveal(computer, parent.as_deref());
        }
        self.issue(
            computer,
            &environment,
            request,
            Operation::Change { edit, undo, focus },
        );
        Ok(())
    }

    pub fn cancel_open(&mut self) {
        self.discard(|p| p.operation.opening());
        self.effects
            .retain(|effect| !matches!(effect, Effect::Open { .. }));
    }

    pub fn open(&mut self, computer: &str, screen: &str) -> Result<(), String> {
        let environment = self
            .shelf(computer)
            .and_then(|s| s.screen(screen))
            .ok_or(MISSING)?
            .environment_id
            .clone();
        self.open_at(computer, &environment, screen)
    }

    /// A newly saved chat card can open before a list has loaded.
    pub fn open_at(&mut self, computer: &str, environment: &str, id: &str) -> Result<(), String> {
        let shelf = self.shelf(computer).ok_or(OFFLINE)?;
        if !shelf.computer.online {
            return Err(OFFLINE.into());
        }
        if !valid_id(id)
            || !shelf.computer.owns(environment)
            || shelf
                .screen(id)
                .is_some_and(|s| s.environment_id != environment)
        {
            return Err(MISSING.into());
        }
        self.cancel_open();
        self.issue(
            computer,
            environment,
            json!({"op":"read","id":id}),
            Operation::Read(id.into()),
        );
        Ok(())
    }

    /// Returns false when a previous selection, disconnected computer or
    /// already-answered request finishes late.
    pub fn complete(&mut self, ticket: Ticket, result: Result<Value, String>, now_ms: u64) -> bool {
        let Some(Pending {
            computer,
            environment,
            operation,
        }) = self.pending.remove(&ticket)
        else {
            return false;
        };
        if !self
            .shelf(&computer)
            .is_some_and(|s| s.computer.online && s.computer.owns(&environment))
        {
            return false;
        }
        let result = result.map_err(|e| e.strip_prefix("Error: ").unwrap_or(&e).to_string());
        let answer = match operation {
            Operation::List => {
                let shelf = self.shelf_mut(&computer).unwrap();
                shelf.loading = false;
                let answer = result.and_then(parse).and_then(|list| shelf.listed(list));
                if let Err(e) = &answer {
                    shelf.error = Some(e.clone());
                }
                self.note_running();
                answer
            }
            Operation::Change { edit, undo, focus } => {
                let shelf = self.shelf_mut(&computer).unwrap();
                shelf.saving = false;
                let refresh = std::mem::take(&mut shelf.refresh_pending);
                let answer = result
                    .and_then(|value| self.changed(&computer, &environment, edit, focus, value));
                if let Err(error) = &answer
                    && let Some(shelf) = self.shelf_mut(&computer)
                {
                    if let Some(undo) = undo {
                        shelf.preview(&undo);
                    }
                    shelf.error = Some(error.clone());
                }
                if refresh {
                    self.refresh_one(&computer);
                }
                answer
            }
            Operation::Read(id) => result.and_then(|detail| {
                if detail["id"] != id
                    || detail["environmentId"] != environment
                    || !detail["html"].is_string()
                    || !detail["actions"].is_array()
                    || detail["revision"].as_u64().is_none_or(|n| n == 0)
                {
                    return Err(INVALID.into());
                }
                self.issue(
                    &computer,
                    &environment,
                    json!({"op":"load","id":id}),
                    Operation::Values { id, detail },
                );
                Ok(())
            }),
            Operation::Values { id, detail } => result.and_then(|mut data| {
                let encoded = data["values"].as_str().is_some_and(|text| {
                    serde_json::from_str::<&serde_json::value::RawValue>(text)
                        .is_ok_and(|values| values.get().starts_with('{'))
                });
                if !encoded && !data["values"].is_object() {
                    return Err(INVALID.into());
                }
                self.effects.push(Effect::Open {
                    computer: computer.clone(),
                    environment,
                    id,
                    detail,
                    values: data["values"].take(),
                });
                Ok(())
            }),
            panel => {
                self.panel_response(panel, result, now_ms);
                Ok(())
            }
        };
        if let Err(message) = answer {
            self.effects.push(Effect::Error { computer, message });
        }
        self.schedule();
        true
    }

    fn changed(
        &mut self,
        computer: &str,
        environment: &str,
        edit: Edit,
        mut focus: Option<Item>,
        value: Value,
    ) -> Result<(), String> {
        let shelf = self.shelf_mut(computer).ok_or(OFFLINE)?;
        if let Edit::Delete { screen } = edit {
            if !value.is_object() {
                return Err(INVALID.into());
            }
            shelf.screens.retain(|s| s.id != screen);
            self.discard(|p| {
                p.computer == computer
                    && matches!(&p.operation,
                Operation::Read(id)|Operation::Values{id,..} if id==&screen)
            });
            self.effects.retain(
                |e| !matches!(e,Effect::Open{computer:host,id,..} if host==computer && id==&screen),
            );
            if self
                .jobs
                .as_ref()
                .is_some_and(|j| j.computer == computer && j.screen == screen)
            {
                self.close_jobs();
            }
            self.effects.push(Effect::Deleted {
                computer: computer.into(),
                id: screen,
            });
            return Ok(());
        }
        let state: Regrouped = parse(value)?;
        if matches!(edit, Edit::Create { .. })
            && state
                .group
                .as_ref()
                .is_none_or(|g| g.environment_id != environment)
        {
            return Err(INVALID.into());
        }
        let made = shelf.regrouped(state)?;
        if let Edit::Create { ref screen, .. } = edit
            && let Some(group) = made
        {
            focus = Some(Item::Group(group.id.clone()));
            self.reveal(computer, Some(&group.id));
            if let Some(id) = screen {
                return self.edit(
                    computer,
                    Edit::Move {
                        item: Item::Screen(id.clone()),
                        parent: Some(group.id),
                    },
                    focus,
                );
            }
        }
        if let Edit::Ungroup { group } = edit {
            self.folded.remove(&tree::key(computer, Some(&group)));
            self.reveal(computer, focus.as_ref().map(Item::id));
        }
        self.effects.push(Effect::Focus {
            computer: computer.into(),
            item: focus,
        });
        Ok(())
    }
}
