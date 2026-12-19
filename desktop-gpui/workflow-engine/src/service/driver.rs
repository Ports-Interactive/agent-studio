//! Domain execution for one lease holder. Effects are released by the supervisor
//! only after the run, its intent identifiers and the event log were committed.
use super::*;
use crate::summary::{list, string, text};
use studio_domain::{Location, Message, Properties, Provider, Role, Settings, Status, iso, new_id};

mod agents;
mod calls;
mod host;
mod mission;
pub(super) mod screens;
mod state;
mod steps;
#[cfg(test)]
mod tests;
pub(super) use calls::{Choice, Folder, ToolAnswer};
pub(super) use host::{Catalogue, Host};

pub(super) enum Effect {
    Match {
        id: String,
        left: String,
        right: String,
        ignore_case: bool,
    },
    Call {
        id: String,
        method: &'static str,
        args: Value,
    },
    Create {
        id: String,
        child_id: String,
        run: Box<WorkflowRun>,
    },
}

enum StepOp {
    Condition,
    Chat {
        wait: bool,
        steering: Option<String>,
    },
    Switch(AccountSwitch),
    StartJob {
        environment: String,
        sent: bool,
    },
    Job {
        peek: bool,
    },
    Screen,
    Load {
        key: String,
    },
    Save {
        output: StepOutput,
    },
    Child,
}
struct Pending {
    step: String,
    operation: StepOp,
}

pub(super) struct Driver {
    pub id: String,
    pub run: WorkflowRun,
    pub base: WorkflowRun,
    pub revision: u64,
    pub events: Vec<WorkflowEvent>,
    pub dirty: bool,
    pub now: u64,
    pub effects: Vec<Effect>,
    mission: mission::Coordination,
    callbacks: HashMap<String, calls::Callback>,
    pub tool_answers: Vec<ToolAnswer>,
    pending: HashMap<String, Pending>,
    answers: Vec<(String, Result<Value, String>)>,
    refresh: HashSet<String>,
    last_peek: HashMap<String, u64>,
    /// Scope ids are part of the wire format. This transient index merely avoids
    /// searching every prior activation on each branch of a large loop.
    activation_ids: HashMap<String, usize>,
}

impl Driver {
    pub fn new(id: String, run: WorkflowRun, revision: u64, now: u64) -> Self {
        let mut driver = Self {
            id,
            base: run.clone(),
            run,
            revision,
            now,
            dirty: false,
            events: vec![],
            effects: vec![],
            mission: Default::default(),
            callbacks: Default::default(),
            tool_answers: vec![],
            pending: Default::default(),
            answers: vec![],
            refresh: Default::default(),
            last_peek: Default::default(),
            activation_ids: Default::default(),
        };
        driver.reindex();
        driver
    }

    fn reindex(&mut self) {
        self.activation_ids = self
            .run
            .activations
            .iter()
            .enumerate()
            .map(|(index, a)| (a.id.clone(), index))
            .collect();
    }

    pub fn absorb(&mut self, theirs: WorkflowRun, revision: u64) {
        if revision <= self.revision {
            return;
        }
        self.run = merge_run(&self.base, &self.run, &theirs);
        self.base = theirs;
        self.revision = revision;
        self.dirty = self.run != self.base || !self.events.is_empty();
        self.reindex();
    }

    pub fn change(&mut self) {
        self.dirty = true;
        self.run.updated_at = iso(self.now);
    }
    fn update(&mut self, index: usize) -> &mut Activation {
        self.change();
        let a = &mut self.run.activations[index];
        a.revision += 1;
        a
    }
    fn node(&self, index: usize) -> Option<&WorkflowNode> {
        let id = &self.run.activations[index].node_id;
        self.run.graph.nodes.iter().find(|n| n.id == *id)
    }
    fn label(&self, index: usize) -> &str {
        self.node(index).map_or("a step", WorkflowNode::label)
    }

