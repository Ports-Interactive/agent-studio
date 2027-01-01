//! Workflow tools: SDK tools of Claude's agent_studio server and Codex
//! dynamic tools that build, run, read, pause and stop workflows, and for a dynamic workflow's
//! orchestrator, drive it. The host only checks that a call is the conversation's own (Claude's
//! registered parent tool use, Codex's parent thread, in no namespace or Agent Studio's own
//! `codex_chat::NAMESPACE`) and hands it to this computer's
//! window, whose workflow engine answers it through `answer_workflow_call`, as an answered
//! question reaches its run. The tools an agent starts other chats with (`chat_calls`) take the
//! same way, and so does a `chat_message` (`Session::for_a_chat`), since only the app knows every chat
//! a name may stand for, and the one that reads where time went (`time_report`), which the app alone
//! answers.
use super::chat_calls;
use crate::time_report::tool as time_report;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, oneshot};

use crate::reservations::tools::MESSAGE;

/// The event a window answers calls from.
pub const EVENT: &str = "studio-workflow-call";
/// Tools every saved Claude and Codex chat with tools gets.
pub const GENERAL: [&str; 7] = [
    "workflow_list",
    "workflow_read",
    "workflow_save",
    "workflow_run",
    "workflow_status",
    "workflow_control",
    "dynamic_start",
];
/// Tools only a dynamic workflow's orchestrator gets.
pub const DYNAMIC: [&str; 13] = [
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
pub fn known(name: &str) -> bool {
    GENERAL.contains(&name)
        || DYNAMIC.contains(&name)
        || chat_calls::NAMES.contains(&name)
        || name == time_report::NAME
}
/// A call that answers only once what it waits for has ended, which the window holds: a
/// workflow_status with wait for its run, a chat_wait for chats its agent started.
pub fn waits_for_end(tool: &str, input: &Value) -> bool {
    tool == chat_calls::WAIT || (tool == "workflow_status" && input["wait"] == true)
}

pub const GUIDANCE: &str = "To automate a sequence of steps across chats, agents and computers, build a workflow with workflow_save and run it with workflow_run (Claude: mcp__agent_studio__workflow_save, mcp__agent_studio__workflow_run); for a goal an agent should pursue by itself over many steps, sessions or days, start a dynamic workflow with dynamic_start. Pause, resume or stop a run or a workflow yourself with workflow_control. Runs return at once and nothing tells you when one ends: when you need a run's result, call workflow_status with its id and wait: true once nothing else is left to do, rather than ending your turn to wait.";

/// Who wrote to an agent in a call that waits for something to end, which ends the wait early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    User,
    /// Another chat, or Agent Studio itself.
    Chat,
}

/// What such a wait answers meanwhile: what goes on, and how to wait for it again.
pub fn wait_interrupted(tool: &str, writer: Writer) -> String {
    let (goes_on, again) = if tool == chat_calls::WAIT {
        (
            "the chats go on",
            "chat_wait again if you still need their replies, which come back to you by themselves once your reply has ended",
        )
    } else {
        (
            "the run goes on",
            "workflow_status with wait: true again if you still need the run's result",
        )
    };
    match writer {
        Writer::User => format!("The user wrote to you, so this wait ended early; {goes_on}. Read their message, then call {again}."),
        Writer::Chat => format!("A message for you ended this wait early; {goes_on}. Read it below, then call {again}."),
    }
}

