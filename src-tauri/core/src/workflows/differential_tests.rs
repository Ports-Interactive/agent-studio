//! The window's workflow rules and engine and this module's, on the same cases
//! (docs/decisions/one-core.md). `node scripts/workflow-cases.mjs <file.jsonl>` records what the
//! window's unit tests ask of them, and workflows made at random (src/lib/workflow-cases.test.ts):
//! each line names a rule, what it was given and what it answered, or one operation of a run's
//! driver, with the run before and after, what the page showed it, what it did to the page and the
//! ids it made. Then `WORKFLOW_CASES=<file.jsonl> cargo test -p agent-studio-core
//! workflows::differential --
//! --ignored`; `WORKFLOW_DIFFERENCES` names a file for the cases that differ.
use super::{
    chat::{self, Chat},
    engine::{self, Driver},
    host::CommandOutcome,
    host::{
        Account, Command, Computer, Here, Host, Listed, NewChat, Progress, Readiness,
        ScreenOutcome, Unmade, Writer, Written,
    },
    js, layout, markdown, merge, mission, model,
    model::{Definition, EventInput, Graph, Run},
    prompts, schedule, templates, usage, watch,
};
use crate::{
    relay_sync::json::{list, same, text},
    sends::{limits::Reading, places::Place},
    usage::LimitWindow,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io::{BufRead, Write},
    sync::{Arc, Mutex},
};

/// An account's reading as the window holds one.
fn reading(snapshot: &Value) -> Option<Reading> {
    let snapshot = Some(snapshot).filter(|snapshot| snapshot.is_object())?;
    let windows = list(snapshot, "windows")
        .iter()
        .map(|window| LimitWindow {
            checked_at: window["checkedAt"].as_u64(),
            id: text(window, "id").unwrap_or_default().into(),
            label: text(window, "label").unwrap_or_default().into(),
            used_percent: window["usedPercent"].as_f64(),
            resets_at: window["resetsAt"].clone(),
            window_minutes: window["windowMinutes"].as_u64(),
            model: text(window, "model").map(Into::into),
            bucket: text(window, "bucket").unwrap_or_default().into(),
        })
        .collect();
    let refused = &snapshot["live"]["limitStatus"];
    let binds = refused["status"] == "rejected"
        && matches!(
            refused["limitType"].as_str(),
            Some("five_hour" | "seven_day")
        );
    Some(Reading {
        checked_at: snapshot["checkedAt"].as_u64().unwrap_or(0),
        windows,
        default_model: snapshot["context"]["model"].as_str().map(Into::into),
        refused: refused["resetsAt"].as_u64().filter(|_| binds),
    })
}

// ---- Rules ------------------------------------------------------------------------------------------

fn place(value: &Value) -> Option<Place> {
    Place::deserialize(value).ok()
}

