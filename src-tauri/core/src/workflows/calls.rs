//! The workflow tools of the replies this computer runs, answered by the app itself
//! (`WorkflowClient.answer` in src/lib/workflow-client.svelte.ts, which a window did before the app
//! took it over (docs/decisions/one-core.md)), and what a window asks of the workflow store, which
//! goes through the app.
use super::{
    backend::Backend,
    engine::Driver,
    host::Host,
    mission,
    model::{self, read_definition, read_run, CommandKind, Definition, DocKind, Run, Summary},
    store::Write,
    supervisor::{self, claim, host, publish, refresh, Workflows},
    tools::{self, Access, Caller, Found},
};
use crate::{providers::workflow_calls::Call, relay_sync::json::text, sends::places, App};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How long a run waited for may be missing before the wait says so.
const MISSING: Duration = Duration::from_secs(60);
/// How long an agent's pause, resume or stop of a run waits for its driver to take it, and how often
/// it looks.
const CONTROL_WAIT: Duration = Duration::from_secs(20);
const CONTROL_LOOK: Duration = Duration::from_secs(1);
/// How long a tool call waits for the app's first look at its workflows after it started.
const FIRST_LOOK: Duration = Duration::from_secs(60);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A workflow_status call that waits for its run to end, held until it has.
struct Wait {
    call: Call,
    run: String,
    /// When the store was first found without its run.
    missing: Option<Instant>,
    /// Its run was found once, so one missing later was deleted.
    seen: bool,
}

/// The calls waiting for their run to end, by call.
#[derive(Default)]
pub struct Waits(Mutex<HashMap<String, Wait>>);

/// Answers a workflow tool call of a reply this computer runs, on a thread of its own.
pub fn answer(app: &App, call: Call) {
    let app = app.clone();
    crate::runtime::spawn(crate::panics::caught(async move {
        let answered = crate::panics::spawn_blocking(move || answer_now(&app, call));
        answered
            .await
            .map_err(|_| "A workflow call ended.".to_owned())
    }));
}

/// Hands an answer to the reply that waits for it.
fn respond(app: &App, call: &Call, text: String, error: bool) {
    let questions = app.state::<crate::providers::questions::Questions>();
    let hub = questions.4.clone();
    let (run, connection, id) = (&call.run_id, call.connection_id.as_deref(), &call.id);
    let _ = crate::runtime::handle().block_on(hub.answer(run, connection, id, text, error));
}

fn answer_now(app: &App, call: Call) {
    // The chats agents start need no workflow store, nor does where their time went.
    if crate::started_chats::answers(&call.tool) {
        return crate::started_chats::answer(app, call);
    }
    if call.tool == crate::time_report::tool::NAME {
        return match crate::time_report::answer(app, &call) {
            Ok(text) => respond(app, &call, text, false),
            Err(text) => respond(app, &call, text, true),
        };
    }
    let flows = app.state::<Workflows>();
    // The first look chooses the store and claims the runs this computer drives.
    let began = Instant::now();
    while !flows.looked.load(std::sync::atomic::Ordering::SeqCst) && began.elapsed() < FIRST_LOOK {
        std::thread::sleep(Duration::from_millis(250));
    }
    // A wait for a run's end is answered once it has ended, however long that takes.
    if call.tool == "workflow_status" {
        if let Some(run) = tools::status_wait(&call.input) {
            let wait = Wait {
                call: call.clone(),
                run,
                missing: None,
                seen: false,
            };
            lock(&app.state::<Waits>().0).insert(call.id.clone(), wait);
            return check_waits(app);
        }
    }
    let answer = (|| -> Result<String, String> {
        let backend = flows
            .backend()
            .ok_or("Workflows are not available on this computer yet.")?;
        let host = host(app);
        if tools::CALLS.contains(&call.tool.as_str()) {
            let title = host
                .chat(&call.conversation_id)
                .map(|chat| chat.title().to_owned())
                .unwrap_or_default();
            let caller = Caller {
                chat: &call.conversation_id,
                title,
            };
            let access = Stored { app, backend };
            return tools::call(&access, &*host, &call.tool, &call.input, &caller);
        }
        if mission::CALLS.contains(&call.tool.as_str()) {
            return mission_call(app, &flows, &call);
        }
        Err(format!("Unknown workflow tool {}.", call.tool))
    })();
    match answer {
        Ok(text) => respond(app, &call, text, false),
        Err(text) => respond(app, &call, text, true),
    }
}

