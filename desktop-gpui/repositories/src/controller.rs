use crate::{BranchChoice, Comparison, Folder, Plan, Repository, Result, Runs, Start, response};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};
use studio_domain::millis;
mod dialogs;
mod prepare;
use dialogs::Step;
pub use dialogs::*;
use prepare::Active;

pub type Ticket = u64;

#[derive(Clone, Debug)]
pub enum Event {
    /// For manage_repository, route through the owner of environment. All
    /// other requests are local desktop commands and have no environment.
    Request {
        ticket: Ticket,
        environment: Option<String>,
        command: &'static str,
        args: Value,
    },
    /// The window answers with a JSON path string, null on cancellation.
    ChooseFolder {
        ticket: Ticket,
    },
    /// Finish releasing every parked process, recheck running state, and
    /// remove its prompt cache before answering the ticket.
    Release {
        ticket: Ticket,
        chats: Vec<String>,
    },
    Prepared {
        draft: String,
        plan: Arc<Plan>,
    },
    Cancelled {
        draft: String,
        reason: Option<String>,
    },
    Changed {
        draft: String,
        choice: BranchChoice,
        runs: Option<Runs>,
        remember: bool,
    },
    WorktreeRemoved {
        chat: String,
    },
    Delete {
        chat: String,
    },
    Pick {
        comparison: String,
        chat: Option<String>,
    },
    Applied {
        comparison: String,
        chat: String,
    },
    Removed {
        comparison: String,
    },
    StartNow(String),
    OpenChat(String),
    Flash(String),
    Overlay(bool),
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Destination {
    pub path: String,
    pub chosen: Option<String>,
}

#[derive(Debug, Default)]
pub struct SettingsState {
    pub destination: Option<Destination>,
    pub error: Option<String>,
    pub busy: bool,
}

#[derive(Debug)]
enum Pending {
    Read(String),
    Start {
        draft: String,
        id: String,
        undo: Option<Undo>,
        dialog: Option<Ticket>,
    },
    Dialog {
        serial: Ticket,
        step: Step,
    },
    PickFolder,
    Destination,
    Cleanup,
}

#[derive(Debug, Clone)]
enum Undo {
    Worktree { environment: String, id: String },
    Comparison(String),
}

#[derive(Default)]
pub struct Controller {
    clock: Ticket,
    cache: HashMap<String, Arc<Repository>>,
    reads: HashMap<String, Ticket>,
    starts: HashMap<String, Active>,
    pending: HashMap<Ticket, Pending>,
    events: VecDeque<Event>,
    dialogs: VecDeque<Dialog>,
    pub settings: SettingsState,
}

impl Controller {
    pub fn event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Event> + '_ {
        self.events.drain(..)
    }

    /// Retire all tickets before a workspace change. No cleanup or read from
    /// an old workspace may be sent to the replacement workspace's host.
    pub fn clear(&mut self) {
        *self = Self {
            clock: self.clock,
            ..Self::default()
        };
    }

    fn token(&mut self) -> Ticket {
        self.clock += 1;
        self.clock
    }

    fn reserve(&mut self, pending: Pending) -> Ticket {
        let ticket = self.token();
        self.pending.insert(ticket, pending);
        ticket
    }

    fn request(&mut self, pending: Pending, command: &'static str, args: Value) -> Ticket {
        let ticket = self.reserve(pending);
        let environment = if command == "manage_repository" {
            args["environmentId"].as_str().map(String::from)
        } else {
            None
        };
        self.events.push_back(Event::Request {
            ticket,
            environment,
            command,
            args,
        });
        ticket
    }

    fn repository(&mut self, pending: Pending, environment: &str, request: Value) -> Ticket {
        self.request(
            pending,
            "manage_repository",
            json!({"environmentId":environment,"request":request}),
        )
    }

    pub fn at(&self, folder: &Folder) -> Option<&Arc<Repository>> {
        self.cache.get(&folder.key)
    }

    pub fn reading(&self, folder: &Folder) -> bool {
        self.reads.contains_key(&folder.key)
    }

    /// Reuse a concurrent read, never discard the last good answer on a
    /// temporary failure. The folder key includes both execution identities.
    pub fn refresh(&mut self, folder: &Folder) -> Option<Ticket> {
        if !folder.available {
            return None;
        }
        if let Some(&ticket) = self.reads.get(&folder.key) {
            return Some(ticket);
        }
        let ticket = self.repository(
            Pending::Read(folder.key.clone()),
            &folder.location.environment_id,
            json!({"op":"branches","path":folder.location.path}),
        );
        self.reads.insert(folder.key.clone(), ticket);
        Some(ticket)
    }