    pub fn event(&mut self, kind: &str, message: impl Into<String>, step: Option<usize>) {
        let mut event = WorkflowEvent {
            kind: kind.into(),
            text: message.into(),
            at: iso(self.now),
            ..Default::default()
        };
        if let Some(i) = step {
            event.node_id = Some(self.run.activations[i].node_id.clone());
            event.activation_id = Some(self.run.activations[i].id.clone());
        }
        if self.run.mode == "dynamic" {
            self.mission.remember(&event);
        }
        self.events.push(event);
        self.change();
    }

    fn alert(&mut self, kind: &str, message: impl Into<String>) {
        if kind != "question" && self.run.background()
            || kind == "completed" && self.run.automatic()
        {
            return;
        }
        self.run.alerts.push(RunAlert {
            id: new_id(),
            kind: kind.into(),
            text: message.into(),
            title: self.run.title.clone(),
            at: iso(self.now),
        });
        self.run
            .alerts
            .drain(..self.run.alerts.len().saturating_sub(KEPT_ALERTS));
        self.change();
    }
    fn inbox(&mut self, kind: &str, message: impl Into<String>) {
        self.run.inbox.push(InboxItem {
            id: new_id(),
            at: iso(self.now),
            kind: kind.into(),
            text: message.into(),
            ..Default::default()
        });
        self.change();
    }