/// Answers a dynamic workflow's tool, through the driver of its run here.
fn mission_call(app: &App, flows: &Workflows, call: &Call) -> Result<String, String> {
    let mission = call.mission.as_ref();
    let mut held = mission.and_then(|mission| flows.held(&mission.run_id));
    // A dynamic workflow started from this chat a moment ago may still be being claimed here.
    for _ in 0..20 {
        let Some(mission) = mission.filter(|_| held.is_none()) else {
            break;
        };
        let known = flows.shared().summaries.get(&mission.run_id).cloned();
        let here = host(app).here().environment;
        if known.is_some_and(|known| !known.active() || known.preferred.as_ref() != Some(&here)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        flows.nudge();
        held = flows.held(&mission.run_id);
    }
    let Some(held) = held else {
        let summary =
            mission.and_then(|mission| flows.shared().summaries.get(&mission.run_id).cloned());
        return Err(match summary.filter(|summary| !summary.active()) {
            Some(summary) => format!(
                "This dynamic workflow has ended ({}).",
                summary.status.map_or("", |status| status.word())
            ),
            None => "This dynamic workflow continues on another computer; this session no longer orchestrates it.".into(),
        });
    };
    let orchestrates = |driver: &Driver| {
        let mut sessions = driver.run.sessions.iter();
        sessions.any(|session| {
            session.ended_at.is_none() && session.conversation_id == call.conversation_id
        })
    };
    if call.tool == "dynamic_screen" {
        // A screen's action may take long: the run goes on meanwhile.
        {
            let mut driver = lock(&held.driver);
            if !orchestrates(&driver) {
                return Err("This session no longer orchestrates this dynamic workflow.".into());
            }
            let refused = model::taken::<Value>("dynamic_screen", &call.input, &[]).is_err();
            if !refused && driver.run.idle.take().is_some() {
                driver.change();
            }
        }
        return mission::screen_call(&*host(app), &call.input);
    }
    let mut driver = lock(&held.driver);
    if !orchestrates(&driver) {
        return Err("This session no longer orchestrates this dynamic workflow.".into());
    }
    let answer = mission::call(&mut driver, &call.tool, &call.input);
    let _ = driver.flush();
    publish(app, flows, &held, &driver);
    drop(driver);
    flows.nudge();
    answer
}

/// Answers the calls whose run has ended with what workflow_status reports of it. A call whose reply
/// ended meanwhile refuses the answer, which ends it too.
pub fn check_waits(app: &App) {
    let Some(waits) = app.try_state::<Waits>() else {
        return;
    };
    let flows = app.state::<Workflows>();
    let Some(backend) = flows.backend() else {
        return;
    };
    // Only the waits held before the replies' calls are read may be let go: one asked for since
    // may be missing from what was read, and is looked at by the next check.
    let before: Vec<String> = lock(&waits.0).keys().cloned().collect();
    if let Some(asked) = asked(app) {
        let mut held = lock(&waits.0);
        for id in before.iter().filter(|id| !asked.contains(*id)) {
            held.remove(id);
        }
    }
    let ids: Vec<(String, String)> = lock(&waits.0)
        .iter()
        .map(|(id, wait)| (id.clone(), wait.run.clone()))
        .collect();
    for (id, run) in ids {
        let status = flows
            .known_run(&run)
            .map(|known| known.status)
            .filter(|_| flows.held(&run).is_some())
            .or_else(|| {
                flows
                    .shared()
                    .summaries
                    .get(&run)
                    .and_then(|summary| summary.status)
            });
        if status.is_some_and(|status| status.active()) {
            if let Some(wait) = lock(&waits.0).get_mut(&id) {
                wait.seen = true;
                wait.missing = None;
            }
            continue;
        }
        // It ended, or the list does not hold it (yet): its document says which.
        let Ok(found) = read(&backend, &run) else {
            continue;
        };
        let current = found.as_ref().and_then(Found::read_run);
        if current
            .as_ref()
            .is_some_and(|current| current.status.active())
        {
            if let Some(wait) = lock(&waits.0).get_mut(&id) {
                wait.seen = true;
                wait.missing = None;
            }
            continue;
        }
        let wait = {
            let mut held = lock(&waits.0);
            if found.is_none() {
                let Some(wait) = held.get_mut(&id) else {
                    continue;
                };
                let since = *wait.missing.get_or_insert_with(Instant::now);
                if since.elapsed() < MISSING {
                    continue;
                }
            }
            held.remove(&id)
        };
        let Some(wait) = wait else {
            continue;
        };
        let host = host(app);
        let (text, error) = match (&found, &current) {
            (Some(found), Some(current)) => (
                tools::run_status(&*host, current, &found.events).pretty(),
                false,
            ),
            (None, _) if wait.seen => ("This run is no longer saved.".into(), true),
            _ => ("No run has that id. workflow_list lists them.".into(), true),
        };
        respond(app, &wait.call, text, error);
    }
}

/// The calls of the replies this computer runs that still wait for their answer: one whose reply
/// ended, or that a message to it ended (`end_waits`), answers nothing any more.
pub(crate) fn asked(app: &App) -> Option<HashSet<String>> {
    let questions = app.try_state::<crate::providers::questions::Questions>()?;
    Some(
        questions
            .4
            .pending()
            .into_iter()
            .map(|call| call.id)
            .collect(),
    )
}

/// A document of the store with a run's history from its start.
pub(super) fn read(backend: &Backend, id: &str) -> Result<Option<Found>, String> {
    let ids = [id.to_owned()];
    let read = backend.read(&ids, &BTreeMap::from([(id.to_owned(), 0)]))?;
    let doc = &read["docs"][0];
    if !doc.is_object() {
        return Ok(None);
    }
    let events = read["events"][id].as_array().cloned().unwrap_or_default();
    let events = events.into_iter();
    Ok(Some(Found {
        body: doc["body"].clone(),
        revision: doc["revision"].as_u64().unwrap_or_default(),
        run: doc["kind"] == "run",
        events: events
            .filter_map(|event| model::document("event", &event).ok())
            .collect(),
    }))
}

/// The store, as the tools use it.
struct Stored<'a> {
    app: &'a App,
    backend: Backend,
}

