//! A computer that keeps screens as the app's own does (the core's screens.rs), as far as the window
//! sees of it: what it lists, reads and groups, and jobs that print and end as a test says.
use crate::model::staged::Staged;
use futures::{FutureExt, channel::oneshot, future::BoxFuture};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

struct Job {
    screen: String,
    record: Value,
    /// Its text by stream, each with where it ends.
    chunks: Vec<(&'static str, String, usize)>,
    length: usize,
    /// Who waits for more of it.
    waits: Vec<oneshot::Sender<()>>,
}

#[derive(Default)]
struct Kept {
    /// As they are listed, the newest first, with their pages.
    screens: Vec<Value>,
    values: HashMap<String, Map<String, Value>>,
    groups: Vec<Value>,
    members: Map<String, Value>,
    jobs: Vec<Job>,
    /// How many ids it gave.
    made: usize,
    asked: Vec<Value>,
    /// It is of a release before groups.
    old: bool,
    /// Why it changes nothing.
    refuses: Option<String>,
    /// What tools answer, by their names.
    tools: HashMap<String, Result<Value, String>>,
    /// It answers who waits for more of a job at once, with nothing.
    hasty: bool,
    /// Calls of tools wait.
    holds: bool,
    held: Vec<oneshot::Sender<()>>,
}

#[derive(Clone, Default)]
pub struct Keeper(Arc<Mutex<Kept>>);

pub fn screen(id: &str, title: &str, html: &str) -> Value {
    json!({
        "id": id, "revision": 1, "title": title, "description": "", "environmentId": "here",
        "project": "D:\\Projects\\studio", "folder": "D:\\Projects\\studio",
        "conversationId": "chat", "createdAt": "2026-12-22T12:00:00.000Z",
        "updatedAt": "2026-12-22T12:00:00.000Z", "html": html, "actions": [],
    })
}

impl Kept {
    fn running(&self, screen: &str) -> usize {
        let own = self.jobs.iter().filter(|job| job.screen == screen);
        own.filter(|job| job.record["state"] == "running").count()
    }

    fn detail(&self, screen: &Value) -> Value {
        let id = screen["id"].as_str().unwrap_or_default();
        let mut detail = screen.clone();
        detail["running"] = self.running(id).into();
        if let Some(group) = self.members.get(id).filter(|_| !self.old) {
            detail["group"] = group.clone();
        }
        detail
    }

    fn id(&mut self, kind: &str) -> String {
        self.made += 1;
        format!("{kind}{}", self.made)
    }

    fn named(&self, parent: &Value, name: &str) -> Option<&Value> {
        let name = name.to_lowercase();
        let mut groups = self.groups.iter();
        groups.find(|group| {
            let own = group["name"].as_str().unwrap_or_default().to_lowercase();
            group["parent"] == *parent && own == name
        })
    }

    fn is_inside(&self, id: &Value, outer: &Value) -> bool {
        let mut next = id.clone();
        while !next.is_null() {
            if next == *outer {
                return true;
            }
            let group = self.groups.iter().find(|group| group["id"] == next);
            next = group.map_or(Value::Null, |group| group["parent"].clone());
        }
        false
    }

