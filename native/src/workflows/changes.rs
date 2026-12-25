//! What the window asks the workflow store to change (docs/WORKFLOWS.md). Every write names the
//! revision it was made over. One that another device, an agent or the computer driving a run came
//! before is made again over the newer copy: your edits of a workflow are merged with theirs, and a
//! change of a run, as an answer or a pause, is applied again.
use super::flows::{Flows, ReadDoc, ReadDocs};
use crate::{
    client::Client,
    format,
    model::{HasModel, new_id},
};
use agent_studio_core::workflows::{
    engine::{self, NewMission, OrchestratorChat, static_run},
    merge::merge_definition,
    model::{
        Actor, Answer, Author, Command, CommandKind, Definition, DocKind, DriverChoice, EventInput,
        InboxItem, InboxKind, Mode, Note, QuestionStatus, Run, RunStatus, read_definition,
    },
};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, SharedString, Task, WeakEntity};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

/// How often a write is made again over a newer copy before it gives up.
const ATTEMPTS: usize = 8;
const GONE: &str = "This workflow is no longer saved.";

/// What the store answers a write or a removal: what it saved, or, when another came before it, the
/// document as that one left it.
#[derive(Deserialize)]
struct Put {
    ok: bool,
    #[serde(default)]
    doc: Option<Saved>,
    #[serde(default)]
    current: Option<ReadDoc>,
}

#[derive(Deserialize)]
struct Saved {
    revision: u64,
}

struct Write {
    id: SharedString,
    kind: DocKind,
    expected: Option<u64>,
    body: Value,
    events: Vec<EventInput>,
}

/// Writes a document, whose text is made off the window's thread.
async fn put(client: &Client, write: Write, cx: &AsyncApp) -> Result<Put, String> {
    let bytes = cx.background_spawn(async move {
        let request = json!({
            "op": "put", "id": write.id, "kind": write.kind, "expected": write.expected,
            "body": write.body, "events": write.events,
        });
        json!({ "request": request }).to_string().into_bytes()
    });
    client.send("workflow_store", bytes.await).await
}

async fn read(client: &Client, id: &SharedString) -> Result<Option<ReadDoc>, String> {
    let request = json!({ "request": { "op": "read", "ids": [id], "events": {} } });
    let read = client.call::<ReadDocs>("workflow_store", request).await?;
    Ok(read.docs.into_iter().next())
}

async fn read_definition_of(
    client: &Client,
    id: &SharedString,
) -> Result<(u64, Arc<Definition>), String> {
    let doc = read(client, id).await?.ok_or(GONE)?;
    let definition = doc.body.definition().ok_or(GONE)?;
    Ok((doc.revision, definition.clone()))
}

/// The store holds another copy of `id`: the window looks at it, and shows it where it follows it.
async fn look(flows: &WeakEntity<Flows>, id: &SharedString, cx: &mut AsyncApp) {
    let id = id.clone();
    let loaded = flows.update(cx, |flows, cx| {
        flows.refresh(cx);
        flows.load(vec![id], cx)
    });
    if let Ok(loaded) = loaded {
        loaded.await;
    }
}

/// When and by which computer a run is changed.
pub struct Stamp {
    pub at: String,
    pub by: Option<String>,
}

/// A run of a saved workflow to start.
#[derive(Clone, Debug, Default)]
pub struct StartRun {
    pub workflow: SharedString,
    pub inputs: BTreeMap<String, String>,
    /// Where it runs: here, with the workflow's own choice of who goes on with it, when none is
    /// given.
    pub driver: Option<DriverChoice>,
    /// The trigger it starts at: the first manual one when none is given.
    pub trigger: Option<String>,
}

/// A step to try alone: `alone` is a workflow of a start and that step.
#[derive(Clone, Debug)]
pub struct Tried {
    pub workflow: SharedString,
    pub node: SharedString,
    pub alone: Definition,
    pub inputs: BTreeMap<String, String>,
}

/// A note as the user wrote it.
#[derive(Clone, Debug, Default)]
pub struct Written {
    /// The note it changes, or a new one.
    pub id: Option<String>,
    pub title: String,
    pub text: String,
    pub deleted: bool,
}

/// The computer the app runs on, as the store names who did something.
pub fn here(cx: &App) -> Option<String> {
    let workspace = cx.model().workspace.read(cx);
    Some(workspace.installation()?.id.to_string())
}