const STEPS: &str = "Steps (type: settings in config; outputs):
- start (a trigger; a workflow may have several, each starting its own runs): trigger manual|schedule|chat|workflow|webhook|computer|usage|watch. manual: inputs [{name, label, default, multiline}] (Run and workflow_run). schedule: schedules [{id, every: minutes|hours|days|weeks, interval, at: HH:MM, days: [0-6], timezone}]. chat: chat {events: [completed|failed|stopped|question], environmentId, path (folder prefix), provider, title (contains), workflowChats} for a reply ending or asking in a matching chat (empty filters match any). workflow: workflow {workflowId ('' for any other workflow, static or dynamic), statuses: [completed|failed|stopped]}. webhook: webhook {secret (leave it empty; the editor makes one), signing (an optional secret the request's body must be signed with as X-Hub-Signature-256)}, started by a POST to its URL; a delivery sent again (X-GitHub-Delivery) starts no second run. computer: computer {environmentId ('' for any), event: online|offline}. usage: usage {connectionId or provider ('' for any)} when an account's 5-hour or weekly limit reset after it was reached. watch: watch {location {computerId, environmentId, path} (omit for the computer that runs the workflow, empty path for its home folder), shell bash|powershell, script, timeout (seconds, 0 for none), every, unit minutes|hours, id (the path of each item's id, default id), version (the path of what changes, '' for the whole item), initial (also start runs for the items listed when watching begins)}: runs the script every so often, reads the JSON list (or one JSON object a line) it prints and starts a run for each item that is new or changed since the last look. Every trigger but manual may set overlap parallel|skip|queue: while a run it started (for watch, one for the same item) still goes on, start another, start none (a watched item is looked at again), or start it once that run ended. Every trigger but manual may also set hours {days: [0-6] (0 for Sunday), from, to (HH:MM), timezone (an IANA time zone, this computer's when omitted)} to start runs by itself only on those days from from until to (a to before from reaches past midnight); without hours it starts them at any time. Its output is what fired it (a chat's reply, a run's output, the webhook's body, the watched item); out.
- agent: prompt, location {computerId, environmentId, path} (omit for the driving computer, empty path for a Standalone folder), provider claude|codex|gemini, connectionId (an account's connection id; empty for the least used account; workflow for the account of the workflow's own chat: the orchestrator of a dynamic workflow that started the run, else its assistant), model (empty for the CLI default), reasoning, persistent (true for Codex's Persistent mode, on models that offer it, such as gpt-6.3-astra: the agent works on until its goal is met, for hours or days, resting between its checks), json (ask for a JSON reply), schema (a JSON Schema as text), chat continue|new (a repeated run for the same loop item continues its chat or starts a new one), chatKey (a template such as {{trigger.id}}: the step continues the chat it had for the same value in any run of the workflow), title, instructions; out, error. Its chat belongs to the run, as every chat a workflow starts does: the user reads it from the workflow, never among their own chats, and never writes in it.
- message: target step|chat, step (the key of an earlier step whose chat it uses) or conversationId (a chat's id, or a template naming one, such as {{trigger.json.conversationId}}), text, mode next|steer, wait; out, error.
- read: target, step or conversationId, what reply|messages|chat, count; out, error.
- condition: left, op contains|notContains|equals|notEquals|matches|greater|less|empty|notEmpty|true, right, ignoreCase; true, false.
- loop: items (a JSON list or lines, usually a template), parallel; each (runs once per item; the item ends when its steps end), done.
- merge: waits for every incoming branch; out.
- wait: mode for|until, amount, unit seconds|minutes|hours|days, until (HH:MM or an ISO time); out.
- ask: header, question, choices, multiple; out (the answer).
- confirm: header, question, approve, reject (button labels); approved, rejected.
- notify: title, text; out.
- set: values [{name, value, json}]; out (an object of the values).
- command: location (as a watch trigger's), shell bash|powershell, script (as written, never a template), params {name: value} (lowercase names; templates whose values the script reads as PARAM_<NAME> environment variables, never written into its text), timeout (seconds, 0 for none); out (stdout, and its JSON when it parses), error (a nonzero exit code, with stderr).
- screen: like agent without prompt, plus screenTitle, spec (what the screen shows and does), screenId (to update one); out, error.
- screenAction: environmentId, screenId, action, params {name: value}; out (stdout), error.
- screenData: environmentId, screenId, op load|save, key, value, json; out.
- workflow (runs another workflow and continues with its result): kind static|dynamic; static: workflowId, inputs {name: value} for its manual trigger; dynamic: goal (a template: what the child dynamic workflow pursues), plus the orchestrator's provider, connectionId, model, reasoning and location like an agent step; wait (default true); out (the child's result: an End step's output or the dynamic workflow's summary, also as JSON when it parses), error.
- end: output, status completed|failed.
Text settings are templates: {{input.NAME}} a manual trigger's input, {{trigger.output}} and {{trigger.json.PATH}} what fired the run, {{trigger.id}} and {{trigger.previous}} a watched item's id and the version it had before (empty for a new item), {{trigger.headers.NAME}} a webhook request's header (lowercase), {{KEY.output}} a step's output text, {{KEY.json.PATH}} part of its JSON, {{KEY.chat}} its chat id, {{KEY.run}} the run a Run workflow step started, {{item}} and {{index}} the loop item, {{previous.output}} what the step before handed over, {{run.title}}, {{now}}. Every step may set onError stop|continue, retries and retryDelay (seconds); a connected error port takes its failures.";

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":name,"description":description,"inputSchema":{
        "type":"object","properties":properties,"required":required,"additionalProperties":false
    }})
}
fn agent_choice() -> Value {
    json!({"type":"object","description":"Who runs it: provider claude|codex|gemini, account (a connection id or an account name; omit for the least used ready account), model (omit for the CLI default) and reasoning.","properties":{
        "provider":{"type":"string","enum":["claude","codex","gemini"]},
        "account":{"type":"string"},
        "model":{"type":"string"},
        "reasoning":{"type":"string"}
    },"additionalProperties":false})
}
/// Who works on a task of an orchestrator's, which is woken itself rather than kept going.
fn worker_choice() -> Value {
    let mut choice = agent_choice();
    choice["properties"]["persistent"] = json!({"type":"boolean","description":"Codex's Persistent mode, on models that offer it, such as gpt-6.3-astra: the agent works on until its goal is met, for hours or days, resting between its checks. Any message you send it reaches its running reply."});
    choice
}
fn questions() -> Value {
    json!({"type":"array","minItems":1,"items":{"type":"object","properties":{
        "id":{"type":"string","minLength":1},
        "header":{"type":"string"},
        "question":{"type":"string","minLength":1},
        "multiSelect":{"type":"boolean"},
        "options":{"type":"array","items":{"type":"object","properties":{
            "label":{"type":"string","minLength":1},"description":{"type":"string"}
        },"required":["label"],"additionalProperties":false}}
    },"required":["id","question"],"additionalProperties":false}})
}

/// The tools a conversation gets: none without a saved conversation, the dynamic workflow tools
/// only for an orchestrator.
pub fn tools(enabled: bool, orchestrator: bool) -> Vec<Value> {
    if !enabled {
        return vec![];
    }
    let save = format!("Create or replace a static workflow: a graph of steps Agent Studio runs, which the user also edits in its Workflows view. Omit id to create one; to change one, read it with workflow_read and send the whole workflow again with its id and revision. nodes: [{{id, key, type, title, config, position {{x, y}}, onError, retries, retryDelay}}] (key: lowercase letters, digits and _, unique; positions are optional, laid out from top to bottom when missing); edges: [{{source, sourcePort, target}}] from a step's output port to the next step. automatic: false pauses its triggers, so none starts a run by itself while Run and workflow_run still start it, and true lets them start runs again; omitted, it stays as it was. Returns the id, revision and anything that keeps it from running.\n{STEPS}");
    let mut list = vec![
        tool("workflow_list", "List the saved workflows (id, name, steps, schedules) and the runs of this workspace, static and dynamic (id, title, mode, status, what each waits for).", json!({}), &[]),
        tool("workflow_read", "Read a saved workflow whole: name, description, revision, whether its triggers start runs by themselves (automatic), nodes and edges, to change it with workflow_save.", json!({"id":{"type":"string"}}), &["id"]),
        tool("workflow_save", &save, json!({
            "id":{"type":"string"},
            "revision":{"type":"integer","minimum":0},
            "name":{"type":"string","minLength":1},
            "description":{"type":"string"},
            "nodes":{"type":"array","items":{"type":"object"}},
            "edges":{"type":"array","items":{"type":"object"}},
            "automatic":{"type":"boolean"}
        }), &["name","nodes","edges"]),
        tool("workflow_run", "Start a run of a saved workflow with its inputs, at its first manual trigger or at the trigger step whose key you name. computer names the computer that drives it (an id or name); it defaults to this one. Returns the run's id at once while the run goes on by itself. It works for you in the background, as a sub-agent does: the user hears only what it asks them, not its end, so tell them what came of it. Nothing tells you when it ends, and your reply ends with your turn: to continue with its result, call workflow_status with its id and wait: true once nothing else is left to do.", json!({
            "id":{"type":"string"},
            "inputs":{"type":"object","additionalProperties":{"type":"string"}},
            "trigger":{"type":"string"},
            "computer":{"type":"string"}
        }), &["id"]),
        tool("workflow_status", "Read a run, static or dynamic: its status, what it waits for, each step or agent with its status and output, open questions and recent history. With wait: true it answers only once the run has ended (completed, failed or stopped), however long that takes, or earlier when the user or another chat writes to you; call it instead of ending your turn to wait for a run, since your reply ends with your turn.", json!({
            "id":{"type":"string"},
            "wait":{"type":"boolean","description":"Answer once the run has ended."}
        }), &["id"]),
        tool("workflow_control", "Pause, resume or stop a run or a saved workflow, as the user's buttons in the Workflows view do. A run (a dynamic workflow's id is its run's): pause holds it where it is, starting nothing more while replies already running end by themselves, until resume; stop ends it for good with its running replies and commands. A saved workflow: pause keeps its triggers from starting runs by themselves (Run and workflow_run still start it), resume lets them again, and stop stops every run of it still going. Returns what changed, and for a workflow the runs of it still going.", json!({
            "id":{"type":"string","description":"A run's id or a saved workflow's."},
            "action":{"type":"string","enum":["pause","resume","stop"]}
        }), &["id","action"]),
        tool("dynamic_start", "Start a dynamic workflow: an orchestrator agent pursues the goal by itself, planning, starting agents on the computers and accounts it chooses, reviewing their work and asking the user when needed, until it is done, across sessions, computers and days. The user watches it live in the Workflows view. Returns its run id at once; workflow_status with wait: true waits for its end.", json!({
            "goal":{"type":"string","minLength":1,"description":"The goal, with everything the orchestrator should know."},
            "title":{"type":"string"},
            "folder":{"type":"object","description":"The project's folder: computer (id or name) and its absolute path.","properties":{"computer":{"type":"string"},"path":{"type":"string"}},"required":["path"],"additionalProperties":false},
            "orchestrator":agent_choice()
        }), &["goal"]),
        time_report::definition(),
    ];
    if orchestrator {
        list.extend([
            tool("dynamic_state", "Read this dynamic workflow whole: its goal, plan, every agent with its status, computer, account and the length of its latest reply, notes, open questions, timers, the computers with their online state, folders and installed agents, every account with its 5-hour and weekly usage, pace and resets, and recent history. include picks parts.", json!({
                "include":{"type":"array","items":{"type":"string","enum":["plan","agents","notes","questions","timers","computers","accounts","history"]}}
            }), &[]),
            tool("dynamic_plan", "Add, change or remove tasks of the plan, which the user sees live as a graph: id (stable, yours), title, description, status planned|running|done|failed|blocked|skipped|cancelled, dependsOn (task ids), phase, result (a short note of what came of it). Send only the fields that change.", json!({
                "tasks":{"type":"array","items":{"type":"object","properties":{
                    "id":{"type":"string","minLength":1},"title":{"type":"string"},"description":{"type":"string"},
                    "status":{"type":"string","enum":["planned","running","done","failed","blocked","skipped","cancelled"]},
                    "dependsOn":{"type":"array","items":{"type":"string"}},"phase":{"type":"string"},"result":{"type":"string"}
                },"required":["id"],"additionalProperties":false}},
                "remove":{"type":"array","items":{"type":"string"}}
            }), &[]),
            tool("dynamic_spawn", "Start an agent: a new chat that works on its task by itself. It returns at once with the agent's id; you hear when it finishes, with its reply. It may wait first for its computer, its account's sign-in or a usage reset, which dynamic_state shows. computer: an id or name (default: the computer of the project folder, else this one). folder: an absolute path on that computer, or empty for a Standalone folder of its own (default: the project folder when it is on that computer). The goal and its notes go with the task unless includeContext is false. after names agents whose work this one continues. Its chat belongs to this workflow: the user reads it from the workflow but never writes in it.", json!({
                "title":{"type":"string","minLength":1},
                "task":{"type":"string","minLength":1,"description":"Everything the agent needs to do and deliver."},
                "taskId":{"type":"string","description":"The plan task this agent works on."},
                "computer":{"type":"string"},
                "folder":{"type":"string"},
                "agent":worker_choice(),
                "includeContext":{"type":"boolean"},
                "after":{"type":"array","items":{"type":"string"}}
            }), &["title","task"]),
            tool("dynamic_message", "Send a chat (an agent's, by its id, or any other) a message: next (default) is its next message, sent once its reply ends; steer goes into its running reply. You hear when the reply ends.", json!({
                "chat":{"type":"string"},"text":{"type":"string","minLength":1},"mode":{"type":"string","enum":["next","steer"]}
            }), &["chat","text"]),
            tool("dynamic_stop", "Stop a chat's running reply.", json!({"chat":{"type":"string"}}), &["chat"]),
            tool("dynamic_read", "Read a chat: its latest reply (default), its last count messages, or the whole conversation.", json!({
                "chat":{"type":"string"},"what":{"type":"string","enum":["reply","messages","chat"]},"count":{"type":"integer","minimum":1}
            }), &["chat"]),
            tool("dynamic_chats", "List chats: this workflow's agents (default) or every chat of the workspace, with their computer, folder, agent, account and status. query filters by title.", json!({
                "scope":{"type":"string","enum":["workflow","all"]},"query":{"type":"string"}
            }), &[]),
            tool("dynamic_ask", "Ask the user questions without waiting: other work goes on, and the answer arrives with a later turn. Ask only what needs their decision. Each question has an id, the question, an optional header, options and multiSelect.", json!({"questions":questions()}), &["questions"]),
            tool("dynamic_note", "Write, change or delete a shared note of this workflow: decisions, conventions, progress, learnings. Notes outlive this session; a later session or agent continues from them. Omit id to add one.", json!({
                "id":{"type":"string"},"title":{"type":"string"},"text":{"type":"string"},"delete":{"type":"boolean"}
            }), &[]),
            tool("dynamic_wait", "Set a timer that wakes you at a time (until, ISO 8601) or after seconds, for example at a usage reset. End your turn after it.", json!({
                "until":{"type":"string"},"seconds":{"type":"number","minimum":1},"reason":{"type":"string"}
            }), &[]),
            tool("dynamic_screen", "Use a screen of a computer: run one of its actions (op run, action, params), or load (op load) or save (op save, key, value) its data. Build screens yourself with save_screen.", json!({
                "op":{"type":"string","enum":["run","load","save"]},"computer":{"type":"string"},"screen":{"type":"string"},
                "action":{"type":"string"},"params":{"type":"object"},"key":{"type":"string"},"value":{}
            }), &["op","screen"]),
            tool("dynamic_run_workflow", "Run another workflow as a child of this one: a saved static workflow by id with its inputs, or a child dynamic workflow with a goal of its own (title, folder and orchestrator optional). Returns its run id; with wait (default true), its result (an End step's output or the child's summary) arrives with a later turn when it ends.", json!({
                "id":{"type":"string"},"inputs":{"type":"object","additionalProperties":{"type":"string"}},
                "goal":{"type":"string"},"title":{"type":"string"},
                "folder":{"type":"object","properties":{"computer":{"type":"string"},"path":{"type":"string"}},"required":["path"],"additionalProperties":false},
                "orchestrator":agent_choice(),
                "wait":{"type":"boolean"}
            }), &[]),
            tool("dynamic_complete", "End this dynamic workflow once its goal is fully achieved and checked, with a summary of what was done and where the results are; or as failed when it cannot be achieved.", json!({
                "summary":{"type":"string","minLength":1},"status":{"type":"string","enum":["completed","failed"]}
            }), &["summary"]),
        ]);
    } else {
        // An orchestrator starts its agents with dynamic_spawn, as chats of its workflow.
        list.extend(chat_calls::tools());
    }
    list
}
pub fn codex_tools(enabled: bool, orchestrator: bool) -> Vec<Value> {
    tools(enabled, orchestrator)
        .into_iter()
        .map(|mut tool| {
            if let Some(fields) = tool.as_object_mut() {
                fields.remove("annotations");
            }
            tool["type"] = json!("function");
            tool["deferLoading"] = json!(false);
            tool
        })
        .collect()
}

/// The dynamic workflow a conversation orchestrates, as its run request names it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub run_id: String,
    pub role: String,
}
impl Binding {
    pub fn validate(&self) -> Result<(), String> {
        uuid::Uuid::parse_str(&self.run_id).map_err(|_| "Invalid dynamic workflow")?;
        if self.role != "orchestrator" {
            return Err("Invalid orchestrator role".into());
        }
        Ok(())
    }
}

