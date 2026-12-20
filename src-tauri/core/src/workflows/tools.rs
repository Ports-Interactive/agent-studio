//! The workflow tools every saved Claude and Codex chat gets (docs/WORKFLOWS.md), as
//! src/lib/workflow-tools.ts answers them: definitions to list, read and save, runs to start, follow
//! and control, and dynamic workflows to start.
use super::{
    engine::{static_run, Firing, NewMission, Source},
    host::{Computer, Host, Unmade},
    js::{self, Answer},
    layout,
    model::{
        self, config, graph_issues, is_node_id, is_node_key, key_from, parsed_config, read_hours,
        taken, trigger_of, Actor, AgentChoice, CommandKind, Definition, DriverChoice, Edge, Event,
        Graph, Issue, Mode, Node, OnError, Position, Run, RunStatus, StartConfig, Summary,
        TriggerKind,
    },
};
use crate::{
    relay_sync::json::{list, message_text, same_opt, text},
    sends::places::Place,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The tools every saved chat gets.
pub const CALLS: [&str; 7] = [
    "workflow_list",
    "workflow_read",
    "workflow_save",
    "workflow_run",
    "workflow_status",
    "workflow_control",
    "dynamic_start",
];

/// A document as the tools read it.
pub struct Found {
    pub body: Value,
    pub revision: u64,
    pub run: bool,
    pub events: Vec<Event>,
}
impl Found {
    fn definition(&self) -> Option<Definition> {
        (!self.run).then(|| model::read_definition(&self.body))?
    }
    pub fn read_run(&self) -> Option<Run> {
        self.run.then(|| model::read_run(&self.body))?
    }
}

/// The store, as the tools use it.
pub trait Access {
    fn summaries(&self) -> Vec<Summary>;
    /// A document with a run's history, or none where the store has none of this id.
    fn read(&self, id: &str) -> Result<Option<Found>, String>;
    /// Saves a workflow over the revision it names: its new revision, or none where somebody saved
    /// it first.
    fn save(
        &self,
        id: &str,
        expected: Option<u64>,
        definition: &Definition,
    ) -> Result<Option<u64>, String>;
    /// Sends a run a pause, resume or stop, as its buttons do: the run as its driver left it once
    /// it took the command, or nothing while none has yet.
    fn command(&self, id: &str, kind: CommandKind) -> Result<Option<Run>, String>;
}

/// The chat whose agent calls.
pub struct Caller<'a> {
    pub chat: &'a str,
    pub title: String,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Control {
    Pause,
    Resume,
    Stop,
}
impl Control {
    fn command(self) -> CommandKind {
        match self {
            Self::Pause => CommandKind::Pause,
            Self::Resume => CommandKind::Resume,
            Self::Stop => CommandKind::Stop,
        }
    }
}

#[derive(Deserialize)]
struct NamedInput {
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NodeInput {
    id: Option<String>,
    key: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    title: Option<String>,
    config: Option<Map<String, Value>>,
    position: Option<Position>,
    on_error: Option<OnError>,
    retries: Option<u64>,
    retry_delay: Option<f64>,
    notes: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EdgeInput {
    id: Option<String>,
    source: String,
    source_port: Option<String>,
    target: String,
}
#[derive(Deserialize)]
struct SaveInput {
    id: Option<String>,
    revision: Option<u64>,
    name: String,
    description: Option<String>,
    nodes: Vec<NodeInput>,
    edges: Vec<EdgeInput>,
    automatic: Option<bool>,
}
#[derive(Deserialize)]
struct RunInput {
    id: String,
    inputs: Option<BTreeMap<String, String>>,
    trigger: Option<String>,
    computer: Option<String>,
}
#[derive(Deserialize)]
struct StatusInput {
    id: String,
    wait: Option<bool>,
}
#[derive(Deserialize)]
struct ControlInput {
    id: String,
    action: Control,
}
#[derive(Deserialize)]
struct Folder {
    computer: Option<String>,
    path: String,
}
#[derive(Default, Deserialize)]
struct Orchestrator {
    provider: Option<String>,
    account: Option<String>,
    model: Option<String>,
    reasoning: Option<String>,
}
#[derive(Deserialize)]
struct StartInput {
    goal: String,
    title: Option<String>,
    folder: Option<Folder>,
    orchestrator: Option<Orchestrator>,
}

const NO_WORKFLOW: &str = "No saved workflow has that id. workflow_list lists them.";
const NO_RUN: &str = "No run has that id. workflow_list lists them.";
const UNREADABLE: &str = "This workflow cannot be read by this release.";
/// What a run started by a tool says of how to wait for it.
const WAIT_HINT: &str = "Nothing tells you when it ends: to continue with its result, call workflow_status with this id and wait: true once nothing else is left to do.";

/// The run a workflow_status call waits for: with `wait`, the call answers only once its run has
/// ended (`statusWait`), so that a reply that needs a run's result goes on when it ends instead of
/// ending its turn to wait, which nothing would have woken it from.
pub fn status_wait(input: &Value) -> Option<String> {
    let input: StatusInput = taken("workflow_status", input, &[]).ok()?;
    (input.wait == Some(true)).then_some(input.id)
}

fn find_computer(host: &dyn Host, wanted: &str) -> Result<Computer, String> {
    let name = js::trim(wanted).to_lowercase();
    let computers = host.computers();
    let known =
        |computer: &&Computer| computer.environment == wanted || computer.computer == wanted;
    computers
        .iter()
        .find(known)
        .or_else(|| {
            computers
                .iter()
                .find(|computer| computer.name.to_lowercase() == name)
        })
        .cloned()
        .ok_or_else(|| format!("No computer is called {wanted}."))
}

/// Answers a general workflow tool for the chat `caller` names (`generalCall`).
pub fn call(
    store: &dyn Access,
    host: &dyn Host,
    tool: &str,
    input: &Value,
    caller: &Caller,
) -> Result<String, String> {
    let actor = Actor::Agent {
        conversation_id: caller.chat.into(),
        title: Some(caller.title.clone()),
    };
    match tool {
        "workflow_list" => {
            let _: Value = taken(tool, input, &[])?;
            Ok(listed(store.summaries()).pretty())
        }
        "workflow_read" => {
            let input: NamedInput = taken(tool, input, &[])?;
            let found = store.read(&input.id)?.filter(|found| !found.run);
            let found = found.ok_or(NO_WORKFLOW)?;
            let definition = found.definition().ok_or(UNREADABLE)?;
            let issues = graph_issues(&definition.graph);
            Ok(Answer::fields([
                ("id", Some(input.id.into())),
                ("revision", Some(found.revision.into())),
                ("name", Some(definition.name.into())),
                ("description", Some(definition.description.into())),
                (
                    "automatic",
                    Some((definition.automatic != Some(false)).into()),
                ),
                (
                    "nodes",
                    Some(serde_json::json!(definition.graph.nodes).into()),
                ),
                (
                    "edges",
                    Some(serde_json::json!(definition.graph.edges).into()),
                ),
                ("issues", Some(serde_json::json!(issues).into())),
            ])
            .pretty())
        }
        "workflow_save" => save(store, host, taken(tool, input, &["name"])?, actor),
        "workflow_run" => run(store, host, taken(tool, input, &[])?, actor),
        "workflow_status" => {
            let input: StatusInput = taken(tool, input, &[])?;
            let found = store.read(&input.id)?.ok_or(NO_RUN)?;
            let run = found.read_run().ok_or(NO_RUN)?;
            Ok(run_status(host, &run, &found.events).pretty())
        }
        "workflow_control" => {
            let input: ControlInput = taken(tool, input, &[])?;
            let found = store.read(&input.id)?;
            let found =
                found.ok_or("No run or saved workflow has that id. workflow_list lists them.")?;
            if !found.run {
                let definition = found.definition().ok_or(UNREADABLE)?;
                let workflow = (input.id.as_str(), definition);
                return control_workflow(store, host, workflow, input.action, caller, actor);
            }
            let run = found.read_run();
            let run =
                run.ok_or("No run or saved workflow has that id. workflow_list lists them.")?;
            control_run(store, &input.id, &run, input.action, caller)
        }
        "dynamic_start" => start_dynamic(host, taken(tool, input, &["goal"])?, caller, actor),
        _ => Err("Unknown workflow tool".into()),
    }
}

fn listed(summaries: Vec<Summary>) -> Answer {
    let (mut runs, workflows): (Vec<Summary>, Vec<Summary>) =
        summaries.into_iter().partition(Summary::is_run);
    runs.sort_by(|a, b| js::compare(&b.updated_at, &a.updated_at));
    let workflows = workflows.into_iter().map(|summary| {
        Answer::fields([
            ("id", Some(summary.id.into())),
            ("name", Some(summary.title.into())),
            ("description", Some(summary.description.into())),
            ("steps", Some(summary.steps.into())),
            ("revision", Some(summary.revision.into())),
            (
                "schedules",
                Some(serde_json::json!(summary.schedules).into()),
            ),
            ("automatic", Some((summary.automatic != Some(false)).into())),
        ])
    });
    let runs = runs.into_iter().map(|summary| {
        Answer::fields([
            ("id", Some(summary.id.into())),
            ("title", Some(summary.title.into())),
            (
                "mode",
                Some(summary.mode.unwrap_or(Mode::Static).word().into()),
            ),
            ("status", summary.status.map(|status| status.word().into())),
            ("waits", said(&summary.detail)),
            ("updatedAt", Some(summary.updated_at.into())),
        ])
    });
    Answer::fields([
        ("workflows", Some(Answer::list(workflows))),
        ("runs", Some(Answer::list(runs))),
    ])
}

/// A text that says something.
fn said(text: &str) -> Option<Answer> {
    (!text.is_empty()).then(|| text.into())
}

/// A graph an agent wrote, made whole (`normalizeGraph`): ids and keys where missing, connections by
/// key or id, step settings with defaults, and positions laid out for steps without one.
fn whole_graph(
    host: &dyn Host,
    nodes: Vec<NodeInput>,
    edges: Vec<EdgeInput>,
) -> (Graph, Vec<Issue>) {
    let mut issues = Vec::new();
    let (mut keys, mut ids) = (HashSet::new(), HashSet::new());
    let mut graph = Graph::default();
    // Connections may name steps by key or id, as given or as made.
    let mut named: HashMap<String, String> = HashMap::new();
    let placed = nodes.iter().all(|node| node.position.is_some());
    for input in nodes {
        let given = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let id = given(&input.id)
            .filter(|id| is_node_id(id) && !ids.contains(id))
            .unwrap_or_else(|| model::fresh_node_id(&host.new_id()));
        ids.insert(id.clone());
        let key = given(&input.key)
            .filter(|key| is_node_key(key) && !keys.contains(key))
            .unwrap_or_else(|| {
                let from = [&input.key, &input.title, &input.id];
                let from = from.into_iter().find_map(given);
                key_from(&from.unwrap_or_else(|| input.kind.clone()), &keys)
            });
        keys.insert(key.clone());
        let title = input.title.clone().unwrap_or_default();
        let mut settings = input.config.unwrap_or_default();
        match parsed_config(&input.kind, &Value::Object(settings.clone())) {
            Some(Ok(Value::Object(read))) => settings = read,
            Some(Err(problem)) => {
                let name = if title.is_empty() { &key } else { &title };
                issues.push(Issue {
                    node_id: Some(id.clone()),
                    edge_id: None,
                    message: format!("{name}: {problem}"),
                    blocking: true,
                });
            }
            _ => {}
        }
        for name in [&input.id, &input.key, &Some(id.clone()), &Some(key.clone())] {
            if let Some(name) = given(name) {
                named.insert(name, id.clone());
            }
        }
        graph.nodes.push(Node {
            id,
            key,
            kind: input.kind,
            title,
            position: input.position.unwrap_or_default(),
            config: settings,
            on_error: input.on_error.unwrap_or(OnError::Stop),
            retries: input.retries.unwrap_or(0),
            retry_delay: input.retry_delay.unwrap_or(30.0),
            notes: input.notes.unwrap_or_default(),
        });
    }
    let mut edge_ids = HashSet::new();
    for input in edges {
        let (Some(source), Some(target)) = (named.get(&input.source), named.get(&input.target))
        else {
            issues.push(Issue {
                node_id: None,
                edge_id: None,
                message: format!(
                    "A connection names a missing step: {} to {}.",
                    input.source, input.target
                ),
                blocking: true,
            });
            continue;
        };
        let id = input
            .id
            .filter(|id| !id.is_empty() && !edge_ids.contains(id))
            .unwrap_or_else(|| format!("e{}", &host.new_id()[..8]));
        edge_ids.insert(id.clone());
        let port = input.source_port.filter(|port| !port.is_empty());
        graph.edges.push(Edge {
            id,
            source: source.clone(),
            source_port: port.unwrap_or_else(|| "out".into()),
            target: target.clone(),
        });
    }
    if !placed {
        let positions = layout::arrange(&graph);
        for node in &mut graph.nodes {
            if let Some(position) = positions.get(&node.id) {
                node.position = *position;
            }
        }
    }
    issues.extend(graph_issues(&graph));
    (graph, issues)
}

/// A trigger's days and hours are on the clock of the time zone they name, or this computer's, and
/// ones that do not read are refused rather than left out.
fn check_hours(node: &mut NodeInput) -> Result<(), String> {
    let name = [&node.key, &node.title].into_iter().flatten();
    let name = name.into_iter().find(|name| !name.is_empty()).cloned();
    let name = name.unwrap_or_else(|| "A trigger".into());
    let Some(config) = node.config.as_mut().filter(|_| node.kind == "start") else {
        return Ok(());
    };
    let Some(hours) = config.get_mut("hours") else {
        return Ok(());
    };
    if hours.is_null() {
        config.remove("hours");
        return Ok(());
    }
    if let Some(given) = hours.as_object_mut() {
        let named = given.get("timezone").and_then(Value::as_str);
        if named.is_none_or(str::is_empty) {
            let zone = js::local_zone();
            given.insert("timezone".into(), zone.iana_name().unwrap_or("UTC").into());
        }
    }
    let read = read_hours(hours).ok_or_else(|| {
        format!("The hours of {name} do not read: days are 0 to 6 (0 for Sunday), from and to are HH:MM.")
    })?;
    if model::known_zone(&read.timezone).is_none() {
        return Err(format!(
            "The hours of {name} name a time zone this computer does not know: {}.",
            read.timezone
        ));
    }
    *hours = serde_json::json!(read);
    Ok(())
}

fn save(
    store: &dyn Access,
    host: &dyn Host,
    mut input: SaveInput,
    actor: Actor,
) -> Result<String, String> {
    for node in &mut input.nodes {
        check_hours(node)?;
    }
    let (mut graph, issues) = whole_graph(host, input.nodes, input.edges);
    let asked = input.id.filter(|id| !id.is_empty());
    let existing = match &asked {
        Some(id) => {
            let found = store.read(id)?.filter(|found| !found.run);
            Some(found.ok_or("No saved workflow has that id. Omit id to create one.")?)
        }
        None => None,
    };
    if let (Some(existing), Some(revision)) = (&existing, input.revision) {
        if revision != existing.revision {
            return Err(format!("This workflow changed since revision {revision} (now {}). Read it again with workflow_read.", existing.revision));
        }
    }
    let before = existing.as_ref().and_then(Found::definition);
    let at = js::iso(host.now());
    for node in graph.nodes.iter_mut().filter(|node| node.kind == "start") {
        let old = before
            .as_ref()
            .and_then(|before| before.graph.node(&node.id));
        let old = old.map(|old| config::<StartConfig>(old, "start"));
        keep_trigger(node, old.as_ref(), &at);
    }
    // A workflow its triggers start runs on a computer of its own: this one unless it has one.
    let triggered = starts_itself(&graph);
    // Paused or not: as it was, unless the call says. Starting again never lets the slots held back
    // while it was paused start late.
    let was = before
        .as_ref()
        .is_none_or(|before| before.automatic != Some(false));
    let automatic = input.automatic.unwrap_or(was);
    if automatic && !was {
        model::restart_schedules(&mut graph, &at);
    }
    let steps: Vec<Answer> = graph
        .nodes
        .iter()
        .map(|node| {
            Answer::fields([
                ("id", Some(node.id.clone().into())),
                ("key", Some(node.key.clone().into())),
                ("type", Some(node.kind.clone().into())),
            ])
        })
        .collect();
    let runs_on = before.as_ref().map(|before| before.runs_on.clone());
    let runs_on = runs_on.filter(|computer| !computer.is_empty());
    let definition = Definition {
        name: input.name,
        description: input
            .description
            .or(before.as_ref().map(|before| before.description.clone()))
            .unwrap_or_default(),
        graph,
        runs_on: runs_on.unwrap_or_else(|| {
            if triggered {
                host.here().environment
            } else {
                String::new()
            }
        }),
        elsewhere: before.as_ref().is_none_or(|before| before.elsewhere),
        continue_on: before
            .as_ref()
            .and_then(|before| before.continue_on.clone()),
        assistant: before.as_ref().and_then(|before| before.assistant.clone()),
        automatic: (!automatic).then_some(false),
        created_at: before
            .as_ref()
            .map_or(at.clone(), |before| before.created_at.clone()),
        updated_at: at,
        created_by: before.map_or(actor.clone(), |before| before.created_by),
        updated_by: actor,
    };
    let id = asked.unwrap_or_else(|| host.new_id());
    let revision = store.save(&id, existing.map(|found| found.revision), &definition)?;
    let revision =
        revision.ok_or("This workflow changed meanwhile. Read it again with workflow_read.")?;
    let issues = issues.into_iter().map(|issue| {
        let what = if issue.blocking {
            "Blocks running"
        } else {
            "Note"
        };
        format!("{what}: {}", issue.message).into()
    });
    Ok(Answer::fields([
        ("id", Some(id.into())),
        ("revision", Some(revision.into())),
        ("steps", Some(Answer::List(steps))),
        ("issues", Some(Answer::list(issues))),
    ])
    .pretty())
}

/// Keeps what a trigger had that its agent leaves out: a webhook's secret, and when each schedule
/// was set.
fn keep_trigger(node: &mut Node, old: Option<&StartConfig>, at: &str) {
    let kind = trigger_of(node);
    // A webhook keeps the secret it had, or gets one; agents leave it empty.
    if kind == TriggerKind::Webhook {
        let long = |secret: &&str| js::length(secret) >= 16;
        let webhook = node.config.get("webhook");
        let given = webhook
            .and_then(|webhook| text(webhook, "secret"))
            .filter(long);
        if given.is_none() {
            let kept = old.map(|old| old.webhook.secret.as_str()).filter(long);
            let secret = kept.map_or_else(model::webhook_secret, str::to_owned);
            let webhook = node.config.entry("webhook");
            let webhook = webhook.or_insert_with(|| Value::Object(Map::new()));
            if let Some(webhook) = webhook.as_object_mut() {
                webhook.insert("secret".into(), secret.into());
            }
        }
    }
    // A change of a trigger's days and hours never lets the slots they held back start late.
    let hours = old.and_then(|old| old.hours.as_ref());
    let hours = hours.map(|hours| serde_json::json!(hours));
    let moved = !same_opt(node.config.get("hours"), hours.as_ref());
    let Some(Value::Array(schedules)) = node.config.get_mut("schedules") else {
        return;
    };
    // A schedule runs from when it was set: one added now from now, so a slot earlier today never
    // starts a run at once, and one kept keeps its time.
    for schedule in schedules.iter_mut().filter_map(Value::as_object_mut) {
        let known = schedule.contains_key("since");
        if !moved && (known || kind != TriggerKind::Schedule) {
            continue;
        }
        let id = schedule.get("id").and_then(Value::as_str);
        let kept = old.and_then(|old| {
            let mut schedules = old.schedules.iter();
            schedules
                .find(|kept| Some(kept.id.as_str()) == id)?
                .since
                .clone()
        });
        let since = kept.filter(|_| !moved).unwrap_or_else(|| at.to_owned());
        schedule.insert("since".into(), since.into());
    }
}

/// Whether any of a graph's triggers starts runs by itself.
fn starts_itself(graph: &Graph) -> bool {
    let mut nodes = graph.nodes.iter();
    nodes.any(|node| node.kind == "start" && trigger_of(node) != TriggerKind::Manual)
}

fn run(
    store: &dyn Access,
    host: &dyn Host,
    input: RunInput,
    actor: Actor,
) -> Result<String, String> {
    let found = store.read(&input.id)?.ok_or(NO_WORKFLOW)?;
    let definition = found.definition().ok_or(NO_WORKFLOW)?;
    let blocking = graph_issues(&definition.graph).into_iter();
    let blocking: Vec<String> = blocking
        .filter(|issue| issue.blocking)
        .map(|issue| issue.message)
        .collect();
    if !blocking.is_empty() {
        return Err(format!(
            "This workflow cannot run yet: {}",
            blocking.join(" ")
        ));
    }
    let computer = input.computer.filter(|computer| !computer.is_empty());
    let preferred = match computer {
        Some(wanted) => find_computer(host, &wanted)?.environment,
        None => host.here().environment,
    };
    let firing = match input.trigger.filter(|trigger| !trigger.is_empty()) {
        Some(key) => {
            let mut nodes = definition.graph.nodes.iter();
            let node = nodes.find(|node| node.kind == "start" && node.key == key);
            let node = node.ok_or_else(|| format!("No trigger step has the key {key}."))?;
            Some(Firing {
                node: node.id.clone(),
                kind: Some(TriggerKind::Manual.word().into()),
                ..Firing::default()
            })
        }
        None => None,
    };
    let driver = DriverChoice {
        preferred,
        elsewhere: definition.elsewhere,
        continue_on: definition.continue_on.clone(),
    };
    let source = Source {
        id: &input.id,
        revision: found.revision,
        definition: &definition,
    };
    let inputs = input.inputs.unwrap_or_default();
    let run = static_run(&source, &inputs, driver, actor, firing, host.now(), || {
        host.new_id()
    });
    let id = host.new_id();
    create(host, &id, &run)?;
    // It works for this chat in the background, as a sub-agent would (`Run::background`).
    Ok(format!("Started run {id} of \"{}\". It works for you in the background: the user hears only what it asks them, not its end, so tell them what came of it. {WAIT_HINT}", definition.name))
}

fn create(host: &dyn Host, id: &str, run: &Run) -> Result<(), String> {
    host.create_run(id, run).map_err(|error| match error {
        Unmade::Exists => "A run with this id exists already.".into(),
        Unmade::Unreached(error) => error,
    })
}

fn start_dynamic(
    host: &dyn Host,
    input: StartInput,
    caller: &Caller,
    actor: Actor,
) -> Result<String, String> {
    let here = host.here();
    let location = match input.folder {
        Some(folder) => {
            let wanted = folder.computer.filter(|computer| !computer.is_empty());
            let computer = match wanted {
                Some(wanted) => Some(find_computer(host, &wanted)?),
                None => {
                    let mut computers = host.computers().into_iter();
                    computers.find(|computer| computer.environment == here.environment)
                }
            };
            computer
                .filter(|_| !folder.path.is_empty())
                .map(|computer| Place {
                    computer_id: computer.computer,
                    environment_id: computer.environment,
                    execution_environment_id: None,
                    path: folder.path,
                })
        }
        None => None,
    };
    let named = input.orchestrator.unwrap_or_default();
    let provider = named.provider.unwrap_or_else(|| {
        host.chat(caller.chat)
            .map_or("claude".into(), |chat| chat.provider().to_owned())
    });
    let account = named.account.filter(|account| !account.is_empty());
    let account = account.and_then(|wanted| {
        let name = wanted.to_lowercase();
        let mut accounts = host.accounts().into_iter();
        accounts.find(|account| {
            account.provider == provider
                && (account.connection == wanted || account.name.to_lowercase() == name)
        })
    });
    let run = NewMission {
        title: input.title.unwrap_or_default(),
        text: input.goal,
        location,
        orchestrator: AgentChoice {
            location: None,
            connection_id: account
                .map(|account| account.connection)
                .unwrap_or_default(),
            model: named.model.unwrap_or_default(),
            reasoning: named.reasoning.unwrap_or_default(),
            provider,
            persistent: None,
        },
        driver: DriverChoice {
            preferred: here.environment,
            elsewhere: true,
            continue_on: None,
        },
        actor,
    }
    .run(host.now());
    let id = host.new_id();
    create(host, &id, &run)?;
    Ok(format!("Started the dynamic workflow {id} \"{}\". The user follows it under Workflows. {WAIT_HINT}", run.title))
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// Pauses, resumes or stops a run for workflow_control, as its buttons in the Workflows view do
/// (`controlRun`).
fn control_run(
    store: &dyn Access,
    id: &str,
    run: &Run,
    action: Control,
    caller: &Caller,
) -> Result<String, String> {
    let it = format!("run {id} \"{}\"", run.title);
    let its = capital(&it);
    if !run.status.active() {
        if action == Control::Resume {
            return Err(format!(
                "{its} has ended ({}) and cannot go on. workflow_run starts another.",
                run.status
            ));
        }
        return Ok(format!("{its} has already ended ({}).", run.status));
    }
    if action == Control::Pause && run.status == RunStatus::Paused {
        return Ok(format!("{its} is already paused."));
    }
    if action == Control::Resume && run.status == RunStatus::Running {
        return Ok(format!("{its} is running, not paused."));
    }
    // An orchestrator ends its dynamic workflow with what came of it, rather than stopping its own
    // reply.
    let mut sessions = run.sessions.iter();
    let own = sessions
        .any(|session| session.ended_at.is_none() && session.conversation_id == caller.chat);
    if action == Control::Stop && run.mode == Mode::Dynamic && own {
        return Err("You orchestrate this dynamic workflow: end it with dynamic_complete.".into());
    }
    let Some(after) = store.command(id, action.command())? else {
        let (does, shows) = match action {
            Control::Pause => ("pauses", "workflow_status shows when it has."),
            Control::Resume => ("goes on", "workflow_status shows when it has."),
            Control::Stop => (
                "stops",
                "workflow_status with wait: true answers once it has stopped.",
            ),
        };
        return Ok(format!(
            "{its} {does} once the computer driving it takes the change. {shows}"
        ));
    };
    Ok(match (action, after.status) {
        (Control::Pause, RunStatus::Paused) => format!("Paused {it}: nothing more of it starts until workflow_control resumes it, while replies already running end by themselves."),
        // A run resumed may go on to its end at once.
        (Control::Resume, RunStatus::Running) => format!("Resumed {it}."),
        (Control::Resume, status) => format!("Resumed {it}. It is {status} now."),
        (Control::Stop, RunStatus::Stopped) => {
            format!("Stopped {it}, with its running replies and commands.")
        }
        // It ended otherwise before its driver took the command.
        (_, status) => format!("{its} is {status}."),
    })
}

/// The runs of a workflow still going, as workflow_control's answers list them.
fn runs_going(runs: &[Summary]) -> String {
    if runs.is_empty() {
        return "\nNo run of it is going on.".into();
    }
    let runs: Vec<String> = runs
        .iter()
        .map(|run| {
            let status = run.status.map_or("", RunStatus::word);
            format!("{} \"{}\" ({status})", run.id, run.title)
        })
        .collect();
    format!(
        "\nIts runs still going: {}. workflow_control pauses, resumes or stops each by its id.",
        runs.join(", ")
    )
}

/// Pauses or resumes a saved workflow's triggers for workflow_control, as Automatic runs in its
/// settings does, its schedules going on from now so the slots held back never start late; or stops
/// every run of it still going (`controlWorkflow`).
fn control_workflow(
    store: &dyn Access,
    host: &dyn Host,
    (id, definition): (&str, Definition),
    action: Control,
    caller: &Caller,
    actor: Actor,
) -> Result<String, String> {
    let going = || -> Vec<Summary> {
        let summaries = store.summaries().into_iter();
        summaries
            .filter(|summary| {
                summary.is_run() && summary.definition_id.as_deref() == Some(id) && summary.active()
            })
            .collect()
    };
    if action == Control::Stop {
        let more = if definition.automatic != Some(false) && starts_itself(&definition.graph) {
            "\nIts triggers still start runs by themselves: pause it to keep them from starting more."
        } else {
            ""
        };
        let runs = going();
        if runs.is_empty() {
            return Ok(format!(
                "No run of \"{}\" is going on.{more}",
                definition.name
            ));
        }
        let lines: Vec<String> = runs
            .iter()
            .map(|summary| {
                let found = store.read(&summary.id)?;
                match found.and_then(|found| found.read_run()) {
                    Some(run) => control_run(store, &summary.id, &run, action, caller),
                    None => Ok(format!("Run {} is no longer saved.", summary.id)),
                }
            })
            .map(|line: Result<String, String>| line.unwrap_or_else(|error| error))
            .collect();
        return Ok(lines.join("\n") + more);
    }
    let pause = action == Control::Pause;
    let at = js::iso(host.now());
    for _ in 0..8 {
        let found = store.read(id)?;
        let current = found.and_then(|found| Some((found.definition()?, found.revision)));
        let (mut current, revision) = current.ok_or("This workflow is no longer saved.")?;
        let name = current.name.clone();
        let paused = current.automatic == Some(false);
        if paused == pause {
            let is = if paused {
                "is already paused: its triggers start no run by themselves."
            } else {
                "is not paused: its triggers start runs by themselves."
            };
            return Ok(format!("\"{name}\" {is}{}", runs_going(&going())));
        }
        if pause {
            current.automatic = Some(false);
        } else {
            current.automatic = None;
            model::restart_schedules(&mut current.graph, &at);
        }
        current.updated_at = at.clone();
        current.updated_by = actor.clone();
        // Someone else saved it first: the change applies again over their copy.
        if store.save(id, Some(revision), &current)?.is_none() {
            continue;
        }
        let what = if pause {
            format!("Paused \"{name}\": its triggers start no run by themselves until workflow_control resumes it, while Run and workflow_run still start it.")
        } else {
            format!("Resumed \"{name}\": its triggers start runs by themselves again, its schedules from now.")
        };
        return Ok(what + &runs_going(&going()));
    }
    Err("This workflow kept changing. Try again.".into())
}

/// A run as workflow_status reports it (`runStatus`).
pub fn run_status(host: &dyn Host, run: &Run, events: &[Event]) -> Answer {
    let reply = |output: &model::Output| {
        let reply = output.reply.as_ref()?;
        let chat = host.chat(&reply.conversation_id)?;
        chat.message(&reply.message_id).map(message_text)
    };
    let steps = run.activations.iter().map(|found| {
        let node = run.graph.node(&found.node_id);
        let output = found.output.as_ref().and_then(|output| {
            let said = output.text.clone().or_else(|| reply(output));
            said.map(Answer::from)
                .or_else(|| output.json.clone().map(Answer::from))
        });
        Answer::fields([
            (
                "step",
                Some(node.map_or(&found.node_id, |node| &node.key).clone().into()),
            ),
            ("status", Some(found.status.word().into())),
            ("item", said(&found.scope)),
            ("waits", found.wait.as_deref().and_then(said)),
            ("error", found.error.as_deref().and_then(said)),
            ("output", output),
            ("chat", found.conversation_id.clone().map(Answer::from)),
        ])
    });
    let plan = run.tasks.iter().map(|task| {
        let needs = task.depends_on.iter().map(|id| id.clone().into());
        Answer::fields([
            ("id", Some(task.id.clone().into())),
            ("title", Some(task.title.clone().into())),
            ("status", Some(task.status.word().into())),
            ("dependsOn", Some(Answer::list(needs))),
            ("result", Some(task.result.clone().into())),
        ])
    });
    let agents = run.agents.iter().map(|agent| {
        Answer::fields([
            ("chat", Some(agent.conversation_id.clone().into())),
            ("title", Some(agent.title.clone().into())),
            ("role", Some(agent.role.word().into())),
            ("status", Some(agent.status.word().into())),
            ("waits", agent.wait.as_deref().and_then(said)),
        ])
    });
    let notes = run.notes.iter().filter(|note| note.kept()).map(|note| {
        Answer::fields([
            ("title", Some(note.title.clone().into())),
            ("text", Some(note.text.clone().into())),
        ])
    });
    let questions = run.questions.iter().filter(|question| question.pending());
    let history = &events[events.len().saturating_sub(40)..];
    let dynamic = run.mode == Mode::Dynamic;
    Answer::fields([
        ("title", Some(run.title.clone().into())),
        ("mode", Some(run.mode.word().into())),
        ("status", Some(run.status.word().into())),
        ("waits", said(&run.detail)),
        ("output", run.output.clone().map(Answer::from)),
        ("steps", (!dynamic).then(|| Answer::list(steps))),
        ("plan", dynamic.then(|| Answer::list(plan))),
        ("agents", dynamic.then(|| Answer::list(agents))),
        ("notes", dynamic.then(|| Answer::list(notes))),
        (
            "questions",
            Some(Answer::list(
                questions.map(|question| question.asks().into()),
            )),
        ),
        (
            "history",
            Some(Answer::list(history.iter().map(|event| {
                Answer::fields([
                    ("at", Some(event.at.clone().into())),
                    ("kind", Some(event.kind.clone().into())),
                    ("text", Some(event.text.clone().into())),
                ])
            }))),
        ),
    ])
}

/// Whether a store's answer lists runs of these ids.
pub fn named<'a>(answer: &'a Value, id: &str) -> Option<&'a Value> {
    list(answer, "docs")
        .iter()
        .find(|doc| text(doc, "id") == Some(id))
}