    pub fn complete(&mut self, ticket: Ticket, result: Result<Value>) -> bool {
        self.complete_at(ticket, result, millis())
    }

    pub fn complete_at(&mut self, ticket: Ticket, result: Result<Value>, now: u64) -> bool {
        let Some(pending) = self.pending.remove(&ticket) else {
            return false;
        };
        match pending {
            Pending::Read(key) => {
                self.reads.remove(&key);
                let result = result.and_then(Repository::read);
                let mut error = None;
                match result {
                    Ok(repo) => {
                        if self.cache.get(&key).is_none_or(|old| old.as_ref() != &repo) {
                            self.cache.insert(key.clone(), Arc::new(repo));
                        }
                    }
                    Err(reason) => error = Some(reason),
                }
                self.resolve_read(ticket, &key, error);
            }
            Pending::Start {
                draft,
                id,
                undo,
                dialog,
            } => self.started(&draft, &id, undo, dialog, result, now),
            Pending::Dialog { serial, step } => self.dialog_answer(serial, step, result),
            Pending::Cleanup => {
                if let Err(error) = result {
                    self.events
                        .push_back(Event::Flash(format!("The worktree was kept. {error}")));
                }
            }
            Pending::Destination => {
                self.settings.busy = false;
                match result.and_then(response) {
                    Ok(folder) => {
                        self.settings.error = None;
                        self.settings.destination = Some(folder);
                    }
                    Err(e) => self.settings.error = Some(e),
                }
            }
            Pending::PickFolder => {
                self.settings.busy = false;
                match result {
                    Ok(Value::Null) => {}
                    Ok(Value::String(folder)) if !folder.trim().is_empty() => {
                        self.set_folder(Some(&folder))
                    }
                    Ok(_) => self.settings.error = Some("Invalid folder.".into()),
                    Err(e) => self.settings.error = Some(e),
                }
            }
        }
        true
    }

    fn undo(&mut self, undo: Undo) {
        match undo {
            Undo::Worktree { environment, id } => {
                self.repository(
                    Pending::Cleanup,
                    &environment,
                    json!({"op":"remove","id":id,"discard":true,"forget":true}),
                );
            }
            Undo::Comparison(id) => {
                self.request(
                    Pending::Cleanup,
                    "remove_comparison_worktrees",
                    json!({"comparisonId":id}),
                );
            }
        }
    }

    /// Call only when a newly prepared plan failed to bind. Never undo a
    /// shared checkout, including one made by another chat in this application.
    pub fn unbound(&mut self, plan: &Plan) {
        if let Some(comparison) = &plan.comparison {
            if comparison.isolation == crate::Isolation::Worktree {
                self.undo(Undo::Comparison(comparison.id.clone()));
            }
        } else if let Some(chat) = plan.chats.first()
            && let (Some(tree), Some(location)) = (&chat.worktree, &chat.location)
            && tree.id.as_ref() == Some(&chat.id)
        {
            self.undo(Undo::Worktree {
                environment: location.environment_id.clone(),
                id: chat.id.clone(),
            });
        }
    }

    pub fn read_folder(&mut self) {
        if !self.settings.busy {
            self.settings.busy = true;
            self.settings.error = None;
            self.request(Pending::Destination, "worktree_folder", json!({}));
        }
    }

    pub fn choose_folder(&mut self) {
        if !self.settings.busy {
            self.settings.busy = true;
            self.settings.error = None;
            let ticket = self.reserve(Pending::PickFolder);
            self.events.push_back(Event::ChooseFolder { ticket });
        }
    }

    pub fn set_folder(&mut self, folder: Option<&str>) {
        if !self.settings.busy {
            self.settings.busy = true;
            self.settings.error = None;
            self.request(
                Pending::Destination,
                "set_worktree_folder",
                json!({"folder":folder}),
            );
        }
    }

    pub fn forget_comparison(
        &mut self,
        comparison: &Comparison,
        fleet: &studio_domain::Fleet,
        installation: Option<&str>,
    ) {
        if comparison.managed_here(fleet, installation) {
            self.undo(Undo::Comparison(comparison.id.clone()));
        }
    }
}