    fn regroup(&mut self, request: &Value) -> Result<Value, String> {
        if self.old {
            return Err(format!("unknown variant `{}`", request["op"]));
        }
        if let Some(why) = &self.refuses {
            return Err(why.clone());
        }
        let name = request["name"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned();
        let taken = Err(format!("A group named {name} is already there."));
        let mut made = Value::Null;
        match request["op"].as_str().unwrap_or_default() {
            "createGroup" => {
                if self.named(&request["parent"], &name).is_some() {
                    return taken;
                }
                made = json!({ "id": self.id("group"), "name": name,
                    "environmentId": request["environmentId"] });
                if !request["parent"].is_null() {
                    made["parent"] = request["parent"].clone();
                }
                self.groups.push(made.clone());
            }
            "moveScreen" => {
                let id = request["id"].as_str().unwrap_or_default();
                match &request["group"] {
                    Value::Null => self.members.remove(id),
                    group => self.members.insert(id.to_owned(), group.clone()),
                };
            }
            op => {
                let own = self.groups.iter();
                let mut own = own.enumerate();
                let own = own.find(|(_, group)| group["id"] == request["group"]);
                let Some((at, group)) = own.map(|(at, group)| (at, group.clone())) else {
                    return Err("This group is no longer on this computer.".into());
                };
                match op {
                    "renameGroup" => {
                        let other = self.named(&group["parent"], &name);
                        if other.is_some_and(|other| other["id"] != group["id"]) {
                            return taken;
                        }
                        self.groups[at]["name"] = name.into();
                    }
                    "moveGroup" => {
                        if self.is_inside(&request["parent"], &group["id"]) {
                            return Err("A group cannot go inside itself.".into());
                        }
                        self.groups[at]["parent"] = request["parent"].clone();
                    }
                    _ => {
                        self.groups.remove(at);
                        for child in &mut self.groups {
                            if child["parent"] == group["id"] {
                                child["parent"] = group["parent"].clone();
                            }
                        }
                        let up = group["parent"].clone();
                        for (_, holder) in &mut self.members {
                            if *holder == group["id"] {
                                *holder = up.clone();
                            }
                        }
                        self.members.retain(|_, holder| !holder.is_null());
                    }
                }
            }
        }
        let mut answer = json!({ "groups": self.groups, "members": self.members });
        if !made.is_null() {
            answer["group"] = made;
        }
        Ok(answer)
    }

    fn job(&mut self, id: &Value) -> Result<&mut Job, String> {
        let mut jobs = self.jobs.iter_mut();
        let found = jobs.find(|job| job.record["id"] == *id);
        found.ok_or("This job is no longer kept on this computer.".into())
    }

    fn start(&mut self, request: &Value) -> Value {
        let script = request["command"]["script"].as_str().unwrap_or_default();
        let label = request["action"].as_str().unwrap_or(script).to_owned();
        let record = json!({
            "id": self.id("job"), "label": label, "params": request["params"],
            "keep": request["keep"] == true, "state": "running",
            "startedAt": "2026-12-22T14:59:00.000Z",
        });
        self.jobs.push(Job {
            screen: request["id"].as_str().unwrap_or_default().into(),
            record: record.clone(),
            chunks: Vec::new(),
            length: 0,
            waits: Vec::new(),
        });
        record
    }

    /// What a job printed from where its reader stopped, unless it waits for more.
    fn output(&mut self, request: &Value) -> Result<Value, Option<oneshot::Receiver<()>>> {
        let hasty = self.hasty;
        let after = request["after"].as_u64().unwrap_or_default() as usize;
        let Ok(job) = self.job(&request["job"]) else {
            return Err(None);
        };
        job.record["bytes"] = job.length.into();
        let runs = job.record["state"] == "running";
        if request["wait"] == true && runs && job.length <= after && !hasty {
            let (wakes, waits) = oneshot::channel();
            job.waits.push(wakes);
            return Err(Some(waits));
        }
        let chunks = job.chunks.iter().filter(|(.., end)| *end > after);
        let chunks = chunks.map(|(stream, text, _)| json!({ "stream": stream, "text": text }));
        let answer = json!({ "chunks": chunks.collect::<Vec<_>>(), "next": job.length,
            "job": job.record });
        // Its page has its end, and lets go of one it did not keep.
        if !runs && job.record["keep"] != true && request["peek"] != true {
            self.jobs.retain(|job| job.record["id"] != request["job"]);
        }
        Ok(answer)
    }

    fn answer(&mut self, request: &Value) -> Result<Value, String> {
        let op = request["op"].as_str().unwrap_or_default();
        if op == "list" {
            let screens = self.screens.iter().map(|screen| {
                let mut listed = self.detail(screen);
                listed.as_object_mut().unwrap().remove("html");
                listed
            });
            let mut answer = json!({ "screens": screens.collect::<Vec<_>>() });
            if !self.old {
                answer["groups"] = self.groups.clone().into();
            }
            return Ok(answer);
        }
        if op.ends_with("Group") || op == "moveScreen" {
            return self.regroup(request);
        }
        let id = request["id"].as_str().unwrap_or_default().to_owned();
        let screen = self.screens.iter().find(|screen| screen["id"] == *id);
        let Some(screen) = screen.cloned() else {
            return Err("This screen is no longer on this computer.".into());
        };
        let values = self.values.entry(id.clone()).or_default();
        Ok(match op {
            "read" => self.detail(&screen),
            "load" => json!({ "values": values }),
            "save" => {
                let key = request["key"].as_str().unwrap_or_default().to_owned();
                match &request["value"] {
                    Value::Null => values.remove(&key),
                    value => values.insert(key, value.clone()),
                };
                json!({ "bytes": 2 })
            }
            "rename" => {
                if let Some(why) = &self.refuses {
                    return Err(why.clone());
                }
                let mut own = self.screens.iter_mut();
                let own = own.find(|screen| screen["id"] == *id).unwrap();
                own["title"] = request["title"].clone();
                let mut renamed = own.clone();
                renamed.as_object_mut().unwrap().remove("html");
                self.detail(&renamed)
            }
            "delete" => {
                if let Some(why) = &self.refuses {
                    return Err(why.clone());
                }
                self.screens.retain(|screen| screen["id"] != *id);
                self.jobs.retain(|job| job.screen != id);
                json!({})
            }
            "start" => self.start(request),
            "jobs" => {
                let own = self.jobs.iter().rev().filter(|job| job.screen == id);
                let own = own.map(|job| {
                    let mut record = job.record.clone();
                    record["bytes"] = job.length.into();
                    record
                });
                json!({ "jobs": own.collect::<Vec<_>>() })
            }
            "stop" => {
                let job = self.job(&request["job"])?;
                job.end(json!({ "state": "stopped", "durationMs": 5 }));
                job.record.clone()
            }
            "forget" => {
                self.jobs.retain(|job| job.record["id"] != request["job"]);
                json!({})
            }
            "tools" => json!({ "account": "Work", "accounts": ["Work"], "servers": [] }),
            "ask" => json!({ "text": "An answer" }),
            "mcp" => {
                let tool = request["tool"].as_str().unwrap_or_default();
                let answer = self.tools.get(tool).cloned();
                return answer.unwrap_or(Ok(json!({ "content": [], "account": "Work" })));
            }
            op => return Err(format!("There is no answer to {op}.")),
        })
    }
}

impl Job {
    fn wake(&mut self) {
        for wakes in self.waits.drain(..) {
            let _ = wakes.send(());
        }
    }