    fn notify(&mut self, method: &'static str, args: Value) {
        self.effects.push(Effect::Call {
            id: new_id(),
            method,
            args,
        });
    }
    fn register(&mut self, index: usize, operation: StepOp) -> String {
        let id = new_id();
        let step = self.run.activations[index].id.clone();
        self.pending.insert(id.clone(), Pending { step, operation });
        id
    }
    fn request(&mut self, index: usize, method: &'static str, args: Value, operation: StepOp) {
        let id = self.register(index, operation);
        self.effects.push(Effect::Call { id, method, args });
    }
    /// A pending effect can still be held by a failed write or a pause. Only
    /// commands actually emitted to the host can have a late job receipt.
    pub fn sent(&mut self, id: &str) {
        if let Some(Pending {
            operation: StepOp::StartJob { sent, .. },
            ..
        }) = self.pending.get_mut(id)
        {
            *sent = true;
        }
    }
    pub fn unconfirmed_jobs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.pending
            .iter()
            .filter_map(|(id, p)| match &p.operation {
                StepOp::StartJob {
                    environment,
                    sent: true,
                } => Some((id.as_str(), environment.as_str())),
                _ => None,
            })
    }
    pub fn answer(&mut self, id: &str, result: Result<Value, String>) {
        if self.owns_request(id) {
            self.answers.push((id.into(), result));
        }
    }
    pub fn owns_request(&self, id: &str) -> bool {
        self.pending.contains_key(id)
            || self.mission.requests.contains_key(id)
            || self.callbacks.contains_key(id)
    }
    fn busy(&self, index: usize) -> bool {
        self.pending
            .values()
            .any(|p| p.step == self.run.activations[index].id)
    }
    fn apply_answers(&mut self, host: &Host<'_>) {
        for (id, result) in std::mem::take(&mut self.answers) {
            if let Some(callback) = self.callbacks.remove(&id) {
                if let Some(request) = self.mission.requests.remove(&id) {
                    self.mission_reply(host, request, result.clone());
                }
                self.reply_to_tool(callback, result);
                continue;
            }
            if let Some(request) = self.mission.requests.remove(&id) {
                self.mission_reply(host, request, result);
                continue;
            }
            if self.run.status == "paused"
                && self
                    .pending
                    .get(&id)
                    .is_some_and(|p| matches!(p.operation, StepOp::Condition))
            {
                self.answers.push((id, result));
                continue;
            }
            let Some(pending) = self.pending.remove(&id) else {
                continue;
            };
            let Some(&index) = self.activation_ids.get(&pending.step) else {
                continue;
            };
            if self.run.activations[index].status != "running" {
                if let StepOp::StartJob { environment, .. } = pending.operation
                    && let Ok(reply) = result
                    && let Some(job) = screens::receipt(&reply)
                {
                    self.stop_job(&CommandJob {
                        environment_id: environment,
                        id: job,
                    });
                }
                continue;
            }
            if let Err(error) = self.apply_answer(host, index, pending.operation, result) {
                self.fail(host, index, error);
            }
        }
    }

    fn apply_answer(
        &mut self,
        host: &Host<'_>,
        index: usize,
        operation: StepOp,
        result: Result<Value, String>,
    ) -> Result<(), String> {
        match operation {
            StepOp::Condition => {
                let holds = result?
                    .as_bool()
                    .ok_or("The condition could not be evaluated.")?;
                let input = self.run.activations[index]
                    .input
                    .clone()
                    .unwrap_or_default();
                self.finish(host, index, input, if holds { "true" } else { "false" });
            }
            StepOp::Job { peek } => self.accept_output(host, index, peek, result)?,
            StepOp::StartJob { environment, .. } => {
                let id =
                    screens::receipt(&result?).ok_or("The command did not return a job id.")?;
                let step = self.update(index);
                step.job = Some(CommandJob {
                    environment_id: environment,
                    id,
                });
                step.resume = None;
            }
            StepOp::Screen => {
                let answer = result?;
                let output = screen_output(&answer)?;
                self.finish(host, index, output, "out");
            }
            StepOp::Load { key } => {
                let value = screens::load(result?, &key)?;
                let text = value.as_deref().map(value_text).unwrap_or_default();
                self.finish(
                    host,
                    index,
                    StepOutput {
                        text: Some(text),
                        json: value,
                        ..Default::default()
                    },
                    "out",
                );
            }
            StepOp::Save { output } => {
                result?;
                self.finish(host, index, output, "out");
            }
            StepOp::Chat { wait, steering } => {
                let answer = result?;
                if !wait {
                    self.finish(host, index, plain(""), "out");
                    return Ok(());
                }
                let reply = steering
                    .or_else(|| string(&answer["replyId"]))
                    .filter(|id| crate::validation::uuid(id))
                    .ok_or("The chat did not return a reply id.")?;
                let step = self.update(index);
                step.reply_id = Some(reply);
                step.resume = None;
                let chat = step.conversation_id.clone();
                if let Some(id) = chat {
                    self.settle_agent(&id, "running", None);
                }
            }
            StepOp::Switch(change) => {
                result?;
                self.switched(host, index, change)?;
            }
            StepOp::Child => {
                let id = self.run.activations[index]
                    .child_run_id
                    .clone()
                    .ok_or("The child workflow is missing.")?;
                if let Err(error) = result {
                    self.run.children.retain(|c| c.run_id != id);
                    self.change();
                    return Err(error);
                }
                let child = self
                    .run
                    .children
                    .iter()
                    .find(|c| c.run_id == id)
                    .ok_or("The child workflow is missing.")?;
                let title = child.title.clone();
                let wait = child.wait;
                self.event("workflow", format!("Started {title}"), Some(index));
                self.events
                    .last_mut()
                    .unwrap()
                    .extra
                    .insert("runId".into(), json!(id));
                if wait {
                    self.wait(index, "child", format!("Waiting for {title}"), None);
                } else {
                    self.finish(
                        host,
                        index,
                        StepOutput {
                            text: Some(id.clone()),
                            json: Some(json!({"runId":id}).into()),
                            ..Default::default()
                        },
                        "out",
                    );
                }
            }
        }
        Ok(())
    }

    pub fn tick(&mut self, host: &Host<'_>) {
        self.now = host.now;
        self.refresh.clear();
        self.commands(host);
        self.apply_answers(host);
        if self.run.active() {
            self.watch_questions(host);
        }
        if self.run.status == "running" && self.run.mode == "static" {
            self.tick_static(host);
            self.update_detail();
        } else if self.run.active() && self.run.mode == "dynamic" {
            self.tick_mission(host);
        }
    }

    pub fn commands(&mut self, host: &Host<'_>) {
        let handled = self.run.handled.iter().collect::<HashSet<_>>();
        let commands = self
            .run
            .commands
            .iter()
            .filter(|c| !handled.contains(&c.id))
            .cloned()
            .collect::<Vec<_>>();
        for command in commands {
            self.run.handled.push(command.id);
            self.change();
            match command.kind.as_str() {
                "pause" if self.run.active() => {
                    self.run.status = "paused".into();
                    self.run.detail = "Paused".into();
                    self.event("command", "Paused", None);
                }
                "resume" if self.run.status == "paused" => {
                    self.run.status = "running".into();
                    self.run.detail.clear();
                    self.event("command", "Resumed", None);
                    if self.run.mode == "dynamic" {
                        self.inbox("command", "The user resumed the workflow.");
                    }
                }
                "stop" if self.run.active() => self.stop(host, "Stopped".into(), "stopped"),
                "driver" if let Some(driver) = command.driver => {
                    let name = host.name(&driver.preferred);
                    self.run.driver = driver;
                    self.event("command", format!("Runs on {name}"), None);
                }
                "skip" | "retry" => {
                    let Some(&index) = command
                        .activation_id
                        .as_ref()
                        .and_then(|id| self.activation_ids.get(id))
                    else {
                        continue;
                    };
                    if !matches!(
                        self.run.activations[index].status.as_str(),
                        "failed" | "waiting" | "stopped"
                    ) {
                        continue;
                    }
                    if let Some(q) =
                        self.run.questions.iter_mut().find(|q| {
                            q.activation_id == command.activation_id && q.status == "pending"
                        })
                    {
                        q.status = "cancelled".into();
                        q.revision += 1;
                    }
                    if command.kind == "retry" {
                        let step = self.update(index);
                        step.status = "queued".into();
                        step.error = None;
                        step.attempts = 0;
                        step.ended_at = None;
                        step.wait = None;
                        step.wait_for = None;
                        step.wait_until = None;
                        step.job = None;
                        step.reply_id = None;
                        self.event(
                            "command",
                            format!("Retrying {}", self.label(index)),
                            Some(index),
                        );
                    } else {
                        self.event(
                            "command",
                            format!("Skipped {}", self.label(index)),
                            Some(index),
                        );
                        self.finish(host, index, plain(""), "out");
                    }
                    if self.run.status == "failed" {
                        self.run.status = "running".into();
                        self.run.ended_at = None;
                        self.run.detail.clear();
                    }
                }
                _ => {}
            }
        }
    }

    fn stop(&mut self, host: &Host<'_>, message: String, status: &str) {
        self.run.status = status.into();
        let now = iso(self.now);
        self.run.ended_at = Some(now.clone());
        self.run.detail = if status == "failed" {
            message.clone()
        } else {
            String::new()
        };
        let mut jobs = vec![];
        for a in &mut self.run.activations {
            if active(a) {
                if a.status == "running"
                    && let Some(job) = &a.job
                {
                    jobs.push(job.clone());
                }
                a.status = "stopped".into();
                a.revision += 1;
                a.ended_at = Some(now.clone());
            }
        }
        for job in jobs {
            self.stop_job(&job);
        }
        let mut stop = vec![];
        let dynamic = self.run.mode == "dynamic";
        for a in &mut self.run.agents {
            if matches!(a.status.as_str(), "running" | "waiting") {
                if (!dynamic || a.external != Some(true))
                    && host.chat(&a.conversation_id).is_some_and(replying)
                {
                    stop.push(a.conversation_id.clone());
                }
                a.status = "stopped".into();
                a.revision += 1;
                a.ended_at = Some(now.clone());
            }
        }
        for id in stop {
            self.notify("stopChat", json!({"conversationId":id}));
        }
        for session in &mut self.run.sessions {
            session.ended_at.get_or_insert_with(|| now.clone());
        }
        for q in &mut self.run.questions {
            if q.status == "pending" {
                q.status = "cancelled".into();
                q.revision += 1;
            }
        }
        for timer in &mut self.run.timers {
            if timer.status == "pending" {
                timer.status = "cancelled".into();
            }
        }
        self.close_chats();
        if status == "failed" {
            self.alert("failed", message.clone());
        }
        self.event(status, message, None);
    }

    fn close_chats(&mut self) {
        for agent in &self.run.agents {
            if agent.role == "orchestrator" || self.run.owns(agent) {
                self.effects.push(Effect::Call{id:new_id(),method:"releaseChat",args:json!({"conversationId":agent.conversation_id,"closed":agent.role!="orchestrator"})});
            }
        }
    }

    fn watch_questions(&mut self, host: &Host<'_>) {
        for i in 0..self.run.agents.len() {
            let agent = &self.run.agents[i];
            let live = matches!(agent.status.as_str(), "running" | "waiting");
            let reply = host
                .chat(&agent.conversation_id)
                .and_then(|c| c.messages.last())
                .filter(|m| live && m.running());
            let requests = reply.map_or_else(Vec::new, |m| open_requests(m));
            let asking = requests.first().map(|(_, text)| text.clone());
            if asking != agent.asking {
                self.run.agents[i].asking = asking;
                self.run.agents[i].revision += 1;
                self.change();
            }
            for (key, question) in requests {
                let token = format!("ask:{}:{key}", reply.unwrap().id);
                if self.run.handled.contains(&token) {
                    continue;
                }
                self.run.handled.push(token);
                let agent = self.run.agents[i].clone();
                if self.run.owns(&agent) {
                    self.alert("question", format!("{}: {question}", agent.title));
                }
                let step = agent
                    .activation_id
                    .as_ref()
                    .and_then(|id| self.activation_ids.get(id))
                    .copied();
                self.event(
                    "question",
                    format!("{} asks: {question}", agent.title),
                    step,
                );
                let event = self.events.last_mut().unwrap();
                event.conversation_id = Some(agent.conversation_id);
                event.task_id = agent.task_id;
            }
        }
    }
}