impl Access for Stored<'_> {
    fn summaries(&self) -> Vec<Summary> {
        let flows = self.app.state::<Workflows>();
        let summaries = flows.shared().summaries.values().cloned().collect();
        summaries
    }
    fn read(&self, id: &str) -> Result<Option<Found>, String> {
        read(&self.backend, id)
    }
    fn save(
        &self,
        id: &str,
        expected: Option<u64>,
        definition: &Definition,
    ) -> Result<Option<u64>, String> {
        let put = self.backend.put(Write {
            id: id.into(),
            kind: DocKind::Definition,
            expected,
            body: json!(definition),
            events: Vec::new(),
        })?;
        let flows = self.app.state::<Workflows>();
        refresh(&flows, &self.backend);
        flows.nudge();
        Ok((put["ok"] == true).then(|| put["doc"]["revision"].as_u64().unwrap_or_default()))
    }
    fn command(&self, id: &str, kind: CommandKind) -> Result<Option<Run>, String> {
        let command = uuid::Uuid::new_v4().to_string();
        change_run(self.app, &self.backend, id, |run, by| {
            add_command(run, &command, kind, by);
        })?;
        let flows = self.app.state::<Workflows>();
        let began = Instant::now();
        loop {
            let run = match flows.held(id) {
                Some(held) => Some((*lock(&held.run).clone()).clone()),
                None => read(&self.backend, id)?.and_then(|found| found.read_run()),
            };
            if run
                .as_ref()
                .is_some_and(|run| run.handled.contains(&command))
            {
                return Ok(run);
            }
            if began.elapsed() >= CONTROL_WAIT {
                return Ok(None);
            }
            flows.nudge();
            std::thread::sleep(CONTROL_LOOK);
        }
    }
}

fn add_command(run: &mut Run, id: &str, kind: CommandKind, by: &str) {
    run.commands.push(model::Command {
        id: id.into(),
        kind,
        activation_id: None,
        driver: None,
        at: super::js::iso(crate::diagnostics::now_ms() as i64),
        by: Some(by.into()),
    });
    // The driver takes the command; a pause shows at once.
    if kind == CommandKind::Pause && run.status == model::RunStatus::Running {
        run.status = model::RunStatus::Paused;
    }
}

