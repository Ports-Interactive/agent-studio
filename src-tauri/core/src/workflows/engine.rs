//! The workflow engine: the port of src/lib/workflow-engine.ts, by which a
//! window drove runs before the app took it over (docs/decisions/one-core.md), and by which the
//! browser tests' pages still do. Change both together. The computer holding a run's lease
//! (`supervisor.rs`) advances it through a `Driver`, which keeps the run in memory, moves it on at
//! every tick and writes it back with compare-and-set, merging what others wrote meanwhile.
//! Everything a run does to chats, accounts, screens and computers goes through a `Host`.
mod steps;

#[cfg(test)]
pub(super) use steps::until_time;

use super::{
    chat::Chat,
    host::{Host, Writer, Written},
    js,
    merge::merge_run,
    model::{
        self, config, read_run, trigger_of, Activation, Actor, Agent, AgentChoice, AgentStatus,
        Alert, AlertKind, CommandKind, Definition, DriverChoice, EventInput, Fired, InboxItem,
        InboxKind, Made, Mission, Mode, Node, Output, Role, Run, RunStatus, Stage, StartConfig,
        TimerStatus, TriggerKind, KEPT_ALERTS,
    },
};
use crate::sends::places::Place;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

const MINUTE: i64 = 60_000;

/// Why a step did not go on.
#[derive(Debug)]
pub(super) enum Halt {
    /// The step failed, which its retries, its error port or the run's end answer.
    Failed(String),
    /// The run could not be written now: the step starts again once it can be, having done nothing.
    Unsaved(String),
}
impl From<String> for Halt {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}
impl From<&str> for Halt {
    fn from(error: &str) -> Self {
        Self::Failed(error.into())
    }
}

pub struct Driver {
    pub id: String,
    pub run: Run,
    pub revision: u64,
    /// How many history entries it has written, so views showing its run read them.
    pub written: u64,
    /// Set when the run's document is gone from the store.
    pub removed: bool,
    /// Set by the supervisor while its lease is unconfirmed: nothing new starts.
    pub suspended: bool,
    pub host: Arc<dyn Host>,
    writer: Arc<dyn Writer>,
    /// The copy last written or read, which a conflicting write merges against.
    base: Value,
    events: Vec<EventInput>,
    /// History this driver recorded lately, for the orchestrator's state.
    recent: Vec<EventInput>,
    dirty: bool,
    /// Whether each computer an agent of it runs on was online when last looked at.
    pub(super) online: HashMap<String, bool>,
}

impl Driver {
    pub fn new(
        id: String,
        run: Run,
        revision: u64,
        host: Arc<dyn Host>,
        writer: Arc<dyn Writer>,
    ) -> Self {
        Self {
            id,
            base: run.body(),
            run,
            revision,
            written: 0,
            removed: false,
            suspended: false,
            host,
            writer,
            events: Vec::new(),
            recent: Vec::new(),
            dirty: false,
            online: HashMap::new(),
        }
    }

    pub fn now(&self) -> i64 {
        self.host.now()
    }
    /// The time, as a run writes it.
    pub fn at(&self) -> String {
        js::iso(self.now())
    }
    /// Marks the run changed, for the next write.
    pub fn change(&mut self) {
        self.dirty = true;
        self.run.updated_at = self.at();
    }
    pub fn event(&mut self, event: EventInput) {
        let event = EventInput {
            at: Some(self.at()),
            ..event
        };
        self.recent.push(event.clone());
        self.recent.drain(..self.recent.len().saturating_sub(50));
        self.events.push(event);
        self.change();
    }
    pub fn recent(&self) -> &[EventInput] {
        &self.recent
    }
    /// The events no write took to the store yet.
    pub fn unwritten(&self) -> bool {
        self.dirty || !self.events.is_empty()
    }
    pub fn alert(&mut self, kind: AlertKind, text: impl Into<String>) {
        // A run working in the background for the chat or run that started it, as a sub-agent
        // works, tells you only what it asks you (requested 2026-12-01): that chat or run hears its
        // end, and its Notify steps stay in its history.
        if kind != AlertKind::Question && self.run.background() {
            return;
        }
        // A run a trigger or schedule started tells you what it asks, what its Notify steps say
        // and that it failed, never only that it ended (requested 2026-12-03): nobody waits for it.
        if kind == AlertKind::Completed && self.run.automatic() {
            return;
        }
        let alert = Alert {
            id: self.host.new_id(),
            kind,
            title: self.run.title.clone(),
            text: text.into(),
            at: self.at(),
        };
        let alerts = &mut self.run.alerts;
        alerts.push(alert);
        alerts.drain(..alerts.len().saturating_sub(KEPT_ALERTS));
        self.change();
    }

