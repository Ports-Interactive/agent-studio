use super::{Controller, DialogKind, Event, Pending, Start, Switch, Ticket, Undo};
use crate::{Changes, Made, Plan, Result, response};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_domain::{millis, uuid};

#[derive(Debug, Deserialize)]
#[serde(tag = "result", rename_all = "camelCase")]
enum Switched {
    Done,
    Changes(Changes),
    Elsewhere { path: String, id: Option<String> },
}

pub(super) struct Active {
    start: Start,
    wait: Option<Ticket>,
}

impl Controller {
    pub fn preparing(&self, draft: &str) -> Option<&Start> {
        Some(&self.starts.get(draft)?.start)
    }

    pub fn prepare(&mut self, start: Start) -> Result<()> {
        self.prepare_at(start, millis())
    }

    pub fn prepare_at(&mut self, start: Start, now: u64) -> Result<()> {
        let draft = start.draft().to_owned();
        uuid(&start.id)?;
        if self.starts.contains_key(&draft) {
            return Err("This chat is already starting.".into());
        }
        start.scope.check()?;
        let scope = &start.scope;
        if let Some(runs) = &scope.runs {
            if let Some(folder) = scope
                .folder
                .as_ref()
                .filter(|f| !f.location.path.is_empty())
            {
                self.request(
                    Pending::Start {draft:draft.clone(),id:start.id.clone(),undo:Some(Undo::Comparison(start.id.clone())),dialog:None},
                    "create_comparison_worktrees",
                    json!({"environmentId":folder.location.environment_id,"path":folder.location.path,
                        "comparisonId":start.id,"count":runs.total()})
                );
                self.starts.insert(draft, Active { start, wait: None });
            } else {
                let plan = Plan::multiple(&start, None, now)?;
                self.events.push_back(Event::Prepared {
                    draft,
                    plan: plan.into(),
                });
            }
            return Ok(());
        }
        let Some(folder) = scope
            .start_folder()
            .filter(|_| scope.apart() || scope.choice.branch.is_some())
        else {
            let plan = Plan::single(&start, None)?;
            self.events.push_back(Event::Prepared {
                draft,
                plan: plan.into(),
            });
            return Ok(());
        };
        let cached = scope.apart()
            && self
                .cache
                .get(&folder.key)
                .is_some_and(|repo| repo.repository);
        let wait = if cached { None } else { self.refresh(folder) };
        self.starts.insert(draft.clone(), Active { start, wait });
        if cached {
            self.start_branch(&draft, None);
        }
        Ok(())
    }

    pub(super) fn resolve_read(&mut self, ticket: Ticket, key: &str, error: Option<String>) {
        let drafts: Vec<_> = self
            .starts
            .iter()
            .filter(|(_, active)| {
                active.wait == Some(ticket)
                    && active
                        .start
                        .scope
                        .start_folder()
                        .is_some_and(|f| f.key == key)
            })
            .map(|(draft, _)| draft.clone())
            .collect();
        for draft in drafts {
            self.start_branch(&draft, error.clone());
        }
    }

    fn start_branch(&mut self, draft: &str, error: Option<String>) {
        let Some(active) = self.starts.get_mut(draft) else {
            return;
        };
        active.wait = None;
        let start = &active.start;
        let Some(folder) = start.scope.start_folder() else {
            return;
        };
        let Some(repository) = self.cache.get(&folder.key) else {
            self.finish(
                draft,
                Err(error.unwrap_or_else(|| "Cannot read the repository.".into())),
            );
            return;
        };
        let chosen = repository.find(&start.scope.choice);
        let apart = start.scope.apart();
        if !repository.repository
            || (!apart
                && chosen.is_none_or(|branch| Some(&branch.name) == repository.current.as_ref()))
        {
            let plan = Plan::single(start, None);
            self.finish(draft, plan);
            return;
        }
        let env = folder.location.environment_id.clone();
        let path = &folder.location.path;
        if apart {
            let id = start.id.clone();
            let mut request = json!({"op":"create","id":id,"name":start.name,"path":path});
            if let Some(branch) = chosen {
                request["branch"] = json!(branch.name);
            }
            let undo = Some(Undo::Worktree {
                environment: env.clone(),
                id: id.clone(),
            });
            self.repository(
                Pending::Start {
                    draft: draft.to_string(),
                    id,
                    undo,
                    dialog: None,
                },
                &env,
                request,
            );
        } else if let Some(branch) = chosen {
            let working = if branch.worktree.is_none() {
                start.scope.working
            } else {
                0
            };
            if working > 0 {
                let switch = Switch {
                    draft: draft.into(),
                    branch: branch.name.clone(),
                    working,
                    current: repository
                        .current
                        .clone()
                        .or_else(|| repository.commit.clone())
                        .unwrap_or_default(),
                    changes: None,
                    discarding: false,
                };
                self.push_dialog(DialogKind::Switch(switch));
            } else {
                self.switch(draft, None, None);
            }
        }
    }

