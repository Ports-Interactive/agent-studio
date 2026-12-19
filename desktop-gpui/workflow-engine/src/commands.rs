//! Durable user changes shared by a Viewer and a desktop. A command is acknowledged only
//! after its write succeeds. If another device answered first, never overwrite its answer.
use crate::*;
use serde_json::{Value, json};
use studio_domain::{iso, new_id};

impl WorkflowAction {
    pub fn document_id(&self) -> Option<&str> {
        match self {
            Self::Save { id, .. }
            | Self::Remove { id, .. }
            | Self::Start { id, .. }
            | Self::Dynamic { id, .. }
            | Self::DynamicFromChat { id, .. }
            | Self::Command { id, .. }
            | Self::Note { id, .. }
            | Self::Answer { id, .. } => Some(id),
            _ => None,
        }
    }
}
/// A driver may already have moved beyond revision one. Check immutable
/// creation fields plus the first activation or chosen orchestrator, when set.
fn created_run_matches(run: &WorkflowRun, saved: &WorkflowDoc) -> bool {
    let Ok(current) = saved.run() else {
        return false;
    };
    current.created_at == run.created_at
        && current.created_by == run.created_by
        && current.started_at == run.started_at
        && current.mode == run.mode
        && current.title == run.title
        && current.definition == run.definition
        && current.inputs == run.inputs
        && current.mission == run.mission
        && current.trigger == run.trigger
        && current.parent == run.parent
        && crate::store::wire_equal(&json!(current.graph), &json!(run.graph))
        && run.activations.first().is_none_or(|a| {
            current
                .activations
                .iter()
                .any(|b| a.id == b.id && a.node_id == b.node_id)
        })
        && run.sessions.first().is_none_or(|a| {
            current.sessions.first().is_some_and(|b| {
                a.conversation_id == b.conversation_id && a.environment_id == b.environment_id
            })
        })
}

impl WorkflowStore {
    /// Resolve an ambiguous transport failure with one read of the same
    /// document in the same still-current session. Never replay a mutation.
    async fn receipt(
        &mut self,
        id: &str,
        error: String,
        prove: impl FnOnce(&WorkflowDoc) -> bool,
    ) -> Result<PutResult, String> {
        if self.relay().is_some()
            && self.is_current()
            && let Ok(mut read) = self.read(&[id.to_owned()], &Default::default()).await
            && self.is_current()
            && read.docs.len() == 1
            && let Some(saved) = read.docs.pop()
            && prove(&saved.doc)
        {
            Ok(PutResult::Written {
                revision: read.revision,
                doc: crate::store::Written {
                    id: saved.doc.id.clone(),
                    revision: saved.doc.revision,
                },
                seq: saved.seq,
            })
        } else {
            Err(error)
        }
    }

    pub(crate) async fn write_definition(
        &mut self,
        id: &str,
        expected: Option<u64>,
        value: &Value,
    ) -> Result<PutResult, String> {
        match self.put(id, "definition", expected, value, &[]).await {
            Err(error) => {
                self.receipt(id, error, |saved| {
                    saved.kind == "definition"
                        && Some(saved.revision) == expected.unwrap_or(0).checked_add(1)
                        && crate::store::wire_equal(value, &saved.body)
                })
                .await
            }
            result => result,
        }
    }