    /// Takes in a newer copy someone else wrote: answers, commands, notes.
    pub fn absorb(&mut self, theirs: &Run, revision: u64) {
        if revision <= self.revision {
            return;
        }
        self.take(theirs.body(), revision);
    }
    fn take(&mut self, theirs: Value, revision: u64) {
        let merged = merge_run(&self.base, &self.run.body(), &theirs);
        if let Ok(run) = serde_json::from_value(merged) {
            self.run = run;
        }
        self.base = theirs;
        self.revision = revision;
        self.dirty = true;
    }

    /// Writes what changed, merging over anything written meanwhile.
    pub fn flush(&mut self) -> Result<(), String> {
        while self.unwritten() && !self.removed {
            let body = self.run.body();
            match self
                .writer
                .put(&self.id, self.revision, &body, &self.events)?
            {
                Written::Kept(revision) => {
                    self.written += self.events.len() as u64;
                    self.events.clear();
                    self.dirty = false;
                    self.base = body;
                    self.revision = revision;
                }
                Written::Newer(current) => {
                    let theirs = current
                        .and_then(|(body, revision)| Some((read_run(&body)?.body(), revision)));
                    match theirs {
                        Some((theirs, revision)) => self.take(theirs, revision),
                        None => self.removed = true,
                    }
                }
            }
        }
        Ok(())
    }

    /// Advances the run once: commands, then its steps or its orchestrator.
    pub fn tick(&mut self) -> Result<(), String> {
        if self.removed {
            return Ok(());
        }
        self.apply_commands();
        if self.run.status.active() {
            self.watch_questions();
        }
        if !self.suspended && self.run.status == RunStatus::Running {
            match self.run.mode {
                Mode::Static => self.tick_static()?,
                Mode::Dynamic => super::mission::tick(self)?,
            }
        }
        if self.run.mode == Mode::Static {
            self.update_detail();
        }
        self.flush()
    }

    // ---- Commands ---------------------------------------------------------------------------------

    fn apply_commands(&mut self) {
        let commands: Vec<model::Command> = self
            .run
            .commands
            .iter()
            .filter(|command| !self.run.handled.contains(&command.id))
            .cloned()
            .collect();
        for command in commands {
            if self.run.handled.contains(&command.id) {
                continue;
            }
            self.run.handled.push(command.id.clone());
            self.change();
            let told = |text: &str| EventInput::new("command", text);
            match command.kind {
                CommandKind::Pause => {
                    // The page that sends a pause shows it at once, on the very copy this driver
                    // holds where it drives the run, so a run paused without its detail still has
                    // its pause recorded.
                    let run = &mut self.run;
                    if run.status == RunStatus::Running
                        || run.status == RunStatus::Paused && run.detail != "Paused"
                    {
                        run.status = RunStatus::Paused;
                        run.detail = "Paused".into();
                        self.event(told("Paused"));
                    }
                }
                CommandKind::Resume => {
                    if self.run.status == RunStatus::Paused {
                        self.run.status = RunStatus::Running;
                        self.run.detail.clear();
                        self.event(told("Resumed"));
                        if self.run.mode == Mode::Dynamic {
                            self.inbox(InboxKind::Command, "The user resumed the workflow.", None);
                        }
                    }
                }
                CommandKind::Stop => {
                    if self.run.status.active() {
                        self.stop("Stopped", false);
                    }
                }
                CommandKind::Driver => {
                    // Where the run continues: the computer it prefers and those that may take
                    // over.
                    if let Some(driver) = command.driver {
                        let name = self.computer_name(&driver.preferred);
                        self.run.driver = driver;
                        let name = name.unwrap_or_else(|| "another computer".into());
                        self.event(told(&format!("Runs on {name}")));
                    }
                }
                CommandKind::Retry | CommandKind::Skip => self.apply_to_step(&command),
            }
        }
    }