fn active(a: &Activation) -> bool {
    matches!(a.status.as_str(), "queued" | "running" | "waiting")
}
fn replying(chat: &Chat) -> bool {
    chat.messages.last().is_some_and(|m| m.running())
}
fn plain(text: impl Into<String>) -> StepOutput {
    StepOutput {
        text: Some(text.into()),
        ..Default::default()
    }
}
fn structured(value: Value) -> StepOutput {
    StepOutput {
        text: Some(crate::tree::format(&value, crate::tree::Style::Pretty)),
        json: Some(value.into()),
        ..Default::default()
    }
}

fn screen_output(answer: &Value) -> Result<StepOutput, String> {
    if answer["exitCode"] != 0 {
        let error = text(&answer["stderr"]).trim();
        return Err(if error.is_empty() {
            format!("The action ended with code {}.", answer["exitCode"])
        } else {
            error.into()
        });
    }
    let stdout = text(&answer["stdout"]);
    Ok(StepOutput {
        text: Some(stdout.into()),
        json: crate::tree::read(stdout).ok().map(Into::into),
        ..Default::default()
    })
}

fn open_requests(reply: &Message) -> Vec<(String, String)> {
    let mut requests = vec![];
    for q in reply
        .list("questions")
        .iter()
        .filter(|q| q["status"] == "pending")
    {
        let body = &q["questions"][0]["question"];
        let label = if q["planApproval"] == true {
            "A plan to approve".into()
        } else {
            string(body)
                .or_else(|| string(&body["text"]))
                .unwrap_or_else(|| "A question".into())
        };
        requests.push((format!("q:{}", text(&q["id"])), label));
    }
    for q in reply
        .list("elicitations")
        .iter()
        .filter(|q| q["status"] == "pending")
    {
        requests.push((format!("e:{}", text(&q["id"])), "A form to fill in".into()));
    }
    requests
}
