//! Dynamic workflows, as src/lib/workflow-mission.ts drives them: an
//! orchestrator agent's chat on the computer driving the run, woken with what happened since its
//! last turn, and the agents it starts. The driver keeps everything that outlives a session in the
//! run: plan, agents, notes, questions, timers and what the orchestrator has not heard yet.
//! Internally, and in saved runs, a dynamic workflow is still called a mission.
mod calls;

pub use calls::{call, screen_call, CALLS};

use super::{
    chat::{self, at_a_limit, uncertain, Chat},
    engine::{clock, Driver},
    host::NewChat,
    js::{self, Answer},
    model::{
        AgentStatus, AlertKind, Delivery, EventInput, Idle, InboxItem, InboxKind, Mission, Pending,
        QuestionStatus, Role, Run, RunStatus, Session, SessionReason, TaskStatus, TimerStatus,
    },
    prompts::{self, Heard},
    usage,
};
use crate::{
    relay_sync::json::{message_text, text},
    sends::places::{self, Place},
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const MINUTE: i64 = 60_000;
/// How long the orchestrator waits after an event before hearing it, gathering others.
const GATHER: i64 = 3_000;
/// Reminders after turns that leave nothing in progress, in minutes.
const REMINDERS: [i64; 5] = [1, 5, 15, 30, 60];

/// Advances a dynamic workflow once (`tickMission`).
pub fn tick(driver: &mut Driver) -> Result<(), String> {
    watch_computers(driver);
    follow_agents(driver);
    fire_timers(driver);
    hear_answers(driver);
    hear_children(driver);
    if driver.run.status != RunStatus::Running {
        return Ok(());
    }
    start_waiting_agents(driver);
    drive_orchestrator(driver)?;
    update_detail(driver);
    Ok(())
}

// ---- What the orchestrator hears ------------------------------------------------------------------

fn watch_computers(driver: &mut Driver) {
    let live = |driver: &Driver| -> Vec<(String, String)> {
        let agents = driver.run.agents.iter();
        agents
            .filter(|agent| agent.status.live())
            .map(|agent| (agent.environment_id.clone(), agent.title.clone()))
            .collect()
    };
    let used: BTreeSet<String> = live(driver).into_iter().map(|(at, _)| at).collect();
    for environment in used {
        let Some(online) = driver.host.online(&environment) else {
            continue;
        };
        let before = driver.online.insert(environment.clone(), online);
        if before.is_none_or(|before| before == online) {
            continue;
        }
        let name = computer_name(driver, &environment);
        let agents: Vec<String> = live(driver)
            .into_iter()
            .filter(|(at, _)| *at == environment)
            .map(|(_, title)| format!("\"{title}\""))
            .collect();
        let (heard, told) = if online {
            (
                format!("{name} is back online."),
                format!("{name} is back online"),
            )
        } else {
            let agents = agents.join(", ");
            (
                format!("{name} went offline. Agents there wait for it: {agents}."),
                format!("{name} went offline"),
            )
        };
        driver.inbox(InboxKind::Computer, heard, None);
        driver.event(EventInput::new("computer", told).about("environmentId", &environment));
    }
}

/// Keeps each agent in step with the reply the workflow waits for (`reconcileAgents`).
fn follow_agents(driver: &mut Driver) {
    for index in 0..driver.run.agents.len() {
        let agent = &driver.run.agents[index];
        if agent.role == Role::Orchestrator || agent.status != AgentStatus::Running {
            continue;
        }
        let Some(reply) = agent.reply_id.as_deref() else {
            continue;
        };
        let Some(chat) = driver.host.chat(&agent.conversation_id) else {
            continue;
        };
        let Some(reply) = chat.message(reply) else {
            continue;
        };
        if chat::status(reply) != "running" {
            agent_replied(driver, index, reply);
        }
    }
}

/// The agent continues its task once it can, in the same chat.
fn resumes(driver: &mut Driver, index: usize, wait: String, until: Option<i64>) {
    let text = prompts::agent_resume("Continue your task.");
    change_agent(driver, index, |agent| {
        agent.status = AgentStatus::Waiting;
        agent.wait = Some(wait);
        agent.wait_until = until.map(js::iso).or(agent.wait_until.take());
        agent.pending = Some(Pending {
            text,
            mode: Delivery::Next,
        });
    });
}

fn agent_replied(driver: &mut Driver, index: usize, reply: &Value) {
    let now = driver.now();
    let agent = &driver.run.agents[index];
    let (id, title) = (agent.conversation_id.clone(), agent.title.clone());
    let (task, external) = (agent.task_id.clone(), agent.external == Some(true));
    let message = text(reply, "id").unwrap_or_default().to_owned();
    if chat::status(reply) == "complete" {
        let queued = agent.pending.is_some();
        change_agent(driver, index, |agent| {
            agent.status = if queued {
                AgentStatus::Waiting
            } else {
                AgentStatus::Done
            };
            agent.ended_at = (!queued).then(|| js::iso(now));
            agent.wait = queued.then(|| "Sending your next message".into());
        });
        let heard = format!("Agent \"{title}\" ({id}) finished.");
        driver.inbox(InboxKind::Agent, heard, Some((&id, &message)));
        let mut told = EventInput::new("agent", format!("{title} finished"))
            .about("conversationId", &id)
            .about("messageId", &message);
        if let Some(task) = task {
            told = told.about("taskId", &task);
        }
        driver.event(told);
        if !queued && !external {
            driver.host.release(&id, false);
        }
        return;
    }
    if at_a_limit(reply) {
        let (connection, provider, model) = (
            agent.connection_id.clone(),
            agent.provider.clone(),
            agent.model.clone(),
        );
        driver.host.refresh_usage(connection.as_deref(), &provider);
        let until = driver
            .exhausted(connection.as_deref(), &provider, &model)
            .unwrap_or(now + 15 * MINUTE);
        let at = clock(until);
        let wait = format!("Waiting for a usage reset at {at}");
        resumes(driver, index, wait, Some(until));
        driver.event(
            EventInput::new("usage", format!("{title} waits for a usage reset at {at}"))
                .about("conversationId", &id),
        );
        return;
    }
    if cut_off(reply) {
        resumes(driver, index, "Interrupted; continuing".into(), None);
        return;
    }
    if uncertain(reply) {
        // Its computer may still run it; a later copy of the chat says how it ended.
        match agent.wait_until.as_deref().map(js::parse_date) {
            None => change_agent(driver, index, |agent| {
                agent.wait_until = Some(js::iso(now + 5 * MINUTE));
            }),
            Some(Some(until)) if until <= now => {
                driver.run.agents[index].wait_until = None;
                let wait = "Lost touch with its computer; continuing";
                resumes(driver, index, wait.into(), None);
            }
            Some(_) => {}
        }
        return;
    }
    let stopped = chat::status(reply) == "cancelled";
    let error = match text(reply, "error") {
        Some(error) if !(stopped && error.is_empty()) => error.to_owned(),
        _ if stopped => "Its reply was stopped.".into(),
        _ => "Its reply failed.".into(),
    };
    let ended = if stopped { "stopped" } else { "failed" };
    change_agent(driver, index, |agent| {
        agent.status = if stopped {
            AgentStatus::Stopped
        } else {
            AgentStatus::Failed
        };
        agent.ended_at = Some(js::iso(now));
        agent.wait = Some(error.clone());
    });
    let heard = format!("Agent \"{title}\" ({id}) {ended}: {error}");
    driver.inbox(InboxKind::Agent, heard, Some((&id, &message)));
    driver.event(
        EventInput::new("agent", format!("{title} {ended}: {error}")).about("conversationId", &id),
    );
}

/// Whether a reply ended without an end of its own, so its agent continues.
fn cut_off(reply: &Value) -> bool {
    let error = chat::error(reply).unwrap_or_default().to_lowercase();
    [
        "interrupted when the app closed",
        "no longer running",
        "went on in the original",
        "never reached the other computer",
    ]
    .iter()
    .any(|words| error.contains(words))
}

fn change_agent(driver: &mut Driver, index: usize, change: impl FnOnce(&mut super::model::Agent)) {
    let agent = &mut driver.run.agents[index];
    change(agent);
    agent.revision += 1;
    driver.change();
}

fn fire_timers(driver: &mut Driver) {
    let now = driver.now();
    for index in 0..driver.run.timers.len() {
        let timer = &mut driver.run.timers[index];
        if timer.status != TimerStatus::Pending
            || js::parse_date(&timer.at).is_some_and(|at| at > now)
        {
            continue;
        }
        timer.status = TimerStatus::Fired;
        let reason = if timer.reason.is_empty() {
            String::new()
        } else {
            format!(" \"{}\"", timer.reason)
        };
        driver.inbox(InboxKind::Timer, format!("Timer{reason} fired."), None);
    }
}

fn hear_answers(driver: &mut Driver) {
    for index in 0..driver.run.questions.len() {
        let question = &driver.run.questions[index];
        if question.source != super::model::Asker::Orchestrator || question.pending() {
            continue;
        }
        let key = format!("q:{}", question.id);
        if driver.run.handled.contains(&key) {
            continue;
        }
        let asked = question.asks();
        let heard = if question.status == QuestionStatus::Cancelled {
            format!("Your question \"{asked}\" was withdrawn.")
        } else {
            let answer = question.answer_text();
            format!("The user answered \"{asked}\": {answer}")
        };
        driver.run.handled.push(key);
        driver.inbox(InboxKind::Answer, heard, None);
    }
}

fn hear_children(driver: &mut Driver) {
    for index in 0..driver.run.children.len() {
        let child = &driver.run.children[index];
        if !child.status.active() {
            continue;
        }
        let Some(known) = driver
            .host
            .known_run(&child.run_id)
            .filter(|known| !known.status.active())
        else {
            continue;
        };
        let child = &mut driver.run.children[index];
        child.status = known.status;
        child.output = known.output.clone();
        child.revision += 1;
        let output = known.output.as_deref().filter(|output| !output.is_empty());
        let heard = format!(
            "Workflow \"{}\" ({}) {}.{}",
            child.title,
            child.run_id,
            known.status,
            output.map_or(String::new(), |output| format!(" Its output:\n\n{output}"))
        );
        if child.wait {
            driver.inbox(InboxKind::Workflow, heard, None);
        }
        driver.change();
    }
}

// ---- Agents ---------------------------------------------------------------------------------------

/// Sends waiting agents their message once their computer, account and usage allow it.
fn start_waiting_agents(driver: &mut Driver) {
    for index in 0..driver.run.agents.len() {
        let agent = &driver.run.agents[index];
        if agent.role == Role::Orchestrator
            || agent.status != AgentStatus::Waiting
            || agent.pending.is_none()
        {
            continue;
        }
        let waits = agent.wait_until.as_deref().and_then(js::parse_date);
        if waits.is_none_or(|until| until <= driver.now()) {
            start_agent(driver, index);
        }
    }
}

/// Starts or continues an agent's chat, or says what it waits for (`startAgent`).
fn start_agent(driver: &mut Driver, index: usize) {
    let agent = driver.run.agents[index].clone();
    let Some(pending) = agent.pending.clone() else {
        return;
    };
    let waits = |driver: &mut Driver, wait: String, until: Option<i64>| {
        let until = until.map(js::iso);
        let known = &driver.run.agents[index];
        if until.is_none() && known.wait.as_ref() == Some(&wait) {
            return;
        }
        change_agent(driver, index, |agent| {
            agent.wait = Some(wait);
            if until.is_some() {
                agent.wait_until = until;
            }
        });
    };
    let host = driver.host.clone();
    let existing = host.chat(&agent.conversation_id);
    if existing
        .as_ref()
        .is_some_and(|chat| chat.running().is_some())
    {
        return waits(driver, "Waiting for its reply to end".into(), None);
    }
    let mut settings = match &existing {
        Some(chat) => chat.settings().clone(),
        None => {
            let mut settings = json!({
                "provider": agent.provider,
                "model": agent.model,
                "reasoning": agent.reasoning,
                "instructions": "",
            });
            if agent.persistent == Some(true) {
                settings["persistent"] = true.into();
            }
            if let Some(connection) = &agent.connection_id {
                settings["connectionId"] = connection.as_str().into();
            }
            settings
        }
    };
    let place = existing
        .as_ref()
        .and_then(Chat::place)
        .or(agent.location.clone());
    let connection = |settings: &Value| {
        text(settings, "connectionId")
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    let provider = text(&settings, "provider").unwrap_or("claude").to_owned();
    let model = text(&settings, "model").unwrap_or_default().to_owned();
    // An agent spawned while no account could take it takes one once one can.
    if existing.is_none() && connection(&settings).is_none() {
        if let Some(chosen) = host.least_used(&provider, place.as_ref(), &model, None) {
            settings["connectionId"] = chosen.into();
        }
    }
    let now = driver.now();
    if let Some(reason) = host.readiness(&settings, place.as_ref()).reason() {
        return waits(driver, reason, Some(now + 30_000));
    }
    let used = connection(&settings);
    if let Some(until) = driver.exhausted(used.as_deref(), &provider, &model) {
        let other = if existing.is_some() {
            None
        } else {
            host.least_used(&provider, place.as_ref(), &model, used.as_deref())
        };
        let other =
            other.filter(|other| driver.exhausted(Some(other), &provider, &model).is_none());
        let Some(other) = other else {
            let wait = format!("Waiting for a usage reset at {}", clock(until));
            return waits(driver, wait, Some(until));
        };
        settings["connectionId"] = other.into();
    }
    let used = connection(&settings);
    let sent = match &existing {
        Some(chat) => host.send(chat.id(), &pending.text, None),
        None => host.start_chat(NewChat {
            id: agent.conversation_id.clone(),
            title: format!("{} · {}", driver.run.title, agent.title),
            location: place,
            settings,
            text: pending.text,
            mission: None,
        }),
    };
    match sent {
        Ok(reply) => {
            change_agent(driver, index, |agent| {
                agent.status = AgentStatus::Running;
                agent.reply_id = Some(reply);
                agent.pending = None;
                agent.wait = None;
                agent.wait_until = None;
                agent.connection_id = used;
                agent.ended_at = None;
            });
            let mut told = EventInput::new("agent", format!("{} started", agent.title))
                .about("conversationId", &agent.conversation_id)
                .about("environmentId", &agent.environment_id);
            if let Some(task) = &agent.task_id {
                told = told.about("taskId", task);
            }
            driver.event(told);
        }
        Err(error) => waits(driver, error, Some(now + MINUTE)),
    }
}

// ---- The orchestrator -----------------------------------------------------------------------------

fn in_flight(run: &Run) -> bool {
    run.agents
        .iter()
        .any(|agent| agent.role != Role::Orchestrator && agent.status.live())
        || run.questions.iter().any(|question| question.pending())
        || run
            .timers
            .iter()
            .any(|timer| timer.status == TimerStatus::Pending)
        || run
            .children
            .iter()
            .any(|child| child.wait && child.status.active())
}

/// Ends an orchestrator session, and its chat's part in the run's agents with it.
fn end_session(driver: &mut Driver, index: usize, status: AgentStatus) {
    let at = driver.at();
    let session = &mut driver.run.sessions[index];
    session.ended_at.get_or_insert_with(|| at.clone());
    let chat = session.conversation_id.clone();
    let mut agents = driver.run.agents.iter_mut();
    if let Some(agent) = agents.find(|agent| agent.conversation_id == chat) {
        if agent.status.live() {
            agent.status = status;
            agent.ended_at = Some(at);
            agent.revision += 1;
        }
    }
    driver.change();
}

/// The current session on this computer, ending one that belongs to another.
fn current_session(driver: &mut Driver) -> Option<(usize, Chat)> {
    let here = driver.host.here().environment;
    for index in 0..driver.run.sessions.len() {
        let session = &driver.run.sessions[index];
        if session.ended_at.is_none() && session.environment_id != here {
            end_session(driver, index, AgentStatus::Done);
        }
    }
    let sessions = driver.run.sessions.iter().enumerate();
    sessions
        .filter(|(_, session)| session.ended_at.is_none() && session.environment_id == here)
        .find_map(|(index, session)| Some((index, driver.host.chat(&session.conversation_id)?)))
}

fn drive_orchestrator(driver: &mut Driver) -> Result<(), String> {
    let host = driver.host.clone();
    let now = driver.now();
    let Some((at, chat)) = current_session(driver) else {
        // A session whose chat has not arrived yet, from a driver that created it before going
        // away.
        let here = host.here().environment;
        let mut sessions = driver.run.sessions.iter();
        let waiting = sessions
            .position(|session| session.ended_at.is_none() && session.environment_id == here);
        if let Some(index) = waiting {
            let started = js::parse_date(&driver.run.sessions[index].started_at);
            if started.is_some_and(|started| started > now - 2 * MINUTE) {
                return Ok(());
            }
            end_session(driver, index, AgentStatus::Done);
        }
        return start_session(driver);
    };
    if chat.running().is_some() {
        return Ok(());
    }
    // The reply the engine sent may not have reached this copy of the chat yet.
    let sent = driver.run.sessions[at].reply_id.as_deref();
    if sent.is_some_and(|sent| chat.message(sent).is_none()) {
        return Ok(());
    }
    let retry = driver.run.sessions[at].retry_at.clone();
    if retry
        .as_deref()
        .and_then(js::parse_date)
        .is_some_and(|retry| retry > now)
    {
        return Ok(());
    }
    // The reply the engine asked for, or the one to a message you wrote in the chat.
    let last = chat.messages().last().filter(|last| chat::assistant(last));
    if let Some(last) = last.filter(|last| chat::status(last) != "complete") {
        if at_a_limit(last) {
            orchestrator_at_a_limit(driver, at, &chat, retry.is_some());
            return Ok(());
        }
        if cut_off(last) {
            send(driver, at, &chat, prompts::mission_resume());
            return Ok(());
        }
        if chat::status(last) == "error" {
            let error = chat::error(last).unwrap_or_default();
            orchestrator_failed(driver, at, &chat, error, retry.is_some());
            return Ok(());
        }
        // Stopped in its chat: it waits for the next event or reminder.
    } else if last.is_some() && driver.run.sessions[at].failures > 0 {
        driver.run.sessions[at].failures = 0;
        driver.change();
    }
    if !driver.run.inbox.is_empty() {
        let oldest = driver
            .run
            .inbox
            .iter()
            .filter_map(|item| js::parse_date(&item.at))
            .min();
        let gathering = oldest.is_some_and(|oldest| now - oldest < GATHER);
        if gathering && driver.run.inbox.len() < 8 {
            return Ok(());
        }
        let items = std::mem::take(&mut driver.run.inbox);
        driver.run.idle = None;
        driver.change();
        let update = {
            let heard: Vec<Heard> = items.iter().map(|item| heard(driver, item)).collect();
            prompts::mission_update(&heard, &status_line(&driver.run))
        };
        if !send(driver, at, &chat, &update) {
            // What it could not be told is still to hear.
            driver.run.inbox.splice(..0, items);
        }
        return Ok(());
    }
    if in_flight(&driver.run) {
        if driver.run.idle.take().is_some() {
            driver.change();
        }
        return Ok(());
    }
    // Nothing in progress and nothing to hear: remind it, at growing intervals.
    let later = |count: usize| js::iso(now + REMINDERS[count.min(REMINDERS.len() - 1)] * MINUTE);
    let Some(idle) = driver.run.idle.clone() else {
        driver.run.idle = Some(Idle {
            count: 0,
            at: later(0),
        });
        driver.change();
        return Ok(());
    };
    if js::parse_date(&idle.at).is_some_and(|at| at > now) {
        return Ok(());
    }
    let count = idle.count + 1;
    driver.run.idle = Some(Idle {
        count,
        at: later(count as usize),
    });
    if count == 3 {
        driver.alert(AlertKind::Notify, "The workflow has nothing in progress.");
    }
    send(driver, at, &chat, &prompts::mission_reminder(count));
    Ok(())
}

/// What an inbox item says, with the reply it tells of where that completed.
fn heard<'a>(driver: &Driver, item: &'a InboxItem) -> Heard<'a> {
    let reply = || {
        let chat = driver.host.chat(item.conversation_id.as_deref()?)?;
        let message = chat.message(item.message_id.as_deref()?)?;
        let tells = item.kind == InboxKind::Agent && chat::status(message) == "complete";
        tells.then(|| message_text(message))
    };
    let reply = reply();
    let agent = reply.as_ref().and_then(|_| {
        let mut agents = driver.run.agents.iter();
        agents
            .find(|agent| Some(&agent.conversation_id) == item.conversation_id.as_ref())
            .map(|agent| agent.title.clone())
    });
    Heard { item, reply, agent }
}