    fn apply_to_step(&mut self, command: &model::Command) {
        let Some(activation) = command
            .activation_id
            .as_deref()
            .and_then(|id| self.activation(id))
        else {
            return;
        };
        if !matches!(
            activation.status,
            Stage::Failed | Stage::Waiting | Stage::Stopped
        ) {
            return;
        }
        let (id, node, label) = (
            activation.id.clone(),
            activation.node_id.clone(),
            self.label(activation),
        );
        let told = |text: String| EventInput::new("command", text).about("nodeId", &node);
        if command.kind == CommandKind::Retry {
            self.update(&id, |activation| {
                activation.status = Stage::Queued;
                activation.error = None;
                activation.attempts = 0;
                activation.wait = None;
                activation.wait_for = None;
                activation.wait_until = None;
            });
            self.event(told(format!("Retrying {label}")));
        } else {
            self.event(told(format!("Skipped {label}")));
            self.finish(&id, Output::text(""), "out");
        }
        if self.run.status == RunStatus::Failed {
            self.run.status = RunStatus::Running;
            self.run.ended_at = None;
            self.run.detail.clear();
        }
    }

    /// Ends the run as stopped, or failed, stopping its replies.
    pub fn stop(&mut self, text: &str, failed: bool) {
        let at = self.at();
        let status = if failed {
            RunStatus::Failed
        } else {
            RunStatus::Stopped
        };
        self.run.status = status;
        self.run.ended_at = Some(at.clone());
        self.run.detail = if failed { text.into() } else { String::new() };
        let open: Vec<(String, Option<model::Job>)> = self
            .run
            .activations
            .iter()
            .filter(|activation| activation.status.open())
            .map(|activation| {
                let running = activation.status == Stage::Running;
                (
                    activation.id.clone(),
                    activation.job.clone().filter(|_| running),
                )
            })
            .collect();
        for (id, job) in open {
            // A command still running ends with everything it started.
            if let Some(job) = job {
                let _ = self
                    .host
                    .stop_command(&job.environment_id, &self.id, &job.id);
            }
            self.update(&id, |activation| {
                activation.status = Stage::Stopped;
                activation.ended_at = Some(at.clone());
            });
        }
        for agent in &mut self.run.agents {
            if !agent.status.live() {
                continue;
            }
            let replying = self
                .host
                .chat(&agent.conversation_id)
                .is_some_and(|chat| chat.running().is_some());
            if replying {
                let _ = self.host.stop_chat(&agent.conversation_id);
            }
            agent.status = AgentStatus::Stopped;
            agent.ended_at = Some(at.clone());
            agent.revision += 1;
        }
        for session in &mut self.run.sessions {
            session.ended_at.get_or_insert_with(|| at.clone());
        }
        for question in &mut self.run.questions {
            if question.pending() {
                question.cancel();
            }
        }
        for timer in &mut self.run.timers {
            if timer.status == TimerStatus::Pending {
                timer.status = TimerStatus::Cancelled;
            }
        }
        self.close_chats();
        self.event(EventInput::new(status.word(), text));
        // A run you stopped needs no alert.
        if failed {
            self.alert(AlertKind::Failed, text);
        }
        self.change();
    }

    /// Lets go of the chats of a run that ended: their processes, and what the work of the chats it
    /// started held on their computers, which they keep between their replies while the run goes on
    /// (docs/promises/reservations.md). An orchestrator's chat, and a chat of yours a dynamic
    /// workflow wrote to, stay yours and keep theirs.
    pub fn close_chats(&self) {
        for agent in &self.run.agents {
            if agent.role == Role::Orchestrator {
                self.host.release(&agent.conversation_id, false);
            } else if self.run.owns_chat(agent) {
                self.host.release(&agent.conversation_id, true);
            }
        }
    }