    fn print(&mut self, stream: &'static str, text: &str) {
        self.length += text.len();
        self.chunks.push((stream, text.into(), self.length));
        self.wake();
    }

    fn end(&mut self, how: Value) {
        if self.record["state"] == "running" {
            let how = how.as_object().cloned().unwrap_or_default();
            self.record.as_object_mut().unwrap().extend(how);
            self.wake();
        }
    }
}

impl Keeper {
    /// One that keeps `screens`, the newest first.
    pub fn new(screens: Vec<Value>) -> Self {
        let keeper = Self::default();
        keeper.lock().screens = screens;
        keeper
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Answers for the app's own computer.
    pub fn stand(&self, staged: &Staged) {
        let keeper = self.clone();
        staged.answers_in_time("manage_screen", move |arguments| {
            keeper.clone().answer(arguments["request"].clone())
        });
    }

    /// Answers for another, through the relay.
    pub fn stand_apart(&self, staged: &Staged) {
        let keeper = self.clone();
        staged.answers_in_time("ask_computer", move |arguments| {
            assert_eq!(arguments["method"], "screens");
            keeper.clone().answer(arguments["args"]["request"].clone())
        });
    }

    fn answer(self, request: Value) -> BoxFuture<'static, Result<Value, String>> {
        self.lock().asked.push(request.clone());
        async move {
            if request["op"] == "output" {
                loop {
                    let answer = self.lock().output(&request);
                    match answer {
                        Ok(answer) => return Ok(answer),
                        Err(Some(waits)) => {
                            let _ = waits.await;
                        }
                        Err(None) => {
                            return Err("This job is no longer kept on this computer.".into());
                        }
                    }
                }
            }
            let waits = {
                let mut kept = self.lock();
                let holds = kept.holds && request["op"] == "mcp";
                holds.then(|| {
                    let (wakes, waits) = oneshot::channel();
                    kept.held.push(wakes);
                    waits
                })
            };
            if let Some(waits) = waits {
                let _ = waits.await;
            }
            self.lock().answer(&request)
        }
        .boxed()
    }

