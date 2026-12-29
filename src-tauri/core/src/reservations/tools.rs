//! The tools chats coordinate this computer with (`pc_status`, `pc_reserve`, `pc_wait`,
//! `pc_release`, `pc_land`, `pc_stop` and `chat_message`), as SDK tools of Claude's agent_studio server and
//! Codex dynamic tools, and the hooks Claude chats run around their calls: the gate before each
//! command (`GATE`), which refuses other chats' commands while one holds the computer, and the
//! delivery of messages after each call (`MESSAGES`). The tools act for the conversation whose
//! CLI calls them, its sub-agents included, since a sub-agent may measure too; messages are for
//! the conversation's own agent. `pc_wait` waits as long as the computer stays reserved, so every
//! answer goes back through `Session::rx`, which the reply's loop writes to the CLI, and never
//! holds up the loop meanwhile.
use super::Broker;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

pub const STATUS: &str = "pc_status";
pub const RESERVE: &str = "pc_reserve";
pub const WAIT: &str = "pc_wait";
pub const RELEASE: &str = "pc_release";
pub const LAND: &str = "pc_land";
pub const STOP: &str = "pc_stop";
pub const MESSAGE: &str = "chat_message";
pub const NAMES: [&str; 7] = [STATUS, RESERVE, WAIT, RELEASE, LAND, STOP, MESSAGE];
/// The hook callback that holds other chats' commands.
const GATE: &str = "studio-pc-gate";
/// The hook callback that hands a chat the messages other chats sent it.
const MESSAGES: &str = "studio-pc-messages";
/// How long the CLI waits for the gate, which a running reply answers at once. Claude Code refuses
/// the call once this passes, so a process parked between replies answers a turn of its own with
/// no opinion from its output reader (`pool::Lent`), and the turn's commands go ahead.
const GATE_TIMEOUT_SECONDS: u64 = 30;
/// How long the CLI waits for messages after a call, which a running reply also answers at once.
const MESSAGES_TIMEOUT_SECONDS: u64 = 10;

pub const GUIDANCE: &str = "Chats run side by side on this computer. To measure performance, reserve it with pc_reserve, and to land on a main branch, use pc_land or pc_reserve with landing: true, reading their descriptions first (Claude: mcp__agent_studio__pc_reserve, mcp__agent_studio__pc_land); never reserve the computer for ordinary builds, tests or runs. When a command or MCP tool call of yours is refused because another chat reserved the computer, or a build because the builds running leave no room for it, call pc_wait, then run it again. When another chat asks you to hand over what you hold, finish what you need, then call pc_release. chat_message writes to another chat, and pc_status shows what runs on the computer now.";

/// What a Claude session begun before chats could reserve this computer (Agent Studio 1.4.0)
/// reads once, with its next reply's context (`Session::reservations_rule_changed`): its process
/// has the tools, but its first message never named them, and a system prompt cannot reach it,
/// since Claude Code keeps the one a session started with. A Codex thread keeps the tools it
/// started with, so one begun before has none to hear of.
pub fn guidance_added() -> String {
    format!("Agent Studio added this guidance after this conversation began: {GUIDANCE}")
}

const STATUS_DESCRIPTION: &str = "Show whether this computer is reserved for a performance measurement and by which chat, what other chats run on it now (commands and background work, and whether each finishes by itself), the programs chats left running outside their CLIs (editors, games, servers) with their program numbers, and the computer's busiest and largest programs with whose they are: a chat's, Agent Studio's, the system's, or the user's own (\"yours\"). Chats are named by title and id. Call it before pc_reserve.";
const RESERVE_DESCRIPTION: &str = "Reserve this computer for a performance measurement (a benchmark, profiling or a timing run) so that no other chat's work disturbs it. Chats otherwise work side by side: reserve only to measure performance, never for an ordinary build, test or game run. Reserve late: build, cook, stage and prepare everything first, and call pc_status: if programs the user started (\"yours\") use much CPU or memory, ask the user with studio_ask_user whether to close them or measure anyway, before reserving, so that no chat waits on the answer. Reserve once for a whole series of measured runs (five on/off pairs are one reservation), so the wait for other chats' work is paid once. With scope: \"gpu\", reserve GPU work alone, for a measurement that reads only the GPU, such as frame times or a GPU capture: then only other chats' games, editors, browser tests and MCP tool calls of programs here keep your window closed or wait, and their builds and headless tests run on beside it. Your window opens at the first moment no other chat runs heavy work; until then other chats work on, and only after a few minutes without such a moment do their new commands and MCP tool calls wait, except light commands such as git status, while what they already run finishes first. Programs chats left running, such as an editor or a game, keep running: stop those of chats that are not replying with pc_stop, and ask a replying chat that still works with one to hand it over with chat_message and hand_over: true, which your window then waits for. Then call pc_wait, which returns once the window opens, or after 10 minutes of holding the others' new work with the window still closed, saying what it waits for, so you wait again or release; run the series at once (warm up, run several times), call pc_release right after the last run, and read logs, analyze and write up afterwards, since other chats wait until you release. Give every measured run an end of its own, about a minute after it should be over, and start each as a call of its own: one that hung kept eight chats waiting for hours. Reservations take turns, and one ends by itself when this reply ends.\nWith name or landing, reserve a thing instead of the computer, one chat at a time, across your calls: name holds anything else, such as a shared folder or an editor that holds a project's assets, and landing: true holds the landing turn of the repository this chat's folder belongs to, every checkout and worktree of it alike. Take the landing turn once the full pipeline passed on your branch merged with a freshly fetched main branch, not before it: under the turn, fetch again and push at once if the main branch has not moved, or merge what came and run again the checks it could affect, then push; release it with pc_release and landing: true right after the push, so chats land one at a time and none waits through another's whole pipeline. When another chat holds it, call pc_wait: it returns once your turn comes. A turn holds nothing else: other chats' commands still run. While you hold it, Git's landing steps (add, commit, fetch, merge, pull and push) run even when another chat measures this computer. It outlives this reply by a few minutes, for this chat's next reply to take on (a message the user sends ends a reply), and when work this chat runs under it, such as a build or a test run, uses no CPU for 10 minutes you hear it may have stalled, and after 20 the turn goes to the next chat in line, if one waits.";
const WAIT_DESCRIPTION: &str = "Wait for this computer, as long as it takes. When this chat holds a reservation, it returns once its window opens: no other chat runs busy work then, at most idle work, such as a watcher between its checks. While your reservation holds other chats' new work and its window has not opened, it also returns every 10 minutes with what the window still waits for: call pc_wait again to keep waiting, or pc_release if the measurement can wait, and the other chats go on. When a build of yours was refused because the builds running leave no room for it, it returns once a build slot is free for it, when this chat asked for a named reservation or a landing turn another chat holds, once its turn comes, and when this chat's branch is on a merge train (pc_land), once it landed or came back with the reason. Otherwise it returns once no other chat holds the computer: call it when a command or MCP tool call of yours was refused because another chat reserved the computer, then run it again. A message from another chat ends the wait early: read it, then call pc_wait again if you still must wait.";
/// What Codex reads of `pc_wait` besides, in a thread whose `pc_wait` its code mode calls from a
/// cell, which yields while the agent goes on working, and that ends the wait (`CodexWait`). A
/// thread that calls it directly (`codex_chat::WAITS_NAMESPACE`) reads what Claude reads.
const CODEX_WAIT: &str = " It waits only while you do nothing else: another call or an answer of yours while it runs ends it, saying where this chat stands, so call it once nothing is left to do but what waits, and wait for its answer.";
/// What a Codex agent that went on working beside its `pc_wait` hears, before where its chat
/// stands (`Broker::went_on_status`). What comes for it later it hears as a message with its next
/// tool call (`Broker::grant_news`).
const WENT_ON: &str =
    "This wait ended: you went on working beside it, and pc_wait waits only while you do nothing else.";