fn orchestrator_at_a_limit(driver: &mut Driver, at: usize, chat: &Chat, retried: bool) {
    let (connection, provider) = (chat.connection(), chat.provider());
    let model = chat.setting("model").unwrap_or_default();
    let host = driver.host.clone();
    host.refresh_usage(connection, provider);
    let other = host
        .least_used(provider, chat.place().as_ref(), model, connection)
        .filter(|other| driver.exhausted(Some(other), provider, model).is_none());
    if let Some(other) = other {
        host.switch_account(chat.id(), &other);
        let told = "The orchestrator continues on another account";
        driver.event(EventInput::new("usage", told));
        driver.run.sessions[at].retry_at = None;
        send(driver, at, chat, prompts::mission_resume());
        return;
    }
    if retried {
        driver.run.sessions[at].retry_at = None;
        send(driver, at, chat, prompts::mission_resume());
        return;
    }
    let until = driver
        .exhausted(connection, provider, model)
        .unwrap_or(driver.now() + 15 * MINUTE);
    let told = format!(
        "The orchestrator waits for a usage reset at {}",
        clock(until)
    );
    driver.event(EventInput::new("usage", told));
    driver.run.sessions[at].retry_at = Some(js::iso(until));
}

fn orchestrator_failed(driver: &mut Driver, at: usize, chat: &Chat, error: &str, retried: bool) {
    if retried {
        driver.run.sessions[at].retry_at = None;
        send(driver, at, chat, &prompts::mission_retry(error));
        return;
    }
    // Each failure counts once: when it is first seen, before the wait for its retry.
    let now = driver.now();
    let session = &mut driver.run.sessions[at];
    session.failures += 1;
    if session.failures >= 3 {
        end_session(driver, at, AgentStatus::Failed);
        let told = "The orchestrator failed three times; starting a new session";
        driver.event(EventInput::new("session", told));
        return;
    }
    let wait = 30_000 * 4_i64.pow(session.failures as u32 - 1);
    session.retry_at = Some(js::iso(now + wait));
    driver.change();
}