/// One call, as the window that answers it receives it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub id: String,
    pub run_id: String,
    pub conversation_id: String,
    pub connection_id: Option<String>,
    pub tool: String,
    pub input: Value,
    pub mission: Option<Binding>,
}

/// What the tools act for: the saved conversation and how its calls reach the window.
#[derive(Clone)]
pub struct Context {
    pub conversation_id: String,
    pub connection_id: Option<String>,
    pub mission: Option<Binding>,
    pub emit: Arc<dyn Fn(&Call) + Send + Sync>,
    /// Whether a `chat_message` names a job of a workflow or a screen, which the reservations' broker
    /// refuses. None where no broker runs, nor an app that knows the chats.
    pub is_job: Option<IsJob>,
}
/// Whether this text names a job (`Broker::names_a_job`).
pub type IsJob = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// The tools' context for a run: a saved Claude or Codex chat with tools, whose calls reach
/// this computer's window.
pub fn context(
    app: &crate::App,
    request: &super::RunRequest,
    connection_id: Option<String>,
) -> Option<Context> {
    if !request.workflow_tools() {
        return None;
    }
    let app = app.clone();
    let broker = app
        .try_state::<Arc<crate::reservations::Broker>>()
        .map(|broker| broker.inner().clone());
    Some(Context {
        conversation_id: request.conversation_id.clone()?,
        connection_id,
        mission: request.mission.clone(),
        // The app answers them itself (workflows/calls.rs), or a window where it does not run
        // workflows.
        emit: Arc::new(move |call: &Call| {
            if app.try_state::<crate::workflows::Workflows>().is_some() {
                crate::workflows::calls::answer(&app, call.clone());
            } else {
                let _ = app.emit(EVENT, call);
            }
        }),
        is_job: broker.map(|broker| Arc::new(move |name: &str| broker.names_a_job(name)) as IsJob),
    })
}