    pub(super) fn switch(&mut self, draft: &str, handling: Option<&str>, dialog: Option<Ticket>) {
        let Some(start) = self.preparing(draft) else {
            return;
        };
        let Some(folder) = start.scope.start_folder() else {
            return;
        };
        let environment = folder.location.environment_id.clone();
        let mut request = json!({
            "op":"switch","path":folder.location.path,"branch":start.scope.choice.branch
        });
        if let Some(how) = handling {
            request["changes"] = json!(how);
        }
        self.repository(
            Pending::Start {
                draft: draft.into(),
                id: start.id.clone(),
                undo: None,
                dialog,
            },
            &environment,
            request,
        );
    }

    pub fn cancel(&mut self, draft: &str) -> bool {
        if self.starts.remove(draft).is_some() {
            self.dialogs
                .retain(|dialog| !matches!(&dialog.kind,DialogKind::Switch(s) if s.draft == draft));
            self.events.push_back(Event::Cancelled {
                draft: draft.to_owned(),
                reason: None,
            });
            return true;
        }
        false
    }

    fn finish(&mut self, draft: &str, result: Result<Plan>) {
        if self.starts.remove(draft).is_none() {
            return;
        }
        self.dialogs
            .retain(|d| !matches!(&d.kind, DialogKind::Switch(s) if s.draft == draft));
        self.events.push_back(match result {
            Ok(plan) => Event::Prepared {
                draft: draft.to_owned(),
                plan: plan.into(),
            },
            Err(e) => Event::Cancelled {
                draft: draft.to_owned(),
                reason: Some(e),
            },
        });
    }

    pub(super) fn started(
        &mut self,
        draft: &str,
        id: &str,
        undo: Option<Undo>,
        dialog: Option<Ticket>,
        reply: Result<Value>,
        now: u64,
    ) {
        let Some(start) = self.preparing(draft).filter(|s| s.id == id) else {
            // The draft was cancelled or a second send took its place. Only
            // roll back resources created by the first request, never a switch.
            if reply.is_ok()
                && let Some(undo) = undo
            {
                self.undo(undo)
            }
            return;
        };
        let remote_ok = reply.is_ok();
        let result = match undo.as_ref() {
            Some(Undo::Worktree { id, .. }) => reply
                .and_then(response)
                .and_then(|tree| Plan::single(start, Some((tree, Some(id.clone()))))),
            Some(Undo::Comparison(_)) => reply
                .and_then(response)
                .and_then(|snapshot| Plan::multiple(start, Some(snapshot), now)),
            None => {
                let branch = start.scope.choice.branch.clone().unwrap_or_default();
                let folder = start.scope.start_folder().cloned();
                match reply.and_then(response::<Switched>) {
                    Ok(Switched::Done) => Plan::single(start, None),
                    Ok(Switched::Elsewhere { path, id }) => Plan::single(
                        start,
                        Some((
                            Made {
                                path,
                                branch,
                                base: None,
                            },
                            id,
                        )),
                    ),
                    Ok(Switched::Changes(changes)) => {
                        if let Some(serial) = dialog {
                            if let Some(current) = self.active_dialog(serial)
                                && let DialogKind::Switch(switch) = &mut current.kind
                            {
                                switch.changes = Some(changes);
                                switch.discarding = false;
                                current.busy = None;
                                current.error = None;
                            }
                        } else {
                            let current = folder
                                .and_then(|f| self.cache.get(&f.key))
                                .and_then(|r| r.current.clone().or_else(|| r.commit.clone()))
                                .unwrap_or_default();
                            self.push_dialog(DialogKind::Switch(Switch {
                                draft: draft.to_owned(),
                                branch,
                                current,
                                working: 0,
                                changes: Some(changes),
                                discarding: false,
                            }));
                        }
                        return;
                    }
                    Err(e) => Err(e),
                }
            }
        };
        if let Err(reason) = &result {
            if remote_ok && let Some(undo) = undo {
                self.undo(undo);
            }
            if let Some(serial) = dialog {
                self.dialog_error(serial, reason.clone());
                return;
            }
        } else if let Some(folder) = start.scope.start_folder().cloned() {
            // Checkouts and created worktrees change both the branch and the
            // "already checked out" indicators of other branches.
            self.refresh(&folder);
        }
        self.finish(draft, result);
    }
}