/// Sends the orchestrator its next message, and returns whether it went.
fn send(driver: &mut Driver, at: usize, chat: &Chat, text: &str) -> bool {
    let sent = driver.host.send(chat.id(), text, None);
    let later = js::iso(driver.now() + MINUTE);
    let session = &mut driver.run.sessions[at];
    match sent {
        Ok(reply) => {
            session.reply_id = Some(reply);
            session.turns += 1;
            driver.change();
            true
        }
        Err(error) => {
            session.retry_at = Some(later);
            let told = format!("The orchestrator could not be reached: {error}");
            driver.event(EventInput::new("error", told));
            false
        }
    }
}

/// Starts an orchestrator session on this computer, briefed with the goal and its state.
fn start_session(driver: &mut Driver) -> Result<(), String> {
    let host = driver.host.clone();
    let here = host.here();
    let Some(mission) = driver.run.mission.clone() else {
        return Ok(());
    };
    let Mission {
        location,
        orchestrator: choice,
        ..
    } = &mission;
    let fleet = host.fleet();
    let executes = |place: &Place| {
        let environment = place
            .execution_environment_id
            .as_ref()
            .unwrap_or(&place.environment_id);
        places::execution_host(&fleet, environment) == here.environment
    };
    let location = location.clone().filter(executes).unwrap_or_else(|| Place {
        computer_id: here.computer.clone(),
        environment_id: here.environment.clone(),
        ..Place::default()
    });
    let own = places::connection(&fleet, &choice.connection_id)
        .and_then(|own| text(own, "environmentId"))
        .filter(|at| places::execution_host(&fleet, at) == here.environment)
        .map(|_| choice.connection_id.clone());
    let connection =
        own.or_else(|| host.least_used(&choice.provider, Some(&location), &choice.model, None));
    let mut settings = json!({
        "provider": choice.provider,
        "model": choice.model,
        "reasoning": choice.reasoning,
        "instructions": prompts::orchestrator_instructions(),
    });
    if let Some(connection) = &connection {
        settings["connectionId"] = connection.as_str().into();
    }
    let waits = |driver: &mut Driver, detail: String| {
        if driver.run.detail != detail {
            driver.run.detail = detail;
            driver.change();
        }
    };
    if let Some(reason) = host.readiness(&settings, Some(&location)).reason() {
        waits(driver, format!("Orchestrator: {reason}"));
        return Ok(());
    }
    if let Some(until) = driver.exhausted(connection.as_deref(), &choice.provider, &choice.model) {
        let detail = format!(
            "The orchestrator waits for a usage reset at {}",
            clock(until)
        );
        waits(driver, detail);
        return Ok(());
    }
    let number = driver.run.sessions.len() + 1;
    let id = host.new_id();
    let reason = match driver.run.sessions.last() {
        None => SessionReason::Start,
        Some(last) if last.environment_id != here.environment => SessionReason::Driver,
        Some(last) if last.failures >= 3 => SessionReason::Failure,
        Some(_) => SessionReason::Restart,
    };
    let started_at = driver.at();
    driver.run.sessions.push(Session {
        conversation_id: id.clone(),
        environment_id: here.environment.clone(),
        connection_id: connection.clone(),
        started_at,
        ended_at: None,
        reason,
        turns: 1,
        failures: 0,
        retry_at: None,
        reply_id: None,
    });
    driver.track(&id, |agent| {
        agent.role = Role::Orchestrator;
        agent.title = format!("Orchestrator {number}");
        agent.environment_id = here.environment.clone();
        agent.connection_id = connection;
        agent.provider = choice.provider.clone();
        agent.model = choice.model.clone();
    });
    let told = format!("Orchestrator session {number} started on {}", here.name);
    driver.event(
        EventInput::new("session", told)
            .about("conversationId", &id)
            .about("environmentId", &here.environment),
    );
    if let Err(error) = driver.flush() {
        // Nothing went out: the session starts once the run can be saved.
        driver
            .run
            .sessions
            .retain(|session| session.conversation_id != id);
        driver
            .run
            .agents
            .retain(|agent| agent.conversation_id != id);
        return Err(error);
    }
    let again = number > 1 || !driver.run.tasks.is_empty() || !driver.run.notes.is_empty();
    let parts: &[&str] = if again {
        &[
            "plan",
            "agents",
            "notes",
            "questions",
            "timers",
            "computers",
            "accounts",
        ]
    } else {
        &["computers", "accounts"]
    };
    let brief = prompts::mission_brief(
        &driver.run,
        &mission,
        number,
        &state(driver, parts).pretty(),
    );
    let title = if number > 1 {
        format!("{} · Orchestrator {number}", driver.run.title)
    } else {
        format!("{} · Orchestrator", driver.run.title)
    };
    let reply = host.start_chat(NewChat {
        id: id.clone(),
        title,
        location: Some(location),
        settings,
        text: brief,
        mission: Some(driver.id.clone()),
    })?;
    let mut sessions = driver.run.sessions.iter_mut();
    if let Some(session) = sessions.find(|session| session.conversation_id == id) {
        session.reply_id = Some(reply);
    }
    driver.run.inbox.clear();
    driver.change();
    Ok(())
}