const RELEASE_DESCRIPTION: &str = "End this chat's reservation of the computer right after the last measured run, before reading logs or writing up, so other chats go on. Returns a report: what kept the window closed and for how long, other chats' work that ran while it was open, how busy the computer was (this chat's processes apart from everything else, with the busiest other programs and whose they are), whether the measurement ran beside other heavy work and whose (a chat, Claude Code or Codex outside Agent Studio, the system or the user's programs), and how long other chats waited because of it. Read it before trusting the numbers: when its Measurement line says it ran beside other heavy work, tell the user and offer to measure again. With name or landing: true, release that named reservation or landing turn instead, right after you are done with it (a landing turn right after the push); without them, a chat that holds no reservation of the computer releases its named ones. When the chat holding the computer asked this chat to hand over what it holds, pc_release hands over instead: Agent Studio closes the programs this chat left running, and its commands and MCP tool calls wait until that measurement ends.";
const LAND_DESCRIPTION: &str = "Land this chat's branch on its repository's main branch through the repository's merge train, instead of a landing turn, when the repository has one (.agent-studio/train.json in its main checkout; otherwise this says so, and you land with pc_reserve and landing: true). Call it once your branch, merged with a freshly fetched main branch, passed your own pipeline and is committed: the car carries the commit the branch's head is on now. The branch is the one checked out where this chat works now, a worktree it entered included, when that is in this chat's repository, else in its folder; path names another checkout or worktree. The train merges the cars queued, up to a few at a time, onto a fresh main branch, runs the repository's pipeline once, pushes and brings the main checkout up to date; a car that conflicts or breaks the pipeline comes back with the reason and its log, and the others land. Then call pc_wait: it returns once yours landed or came back. Calling it again after a new commit brings a waiting car up to date; pc_release with landing: true takes a car that has not left yet off the train. A car needs no running reply: what became of it reaches this chat with its next tool call.";
const STOP_DESCRIPTION: &str = "Stop programs a chat left running on this computer outside its CLI, such as an editor, a game or a server, by the program numbers pc_status lists for it, and with background: true the background work its CLI keeps. Only for a chat that is not replying now, or this chat's own programs: ask a replying chat to hand over instead, with chat_message and hand_over: true. A program with a window is asked to close as its close button asks, so it may still ask about unsaved work; one without a window is ended. Programs the user started are never a chat's: ask the user about those.";
const MESSAGE_DESCRIPTION: &str = "Send a message to another chat replying on this computer, to coordinate your work on it: another agent reads it, not the user, with its next tool call, or at once while it only waits. With hand_over: true, the chat holding the computer for a measurement asks that chat to hand over what it holds, such as an editor it still works with: that chat's commands and MCP tool calls run again until it hands over with pc_release, and your window waits until it does or its reply ends; Agent Studio then closes the programs it left running. Name the chat by its title or its id, as pc_status names it. A chat you started with chat_start takes a message while idle too, as its next one, and its reply comes back to you as its first does: account, model and reasoning then change what it goes on with, such as another account once its own reached a usage limit.";

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({"name":name,"description":description,"inputSchema":{
        "type":"object","properties":properties,"required":required,"additionalProperties":false
    }})
}

/// The tools of Claude's agent_studio server.
pub fn tools() -> Vec<Value> {
    let mut wait = tool(WAIT, WAIT_DESCRIPTION, json!({}), &[]);
    // A refused command names this tool: it must be at hand, not behind a tool search.
    wait["_meta"] = json!({"anthropic/alwaysLoad": true});
    let chat = json!({"type":"string","minLength":1,"description":"The chat, by its title or its id as pc_status names it."});
    vec![
        tool(STATUS, STATUS_DESCRIPTION, json!({}), &[]),
        tool(
            RESERVE,
            RESERVE_DESCRIPTION,
            json!({
                "purpose":{"type":"string","minLength":1,"description":"What you will measure, or do with what you reserve, in a few words, such as \"Benchmark of chunk meshing, Development build\" or \"Final pipeline and push\"."},
                "minutes":{"type":"number","exclusiveMinimum":0,"description":"About how many minutes the measurement takes once its window opens."},
                "scope":{"type":"string","enum":["computer","gpu"],"description":"What the measurement reserves: the whole computer (the default), or GPU work alone, beside which other chats' builds and headless tests run on."},
                "name":{"type":"string","minLength":1,"description":"Reserve this thing instead of the computer, such as a shared folder's path or \"Unreal editor of bluevox\"."},
                "landing":{"type":"boolean","description":"Reserve the landing turn of this chat's repository instead of the computer."}
            }),
            &["purpose"],
        ),
        wait,
        tool(
            RELEASE,
            RELEASE_DESCRIPTION,
            json!({
                "name":{"type":"string","minLength":1,"description":"Release this named reservation."},
                "landing":{"type":"boolean","description":"Release this chat's landing turn, and take its branch off a merge train it has not left on yet."}
            }),
            &[],
        ),
        tool(
            LAND,
            LAND_DESCRIPTION,
            json!({
                "purpose":{"type":"string","minLength":1,"description":"What the branch changes, in one line, for the train's merge commit and record, such as \"Fed rivers carve their banks\"."},
                "path":{"type":"string","minLength":1,"description":"The checkout or worktree whose branch to land, when it is not the one this chat works in now."}
            }),
            &["purpose"],
        ),
        tool(
            STOP,
            STOP_DESCRIPTION,
            json!({
                "chat": chat,
                "programs":{"type":"array","items":{"type":"integer","minimum":0},"description":"The program numbers pc_status lists for that chat."},
                "background":{"type":"boolean","description":"Also stop the background work its CLI keeps, which ends that CLI until the chat's next reply."}
            }),
            &["chat"],
        ),
        tool(
            MESSAGE,
            MESSAGE_DESCRIPTION,
            json!({
                "chat": chat,
                "message":{"type":"string","minLength":1,"description":"The message."},
                "hand_over":{"type":"boolean","description":"Ask that chat to hand over what it holds for this chat's measurement. Only while this chat holds the computer."},
                "account":{"type":"string","description":"For an idle chat you started: the account of its provider it goes on with."},
                "model":{"type":"string","description":"For an idle chat you started: the model it goes on with."},
                "reasoning":{"type":"string","description":"For an idle chat you started: the reasoning level it goes on with."}
            }),
            &["chat", "message"],
        ),
    ]
}

/// The same tools as Codex dynamic tools. With `direct_waits`, the thread calls `pc_wait`
/// directly, outside code mode, and waits for its answer as Claude does
/// (`codex_chat::WAITS_NAMESPACE`).
pub fn codex_tools(direct_waits: bool) -> Vec<Value> {
    tools()
        .into_iter()
        .map(|mut tool| {
            if let Some(fields) = tool.as_object_mut() {
                fields.remove("_meta");
            }
            if tool["name"] == WAIT && !direct_waits {
                tool["description"] = json!(format!("{WAIT_DESCRIPTION}{CODEX_WAIT}"));
            }
            tool["type"] = json!("function");
            tool["deferLoading"] = json!(false);
            tool
        })
        .collect()
}