    /// The requests of `op` so far.
    pub fn asked(&self, op: &str) -> Vec<Value> {
        let kept = self.lock();
        let asked = kept.asked.iter().filter(|request| request["op"] == op);
        asked.cloned().collect()
    }

    /// The changes of its groups so far, by their names.
    pub fn regrouped(&self) -> Vec<String> {
        let kept = self.lock();
        let names = kept
            .asked
            .iter()
            .filter_map(|request| request["op"].as_str());
        names
            .filter(|op| op.ends_with("Group") || *op == "moveScreen")
            .map(str::to_owned)
            .collect()
    }

    /// Every job that runs prints `text`.
    pub fn prints(&self, stream: &'static str, text: &str) {
        for job in &mut self.lock().jobs {
            if job.record["state"] == "running" {
                job.print(stream, text);
            }
        }
    }

    /// Every job that runs ends with `code`.
    pub fn ends(&self, code: i64) {
        for job in &mut self.lock().jobs {
            job.end(json!({ "state": "done", "exitCode": code, "durationMs": 65_000 }));
        }
    }

    /// How many jobs it keeps.
    pub fn jobs(&self) -> usize {
        self.lock().jobs.len()
    }

    /// Starts a job of the screen `id` that no page asked for.
    pub fn starts(&self, id: &str, action: &str) {
        let request = json!({ "id": id, "action": action, "params": {}, "keep": true });
        self.lock().start(&request);
    }

    pub fn is_hasty(&self) {
        self.lock().hasty = true;
    }

    pub fn is_old(&self) {
        self.lock().old = true;
    }

    pub fn refuses(&self, why: Option<&str>) {
        self.lock().refuses = why.map(Into::into);
    }

    pub fn tool(&self, name: &str, answer: Result<Value, String>) {
        self.lock().tools.insert(name.into(), answer);
    }

    /// Has calls of tools wait until `goes_on`.
    pub fn holds_tools(&self) {
        self.lock().holds = true;
    }

    pub fn goes_on(&self) {
        let mut kept = self.lock();
        kept.holds = false;
        for wakes in kept.held.drain(..) {
            let _ = wakes.send(());
        }
    }

    /// What it keeps of the screen `id` with `studio.save`.
    pub fn values(&self, id: &str) -> Value {
        self.lock()
            .values
            .get(id)
            .cloned()
            .unwrap_or_default()
            .into()
    }

    /// A chat saves the screen `id` again, with this page.
    pub fn saves(&self, id: &str, html: &str) {
        let mut kept = self.lock();
        let screen = kept.screens.iter_mut().find(|screen| screen["id"] == *id);
        let screen = screen.expect("it keeps it");
        screen["revision"] = (screen["revision"].as_u64().unwrap() + 1).into();
        screen["html"] = html.into();
    }

    pub fn adds(&self, screen: Value) {
        self.lock().screens.insert(0, screen);
    }
}