fn count(number: usize, what: &str) -> String {
    format!("{number} {what}{}", if number == 1 { "" } else { "s" })
}

/// How many of the agents it started run, and how many wait.
fn at_work(run: &Run) -> (usize, usize) {
    let of = |status: AgentStatus| {
        let agents = run.agents.iter();
        agents
            .filter(|agent| agent.role != Role::Orchestrator && agent.status == status)
            .count()
    };
    (of(AgentStatus::Running), of(AgentStatus::Waiting))
}

fn status_line(run: &Run) -> String {
    let (running, waiting) = at_work(run);
    let done = run
        .tasks
        .iter()
        .filter(|task| task.status == TaskStatus::Done)
        .count();
    let questions = run.questions.iter().filter(|q| q.pending()).count();
    format!(
        "Status: {} running, {waiting} waiting; {} open; plan {done}/{} tasks done.",
        count(running, "agent"),
        count(questions, "question"),
        run.tasks.len()
    )
}

fn update_detail(driver: &mut Driver) {
    let run = &driver.run;
    if run.status != RunStatus::Running {
        return;
    }
    let session = run
        .sessions
        .iter()
        .find(|session| session.ended_at.is_none());
    let working = session
        .and_then(|session| driver.host.chat(&session.conversation_id))
        .is_some_and(|chat| chat.running().is_some());
    let (running, waiting) = at_work(run);
    let asking = run.questions.iter().any(|question| question.pending())
        || run.agents.iter().any(|agent| agent.asking.is_some());
    let parts: Vec<String> = [
        working.then(|| "Orchestrator working".into()),
        (running > 0).then(|| format!("{} running", count(running, "agent"))),
        (waiting > 0).then(|| format!("{waiting} waiting")),
        asking.then(|| "Waiting for your answer".into()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let kept = ["Orchestrator:", "The orchestrator"]
        .iter()
        .any(|start| run.detail.starts_with(start));
    let detail = if parts.is_empty() && kept {
        return;
    } else {
        parts.join(" · ")
    };
    if detail != run.detail {
        driver.run.detail = detail;
        driver.change();
    }
}

fn computer_name(driver: &Driver, environment: &str) -> String {
    driver
        .computer_name(environment)
        .unwrap_or_else(|| "A computer".into())
}

// ---- The state ------------------------------------------------------------------------------------

/// What an orchestrator reads of its workflow (`missionState`): every part, or those named.
pub fn state(driver: &Driver, include: &[&str]) -> Answer {
    let run = &driver.run;
    let host = &driver.host;
    let wants = |part: &str| include.is_empty() || include.contains(&part);
    let computers = host.computers();
    let name = |environment: &str| -> String {
        let computer = computers
            .iter()
            .find(|computer| computer.environment == environment);
        computer
            .map_or(environment, |computer| &computer.name)
            .into()
    };
    let here = host.here().environment;
    let accounts = host.accounts();
    let goal = run.mission.as_ref();
    let folder = goal
        .and_then(|goal| goal.location.as_ref())
        .filter(|place| !place.path.is_empty())
        .map(|place| {
            let environment = place
                .execution_environment_id
                .as_ref()
                .unwrap_or(&place.environment_id);
            Answer::fields([
                ("computer", Some(name(environment).into())),
                ("path", Some(place.path.clone().into())),
            ])
        });
    let goal = Answer::fields([
        ("id", Some(driver.id.clone().into())),
        ("title", Some(run.title.clone().into())),
        ("text", goal.map(|goal| goal.text.clone().into())),
        ("status", Some(run.status.word().into())),
        ("folder", folder),
        ("orchestratorComputer", Some(host.here().name.into())),
    ]);
    Answer::fields([
        ("goal", Some(goal)),
        (
            "plan",
            wants("plan").then(|| Answer::list(run.tasks.iter().map(task))),
        ),
        (
            "agents",
            wants("agents").then(|| {
                let agents = run.agents.iter();
                let agents = agents.filter(|agent| agent.role != Role::Orchestrator);
                Answer::list(agents.map(|agent| agent_state(driver, agent, &accounts, &name)))
            }),
        ),
        (
            "notes",
            wants("notes").then(|| {
                let notes = run.notes.iter().filter(|note| note.kept());
                Answer::list(notes.map(|note| {
                    Answer::fields([
                        ("id", Some(note.id.clone().into())),
                        ("title", Some(note.title.clone().into())),
                        ("text", Some(note.text.clone().into())),
                        ("author", Some(note.author.word().into())),
                        ("updatedAt", Some(note.updated_at.clone().into())),
                    ])
                }))
            }),
        ),
        (
            "questions",
            wants("questions").then(|| {
                Answer::list(run.questions.iter().map(|question| {
                    let asked = question.questions.iter();
                    let asked = asked.map(|asked| asked.question.clone().into());
                    Answer::fields([
                        ("id", Some(question.id.clone().into())),
                        ("status", Some(question.status.word().into())),
                        ("questions", Some(Answer::list(asked))),
                        (
                            "answer",
                            (!question.pending()).then(|| question.answer_text().into()),
                        ),
                    ])
                }))
            }),
        ),
        (
            "timers",
            wants("timers").then(|| {
                let timers = run.timers.iter();
                let timers = timers.filter(|timer| timer.status == TimerStatus::Pending);
                Answer::list(timers.map(|timer| {
                    Answer::fields([
                        ("id", Some(timer.id.clone().into())),
                        ("at", Some(timer.at.clone().into())),
                        ("reason", Some(timer.reason.clone().into())),
                        ("status", Some(timer.status.word().into())),
                        ("createdAt", Some(timer.created_at.clone().into())),
                    ])
                }))
            }),
        ),
        (
            "computers",
            wants("computers").then(|| {
                Answer::list(computers.iter().map(|computer| {
                    let words = |words: &[String]| {
                        Answer::list(words.iter().map(|word| word.clone().into()))
                    };
                    let online = computer.online.map_or("unknown".into(), Answer::from);
                    let is_here = computer.environment == here;
                    Answer::fields([
                        ("id", Some(computer.environment.clone().into())),
                        ("name", Some(computer.name.clone().into())),
                        ("platform", Some(computer.platform.clone().into())),
                        ("online", Some(online)),
                        ("server", computer.server.then(|| true.into())),
                        ("orchestratorHere", is_here.then(|| true.into())),
                        ("agents", Some(words(&computer.providers))),
                        ("recentFolders", Some(words(&computer.folders))),
                    ])
                }))
            }),
        ),
        (
            "accounts",
            wants("accounts").then(|| {
                Answer::list(accounts.iter().map(|account| {
                    let reading = host.usage(Some(&account.connection), &account.provider);
                    let usage =
                        usage::report(reading.as_ref(), &account.provider, "", driver.now());
                    Answer::fields([
                        ("id", Some(account.connection.clone().into())),
                        ("name", Some(account.name.clone().into())),
                        ("provider", Some(account.provider.clone().into())),
                        ("computer", Some(name(&account.environment).into())),
                        ("ready", Some(account.ready.into())),
                        (
                            "detail",
                            (!account.ready).then(|| account.detail.clone().into()),
                        ),
                        ("usage", Some(usage)),
                    ])
                }))
            }),
        ),
        (
            "history",
            wants("history").then(|| {
                Answer::list(driver.recent().iter().map(|event| {
                    Answer::fields([
                        ("at", event.at.clone().map(Answer::from)),
                        ("kind", Some(event.kind.clone().into())),
                        ("text", Some(event.text.clone().into())),
                    ])
                }))
            }),
        ),
    ])
}

fn task(task: &super::model::Task) -> Answer {
    let needs = task.depends_on.iter().map(|id| id.clone().into());
    Answer::fields([
        ("id", Some(task.id.clone().into())),
        ("revision", Some(task.revision.into())),
        ("title", Some(task.title.clone().into())),
        ("description", Some(task.description.clone().into())),
        ("status", Some(task.status.word().into())),
        ("dependsOn", Some(Answer::list(needs))),
        ("phase", Some(task.phase.clone().into())),
        ("result", Some(task.result.clone().into())),
        ("createdAt", Some(task.created_at.clone().into())),
        ("updatedAt", Some(task.updated_at.clone().into())),
    ])
}

fn agent_state(
    driver: &Driver,
    agent: &super::model::Agent,
    accounts: &[super::host::Account],
    name: &impl Fn(&str) -> String,
) -> Answer {
    let chat = driver.host.chat(&agent.conversation_id);
    let reply = chat
        .as_ref()
        .and_then(|chat| chat.message(agent.reply_id.as_deref()?))
        .filter(|reply| chat::status(reply) == "complete");
    let folder = [chat.as_ref().and_then(Chat::place), agent.location.clone()];
    let folder = folder.into_iter().flatten().map(|place| place.path);
    let folder = folder.into_iter().find(|path| !path.is_empty());
    let connection = agent
        .connection_id
        .as_deref()
        .or(chat.as_ref().and_then(Chat::connection));
    let account = accounts
        .iter()
        .find(|account| Some(account.connection.as_str()) == connection);
    let account = account.map_or(&agent.provider, |account| &account.name);
    let model = if agent.model.is_empty() {
        "CLI default"
    } else {
        &agent.model
    };
    let after = agent.after.iter().map(|id| id.clone().into());
    Answer::fields([
        ("id", Some(agent.conversation_id.clone().into())),
        ("title", Some(agent.title.clone().into())),
        ("taskId", agent.task_id.clone().map(Answer::from)),
        ("status", Some(agent.status.word().into())),
        ("waits", agent.wait.clone().map(Answer::from)),
        ("computer", Some(name(&agent.environment_id).into())),
        (
            "folder",
            Some(folder.unwrap_or_else(|| "(Standalone)".into()).into()),
        ),
        ("account", Some(account.clone().into())),
        ("provider", Some(agent.provider.clone().into())),
        ("model", Some(model.into())),
        ("startedAt", Some(agent.started_at.clone().into())),
        ("endedAt", agent.ended_at.clone().map(Answer::from)),
        (
            "replyCharacters",
            reply.map(|reply| js::length(&message_text(reply)).into()),
        ),
        (
            "after",
            (!agent.after.is_empty()).then(|| Answer::list(after)),
        ),
    ])
}
