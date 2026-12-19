//! Workflow ownership, task scheduling and trigger deduplication are the
//! same Rust service used by desktop. This adapter supplies its host calls
//! without requiring a selected chat, a mounted editor, or a foreground tab.
use super::*;
use application::Controller;
use studio_domain::Provider;

struct WriteReceipt {
    id: String,
    revision: u64,
    result: Value,
}

struct Query {
    task: Option<String>,
    usage: Option<String>,
}
pub(crate) struct Workflows {
    pub service: WorkflowService,
    waiting: Vec<WriteReceipt>,
    queries: HashMap<String, Query>,
    release: HashMap<String, bool>,
    online: HashMap<String, String>,
}

fn retire_queries(pending: &mut HashMap<String, Query>, id: &str) -> Vec<String> {
    let mut interrupted = Vec::new();
    pending.retain(|_, request| {
        if request.usage.as_deref() != Some(id) {
            return true;
        }
        if let Some(task) = request.task.take() {
            interrupted.push(task)
        }
        false
    });
    interrupted
}

impl Workflows {
    pub fn retire_login(&mut self, id: &str) -> ResultOf<()> {
        self.online.remove(id);
        self.service
            .send(WorkflowAction::ForgetUsage(id.to_owned()))?;
        for task in retire_queries(&mut self.queries, id) {
            self.respond(task, Err("The account changed. Refresh its usage.".into()))?;
        }
        Ok(())
    }
    pub fn new(service: WorkflowService) -> Self {
        Self {
            service,
            waiting: Vec::new(),
            queries: HashMap::new(),
            release: HashMap::new(),
            online: HashMap::new(),
        }
    }
    fn respond(&self, id: String, result: Answer) -> ResultOf<()> {
        self.service.send(WorkflowAction::HostResult { id, result })
    }
}

fn field<'a>(args: &'a Value, key: &str) -> ResultOf<&'a str> {
    args[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("Missing {key}."))
}

impl Controller {
    pub fn authenticated(&self, id: &str) -> bool {
        let fleet = &self.store.meta.fleet;
        let Some(c) = fleet.connection(id) else {
            return false;
        };
        if self.local(id) {
            self.inventory.statuses.get(id).is_some_and(|s| {
                s["installed"] == true && s["auth"] == "ready" && s["checkFailed"] != true
            })
        } else {
            self.flows
                .online
                .get(id)
                .is_some_and(|host| host == fleet.host_of(&c.environment_id))
        }
    }

    pub fn presence(&mut self, computers: Vec<studio_bridge::Presence>) -> ResultOf<()> {
        self.flows.online.clear();
        for item in computers
            .iter()
            .filter(|c| c.online && c.environment_id != self.environment)
        {
            for c in item
                .connections
                .iter()
                .filter(|c| c.installed && c.auth == "ready")
            {
                self.flows
                    .online
                    .insert(c.connection_id.clone(), item.environment_id.clone());
            }
        }
        self.flows.service.send(WorkflowAction::Presence(computers))
    }

    pub fn workflow(&mut self, event: WorkflowUpdate) -> ResultOf<()> {
        match event {
            WorkflowUpdate::Index(index) => self.maintenance.workflows(&index),
            WorkflowUpdate::Clear => {
                self.maintenance.clear_workflows();
                self.flows.waiting.clear();
                self.flows.queries.clear();
                self.flows.release.clear();
                self.flows
                    .service
                    .send(WorkflowAction::Sync(self.store.seed()))?;
            }
            WorkflowUpdate::Host { id, method, args } => {
                if let Err(e) = self.flow_call(&id, &method, args) {
                    self.flows.respond(id, Err(e))?;
                }
            }
            WorkflowUpdate::Error(_) => eprintln!("An unattended workflow operation failed."),
            _ => {}
        }
        Ok(())
    }

    fn query(&mut self, id: Option<String>, method: &str, args: Value) -> ResultOf<()> {
        let ticket = new_id();
        let usage = if method == "usage" {
            args["connectionId"].as_str().map(str::to_owned)
        } else {
            None
        };
        self.bridge.send(Command::Request {
            id: ticket.clone(),
            method: method.to_string(),
            args,
        })?;
        self.flows.queries.insert(ticket, Query { task: id, usage });
        Ok(())
    }