/// A Codex `pc_wait` whose answer has not gone back yet (`Session::codex`). Codex's code mode runs
/// calls in cells that yield while they run, so its agent can leave a wait running and go on
/// working (found 2026-12-16: a chat ran pc_wait in a cell that yielded after a second, went on
/// searching files and writing its answer, and ended the cell eight minutes later, while its card
/// said it waited for the computer all along). Such a wait ends: once Codex gives it up, without
/// an answer, and once its agent goes on working, with where the chat stands. A wait called
/// directly, outside code mode (`direct`), holds its agent's turn until it returns, as a Claude
/// chat's does, so only Codex giving it up ends it: what the agent's cells still run meanwhile is
/// work it left running, as a Claude chat's background commands are.
struct CodexWait {
    /// The id of the request that asked for it.
    request: Value,
    /// The call's own id, which its item goes by, and the thread and turn it was made in.
    call: String,
    thread: String,
    turn: String,
    /// It was called directly, outside code mode.
    direct: bool,
    /// Its agent took a step of its own since it began: it thought, wrote or ended a request. A
    /// call that starts before then was asked for beside it, in the same request.
    stepped: bool,
    end: Option<oneshot::Sender<Early>>,
}

/// Why a Codex `pc_wait` ends before what it waits for comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Early {
    /// Codex no longer waits for its answer: the cell that made it, or its turn, ended.
    GivenUp,
    /// Its agent went on working beside it.
    WentOn,
}

/// What a Codex notification says of `wait`: that it ends now, and whether its agent took a step
/// of its own.
fn codex_wait_seen(value: &Value, wait: &CodexWait) -> (Option<Early>, bool) {
    let params = &value["params"];
    if params["threadId"].as_str() != Some(wait.thread.as_str()) {
        return (None, false);
    }
    let item = &params["item"];
    let kind = item["type"].as_str().unwrap_or_default();
    let own = kind == "dynamicToolCall" && item["id"].as_str() == Some(wait.call.as_str());
    match value["method"].as_str().unwrap_or_default() {
        "serverRequest/resolved" if params["requestId"] == wait.request => {
            (Some(Early::GivenUp), false)
        }
        // Its item ends before its answer went back only when Codex gave it up.
        "item/completed" if own => (Some(Early::GivenUp), false),
        // Its agent waits in the call itself, whatever its cells still run.
        _ if wait.direct => (None, false),
        _ if params["turnId"].as_str() != Some(wait.turn.as_str()) => (None, false),
        "thread/tokenUsage/updated" => (None, true),
        "item/started" => match kind {
            "reasoning" => (None, true),
            // A message it sends the user while it works on, in Codex's Persistent mode among
            // others, is a call like the wait, which the same request may have asked for.
            "agentMessage" if item["delivery"] == "async" => (None, false),
            // An answer to the user is work; a note may only say that it waits.
            "agentMessage" => match item["phase"].as_str() {
                Some("final_answer" | "partial_answer") => (Some(Early::WentOn), true),
                _ => (None, true),
            },
            "commandExecution"
            | "fileChange"
            | "mcpToolCall"
            | "dynamicToolCall"
            | "collabAgentToolCall"
            | "webSearch"
            | "imageView"
            | "imageGeneration"
                if !own && wait.stepped =>
            {
                (Some(Early::WentOn), false)
            }
            _ => (None, false),
        },
        _ => (None, false),
    }
}

/// The tools the gate is asked about: commands, monitors and every MCP server's tools. A matcher
/// that is more than names is a regular expression to Claude Code, tried anywhere in the name
/// unless anchored, so `BashOutput` would match `Bash`.
pub const GATED: &str = "^(Bash|PowerShell|Monitor|mcp__.+)$";

/// The `hooks` field of a Claude chat's `initialize` request: the gate before commands and MCP
/// tool calls, and the delivery of messages after every call.
pub fn hooks() -> Value {
    json!({
        "PreToolUse":[{"matcher":GATED,"hookCallbackIds":[GATE],"timeout":GATE_TIMEOUT_SECONDS}],
        "PostToolUse":[{"hookCallbackIds":[MESSAGES],"timeout":MESSAGES_TIMEOUT_SECONDS}]
    })
}