    /// An item the orchestrator hears with its next turn, and the chat and message it tells of.
    pub fn inbox(&mut self, kind: InboxKind, text: impl Into<String>, about: Option<(&str, &str)>) {
        let item = InboxItem {
            id: self.host.new_id(),
            at: self.at(),
            kind,
            text: text.into(),
            conversation_id: about.map(|(chat, _)| chat.into()),
            message_id: about
                .map(|(_, message)| message.into())
                .filter(|id: &String| !id.is_empty()),
        };
        self.run.inbox.push(item);
        self.change();
    }

    /// What the chats of its agents ask you: each agent's open question, which lists and the run
    /// show until it is answered, and one alert for each, under the workflow. Its chats raise none
    /// of their own.
    fn watch_questions(&mut self) {
        for index in 0..self.run.agents.len() {
            let agent = &self.run.agents[index];
            let chat = if agent.status.live() {
                self.host.chat(&agent.conversation_id)
            } else {
                None
            };
            let reply = chat.as_ref().and_then(Chat::running);
            let reply = reply.and_then(|reply| reply["id"].as_str());
            let asks = chat.as_ref().map(Chat::requests).unwrap_or_default();
            for ask in &asks {
                let key = format!("ask:{}:{}", reply.unwrap_or_default(), ask.key);
                if self.run.handled.contains(&key) {
                    continue;
                }
                self.run.handled.push(key);
                let agent = &self.run.agents[index];
                let title = agent.title.clone();
                let mut asked = EventInput::new("question", format!("{title} asks: {}", ask.text))
                    .about("conversationId", &agent.conversation_id);
                if let Some(task) = &agent.task_id {
                    asked = asked.about("taskId", task);
                }
                let step = agent
                    .activation_id
                    .as_deref()
                    .and_then(|id| self.activation(id));
                if let Some(step) = step {
                    asked = asked
                        .about("nodeId", &step.node_id)
                        .about("activationId", &step.id);
                }
                // A chat of yours alerts for itself.
                if self.run.owns_chat(agent) {
                    self.alert(AlertKind::Question, format!("{title}: {}", ask.text));
                }
                self.event(asked);
            }
            let asking = asks.into_iter().next().map(|ask| ask.text);
            let agent = &mut self.run.agents[index];
            if asking == agent.asking {
                continue;
            }
            agent.asking = asking;
            agent.revision += 1;
            self.change();
        }
    }

    // ---- What the engine's parts share --------------------------------------------------------------

    pub fn activation(&self, id: &str) -> Option<&Activation> {
        self.run
            .activations
            .iter()
            .rev()
            .find(|activation| activation.id == id)
    }
    /// The name of an activation's step.
    fn label(&self, activation: &Activation) -> String {
        self.run
            .graph
            .node(&activation.node_id)
            .map(Node::name)
            .filter(|name| !name.is_empty())
            .unwrap_or("a step")
            .to_owned()
    }
    /// Changes an activation, as a later copy of it.
    pub fn update(&mut self, id: &str, change: impl FnOnce(&mut Activation)) {
        let activations = self.run.activations.iter_mut().rev();
        if let Some(activation) = activations.into_iter().find(|found| found.id == id) {
            change(activation);
            activation.revision += 1;
        }
        self.change();
    }
    pub fn computer_name(&self, environment: &str) -> Option<String> {
        let computers = self.host.computers().into_iter();
        computers
            .filter(|computer| computer.environment == environment)
            .map(|computer| computer.name)
            .next()
    }
    /// Records a chat that belongs to the run, which the chat lists leave out, as running unless
    /// `change` says otherwise: what it does not say of a chat the run knows stays as it was
    /// (`trackAgent`).
    pub fn track(&mut self, conversation: &str, change: impl FnOnce(&mut Agent)) {
        let at = self.at();
        let agents = &mut self.run.agents;
        match agents
            .iter_mut()
            .find(|known| known.conversation_id == conversation)
        {
            Some(known) => {
                known.status = AgentStatus::Running;
                change(known);
                known.revision += 1;
            }
            None => {
                let mut agent = agent(conversation, at);
                change(&mut agent);
                agents.push(agent);
            }
        }
        self.change();
    }
}

