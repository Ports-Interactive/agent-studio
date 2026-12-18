//! Only the native host's registered provider calls are authoritative. Broadcast
//! payloads wake this service but never authorize an edit or supply tool input.
use super::driver::{Catalogue, Driver, Host, ToolAnswer};
use super::*;
use crate::{store::host_call, summary::text};
use serde::Deserialize;
use tokio::task::JoinHandle;

mod edit;
mod general;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Binding {
    run_id: String,
    role: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Call {
    id: String,
    run_id: String,
    conversation_id: String,
    connection_id: Option<String>,
    tool: String,
    input: Value,
    mission: Option<Binding>,
}
impl Call {
    fn general(&self) -> bool {
        matches!(
            self.tool.as_str(),
            "workflow_list"
                | "workflow_read"
                | "workflow_save"
                | "workflow_run"
                | "workflow_status"
                | "dynamic_start"
        )
    }
    fn owner(&self) -> Option<&str> {
        self.mission
            .as_ref()
            .filter(|m| m.role == "orchestrator")
            .map(|m| m.run_id.as_str())
    }
}
enum Stage {
    Ready,
    Working,
    Wait {
        run_id: String,
        seen: bool,
        missing: Option<u64>,
    },
    Answer(Result<String, String>),
    Sending {
        task: JoinHandle<Result<Value, String>>,
        answer: Result<String, String>,
    },
}
struct Record {
    call: Call,
    since: u64,
    stage: Stage,
}
#[derive(Default)]
pub(super) struct Tools {
    calls: BTreeMap<String, Record>,
    order: Vec<String>,
    signals: Vec<String>,
    synced: Option<u64>,
}
impl Tools {
    pub fn poke(&mut self, signal: &Value) {
        if let Some(id) = signal["id"]
            .as_str()
            .filter(|id| crate::validation::uuid(id))
        {
            self.signals.push(id.into());
        }
        self.synced = None;
    }
    async fn refresh(&mut self, context: &Context) -> Result<(), String> {
        let now = millis();
        let mut sent = vec![];
        for (id, record) in &mut self.calls {
            if let Stage::Sending { task, answer } = &mut record.stage
                && task.is_finished()
            {
                if matches!(task.await, Ok(Ok(_))) {
                    sent.push(id.clone());
                } else {
                    // A failed IPC acknowledgement must never execute the tool a
                    // second time. Retry its result only if the host still wants it.
                    record.stage = Stage::Answer(std::mem::replace(answer, Ok(String::new())));
                    self.synced = None;
                }
            }
        }
        for id in sent {
            self.calls.remove(&id);
        }
        self.order.retain(|id| self.calls.contains_key(id));
        if self
            .synced
            .is_some_and(|at| self.calls.is_empty() || now.saturating_sub(at) < REFRESH_MS)
        {
            return Ok(());
        }
        let pending = host_call(
            &context.platform.client,
            "pending_workflow_calls",
            json!({}),
        )
        .await?;
        let mut waiting = studio_domain::decode::<Vec<Call>>(pending)?;
        let rank: HashMap<_, _> = self
            .signals
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        waiting.sort_by_key(|c| rank.get(&c.id).copied().unwrap_or(usize::MAX));
        let current = waiting.iter().map(|c| &c.id).collect::<HashSet<_>>();
        self.calls.retain(|id, record| {
            current.contains(id) || matches!(record.stage, Stage::Sending { .. })
        });
        self.order.retain(|id| self.calls.contains_key(id));
        for call in waiting {
            if self.calls.contains_key(&call.id) {
                continue;
            }
            self.order.push(call.id.clone());
            self.calls.insert(
                call.id.clone(),
                Record {
                    call,
                    since: now,
                    stage: Stage::Ready,
                },
            );
        }
        self.signals.clear();
        self.synced = Some(now);
        Ok(())
    }
    pub async fn process(
        &mut self,
        context: &Context,
        service: &mut Documents,
        catalogue: &Catalogue,
    ) -> Result<(), String> {
        self.refresh(context).await?;
        if self.calls.is_empty() {
            return Ok(());
        }
        let now = service.now();
        let host = Host::new(&context.world, context.environment(), catalogue, now);
        let mut changed = false;
        for id in &self.order {
            let Some(record) = self.calls.get_mut(id) else {
                continue;
            };
            let call = &record.call;
            if matches!(record.stage, Stage::Ready) {
                if !crate::validation::uuid(&call.conversation_id)
                    || !crate::validation::uuid(&call.run_id)
                    || !crate::validation::uuid(&call.id)
                {
                    record.stage = Stage::Answer(Err("Invalid workflow caller.".into()));
                    continue;
                }
                if !host.world.chats.contains_key(&call.conversation_id) {
                    if millis().saturating_sub(record.since) >= 5_000 {
                        record.stage =
                            Stage::Answer(Err("This chat is no longer available.".into()));
                    }
                    continue;
                }
                if !call.general() {
                    if call.owner().is_none() {
                        record.stage = Stage::Answer(Err(
                            "Only a dynamic workflow's orchestrator uses these tools.".into(),
                        ));
                    }
                    continue;
                }
                match general::parse(call) {
                    Ok(general::Tool::WorkflowStatus {
                        id,
                        wait: Some(true),
                    }) => {
                        record.stage = Stage::Wait {
                            run_id: id,
                            seen: false,
                            missing: None,
                        };
                    }
                    Ok(action) => {
                        let edit = action.changes();
                        let result = general::execute(&host, service, call, action).await;
                        changed |= edit && result.is_ok();
                        record.stage = Stage::Answer(result);
                    }
                    Err(e) => record.stage = Stage::Answer(Err(e)),
                }
            }
            if let Stage::Wait {
                run_id,
                seen,
                missing,
            } = &mut record.stage
            {
                if service
                    .index
                    .summaries
                    .get(run_id)
                    .is_some_and(WorkflowSummary::active)
                {
                    *seen = true;
                    *missing = None;
                    continue;
                }
                let Some(store) = service.store.as_mut().filter(|s| s.is_current()) else {
                    continue;
                };
                if !crate::validation::uuid(run_id) {
                    record.stage = Stage::Answer(Err(general::NO_RUN.into()));
                    continue;
                }
                match general::read_status(store, run_id).await {
                    Ok(Some((run, _))) if run.active() => {
                        *seen = true;
                        *missing = None;
                    }
                    Ok(Some((run, events))) => {
                        record.stage = Stage::Answer(Ok(general::status(&host, &run, &events)))
                    }
                    Ok(None) => {
                        let first = *missing.get_or_insert(now);
                        if now.saturating_sub(first) >= 60_000 {
                            record.stage = Stage::Answer(Err(if *seen {
                                "This run is no longer saved."
                            } else {
                                general::NO_RUN
                            }
                            .into()));
                        }
                    }
                    Err(_) => {} // retain the wait across a temporary outage
                }
            }
        }
        self.deliver(context);
        if changed {
            service.refresh(context).await?;
        }
        Ok(())
    }
    pub async fn definitions(&mut self, store: &mut WorkflowStore) -> HashMap<String, WorkflowDoc> {
        let mut definitions = HashMap::new();
        for record in self.calls.values_mut() {
            if !matches!(record.stage, Stage::Ready)
                || record.call.tool != "dynamic_run_workflow"
                || !text(&record.call.input["goal"]).trim().is_empty()
            {
                continue;
            }
            let id = text(&record.call.input["id"]).trim();
            if !crate::validation::uuid(id) || definitions.contains_key(id) {
                continue;
            }
            match store.one(id).await {
                Ok(Some(doc)) => {
                    definitions.insert(id.to_owned(), doc);
                }
                Ok(None) => {}
                Err(e) => record.stage = Stage::Answer(Err(e)),
            }
        }
        definitions
    }
    pub fn run_calls(
        &mut self,
        host: &Host<'_>,
        driver: &mut Driver,
        definitions: &HashMap<String, WorkflowDoc>,
    ) {
        for id in &self.order {
            let Some(record) = self.calls.get_mut(id) else {
                continue;
            };
            if !matches!(record.stage, Stage::Ready) {
                continue;
            }
            let call = &mut record.call;
            if call.general() || call.owner() != Some(&driver.id) {
                continue;
            }
            if !driver.run.sessions.iter().any(|s| {
                s.ended_at.is_none()
                    && s.conversation_id == call.conversation_id
                    && s.environment_id == host.local
            }) {
                record.stage = Stage::Answer(Err(
                    "This session no longer orchestrates this dynamic workflow.".into(),
                ));
                continue;
            }
            let def = definitions.get(text(&call.input["id"]).trim());
            driver.mission_call(host, &call.id, &call.tool, call.input.take(), def);
            record.stage = Stage::Working;
        }
    }
    pub fn committed(&mut self, driver: &mut Driver) {
        for ToolAnswer { id, result } in std::mem::take(&mut driver.tool_answers) {
            if let Some(record) = self.calls.get_mut(&id) {
                record.stage = Stage::Answer(result);
            }
        }
    }
    pub fn check_owners(&mut self, index: &WorkflowIndex, owned: impl Fn(&str) -> bool) {
        for record in self.calls.values_mut() {
            if !matches!(record.stage, Stage::Ready | Stage::Working) || record.call.general() {
                continue;
            }
            let Some(id) = record.call.owner() else {
                continue;
            };
            if owned(id) {
                continue;
            }
            let ended = index.summaries.get(id).filter(|s| !s.active());
            if ended.is_none() && millis().saturating_sub(record.since) < 5_000 {
                continue;
            }
            let error=ended.and_then(|s|s.status.as_ref()).map_or_else(
                ||"This dynamic workflow continues on another computer. This session no longer orchestrates it.".into(),
                |status|format!("This dynamic workflow has ended ({status})."));
            record.stage = Stage::Answer(Err(error));
        }
    }
    pub fn deliver(&mut self, context: &Context) {
        for record in self.calls.values_mut() {
            if !matches!(record.stage, Stage::Answer(_)) {
                continue;
            }
            let call = &record.call;
            let Stage::Answer(result) = std::mem::replace(&mut record.stage, Stage::Working) else {
                unreachable!()
            };
            let mut args = json!({"id":call.id,"runId":call.run_id,"connectionId":call.connection_id,"error":result.is_err()});
            args["text"] = result.as_ref().unwrap_or_else(|e| e).clone().into();
            let client = context.platform.client.clone();
            record.stage = Stage::Sending {
                task: tokio::spawn(async move {
                    host_call(&client, "answer_workflow_call", args).await
                }),
                answer: result,
            };
        }
    }
}
