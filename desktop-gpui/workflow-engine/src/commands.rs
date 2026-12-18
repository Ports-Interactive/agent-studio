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
impl WorkflowStore {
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
            match self.put(id, "definition", expected, &value, &[]).await? {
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
        self.put(id, "run", None, &json!(run), &[event]).await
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
        apply: impl Fn(&mut WorkflowRun) -> Result<(), String>,
    ) -> Result<Value, String> {
        let mut current = self.one(id).await?.ok_or("This run is no longer saved.")?;
        loop {
            let mut run = current.run()?;
            apply(&mut run)?;
            run.updated_at = iso(now);
            run.validate()?;
            match self
                .put(id, "run", Some(current.revision), &json!(run), &[])
                .await?
            {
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
                self.edit_run(&id, "command", now, |run| {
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
                })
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
                self.edit_run(&id, "answer", now, |run| {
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
                })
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
                self.edit_run(&id, "note", now, |run| {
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
                })
                .await
            }
            _ => Err("Expected a workflow change.".into()),
        }
    }
}