impl EventInput {
    /// Names what the event concerns.
    pub fn about(mut self, what: &str, id: &str) -> Self {
        self.about.insert(what.into(), id.into());
        self
    }
}

/// The text of a time a run waits until.
pub fn clock(at: i64) -> String {
    js::clock(at)
}

/// A new dynamic workflow: an orchestrator pursues `text` (`newMission`).
pub struct NewMission {
    pub title: String,
    pub text: String,
    pub location: Option<Place>,
    pub orchestrator: AgentChoice,
    pub driver: DriverChoice,
    pub actor: Actor,
}

impl NewMission {
    pub fn run(self, now: i64) -> Run {
        let at = js::iso(now);
        let title = js::trim(&self.title);
        let title = if title.is_empty() {
            first_words(&self.text)
        } else {
            title.into()
        };
        Run {
            mission: Some(Mission {
                text: self.text,
                location: self.location,
                orchestrator: self.orchestrator,
                workers: None,
            }),
            ..blank(Mode::Dynamic, title, self.actor, self.driver, at)
        }
    }
}

/// A chat whose agent is a new dynamic workflow's orchestrator from the start: the one it was
/// started in.
pub struct OrchestratorChat {
    pub conversation: String,
    /// Where its replies run.
    pub environment: String,
    pub connection: Option<String>,
}

impl NewMission {
    /// As `run`, with its orchestrator in `chat`, which has its first message already.
    pub fn run_in(self, chat: OrchestratorChat, now: i64) -> Run {
        let mut run = self.run(now);
        let at = run.started_at.clone();
        run.sessions.push(model::Session {
            conversation_id: chat.conversation.clone(),
            environment_id: chat.environment.clone(),
            connection_id: chat.connection.clone(),
            started_at: at.clone(),
            ended_at: None,
            reason: model::SessionReason::Start,
            turns: 1,
            failures: 0,
            retry_at: None,
            reply_id: None,
        });
        let mission = run.mission.as_ref();
        let choice = mission.map(|mission| mission.orchestrator.clone());
        let choice = choice.unwrap_or_default();
        run.agents.push(Agent {
            role: Role::Orchestrator,
            title: "Orchestrator 1".into(),
            environment_id: chat.environment,
            connection_id: chat.connection,
            provider: choice.provider,
            model: choice.model,
            reasoning: choice.reasoning,
            location: mission.and_then(|mission| mission.location.clone()),
            ..agent(&chat.conversation, at)
        });
        run
    }
}

fn first_words(text: &str) -> String {
    let line = js::lines(js::trim(text)).next().unwrap_or_default();
    if line.is_empty() {
        "Dynamic workflow".into()
    } else if js::length(line) > 60 {
        format!("{}…", js::head(line, 57).trim_end_matches(js::space))
    } else {
        line.into()
    }
}

/// A run that begins now, with nothing in it yet.
fn blank(mode: Mode, title: String, created_by: Actor, driver: DriverChoice, at: String) -> Run {
    Run {
        mode,
        title,
        status: RunStatus::Running,
        detail: String::new(),
        created_at: at.clone(),
        updated_at: at.clone(),
        started_at: at,
        ended_at: None,
        created_by,
        driver,
        definition: None,
        trigger: None,
        pending: None,
        inputs: BTreeMap::new(),
        graph: model::Graph::default(),
        mission: None,
        commands: Vec::new(),
        handled: Vec::new(),
        questions: Vec::new(),
        notes: Vec::new(),
        activations: Vec::new(),
        tasks: Vec::new(),
        agents: Vec::new(),
        sessions: Vec::new(),
        timers: Vec::new(),
        inbox: Vec::new(),
        output: None,
        children: Vec::new(),
        alerts: Vec::new(),
        parent: None,
        idle: None,
        slot: None,
    }
}