/// Changes a run as somebody asks: through its driver when this computer drives it, else over the
/// copy the store holds, again over a newer one (`changeRun`).
pub(super) fn change_run(
    app: &App,
    backend: &Backend,
    id: &str,
    change: impl Fn(&mut Run, &str),
) -> Result<(), String> {
    let flows = app.state::<Workflows>();
    let by = host(app).here().environment;
    if let Some(held) = flows.held(id) {
        let mut driver = lock(&held.driver);
        change(&mut driver.run, &by);
        driver.change();
        driver.flush()?;
        publish(app, &flows, &held, &driver);
        drop(driver);
        flows.nudge();
        return Ok(());
    }
    for _ in 0..8 {
        let found = read(backend, id)?.filter(|found| found.run);
        let found = found.ok_or("This run is no longer saved.")?;
        let mut run = found.read_run().ok_or("This run is no longer saved.")?;
        change(&mut run, &by);
        run.updated_at = super::js::iso(flows.now());
        let put = backend.put(Write {
            id: id.into(),
            kind: DocKind::Run,
            expected: Some(found.revision),
            body: run.body(),
            events: Vec::new(),
        })?;
        // Someone else wrote first: the change applies again over their copy.
        if put["ok"] == true {
            flows.nudge();
            return Ok(());
        }
    }
    Err("The run kept changing. Try again.".into())
}

/// What a window asks of the workflow store, which the app answers from the store it chose.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Request {
    List {
        #[serde(default)]
        since: u64,
    },
    Read {
        ids: Vec<String>,
        #[serde(default)]
        events: BTreeMap<String, u64>,
    },
    Put(Write),
    Remove {
        id: String,
        expected: u64,
    },
}

/// Answers a window's request of the workflow store, with the store it was answered from.
pub fn store_request(app: &App, request: Request) -> Result<Value, String> {
    let flows = app.state::<Workflows>();
    let backend = flows
        .backend()
        .ok_or("Workflows are not available on this computer yet.")?;
    let mut answer = match request {
        Request::List { since } => backend.list(since)?,
        Request::Read { ids, events } => backend.read(&ids, &events)?,
        Request::Put(write) => {
            let id = write.id.clone();
            let new_run = write.kind == DocKind::Run && write.expected.is_none();
            let body = write.body.clone();
            let put = backend.put(write)?;
            if put["ok"] == true {
                refresh(&flows, &backend);
                if new_run {
                    adopt(app, &flows, &backend, &id, &body);
                }
                flows.nudge();
            }
            put
        }
        Request::Remove { id, expected } => {
            let removed = backend.remove(&id, expected)?;
            flows.nudge();
            removed
        }
    };
    if let Some(fields) = answer.as_object_mut() {
        fields.insert("store".into(), backend.kind().into());
    }
    Ok(answer)
}

/// A run a window just created that this computer drives: it is claimed at once, so the tools of a
/// reply about to start in its chat already answer.
fn adopt(app: &App, flows: &Workflows, backend: &Backend, id: &str, body: &Value) {
    let host = host(app);
    let here = host.here().environment;
    let preferred = text(&body["driver"], "preferred");
    let fleet = host.fleet();
    let ours = preferred.is_some_and(|at| places::execution_host(&fleet, at) == here);
    if ours && read_run(body).is_some() && flows.held(id).is_none() {
        claim(flows, &host, backend, id);
        supervisor::roles(app, flows);
    }
}

/// A saved workflow as the store holds it now, for the steps that run it.
pub(super) fn definition(app: &App, id: &str) -> Result<Option<(Definition, u64)>, String> {
    let flows = app.state::<Workflows>();
    let backend = flows
        .backend()
        .ok_or("Workflows are not available on this computer yet.")?;
    let found = read(&backend, id)?.filter(|found| !found.run);
    Ok(found.and_then(|found| Some((read_definition(&found.body)?, found.revision))))
}

/// Creates another run, for Run workflow steps and dynamic workflows.
pub(super) fn create_run(app: &App, id: &str, run: &Run) -> Result<(), super::host::Unmade> {
    let flows = app.state::<Workflows>();
    let backend = flows
        .backend()
        .ok_or_else(|| super::host::Unmade::Unreached("Workflows are not available yet.".into()))?;
    let put = backend
        .put(Write {
            id: id.into(),
            kind: DocKind::Run,
            expected: None,
            body: run.body(),
            events: vec![model::EventInput::new("started", "Started")],
        })
        .map_err(super::host::Unmade::Unreached)?;
    if put["ok"] != true {
        return Err(super::host::Unmade::Exists);
    }
    refresh(&flows, &backend);
    adopt(app, &flows, &backend, id, &run.body());
    flows.nudge();
    Ok(())
}