/// What this module answers where the window's rule answered, or none for a case it alone has.
fn answer(rule: &str, args: &[Value]) -> Option<Value> {
    let arg = |index: usize| args.get(index).unwrap_or(&Value::Null);
    let word = |index: usize| arg(index).as_str().unwrap_or_default();
    Some(match rule {
        "replyJson" => templates::reply_json(word(0)).unwrap_or(Value::Null),
        "loopItems" => templates::loop_items(args.first()).into(),
        "valueText" => templates::value_text(args.first()).into(),
        "conditionHolds" => {
            let ignore_case = arg(3) == true;
            templates::condition_holds(word(0), word(1), word(2), ignore_case).into()
        }
        "latestSlot" => {
            let schedule = model::Schedule::deserialize(arg(0)).ok()?;
            schedule::latest_slot(&schedule, arg(1).as_i64()?).into()
        }
        "mergeRun" => merge::merge_run(arg(0), arg(1), arg(2)),
        "summarize" => {
            let doc = model::Doc::deserialize(arg(0)).ok()?;
            let mut summary = serde_json::to_value(model::summarize(&doc)).unwrap();
            // The window writes a trigger's hours as written; this module keeps the settings whole.
            if summary["kind"] == "definition" {
                summary.as_object_mut()?.remove("mode");
            }
            summary
        }
        "graphIssues" => json!(model::graph_issues(&graph(arg(0))?)),
        "withinHours" => {
            let hours = model::Hours::deserialize(arg(0)).ok();
            model::within_hours(hours.as_ref(), arg(1).as_i64()?).into()
        }
        "answerText" => model::Question::deserialize(arg(0))
            .ok()?
            .answer_text()
            .into(),
        "readRun" => json!(model::read_run(arg(0))),
        "readDefinition" => json!(model::read_definition(arg(0))),
        "usageReport" => {
            let reading = reading(arg(0));
            let (provider, model) = (
                text(arg(1), "provider").unwrap_or_default(),
                text(arg(1), "model").unwrap_or_default(),
            );
            let now = arg(2).as_i64()?;
            let report = usage::report(reading.as_ref(), provider, model, now);
            serde_json::from_str(&report.pretty()).unwrap()
        }
        "watchItems" => {
            let (items, problem) = watch::items(word(0), word(1), word(2));
            let items: Vec<Value> = items.iter().map(item).collect();
            let mut answer = json!({"items": items});
            if let Some(problem) = problem {
                answer["problem"] = problem.into();
            }
            answer
        }
        "watchChanges" => {
            let seen: Option<BTreeMap<String, String>> =
                serde_json::from_value(arg(0).clone()).ok();
            let items: Vec<watch::Item> = arg(1)
                .as_array()?
                .iter()
                .map(|item| watch::Item {
                    id: text(item, "id").unwrap_or_default().into(),
                    version: text(item, "version").unwrap_or_default().into(),
                    item: item["item"].clone(),
                })
                .collect();
            let changes = watch::changes(seen.as_ref(), &items, arg(2) == true);
            changes
                .into_iter()
                .map(|(changed, previous)| {
                    let mut changed = item(changed);
                    changed["previous"] = previous.into();
                    changed
                })
                .collect()
        }
        "stableText" => watch::stable_text(arg(0)).into(),
        "overlapVerdict" => {
            let overlap = model::Overlap::deserialize(arg(0)).ok()?;
            match watch::verdict(overlap, arg(1) == true, arg(2) == true) {
                watch::Verdict::Start => "start",
                watch::Verdict::Queue => "queue",
                watch::Verdict::Skip => "skip",
            }
            .into()
        }
        "arrangeSteps" => {
            let links = arg(1).as_array()?.iter().enumerate().map(|(at, link)| {
                json!({
                    "id": at.to_string(),
                    "source": link["source"],
                    "target": link["target"],
                    "sourcePort": link["sourcePort"].as_str().unwrap_or("out"),
                })
            });
            let nodes = arg(0).as_array()?.iter().map(|node| {
                json!({"id": node["id"], "key": node["id"].as_str().unwrap_or("x").to_lowercase().replace('-', "_"), "type": node["type"]})
            });
            let graph = graph(&json!({
                "nodes": nodes.collect::<Vec<_>>(),
                "edges": links.collect::<Vec<_>>(),
            }))?;
            let places = layout::arrange(&graph).into_iter();
            let places = places.map(|(id, at)| (id, json!(at)));
            Value::Object(places.collect())
        }
        "missionUpdate" => {
            let items: Vec<(model::InboxItem, Option<String>, Option<String>)> = arg(0)
                .as_array()?
                .iter()
                .filter_map(|item| {
                    let text = |name: &str| text(item, name).map(str::to_owned);
                    Some((
                        model::InboxItem::deserialize(item).ok()?,
                        text("reply"),
                        text("agent"),
                    ))
                })
                .collect();
            let heard: Vec<prompts::Heard> = items
                .iter()
                .map(|(item, reply, agent)| prompts::Heard {
                    item,
                    reply: reply.clone(),
                    agent: agent.clone(),
                })
                .collect();
            prompts::mission_update(&heard, word(1)).into()
        }
        "workerTask" => {
            prompts::worker_task(&model::read_run(arg(0))?, word(1), arg(2) == true).into()
        }
        "untilTime" => engine::until_time(word(0), arg(1).as_i64()?).into(),
        "chatText" => {
            let chat = Chat::new(Arc::new(arg(0).clone()));
            let what = model::Reads::deserialize(arg(1)).ok()?;
            let count = arg(2).as_u64().unwrap_or(5) as usize;
            chat::chat_text(&chat, what, count).into()
        }
        "openRequests" => {
            let requests = chat::open_requests(arg(0).as_object()?);
            let requests = requests.into_iter();
            requests
                .map(|request| json!({"key": request.key, "text": request.text}))
                .collect()
        }
        "balancedAccount" => {
            // A workflow never keeps the account a chat already has.
            if arg(3).is_string() {
                return None;
            }
            let candidates: Vec<usage::Candidate> = arg(0)
                .as_array()?
                .iter()
                .map(|candidate| usage::Candidate {
                    connection: text(candidate, "connectionId").unwrap_or_default().into(),
                    reading: reading(&candidate["snapshot"]),
                    running: candidate["running"].as_u64().unwrap_or(0),
                    last_used: candidate["lastUsed"].as_i64().unwrap_or(0),
                })
                .collect();
            let (provider, model) = (text(arg(1), "provider")?, text(arg(1), "model")?);
            usage::least_used(&candidates, provider, model, arg(2).as_i64()?).into()
        }
        // It stops once it has enough for what asks, which others may set.
        "markdownText" if args.len() == 1 => markdown::text(arg(0).as_str()?).into(),
        _ => return None,
    })
}
fn item(item: &watch::Item) -> Value {
    json!({"id": item.id, "version": item.version, "item": item.item})
}
fn graph(value: &Value) -> Option<Graph> {
    let definition = json!({
        "name": "x", "createdAt": "t", "updatedAt": "t", "graph": value,
        "createdBy": {"kind": "user"}, "updatedBy": {"kind": "user"},
    });
    model::read_definition(&definition).map(|definition: Definition| definition.graph)
}