#[derive(Clone)]
enum Wire {
    Claude {
        request: Value,
        message: Value,
    },
    /// The request's id, and the call's own, by which its item goes.
    Codex {
        id: Value,
        call: Value,
    },
}
impl Wire {
    fn respond(&self, text: &str, error: bool) -> Value {
        match self {
            Self::Claude { request, message } => {
                json!({"type":"control_response","response":{"subtype":"success","request_id":request,"response":{"mcp_response":{
                    "jsonrpc":"2.0","id":message,"result":{"isError":error,"content":[{"type":"text","text":text}]}
                }}}})
            }
            Self::Codex { id, .. } => {
                json!({"id":id,"result":{"success":!error,"contentItems":[{"type":"inputText","text":text}]}})
            }
        }
    }
}
struct Pending {
    call: Call,
    wire: Wire,
    sending: bool,
}
struct Run {
    connection: Option<String>,
    calls: HashMap<String, Pending>,
    tx: mpsc::UnboundedSender<Delivery>,
    active: bool,
}
#[derive(Clone, Default)]
pub struct Hub(Arc<Mutex<HashMap<String, Run>>>);
pub struct Delivery {
    pub payload: Value,
    id: String,
    ack: oneshot::Sender<Result<(), String>>,
}
pub struct Session {
    hub: Hub,
    run_id: String,
    pub rx: mpsc::UnboundedReceiver<Delivery>,
    context: Option<Context>,
    /// The parent assistant's calls, by Claude's tool use id, with their tool and input.
    registered: HashMap<String, (String, Value)>,
}