/// What a reply waits for in `pc_wait`, as `Broker::wait` tells it, for its time ledger.
pub type Held = Arc<dyn Fn(Option<&'static str>) + Send + Sync>;

/// One reply's reservation tools, gate and messages.
pub struct Session {
    broker: Arc<Broker>,
    conversation: String,
    run_id: String,
    /// The chat's folder as this computer reads it, whose repository a landing turn is.
    folder: Option<std::path::PathBuf>,
    /// Where the chat's own agent works now, as its CLI reports it with each hook (`cwd`): the
    /// worktree its session entered, or a folder its shell moved to. `pc_land` lands its branch
    /// (`named::working_checkout`).
    working: std::sync::Mutex<Option<std::path::PathBuf>>,
    held: Option<Held>,
    tx: mpsc::UnboundedSender<Value>,
    /// Answers to the reply's calls, to write to its CLI as they come.
    pub rx: mpsc::UnboundedReceiver<Value>,
    cancel: CancellationToken,
    /// Codex's waits not answered yet, by the id of their request as JSON text.
    codex_waits: Arc<std::sync::Mutex<HashMap<String, CodexWait>>>,
    /// The reply's Codex app-server offers Agent Studio's waits outside code mode
    /// (`Process::direct_waits`), so a call of `pc_wait` in their namespace is a direct one.
    direct_waits: std::sync::atomic::AtomicBool,
}

impl Drop for Session {
    fn drop(&mut self) {
        // A call still waiting ends with its reply, and it reads no more messages.
        self.cancel.cancel();
        self.broker.detach(&self.run_id);
    }
}

impl Session {
    pub fn new(broker: Arc<Broker>, conversation: &str, run_id: &str) -> Self {
        broker.attach(run_id, conversation, None);
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            broker,
            conversation: conversation.into(),
            run_id: run_id.into(),
            folder: None,
            working: std::sync::Mutex::new(None),
            held: None,
            tx,
            rx,
            cancel: CancellationToken::new(),
            codex_waits: Arc::default(),
            direct_waits: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Whether the reply's Codex app-server offers Agent Studio's waits outside code mode.
    pub fn direct_waits(&self, direct: bool) {
        self.direct_waits
            .store(direct, std::sync::atomic::Ordering::Relaxed);
    }

    /// The chat's folder, as this computer reads it.
    pub fn folder(&mut self, folder: Option<std::path::PathBuf>) {
        self.folder = folder;
    }

    /// Where the reply hears what it waits for in `pc_wait`.
    pub fn held(&mut self, held: Held) {
        self.held = Some(held);
    }

    /// Shows the messages this reply reads in its Work history, through `sink`.
    pub fn show(&self, sink: super::Sink) {
        self.broker
            .attach(&self.run_id, &self.conversation, Some(sink));
    }

    /// The messages this reply reads at once while it only waits (`Mail`).
    pub fn mail(&self) -> Mail {
        Mail {
            changes: self.broker.version.subscribe(),
            broker: self.broker.clone(),
            conversation: self.conversation.clone(),
        }
    }

    /// The Codex thread this reply's own agent works in, whose commands take its messages.
    pub fn thread(&self, thread: &str) {
        self.broker.thread(&self.run_id, thread);
    }

    /// The answer to one of Claude's hooks of these tools: the gate before a command, or the
    /// messages after a call. None for any other line.
    pub fn gate(&self, value: &Value) -> Option<Value> {
        let request = &value["request"];
        if value["type"] != "control_request" || request["subtype"] != "hook_callback" {
            return None;
        }
        let callback = request["callback_id"].as_str()?;
        if callback != GATE && callback != MESSAGES {
            return None;
        }
        let input = &request["input"];
        // A sub-agent's call names its agent: messages are for the chat's own.
        let own = input["agent_id"].as_str().is_none_or(str::is_empty);
        // Where the chat's own agent works now, which each hook tells: a worktree it entered.
        if let Some(cwd) = input["cwd"]
            .as_str()
            .map(str::trim)
            .filter(|cwd| own && !cwd.is_empty())
        {
            *self
                .working
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cwd.into());
        }
        let output = if callback == GATE {
            let refusal = if input["hook_event_name"] == "PreToolUse" {
                // The call's activity identity, as the tool decoder names a Claude call.
                let call = input["tool_use_id"]
                    .as_str()
                    .or_else(|| request["tool_use_id"].as_str())
                    .map(|id| format!("claude:{id}"));
                let tool = input["tool_name"].as_str().unwrap_or_default();
                let wait = "mcp__agent_studio__pc_wait";
                match crate::protocol::activity::mcp_tool(tool) {
                    Some((server, called)) => self.broker.gate_call(
                        &self.conversation,
                        server,
                        called,
                        call.as_deref(),
                        wait,
                    ),
                    // Agent Studio's own tools, pc_wait among them, answer for themselves.
                    None if tool.starts_with("mcp__") => None,
                    None => {
                        let command = input["tool_input"]["command"].as_str().unwrap_or_default();
                        // Where it runs, whose repository sizes a build: the folder its agent
                        // works in, a sub-agent's own worktree included, else the chat's.
                        let cwd = input["cwd"]
                            .as_str()
                            .map(str::trim)
                            .filter(|cwd| !cwd.is_empty())
                            .map(std::path::Path::new);
                        let folders: Vec<&std::path::Path> =
                            cwd.into_iter().chain(self.folder.as_deref()).collect();
                        self.broker.gate_in(
                            &self.conversation,
                            command,
                            &folders,
                            call.as_deref(),
                            wait,
                        )
                    }
                }
            } else {
                None
            };
            match refusal {
                Some(mut reason) => {
                    if let Some(messages) = own
                        .then(|| self.broker.deliver(&self.conversation))
                        .flatten()
                    {
                        reason.push_str("\n\n");
                        reason.push_str(&messages);
                    }
                    json!({"hookSpecificOutput":{
                        "hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":reason
                    }})
                }
                // No opinion: the command runs as it would without the gate.
                None => json!({}),
            }
        } else {
            match own
                .then(|| self.broker.deliver(&self.conversation))
                .flatten()
            {
                Some(messages) => json!({"hookSpecificOutput":{
                    "hookEventName":"PostToolUse","additionalContext":messages
                }}),
                None => json!({}),
            }
        };
        Some(json!({"type":"control_response","response":{
            "subtype":"success","request_id":value["request_id"],"response":output
        }}))
    }

    /// Takes a Claude SDK call of one of these tools, whose answer comes through `rx`. None for
    /// any other line.
    pub fn claude(&self, value: &Value) -> Option<()> {
        let r = &value["request"];
        let m = &r["message"];
        if value["type"] != "control_request"
            || r["subtype"] != "mcp_message"
            || r["server_name"] != "agent_studio"
            || m["method"] != "tools/call"
        {
            return None;
        }
        let name = m["params"]["name"].as_str().filter(|n| NAMES.contains(n))?;
        let (request_id, id) = (value["request_id"].clone(), m["id"].clone());
        self.spawn(
            name,
            m["params"]["arguments"].clone(),
            None,
            move |text, error| {
                json!({"type":"control_response","response":{"subtype":"success","request_id":request_id,"response":{"mcp_response":{
                    "jsonrpc":"2.0","id":id,"result":{"isError":error,"content":[{"type":"text","text":text}]}
                }}}})
            },
        );
        Some(())
    }

    /// Takes a Codex dynamic call of one of these tools, whose answer comes through `rx`. None
    /// for any other request.
    pub fn codex(&self, value: &Value) -> Option<()> {
        let p = &value["params"];
        if value["method"] != "item/tool/call"
            || !crate::providers::codex_chat::own_namespace(&p["namespace"])
        {
            return None;
        }
        let name = p["tool"].as_str().filter(|n| NAMES.contains(n))?;
        let id = value["id"].clone();
        // A wait Codex may give up, or leave running while its agent works on (`CodexWait`),
        // unless its agent called it directly, outside code mode.
        let direct = p["namespace"] == crate::providers::codex_chat::WAITS_NAMESPACE
            && self.direct_waits.load(std::sync::atomic::Ordering::Relaxed);
        let early = (name == WAIT).then(|| {
            let (end, ends) = oneshot::channel();
            let request = id.to_string();
            let text = |field: &str| p[field].as_str().unwrap_or_default().to_string();
            self.waits().insert(
                request.clone(),
                CodexWait {
                    request: id.clone(),
                    call: text("callId"),
                    thread: text("threadId"),
                    turn: text("turnId"),
                    direct,
                    stepped: false,
                    end: Some(end),
                },
            );
            (request, ends)
        });
        self.spawn(name, p["arguments"].clone(), early, move |text, error| {
            json!({"id":id,"result":{"success":!error,"contentItems":[{"type":"inputText","text":text}]}})
        });
        Some(())
    }

    /// Reads a notification of this reply's Codex app-server for its waits (`CodexWait`): one that
    /// Codex gave up ends without an answer, and one whose agent went on working beside it ends
    /// with where the chat stands, so the chat no longer counts as waiting for the computer.
    pub fn codex_seen(&self, value: &Value) {
        let mut waits = self.waits();
        let mut ended = vec![];
        for (request, wait) in waits.iter_mut() {
            let (early, stepped) = codex_wait_seen(value, wait);
            wait.stepped |= stepped;
            if let Some(early) = early {
                ended.push((request.clone(), early));
            }
        }
        for (request, early) in ended {
            if let Some(end) = waits.remove(&request).and_then(|wait| wait.end) {
                let _ = end.send(early);
            }
        }
    }

    fn waits(&self) -> std::sync::MutexGuard<'_, HashMap<String, CodexWait>> {
        self.codex_waits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Runs a call of one of these tools, sending its answer through `rx`. `early`, a Codex wait's
    /// request id and what ends it before what it waits for comes, may end it first.
    fn spawn(
        &self,
        name: &str,
        args: Value,
        early: Option<(String, oneshot::Receiver<Early>)>,
        answer: impl FnOnce(String, bool) -> Value + Send + 'static,
    ) {
        let (broker, conversation, run_id) = (
            self.broker.clone(),
            self.conversation.clone(),
            self.run_id.clone(),
        );
        let (tx, cancel, name) = (self.tx.clone(), self.cancel.clone(), name.to_string());
        let context = Context {
            folder: self.folder.clone(),
            working: self
                .working
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
            held: self.held.clone(),
        };
        let waits = self.codex_waits.clone();
        crate::runtime::spawn(async move {
            let (request, ends) = early.unzip();
            let ends = async move {
                match ends {
                    Some(ends) => match ends.await {
                        Ok(early) => early,
                        Err(_) => std::future::pending().await,
                    },
                    None => std::future::pending().await,
                }
            };
            let result = tokio::select! {
                result = act(&broker, &name, &args, &conversation, &run_id, &cancel, &context) => result,
                _ = cancel.cancelled() => return,
                // Dropping the wait ends it, and the chat waits no more.
                early = ends => match early {
                    Early::GivenUp => return,
                    Early::WentOn => with_messages(
                        &broker,
                        &conversation,
                        Ok(format!("{WENT_ON} {}", broker.went_on_status(&conversation))),
                    ),
                },
            };
            if let Some(request) = request {
                waits
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&request);
            }
            let (text, error) = match result {
                Ok(text) => (text, false),
                Err(error) => (error, true),
            };
            let _ = tx.send(answer(text, error));
        });
    }
}