// ---- The engine -------------------------------------------------------------------------------------

/// What one operation of a driver showed it and did, in order.
#[derive(Default)]
struct Seen {
    chats: Vec<(String, Arc<Value>)>,
    reads: HashMap<String, VecDeque<Value>>,
    writes: VecDeque<Value>,
    puts: VecDeque<Value>,
    ids: VecDeque<String>,
    events: Vec<Value>,
    wrong: Vec<String>,
}
/// The page of the window's unit tests, played again.
#[derive(Default)]
struct Page(Mutex<Seen>);

/// What a call was asked, whatever its order and what it left out.
fn asked(name: &str, args: &[Value]) -> String {
    let args: Vec<Value> = args
        .iter()
        .map(|arg| match arg {
            Value::Null => Value::Null,
            Value::Array(items) if items.is_empty() => Value::Null,
            arg => arg.clone(),
        })
        .collect();
    let args = Value::from(args);
    let args = js::json(&args);
    format!(
        "{name}{}",
        args.trim_end_matches(']').trim_end_matches(",null")
    )
}

impl Page {
    fn read(&self, name: &str, args: &[Value]) -> Value {
        let mut seen = self.0.lock().unwrap();
        let key = asked(name, args);
        match seen.reads.get_mut(&key) {
            Some(answers) if answers.len() > 1 => answers.pop_front().unwrap_or_default(),
            Some(answers) => answers.front().cloned().unwrap_or_default(),
            None => {
                seen.wrong
                    .push(format!("asked {key}, which the window did not"));
                Value::Null
            }
        }
    }
    fn write(&self, name: &str, args: &[Value]) -> Result<Value, String> {
        let mut seen = self.0.lock().unwrap();
        let key = asked(name, args);
        let Some(done) = seen.writes.pop_front() else {
            seen.wrong
                .push(format!("did {key}, which the window did not"));
            return Err("nothing more was done".into());
        };
        let expected = asked(
            done["name"].as_str().unwrap_or_default(),
            done["args"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        );
        if key != expected {
            seen.wrong
                .push(format!("did {key}, where the window did {expected}"));
        }
        if let Some(id) = text(&done["chat"], "id") {
            let chat = Arc::new(done["chat"].clone());
            match seen.chats.iter_mut().find(|(known, _)| known == id) {
                Some((_, known)) => *known = chat,
                None => seen.chats.push((id.to_owned(), chat)),
            }
        }
        match done["error"].as_str() {
            Some(error) => Err(error.into()),
            None => Ok(done["result"].clone()),
        }
    }
    fn begin(&self, operation: &Value) {
        let entries = |name: &str| list(operation, name).iter();
        let mut reads: HashMap<String, VecDeque<Value>> = HashMap::new();
        for read in entries("reads") {
            let key = asked(
                read["name"].as_str().unwrap_or_default(),
                read["args"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            );
            let answer = read.get("result").cloned().unwrap_or_default();
            reads.entry(key).or_default().push_back(answer);
        }
        *self.0.lock().unwrap() = Seen {
            chats: entries("chats")
                .filter_map(|chat| Some((text(chat, "id")?.to_owned(), Arc::new(chat.clone()))))
                .collect(),
            reads,
            writes: entries("writes").cloned().collect(),
            puts: entries("puts").cloned().collect(),
            ids: entries("ids")
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect(),
            ..Seen::default()
        };
    }
}

fn computer(value: &Value) -> Computer {
    let words = |name: &str| {
        let words = list(value, name).iter();
        words
            .filter_map(|word| word.as_str().map(str::to_owned))
            .collect()
    };
    let word = |name: &str| text(value, name).unwrap_or_default().to_owned();
    Computer {
        environment: word("environmentId"),
        computer: word("computerId"),
        name: word("name"),
        platform: word("platform"),
        online: value["online"].as_bool(),
        server: value["server"] == true,
        providers: words("providers"),
        folders: words("folders"),
    }
}

impl Host for Page {
    fn here(&self) -> Here {
        let here = self.read("self", &[]);
        let here = computer(&here);
        Here {
            environment: here.environment,
            computer: here.computer,
            name: here.name,
        }
    }
    fn now(&self) -> i64 {
        self.read("now", &[]).as_i64().unwrap_or_default()
    }
    fn new_id(&self) -> String {
        let mut seen = self.0.lock().unwrap();
        seen.ids.pop_front().unwrap_or_else(|| {
            seen.wrong.push("made an id the window did not".into());
            uuid::Uuid::new_v4().to_string()
        })
    }
    fn fleet(&self) -> Arc<Value> {
        Arc::new(self.read("fleet", &[]))
    }
    fn online(&self, environment: &str) -> Option<bool> {
        self.read("online", &[environment.into()]).as_bool()
    }
    fn chat(&self, id: &str) -> Option<Chat> {
        let seen = self.0.lock().unwrap();
        let chat = seen.chats.iter().find(|(known, _)| known == id);
        chat.map(|(_, chat)| Chat::new(chat.clone()))
    }
    fn chats(&self) -> Vec<Arc<Listed>> {
        let seen = self.0.lock().unwrap();
        let listed = seen.chats.iter().map(|(id, chat)| {
            let last = list(chat, "messages").last();
            let status = last.filter(|last| chat::assistant(last)).map(chat::status);
            Arc::new(Listed {
                id: id.clone(),
                title: text(chat, "title").unwrap_or_default().into(),
                settings: chat["settings"].clone(),
                location: place(&chat["location"]),
                updated_at: text(chat, "updatedAt").unwrap_or_default().into(),
                status: status.unwrap_or("idle").into(),
                ..Listed::default()
            })
        });
        listed.collect()
    }
    fn start_chat(&self, chat: NewChat) -> Result<String, String> {
        let mut spec = json!({
            "id": chat.id, "title": chat.title, "settings": chat.settings, "text": chat.text,
        });
        if let Some(place) = chat.location {
            spec["location"] = json!(place);
        }
        if let Some(run) = chat.mission {
            spec["mission"] = json!({"runId": run, "role": "orchestrator"});
        }
        let sent = self.write("startChat", &[spec])?;
        Ok(text(&sent, "replyId").unwrap_or_default().into())
    }
    fn send(&self, chat: &str, message: &str, workflow: Option<&str>) -> Result<String, String> {
        let mut sent = vec![chat.into(), message.into()];
        sent.extend(workflow.map(Value::from));
        let sent = self.write("sendToChat", &sent)?;
        Ok(text(&sent, "replyId").unwrap_or_default().into())
    }
    fn steer(&self, chat: &str, message: &str) -> Result<(), String> {
        self.write("steerChat", &[chat.into(), message.into()])?;
        Ok(())
    }
    fn stop_chat(&self, chat: &str) -> Result<(), String> {
        self.write("stopChat", &[chat.into()])?;
        Ok(())
    }
    fn release(&self, chat: &str, closed: bool) {
        let closed = if closed { true.into() } else { Value::Null };
        let _ = self.write("releaseChat", &[chat.into(), closed]);
    }
    fn switch_account(&self, chat: &str, connection: &str) {
        let _ = self.write("switchAccount", &[chat.into(), connection.into()]);
    }
    fn readiness(&self, settings: &Value, location: Option<&Place>) -> Readiness {
        let read = self.read("readiness", &[settings.clone(), json!(location)]);
        if read["ready"] == true {
            return Readiness::Ready;
        }
        Readiness::Waits {
            reason: text(&read, "reason").unwrap_or_default().into(),
            account: read["account"] == true,
        }
    }
    fn usage(&self, connection: Option<&str>, provider: &str) -> Option<Reading> {
        reading(&self.read("usage", &[connection.into(), provider.into()]))
    }
    fn refresh_usage(&self, connection: Option<&str>, provider: &str) {
        let _ = self.write("refreshUsage", &[connection.into(), provider.into()]);
    }
    fn least_used(
        &self,
        provider: &str,
        location: Option<&Place>,
        model: &str,
        exclude: Option<&str>,
    ) -> Option<String> {
        let exclude: Vec<&str> = exclude.into_iter().collect();
        let found = self.read(
            "leastUsed",
            &[
                provider.into(),
                json!(location),
                model.into(),
                exclude.into(),
            ],
        );
        found.as_str().map(str::to_owned)
    }
    fn run_screen(
        &self,
        environment: &str,
        screen: &str,
        action: &str,
        params: Map<String, Value>,
    ) -> Result<ScreenOutcome, String> {
        let outcome = self.write(
            "screens.run",
            &[
                environment.into(),
                screen.into(),
                action.into(),
                params.into(),
            ],
        )?;
        Ok(ScreenOutcome {
            exit_code: outcome["exitCode"].as_i64(),
            stdout: text(&outcome, "stdout").unwrap_or_default().into(),
            stderr: text(&outcome, "stderr").unwrap_or_default().into(),
        })
    }
    fn load_screen(&self, environment: &str, screen: &str) -> Result<Map<String, Value>, String> {
        let values = self.write("screens.load", &[environment.into(), screen.into()])?;
        Ok(values.as_object().cloned().unwrap_or_default())
    }
    fn save_screen(
        &self,
        environment: &str,
        screen: &str,
        key: &str,
        value: &Value,
    ) -> Result<(), String> {
        let args = [environment.into(), screen.into(), key.into(), value.clone()];
        self.write("screens.save", &args)?;
        Ok(())
    }
    fn start_command(&self, command: Command) -> Result<String, String> {
        let mut spec = json!({
            "owner": command.owner,
            "environmentId": command.environment,
            "folder": command.folder,
            "shell": command.shell.word(),
            "script": command.script,
            "params": command.params,
        });
        if let Some(timeout) = command.timeout {
            spec["timeout"] = timeout.into();
        }
        let job = self.write("commands.start", &[spec])?;
        Ok(job.as_str().unwrap_or_default().into())
    }
    fn poll_command(&self, environment: &str, owner: &str, job: &str) -> Result<Progress, String> {
        let args = [environment.into(), owner.into(), job.into()];
        let progress = self.write("commands.poll", &args)?;
        Ok(if progress.is_null() {
            Progress::Running
        } else if let Some(waiting) = text(&progress, "waiting") {
            Progress::Waiting(waiting.into())
        } else {
            Progress::Ended(CommandOutcome {
                exit_code: progress["exitCode"].as_i64(),
                stdout: text(&progress, "stdout").unwrap_or_default().into(),
                stderr: text(&progress, "stderr").unwrap_or_default().into(),
                timed_out: progress["timedOut"] == true,
                stopped: progress["stopped"] == true,
                interrupted: progress["interrupted"] == true,
            })
        })
    }
    fn stop_command(&self, environment: &str, owner: &str, job: &str) -> Result<(), String> {
        let args = [environment.into(), owner.into(), job.into()];
        self.write("commands.stop", &args)?;
        Ok(())
    }
    fn create_run(&self, id: &str, run: &Run) -> Result<(), Unmade> {
        let made = self.write("createRun", &[id.into(), run.body()]);
        made.map(|_| ()).map_err(Unmade::Unreached)
    }
    fn known_run(&self, id: &str) -> Option<Arc<Run>> {
        model::read_run(&self.read("knownRun", &[id.into()])).map(Arc::new)
    }
    fn definition(&self, id: &str) -> Result<Option<(Definition, u64)>, String> {
        let found = self.read("definition", &[id.into()]);
        Ok(model::read_definition(&found["body"])
            .map(|body| (body, found["revision"].as_u64().unwrap_or_default())))
    }
    fn computers(&self) -> Vec<Computer> {
        let computers = self.read("computers", &[]);
        computers
            .as_array()
            .map(|computers| computers.iter().map(computer).collect())
            .unwrap_or_default()
    }
    fn accounts(&self) -> Vec<Account> {
        let accounts = self.read("accounts", &[]);
        let account = |value: &Value| {
            let word = |name: &str| text(value, name).unwrap_or_default().to_owned();
            Account {
                connection: word("connectionId"),
                name: word("name"),
                provider: word("provider"),
                environment: word("environmentId"),
                ready: value["ready"] == true,
                detail: word("detail"),
            }
        };
        accounts
            .as_array()
            .map(|accounts| accounts.iter().map(account).collect())
            .unwrap_or_default()
    }
}

impl Writer for Page {
    fn put(
        &self,
        _: &str,
        expected: u64,
        _: &Value,
        events: &[EventInput],
    ) -> Result<Written, String> {
        let mut seen = self.0.lock().unwrap();
        let result = seen.puts.pop_front().map(|put| put["result"].clone());
        // Where the window wrote once less, its run was written all the same.
        let result = result.unwrap_or(json!({"ok": true, "doc": {"revision": expected + 1}}));
        if result["ok"] == true {
            seen.events.extend(events.iter().map(|event| json!(event)));
            let revision = result["doc"]["revision"].as_u64().unwrap_or_default();
            return Ok(Written::Kept(revision));
        }
        let current = &result["current"];
        Ok(Written::Newer(current.is_object().then(|| {
            let revision = current["revision"].as_u64().unwrap_or_default();
            (current["body"].clone(), revision)
        })))
    }
}

/// What a run holds where the two copies of it differ.
fn differs(path: &str, window: &Value, app: &Value, out: &mut Vec<String>) {
    if same(window, app) || out.len() > 8 {
        return;
    }
    match (window, app) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for key in keys {
                let (a, b) = (a.get(key), b.get(key));
                let (a, b) = (a.unwrap_or(&Value::Null), b.unwrap_or(&Value::Null));
                differs(&format!("{path}.{key}"), a, b, out);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                differs(&format!("{path}[{index}]"), a, b, out);
            }
        }
        _ => out.push(format!("{path}: window {window} app {app}")),
    }
}

