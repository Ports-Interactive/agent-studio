use super::driver::{Choice, Folder};
use super::edit::Save;
use super::*;
use studio_domain::Provider;

pub(super) const NO_RUN: &str = "No run has that id. workflow_list lists them.";
const NO_DEF: &str = "No saved workflow has that id. workflow_list lists them.";
const WAIT_HINT: &str = "To continue with its result, call workflow_status with this id and wait: true once nothing else is left to do.";

#[derive(Deserialize)]
#[serde(
    tag = "tool",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum Tool {
    WorkflowList {},
    WorkflowRead {
        id: String,
    },
    WorkflowSave(Box<Save>),
    WorkflowRun {
        id: String,
        inputs: Option<BTreeMap<String, String>>,
        trigger: Option<String>,
        computer: Option<String>,
    },
    WorkflowStatus {
        id: String,
        wait: Option<bool>,
    },
    DynamicStart {
        goal: String,
        title: Option<String>,
        folder: Option<Folder>,
        orchestrator: Option<Choice>,
    },
}
impl Tool {
    pub fn changes(&self) -> bool {
        matches!(
            self,
            Self::WorkflowSave(_) | Self::WorkflowRun { .. } | Self::DynamicStart { .. }
        )
    }
}
pub(super) fn parse(call: &Call) -> Result<Tool, String> {
    let mut envelope = json!({"tool":call.tool});
    envelope["input"] =
        if call.input.is_null() || call.tool == "workflow_list" && call.input.is_object() {
            json!({})
        } else {
            call.input.clone()
        };
    serde_json::from_value(envelope).map_err(|e| format!("Invalid {} input: {e}", call.tool))
}
fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).expect("JSON")
}
fn list(index: &WorkflowIndex) -> String {
    let workflows=index.summaries.values().filter(|s|s.kind=="definition").map(|s|{
        json!({"id":s.id,"name":s.title,"description":s.description,"steps":s.steps,"revision":s.revision,"schedules":s.schedules,"automatic":s.automatic!=Some(false)})
    }).collect::<Vec<_>>();
    let mut runs = index
        .summaries
        .values()
        .filter(|s| s.kind == "run")
        .collect::<Vec<_>>();
    runs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let runs=runs.into_iter().map(|s|{
        let mut row=json!({"id":s.id,"title":s.title,"mode":if s.mode.as_deref()==Some("dynamic"){"dynamic"}else{"static"},"status":s.status,"updatedAt":s.updated_at});
        if !s.detail.is_empty(){row["waits"]=json!(s.detail);}
        row
    }).collect::<Vec<_>>();
    pretty(&json!({"workflows":workflows,"runs":runs}))
}
async fn start(store: &mut WorkflowStore, id: &str, run: &WorkflowRun) -> Result<(), String> {
    match store.create_run(id, run).await? {
        PutResult::Written { .. } => Ok(()),
        PutResult::Conflict(Some(doc))
            if doc.run().is_ok_and(|r| {
                r.created_by == run.created_by && r.title == run.title && r.mode == run.mode
            }) =>
        {
            Ok(())
        }
        PutResult::Conflict(_) => Err("A different run exists already.".into()),
    }
}
pub(super) async fn execute(
    host: &Host<'_>,
    documents: &mut Documents,
    call: &Call,
    action: Tool,
) -> Result<String, String> {
    let Some(store) = documents.store.as_mut().filter(|s| s.is_current()) else {
        return Err("Workflows are unavailable.".into());
    };
    let title = host.chat(&call.conversation_id).map_or("", |c| &c.title);
    let actor = json!({"kind":"agent","conversationId":call.conversation_id,"title":title});
    let id_for_run = derived_id(&format!("workflow-run:{}", call.id));
    match action {
        Tool::WorkflowList {} => Ok(list(&documents.index)),
        Tool::WorkflowRead { id } => {
            let doc = store
                .one(&id)
                .await?
                .filter(|d| d.kind == "definition")
                .ok_or(NO_DEF)?;
            let def = doc.definition()?;
            Ok(pretty(
                &json!({"id":id,"revision":doc.revision,"name":def.name,"description":def.description,"automatic":def.automatic!=Some(false),"nodes":def.graph.nodes,"edges":def.graph.edges,"issues":graph_issues(&def.graph)}),
            ))
        }
        Tool::WorkflowSave(input) => {
            input
                .save(store, actor, host.local, host.now, &call.id)
                .await
        }
        Tool::WorkflowRun {
            id,
            inputs,
            trigger,
            computer,
        } => {
            let doc = store
                .one(&id)
                .await?
                .filter(|d| d.kind == "definition")
                .ok_or(NO_DEF)?;
            let def = doc.definition()?;
            let errors = graph_issues(&def.graph)
                .into_iter()
                .filter(|i| i.blocking)
                .map(|i| i.message)
                .collect::<Vec<_>>();
            if !errors.is_empty() {
                return Err(format!(
                    "This workflow cannot run yet: {}",
                    errors.join(" ")
                ));
            }
            let preferred = host.place(computer.as_deref(), "")?.environment_id;
            let trigger = if let Some(key) = trigger.filter(|s| !s.is_empty()) {
                let node = def
                    .graph
                    .nodes
                    .iter()
                    .find(|n| n.kind == "start" && n.key == key)
                    .ok_or_else(|| format!("No trigger step has the key {key}."))?;
                Some(RunTrigger {
                    node_id: node.id.clone(),
                    kind: "manual".into(),
                    ..Default::default()
                })
            } else {
                None
            };
            let driver = RunDriverChoice {
                preferred,
                elsewhere: def.elsewhere,
                continue_on: def.continue_on,
            };
            let run = static_run(
                &doc,
                inputs.unwrap_or_default(),
                driver,
                actor,
                host.now,
                trigger,
            )?;
            start(store, &id_for_run, &run).await?;
            Ok(format!(
                "Started run {id_for_run} of \"{}\". This background run alerts the user only for questions. Tell them what came of it. {WAIT_HINT}",
                run.title
            ))
        }
        Tool::WorkflowStatus { id, .. } => {
            let (run, events) = read_status(store, &id).await?.ok_or(NO_RUN)?;
            Ok(status(host, &run, &events))
        }
        Tool::DynamicStart {
            goal,
            title,
            folder,
            orchestrator,
        } => {
            let goal = goal.trim();
            if goal.is_empty() {
                return Err("Give the workflow a goal.".into());
            }
            let location = folder
                .map(|f| host.place(f.computer.as_deref(), &f.path))
                .transpose()?
                .filter(|l| !l.path.is_empty());
            let mut choice = orchestrator.unwrap_or_default();
            if choice.provider.is_none() {
                choice.provider = Some(
                    host.chat(&call.conversation_id)
                        .map_or(Provider::Claude, |c| c.settings.provider),
                );
            }
            let mission = Mission {
                text: goal.into(),
                location,
                orchestrator: host.orchestrator(choice, None)?,
                workers: None,
            };
            let driver = RunDriverChoice {
                preferred: host.local.into(),
                ..Default::default()
            };
            let run = new_mission(
                title.as_deref().unwrap_or_default(),
                mission,
                driver,
                actor,
                host.now,
                None,
            )?;
            start(store, &id_for_run, &run).await?;
            Ok(format!(
                "Started the dynamic workflow {id_for_run} \"{}\". The user follows it under Workflows. {WAIT_HINT}",
                run.title
            ))
        }
    }
}