/// What other chats write to one whose reply only waits: for background work, its turn ended, for a
/// workflow run's end, or for the end of its rest in Codex's Persistent mode. An agent reads its
/// messages with its next call, which such a reply makes only once what it waits for is done: one
/// waited 8 minutes for a pipeline with its envelope in the sidebar (found 2026-12-08). So it reads
/// them at once, as a message ends `pc_wait`.
pub struct Mail {
    broker: Arc<Broker>,
    conversation: String,
    changes: tokio::sync::watch::Receiver<u64>,
}
/// What an agent whose turn had ended hears after such a message.
pub const WHILE_WAITING: &str = "This reached you while you only wait for background work, which goes on. If it asks something of you, do that now; then end your turn again, and you are re-invoked when that work finishes.";
/// What a resting agent hears after one, which ended its rest.
pub const WHILE_RESTING: &str = "This reached you while you slept, and woke you. If it asks something of you, do that now; then go on with your work, and sleep again when nothing else is left to do meanwhile.";
/// What it hears once a call it left running beside its rest, as Codex's code mode lets it, has its
/// answer: the window of its measurement opened, the user answered or a workflow run ended.
pub const ANSWERED_WHILE_RESTING: &str = "Agent Studio: a call you left running was answered while you slept, and this woke you. Read its result now, then go on with your work.";
impl Mail {
    /// Returns once a message waits for the chat.
    pub async fn arrives(&mut self) {
        while !self.broker.has_mail(&self.conversation) {
            if self.changes.changed().await.is_err() {
                return std::future::pending().await;
            }
        }
    }

    /// Takes the messages waiting for the chat, as text for its agent.
    pub fn take(&self) -> Option<String> {
        self.broker.deliver(&self.conversation)
    }
}

/// What a reply's calls act with besides their arguments.
struct Context {
    folder: Option<std::path::PathBuf>,
    /// Where the chat's own agent worked when it called (`Session::working`).
    working: Option<std::path::PathBuf>,
    held: Option<Held>,
}

/// The fields each tool takes.
fn fields(name: &str) -> &'static [&'static str] {
    match name {
        RESERVE => &["purpose", "minutes", "scope", "name", "landing"],
        RELEASE => &["name", "landing"],
        LAND => &["purpose", "path"],
        STOP => &["chat", "programs", "background"],
        // `text` too, as an agent may name the message.
        MESSAGE => &[
            "chat",
            "message",
            "hand_over",
            "text",
            "account",
            "model",
            "reasoning",
        ],
        _ => &[],
    }
}

async fn act(
    broker: &Arc<Broker>,
    name: &str,
    args: &Value,
    conversation: &str,
    run_id: &str,
    cancel: &CancellationToken,
    context: &Context,
) -> Result<String, String> {
    let given = args
        .as_object()
        .map(|o| o.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    let allowed = fields(name);
    if let Some(field) = given.iter().find(|f| !allowed.contains(&f.as_str())) {
        return Err(format!(
            "{name} takes no field named {field}.{}",
            if allowed.is_empty() {
                String::new()
            } else {
                format!(" It takes {}.", allowed.join(", "))
            }
        ));
    }
    let chat = || {
        args["chat"]
            .as_str()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| {
                "Name the chat by its title or its id, as pc_status names it.".to_string()
            })
    };
    // A named reservation, or this chat's landing turn: its key, how it reads, and whether it
    // is a landing.
    let named = || -> Result<Option<(String, String, bool)>, String> {
        if args["landing"] == true {
            let folder = context.folder.as_deref().ok_or(
                "This chat has no project folder, so no repository to land in: name what you reserve with name instead.",
            )?;
            let (key, name) = super::named::landing(folder)?;
            return Ok(Some((key, name, true)));
        }
        Ok(args["name"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| (super::named::key(n), n.to_string(), false)))
    };
    let result = match name {
        STATUS => {
            let now = broker.now().await;
            Ok(broker.status(conversation, now.as_ref()))
        }
        RESERVE => {
            let purpose = args["purpose"]
                .as_str()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .ok_or("Say what you will measure in purpose.")?;
            if let Some((key, name, landing)) = named()? {
                return with_messages(
                    broker,
                    conversation,
                    Ok(broker.take_turn(run_id, conversation, &key, &name, landing, purpose)),
                );
            }
            let minutes = args["minutes"]
                .as_f64()
                .filter(|m| m.is_finite() && *m > 0.0);
            let scope = match args["scope"].as_str().map(str::trim) {
                None | Some("") | Some("computer") => super::Scope::Computer,
                Some("gpu") => super::Scope::Gpu,
                Some(other) => {
                    return Err(format!(
                        "scope is \"computer\" or \"gpu\", not \"{other}\"."
                    ))
                }
            };
            let text = broker.reserve_scoped(run_id, conversation, purpose, minutes, scope);
            Ok(match broker.now().await {
                Some(now) => format!(
                    "{text}{}\n{}",
                    broker.left_text(conversation, &now.left),
                    now.text(|c| broker.chat(c))
                ),
                None => text,
            })
        }
        // A wait hands over the messages it ends on itself.
        WAIT => {
            let held = context.held.clone();
            return broker
                .wait(conversation, cancel, &move |reason| {
                    if let Some(held) = &held {
                        held(reason);
                    }
                })
                .await;
        }
        RELEASE => match named()? {
            // A landing turn, and the chat's branch waiting for a merge train.
            Some((key, name, true)) => {
                let turns = broker.release_turns(conversation, Some(&key));
                let cars = broker.withdraw(conversation);
                match (turns, cars) {
                    (None, None) => Err(format!(
                        "This chat holds no turn at {name}, waits for none, and has no branch waiting for a merge train."
                    )),
                    (turns, cars) => Ok([turns, cars].into_iter().flatten().collect::<Vec<_>>().join("\n")),
                }
            }
            Some((key, name, false)) => broker
                .release_turns(conversation, Some(&key))
                .ok_or_else(|| format!("This chat holds no turn at {name}, and waits for none.")),
            None => match broker.hand_over(conversation).await {
                Some(result) => result,
                None => match broker.release(conversation) {
                    Some(report) => Ok(report.text),
                    None => broker
                        .release_turns(conversation, None)
                        .ok_or_else(|| "This chat holds no reservation.".into()),
                },
            },
        },
        LAND => {
            let purpose = args["purpose"]
                .as_str()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .ok_or("Say in purpose what the branch changes, in one line.")?;
            // The checkout named, else the worktree the chat works in, else its folder.
            let checkout = match args["path"]
                .as_str()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                Some(path) => {
                    let path = std::path::Path::new(path);
                    let path = match context.working.as_deref().or(context.folder.as_deref()) {
                        Some(base) if path.is_relative() => base.join(path),
                        _ => path.to_path_buf(),
                    };
                    if !path.is_dir() {
                        return Err(format!(
                            "{} is no folder on this computer: path names the checkout or worktree whose branch to land.",
                            path.display()
                        ));
                    }
                    path
                }
                None => match context.folder.as_deref() {
                    Some(folder) => {
                        super::named::working_checkout(folder, context.working.as_deref())
                    }
                    None => context
                        .working
                        .clone()
                        .ok_or("This chat has no project folder, so no branch to land.")?,
                },
            };
            broker.land(conversation, &checkout, purpose)
        }
        STOP => {
            let programs = match &args["programs"] {
                Value::Null => vec![],
                Value::Array(list) => list
                    .iter()
                    .map(|p| p.as_u64().and_then(|p| u32::try_from(p).ok()))
                    .collect::<Option<Vec<u32>>>()
                    .ok_or("programs takes the program numbers pc_status lists.")?,
                _ => return Err("programs takes the program numbers pc_status lists.".into()),
            };
            let background = args["background"].as_bool().unwrap_or(false);
            broker
                .stop(conversation, chat()?, &programs, background)
                .await
        }
        MESSAGE => {
            let text = args["message"]
                .as_str()
                .or_else(|| args["text"].as_str())
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or("Write the message.")?;
            // An idle chat's message went to the window (`workflow_calls`): this one replies.
            if ["account", "model", "reasoning"]
                .iter()
                .any(|field| args[field].as_str().is_some_and(|v| !v.trim().is_empty()))
            {
                return Err("account, model and reasoning change what a chat you started goes on with once its reply has ended. Wait for it with chat_wait, or stop it with chat_stop.".into());
            }
            broker.message(
                conversation,
                chat()?,
                text,
                args["hand_over"].as_bool().unwrap_or(false),
            )
        }
        _ => Err(format!("{name} is not a tool of this computer.")),
    };
    with_messages(broker, conversation, result)
}