impl Hub {
    pub fn open(&self, run_id: &str, connection: Option<String>) -> Session {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut runs) = self.0.lock() {
            runs.insert(
                run_id.into(),
                Run {
                    connection,
                    calls: HashMap::new(),
                    tx,
                    active: true,
                },
            );
        }
        Session {
            hub: self.clone(),
            run_id: run_id.into(),
            rx,
            context: None,
            registered: HashMap::new(),
        }
    }
    /// The window's answer to a call, delivered to the CLI that waits for it.
    pub async fn answer(
        &self,
        run_id: &str,
        connection: Option<&str>,
        id: &str,
        text: String,
        error: bool,
    ) -> Result<(), String> {
        let rx = {
            let mut runs = self
                .0
                .lock()
                .map_err(|_| "Workflow calls are unavailable.")?;
            let run = runs
                .get_mut(run_id)
                .filter(|r| r.active)
                .ok_or("This reply is no longer waiting for the workflow.")?;
            if run.connection.as_deref() != connection {
                return Err("This call belongs to another connection.".into());
            }
            let pending = run
                .calls
                .get_mut(id)
                .filter(|p| !p.sending)
                .ok_or("This call is no longer waiting.")?;
            let (ack, rx) = oneshot::channel();
            run.tx
                .send(Delivery {
                    payload: pending.wire.respond(&text, error),
                    id: id.into(),
                    ack,
                })
                .map_err(|_| "The reply is no longer waiting.")?;
            pending.sending = true;
            rx
        };
        rx.await
            .map_err(|_| "The reply ended before the answer reached it.".to_string())?
    }
    /// Calls still waiting for this computer's window, which a reloaded window answers.
    pub fn pending(&self) -> Vec<Call> {
        self.0
            .lock()
            .map(|runs| {
                runs.values()
                    .filter(|r| r.active)
                    .flat_map(|r| {
                        r.calls
                            .values()
                            .filter(|p| !p.sending)
                            .map(|p| p.call.clone())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Session {
    pub fn attach(&mut self, context: Option<Context>) {
        self.context = context;
    }
    fn allowed(&self, name: &str) -> bool {
        let orchestrates = self.context.as_ref().is_some_and(|c| c.mission.is_some());
        GENERAL.contains(&name)
            || [time_report::NAME, MESSAGE].contains(&name)
            || (DYNAMIC.contains(&name) == orchestrates)
    }
    /// Whether a `chat_message` is for a chat, which the app finds by its name among all the user's
    /// (started_chats/rest.rs). Asking one to hand over what it holds is the reservations' broker's alone,
    /// and so is what an orchestrator writes, to whoever replies, but for an answer.
    fn for_a_chat(&self, args: &Value) -> bool {
        let answers = args["answers"].is_u64();
        let context = self.context.as_ref();
        let Some(context) = context.filter(|c| c.mission.is_none() || answers) else {
            return false;
        };
        args["hand_over"] != true
            && args["chat"].as_str().is_some_and(|chat| {
                let is_job = context.is_job.as_ref();
                !chat.trim().is_empty() && is_job.is_some_and(|is_job| !is_job(chat))
            })
    }
    /// Hands a call to the window, or returns the refusal the CLI gets at once.
    fn forward(&mut self, name: &str, input: &Value, wire: Wire) -> Option<Value> {
        let Some(context) = self.context.clone() else {
            return Some(wire.respond(
                "Workflows are available in saved Claude and Codex conversations with tools.",
                true,
            ));
        };
        if !self.allowed(name) {
            return Some(wire.respond(
                if DYNAMIC.contains(&name) {
                    "Only a dynamic workflow's orchestrator uses these tools."
                } else {
                    "An orchestrator starts its agents with dynamic_spawn."
                },
                true,
            ));
        }
        let call = Call {
            id: uuid::Uuid::new_v4().to_string(),
            run_id: self.run_id.clone(),
            conversation_id: context.conversation_id.clone(),
            connection_id: context.connection_id.clone(),
            tool: name.into(),
            input: input.clone(),
            mission: context.mission.clone(),
        };
        let Ok(mut runs) = self.hub.0.lock() else {
            return Some(wire.respond("Workflow calls are unavailable.", true));
        };
        let Some(run) = runs.get_mut(&self.run_id).filter(|r| r.active) else {
            return Some(wire.respond("This reply is ending.", true));
        };
        run.calls.insert(
            call.id.clone(),
            Pending {
                call: call.clone(),
                wire,
                sending: false,
            },
        );
        drop(runs);
        (context.emit)(&call);
        None
    }
    /// Claude reports the parent's tool calls before the SDK asks this server to run them.
    pub fn observe_claude(&mut self, value: &Value) {
        if value["type"] != "assistant" || !value["parent_tool_use_id"].is_null() {
            return;
        }
        for block in value["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] != "tool_use" {
                continue;
            }
            let name = block["name"]
                .as_str()
                .and_then(|name| name.strip_prefix("mcp__agent_studio__"))
                .filter(|name| known(name));
            if let (Some(name), Some(id)) = (name, block["id"].as_str()) {
                self.registered
                    .insert(id.into(), (name.into(), block["input"].clone()));
            }
        }
    }
    /// A Claude SDK call of a workflow tool: `Some(None)` once handed to the window, which
    /// answers later, `Some(Some(refusal))` at once, `None` for other requests.
    pub fn claude(&mut self, value: &Value) -> Option<Option<Value>> {
        let r = &value["request"];
        let m = &r["message"];
        if r["subtype"] != "mcp_message"
            || r["server_name"] != "agent_studio"
            || m["method"] != "tools/call"
        {
            return None;
        }
        let name = m["params"]["name"].as_str()?;
        let args = &m["params"]["arguments"];
        let wire = Wire::Claude {
            request: value["request_id"].clone(),
            message: m["id"].clone(),
        };
        // It acts for the conversation, its sub-agents included, as the reservations' tools do.
        if name == MESSAGE {
            return self
                .for_a_chat(args)
                .then(|| self.forward(name, args, wire));
        }
        if !known(name) {
            return None;
        }
        let call = self
            .registered
            .iter()
            .find(|(_, (tool, input))| tool == name && input == args)
            .map(|(id, _)| id.clone());
        let Some(call) = call else {
            return Some(Some(wire.respond(
                &format!("Only a registered parent-conversation {name} call reaches workflows."),
                true,
            )));
        };
        self.registered.remove(&call);
        Some(self.forward(name, args, wire))
    }
    /// A Codex dynamic tool call of a workflow tool, answered like Claude's.
    pub fn codex(&mut self, value: &Value, root: &str) -> Option<Option<Value>> {
        if value["method"] != "item/tool/call" {
            return None;
        }
        let p = &value["params"];
        let name = p["tool"].as_str()?;
        let wire = Wire::Codex {
            id: value["id"].clone(),
            call: p["callId"].clone(),
        };
        if name == MESSAGE {
            return (super::codex_chat::own_namespace(&p["namespace"])
                && self.for_a_chat(&p["arguments"]))
            .then(|| self.forward(name, &p["arguments"], wire));
        }
        if !known(name) {
            return None;
        }
        if root.is_empty()
            || p["threadId"] != root
            || !super::codex_chat::own_namespace(&p["namespace"])
        {
            return Some(Some(
                wire.respond("Workflows are used by the parent conversation.", true),
            ));
        }
        Some(self.forward(name, &p["arguments"], wire))
    }
    /// Reads a notification of this reply's Codex app-server for the calls Codex gave up, as when
    /// the cell that made one ended (`reservations::tools::CodexWait`): each is forgotten, so that
    /// the window's answer to it is refused rather than lost, and what a wait brought reaches the
    /// agent another way.
    pub fn codex_seen(&self, value: &Value) {
        let params = &value["params"];
        let method = value["method"].as_str().unwrap_or_default();
        let resolved = method == "serverRequest/resolved";
        let ended = method == "item/completed" && params["item"]["type"] == "dynamicToolCall";
        if !resolved && !ended {
            return;
        }
        let Ok(mut runs) = self.hub.0.lock() else {
            return;
        };
        let Some(run) = runs.get_mut(&self.run_id) else {
            return;
        };
        run.calls.retain(|_, pending| match &pending.wire {
            Wire::Codex { id, call } if !pending.sending => {
                !(resolved && *id == params["requestId"])
                    && !(ended && !call.is_null() && *call == params["item"]["id"])
            }
            _ => true,
        });
    }
    /// Whether a call of this reply waits for a run's or a chat's end, which `end_waits` ends.
    pub fn waits(&self) -> bool {
        self.hub.0.lock().is_ok_and(|runs| {
            runs.get(&self.run_id).is_some_and(|run| {
                run.active
                    && run.calls.values().any(|pending| {
                        !pending.sending && waits_for_end(&pending.call.tool, &pending.call.input)
                    })
            })
        })
    }
    /// A message reached the reply: calls waiting for a run's or a chat's end answer at once, with
    /// the `message` itself where nothing else hands it over, so the agent reads it now, and waits
    /// again when it still needs what they waited for. The window's answer to them later is
    /// refused.
    pub fn end_waits(&self, writer: Writer, message: Option<&str>) {
        let Ok(mut runs) = self.hub.0.lock() else {
            return;
        };
        let Some(run) = runs.get_mut(&self.run_id).filter(|r| r.active) else {
            return;
        };
        for (id, pending) in run.calls.iter_mut() {
            if pending.sending || !waits_for_end(&pending.call.tool, &pending.call.input) {
                continue;
            }
            // Nobody waits for the delivery's acknowledgement: the call simply ends.
            let (ack, _) = oneshot::channel();
            let mut text = wait_interrupted(&pending.call.tool, writer);
            if let Some(message) = message {
                text = format!("{text}\n\n{message}");
            }
            let delivery = Delivery {
                payload: pending.wire.respond(&text, false),
                id: id.clone(),
                ack,
            };
            if run.tx.send(delivery).is_ok() {
                pending.sending = true;
            }
        }
    }
    pub fn can_deliver(&self, delivery: &Delivery) -> bool {
        self.hub.0.lock().is_ok_and(|runs| {
            runs.get(&self.run_id)
                .is_some_and(|r| r.active && r.calls.get(&delivery.id).is_some_and(|p| p.sending))
        })
    }
    pub fn delivered(&self, delivery: Delivery, result: Result<(), String>) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                if result.is_ok() {
                    run.calls.remove(&delivery.id);
                } else if let Some(pending) = run.calls.get_mut(&delivery.id) {
                    pending.sending = false;
                }
            }
        }
        let _ = delivery.ack.send(result);
    }
    /// The reply ended: calls still waiting go unanswered, and late answers are refused.
    pub fn close(&self) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                run.active = false;
                run.calls.clear();
            }
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
        if let Ok(mut runs) = self.hub.0.lock() {
            runs.remove(&self.run_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_session(hub: &Hub, mission: bool) -> (Session, Arc<Mutex<Vec<Call>>>) {
        let calls = Arc::new(Mutex::new(vec![]));
        let seen = calls.clone();
        let mut session = hub.open("run-1", None);
        session.attach(Some(Context {
            conversation_id: "11111111-1111-4111-8111-111111111111".into(),
            connection_id: None,
            mission: mission.then(|| Binding {
                run_id: "22222222-2222-4222-8222-222222222222".into(),
                role: "orchestrator".into(),
            }),
            emit: Arc::new(move |call: &Call| seen.lock().unwrap().push(call.clone())),
            // A workflow's command is called "Build it".
            is_job: Some(Arc::new(|name: &str| name == "Build it")),
        }));
        (session, calls)
    }
    fn control(name: &str, input: Value) -> Value {
        json!({"type":"control_request","request_id":"request-1","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":name,"arguments":input}}}})
    }
    fn tool_use(name: &str, input: Value, parent: Value) -> Value {
        json!({"type":"assistant","parent_tool_use_id":parent,"message":{"content":[{"type":"tool_use","id":"t1","name":format!("mcp__agent_studio__{name}"),"input":input}]}})
    }

    #[test]
    fn tools_are_listed_for_saved_chats_and_dynamic_tools_for_orchestrators() {
        assert!(tools(false, true).is_empty());
        let names = |list: Vec<Value>| {
            list.iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        // A chat starts other chats itself; an orchestrator starts its agents as its workflow's.
        // Both read where time went.
        let general = [&GENERAL[..], &[time_report::NAME]].concat();
        assert_eq!(
            names(tools(true, false)),
            [&general[..], &chat_calls::NAMES[..]].concat()
        );
        assert_eq!(
            names(tools(true, true)),
            [&general[..], &DYNAMIC[..]].concat()
        );
        let save = tools(true, false)[2]["description"]
            .as_str()
            .unwrap()
            .to_string();
        // It documents every step and trigger, those that follow things up over runs included.
        for part in [
            "screenAction",
            "- command:",
            "watch: watch {",
            "overlap parallel|skip|queue",
            "chatKey",
            "{{trigger.previous}}",
            "X-Hub-Signature-256",
        ] {
            assert!(save.contains(part), "{part}");
        }
        for tool in codex_tools(true, true) {
            assert_eq!(tool["type"], "function");
        }
        assert!(Binding {
            run_id: "x".into(),
            role: "orchestrator".into()
        }
        .validate()
        .is_err());
    }

    #[tokio::test]
    async fn a_registered_parent_call_reaches_the_window_and_its_answer_the_cli() {
        let hub = Hub::default();
        let (mut session, calls) = open_session(&hub, false);
        // An unregistered call and a sub-agent's call are refused.
        let refused = session
            .claude(&control("workflow_list", json!({})))
            .unwrap()
            .unwrap();
        assert_eq!(
            refused["response"]["response"]["mcp_response"]["result"]["isError"],
            true
        );
        session.observe_claude(&tool_use("workflow_list", json!({}), json!("child")));
        assert!(session.registered.is_empty());
        // Other servers and tools belong to their own handlers.
        assert!(session.claude(&control("visualize", json!({}))).is_none());
        session.observe_claude(&tool_use("workflow_list", json!({}), Value::Null));
        assert!(session
            .claude(&control("workflow_list", json!({})))
            .unwrap()
            .is_none());
        let call = calls.lock().unwrap()[0].clone();
        assert_eq!(call.tool, "workflow_list");
        assert_eq!(hub.pending().len(), 1);
        let answer = {
            let hub = hub.clone();
            let id = call.id.clone();
            tokio::spawn(async move { hub.answer("run-1", None, &id, "[]".into(), false).await })
        };
        let delivery = session.rx.recv().await.unwrap();
        assert!(session.can_deliver(&delivery));
        assert_eq!(
            delivery.payload["response"]["response"]["mcp_response"]["result"]["content"][0]
                ["text"],
            "[]"
        );
        assert_eq!(delivery.payload["response"]["request_id"], "request-1");
        session.delivered(delivery, Ok(()));
        answer.await.unwrap().unwrap();
        assert!(hub.pending().is_empty());
        // A second answer to the same call is refused.
        assert!(hub
            .answer("run-1", None, &call.id, "again".into(), false)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn dynamic_tools_answer_only_an_orchestrator() {
        let hub = Hub::default();
        let (mut session, calls) = open_session(&hub, false);
        let value = json!({"id":4,"method":"item/tool/call","params":{"threadId":"root","tool":"dynamic_state","arguments":{}}});
        let refusal = session.codex(&value, "root").unwrap().unwrap();
        assert_eq!(refusal["result"]["success"], false);
        drop(session);
        let (mut orchestrator, calls_2) = open_session(&Hub::default(), true);
        assert!(orchestrator.codex(&value, "root").unwrap().is_none());
        assert_eq!(calls_2.lock().unwrap()[0].tool, "dynamic_state");
        // A child thread's call is refused.
        let child = json!({"id":5,"method":"item/tool/call","params":{"threadId":"child","tool":"workflow_list","arguments":{}}});
        assert_eq!(
            orchestrator.codex(&child, "root").unwrap().unwrap()["result"]["success"],
            false
        );
        assert!(calls.lock().unwrap().is_empty());
        // A call from Agent Studio's namespace, where an ordinary chat finds the workflow tools,
        // reaches the window; another namespace's does not.
        let namespaced = |namespace: &str| json!({"id":6,"method":"item/tool/call","params":{"threadId":"root","namespace":namespace,"tool":"workflow_list","arguments":{}}});
        let (mut chat, calls_3) = open_session(&Hub::default(), false);
        assert!(chat
            .codex(&namespaced(super::super::codex_chat::NAMESPACE), "root")
            .unwrap()
            .is_none());
        assert_eq!(calls_3.lock().unwrap()[0].tool, "workflow_list");
        assert_eq!(
            chat.codex(&namespaced("mcp"), "root").unwrap().unwrap()["result"]["success"],
            false
        );
    }

    #[tokio::test]
    async fn a_message_ends_a_wait_for_a_run_and_refuses_the_window_s_late_answer() {
        let hub = Hub::default();
        let (mut session, calls) = open_session(&hub, false);
        session.observe_claude(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[
            {"type":"tool_use","id":"t-wait","name":"mcp__agent_studio__workflow_status","input":{"id":"r","wait":true}},
            {"type":"tool_use","id":"t-list","name":"mcp__agent_studio__workflow_list","input":{}}
        ]}}));
        let request = |id: &str, name: &str, input: Value| json!({"type":"control_request","request_id":id,"request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":name,"arguments":input}}}});
        assert!(session
            .claude(&request(
                "wait-request",
                "workflow_status",
                json!({"id":"r","wait":true})
            ))
            .unwrap()
            .is_none());
        assert!(session
            .claude(&request("list-request", "workflow_list", json!({})))
            .unwrap()
            .is_none());
        let wait = calls.lock().unwrap()[0].clone();
        assert!(waits_for_end(&wait.tool, &wait.input));
        assert!(!waits_for_end("workflow_status", &json!({"id":"r"})));
        assert!(session.waits());
        session.end_waits(Writer::User, None);
        assert!(!session.waits());
        let delivery = session.rx.recv().await.unwrap();
        assert!(session.can_deliver(&delivery));
        assert_eq!(delivery.payload["response"]["request_id"], "wait-request");
        assert_eq!(
            delivery.payload["response"]["response"]["mcp_response"]["result"]["content"][0]
                ["text"],
            wait_interrupted("workflow_status", Writer::User)
        );
        session.delivered(delivery, Ok(()));
        // Only the wait ended: the list call still waits for the window, which a second message
        // leaves alone.
        session.end_waits(Writer::User, None);
        assert!(session.rx.try_recv().is_err());
        assert_eq!(hub.pending().len(), 1);
        assert_eq!(hub.pending()[0].tool, "workflow_list");
        assert!(hub
            .answer("run-1", None, &wait.id, "ended".into(), false)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn a_wait_for_started_chats_ends_with_a_message_and_says_their_replies_still_come() {
        let hub = Hub::default();
        let (mut session, calls) = open_session(&hub, false);
        let wait = json!({"chats":["c1"]});
        session.observe_claude(&tool_use(chat_calls::WAIT, wait.clone(), Value::Null));
        assert!(session
            .claude(&control(chat_calls::WAIT, wait))
            .unwrap()
            .is_none());
        assert_eq!(calls.lock().unwrap()[0].tool, chat_calls::WAIT);
        // It waits, so a steer or another chat's message ends it at once, the message with it.
        assert!(session.waits());
        session.end_waits(Writer::Chat, Some("Main moved."));
        let delivery = session.rx.recv().await.unwrap();
        let text = delivery.payload["response"]["response"]["mcp_response"]["result"]["content"][0]
            ["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            text.contains("the chats go on")
                && text.contains("chat_wait again")
                && text.contains("come back to you by themselves")
                && text.ends_with("\n\nMain moved."),
            "{text}"
        );
        assert!(!text.contains("workflow_status"));
        // A sub-agent's call, or an orchestrator's, starts no chat.
        session.observe_claude(&tool_use(
            chat_calls::START,
            json!({"title":"Review","message":"Read it."}),
            json!("child"),
        ));
        let refused = session
            .claude(&control(
                chat_calls::START,
                json!({"title":"Review","message":"Read it."}),
            ))
            .unwrap()
            .unwrap();
        assert_eq!(
            refused["response"]["response"]["mcp_response"]["result"]["isError"],
            true
        );
        let (mut orchestrator, _) = open_session(&Hub::default(), true);
        let call = json!({"id":4,"method":"item/tool/call","params":{"threadId":"root","tool":chat_calls::START,"arguments":{}}});
        let refusal = orchestrator.codex(&call, "root").unwrap().unwrap();
        assert!(refusal["result"]["contentItems"][0]["text"]
            .as_str()
            .unwrap()
            .contains("dynamic_spawn"));
    }

    #[tokio::test]
    async fn a_message_for_a_chat_goes_to_the_app_which_knows_all_their_names() {
        let (mut session, calls) = open_session(&Hub::default(), false);
        let message = |chat: &str| json!({"chat":chat,"message":"Go on."});
        // The reservations' broker says that a job reads none.
        assert!(session
            .claude(&control(MESSAGE, message("Build it")))
            .is_none());
        // It takes a request to hand over what a chat holds, whoever it names.
        assert!(session
            .claude(&control(
                MESSAGE,
                json!({"chat":"Review","message":"Hand over.","hand_over":true})
            ))
            .is_none());
        assert!(calls.lock().unwrap().is_empty());
        // Any other goes to the app, from a sub-agent too.
        assert!(session
            .claude(&control(MESSAGE, message("Review")))
            .unwrap()
            .is_none());
        let call = calls.lock().unwrap()[0].clone();
        assert_eq!(
            (call.tool.as_str(), &call.input["chat"]),
            (MESSAGE, &json!("Review"))
        );
        let codex = |namespace: Value| json!({"id":6,"method":"item/tool/call","params":{"threadId":"root","namespace":namespace,"tool":MESSAGE,"arguments":message("Review")}});
        assert!(session
            .codex(&codex(json!(super::super::codex_chat::NAMESPACE)), "root")
            .unwrap()
            .is_none());
        assert!(session.codex(&codex(json!("mcp")), "root").is_none());
        assert_eq!(calls.lock().unwrap().len(), 2);
        // An orchestrator writes to whoever replies here, and answers one that may have ended its reply.
        let (mut session, calls) = open_session(&Hub::default(), true);
        let mut answer = message("Review");
        assert!(session.claude(&control(MESSAGE, answer.clone())).is_none());
        answer["answers"] = 7.into();
        assert!(session.claude(&control(MESSAGE, answer)).unwrap().is_none());
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_call_codex_gave_up_refuses_the_window_s_answer() {
        let hub = Hub::default();
        let (mut session, calls) = open_session(&hub, false);
        let wait = |id: u64, call: &str| json!({"id":id,"method":"item/tool/call","params":{"threadId":"root","callId":call,"tool":chat_calls::WAIT,"arguments":{}}});
        for (id, call) in [(7, "a"), (8, "b"), (9, "c")] {
            assert!(session.codex(&wait(id, call), "root").unwrap().is_none());
        }
        let ids: Vec<String> = calls.lock().unwrap().iter().map(|c| c.id.clone()).collect();
        // The cell that made the first ended, and the second's own item ended without an answer.
        session.codex_seen(
            &json!({"method":"serverRequest/resolved","params":{"threadId":"root","requestId":7}}),
        );
        session.codex_seen(&json!({"method":"item/completed","params":{"threadId":"root","item":{"type":"dynamicToolCall","id":"b"}}}));
        session.codex_seen(&json!({"method":"item/completed","params":{"threadId":"root","item":{"type":"commandExecution","id":"c"}}}));
        assert_eq!(hub.pending().len(), 1);
        for id in &ids[..2] {
            assert!(hub
                .answer("run-1", None, id, "ended".into(), false)
                .await
                .is_err());
        }
        // The one still waiting hears it, and Codex's word that it did changes nothing.
        let answer = {
            let (hub, id) = (hub.clone(), ids[2].clone());
            tokio::spawn(async move { hub.answer("run-1", None, &id, "ended".into(), false).await })
        };
        let delivery = session.rx.recv().await.unwrap();
        session.codex_seen(
            &json!({"method":"serverRequest/resolved","params":{"threadId":"root","requestId":9}}),
        );
        assert!(session.can_deliver(&delivery));
        session.delivered(delivery, Ok(()));
        answer.await.unwrap().unwrap();
    }

    #[test]
    fn a_run_s_status_can_wait_for_its_end() {
        let tools = tools(true, false);
        let status = tools
            .iter()
            .find(|t| t["name"] == "workflow_status")
            .unwrap();
        assert_eq!(
            status["inputSchema"]["properties"]["wait"]["type"],
            "boolean"
        );
        // The tools that start runs, and the guidance every chat reads, say how to wait.
        for name in ["workflow_run", "dynamic_start"] {
            let tool = tools.iter().find(|t| t["name"] == name).unwrap();
            assert!(tool["description"].as_str().unwrap().contains("wait: true"));
        }
        assert!(GUIDANCE.contains("workflow_status with its id and wait: true"));
    }

    #[test]
    fn an_agent_pauses_resumes_and_stops_runs_and_workflows_itself() {
        // Requested 2026-12-19, after an agent told the user only the app's buttons could stop or
        // pause a run, and asked them to.
        let tools = tools(true, false);
        let control = tools
            .iter()
            .find(|t| t["name"] == "workflow_control")
            .unwrap();
        let schema = &control["inputSchema"];
        assert_eq!(schema["required"], json!(["id", "action"]));
        assert_eq!(
            schema["properties"]["action"]["enum"],
            json!(["pause", "resume", "stop"])
        );
        let description = control["description"].as_str().unwrap();
        for part in ["A run", "A saved workflow", "for good", "its triggers"] {
            assert!(description.contains(part), "{part}");
        }
        // Every chat's guidance names it, so no agent asks the user to press the buttons.
        assert!(GUIDANCE
            .contains("Pause, resume or stop a run or a workflow yourself with workflow_control"));
        assert!(known("workflow_control") && !DYNAMIC.contains(&"workflow_control"));
    }

    #[tokio::test]
    async fn a_closed_reply_refuses_late_answers() {
        let hub = Hub::default();
        let (mut session, calls) = open_session(&hub, false);
        session.observe_claude(&tool_use("workflow_list", json!({}), Value::Null));
        session.claude(&control("workflow_list", json!({})));
        let id = calls.lock().unwrap()[0].id.clone();
        assert_eq!(hub.pending().len(), 1);
        session.close();
        assert!(hub
            .answer("run-1", None, &id, "x".into(), false)
            .await
            .is_err());
        assert!(hub.pending().is_empty());
    }
}