/// What starts a run of a saved workflow: the trigger that fired and what it hands over. A manual
/// run starts at the first manual one.
#[derive(Clone, Debug, Default)]
pub struct Firing {
    pub node: String,
    pub kind: Option<String>,
    pub text: String,
    pub payload: Option<Value>,
    pub key: Option<String>,
    pub previous: Option<String>,
    pub headers: Option<BTreeMap<String, String>>,
}

/// The saved workflow a run is made from: its id, its revision and itself.
pub struct Source<'a> {
    pub id: &'a str,
    pub revision: u64,
    pub definition: &'a Definition,
}

/// A new run of a static workflow, starting at its trigger (`staticRun`).
pub fn static_run(
    source: &Source,
    inputs: &BTreeMap<String, String>,
    driver: DriverChoice,
    actor: Actor,
    firing: Option<Firing>,
    now: i64,
    new_id: impl FnOnce() -> String,
) -> Run {
    let definition = source.definition;
    let starts: Vec<&Node> = definition
        .graph
        .nodes
        .iter()
        .filter(|node| node.kind == "start")
        .collect();
    let named = firing
        .as_ref()
        .and_then(|firing| starts.iter().find(|node| node.id == firing.node));
    let start = named
        .or_else(|| {
            starts
                .iter()
                .find(|node| trigger_of(node) == TriggerKind::Manual)
        })
        .or(starts.first())
        .copied();
    // Inputs of manual triggers keep their defaults whichever trigger started the run, so
    // {{input.NAME}} reads the same in every run; the trigger that fired comes first.
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let others = starts
        .iter()
        .copied()
        .filter(|node| start.is_none_or(|start| !std::ptr::eq(*node, start)));
    for node in start.into_iter().chain(others) {
        for input in config::<StartConfig>(node, "start").inputs {
            values
                .entry(input.name.clone())
                .or_insert_with(|| inputs.get(&input.name).cloned().unwrap_or(input.default));
        }
    }
    for (name, value) in inputs {
        values.entry(name.clone()).or_insert_with(|| value.clone());
    }
    let at = js::iso(now);
    let title = definition.name.clone();
    let mut run = blank(Mode::Static, title, actor, driver, at.clone());
    run.definition = Some(Made {
        id: source.id.into(),
        revision: source.revision,
        name: definition.name.clone(),
    });
    run.inputs = values;
    run.graph = definition.graph.clone();
    if let Some(start) = start {
        let firing = firing.unwrap_or_default();
        run.trigger = Some(Fired {
            node_id: start.id.clone(),
            kind: firing
                .kind
                .unwrap_or_else(|| trigger_of(start).word().into()),
            text: firing.text,
            payload: firing.payload,
            key: firing.key,
            previous: firing.previous,
            headers: firing.headers,
        });
        run.activations
            .push(queued(new_id(), start.id.clone(), String::new(), at));
    }
    run
}

/// A step's activation that waits to start.
fn queued(id: String, node_id: String, scope: String, created_at: String) -> Activation {
    Activation {
        id,
        revision: 1,
        node_id,
        scope,
        status: Stage::Queued,
        input: None,
        output: None,
        error: None,
        attempts: 0,
        conversation_id: None,
        reply_id: None,
        job: None,
        wait_until: None,
        wait: None,
        wait_for: None,
        resume: None,
        question_id: None,
        child_run_id: None,
        from: None,
        repeats: None,
        arrivals: None,
        created_at,
        started_at: None,
        ended_at: None,
    }
}

/// A chat of a run that just started, as a run records it.
fn agent(conversation: &str, started_at: String) -> Agent {
    Agent {
        conversation_id: conversation.into(),
        revision: 1,
        role: Role::Step,
        title: String::new(),
        task_id: None,
        activation_id: None,
        environment_id: String::new(),
        connection_id: None,
        provider: "claude".into(),
        model: String::new(),
        reasoning: String::new(),
        persistent: None,
        location: None,
        external: None,
        status: AgentStatus::Running,
        asking: None,
        wait_until: None,
        wait: None,
        reply_id: None,
        pending: None,
        after: Vec::new(),
        started_at,
        ended_at: None,
    }
}
