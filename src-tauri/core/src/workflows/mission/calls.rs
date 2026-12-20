//! The tools an orchestrator drives its dynamic workflow with (`missionCall` in
//! src/lib/workflow-mission.ts): each answers the orchestrator in a text, or says what is wrong
//! with what it was asked.
use super::{change_agent, end_session, start_agent, state};
use crate::{
    relay_sync::json::text,
    sends::places::Place,
    workflows::{
        chat::{chat_text, persists, Chat},
        engine::{clock, static_run, Driver, NewMission, Source},
        host::{Computer, Host, Unmade},
        js::{self, Answer},
        model::{
            taken, Actor, Agent, AgentChoice, AgentStatus, AlertKind, Asked, Asker, Author, Child,
            Choice, Delivery, DriverChoice, EventInput, Mode, Note, Parent, Pending, Question,
            QuestionStatus, Reads, Role, RunStatus, Task, TaskStatus, Timer, TimerStatus,
        },
        prompts,
    },
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

/// The tools of an orchestrator.
pub const CALLS: [&str; 13] = [
    "dynamic_state",
    "dynamic_plan",
    "dynamic_spawn",
    "dynamic_message",
    "dynamic_stop",
    "dynamic_read",
    "dynamic_chats",
    "dynamic_ask",
    "dynamic_note",
    "dynamic_wait",
    "dynamic_screen",
    "dynamic_run_workflow",
    "dynamic_complete",
];

#[derive(Deserialize)]
struct StateInput {
    include: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskChange {
    id: String,
    title: Option<String>,
    description: Option<String>,
    status: Option<TaskStatus>,
    depends_on: Option<Vec<String>>,
    phase: Option<String>,
    result: Option<String>,
}
#[derive(Deserialize)]
struct PlanInput {
    tasks: Option<Vec<TaskChange>>,
    remove: Option<Vec<String>>,
}
/// Which agent a chat takes, as an orchestrator names it.
#[derive(Default, Deserialize)]
pub struct Named {
    pub provider: Option<String>,
    pub account: Option<String>,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub persistent: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpawnInput {
    title: String,
    task: String,
    task_id: Option<String>,
    computer: Option<String>,
    folder: Option<String>,
    agent: Option<Named>,
    include_context: Option<bool>,
    after: Option<Vec<String>>,
}
#[derive(Deserialize)]
struct MessageInput {
    chat: String,
    text: String,
    mode: Option<Delivery>,
}
#[derive(Deserialize)]
struct ChatInput {
    chat: String,
}
#[derive(Deserialize)]
struct ReadInput {
    chat: String,
    what: Option<Reads>,
    count: Option<u64>,
}
#[derive(Deserialize)]
struct ChatsInput {
    scope: Option<String>,
    query: Option<String>,
}
#[derive(Deserialize)]
struct OptionInput {
    label: String,
    description: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AskedInput {
    id: String,
    header: Option<String>,
    question: String,
    multi_select: Option<bool>,
    options: Option<Vec<OptionInput>>,
}
#[derive(Deserialize)]
struct AskInput {
    questions: Vec<AskedInput>,
}
#[derive(Deserialize)]
struct NoteInput {
    id: Option<String>,
    title: Option<String>,
    text: Option<String>,
    delete: Option<bool>,
}
#[derive(Deserialize)]
struct WaitInput {
    until: Option<String>,
    seconds: Option<f64>,
    reason: Option<String>,
}
#[derive(Deserialize)]
struct ScreenInput {
    op: String,
    computer: Option<String>,
    screen: String,
    action: Option<String>,
    params: Option<Map<String, Value>>,
    key: Option<String>,
    #[serde(default)]
    value: Value,
}
#[derive(Deserialize)]
struct Folder {
    computer: Option<String>,
    path: String,
}
#[derive(Deserialize)]
struct RunInput {
    id: Option<String>,
    inputs: Option<BTreeMap<String, String>>,
    goal: Option<String>,
    title: Option<String>,
    folder: Option<Folder>,
    orchestrator: Option<Named>,
    wait: Option<bool>,
}
#[derive(Deserialize)]
struct CompleteInput {
    summary: String,
    status: Option<RunStatus>,
}

/// A computer by its environment id, computer id or name.
fn find_computer(host: &dyn Host, wanted: &str) -> Option<Computer> {
    let computers = host.computers();
    let name = js::trim(wanted).to_lowercase();
    computers
        .iter()
        .find(|computer| computer.environment == wanted || computer.computer == wanted)
        .or_else(|| {
            computers
                .iter()
                .find(|computer| computer.name.to_lowercase() == name)
        })
        .cloned()
        .filter(|_| !wanted.is_empty())
}
fn named_computer(host: &dyn Host, wanted: &str) -> Result<Computer, String> {
    find_computer(host, wanted)
        .ok_or_else(|| format!("No computer is called {wanted}. dynamic_state lists them."))
}
fn own_computer(host: &dyn Host) -> Result<Computer, String> {
    let here = host.here().environment;
    let mut computers = host.computers().into_iter();
    computers
        .find(|computer| computer.environment == here)
        .ok_or_else(|| "This computer is not set up yet.".into())
}
/// An account of `provider` on a computer, by its connection or name.
fn find_account(
    host: &dyn Host,
    wanted: &str,
    provider: &str,
    computer: &Computer,
) -> Result<String, String> {
    let name = js::trim(wanted).to_lowercase();
    let accounts: Vec<_> = host
        .accounts()
        .into_iter()
        .filter(|account| {
            account.provider == provider && account.environment == computer.environment
        })
        .collect();
    accounts
        .iter()
        .find(|account| account.connection == wanted)
        .or_else(|| {
            accounts
                .iter()
                .find(|account| account.name.to_lowercase() == name)
        })
        .map(|account| account.connection.clone())
        .ok_or_else(|| {
            format!(
                "No {provider} account called {wanted} on {}.",
                computer.name
            )
        })
}

/// Answers `dynamic_screen`, which may take as long as the screen's action and changes nothing of
/// the run.
pub fn screen_call(host: &dyn Host, input: &Value) -> Result<String, String> {
    let request: ScreenInput = taken("dynamic_screen", input, &[])?;
    let computer = request
        .computer
        .as_deref()
        .and_then(|wanted| find_computer(host, wanted));
    let computer = match computer {
        Some(computer) => computer,
        None => own_computer(host)?,
    };
    let at = &computer.environment;
    let given = |name: Option<String>| name.filter(|name| !name.is_empty());
    match request.op.as_str() {
        "run" => {
            let action = given(request.action).ok_or("Name the action to run.")?;
            let params = request.params.unwrap_or_default();
            let outcome = host.run_screen(at, &request.screen, &action, params)?;
            Ok(Answer::fields([
                ("exitCode", Some(outcome.exit_code.into())),
                ("stdout", Some(outcome.stdout.into())),
                ("stderr", Some(outcome.stderr.into())),
            ])
            .pretty())
        }
        "load" => {
            let values = host.load_screen(at, &request.screen)?;
            Ok(js::pretty(&Value::Object(values)))
        }
        _ => {
            let key = given(request.key).ok_or("Name the key to save.")?;
            host.save_screen(at, &request.screen, &key, &request.value)?;
            Ok("Saved.".into())
        }
    }
}

/// Answers one of the orchestrator's tools but `dynamic_screen`.
pub fn call(driver: &mut Driver, tool: &str, input: &Value) -> Result<String, String> {
    let trimmed: &[&str] = match tool {
        "dynamic_spawn" => &["title", "task"],
        "dynamic_message" => &["text"],
        "dynamic_complete" => &["summary"],
        _ => &[],
    };
    let input: Value = taken(tool, input, trimmed)?;
    let reads = matches!(tool, "dynamic_state" | "dynamic_read" | "dynamic_chats");
    if !reads && driver.run.idle.take().is_some() {
        driver.change();
    }
    match tool {
        "dynamic_state" => {
            let input: StateInput = read(input)?;
            let include = input.include.unwrap_or_default();
            let include: Vec<&str> = include.iter().map(String::as_str).collect();
            Ok(state(driver, &include).pretty())
        }
        "dynamic_plan" => Ok(plan(driver, read(input)?)),
        "dynamic_spawn" => spawn(driver, read(input)?),
        "dynamic_message" => message(driver, read(input)?),
        "dynamic_stop" => stop(driver, read(input)?),
        "dynamic_read" => {
            let input: ReadInput = read(input)?;
            let chat = driver.host.chat(&input.chat);
            let chat = chat.ok_or("No chat has that id.")?;
            let count = input.count.unwrap_or(5) as usize;
            let text = chat_text(&chat, input.what.unwrap_or(Reads::Reply), count);
            Ok(if text.is_empty() {
                "(Nothing yet.)".into()
            } else {
                text
            })
        }
        "dynamic_chats" => Ok(chats(driver, read(input)?)),
        "dynamic_ask" => ask(driver, read(input)?),
        "dynamic_note" => note(driver, read(input)?),
        "dynamic_wait" => wait(driver, read(input)?),
        "dynamic_run_workflow" => run_workflow(driver, read(input)?),
        "dynamic_complete" => Ok(complete(driver, read(input)?)),
        _ => Err("Unknown workflow tool".into()),
    }
}

/// What a call gives, once it passed its tool's schema.
fn read<T: serde::de::DeserializeOwned>(input: Value) -> Result<T, String> {
    serde_json::from_value(input).map_err(|error| error.to_string())
}

fn plan(driver: &mut Driver, input: PlanInput) -> String {
    let at = driver.at();
    for change in input.tasks.unwrap_or_default() {
        let mut tasks = driver.run.tasks.iter_mut();
        let told = match tasks.find(|task| task.id == change.id) {
            Some(task) => {
                let before = task.status;
                let set = |field: &mut String, value: Option<String>| {
                    if let Some(value) = value {
                        *field = value;
                    }
                };
                set(&mut task.title, change.title);
                set(&mut task.description, change.description);
                set(&mut task.phase, change.phase);
                set(&mut task.result, change.result);
                task.status = change.status.unwrap_or(before);
                if let Some(needs) = change.depends_on {
                    task.depends_on = needs;
                }
                task.revision += 1;
                task.updated_at = at.clone();
                let name = if task.title.is_empty() {
                    &task.id
                } else {
                    &task.title
                };
                (task.status != before).then(|| format!("{name}: {}", task.status))
            }
            None => {
                let title = change.title.unwrap_or_else(|| change.id.clone());
                let told = format!("Planned {title}");
                driver.run.tasks.push(Task {
                    id: change.id.clone(),
                    revision: 1,
                    title,
                    description: change.description.unwrap_or_default(),
                    status: change.status.unwrap_or(TaskStatus::Planned),
                    depends_on: change.depends_on.unwrap_or_default(),
                    phase: change.phase.unwrap_or_default(),
                    result: change.result.unwrap_or_default(),
                    created_at: at.clone(),
                    updated_at: at.clone(),
                });
                Some(told)
            }
        };
        if let Some(told) = told {
            driver.event(EventInput::new("plan", told).about("taskId", &change.id));
        }
    }
    let remove: HashSet<String> = input.remove.unwrap_or_default().into_iter().collect();
    driver.run.tasks.retain(|task| !remove.contains(&task.id));
    for task in &mut driver.run.tasks {
        task.depends_on.retain(|id| !remove.contains(id));
    }
    driver.change();
    format!("The plan has {} tasks.", driver.run.tasks.len())
}

fn spawn(driver: &mut Driver, input: SpawnInput) -> Result<String, String> {
    let host = driver.host.clone();
    let project = driver
        .run
        .mission
        .as_ref()
        .and_then(|mission| mission.location.clone());
    let project_at = project.as_ref().map(|place| {
        let execution = place.execution_environment_id.as_ref();
        execution.unwrap_or(&place.environment_id).clone()
    });
    let wanted = input.computer.filter(|computer| !computer.is_empty());
    let target = match wanted {
        Some(wanted) => named_computer(&*host, &wanted)?,
        None => {
            let mut computers = host.computers().into_iter();
            match computers.find(|computer| Some(&computer.environment) == project_at.as_ref()) {
                Some(computer) => computer,
                None => own_computer(&*host)?,
            }
        }
    };
    let project = project
        .filter(|place| !place.path.is_empty() && project_at.as_ref() == Some(&target.environment));
    let path = match &input.folder {
        Some(folder) => js::trim(folder).to_owned(),
        None => project
            .as_ref()
            .map_or(String::new(), |place| place.path.clone()),
    };
    let location = match project {
        Some(place) if place.path == path => place,
        _ => Place {
            computer_id: target.computer.clone(),
            environment_id: target.environment.clone(),
            execution_environment_id: None,
            path: path.clone(),
        },
    };
    let named = input.agent.unwrap_or_default();
    let mission = driver.run.mission.as_ref();
    let workers = mission.and_then(|mission| mission.workers.clone());
    let workers = workers.unwrap_or_default();
    let provider = named
        .provider
        .or(workers.provider)
        .or(mission.map(|mission| mission.orchestrator.provider.clone()))
        .unwrap_or_else(|| "claude".into());
    if !target.providers.contains(&provider) {
        return Err(format!(
            "{} has no {provider} CLI. dynamic_state lists each computer's agents.",
            target.name
        ));
    }
    let account = named.account.filter(|account| !account.is_empty());
    let model = named.model.or(workers.model).unwrap_or_default();
    let connection = match account {
        Some(account) => Some(find_account(&*host, &account, &provider, &target)?),
        None => host.least_used(&provider, Some(&location), &model, None),
    };
    let id = host.new_id();
    let known = |chat: &String| {
        let mut agents = driver.run.agents.iter();
        agents.any(|agent| agent.conversation_id == *chat)
    };
    let after = input.after.unwrap_or_default().into_iter().filter(known);
    let after: Vec<String> = after.collect();
    let text = prompts::worker_task(
        &driver.run,
        &input.task,
        input.include_context != Some(false),
    );
    let at = driver.at();
    driver.run.agents.push(Agent {
        conversation_id: id.clone(),
        revision: 1,
        role: Role::Worker,
        title: input.title,
        task_id: input.task_id.clone().filter(|task| !task.is_empty()),
        activation_id: None,
        environment_id: target.environment.clone(),
        connection_id: connection,
        persistent: (named.persistent == Some(true) && provider == "codex").then_some(true),
        provider,
        model,
        reasoning: named.reasoning.or(workers.reasoning).unwrap_or_default(),
        location: Some(location),
        external: None,
        status: AgentStatus::Waiting,
        asking: None,
        wait_until: None,
        wait: Some("Starting".into()),
        reply_id: None,
        pending: Some(Pending {
            text,
            mode: Delivery::Next,
        }),
        after,
        started_at: at.clone(),
        ended_at: None,
    });
    let index = driver.run.agents.len() - 1;
    let mut tasks = driver.run.tasks.iter_mut();
    let task = tasks.find(|task| Some(&task.id) == input.task_id.as_ref());
    if let Some(task) = task.filter(|task| task.status == TaskStatus::Planned) {
        task.status = TaskStatus::Running;
        task.revision += 1;
        task.updated_at = at;
    }
    driver.change();
    start_agent(driver, index);
    let agent = driver.run.agents[index].clone();
    save(driver);
    let folder = if path.is_empty() {
        "(Standalone)".into()
    } else {
        path
    };
    Ok(Answer::fields([
        ("agent", Some(id.into())),
        ("status", Some(agent.status.word().into())),
        ("waits", agent.wait.map(Answer::from)),
        ("computer", Some(target.name.into())),
        ("folder", Some(folder.into())),
    ])
    .pretty())
}

/// Writes the run now. What the store could not take goes with the next look at it.
fn save(driver: &mut Driver) {
    let _ = driver.flush();
}

fn message(driver: &mut Driver, input: MessageInput) -> Result<String, String> {
    let host = driver.host.clone();
    let chat = host.chat(&input.chat);
    let chat = chat.ok_or("No chat has that id. dynamic_chats lists them.")?;
    let mut agents = driver.run.agents.iter();
    let known = agents.position(|agent| agent.conversation_id == input.chat);
    if known.is_some_and(|index| driver.run.agents[index].role == Role::Orchestrator) {
        return Err("That is your own chat.".into());
    }
    // A reply in Persistent mode may not end for days, so a message reaches it as it runs.
    let running = chat.running();
    if let Some(reply) = running {
        if input.mode == Some(Delivery::Steer) || persists(reply.get("settings")) {
            host.steer(&input.chat, &input.text)?;
            return Ok("Steered into its running reply.".into());
        }
    }
    let index = match known {
        Some(index) => index,
        None => {
            let place = chat.place();
            let runs_on = place.map(|place| {
                let execution = place.execution_environment_id;
                execution.unwrap_or(place.environment_id)
            });
            let runs_on = runs_on.unwrap_or_else(|| host.here().environment);
            driver.track(&input.chat, |agent| {
                agent.role = Role::Worker;
                agent.title = chat.title().into();
                agent.environment_id = runs_on;
                agent.connection_id = chat.connection().map(str::to_owned);
                agent.provider = chat.provider().into();
                agent.model = chat.setting("model").unwrap_or_default().into();
                agent.reasoning = chat.setting("reasoning").unwrap_or_default().into();
                agent.external = Some(true);
            });
            driver.run.agents.len() - 1
        }
    };
    change_agent(driver, index, |agent| {
        agent.pending = Some(Pending {
            text: input.text,
            mode: Delivery::Next,
        });
        agent.status = AgentStatus::Waiting;
        agent.ended_at = None;
    });
    if running.is_none() {
        start_agent(driver, index);
    }
    let agent = driver.run.agents[index].clone();
    save(driver);
    Ok(if agent.status == AgentStatus::Running {
        "Sent.".into()
    } else {
        let wait = agent.wait;
        let wait = wait.unwrap_or_else(|| "it goes out when its reply ends".into());
        format!("Queued: {wait}.")
    })
}

fn stop(driver: &mut Driver, input: ChatInput) -> Result<String, String> {
    let host = driver.host.clone();
    let chat = host.chat(&input.chat).ok_or("No chat has that id.")?;
    let at = driver.at();
    let mut agents = driver.run.agents.iter_mut();
    let agent = agents.find(|agent| agent.conversation_id == input.chat);
    if let Some(agent) = agent.filter(|agent| agent.pending.is_some()) {
        agent.pending = None;
        if agent.status == AgentStatus::Waiting {
            agent.status = AgentStatus::Stopped;
            agent.ended_at = Some(at);
        }
        agent.revision += 1;
        driver.change();
    }
    if chat.running().is_some() {
        host.stop_chat(&input.chat)?;
    }
    Ok("Stopped.".into())
}

fn chats(driver: &Driver, input: ChatsInput) -> String {
    let host = &driver.host;
    let own: HashSet<&str> = driver
        .run
        .agents
        .iter()
        .map(|agent| agent.conversation_id.as_str())
        .collect();
    let all = input.scope.as_deref() == Some("all");
    let query = input.query.unwrap_or_default().to_lowercase();
    let computers = host.computers();
    let accounts = host.accounts();
    let listed = host.chats();
    let listed = listed
        .iter()
        .filter(|chat| all || own.contains(chat.id.as_str()))
        .filter(|chat| chat.title.to_lowercase().contains(&query))
        .map(|chat| {
            let place = chat.location.as_ref();
            let runs_on = place.map(|place| {
                let execution = place.execution_environment_id.as_ref();
                execution.unwrap_or(&place.environment_id)
            });
            let computer = computers
                .iter()
                .find(|computer| Some(&computer.environment) == runs_on);
            let connection = text(&chat.settings, "connectionId");
            let account = accounts
                .iter()
                .find(|account| Some(account.connection.as_str()) == connection);
            let folder = place.map(|place| place.path.clone());
            let folder = folder.filter(|path| !path.is_empty());
            let provider = text(&chat.settings, "provider").unwrap_or_default();
            Answer::fields([
                ("id", Some(chat.id.clone().into())),
                ("title", Some(chat.title.clone().into())),
                (
                    "computer",
                    Some(computer.map_or("", |computer| &computer.name).into()),
                ),
                (
                    "folder",
                    Some(folder.unwrap_or_else(|| "(Standalone)".into()).into()),
                ),
                ("agent", Some(provider.into())),
                (
                    "account",
                    Some(account.map_or("", |account| &account.name).into()),
                ),
                ("status", Some(chat.status.clone().into())),
                ("updatedAt", Some(chat.updated_at.clone().into())),
                (
                    "workflow",
                    own.contains(chat.id.as_str()).then(|| true.into()),
                ),
            ])
        });
    Answer::list(listed).pretty()
}

fn ask(driver: &mut Driver, input: AskInput) -> Result<String, String> {
    let ids: HashSet<&String> = input.questions.iter().map(|asked| &asked.id).collect();
    if ids.len() != input.questions.len() {
        return Err("Give each question its own id.".into());
    }
    let id = driver.host.new_id();
    let option = |option: OptionInput| Choice {
        label: option.label,
        description: option.description.unwrap_or_default(),
    };
    let questions = input.questions.into_iter().map(|asked| Asked {
        id: asked.id,
        header: asked.header.unwrap_or_default(),
        question: asked.question,
        options: asked
            .options
            .unwrap_or_default()
            .into_iter()
            .map(option)
            .collect(),
        multi_select: asked.multi_select == Some(true),
    });
    let question = Question {
        id: id.clone(),
        revision: 1,
        status: QuestionStatus::Pending,
        source: Asker::Orchestrator,
        activation_id: None,
        confirm: None,
        created_at: driver.at(),
        questions: questions.collect(),
        answers: None,
        skipped: None,
        answered_at: None,
        answered_by: None,
    };
    let asks = question.asks();
    driver.run.questions.push(question);
    driver.alert(AlertKind::Question, asks.clone());
    driver.event(EventInput::new("question", asks));
    Ok(format!(
        "Asked (question {id}). The answer arrives with a later turn; keep working meanwhile."
    ))
}

/// The short id of a note or timer.
fn short_id(host: &dyn Host) -> String {
    let mut id = host.new_id();
    id.truncate(8);
    id
}

fn note(driver: &mut Driver, input: NoteInput) -> Result<String, String> {
    let at = driver.at();
    let given = input.id.filter(|id| !id.is_empty());
    let mut notes = driver.run.notes.iter_mut();
    let existing = notes.find(|note| Some(&note.id) == given.as_ref());
    if input.delete == Some(true) {
        let note = existing.ok_or("No note has that id.")?;
        note.deleted = Some(true);
        note.revision += 1;
        note.updated_at = at;
        driver.change();
        return Ok("Deleted.".into());
    }
    if let Some(note) = existing {
        if let Some(title) = input.title {
            note.title = title;
        }
        if let Some(text) = input.text {
            note.text = text;
        }
        note.revision += 1;
        note.updated_at = at;
        note.author = Author::Orchestrator;
        note.deleted = None;
        let told = format!("Note {} updated.", note.id);
        driver.change();
        return Ok(told);
    }
    let id = given.unwrap_or_else(|| short_id(&*driver.host));
    let title = input.title.unwrap_or_default();
    let told = if title.is_empty() { &id } else { &title };
    let told = format!("Noted {told}");
    driver.run.notes.push(Note {
        id: id.clone(),
        revision: 1,
        title,
        text: input.text.unwrap_or_default(),
        author: Author::Orchestrator,
        updated_at: at,
        deleted: None,
    });
    driver.event(EventInput::new("note", told));
    Ok(format!("Note {id} saved."))
}

fn wait(driver: &mut Driver, input: WaitInput) -> Result<String, String> {
    let until = input.until.filter(|until| !until.is_empty());
    let at = match (&until, input.seconds) {
        (Some(until), _) => js::parse_date(until),
        (None, Some(seconds)) => Some(driver.now().saturating_add((seconds * 1000.0) as i64)),
        _ => None,
    };
    let at = at.ok_or("Give until as an ISO time, or seconds.")?;
    let id = short_id(&*driver.host);
    let reason = input.reason.unwrap_or_default();
    let told = if reason.is_empty() {
        format!("Timer for {}", clock(at))
    } else {
        format!("Timer for {}: {reason}", clock(at))
    };
    driver.run.timers.push(Timer {
        id: id.clone(),
        at: js::iso(at),
        reason,
        status: TimerStatus::Pending,
        created_at: driver.at(),
    });
    driver.event(EventInput::new("wait", told));
    let at = js::iso(at);
    Ok(format!(
        "Timer {id} set for {at}. End your turn; you are woken then."
    ))
}

fn run_workflow(driver: &mut Driver, input: RunInput) -> Result<String, String> {
    let host = driver.host.clone();
    let waits = input.wait.unwrap_or(true);
    // It runs where this one does, and may continue where this one may.
    let runs = DriverChoice {
        preferred: host.here().environment,
        elsewhere: driver.run.driver.elsewhere,
        continue_on: driver.run.driver.continue_on.clone(),
    };
    let actor = Actor::Workflow {
        run_id: driver.id.clone(),
    };
    let now = driver.now();
    let goal = input.goal.as_deref().map(js::trim).unwrap_or_default();
    let mut child = if goal.is_empty() {
        let id = input.id.as_deref().map(js::trim).unwrap_or_default();
        if id.is_empty() {
            return Err("Give the id of a saved workflow, or a goal for a dynamic one.".into());
        }
        let found = host.definition(id)?;
        let (definition, revision) =
            found.ok_or("No saved workflow has that id. workflow_list lists them.")?;
        let source = Source {
            id,
            revision,
            definition: &definition,
        };
        let inputs = input.inputs.unwrap_or_default();
        static_run(&source, &inputs, runs, actor, None, now, || host.new_id())
    } else {
        // A dynamic workflow of its own: in the folder given, else this one's, with the
        // orchestrator given, else this one's choice.
        let mission = driver.run.mission.as_ref();
        let location = match &input.folder {
            Some(folder) => {
                let wanted = folder.computer.as_deref().filter(|name| !name.is_empty());
                let computer = match wanted {
                    Some(wanted) => named_computer(&*host, wanted)?,
                    None => own_computer(&*host)?,
                };
                Some(Place {
                    computer_id: computer.computer,
                    environment_id: computer.environment,
                    execution_environment_id: None,
                    path: js::trim(&folder.path).into(),
                })
            }
            None => mission.and_then(|mission| mission.location.clone()),
        };
        let base = mission.map(|mission| mission.orchestrator.clone());
        let base = base.unwrap_or_else(|| AgentChoice {
            provider: "claude".into(),
            ..AgentChoice::default()
        });
        let named = input.orchestrator.unwrap_or_default();
        let chosen = named.provider.is_some();
        let provider = named.provider.unwrap_or_else(|| base.provider.clone());
        let same = provider == base.provider;
        let kept = |value: &str| {
            if same {
                value.to_owned()
            } else {
                String::new()
            }
        };
        let connection_id = match named.account.filter(|account| !account.is_empty()) {
            Some(account) => find_account(&*host, &account, &provider, &own_computer(&*host)?)?,
            None if chosen => String::new(),
            None => kept(&base.connection_id),
        };
        NewMission {
            title: input.title.unwrap_or_default(),
            text: goal.into(),
            location,
            orchestrator: AgentChoice {
                location: None,
                connection_id,
                model: named.model.unwrap_or_else(|| kept(&base.model)),
                reasoning: named.reasoning.unwrap_or_else(|| kept(&base.reasoning)),
                provider,
                persistent: None,
            },
            driver: runs,
            actor,
        }
        .run(now)
    };
    let run = host.new_id();
    child.parent = Some(Parent {
        run_id: driver.id.clone(),
        activation_id: None,
    });
    driver.run.children.push(Child {
        run_id: run.clone(),
        revision: 1,
        title: child.title.clone(),
        activation_id: None,
        wait: waits,
        status: RunStatus::Running,
        output: None,
    });
    driver.change();
    // Recorded before it exists, so a driver that stops in between still follows it.
    let made = driver.flush().map_err(Unmade::Unreached);
    let made = made.and_then(|()| host.create_run(&run, &child));
    if let Err(error) = made {
        driver.run.children.retain(|child| child.run_id != run);
        driver.change();
        return Err(match error {
            Unmade::Exists => "That run exists already.".into(),
            Unmade::Unreached(error) => error,
        });
    }
    let title = &child.title;
    let told = EventInput::new("workflow", format!("Started {title}"));
    driver.event(told.about("runId", &run));
    let what = if child.mode == Mode::Dynamic {
        "the dynamic workflow"
    } else {
        "the workflow"
    };
    let hears = if waits {
        " Its result arrives with a later turn when it ends."
    } else {
        ""
    };
    Ok(format!("Run {run} of {what} \"{title}\" started.{hears}"))
}

fn complete(driver: &mut Driver, input: CompleteInput) -> String {
    let host = driver.host.clone();
    let at = driver.at();
    let completed = input.status != Some(RunStatus::Failed);
    let status = if completed {
        RunStatus::Completed
    } else {
        RunStatus::Failed
    };
    let run = &mut driver.run;
    for agent in &mut run.agents {
        if agent.role == Role::Orchestrator || !agent.status.live() {
            continue;
        }
        let chat = host.chat(&agent.conversation_id);
        if chat.as_ref().and_then(Chat::running).is_some() {
            let _ = host.stop_chat(&agent.conversation_id);
        }
        agent.status = AgentStatus::Stopped;
        agent.ended_at = Some(at.clone());
        agent.revision += 1;
        agent.pending = None;
    }
    for question in run
        .questions
        .iter_mut()
        .filter(|question| question.pending())
    {
        question.cancel();
    }
    for timer in &mut run.timers {
        if timer.status == TimerStatus::Pending {
            timer.status = TimerStatus::Cancelled;
        }
    }
    // The plan settles: a task whose agents all finished is done, one still going is cancelled.
    for task in &mut run.tasks {
        if !matches!(task.status, TaskStatus::Running | TaskStatus::Blocked) {
            continue;
        }
        let agents = run.agents.iter();
        let agents: Vec<&Agent> = agents
            .filter(|agent| agent.task_id.as_ref() == Some(&task.id))
            .collect();
        let done = agents.iter().all(|agent| agent.status == AgentStatus::Done);
        task.status = if done && !agents.is_empty() {
            TaskStatus::Done
        } else {
            TaskStatus::Cancelled
        };
        task.revision += 1;
        task.updated_at = at.clone();
    }
    run.status = status;
    run.ended_at = Some(at);
    run.detail.clear();
    run.inbox.clear();
    let said = match js::first_line(&input.summary) {
        "" => input.summary.clone(),
        line => line.to_owned(),
    };
    run.output = Some(input.summary);
    for index in 0..driver.run.sessions.len() {
        if driver.run.sessions[index].ended_at.is_none() {
            end_session(driver, index, AgentStatus::Done);
        }
    }
    let (told, kind) = if completed {
        ("Workflow complete", AlertKind::Completed)
    } else {
        ("Workflow failed", AlertKind::Failed)
    };
    driver.event(EventInput::new(status.word(), told));
    driver.alert(kind, said);
    driver.close_chats();
    driver.change();
    if completed {
        "The workflow is complete.".into()
    } else {
        "The workflow ended as failed.".into()
    }
}