pub(super) async fn read_status(
    store: &mut WorkflowStore,
    id: &str,
) -> Result<Option<(WorkflowRun, Vec<WorkflowEvent>)>, String> {
    let ids = [id.to_string()];
    let Some(entry) = store
        .read(&ids, &BTreeMap::new())
        .await?
        .docs
        .pop()
        .filter(|d| d.doc.kind == "run")
    else {
        return Ok(None);
    };
    if entry.seq == 0 {
        return Ok(Some((entry.doc.run()?, vec![])));
    }
    let mut read = store
        .read(
            &ids,
            &BTreeMap::from([(id.to_string(), entry.seq.saturating_sub(40))]),
        )
        .await?;
    let Some(entry) = read.docs.pop() else {
        return Ok(None);
    };
    Ok(Some((
        entry.doc.run()?,
        read.events.remove(id).unwrap_or_default(),
    )))
}
pub(super) fn status(host: &Host<'_>, run: &WorkflowRun, events: &[WorkflowEvent]) -> String {
    let mut status = json!({"title":run.title,"mode":run.mode,"status":run.status});
    if !run.detail.is_empty() {
        status["waits"] = json!(run.detail);
    }
    if let Some(output) = &run.output {
        status["output"] = json!(output);
    }
    if run.mode == "static" {
        let names: HashMap<_, _> = run.graph.nodes.iter().map(|n| (&n.id, &n.key)).collect();
        status["steps"] = Value::Array(
            run.activations
                .iter()
                .map(|a| {
                    let name = names.get(&a.node_id).copied().unwrap_or(&a.node_id);
                    let mut step = json!({"step":name,"status":a.status});
                    if !a.scope.is_empty() {
                        step["item"] = json!(a.scope);
                    }
                    if let Some(w) = &a.wait {
                        step["waits"] = json!(w);
                    }
                    if let Some(error) = &a.error {
                        step["error"] = json!(error);
                    }
                    if let Some(chat) = &a.conversation_id {
                        step["chat"] = json!(chat);
                    }
                    if let Some(out) = &a.output {
                        let line = out
                            .text
                            .as_ref()
                            .map(|s| json!(s))
                            .or_else(|| {
                                let reference = out.reference.as_ref()?;
                                let chat = host.chat(&reference.conversation_id)?;
                                chat.messages
                                    .iter()
                                    .find(|m| m.id == reference.message_id)
                                    .map(|m| json!(m.text()))
                            })
                            .or_else(|| out.json.as_ref().map(|item| item.to_json()));
                        if let Some(line) = line {
                            step["output"] = line;
                        }
                    }
                    step
                })
                .collect(),
        );
    } else {
        status["plan"]=Value::Array(run.tasks.iter().map(|t|json!({"id":t.id,"title":t.title,"status":t.status,"dependsOn":t.depends_on,"result":t.result})).collect());
        status["agents"]=Value::Array(run.agents.iter().map(|a|{
            let mut row=json!({"chat":a.conversation_id,"title":a.title,"role":a.role,"status":a.status});
            if let Some(w)=&a.wait{row["waits"]=json!(w);}
            row
        }).collect());
        status["notes"] = Value::Array(
            run.notes
                .iter()
                .filter(|n| n.deleted != Some(true))
                .map(|n| json!({"title":n.title,"text":n.text}))
                .collect(),
        );
    }
    status["questions"] = Value::Array(
        run.questions
            .iter()
            .filter(|q| q.status == "pending")
            .map(|q| {
                Value::String(
                    q.questions
                        .iter()
                        .map(|v| text(&v["question"]))
                        .collect::<Vec<_>>()
                        .join(" / "),
                )
            })
            .collect(),
    );
    status["history"] = Value::Array(
        events[events.len().saturating_sub(40)..]
            .iter()
            .map(|e| json!({"at":e.at,"kind":e.kind,"text":e.text}))
            .collect(),
    );
    crate::WorkflowValue::from(status).pretty()
}