/// An answer with the messages waiting for this chat, which come with any answer.
fn with_messages(
    broker: &Broker,
    conversation: &str,
    result: Result<String, String>,
) -> Result<String, String> {
    match (result, broker.deliver(conversation)) {
        (Ok(text), Some(messages)) => Ok(format!("{text}\n\n{messages}")),
        (Err(text), Some(messages)) => Err(format!("{text}\n\n{messages}")),
        (result, None) => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn broker() -> Arc<Broker> {
        Broker::new(
            Box::new(|_| {}),
            Box::new(|c| match c {
                "bench" => Some("Chunk benchmark".to_string()),
                "other" => Some("Level art".to_string()),
                _ => None,
            }),
            Box::new(Vec::new),
            None,
        )
    }
    fn hook(command: &str) -> Value {
        json!({"type":"control_request","request_id":"hook-7","request":{"subtype":"hook_callback","callback_id":GATE,"input":{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":command},"tool_use_id":"toolu_1"},"tool_use_id":"toolu_1"}})
    }
    fn after(agent: Option<&str>) -> Value {
        let mut input = json!({"hook_event_name":"PostToolUse","tool_name":"Read","tool_input":{"file_path":"a.txt"},"tool_use_id":"toolu_2"});
        if let Some(agent) = agent {
            input["agent_id"] = json!(agent);
        }
        json!({"type":"control_request","request_id":"hook-8","request":{"subtype":"hook_callback","callback_id":MESSAGES,"input":input,"tool_use_id":"toolu_2"}})
    }
    fn call(name: &str, arguments: Value) -> Value {
        json!({"type":"control_request","request_id":"r-1","request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":name,"arguments":arguments}}}})
    }
    fn text(answer: &Value) -> (bool, String) {
        let result = &answer["response"]["response"]["mcp_response"]["result"];
        (
            result["isError"] == true,
            result["content"][0]["text"].as_str().unwrap().to_string(),
        )
    }

    #[test]
    fn tools_and_hooks_are_declared_for_both_agents() {
        let names: Vec<_> = tools()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, NAMES);
        assert_eq!(tools()[2]["_meta"]["anthropic/alwaysLoad"], true);
        for direct in [false, true] {
            assert!(codex_tools(direct)
                .iter()
                .all(|t| t["type"] == "function" && t.get("_meta").is_none()));
        }
        assert_eq!(hooks()["PreToolUse"][0]["hookCallbackIds"][0], GATE);
        assert_eq!(hooks()["PreToolUse"][0]["matcher"], GATED);
        // Claude Code tests a matcher that is more than names as a regular expression.
        let gated = regex::Regex::new(GATED).unwrap();
        for name in [
            "Bash",
            "PowerShell",
            "Monitor",
            "mcp__unreal-mcp__execute_python",
        ] {
            assert!(gated.is_match(name), "{name}");
        }
        for name in ["BashOutput", "Read", "Edit", "mcp__", "WebFetch"] {
            assert!(!gated.is_match(name), "{name}");
        }
        // Messages arrive after any call.
        assert_eq!(hooks()["PostToolUse"][0]["hookCallbackIds"][0], MESSAGES);
        assert!(hooks()["PostToolUse"][0].get("matcher").is_none());
    }

    #[tokio::test]
    async fn the_gate_refuses_other_chats_commands_while_one_holds_the_computer() {
        let broker = broker();
        let other = Session::new(broker.clone(), "other", "run-other");
        let allowed = other.gate(&hook("cargo build")).unwrap();
        assert_eq!(allowed["response"]["request_id"], "hook-7");
        assert_eq!(allowed["response"]["response"], json!({}));
        broker.reserve(
            "run-bench",
            "bench",
            "Benchmark of chunk meshing",
            Some(5.0),
        );
        let refused = other.gate(&hook("cargo build")).unwrap();
        let output = &refused["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["permissionDecision"], "deny");
        let reason = output["permissionDecisionReason"].as_str().unwrap();
        assert!(reason.contains("the chat \"Chunk benchmark\""), "{reason}");
        assert!(reason.contains("mcp__agent_studio__pc_wait"), "{reason}");
        // Light commands, and the holder's own commands, still run.
        assert_eq!(
            other.gate(&hook("git status")).unwrap()["response"]["response"],
            json!({})
        );
        let holder = Session::new(broker.clone(), "bench", "run-bench");
        assert_eq!(
            holder.gate(&hook("cargo build")).unwrap()["response"]["response"],
            json!({})
        );
        // Other callbacks are not these tools'.
        let mut other_callback = hook("cargo build");
        other_callback["request"]["callback_id"] = json!("studio-after-compaction-0");
        assert!(other.gate(&other_callback).is_none());
    }

    #[tokio::test]
    async fn the_gate_refuses_other_chats_mcp_calls_but_not_agent_studio_s_own() {
        let broker = broker();
        let other = Session::new(broker.clone(), "other", "run-other");
        let mcp = |tool: &str| {
            let mut value = hook("");
            value["request"]["input"]["tool_name"] = json!(tool);
            value["request"]["input"]["tool_input"] = json!({"code":"print(1)"});
            value
        };
        let editor = mcp("mcp__unreal-mcp__execute_python");
        assert_eq!(
            other.gate(&editor).unwrap()["response"]["response"],
            json!({})
        );
        broker.reserve("run-bench", "bench", "Frame timing", None);
        let refused = other.gate(&editor).unwrap();
        let output = &refused["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["permissionDecision"], "deny");
        let reason = output["permissionDecisionReason"].as_str().unwrap();
        assert!(reason.starts_with("This tool call did not run"), "{reason}");
        assert!(reason.contains("mcp__agent_studio__pc_wait"), "{reason}");
        // The tool it must call to wait, connectors that run elsewhere and the holder's own
        // calls go ahead.
        for tool in [
            "mcp__agent_studio__pc_wait",
            "mcp__claude_ai_Linear__list_issues",
        ] {
            assert_eq!(
                other.gate(&mcp(tool)).unwrap()["response"]["response"],
                json!({}),
                "{tool}"
            );
        }
        let holder = Session::new(broker.clone(), "bench", "run-bench");
        assert_eq!(
            holder.gate(&editor).unwrap()["response"]["response"],
            json!({})
        );
    }

    #[tokio::test]
    async fn a_message_reaches_the_chat_s_own_agent_after_its_next_call() {
        // "other" keeps a server running, so it stays known once its reply ends.
        let broker = Broker::new(
            Box::new(|_| {}),
            Box::new(|c| match c {
                "bench" => Some("Chunk benchmark".to_string()),
                "other" => Some("Level art".to_string()),
                _ => None,
            }),
            Box::new(|| {
                vec![super::super::BackgroundWork {
                    conversation: "other".into(),
                    id: "claude:serve".into(),
                    label: "npm run dev".into(),
                }]
            }),
            None,
        );
        broker.run_started("run-bench", "bench");
        broker.run_started("run-other", "other");
        let reader = Session::new(broker.clone(), "other", "run-other");
        let shown = Arc::new(std::sync::Mutex::new(vec![]));
        let seen = shown.clone();
        reader.show(Arc::new(move |tool| seen.lock().unwrap().push(tool)));
        // Nothing to read: no opinion.
        assert_eq!(
            reader.gate(&after(None)).unwrap()["response"]["response"],
            json!({})
        );
        let sent = broker
            .message("bench", "Level art", "Are you done with the editor?", false)
            .unwrap();
        assert!(
            sent.starts_with("Sent: the chat \"Level art\" (id other) reads it"),
            "{sent}"
        );
        // A sub-agent's call leaves it for the chat's own agent.
        assert_eq!(
            reader.gate(&after(Some("agent-1"))).unwrap()["response"]["response"],
            json!({})
        );
        let answer = reader.gate(&after(None)).unwrap();
        let output = &answer["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["hookEventName"], "PostToolUse");
        let context = output["additionalContext"].as_str().unwrap();
        assert!(
            context.starts_with("A message from the chat \"Chunk benchmark\" (id bench), another agent working on this computer (not the user): Are you done with the editor?"),
            "{context}"
        );
        // It shows in the reply's Work history, and is read once.
        let tools = shown.lock().unwrap().clone();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "Message from another chat");
        assert_eq!(
            tools[0].detail(),
            Some("the chat \"Chunk benchmark\" (id bench)")
        );
        assert_eq!(
            reader.gate(&after(None)).unwrap()["response"]["response"],
            json!({})
        );
        // A chat that is not replying cannot read one.
        let refused = broker
            .message("bench", "nobody", "Hello", false)
            .unwrap_err();
        assert!(refused.starts_with("No chat named \"nobody\""), "{refused}");
        broker.run_ended("run-other");
        let idle = broker
            .message("bench", "other", "Hello", false)
            .unwrap_err();
        assert!(idle.contains("is not replying now"), "{idle}");
    }

    #[tokio::test]
    async fn calls_answer_through_the_channel_and_waits_end_when_the_computer_is_free() {
        let broker = broker();
        let mut bench = Session::new(broker.clone(), "bench", "run-bench");
        let mut other = Session::new(broker.clone(), "other", "run-other");
        bench
            .claude(&call(
                RESERVE,
                json!({"purpose":"Benchmark of chunk meshing"}),
            ))
            .unwrap();
        let (error, reserved) = text(&bench.rx.recv().await.unwrap());
        assert!(!error && reserved.starts_with("Reserved"), "{reserved}");
        // The window opens at once: no other chat runs anything.
        bench.claude(&call(WAIT, json!({}))).unwrap();
        let (_, opened) = text(&bench.rx.recv().await.unwrap());
        assert!(opened.starts_with("The window is open"), "{opened}");
        // Another chat's wait ends once the holder releases.
        other.claude(&call(WAIT, json!({}))).unwrap();
        holds(|| broker.snapshot().reservations[0].held, 1).await;
        assert!(other.rx.try_recv().is_err());
        bench.claude(&call(RELEASE, json!({}))).unwrap();
        let (_, report) = text(&bench.rx.recv().await.unwrap());
        assert!(
            report.starts_with("Released the computer (reserved for: Benchmark of chunk meshing)."),
            "{report}"
        );
        let (_, free) = text(&other.rx.recv().await.unwrap());
        assert!(
            free.starts_with("The computer is free again after"),
            "{free}"
        );
        // Fields a tool does not take are refused with what it takes.
        bench
            .claude(&call(RESERVE, json!({"purpose":"x","seconds":3})))
            .unwrap();
        let (error, refusal) = text(&bench.rx.recv().await.unwrap());
        assert!(
            error
                && refusal.contains(
                    "no field named seconds. It takes purpose, minutes, scope, name, landing."
                ),
            "{refusal}"
        );
        bench
            .claude(&call(STOP, json!({"chat":"Level art","programs":["x"]})))
            .unwrap();
        let (error, refusal) = text(&bench.rx.recv().await.unwrap());
        assert!(error && refusal.contains("program numbers"), "{refusal}");
        // Other servers' and other tools' calls are left to their own handlers.
        let mut foreign = call(WAIT, json!({}));
        foreign["request"]["server_name"] = json!("linear");
        assert!(bench.claude(&foreign).is_none());
        assert!(bench.claude(&call("visualize", json!({}))).is_none());
    }

    #[tokio::test]
    async fn codex_calls_answer_in_its_own_shape_and_a_reply_that_ends_stops_its_wait() {
        let broker = broker();
        let codex = Session::new(broker.clone(), "other", "run-other");
        broker.reserve("run-bench", "bench", "Profile", None);
        let request = json!({"id":12,"method":"item/tool/call","params":{"threadId":"t","tool":WAIT,"namespace":"agent_studio","arguments":{}}});
        codex.codex(&request).unwrap();
        holds(|| broker.snapshot().reservations[0].held, 1).await;
        drop(codex);
        holds(|| broker.snapshot().reservations[0].held, 0).await;
        let mut codex = Session::new(broker.clone(), "other", "run-other-2");
        codex.codex(&json!({"id":13,"method":"item/tool/call","params":{"threadId":"t","tool":STATUS,"arguments":{}}})).unwrap();
        let answer = codex.rx.recv().await.unwrap();
        assert_eq!(answer["id"], 13);
        assert_eq!(answer["result"]["success"], true);
        let status = answer["result"]["contentItems"][0]["text"]
            .as_str()
            .unwrap();
        assert!(
            status.starts_with(
                "The chat \"Chunk benchmark\" (id bench) holds the computer (Profile)"
            ),
            "{status}"
        );
        // A tool of another namespace is not this one.
        assert!(codex.codex(&json!({"id":14,"method":"item/tool/call","params":{"tool":WAIT,"namespace":"linear","arguments":{}}})).is_none());
    }

    /// A Codex pc_wait asked for in request `id`, as call `call` of thread `t`'s turn `u`.
    fn codex_wait(id: u64, call: &str) -> Value {
        json!({"id":id,"method":"item/tool/call","params":{"threadId":"t","turnId":"u","callId":call,"tool":WAIT,"namespace":"agent_studio","arguments":{}}})
    }
    /// An item that thread `thread`'s turn `turn` began.
    fn started(thread: &str, turn: &str, item: Value) -> Value {
        json!({"method":"item/started","params":{"threadId":thread,"turnId":turn,"item":item,"startedAtMs":1}})
    }
    async fn settle() {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    /// Waits until the reservation holds `count` waits: a session runs each call in a task of its
    /// own, which a loaded computer starts late, so a wait asked for registers in its own time.
    async fn holds(held: impl Fn() -> usize, count: usize) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while held() != count {
            assert!(
                std::time::Instant::now() < deadline,
                "{} waits held rather than {count}",
                held()
            );
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }
    /// The next answer `session` sends, which must come.
    async fn answered(session: &mut Session) -> Value {
        tokio::time::timeout(std::time::Duration::from_secs(5), session.rx.recv())
            .await
            .expect("an answer within five seconds")
            .unwrap()
    }

    #[tokio::test]
    async fn a_codex_wait_codex_gave_up_ends_without_an_answer() {
        let broker = broker();
        let mut codex = Session::new(broker.clone(), "other", "run-other");
        broker.reserve("run-bench", "bench", "Profile", None);
        let held = || broker.snapshot().reservations[0].held;
        // Its code-mode cell ended: Codex ends the call's item itself.
        codex.codex(&codex_wait(12, "exec-1")).unwrap();
        holds(held, 1).await;
        codex.codex_seen(&json!({"method":"item/completed","params":{"threadId":"t","turnId":"u","item":{"type":"dynamicToolCall","id":"exec-1","tool":WAIT,"status":"failed","success":false}}}));
        holds(held, 0).await;
        settle().await;
        assert!(codex.rx.try_recv().is_err());
        // Codex withdrew its request, as when its turn ends.
        codex.codex(&codex_wait(13, "exec-2")).unwrap();
        holds(held, 1).await;
        // Another thread's request of the same id is another request.
        codex.codex_seen(
            &json!({"method":"serverRequest/resolved","params":{"threadId":"sub","requestId":13}}),
        );
        settle().await;
        assert_eq!(held(), 1);
        codex.codex_seen(
            &json!({"method":"serverRequest/resolved","params":{"threadId":"t","requestId":13}}),
        );
        holds(held, 0).await;
        settle().await;
        assert!(codex.rx.try_recv().is_err());
        // A wait answered goes as before, and what Codex says of it afterwards changes nothing.
        // Released before the wait registered, it would find the computer free and say so.
        codex.codex(&codex_wait(14, "exec-3")).unwrap();
        holds(held, 1).await;
        broker.release("bench").unwrap();
        let answer = answered(&mut codex).await;
        assert_eq!(answer["id"], 14);
        let text = answer["result"]["contentItems"][0]["text"]
            .as_str()
            .unwrap();
        assert!(
            text.starts_with("The computer is free again after"),
            "{text}"
        );
        codex.codex_seen(&json!({"method":"item/completed","params":{"threadId":"t","turnId":"u","item":{"type":"dynamicToolCall","id":"exec-3","tool":WAIT,"status":"completed","success":true}}}));
        assert!(codex.waits().is_empty());
    }

    #[tokio::test]
    async fn a_codex_wait_its_agent_works_beside_ends_with_where_the_chat_stands() {
        let broker = broker();
        let mut codex = Session::new(broker.clone(), "other", "run-other");
        broker.reserve("run-bench", "bench", "Profile", None);
        let held = || broker.snapshot().reservations[0].held;
        let command = json!({"type":"commandExecution","id":"exec-9","command":"rg -n wait CLAUDE.md","status":"inProgress"});
        codex.codex(&codex_wait(20, "exec-1")).unwrap();
        holds(held, 1).await;
        // A call of the request that asked for the wait runs beside it, and the wait goes on, as
        // it does through a note while it waits, another thread's or turn's work and its own item.
        for seen in [
            started("t", "u", command.clone()),
            started(
                "t",
                "u",
                json!({"type":"dynamicToolCall","id":"exec-1","tool":WAIT}),
            ),
            started(
                "t",
                "u",
                json!({"type":"agentMessage","id":"m1","text":"","phase":"commentary"}),
            ),
            started(
                "t",
                "u",
                json!({"type":"agentMessage","id":"m0","text":"I wait for the computer.","phase":"final_answer","delivery":"async"}),
            ),
            started("sub", "s", command.clone()),
            started("t", "v", command.clone()),
        ] {
            codex.codex_seen(&seen);
        }
        settle().await;
        assert_eq!(held(), 1);
        assert!(codex.rx.try_recv().is_err());
        // After the note, a call of its agent's own is work beside the wait, which ends it.
        codex.codex_seen(&started("t", "u", command.clone()));
        let answer = answered(&mut codex).await;
        assert_eq!(answer["id"], 20);
        assert_eq!(answer["result"]["success"], true);
        let text = answer["result"]["contentItems"][0]["text"]
            .as_str()
            .unwrap();
        assert!(
            text.starts_with(&format!(
                "{WENT_ON} The computer is still reserved: call pc_wait again"
            )),
            "{text}"
        );
        holds(held, 0).await;
        // A step its agent takes is its thinking or a request that ended, before a call.
        for step in [
            started(
                "t",
                "u",
                json!({"type":"reasoning","id":"r1","summary":[],"content":[]}),
            ),
            json!({"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"u","tokenUsage":{}}}),
        ] {
            codex.codex(&codex_wait(21, "exec-2")).unwrap();
            settle().await;
            codex.codex_seen(&step);
            codex.codex_seen(&started(
                "t",
                "u",
                json!({"type":"fileChange","id":"p1","changes":[],"status":"inProgress"}),
            ));
            assert_eq!(answered(&mut codex).await["id"], 21);
        }
        // An answer to the user ends it at once.
        codex.codex(&codex_wait(22, "exec-3")).unwrap();
        settle().await;
        codex.codex_seen(&started(
            "t",
            "u",
            json!({"type":"agentMessage","id":"m2","text":"","phase":"final_answer"}),
        ));
        assert_eq!(answered(&mut codex).await["id"], 22);
        holds(held, 0).await;
        assert!(codex.waits().is_empty());
        // Only Codex reads how its waits end, where it calls them from a cell.
        assert!(codex_tools(false)[2]["description"]
            .as_str()
            .unwrap()
            .ends_with(CODEX_WAIT));
        assert!(!tools()[2]["description"]
            .as_str()
            .unwrap()
            .contains(CODEX_WAIT));
        assert_eq!(
            codex_tools(true)[2]["description"],
            tools()[2]["description"]
        );
    }

    /// A call of `pc_wait` in the namespace a Codex app-server offers outside code mode.
    fn direct_wait(id: u64, call: &str) -> Value {
        json!({"id":id,"method":"item/tool/call","params":{"threadId":"t","turnId":"u","callId":call,"tool":WAIT,"namespace":crate::providers::codex_chat::WAITS_NAMESPACE,"arguments":{}}})
    }

    #[tokio::test]
    async fn a_codex_wait_called_directly_waits_as_a_claude_chats_does() {
        let broker = broker();
        let mut codex = Session::new(broker.clone(), "other", "run-other");
        codex.direct_waits(true);
        broker.reserve("run-bench", "bench", "Profile", None);
        let held = || broker.snapshot().reservations[0].held;
        codex.codex(&direct_wait(30, "call-1")).unwrap();
        settle().await;
        assert_eq!(held(), 1);
        // Its turn waits in the call: what a cell it left running does meanwhile, after a step
        // of its own, is not its agent going on, and the wait goes on, as a Claude chat's goes on
        // beside its background commands.
        for seen in [
            json!({"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"u","tokenUsage":{}}}),
            started(
                "t",
                "u",
                json!({"type":"commandExecution","id":"exec-9","command":"rg -n wait","status":"inProgress"}),
            ),
            started(
                "t",
                "u",
                json!({"type":"agentMessage","id":"m1","text":"","phase":"final_answer"}),
            ),
        ] {
            codex.codex_seen(&seen);
        }
        settle().await;
        assert_eq!(held(), 1);
        assert!(codex.rx.try_recv().is_err());
        // It returns once the computer is free, as Claude's does.
        broker.release("bench").unwrap();
        let answer = answered(&mut codex).await;
        assert_eq!(answer["id"], 30);
        assert!(answer["result"]["contentItems"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("The computer is free again after"));
        // Codex giving it up still ends it, without an answer.
        broker.reserve("run-bench", "bench", "Profile", None);
        codex.codex(&direct_wait(31, "call-2")).unwrap();
        settle().await;
        assert_eq!(held(), 1);
        codex.codex_seen(
            &json!({"method":"serverRequest/resolved","params":{"threadId":"t","requestId":31}}),
        );
        settle().await;
        assert_eq!(held(), 0);
        assert!(codex.rx.try_recv().is_err());
        // A process that does not offer the namespace outside code mode runs it in a cell, as
        // a chat begun before does, and working beside it ends it.
        codex.direct_waits(false);
        codex.codex(&direct_wait(32, "call-3")).unwrap();
        settle().await;
        codex.codex_seen(&started(
            "t",
            "u",
            json!({"type":"agentMessage","id":"m2","text":"","phase":"final_answer"}),
        ));
        assert_eq!(answered(&mut codex).await["id"], 32);
        assert!(codex.waits().is_empty());
    }
}