    async fn save_draft(
        &mut self,
        id: &str,
        mut expected: Option<u64>,
        base: Option<&WorkflowDefinition>,
        mine: WorkflowDefinition,
    ) -> Result<Value, String> {
        mine.validate()?;
        let mut value = serde_json::to_value(&mine).map_err(|_| "Cannot encode the workflow.")?;
        loop {
            match self.write_definition(id, expected, &value).await? {
                PutResult::Written { doc, .. } => {
                    return Ok(
                        json!({"action":"save","id":id,"revision":doc.revision,"body":value}),
                    );
                }
                PutResult::Conflict(None) => return Err("This workflow is no longer saved.".into()),
                PutResult::Conflict(Some(current)) => {
                    let Some(base) =
                        base.filter(|_| expected.is_some_and(|rev| rev < current.revision))
                    else {
                        return Err("It changed meanwhile. Try again.".into());
                    };
                    let merged = merge_definition(base, &mine, &current.definition()?);
                    merged.validate()?;
                    expected = Some(current.revision);
                    value =
                        serde_json::to_value(merged).map_err(|_| "Cannot encode the workflow.")?;
                }
            }
        }
    }
    /// Start once under a caller-supplied UUID. Automated events use deterministic ids.
    pub async fn create_run(&mut self, id: &str, run: &WorkflowRun) -> Result<PutResult, String> {
        run.validate()?;
        let event = WorkflowEvent {
            at: run.started_at.clone(),
            kind: "started".into(),
            text: "Started".into(),
            ..Default::default()
        };
        match self.put(id, "run", None, &json!(run), &[event]).await {
            Err(error) => {
                self.receipt(id, error, |saved| created_run_matches(run, saved))
                    .await
            }
            result => result,
        }
    }
    async fn start_response(
        &mut self,
        id: &str,
        run: WorkflowRun,
        action: &str,
    ) -> Result<Value, String> {
        match self.create_run(id, &run).await? {
            PutResult::Written { doc, .. } => {
                Ok(json!({"action":action,"id":id,"runId":id,"revision":doc.revision}))
            }
            PutResult::Conflict(_) => Err("A run with this id exists already.".into()),
        }
    }
    async fn edit_run(
        &mut self,
        id: &str,
        action: &str,
        now: u64,
        received: impl Fn(&WorkflowRun, &WorkflowRun) -> bool,
        apply: impl Fn(&mut WorkflowRun) -> Result<(), String>,
    ) -> Result<Value, String> {
        let mut current = self.one(id).await?.ok_or("This run is no longer saved.")?;
        loop {
            let mut run = current.run()?;
            apply(&mut run)?;
            run.updated_at = iso(now);
            run.validate()?;
            let result = match self
                .put(id, "run", Some(current.revision), &json!(run), &[])
                .await
            {
                Err(error) => {
                    self.receipt(id, error, |saved| {
                        saved.revision > current.revision
                            && saved.run().is_ok_and(|actual| received(&run, &actual))
                    })
                    .await?
                }
                Ok(result) => result,
            };
            match result {
                PutResult::Written { doc, .. } => {
                    return Ok(json!({"action":action,"id":id,"revision":doc.revision}));
                }
                PutResult::Conflict(Some(next)) if next.revision > current.revision => {
                    current = next
                }
                _ => return Err("This run is no longer saved.".into()),
            }
        }
    }
    /// The actor is always the installation of the verified session. Provider tools use
    /// their own actor after the host authenticates the parent call.
    pub async fn action(
        &mut self,
        action: WorkflowAction,
        environment: &str,
        now: u64,
    ) -> Result<Value, String> {
        use WorkflowAction as A;
        let by = if environment.is_empty() {
            json!({"kind":"user"})
        } else {
            json!({"kind":"user","environmentId":environment})
        };
        match action {
            A::Save {
                id,
                expected,
                base,
                body,
            } => self.save_draft(&id, expected, base.as_deref(), *body).await,
            A::Remove { id, expected } => match self.remove(&id, expected).await? {
                PutResult::Written { .. } => Ok(json!({"action":"remove","id":id})),
                _ => Err("It changed meanwhile. Try again.".into()),
            },
            A::Start {
                id,
                definition_id,
                inputs,
                driver,
                trigger,
            } => {
                let doc = self
                    .one(&definition_id)
                    .await?
                    .ok_or("This workflow is no longer saved.")?;
                let trigger = trigger.map(|node_id| RunTrigger {
                    node_id,
                    kind: "manual".into(),
                    ..Default::default()
                });
                let run = static_run(&doc, inputs, driver, by, now, trigger)?;
                self.start_response(&id, run, "start").await
            }
            A::Dynamic {
                id,
                title,
                mission,
                driver,
            } => {
                let run = new_mission(&title, *mission, driver, by, now, None)?;
                self.start_response(&id, run, "dynamic").await
            }
            A::DynamicFromChat {
                id,
                title,
                mission,
                driver,
                chat,
            } => {
                if chat.environment_id != driver.preferred {
                    return Err("Start the orchestrator on its own computer.".into());
                }
                let run = new_mission(&title, *mission, driver, by, now, Some(chat))?;
                self.start_response(&id, run, "dynamic").await
            }
            A::Command {
                id,
                kind,
                activation_id,
                driver,
            } => {
                let cmd = RunCommand {
                    id: new_id(),
                    kind,
                    activation_id,
                    driver,
                    at: iso(now),
                    by: Some(environment.into()),
                };
                if !cmd.valid() || cmd.kind == "driver" && cmd.driver.is_none() {
                    return Err("Invalid workflow command.".into());
                }
                self.edit_run(
                    &id,
                    "command",
                    now,
                    |_, actual| actual.commands.contains(&cmd),
                    |run| {
                        run.commands.push(cmd.clone());
                        if cmd.kind == "pause" && run.status == "running" {
                            run.status = "paused".into();
                        }
                        if matches!(cmd.kind.as_str(), "retry" | "skip") {
                            if !run.activations.iter().any(|a| {
                                Some(&a.id) == cmd.activation_id.as_ref()
                                    && matches!(a.status.as_str(), "waiting" | "failed" | "stopped")
                            }) {
                                return Err("This step is no longer waiting.".into());
                            }
                            if run.status == "failed" {
                                run.status = "running".into();
                                run.ended_at = None;
                                run.detail.clear();
                            }
                        }
                        Ok(())
                    },
                )
                .await
            }
            A::Answer {
                id,
                request_id,
                answers,
                skipped,
            } => {
                if !crate::validation::answers_valid(&answers) {
                    return Err("Invalid workflow answer.".into());
                }
                self.edit_run(
                    &id,
                    "answer",
                    now,
                    |sent, actual| {
                        sent.questions
                            .iter()
                            .find(|q| q.id == request_id)
                            .is_some_and(|q| actual.questions.contains(q))
                    },
                    |run| {
                        let q = run
                            .questions
                            .iter_mut()
                            .find(|q| q.id == request_id && q.status == "pending")
                            .ok_or("This question is no longer open.")?;
                        if answers
                            .iter()
                            .any(|a| !q.questions.iter().any(|field| field["id"] == a["id"]))
                        {
                            return Err("This question changed meanwhile.".into());
                        }
                        q.status = "answered".into();
                        q.revision += 1;
                        q.answers = Some(answers.clone());
                        q.skipped = Some(skipped);
                        q.answered_at = Some(iso(now));
                        q.answered_by = Some(environment.into());
                        Ok(())
                    },
                )
                .await
            }
            A::Note {
                id,
                note_id,
                title,
                text,
                deleted,
            } => {
                let created = new_id()[..8].to_owned();
                let item = new_id();
                self.edit_run(
                    &id,
                    "note",
                    now,
                    |sent, actual| {
                        sent.notes
                            .iter()
                            .find(|n| Some(&n.id) == note_id.as_ref())
                            .or_else(|| sent.notes.iter().find(|n| n.id == created))
                            .is_some_and(|n| actual.notes.contains(n))
                    },
                    |run| {
                        let time = iso(now);
                        let existing = note_id
                            .as_ref()
                            .and_then(|key| run.notes.iter_mut().find(|note| &note.id == key));
                        let change = if let Some(note) = existing {
                            note.title = title.clone();
                            note.text = text.clone();
                            note.deleted = deleted.then_some(true);
                            note.revision += 1;
                            note.updated_at = time.clone();
                            note.author = "user".into();
                            if deleted { "deleted" } else { "changed" }
                        } else {
                            if deleted {
                                return Err("This note is no longer saved.".into());
                            }
                            run.notes.push(RunNote {
                                id: created.clone(),
                                revision: 1,
                                title: title.clone(),
                                text: text.clone(),
                                author: "user".into(),
                                updated_at: time.clone(),
                                deleted: None,
                            });
                            "wrote"
                        };
                        if run.mode == "dynamic" {
                            let label = if title.is_empty() { "Untitled" } else { &title };
                            run.inbox.push(InboxItem {
                                id: item.clone(),
                                at: time,
                                kind: "note".into(),
                                text: format!("The user {change} the note \"{label}\"."),
                                ..Default::default()
                            });
                        }
                        Ok(())
                    },
                )
                .await
            }
            _ => Err("Expected a workflow change.".into()),
        }
    }
}