/// The user, at this computer.
pub fn user(cx: &App) -> Actor {
    Actor::User {
        environment_id: here(cx),
    }
}

impl Flows {
    /// Saves a new workflow.
    pub fn save_new(
        &mut self,
        id: &SharedString,
        definition: Definition,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (client, id) = (self.client.clone(), id.clone());
        cx.spawn(async move |flows, cx| {
            let write = Write {
                id: id.clone(),
                kind: DocKind::Definition,
                expected: None,
                body: serde_json::to_value(&definition).unwrap_or_default(),
                events: Vec::new(),
            };
            if !put(&client, write, cx).await?.ok {
                return Err("The workflow could not be saved.".into());
            }
            look(&flows, &id, cx).await;
            Ok(())
        })
    }

    /// Saves the user's edits of the workflow `id` made over `base`, its body at `revision`. When
    /// the agent or another device saved meanwhile, they are merged over that and saved again
    /// (`saveDraft`). Answers what the store holds then.
    pub fn save_draft(
        &mut self,
        id: &SharedString,
        revision: u64,
        base: Arc<Definition>,
        mine: Arc<Definition>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(u64, Arc<Definition>), String>> {
        let (client, id) = (self.client.clone(), id.clone());
        cx.spawn(async move |flows, cx| {
            let value = |of: &Definition| serde_json::to_value(of).unwrap_or_default();
            let (base, own) = (value(&base), value(&mine));
            let (mut expected, mut body) = (revision, own.clone());
            for _ in 0..ATTEMPTS {
                let write = Write {
                    id: id.clone(),
                    kind: DocKind::Definition,
                    expected: Some(expected),
                    body: body.clone(),
                    events: Vec::new(),
                };
                let answer = put(&client, write, cx).await?;
                if answer.ok {
                    look(&flows, &id, cx).await;
                    let revision = answer.doc.map_or(expected + 1, |doc| doc.revision);
                    let saved = read_definition(&body).map_or(mine, Arc::new);
                    return Ok((revision, saved));
                }
                let current = answer.current.ok_or(GONE)?;
                let theirs = current.body.definition().ok_or(GONE)?;
                body = merge_definition(&base, &own, &value(theirs));
                expected = current.revision;
            }
            Err("The workflow kept changing. Try again.".into())
        })
    }

    /// Changes a saved workflow, again over a newer copy where one was saved meanwhile.
    pub fn change_definition(
        &mut self,
        id: &SharedString,
        change: impl Fn(&mut Definition) + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (client, id) = (self.client.clone(), id.clone());
        cx.spawn(async move |flows, cx| {
            for _ in 0..ATTEMPTS {
                let (revision, definition) = read_definition_of(&client, &id).await?;
                let mut changed = (*definition).clone();
                change(&mut changed);
                let at = flows.read_with(cx, |flows, cx| flows.now(cx));
                changed.updated_at = format::iso(at.map_err(|error| error.to_string())?);
                let write = Write {
                    id: id.clone(),
                    kind: DocKind::Definition,
                    expected: Some(revision),
                    body: serde_json::to_value(&changed).unwrap_or_default(),
                    events: Vec::new(),
                };
                if put(&client, write, cx).await?.ok {
                    look(&flows, &id, cx).await;
                    return Ok(());
                }
            }
            Err("The workflow kept changing. Try again.".into())
        })
    }

    /// Deletes a workflow or a run.
    pub fn remove(
        &mut self,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let Some(revision) = self.summary(id).map(|summary| summary.revision) else {
            return Task::ready(Ok(()));
        };
        let request = json!({ "request": { "op": "remove", "id": id, "expected": revision } });
        let asked = self.client.call::<Put>("workflow_store", request);
        let id = id.clone();
        cx.spawn(async move |flows, cx| {
            if !asked.await?.ok {
                return Err("It changed meanwhile. Try again.".into());
            }
            let gone = flows.update(cx, |flows, cx| {
                flows.forget(&id, cx);
                flows.refresh(cx);
            });
            gone.map_err(|error| error.to_string())
        })
    }

    /// Adds a run to the store, which the app drives where it runs here.
    fn create_run(
        &self,
        id: SharedString,
        run: Run,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let client = self.client.clone();
        cx.spawn(async move |flows, cx| {
            let write = Write {
                id: id.clone(),
                kind: DocKind::Run,
                expected: None,
                body: run.body(),
                events: vec![EventInput::new("started", "Started")],
            };
            if !put(&client, write, cx).await?.ok {
                return Err("A run with this id exists already.".into());
            }
            look(&flows, &id, cx).await;
            Ok(())
        })
    }

    /// Starts a run of a saved workflow, as it is saved now. Answers its id.
    pub fn start_run(
        &mut self,
        start: StartRun,
        cx: &mut Context<Self>,
    ) -> Task<Result<SharedString, String>> {
        let client = self.client.clone();
        cx.spawn(async move |flows, cx| {
            let (revision, definition) = read_definition_of(&client, &start.workflow).await?;
            let id = new_id();
            let created = flows.update(cx, |flows, cx| {
                let driver = start.driver.unwrap_or_else(|| DriverChoice {
                    preferred: here(cx).unwrap_or_default(),
                    elsewhere: definition.elsewhere,
                    continue_on: definition.continue_on.clone(),
                });
                let source = engine::Source {
                    id: &start.workflow,
                    revision,
                    definition: &definition,
                };
                let firing = start.trigger.map(|node| engine::Firing {
                    node,
                    kind: Some("manual".into()),
                    ..engine::Firing::default()
                });
                let now = cx.now();
                let made = || new_id().to_string();
                let run = static_run(&source, &start.inputs, driver, user(cx), firing, now, made);
                flows.create_run(id.clone(), run, cx)
            });
            created.map_err(|error| error.to_string())?.await?;
            Ok(id)
        })
    }

    /// Tries a step alone, here, as a run of its workflow that says so.
    pub fn start_try(&mut self, start: Tried, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let revision = self
            .summary(&start.workflow)
            .map_or(0, |summary| summary.revision);
        let id = new_id();
        let driver = DriverChoice {
            preferred: here(cx).unwrap_or_default(),
            elsewhere: false,
            continue_on: None,
        };
        let source = engine::Source {
            id: &start.workflow,
            revision,
            definition: &start.alone,
        };
        let first = start.alone.graph.nodes.first().map(|node| node.id.clone());
        let firing = engine::Firing {
            node: first.unwrap_or_default(),
            kind: Some(super::flows::TRY.into()),
            ..engine::Firing::default()
        };
        let now = cx.now();
        let made = || new_id().to_string();
        let run = static_run(
            &source,
            &start.inputs,
            driver,
            user(cx),
            Some(firing),
            now,
            made,
        );
        let created = self.create_run(id.clone(), run, cx);
        let tries = (start.workflow, start.node);
        cx.spawn(async move |flows, cx| {
            created.await?;
            flows
                .update(cx, |flows, cx| {
                    flows.tries.insert(tries, id);
                    cx.notify();
                })
                .map_err(|error| error.to_string())
        })
    }

    /// Has a run that failed go on from the step `activation`, which is done again. A computer takes up
    /// runs in progress alone, so it is one again with the command that says so.
    pub fn try_again(
        &mut self,
        run: &SharedString,
        activation: &str,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (id, activation) = (new_id(), activation.to_owned());
        self.change_run(
            run,
            move |run, stamp| {
                run.commands.push(Command {
                    id: id.to_string(),
                    kind: CommandKind::Retry,
                    activation_id: Some(activation.clone()),
                    driver: None,
                    at: stamp.at.clone(),
                    by: stamp.by.clone(),
                });
                if run.status == RunStatus::Failed {
                    run.status = RunStatus::Running;
                    run.ended_at = None;
                    run.detail.clear();
                }
                Ok(())
            },
            cx,
        )
    }

    /// Starts a dynamic workflow as the run `id`, whose orchestrator is the agent of `chat` where one is
    /// given: its tools answer from the first message on, since the app takes the run at once.
    pub fn start_mission(
        &mut self,
        id: &SharedString,
        mission: NewMission,
        chat: Option<OrchestratorChat>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let now = cx.now();
        let run = match chat {
            Some(chat) => mission.run_in(chat, now),
            None => mission.run(now),
        };
        self.create_run(id.clone(), run, cx)
    }

    /// Changes a run as the user asks, again over a newer copy where its driver wrote meanwhile.
    fn change_run(
        &mut self,
        id: &SharedString,
        change: impl Fn(&mut Run, &Stamp) -> Result<(), String> + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (client, id) = (self.client.clone(), id.clone());
        cx.spawn(async move |flows, cx| {
            for _ in 0..ATTEMPTS {
                let doc = read(&client, &id).await?;
                let doc = doc.ok_or("This run is no longer saved.")?;
                let run = doc.body.run().ok_or("This run is no longer saved.")?;
                let mut mine = (**run).clone();
                let stamp = flows.read_with(cx, |flows, cx| Stamp {
                    at: format::iso(flows.now(cx)),
                    by: here(cx),
                });
                let stamp = stamp.map_err(|error| error.to_string())?;
                change(&mut mine, &stamp)?;
                mine.updated_at = stamp.at;
                let write = Write {
                    id: id.clone(),
                    kind: DocKind::Run,
                    expected: Some(doc.revision),
                    body: mine.body(),
                    events: Vec::new(),
                };
                if put(&client, write, cx).await?.ok {
                    look(&flows, &id, cx).await;
                    return Ok(());
                }
            }
            Err("The run kept changing. Try again.".into())
        })
    }

    /// Asks the computer driving a run to pause it, go on, stop it, or try a step again or skip it;
    /// with `driver`, says where it goes on.
    pub fn command(
        &mut self,
        run: &SharedString,
        kind: CommandKind,
        activation: Option<String>,
        driver: Option<DriverChoice>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let id = new_id();
        self.change_run(
            run,
            move |run, stamp| {
                run.commands.push(Command {
                    id: id.to_string(),
                    kind,
                    activation_id: activation.clone(),
                    driver: driver.clone(),
                    at: stamp.at.clone(),
                    by: stamp.by.clone(),
                });
                // Its driver takes the command; a pause shows at once.
                if kind == CommandKind::Pause && run.status == RunStatus::Running {
                    run.status = RunStatus::Paused;
                }
                Ok(())
            },
            cx,
        )
    }

    /// Answers a question or an approval of a run's.
    pub fn answer(
        &mut self,
        run: &SharedString,
        question: &str,
        answers: Vec<Answer>,
        skipped: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let asked = question.to_owned();
        self.change_run(
            run,
            move |run, stamp| {
                let mut questions = run.questions.iter_mut();
                let question = questions
                    .find(|question| question.id == asked && question.pending())
                    .ok_or("This question is no longer open.")?;
                question.status = QuestionStatus::Answered;
                question.revision += 1;
                question.answers = Some(answers.clone());
                question.skipped = Some(skipped);
                question.answered_at = Some(stamp.at.clone());
                question.answered_by.clone_from(&stamp.by);
                Ok(())
            },
            cx,
        )
    }

    /// Writes, changes or deletes a note of a run's, which a dynamic workflow's orchestrator hears.
    pub fn write_note(
        &mut self,
        run: &SharedString,
        note: Written,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let (id, heard) = (new_id(), new_id());
        self.change_run(
            run,
            move |run, stamp| {
                let mut notes = run.notes.iter_mut();
                let known = notes.find(|known| Some(&known.id) == note.id.as_ref());
                let did = match known {
                    Some(known) => {
                        known.title.clone_from(&note.title);
                        known.text.clone_from(&note.text);
                        known.deleted = note.deleted.then_some(true);
                        known.revision += 1;
                        known.updated_at.clone_from(&stamp.at);
                        known.author = Author::User;
                        if note.deleted { "deleted" } else { "changed" }
                    }
                    None => {
                        run.notes.push(Note {
                            id: id[..8].to_owned(),
                            revision: 1,
                            title: note.title.clone(),
                            text: note.text.clone(),
                            author: Author::User,
                            updated_at: stamp.at.clone(),
                            deleted: None,
                        });
                        "wrote"
                    }
                };
                if run.mode == Mode::Dynamic {
                    let title = match note.title.as_str() {
                        "" => "Untitled",
                        title => title,
                    };
                    run.inbox.push(InboxItem {
                        id: heard.to_string(),
                        at: stamp.at.clone(),
                        kind: InboxKind::Note,
                        text: format!("The user {did} the note \"{title}\"."),
                        conversation_id: None,
                        message_id: None,
                    });
                }
                Ok(())
            },
            cx,
        )
    }
}