    pub fn answer(&mut self, ticket: String, result: Answer) -> ResultOf<()> {
        let Some(request) = self.flows.queries.remove(&ticket) else {
            return Ok(());
        };
        if let (Some(connection_id), Ok(snapshot)) = (request.usage, &result) {
            self.flows.service.send(WorkflowAction::Usage {
                connection_id,
                snapshot: snapshot.clone(),
            })?;
        }
        if let Some(key) = request.task {
            self.flows.respond(key, result)?;
        }
        Ok(())
    }

    fn submitted(&mut self, key: &str, result: Value) {
        self.flows.waiting.push(WriteReceipt {
            id: key.to_owned(),
            revision: self.store.revision(),
            result,
        });
        self.schedule(true);
    }

    pub fn settle_requests(&mut self) -> ResultOf<()> {
        for receipt in std::mem::take(&mut self.flows.waiting) {
            if receipt.revision > self.persistence.saved {
                self.flows.waiting.push(receipt);
            } else {
                self.flows.respond(receipt.id, Ok(receipt.result))?;
            }
        }
        for (id, closed) in std::mem::take(&mut self.flows.release) {
            if self.store.get(&id).and_then(Chat::running).is_some()
                || self.store.queue(&id).any(|q| !q.flag("held"))
            {
                self.flows.release.insert(id, closed);
            } else if let Some(conn) = self
                .store
                .get(&id)
                .and_then(|c| c.settings.connection_id.as_deref())
            {
                self.query(
                    None,
                    "release",
                    json!({"connectionId":conn,"conversationId":id,"closed":closed}),
                )?;
            }
        }
        Ok(())
    }

