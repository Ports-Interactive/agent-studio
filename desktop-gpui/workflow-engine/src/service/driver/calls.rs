//! Dynamic tools accepted only by a run's current orchestrator. Mutations are
//! persisted by the lease holder before any host effect or tool answer is sent.
use super::*;
use serde::Deserialize;
use studio_domain::Environment;

mod jobs;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::service) struct Choice {
    pub provider: Option<Provider>,
    pub account: Option<String>,
    pub model: Option<String>,
    pub reasoning: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkerChoice {
    provider: Option<Provider>,
    account: Option<String>,
    model: Option<String>,
    reasoning: Option<String>,
    persistent: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::service) struct Folder {
    pub computer: Option<String>,
    pub path: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Task {
    id: String,
    title: Option<String>,
    description: Option<String>,
    status: Option<String>,
    depends_on: Option<Vec<String>>,
    phase: Option<String>,
    result: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Question {
    id: String,
    header: Option<String>,
    question: String,
    multi_select: Option<bool>,
    options: Option<Vec<ChoiceLabel>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChoiceLabel {
    label: String,
    description: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Spawn {
    title: String,
    task: String,
    task_id: Option<String>,
    computer: Option<String>,
    folder: Option<String>,
    agent: Option<WorkerChoice>,
    include_context: Option<bool>,
    after: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Child {
    id: Option<String>,
    inputs: Option<BTreeMap<String, String>>,
    goal: Option<String>,
    title: Option<String>,
    folder: Option<Folder>,
    orchestrator: Option<Choice>,
    wait: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Screen {
    op: String,
    computer: Option<String>,
    screen: String,
    action: Option<String>,
    params: Option<serde_json::Map<String, Value>>,
    key: Option<String>,
    value: Option<Value>,
}

#[derive(Deserialize)]
#[serde(
    tag = "tool",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Tool {
    State {
        include: Option<Vec<String>>,
    },
    Plan {
        tasks: Option<Vec<Task>>,
        remove: Option<Vec<String>>,
    },
    Spawn(Box<Spawn>),
    Message {
        chat: String,
        text: String,
        mode: Option<String>,
    },
    Stop {
        chat: String,
    },
    Read {
        chat: String,
        what: Option<String>,
        count: Option<usize>,
    },
    Chats {
        scope: Option<String>,
        query: Option<String>,
    },
    Ask {
        questions: Vec<Question>,
    },
    Note {
        id: Option<String>,
        title: Option<String>,
        text: Option<String>,
        delete: Option<bool>,
    },
    Wait {
        until: Option<String>,
        seconds: Option<f64>,
        reason: Option<String>,
    },
    Screen(Box<Screen>),
    RunWorkflow(Box<Child>),
    Complete {
        summary: String,
        status: Option<String>,
    },
}

pub(in crate::service) struct ToolAnswer {
    pub id: String,
    pub result: Result<String, String>,
}
pub(super) struct Callback {
    id: String,
    reply: Report,
}
enum Report {
    Spawn {
        agent: String,
        computer: String,
        folder: String,
    },
    Message {
        chat: String,
    },
    Text(&'static str),
    Screen,
    Child {
        id: String,
        message: String,
        title: String,
    },
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("JSON")
}
fn value_of_provider(name: &str) -> Option<Provider> {
    Provider::ALL.into_iter().find(|p| p.id() == name)
}

impl Host<'_> {
    pub fn computer_named(&self, name: &str) -> Option<&Environment> {
        if name.trim().is_empty() {
            return None;
        }
        let environments = &self.fleet().environments;
        environments
            .iter()
            .find(|e| e.id == name || e.computer_id == name)
            .or_else(|| {
                let wanted = name.trim().to_lowercase();
                environments
                    .iter()
                    .find(|e| self.name(&e.id).to_lowercase() == wanted)
            })
    }
    pub fn place(&self, computer: Option<&str>, path: &str) -> Result<Location, String> {
        let Some(name) = computer.filter(|s| !s.is_empty()) else {
            return Ok(Location {
                path: path.trim().into(),
                ..self.local_location()
            });
        };
        let target = self
            .computer_named(name)
            .ok_or_else(|| format!("No computer is called {name}. dynamic_state lists them."))?;
        Ok(Location {
            computer_id: target.computer_id.clone(),
            environment_id: target.id.clone(),
            path: path.trim().into(),
            ..Default::default()
        })
    }
    pub fn named_account(
        &self,
        name: Option<&str>,
        provider: Provider,
        environment: &str,
    ) -> Result<Option<String>, String> {
        let Some(name) = name.filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let wanted = name.trim().to_lowercase();
        let matching = self.fleet().connections.iter().filter(|c| {
            c.environment_id == environment
                && self
                    .fleet()
                    .owner(&c.id)
                    .is_some_and(|a| a.provider == provider)
        });
        let selected = matching.clone().find(|c| c.id == name).or_else(|| {
            matching
                .into_iter()
                .find(|c| self.account_name(&c.id).to_lowercase() == wanted)
        });
        selected.map(|c| Some(c.id.clone())).ok_or_else(|| {
            format!(
                "No {} account called {name} on {}.",
                provider.id(),
                self.name(environment)
            )
        })
    }
    pub fn orchestrator(
        &self,
        choice: Choice,
        base: Option<&AgentChoice>,
    ) -> Result<AgentChoice, String> {
        let provider = choice
            .provider
            .or_else(|| base.and_then(|b| value_of_provider(&b.provider)))
            .unwrap_or(Provider::Claude);
        let connection = self.named_account(choice.account.as_deref(), provider, self.local)?;
        let inherit = base.filter(|b| b.provider == provider.id());
        let pick = AgentChoice {
            provider: provider.id().into(),
            connection_id: connection
                .or_else(|| {
                    inherit
                        .filter(|_| choice.provider.is_none())
                        .map(|b| b.connection_id.clone())
                })
                .unwrap_or_default(),
            model: choice
                .model
                .or_else(|| inherit.map(|b| b.model.clone()))
                .unwrap_or_default(),
            reasoning: choice
                .reasoning
                .or_else(|| inherit.map(|b| b.reasoning.clone()))
                .unwrap_or_default(),
            ..Default::default()
        };
        if !pick.valid() {
            return Err("Choose a supported reasoning level.".into());
        }
        Ok(pick)
    }
}

impl Driver {
    pub fn mission_call(
        &mut self,
        host: &Host<'_>,
        call_id: &str,
        tool: &str,
        input: Value,
        definition: Option<&WorkflowDoc>,
    ) {
        self.now = host.now;
        let answer = self.execute(host, call_id, tool, input, definition);
        if let Some(result) = answer.transpose() {
            self.tool_answers.push(ToolAnswer {
                id: call_id.to_owned(),
                result,
            });
        }
    }
    fn execute(
        &mut self,
        host: &Host<'_>,
        call: &str,
        tool: &str,
        input: Value,
        definition: Option<&WorkflowDoc>,
    ) -> Result<Option<String>, String> {
        if !self.run.active() || self.run.mode != "dynamic" || self.run.mission.is_none() {
            return Err("This dynamic workflow has ended.".into());
        }
        let input = if input.is_null() { json!({}) } else { input };
        let name = tool
            .strip_prefix("dynamic_")
            .ok_or("Unknown workflow tool.")?;
        let mut envelope = json!({"tool":name});
        envelope["input"] = input;
        let action = serde_json::from_value::<Tool>(envelope)
            .map_err(|e| format!("Invalid {tool} input: {e}"))?;
        if !matches!(
            action,
            Tool::Read { .. } | Tool::Chats { .. } | Tool::State { .. }
        ) && self.run.idle.take().is_some()
        {
            self.change();
        }
        let message = match action {
            Tool::State { include } => {
                let wanted = include.unwrap_or_default();
                pretty(
                    &self.mission_state(
                        host,
                        &wanted.iter().map(String::as_str).collect::<Vec<_>>(),
                    ),
                )
            }
            Tool::Read { chat, what, count } => {
                let conversation = host.chat(&chat).ok_or("No chat has that id.")?;
                let what = what.as_deref().unwrap_or("reply");
                if !matches!(what, "reply" | "messages" | "chat") || count == Some(0) {
                    return Err("Choose a part of the chat and a positive message count.".into());
                }
                let body = chat_text(conversation, what, count.unwrap_or(5));
                if body.is_empty() {
                    "(Nothing yet.)".into()
                } else {
                    body
                }
            }
            Tool::Chats { scope, query } => {
                let scope = scope.as_deref().unwrap_or("workflow");
                if !matches!(scope, "workflow" | "all") {
                    return Err("Choose workflow or all.".into());
                }
                let query = query.unwrap_or_default().to_lowercase();
                let own = self
                    .run
                    .agents
                    .iter()
                    .map(|a| &a.conversation_id)
                    .collect::<HashSet<_>>();
                let all = host
                    .world
                    .order
                    .iter()
                    .filter(|id| scope == "all" || own.contains(id))
                    .filter_map(|id| host.chat(id))
                    .filter(|c| c.title.to_lowercase().contains(&query));
                pretty(&Value::Array(all.map(|c|{
                    let computer=c.location.as_ref().map_or("",|l|host.name(l.target()));
                    let folder=c.location.as_ref().filter(|l|!l.path.is_empty()).map_or("(Standalone)",|l|l.path.as_str());
                    let account=c.settings.connection_id.as_ref().and_then(|id|host.fleet().owner(id)).map_or("",|a|a.name.as_str());
                    let status=c.messages.last().filter(|m|m.role==Role::Assistant).map_or(json!("idle"),|m|json!(m.status));
                    let mut row=json!({"id":c.id,"title":c.title,"computer":computer,"folder":folder,"agent":c.settings.provider,"account":account,"status":status,"updatedAt":c.updated_at});
                    if own.contains(&c.id){row["workflow"]=true.into();}
                    row
                }).collect()))
            }
            Tool::Plan { tasks, remove } => {
                self.tasks(tasks.unwrap_or_default(), remove.unwrap_or_default())?
            }
            Tool::Ask { questions } => self.ask(questions)?,
            Tool::Note {
                id,
                title,
                text,
                delete,
            } => self.note(id, title, text, delete.unwrap_or(false))?,
            Tool::Wait {
                until,
                seconds,
                reason,
            } => {
                let at = if let Some(time) = until.filter(|s| !s.is_empty()) {
                    parse_time(&time)
                } else {
                    seconds
                        .filter(|&s| s.is_finite() && s > 0.0)
                        .and_then(|s| self.now.checked_add((s * 1000.) as u64))
                }
                .filter(|t| {
                    i64::try_from(*t)
                        .ok()
                        .is_some_and(|ms| jiff::Timestamp::from_millisecond(ms).is_ok())
                })
                .ok_or("Give until as an ISO time, or seconds.")?;
                let id = new_id()[..8].to_string();
                let reason = reason.unwrap_or_default();
                let suffix = if reason.is_empty() {
                    String::new()
                } else {
                    format!(": {reason}")
                };
                self.run.timers.push(RunTimer {
                    id: id.clone(),
                    at: iso(at),
                    reason,
                    status: "pending".into(),
                    created_at: iso(self.now),
                });
                self.event("wait", format!("Timer for {}{suffix}", clock(at)), None);
                format!(
                    "Timer {id} set for {}. End your turn. You are woken then.",
                    iso(at)
                )
            }
            Tool::Complete { summary, status } => self.end_mission(
                host,
                summary.trim(),
                status.as_deref().unwrap_or("completed"),
            )?,
            Tool::Spawn(spec) => return self.spawn(host, call, *spec),
            Tool::Message { chat, text, mode } => {
                return self.send_message(
                    host,
                    call,
                    &chat,
                    text.trim(),
                    mode.as_deref().unwrap_or("next"),
                );
            }
            Tool::Stop { chat } => return self.stop_worker(host, call, &chat),
            Tool::Screen(spec) => return self.screen_tool(host, call, *spec),
            Tool::RunWorkflow(spec) => {
                return self.child_tool(host, call, *spec, definition);
            }
        };
        Ok(Some(message))
    }

    fn tasks(&mut self, tasks: Vec<Task>, remove: Vec<String>) -> Result<String, String> {
        if tasks.iter().any(|t| {
            t.id.is_empty()
                || t.status
                    .as_deref()
                    .is_some_and(|s| !TASK_STATUSES.contains(&s))
        }) {
            return Err("Invalid task id or status.".into());
        }
        let at = iso(self.now);
        for edit in tasks {
            let id = edit.id;
            let existing = self.run.tasks.iter_mut().find(|t| t.id == id);
            let message = if let Some(task) = existing {
                let before = task.status.clone();
                task.revision += 1;
                task.updated_at = at.clone();
                if let Some(value) = edit.title {
                    task.title = value;
                }
                if let Some(value) = edit.description {
                    task.description = value;
                }
                if let Some(value) = edit.depends_on {
                    task.depends_on = value;
                }
                if let Some(value) = edit.status {
                    task.status = value;
                }
                if let Some(value) = edit.phase {
                    task.phase = value;
                }
                if let Some(value) = edit.result {
                    task.result = value;
                }
                (task.status != before).then(|| {
                    format!(
                        "{}: {}",
                        if task.title.is_empty() {
                            &id
                        } else {
                            &task.title
                        },
                        task.status
                    )
                })
            } else {
                let title = edit.title.unwrap_or_else(|| id.clone());
                self.run.tasks.push(MissionTask {
                    id: id.clone(),
                    revision: 1,
                    title: title.clone(),
                    description: edit.description.unwrap_or_default(),
                    status: edit.status.unwrap_or_else(|| "planned".into()),
                    depends_on: edit.depends_on.unwrap_or_default(),
                    phase: edit.phase.unwrap_or_default(),
                    result: edit.result.unwrap_or_default(),
                    created_at: at.clone(),
                    updated_at: at.clone(),
                });
                Some(format!("Planned {title}"))
            };
            if let Some(message) = message {
                self.event("plan", message, None);
                self.events.last_mut().unwrap().task_id = Some(id);
            }
        }
        if !remove.is_empty() {
            let deleted = remove.into_iter().collect::<HashSet<_>>();
            self.run.tasks.retain(|t| !deleted.contains(&t.id));
            for task in &mut self.run.tasks {
                let n = task.depends_on.len();
                task.depends_on.retain(|id| !deleted.contains(id));
                if n != task.depends_on.len() {
                    task.revision += 1;
                    task.updated_at = at.clone();
                }
            }
        }
        self.change();
        Ok(format!("The plan has {} tasks.", self.run.tasks.len()))
    }
    fn ask(&mut self, questions: Vec<Question>) -> Result<String, String> {
        let mut ids = HashSet::new();
        if questions.iter().any(|q| !ids.insert(&q.id)) {
            return Err("Give each question its own id.".into());
        }
        let line = questions
            .iter()
            .map(|q| q.question.as_str())
            .collect::<Vec<_>>()
            .join(" / ");
        let questions=questions.into_iter().map(|q|{
            let options=q.options.unwrap_or_default().into_iter().map(|o|json!({"label":o.label,"description":o.description.unwrap_or_default()})).collect::<Vec<_>>();
            json!({"id":q.id,"header":q.header.unwrap_or_default(),"question":q.question,"multiSelect":q.multi_select.unwrap_or(false),"options":options})
        }).collect();
        let id = new_id();
        let question = RunQuestion {
            id: id.clone(),
            revision: 1,
            status: "pending".into(),
            source: "orchestrator".into(),
            created_at: iso(self.now),
            questions,
            ..Default::default()
        };
        if !question.valid() {
            return Err("Enter a question, its id, and labels for each option.".into());
        }
        self.run.questions.push(question);
        self.alert("question", &line);
        self.event("question", line, None);
        Ok(format!(
            "Asked (question {id}). The answer arrives with a later turn. Keep working meanwhile."
        ))
    }
    fn note(
        &mut self,
        id: Option<String>,
        title: Option<String>,
        text: Option<String>,
        delete: bool,
    ) -> Result<String, String> {
        let at = iso(self.now);
        if let Some(note) = self
            .run
            .notes
            .iter_mut()
            .find(|n| Some(&n.id) == id.as_ref())
        {
            note.revision += 1;
            note.updated_at = at;
            if delete {
                note.deleted = Some(true);
                self.change();
                return Ok("Deleted.".into());
            }
            note.deleted = None;
            note.author = "orchestrator".into();
            if let Some(title) = title {
                note.title = title;
            }
            if let Some(text) = text {
                note.text = text;
            }
            let message = format!("Note {} updated.", note.id);
            self.change();
            return Ok(message);
        }
        if delete {
            return Err("No note has that id.".into());
        }
        let id = id
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| new_id()[..8].into());
        let title = title.unwrap_or_default();
        self.run.notes.push(RunNote {
            id: id.clone(),
            revision: 1,
            title: title.clone(),
            text: text.unwrap_or_default(),
            author: "orchestrator".into(),
            updated_at: at,
            ..Default::default()
        });
        self.event(
            "note",
            format!("Noted {}", if title.is_empty() { &id } else { &title }),
            None,
        );
        Ok(format!("Note {id} saved."))
    }
    fn end_mission(
        &mut self,
        host: &Host<'_>,
        summary: &str,
        status: &str,
    ) -> Result<String, String> {
        if summary.is_empty() || !matches!(status, "completed" | "failed") {
            return Err("Give the summary and a valid status.".into());
        }
        self.run.output = Some(summary.into());
        let at = iso(self.now);
        let mut stop = vec![];
        for agent in &mut self.run.agents {
            if agent.role == "orchestrator"
                || !matches!(agent.status.as_str(), "running" | "waiting")
            {
                continue;
            }
            if host.chat(&agent.conversation_id).is_some_and(replying) {
                stop.push(agent.conversation_id.clone());
            }
            agent.status = "stopped".into();
            agent.ended_at = Some(at.clone());
            agent.revision += 1;
            agent.pending = None;
        }
        for id in stop {
            self.notify("stopChat", json!({"conversationId":id}));
        }
        for question in &mut self.run.questions {
            if question.status == "pending" {
                question.status = "cancelled".into();
                question.revision += 1;
            }
        }
        for timer in &mut self.run.timers {
            if timer.status == "pending" {
                timer.status = "cancelled".into();
            }
        }
        for task in &mut self.run.tasks {
            if !matches!(task.status.as_str(), "running" | "blocked") {
                continue;
            }
            let mut agents = self
                .run
                .agents
                .iter()
                .filter(|a| a.task_id.as_ref() == Some(&task.id))
                .peekable();
            let done = agents.peek().is_some() && agents.all(|a| a.status == "done");
            task.status = if done { "done" } else { "cancelled" }.into();
            task.revision += 1;
            task.updated_at = at.clone();
        }
        self.run.status = status.into();
        self.run.ended_at = Some(at);
        self.run.detail.clear();
        self.run.inbox.clear();
        for i in 0..self.run.sessions.len() {
            if self.run.sessions[i].ended_at.is_none() {
                self.end_session(i, "done");
            }
        }
        let completed = status == "completed";
        self.event(
            status,
            if completed {
                "Workflow complete"
            } else {
                "Workflow failed"
            },
            None,
        );
        self.alert(status, summary.lines().next().unwrap_or(summary).trim());
        self.close_chats();
        Ok(if completed {
            "The workflow is complete."
        } else {
            "The workflow ended as failed."
        }
        .into())
    }
}