/// Plays an operation the window's driver made again, and says what came out otherwise.
fn play(driver: &mut Driver, page: &Page, operation: &Value) -> Vec<String> {
    page.begin(operation);
    let before = model::read_run(&operation["before"]);
    driver.run = match before {
        Some(before) => before,
        None => {
            let why = model::document::<Run>("run", &operation["before"]).err();
            return vec![format!("the run before does not read: {why:?}")];
        }
    };
    driver.revision = operation["revision"].as_u64().unwrap_or_default();
    driver.suspended = operation["suspended"] == true;
    let args = list(operation, "args");
    let failed = |result: Result<(), String>| result.err().map(Err);
    let answer: Option<Result<String, String>> = match text(operation, "op") {
        Some("tick") => failed(driver.tick()),
        Some("stop") => {
            let text = args[0].as_str().unwrap_or_default();
            driver.stop(text, args[1] == "failed");
            None
        }
        Some("absorb") => {
            if let Some(theirs) = model::read_run(&args[0]) {
                driver.absorb(&theirs, args[1].as_u64().unwrap_or_default());
            }
            None
        }
        Some("call") => {
            let tool = args[0].as_str().unwrap_or_default();
            let input = args.get(1).unwrap_or(&Value::Null);
            Some(if tool == "dynamic_screen" {
                let answer = mission::screen_call(page, input);
                let refused = answer
                    .as_ref()
                    .is_err_and(|error| error.starts_with("Invalid "));
                if !refused && driver.run.idle.take().is_some() {
                    driver.change();
                }
                answer
            } else {
                mission::call(driver, tool, input)
            })
        }
        _ => return Vec::new(),
    };
    let mut wrong = Vec::new();
    let after = &operation["after"];
    differs("run", &after["run"], &driver.run.body(), &mut wrong);
    if after["removed"] == true && !driver.removed {
        wrong.push("the window found the run gone".into());
    }
    let said = operation.get("result").and_then(Value::as_str);
    match (&answer, text(operation, "error")) {
        (Some(Ok(answer)), None) => {
            let parse = |text: &str| serde_json::from_str::<Value>(text).ok();
            let alike = match (said.and_then(parse), parse(answer)) {
                (Some(said), Some(answer)) => same(&said, &answer),
                _ => said == Some(answer),
            };
            if !alike {
                wrong.push(format!("answered {answer}, where the window said {said:?}"));
            }
        }
        (Some(Err(error)), Some(told)) => {
            // A tool's input is refused in other words.
            let invalid = error.starts_with("Invalid ") && told.starts_with("Invalid ");
            if error != told && !invalid {
                wrong.push(format!("failed with {error}, where the window said {told}"));
            }
        }
        (Some(Err(error)), None) => wrong.push(format!("failed: {error}")),
        (Some(Ok(_)) | None, Some(told)) => {
            wrong.push(format!("went well, where the window failed: {told}"));
        }
        (None, None) => {}
    }
    let seen = std::mem::take(&mut *page.0.lock().unwrap());
    wrong.extend(seen.wrong);
    for left in seen.writes {
        let left = asked(
            left["name"].as_str().unwrap_or_default(),
            left["args"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default(),
        );
        wrong.push(format!("did not do {left}"));
    }
    if !seen.ids.is_empty() {
        wrong.push(format!("made {} ids fewer", seen.ids.len()));
    }
    let written: Vec<Value> = list(operation, "puts")
        .iter()
        .filter(|put| put["result"]["ok"] == true)
        .flat_map(|put| put["args"][3].as_array().cloned().unwrap_or_default())
        .collect();
    differs("events", &written.into(), &seen.events.into(), &mut wrong);
    driver.revision = after["revision"].as_u64().unwrap_or_default();
    wrong
}

#[test]
#[ignore = "Opt-in: compares the window's recorded cases (WORKFLOW_CASES) with this module"]
fn the_window_s_workflow_rules_and_engine_decide_alike() {
    let Ok(path) = std::env::var("WORKFLOW_CASES") else {
        eprintln!("WORKFLOW_CASES names no file of cases");
        return;
    };
    let mut report = std::env::var("WORKFLOW_DIFFERENCES")
        .ok()
        .map(|path| std::fs::File::create(path).unwrap());
    let mut counts: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut drivers: HashMap<String, (Driver, Arc<Page>)> = HashMap::new();
    let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    for line in file.lines() {
        let line = line.unwrap();
        let Ok(case) = serde_json::from_str::<Value>(&line) else {
            panic!("a case does not read: {}", js::head(&line, 200));
        };
        let (name, wrong) = if let Some(rule) = text(&case, "rule") {
            let args = list(&case, "args");
            let Some(answer) = answer(rule, args) else {
                counts
                    .entry(format!("{rule} (not compared)"))
                    .or_default()
                    .0 += 1;
                continue;
            };
            let mut wrong = Vec::new();
            differs("answer", &case["answer"], &answer, &mut wrong);
            (rule.to_owned(), wrong)
        } else {
            let op = text(&case, "op").unwrap_or_default().to_owned();
            if op == "commands" {
                continue;
            }
            let key = format!("{}:{}", case["trace"], case["id"]);
            let (driver, page) = match drivers.entry(key) {
                std::collections::hash_map::Entry::Occupied(held) => held.into_mut(),
                std::collections::hash_map::Entry::Vacant(free) => {
                    let page = Arc::new(Page::default());
                    let run = model::read_run(&case["before"]).expect("a run before reads");
                    let id = text(&case, "id").unwrap_or_default().to_owned();
                    let driver = Driver::new(id, run, 0, page.clone(), page.clone());
                    free.insert((driver, page))
                }
            };
            let wrong = play(driver, page, &case);
            (format!("engine {op}"), wrong)
        };
        let count = counts.entry(name.clone()).or_default();
        count.0 += 1;
        if !wrong.is_empty() {
            count.1 += 1;
            if count.1 <= 3 {
                eprintln!("{name}: {}", js::head(&wrong.join("\n  "), 1500));
            }
            if let Some(report) = &mut report {
                let told = json!({"name": name, "wrong": wrong, "case": case});
                writeln!(report, "{told}").unwrap();
            }
        }
    }
    let mut different = 0;
    for (name, (all, wrong)) in &counts {
        eprintln!("{name}: {all} cases, {wrong} different");
        different += wrong;
    }
    assert!(!counts.is_empty(), "the file holds no cases");
    assert_eq!(different, 0, "cases differ");
}