    fn flow_call(&mut self, key: &str, method: &str, args: Value) -> ResultOf<()> {
        if !self.ready {
            return Err("The service is waiting for its workspace.".into());
        }
        if method == "screens" {
            self.store
                .meta
                .fleet
                .environment(field(&args, "environmentId")?)
                .ok_or("Computer unavailable.")?;
            return self.query(Some(key.to_owned()), "screens", args);
        }
        if method == "refreshUsage" {
            let provider: Provider = decode(args["provider"].clone())?;
            let selected = args["connectionId"].as_str();
            let fleet = &self.store.meta.fleet;
            let ids = fleet
                .connections
                .iter()
                .filter(|c| {
                    selected.is_none_or(|id| id == c.id)
                        && fleet.owner(&c.id).is_some_and(|a| a.provider == provider)
                        && self.authenticated(&c.id)
                })
                .map(|c| c.id.clone())
                .collect::<Vec<_>>();
            if selected.is_some() && ids.is_empty() {
                return Err("Account unavailable.".into());
            }
            for id in ids {
                self.query(
                    selected.map(|_| key.to_owned()),
                    "usage",
                    json!({"provider":provider,"connectionId":id,"model":"","force":true}),
                )?;
            }
            if selected.is_none() {
                self.flows.respond(key.to_owned(), Ok(Value::Null))?;
            }
            return Ok(());
        }
        let id = field(
            &args,
            if method == "startChat" {
                "id"
            } else {
                "conversationId"
            },
        )?
        .to_owned();
        if matches!(method, "sendToChat" | "startChat") {
            self.hydrate(&id)?;
        }
        let chat = self.store.get(&id);
        match method {
            "startChat" | "sendToChat" => {
                let input = Input::from(field(&args, "text")?);
                let new = chat.is_none();
                if new {
                    if method != "startChat" {
                        return Err("That chat is no longer here.".into());
                    }
                    let settings: Settings = decode(args["settings"].clone())?;
                    let location: Option<studio_domain::Location> =
                        decode(args["location"].clone())?;
                    let conn = self
                        .store
                        .meta
                        .fleet
                        .validate_selection(&settings, location.as_ref())?;
                    if !self.authenticated(&conn.id) {
                        return Err("Account unavailable.".into());
                    }
                    input.validate(&settings)?;
                    let mut chat = Chat::new(settings, location, millis());
                    chat.id = id.clone();
                    chat.title = args["title"].as_str().unwrap_or_default().into();
                    chat.extra.insert("titleStatus".into(), json!("fallback"));
                    self.store.insert(chat)?;
                } else if !chat
                    .and_then(|c| c.settings.connection_id.as_deref())
                    .is_some_and(|c| self.authenticated(c))
                {
                    return Err("Account unavailable.".into());
                }
                let options = RunOptions {
                    sent_by: TurnSource::Workflow,
                    mission: args.get("mission").filter(|v| !v.is_null()).cloned(),
                    ..RunOptions::default()
                };
                let run = match self.store.start(&id, Some(input), options, millis()) {
                    Ok(run) => run,
                    Err(e) => {
                        if new {
                            self.store.remove(&id)?;
                            self.schedule(true);
                        }
                        return Err(e);
                    }
                };
                let reply = run
                    .chat
                    .running()
                    .ok_or("Missing workflow reply.")?
                    .id
                    .clone();
                self.enqueue(run)?;
                self.submitted(key, json!({"replyId":reply}));
            }
            "steerChat" | "stopChat" => {
                if let Some(reply) = chat.and_then(Chat::running) {
                    let run = reply.run_id.as_deref().ok_or("Its reply has ended.")?;
                    if method == "steerChat" {
                        let conn = reply
                            .settings
                            .as_ref()
                            .and_then(|s| s.connection_id.as_deref())
                            .ok_or("Account unavailable.")?;
                        let text = field(&args, "text")?;
                        return self.query(Some(key.to_owned()),"steer",json!({"connectionId":conn,"runId":run,"input":{"id":new_id(),"text":text}}));
                    }
                    self.bridge.send(Command::Cancel(run.to_owned()))?;
                } else if method != "stopChat" {
                    return Err("Its reply has ended.".into());
                }
                self.flows.respond(key.to_owned(), Ok(Value::Null))?;
            }
            "releaseChat" => {
                *self.flows.release.entry(id).or_default() |= args["closed"] == true;
                self.settle_requests()?;
                self.flows.respond(key.to_owned(), Ok(Value::Null))?;
            }
            "switchAccount" => {
                let chat = chat.ok_or("That chat is no longer here.")?;
                let settings = studio_workflow::switched_settings(chat, &args)?;
                let account = field(&args, "connectionId")?;
                self.store
                    .meta
                    .fleet
                    .validate_selection(&settings, chat.location.as_ref())?;
                if !self.authenticated(account) {
                    return Err("Account unavailable.".into());
                }
                self.store.edit(&id).expect("same chat").settings = settings;
                self.submitted(key, Value::Null);
            }
            _ => return Err("Unsupported workflow request.".into()),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{HashMap, Query, retire_queries};

    #[test]
    fn replaced_account_reports_a_failed_waiter_and_retires_only_its_tickets() {
        let mut pending = HashMap::from([
            (
                "one".into(),
                Query {
                    task: Some("waiting".into()),
                    usage: Some("old".into()),
                },
            ),
            (
                "anonymous".into(),
                Query {
                    task: None,
                    usage: Some("old".into()),
                },
            ),
            (
                "two".into(),
                Query {
                    task: Some("reader".into()),
                    usage: Some("other".into()),
                },
            ),
            (
                "three".into(),
                Query {
                    task: Some("screen".into()),
                    usage: None,
                },
            ),
        ]);
        assert_eq!(retire_queries(&mut pending, "old"), ["waiting"]);
        assert!(retire_queries(&mut pending, "old").is_empty());
        assert!(pending.remove("one").is_none());
        assert!(pending.remove("anonymous").is_none());
        assert_eq!(
            pending.remove("two").unwrap().task.as_deref(),
            Some("reader")
        );
        assert_eq!(
            pending.remove("three").unwrap().task.as_deref(),
            Some("screen")
        );
    }
}
