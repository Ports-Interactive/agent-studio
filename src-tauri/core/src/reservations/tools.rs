//! The tools chats coordinate this computer with (`pc_status`, `pc_reserve`, `pc_wait`,
//! `pc_release`, `pc_land`, `pc_stop` and `chat_message`), as SDK tools of Claude's agent_studio server and
//! Codex dynamic tools, and the hooks Claude chats run around their calls: the gate before each
//! command (`GATE`), which refuses other chats' commands while one holds the computer, and the
//! delivery of messages after each call (`MESSAGES`). The tools act for the conversation whose
//! CLI calls them, its sub-agents included, since a sub-agent may measure too; messages are for
//! the conversation's own agent. `pc_wait` waits as long as the computer stays reserved, so every
//! answer goes back through `Session::rx`, which the reply's loop writes to the CLI, and never
//! holds up the loop meanwhile.
//!
//! A command whose hook Claude Code got its answer to after 70 seconds, and one after 660, ran once, and
//! its model read nothing of the wait (2.1.358): so the gate may hold one (`HOLD`). A Gemini chat has
//! neither these tools nor a gate: what it runs keeps a window closed, and never waits itself.
use super::{Asker, Broker, Halt, Refusal, Start, Taken};
use crate::{context_files, providers::Executable};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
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
/// The same of a chat that makes a proposal. By its name it is refused where no reply is there to answer it
/// (`providers::parked`), which has no opinion of any other.
pub const KEPT_GATE: &str = "studio-pc-gate-kept";
/// The hook callback that hands a chat the messages other chats sent it.
const MESSAGES: &str = "studio-pc-messages";
/// The hook callback that says a sub-agent ended, whose build then waits for a slot no more.
const AGENT_ENDED: &str = "studio-pc-agent-ended";
/// The name Claude's agents call `pc_wait` by.
const CLAUDE_WAIT: &str = "mcp__agent_studio__pc_wait";
/// How long the gate holds a build, a game or a test run that only waits for a build slot or for
/// room, before it refuses it (requested 2026-12-24: "I'm slightly concerned may "unfocus" the
/// model"). Of a month's waits 81% ended sooner, and each had cost its agent a refusal to read, a
/// `pc_wait` to call and the command to run again. A held call says nothing: it starts later. A
/// longer wait is told, so that its agent works on something else meanwhile.
const HOLD: Duration = Duration::from_secs(120);
/// How long the CLI waits for the gate, which a running reply answers at once unless it holds the
/// call (`HOLD`). Claude Code refuses
/// the call once this passes, so a process parked between replies answers a turn of its own with
/// no opinion from its output reader (`pool::Lent`), and the turn's commands go ahead.
const GATE_TIMEOUT_SECONDS: u64 = 180;
/// How long the CLI waits for messages after a call, which a running reply also answers at once.
const MESSAGES_TIMEOUT_SECONDS: u64 = 10;
/// How long whose session a name means is looked for (`Session::find_addressee`): it takes
/// milliseconds on this computer and a tenth of a second inside a WSL distribution, and one that
/// stopped answering leaves nothing running.
const LOOKED_UP: Duration = Duration::from_secs(30);

pub const GUIDANCE: &str = "Chats run side by side on this computer. To measure performance, reserve it with pc_reserve, and to land on a main branch, use pc_land or pc_reserve with landing: true, reading their descriptions first (Claude: mcp__agent_studio__pc_reserve, mcp__agent_studio__pc_land); never reserve the computer for ordinary builds, tests or runs. When a command or MCP tool call of yours is refused because another chat reserved the computer, or a build because the builds running leave no room for it, call pc_wait, then run it again. When another chat asks you to hand over what you hold, finish what you need, then call pc_release. chat_message writes to another chat of the user's, which it starts where that chat rests, chat_read lists and reads their chats, and pc_status shows what runs on the computer now.";

/// What a Claude session begun before chats could reserve this computer (Agent Studio 1.4.0)
/// reads once, with its next reply's context (`Session::reservations_rule_changed`): its process
/// has the tools, but its first message never named them, and a system prompt cannot reach it,
/// since Claude Code keeps the one a session started with. A Codex thread keeps the tools it
/// started with, so one begun before has none to hear of.
pub fn guidance_added() -> String {
    format!("Agent Studio added this guidance after this conversation began: {GUIDANCE}")
}

const STATUS_DESCRIPTION: &str = "Show whether this computer is reserved for a performance measurement and by which chat, what other chats run on it now (commands and background work, and whether each finishes by itself), the programs chats left running outside their CLIs (editors, games, servers) with their program numbers, and the computer's busiest and largest programs with whose they are: a chat's, Agent Studio's, the system's, or the user's own (\"yours\"). Chats are named by title and id. Call it before pc_reserve.";
const RESERVE_DESCRIPTION: &str = "Reserve this computer for a performance measurement (a benchmark, profiling or a timing run) so that no other chat's work disturbs it. Chats otherwise work side by side: reserve only to measure performance, never for an ordinary build, test or game run. Reserve late: build, cook, stage and prepare everything first, and call pc_status: if programs the user started (\"yours\") use much CPU or memory, ask the user with studio_ask_user whether to close them or measure anyway, before reserving, so that no chat waits on the answer. Reserve once for a whole series of measured runs (five on/off pairs are one reservation), so the wait for other chats' work is paid once. Frame times need the whole computer: the processor feeds the GPU, so a build beside a game delays its frames. With scope: \"gpu\", reserve GPU work alone, for a measurement that reads only the GPU's own clock, such as what a pass costs or a GPU capture: then only other chats' games, editors, browser tests and MCP tool calls of programs here keep your window closed or wait, and their builds and headless tests run on beside it. Your window opens at the first moment no other chat runs heavy work; until then other chats work on, and only after a few minutes without such a moment do they start no more than what usually ends within five minutes (anything but a game or an editor once what your window waits for has run for half an hour), and nothing but light commands such as git status once that has finished. Programs chats left running, such as an editor or a game, keep running: stop those of chats that are not replying with pc_stop, and ask a replying chat that still works with one to hand it over with chat_message and hand_over: true, which your window then waits for. Then call pc_wait, which returns once the window opens, or after 10 minutes of holding the others' new work with the window still closed, saying what it waits for and whether that may take long, so you wait again or release; run the series at once (warm up, run several times), call pc_release right after the last run, and read logs, analyze and write up afterwards, since other chats wait until you release. Give every measured run an end of its own, about a minute after it should be over, and start each as a call of its own: one that hung kept eight chats waiting for hours. Reservations take turns, and one ends by itself when this reply ends.\nWith name or landing, reserve a thing instead of the computer, one chat at a time, across your calls: name holds anything else, such as a shared folder or an editor that holds a project's assets, and landing: true holds the landing turn of the repository this chat's folder belongs to, every checkout and worktree of it alike. Take the landing turn once the full pipeline passed on your branch merged with a freshly fetched main branch, not before it: under the turn, fetch again and push at once if the main branch has not moved, or merge what came and run again the checks it could affect, then push; release it with pc_release and landing: true right after the push, so chats land one at a time and none waits through another's whole pipeline. When another chat holds it, call pc_wait: it returns once your turn comes. A turn holds nothing else: other chats' commands still run. While you hold it, Git's landing steps (add, commit, fetch, merge, pull and push) run even when another chat measures this computer. It outlives this reply by a few minutes, for this chat's next reply to take on (a message the user sends ends a reply), and when work this chat runs under it, such as a build or a test run, uses no CPU for 10 minutes you hear it may have stalled, and after 20 the turn goes to the next chat in line, if one waits.";
const WAIT_DESCRIPTION: &str = "Wait for this computer, as long as it takes. Call it when a command, a build or an MCP tool call of yours was refused: it returns once that may run, because another chat's measurement ended or a build slot is free for it; then run it again. It also returns once your turn comes at a named reservation or a landing another chat holds, once your branch on a merge train (pc_land) landed or came back with the reason, and once the window of your own reservation opens: no other chat runs busy work then, at most idle work, such as a watcher between its checks. When you wait for several of these, whichever comes first ends the wait, the rest keeps its place in line, and the answer names it: do what came, then call pc_wait again. While your reservation holds other chats' new work and its window has not opened, it also returns every 10 minutes with what the window still waits for: call pc_wait again to keep waiting, or pc_release if the measurement can wait, and the other chats go on. A message from another chat ends the wait early: read it, then call pc_wait again if you still must wait.";
/// What Codex reads of `pc_wait` besides, in a thread whose `pc_wait` its code mode calls from a
/// cell, which yields while the agent goes on working, and that ends the wait (`CodexWait`). A
/// thread that calls it directly (`codex_chat::WAITS_NAMESPACE`) reads what Claude reads.
const CODEX_WAIT: &str = " It waits only while you do nothing else: another call or an answer of yours while it runs ends it, saying where this chat stands, so call it once nothing is left to do but what waits, and wait for its answer.";
/// What a Codex agent that went on working beside its `pc_wait` hears, before where its chat
/// stands (`Broker::went_on_status`). What comes for it later it hears as a message with its next
/// tool call (`Broker::grant_news`).
const WENT_ON: &str =
    "This wait ended: you went on working beside it, and pc_wait waits only while you do nothing else.";
const RELEASE_DESCRIPTION: &str = "End this chat's reservation of the computer right after the last measured run, before reading logs or writing up, so other chats go on. Returns a report: what kept the window closed and for how long, other chats' work that ran while it was open, how busy the computer was (this chat's processes apart from everything else, with the busiest other programs and whose they are), whether the measurement ran beside other heavy work and whose (a chat, Claude Code or Codex outside Agent Studio, the system or the user's programs), and how long other chats waited because of it. Read it before trusting the numbers: when its Measurement line says it ran beside other heavy work, tell the user and offer to measure again. With name or landing: true, release that named reservation or landing turn instead, right after you are done with it (a landing turn right after the push); without them, a chat that holds no reservation of the computer releases the named ones it holds, and only its name gives up a place in line. When the chat holding the computer asked this chat to hand over what it holds, pc_release hands over instead: Agent Studio stops the commands this chat runs in the background, closes the programs it left running, and holds its commands and MCP tool calls until that measurement ends. With background: true it releases nothing and only stops the commands this chat runs in the background, for another chat's measurement that waits for them.";
const LAND_DESCRIPTION: &str = "Land this chat's branch on its repository's main branch through the repository's merge train, instead of a landing turn, when the repository has one (.agent-studio/train.json in its main checkout; otherwise this says so, and you land with pc_reserve and landing: true). Call it once your branch, merged with a freshly fetched main branch, passed your own pipeline and is committed: the car carries the commit the branch's head is on now. The branch is the one checked out where this chat works now, a worktree it entered included, when that is in this chat's repository, else in its folder; path names another checkout or worktree. The train merges the cars queued, up to a few at a time, onto a fresh main branch, runs the repository's pipeline once, pushes and brings the main checkout up to date; a car that conflicts or breaks the pipeline comes back with the reason and its log, and the others land. Then call pc_wait: it returns once yours landed or came back. Calling it again after a new commit brings a waiting car up to date; pc_release with landing: true takes a car that has not left yet off the train. A car needs no running reply: what became of it reaches this chat with its next tool call.";
const STOP_DESCRIPTION: &str = "Stop programs a chat left running on this computer outside its CLI, such as an editor, a game or a server, by the program numbers pc_status lists for it, and with background: true the background work its CLI keeps. Only for a chat that is not replying now, or this chat's own programs: ask a replying chat to hand over instead, with chat_message and hand_over: true. A program with a window is asked to close as its close button asks, so it may still ask about unsaved work; one without a window is ended. Programs the user started are never a chat's: ask the user about those.";
const MESSAGE_DESCRIPTION: &str = "Send a message to another chat of the user's: its agent reads it, not the user. One that replies on this computer reads it with its next tool call, or at once while it only waits. One at rest, also in History, is started by it and goes on with its own account and model, which uses that account's limit, so it is started only where something is needed of it: say in answer_goes where its answer goes. here: back to you, who need an answer or work from it, be it to tell the user in this chat. It comes as a message once both it and your reply have ended, so you may simply end your turn, or sooner through chat_wait. there: it stays in that chat, where the user, who told you to write to it, reads it. nowhere: nothing is needed of it, you only tell it something. That isn't sent to a chat at rest, which finds what you changed in the code once it goes on. To answer what another chat's agent asked you, give answers in place of answer_goes: the number its message names. That reaches it whether or not it still replies. Name the chat by its title or its id, as chat_read lists it or pc_status names it. A chat you started with chat_start needs no answer_goes, and its reply comes back to you as its first does: account, model and reasoning then change what it goes on with, such as another account once its own reached a usage limit. With hand_over: true, the chat holding the computer for a measurement asks that chat to hand over what it holds, such as an editor it still works with: that chat's commands and MCP tool calls run again until it hands over with pc_release, and your window waits until it does or its reply ends; Agent Studio then stops the commands it runs in the background and closes the programs it left running.";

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
                "scope":{"type":"string","enum":["computer","gpu"],"description":"What the measurement reserves: the whole computer (the default, and for frame times), or GPU work alone, for the GPU's own times, beside which other chats' builds and headless tests run on."},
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
                "landing":{"type":"boolean","description":"Release this chat's landing turn, and take its branch off a merge train it has not left on yet."},
                "background":{"type":"boolean","description":"Release nothing, and stop the commands this chat runs in the background, for another chat's measurement that waits for them."}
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
                "chat":{"type":"string","minLength":1,"description":"The chat, by its title or its id."},
                "message":{"type":"string","minLength":1,"description":"The message."},
                "answer_goes":{"type":"string","enum":["here","there","nowhere"],"description":"Where what that chat answers goes: here, back to you, who need an answer or work from it, be it to tell the user in this chat; there, it stays in that chat, where the user, who told you to write to it, reads it; nowhere, nothing is needed of it: you only tell it something. Always say it, but to a chat you started or with answers."},
                "answers":{"type":"integer","minimum":1,"description":"With an answer to what that chat's agent asked you: the number its message names."},
                "hand_over":{"type":"boolean","description":"Ask that chat to hand over what it holds for this chat's measurement. Only while this chat holds the computer."},
                "account":{"type":"string","description":"For a chat at rest that you started: the account of its provider it goes on with."},
                "model":{"type":"string","description":"For a chat at rest that you started: the model it goes on with."},
                "reasoning":{"type":"string","description":"For a chat at rest that you started: the reasoning level it goes on with."}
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
/// The tools that read and write files, which the gate is asked about too in a chat that worked in another
/// worktree before, whose files are another chat's by now (`worktrees::names`).
const FILES: &str = "^(Read|Edit|MultiEdit|Write|NotebookEdit|Grep|Glob|LSP)$";
const FILE_TOOLS: [&str; 8] = [
    "Read",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "Grep",
    "Glob",
    "LSP",
];

/// The `hooks` field of a Claude chat's `initialize` request: the gate before commands and MCP
/// tool calls, and the delivery of messages after every call. One that fails, as a command does that
/// ends with an error or is stopped, has an event of its own: until 2026-12-29 nothing came with it, and
/// an agent whose command its user had stopped never heard why (powershell.rs).
pub fn hooks() -> Value {
    json!({
        "PreToolUse":[{"matcher":GATED,"hookCallbackIds":[GATE],"timeout":GATE_TIMEOUT_SECONDS}],
        "PostToolUse":[{"hookCallbackIds":[MESSAGES],"timeout":MESSAGES_TIMEOUT_SECONDS}],
        "PostToolUseFailure":[{"hookCallbackIds":[MESSAGES],"timeout":MESSAGES_TIMEOUT_SECONDS}],
        "SubagentStop":[{"hookCallbackIds":[AGENT_ENDED],"timeout":MESSAGES_TIMEOUT_SECONDS}]
    })
}

/// The same for a chat that works on a proposal (`context_files::keeps`): the gate is asked about the
/// tools that write files too. And in one that `has_moved` to another worktree than before, about all that
/// reach a file.
pub fn hooks_in(folder: Option<&str>, has_moved: bool) -> Value {
    let mut hooks = hooks();
    let asks = |matcher: &str, callback: &str| json!({"matcher":matcher,"hookCallbackIds":[callback],"timeout":GATE_TIMEOUT_SECONDS});
    if folder.is_some_and(context_files::is_proposal) {
        let writes = context_files::WRITES;
        hooks["PreToolUse"] = json!([asks(GATED, KEPT_GATE), asks(writes, KEPT_GATE)]);
    } else if has_moved {
        hooks["PreToolUse"] = json!([asks(GATED, GATE), asks(FILES, GATE)]);
    }
    hooks
}

/// What a reply waits for in `pc_wait`, as `Broker::wait` tells it, for its time ledger.
pub type Held = Arc<dyn Fn(Option<&'static str>) + Send + Sync>;
/// Where a reply hears which chat a message of its agent's went to: the record of the call that sent
/// it, and the chat as tools name it (`Session::find_addressee`).
pub type Found = mpsc::UnboundedSender<(String, String)>;

/// Whether the agent that calls `tool` with `input` waits for it to end (`Start::awaited`): a Monitor
/// watches on.
fn awaited(tool: &str, input: &Value) -> bool {
    matches!(tool, "Bash" | "PowerShell") && input["run_in_background"] != true
}

/// A shell call the gate is asked about, which it may hold for longer than the hook that asks lasts.
pub(super) struct Shell {
    pub chat: String,
    pub agent: Option<String>,
    pub command: String,
    pub folders: Vec<PathBuf>,
    pub call: Option<String>,
    /// The name its agent calls `pc_wait` by.
    pub wait: &'static str,
    pub awaited: bool,
}
impl Shell {
    fn asker(&self) -> Asker<'_> {
        Asker {
            chat: &self.chat,
            agent: self.agent.as_deref(),
        }
    }
    /// Asks the gate: why the call must wait, or None once it may start.
    pub fn ask(&self, broker: &Broker) -> Option<Refusal> {
        let folders: Vec<_> = self.folders.iter().map(PathBuf::as_path).collect();
        broker.start(&Start {
            asker: self.asker(),
            command: &self.command,
            folders: &folders,
            call: self.call.as_deref(),
            wait: self.wait,
            awaited: self.awaited,
        })
    }
    /// Holds the call the gate would turn back with `refusal` until a slot or room is kept for its
    /// place in line, for as long as `most`, then asks again: None once it may start. Its reply's
    /// time report counts it as on hold.
    pub async fn held(&self, broker: &Broker, refusal: Refusal, most: Duration) -> Option<Refusal> {
        let _on_hold = OnHold::new(broker, self.asker());
        let until = tokio::time::Instant::now() + most;
        let mut refusal = refusal;
        loop {
            let left = until.saturating_duration_since(tokio::time::Instant::now());
            // A place that went with its chat's reply is asked for no more.
            let place = match refusal.place {
                Some(place) if broker.room(place, left).await => place,
                _ => return Some(refusal),
            };
            // It asks for that place itself now, and a hook of Codex's may not say which call it is.
            broker.at_gate(place, false);
            refusal = self.ask(broker)?;
            // The memory a slot was kept for may be gone again, and then it waits on.
            match refusal.place {
                Some(place) if tokio::time::Instant::now() < until => broker.at_gate(place, true),
                _ => return Some(refusal),
            }
        }
    }
}
/// The time a chat's own agent has a call held, for its reply's time report, until dropped.
struct OnHold<'a> {
    broker: &'a Broker,
    asker: Asker<'a>,
}
impl<'a> OnHold<'a> {
    fn new(broker: &'a Broker, asker: Asker<'a>) -> Self {
        broker.holds_call(asker, true);
        Self { broker, asker }
    }
}
impl Drop for OnHold<'_> {
    fn drop(&mut self) {
        self.broker.holds_call(self.asker, false);
    }
}

/// A call of Claude's the gate holds: the hook it answers, why it would refuse the call, and how it
/// ends before there is room: true to keep its place in line, false, or dropped, to give it up.
struct Holding {
    request: Value,
    reason: String,
    end: oneshot::Sender<bool>,
}
type Holdings = Arc<std::sync::Mutex<HashMap<String, Holding>>>;
/// Claude's calls of these tools not answered yet, by their number, each with its answer when its
/// reply ends first (`Session::let_go`); and how many there were.
type Calls = Arc<std::sync::Mutex<(HashMap<u64, Value>, u64)>>;
/// Requests of these tools' own to the reply's Codex app-server that it has not answered yet, by
/// their id.
type Asked = Arc<std::sync::Mutex<HashMap<String, oneshot::Sender<Value>>>>;
/// How long it has to answer one: a liveness bound.
const ANSWERS: Duration = Duration::from_secs(5);

/// Stops commands a chat runs in the background through its reply's CLI, to which `tx` writes, as
/// the chat's own agent would: a Claude CLI ends their tasks, and a Codex app-server the terminals it
/// keeps running for the chat's threads.
fn halt(tx: mpsc::UnboundedSender<Value>, asked: Asked) -> Halt {
    Arc::new(move |works| {
        let (tx, asked) = (tx.clone(), asked.clone());
        Box::pin(async move {
            let mut threads: BTreeMap<String, HashSet<String>> = BTreeMap::new();
            for work in works {
                let codex = work.id.strip_prefix("codex:");
                if let Some(task) = &work.task {
                    let id = format!("studio-hand-over-{}", uuid::Uuid::new_v4());
                    let _ = tx.send(json!({"type":"control_request","request_id":id,"request":{
                        "subtype":"stop_task","task_id":task
                    }}));
                } else if let Some((thread, item)) = codex.and_then(|id| id.split_once(':')) {
                    let items = threads.entry(thread.into()).or_default();
                    items.insert(item.into());
                }
            }
            for (thread, items) in threads {
                terminate(&tx, &asked, &thread, &items).await;
            }
        })
    })
}

/// Has Codex end the commands `items` it keeps running in the background of `thread`, page by page
/// (`thread/backgroundTerminals`, experimental). A Codex without them answers with an error.
async fn terminate(
    tx: &mpsc::UnboundedSender<Value>,
    asked: &Asked,
    thread: &str,
    items: &HashSet<String>,
) {
    let mut params = json!({"threadId":thread});
    while let Some(page) = ask(tx, asked, "thread/backgroundTerminals/list", &params).await {
        for terminal in page["data"].as_array().into_iter().flatten() {
            let its = |item: &str| items.contains(item);
            if terminal["itemId"].as_str().is_some_and(its) {
                let end = json!({"threadId":thread,"processId":terminal["processId"]});
                ask(tx, asked, "thread/backgroundTerminals/terminate", &end).await;
            }
        }
        params["cursor"] = page["nextCursor"].clone();
        if params["cursor"].is_null() {
            break;
        }
    }
}

/// Asks the reply's Codex app-server for `method`: its result, or None when it refuses or does not
/// answer in time.
async fn ask(
    tx: &mpsc::UnboundedSender<Value>,
    asked: &Asked,
    method: &str,
    params: &Value,
) -> Option<Value> {
    let waiting = || {
        asked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    // No number, by which the reply's own requests go.
    let id = format!("studio-pc-{}", uuid::Uuid::new_v4());
    let (answer, answers) = oneshot::channel();
    waiting().insert(id.clone(), answer);
    let sent = tx.send(json!({"id":id,"method":method,"params":params}));
    let answer = match sent {
        Ok(()) => tokio::time::timeout(ANSWERS, answers).await.ok(),
        Err(_) => None,
    };
    waiting().remove(&id);
    answer?.ok()?.get("result").cloned()
}

/// What an agent reads of a call its chat's reply ended before: a sub-agent's in the background, which
/// goes on into the next.
const REPLY_ENDED_FIRST: &str = "This call ended without its answer: this chat's reply ended while it ran. Make it again if you still need it.";

/// The answer to a Claude SDK call of a tool, as `request` and the `id` of its message name it.
fn call_answer(request: &Value, id: &Value, text: &str, error: bool) -> Value {
    json!({"type":"control_response","response":{"subtype":"success","request_id":request,"response":{"mcp_response":{
        "jsonrpc":"2.0","id":id,"result":{"isError":error,"content":[{"type":"text","text":text}]}
    }}}})
}

/// The answer to one of Claude's hooks.
fn hook_answer(request: &Value, output: Value) -> Value {
    json!({"type":"control_response","response":{
        "subtype":"success","request_id":request,"response":output
    }})
}
/// What a hook answers to refuse its call, with why.
fn deny(reason: &str) -> Value {
    json!({"hookSpecificOutput":{
        "hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":reason
    }})
}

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
    /// The sub-agent that made a call of these tools, by the call: Claude Code asks the gate about it
    /// first, naming that agent, and the call itself names none.
    agents: std::sync::Mutex<HashMap<String, String>>,
    /// The calls the gate holds, by the request of the hook each waits in.
    holding: Holdings,
    calls: Calls,
    /// How long it holds one: `HOLD`, unless a test waits less.
    hold: Duration,
    tx: mpsc::UnboundedSender<Value>,
    /// Answers to the reply's calls, to write to its CLI as they come.
    pub rx: mpsc::UnboundedReceiver<Value>,
    cancel: CancellationToken,
    /// Codex's waits not answered yet, by the id of their request as JSON text.
    codex_waits: Arc<std::sync::Mutex<HashMap<String, CodexWait>>>,
    asked: Asked,
    /// The reply's Codex app-server offers Agent Studio's waits outside code mode
    /// (`Process::direct_waits`), so a call of `pc_wait` in their namespace is a direct one.
    direct_waits: std::sync::atomic::AtomicBool,
}

impl Drop for Session {
    fn drop(&mut self) {
        // A call still waiting ends with its reply, one the gate holds too, and it reads no more
        // messages.
        self.cancel.cancel();
        self.holdings().clear();
        self.broker.detach(&self.run_id);
    }
}

impl Session {
    pub fn new(broker: Arc<Broker>, conversation: &str, run_id: &str) -> Self {
        broker.attach(run_id, conversation, None);
        let (tx, rx) = mpsc::unbounded_channel();
        let asked = Asked::default();
        broker.halts(run_id, halt(tx.clone(), asked.clone()));
        Self {
            broker,
            conversation: conversation.into(),
            run_id: run_id.into(),
            folder: None,
            working: std::sync::Mutex::new(None),
            held: None,
            agents: std::sync::Mutex::default(),
            holding: Arc::default(),
            calls: Arc::default(),
            hold: HOLD,
            tx,
            rx,
            cancel: CancellationToken::new(),
            codex_waits: Arc::default(),
            asked,
            direct_waits: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Has the gate hold a call for as long as `hold`, not `HOLD`.
    #[cfg(test)]
    pub fn holds(&mut self, hold: Duration) {
        self.hold = hold;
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

    /// Where the reply hears what it waits for, in `pc_wait` or at the gate.
    pub fn held(&mut self, held: Held) {
        self.broker.hears(&self.run_id, held.clone());
        self.held = Some(held);
    }

    /// Shows the messages this reply reads in its Work history, through `sink`.
    pub fn show(&self, sink: super::Sink) {
        self.broker
            .attach(&self.run_id, &self.conversation, Some(sink));
    }

    /// Finds out which chat a message of Claude Code's own SendMessage went to, where it is one of this
    /// computer's (`peers`), and tells `found`: the record of the call that sent it, and the chat as tools
    /// name it. `sent` is that record with the session the call names, and `exe` the CLI that ran it, whose
    /// list of sessions tells whom a name means. The reply goes on meanwhile: that list takes time inside
    /// a WSL distribution, and so does the title of a long chat, which all of it is read for.
    pub fn find_addressee(&self, exe: &Executable, sent: (String, String), found: &Found) {
        let (record, to) = sent;
        let (broker, from) = (self.broker.clone(), self.conversation.clone());
        let (exe, found) = (exe.clone(), found.clone());
        let finds = async move {
            let looked = tokio::time::timeout(LOOKED_UP, super::peers::targets(&exe, &to)).await;
            let Ok(targets) = looked else { return };
            let named = crate::panics::spawn_blocking(move || broker.addressee(&from, &targets));
            if let Ok(Some(chat)) = named.await {
                let _ = found.send((record, chat));
            }
        };
        // The list is that of the account the reply runs with.
        crate::runtime::spawn(crate::profiles::scope(crate::profiles::current(), finds));
    }

    /// The messages this reply reads at once while it only waits (`Mail`).
    pub fn mail(&self) -> Mail {
        Mail {
            changes: self.broker.version.subscribe(),
            broker: self.broker.clone(),
            conversation: self.conversation.clone(),
            refused: None,
        }
    }

    /// The Codex thread this reply's own agent works in, whose commands take its messages.
    pub fn thread(&self, thread: &str) {
        self.broker.thread(&self.run_id, thread);
    }

    /// The answer to one of Claude's hooks of these tools: the gate before a command, or the
    /// messages after a call. `Some(None)` when the gate holds the call, whose answer comes
    /// through `rx`. None for any other line.
    pub fn gate(&self, value: &Value) -> Option<Option<Value>> {
        let request = &value["request"];
        if value["type"] != "control_request" || request["subtype"] != "hook_callback" {
            return None;
        }
        let callback = request["callback_id"].as_str()?;
        if ![GATE, KEPT_GATE, MESSAGES, AGENT_ENDED].contains(&callback) {
            return None;
        }
        let input = &request["input"];
        // A sub-agent's call names its agent: messages are for the chat's own.
        let agent = input["agent_id"].as_str().filter(|id| !id.is_empty());
        let cwd = input["cwd"]
            .as_str()
            .map(str::trim)
            .filter(|cwd| !cwd.is_empty());
        // Where the chat's own agent works now, which each hook tells: a worktree it entered.
        if let Some(cwd) = cwd.filter(|_| agent.is_none()) {
            *self
                .working
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cwd.into());
        }
        let asker = Asker {
            chat: &self.conversation,
            agent,
        };
        let answer = |output: Value| Some(Some(hook_answer(&value["request_id"], output)));
        if callback == MESSAGES {
            // Claude Code takes an answer by the name of the event it asked for alone.
            let event = input["hook_event_name"].as_str().unwrap_or("PostToolUse");
            return answer(match self.broker.deliver(asker) {
                Some(messages) => json!({"hookSpecificOutput":{
                    "hookEventName":event,"additionalContext":messages
                }}),
                None => json!({}),
            });
        }
        if callback == AGENT_ENDED {
            self.broker.agent_ended(asker);
        }
        if input["hook_event_name"] != "PreToolUse" {
            return answer(json!({}));
        }
        let asked = input["tool_use_id"]
            .as_str()
            .or_else(|| request["tool_use_id"].as_str());
        // The call's activity identity, as the tool decoder names a Claude call.
        let call = asked.map(|id| format!("claude:{id}"));
        let tool = input["tool_name"].as_str().unwrap_or_default();
        // One that works on a proposal changes its copies alone.
        let folder = self.folder.as_deref().map(|own| own.to_string_lossy());
        let input_of = &input["tool_input"];
        let kept = folder
            .and_then(|own| context_files::keeps(&own, input["cwd"].as_str(), tool, input_of));
        // One that names a worktree the chat worked in before would reach another chat's files.
        let names = crate::worktrees::names::of(&self.conversation);
        let refused = kept.or_else(|| names.and_then(|names| names.refuses(input_of, cwd)));
        if let Some(reason) = refused {
            return answer(deny(&reason));
        }
        if context_files::is_writing(tool) || FILE_TOOLS.contains(&tool) {
            return answer(json!({}));
        }
        if let Some(reason) = crate::powershell::refuses(&self.broker, tool) {
            return answer(deny(&with_news(&self.broker, asker, reason.into())));
        }
        let refusal = match crate::protocol::activity::mcp_tool(tool) {
            Some((server, called)) => self
                .broker
                .gate_call(asker, server, called, call.as_deref(), CLAUDE_WAIT)
                .map(|reason| Refusal {
                    reason,
                    place: None,
                }),
            // Agent Studio's own tools, pc_wait among them, answer for themselves.
            None if tool.starts_with("mcp__") => {
                if let (Some(id), Some(agent)) = (asked, agent) {
                    self.agents().insert(id.into(), agent.into());
                }
                None
            }
            None => {
                let shell = Shell {
                    chat: self.conversation.clone(),
                    agent: agent.map(String::from),
                    command: input["tool_input"]["command"]
                        .as_str()
                        .unwrap_or_default()
                        .into(),
                    // Where it runs, whose repository sizes a build: the folder its agent works
                    // in, a sub-agent's own worktree included, else the chat's.
                    folders: cwd
                        .map(PathBuf::from)
                        .into_iter()
                        .chain(self.folder.clone())
                        .collect(),
                    call,
                    wait: CLAUDE_WAIT,
                    awaited: awaited(tool, &input["tool_input"]),
                };
                match shell.ask(&self.broker) {
                    // All it waits for is a slot or room: it starts once there is some.
                    Some(refusal) if refusal.place.is_some() => {
                        self.hold_call(shell, refusal, value["request_id"].clone());
                        return Some(None);
                    }
                    refusal => refusal,
                }
            }
        };
        answer(match refusal {
            Some(refusal) => deny(&with_news(&self.broker, asker, refusal.reason)),
            // No opinion: the command runs as it would without the gate.
            None => json!({}),
        })
    }

    /// `gate`, for a line it answers at once.
    #[cfg(test)]
    pub fn answers(&self, value: &Value) -> Option<Value> {
        self.gate(value)
            .map(|answer| answer.expect("an answer at once"))
    }

    /// Holds `shell`'s call, which the gate would turn back with `refusal`, and answers its hook,
    /// `request`, once it may start or has waited `HOLD`.
    fn hold_call(&self, shell: Shell, refusal: Refusal, request: Value) {
        let (end, mut ends) = oneshot::channel();
        let key = request.to_string();
        let holding = Holding {
            request: request.clone(),
            reason: refusal.reason.clone(),
            end,
        };
        let place = refusal.place;
        // From now on: the next call of its agent comes right behind it.
        if let Some(place) = place {
            self.broker.at_gate(place, true);
        }
        self.holdings().insert(key.clone(), holding);
        let (broker, holdings, tx) = (self.broker.clone(), self.holding.clone(), self.tx.clone());
        let most = self.hold;
        crate::runtime::spawn(async move {
            let refusal = tokio::select! {
                refusal = shell.held(&broker, refusal, most) => refusal,
                // Its CLI gave it up, or its reply let go of it.
                keeps = &mut ends => {
                    match (place, keeps.unwrap_or(false)) {
                        (Some(place), true) => broker.at_gate(place, false),
                        (Some(place), false) => broker.give_up(place, false),
                        (None, _) => {}
                    }
                    return;
                }
            };
            let output = match refusal {
                Some(refusal) => deny(&with_news(&broker, shell.asker(), refusal.reason)),
                None => json!({}),
            };
            // Answered while it still counts as held, or by who let go of it (`let_go`): once.
            let mut holdings = holdings
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if holdings.remove(&key).is_some() {
                let _ = tx.send(hook_answer(&request, output));
            }
        });
    }

    /// Reads a line of Claude's for the calls the gate holds: one it gave up, as when its turn was
    /// stopped, leaves the line, and so does a sub-agent that was stopped or failed, of which no hook
    /// tells (`AGENT_ENDED`), but the notification of its end does, by the same id.
    pub fn observe(&self, value: &Value) {
        if value["subtype"] == "task_notification" && value["type"] == "system" {
            self.broker.agent_ended(Asker {
                chat: &self.conversation,
                agent: value["task_id"].as_str(),
            });
        }
        if value["type"] == "control_cancel_request" {
            let given_up = self.holdings().remove(&value["request_id"].to_string());
            if let Some(holding) = given_up {
                let _ = holding.end.send(false);
            }
        }
    }

    /// Refuses the calls the gate still holds and ends those of these tools under way, as this reply
    /// ends while its CLI goes on: what a sub-agent runs in the background may have one waiting, which
    /// nothing would answer after it. Until 2026-12-24 its `pc_wait` waited for good. The answers to
    /// write to the CLI, with those that came for it and were not written yet.
    pub fn let_go(&mut self) -> Vec<Value> {
        let holding: Vec<Holding> = self.holdings().drain().map(|(_, held)| held).collect();
        let refused = holding.into_iter().map(|held| {
            let _ = held.end.send(true);
            hook_answer(&held.request, deny(&held.reason))
        });
        let mut answers: Vec<Value> = refused.collect();
        let mut calls = self
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        answers.extend(calls.0.drain().map(|(_, unanswered)| unanswered));
        drop(calls);
        answers.extend(std::iter::from_fn(|| self.rx.try_recv().ok()));
        answers
    }

    fn agents(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn holdings(&self) -> std::sync::MutexGuard<'_, HashMap<String, Holding>> {
        self.holding
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
        let agent = m["params"]["_meta"]["claudecode/toolUseId"]
            .as_str()
            .and_then(|call| self.agents().remove(call));
        let (calls, tx) = (self.calls.clone(), self.tx.clone());
        let number = {
            let mut calls = calls
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            calls.1 += 1;
            let number = calls.1;
            let unanswered = call_answer(&request_id, &id, REPLY_ENDED_FIRST, true);
            calls.0.insert(number, unanswered);
            number
        };
        let args = m["params"]["arguments"].clone();
        self.spawn(name, args, agent, None, move |text, error| {
            // Answered while it still counts as under way, or by who let go of it: once.
            let mut calls = calls
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if calls.0.remove(&number).is_some() {
                let _ = tx.send(call_answer(&request_id, &id, &text, error));
            }
        });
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
        let agent = self
            .broker
            .sub_agent(&self.conversation, p["threadId"].as_str())
            .map(String::from);
        let tx = self.tx.clone();
        self.spawn(name, p["arguments"].clone(), agent, early, move |text, error| {
            let _ = tx.send(json!({"id":id,"result":{"success":!error,"contentItems":[{"type":"inputText","text":text}]}}));
        });
        Some(())
    }

    /// Reads a line of this reply's Codex app-server for its waits (`CodexWait`): one that
    /// Codex gave up ends without an answer, and one whose agent went on working beside it ends
    /// with where the chat stands, so the chat no longer counts as waiting for the computer. And for
    /// what it answers these tools' own requests (`ask`), and the steps of its agents, by which the
    /// commands they left running in the background are told (`Broker::codex_stepped`).
    pub fn codex_seen(&self, value: &Value) {
        let Some(method) = value["method"].as_str() else {
            let id = value["id"].as_str().unwrap_or_default();
            let mut asked = self
                .asked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(answer) = asked.remove(id) {
                let _ = answer.send(value.clone());
            }
            return;
        };
        if let Some(thread) = value["params"]["threadId"].as_str() {
            // A command that begins may be the next of a script its agent still waits for.
            let step = value["params"]["item"]["type"].as_str();
            let step = step.is_some_and(|kind| !matches!(kind, "commandExecution" | "userMessage"));
            match method {
                "thread/tokenUsage/updated" => {
                    self.broker.codex_stepped(&self.run_id, thread, false)
                }
                "item/started" if step => self.broker.codex_stepped(&self.run_id, thread, true),
                _ => {}
            }
        }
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

    /// Runs a call of one of these tools, made by the chat's own agent or its sub-agent `agent`,
    /// whose answer `answer` sends through `rx`. `early`, a Codex wait's
    /// request id and what ends it before what it waits for comes, may end it first.
    fn spawn(
        &self,
        name: &str,
        args: Value,
        agent: Option<String>,
        early: Option<(String, oneshot::Receiver<Early>)>,
        answer: impl FnOnce(String, bool) + Send + 'static,
    ) {
        let (broker, conversation, run_id) = (
            self.broker.clone(),
            self.conversation.clone(),
            self.run_id.clone(),
        );
        let (cancel, name) = (self.cancel.clone(), name.to_string());
        let context = Context {
            folder: self.folder.clone(),
            working: self
                .working
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
            held: self.held.clone(),
            agent,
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
                    Early::WentOn => {
                        let asker = context.asker(&conversation);
                        let status = broker.went_on_status(asker);
                        with_messages(&broker, asker, Ok(format!("{WENT_ON} {status}")))
                    }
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
            answer(text, error);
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
    /// When what its turn refused last was handed to it: that waits for its next call, and only what came
    /// since is handed to the turn again.
    refused: Option<std::time::Instant>,
}
/// What an agent whose turn had ended hears after such a message.
pub const WHILE_WAITING: &str = "This reached you while you only wait for background work, which goes on. If it asks something of you, do that now; then end your turn again, and you are re-invoked when that work finishes.";
/// What a resting agent hears after one, which ended its rest.
pub const WHILE_RESTING: &str = "This reached you while you slept, and woke you. If it asks something of you, do that now; then go on with your work, and sleep again when nothing else is left to do meanwhile.";
/// What it hears once a call it left running beside its rest, as Codex's code mode lets it, has its
/// answer: the window of its measurement opened, the user answered or a workflow run ended.
pub const ANSWERED_WHILE_RESTING: &str = "Agent Studio: a call you left running was answered while you slept, and this woke you. Read its result now, then go on with your work.";
impl Mail {
    /// Returns once a message waits for the chat, for its `turn` one that this did not refuse.
    pub async fn arrives(&mut self, turn: bool) {
        let since = self.refused.filter(|_| turn);
        while !self.broker.has_mail(&self.conversation, since) {
            tokio::select! {
                changed = self.changes.changed() => if changed.is_err() {
                    return std::future::pending().await;
                },
                // What a sub-agent left unheard comes with time alone.
                _ = tokio::time::sleep(super::UNHEARD) => {}
            }
        }
    }

    /// Whether one waits that its agent is to read at once, whatever it does (`notices`).
    pub fn presses(&self) -> bool {
        self.broker.presses(&self.conversation, self.refused)
    }

    /// Another turn begins, which takes what the last one refused.
    pub fn turns(&mut self) {
        self.refused = None;
    }

    /// Keeps what its agent is handed until its CLI took it.
    pub fn handed(&self) -> Handed {
        Handed {
            broker: self.broker.clone(),
            conversation: self.conversation.clone(),
            sent: HashMap::new(),
        }
    }

    /// Takes the messages waiting for the chat, which its agent reads.
    pub fn read(&self) -> Option<String> {
        self.broker.deliver(self.conversation.as_str())
    }

    /// Takes them for its turn, which may refuse them (`Handed`).
    pub(crate) fn hand(&self) -> Option<Taken> {
        let asker = self.conversation.as_str().into();
        let taken = self.broker.take_messages(asker, false);
        taken.map(|(taken, _)| taken)
    }
}

/// What a Codex chat's agent was handed in the middle of its turn, by the request that carries it, until
/// Codex took it. What it refuses, or a turn that ends first leaves behind, was never read.
pub struct Handed {
    broker: Arc<Broker>,
    conversation: String,
    sent: HashMap<u64, Taken>,
}
impl Handed {
    pub(crate) fn sent(&mut self, id: u64, taken: Taken) {
        self.sent.insert(id, taken);
    }

    /// Codex answered the request `id`: its agent reads it, or it waits again in `mail`.
    pub fn answered(&mut self, id: u64, accepted: bool, mail: &mut Mail) {
        let Some(taken) = self.sent.remove(&id) else {
            return;
        };
        if accepted {
            self.broker.heard(&self.conversation, taken);
            return;
        }
        mail.refused = mail.refused.max(Some(taken.at));
        self.broker.refused(&self.conversation, taken);
    }
}
impl Drop for Handed {
    fn drop(&mut self) {
        for (_, taken) in self.sent.drain() {
            self.broker.refused(&self.conversation, taken);
        }
    }
}

/// What a reply's calls act with besides their arguments.
struct Context {
    folder: Option<std::path::PathBuf>,
    /// Where the chat's own agent worked when it called (`Session::working`).
    working: Option<std::path::PathBuf>,
    held: Option<Held>,
    /// The sub-agent that called; none for the chat's own agent.
    agent: Option<String>,
}
impl Context {
    fn asker<'a>(&'a self, chat: &'a str) -> Asker<'a> {
        Asker {
            chat,
            agent: self.agent.as_deref(),
        }
    }
}

/// What an agent hears that writes to a chat as it replies, and names what that is to go on with.
pub const ITS_OWN: &str = "account, model and reasoning change what a chat you started goes on with once its reply has ended. Wait for it with chat_wait, or stop it with chat_stop.";

/// Where the answer to a message goes, as its agent says.
fn answer_goes(given: &Value) -> Result<Option<super::Answer>, String> {
    serde_json::from_value(given.clone())
        .map_err(|_| "answer_goes takes \"here\", \"there\" or \"nowhere\".".into())
}

/// The fields each tool takes.
fn fields(name: &str) -> &'static [&'static str] {
    match name {
        RESERVE => &["purpose", "minutes", "scope", "name", "landing"],
        RELEASE => &["name", "landing", "background"],
        LAND => &["purpose", "path"],
        STOP => &["chat", "programs", "background"],
        // `text` too, as an agent may name the message.
        MESSAGE => &[
            "chat",
            "message",
            "answer_goes",
            "answers",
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
                    context.asker(conversation),
                    Ok(broker.take_turn(
                        run_id,
                        context.asker(conversation),
                        &key,
                        &name,
                        landing,
                        purpose,
                    )),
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
            let asker = context.asker(conversation);
            let text = broker.reserve_scoped(run_id, asker, purpose, minutes, scope);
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
            // What a sub-agent waits for is its own time, not what the reply waits on.
            let held = context.held.clone().filter(|_| context.agent.is_none());
            return broker
                .wait(context.asker(conversation), cancel, &move |reason| {
                    if let Some(held) = &held {
                        held(reason);
                    }
                })
                .await;
        }
        RELEASE if args["background"] == true => {
            if named()?.is_some() {
                return Err(
                    "background stands alone: release the turn or the name in a call of its own."
                        .into(),
                );
            }
            // As a hand-over, it ends what it began though its reply is stopped meanwhile.
            let (over, chat) = (broker.clone(), conversation.to_string());
            let agent = context.agent.clone();
            let stopped = crate::runtime::spawn(async move {
                let asker = Asker {
                    chat: &chat,
                    agent: agent.as_deref(),
                };
                over.stop_background(asker).await
            });
            let failed = |_| "Could not stop what this chat runs in the background.".to_string();
            stopped.await.map_err(failed).and_then(|stopped| stopped)
        }
        RELEASE => match named()? {
            // A landing turn, and the chat's branch waiting for a merge train.
            Some((key, name, true)) => {
                let turns = broker.release_turns(context.asker(conversation), Some(&key));
                let cars = broker.withdraw(context.asker(conversation));
                match (turns, cars) {
                    (None, None) => Err(format!(
                        "This chat holds no turn at {name}, waits for none, and has no branch{} waiting for a merge train.",
                        if context.agent.is_some() { " of yours" } else { "" }
                    )),
                    (turns, cars) => Ok([turns, cars].into_iter().flatten().collect::<Vec<_>>().join("\n")),
                }
            }
            Some((key, name, false)) => broker
                .release_turns(context.asker(conversation), Some(&key))
                .ok_or_else(|| format!("This chat holds no turn at {name}, and waits for none.")),
            None => {
                // It closes what the chat left running even if its reply is stopped meanwhile: one
                // cut short kept the window that waits for it closed for good.
                let (over, chat) = (broker.clone(), conversation.to_string());
                let agent = context.agent.clone();
                let over = crate::runtime::spawn(async move {
                    let asker = Asker {
                        chat: &chat,
                        agent: agent.as_deref(),
                    };
                    over.hand_over(asker).await
                });
                let asker = context.asker(conversation);
                match over.await.ok().flatten() {
                    Some(result) => result,
                    None => broker.release_unnamed(asker),
                }
            }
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
            broker.land(context.asker(conversation), &checkout, purpose)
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
            // What a chat's agent writes to another goes through the app (`workflow_calls`), but for an ask to
            // hand over, what goes to a job, which reads nothing, and an orchestrator's to whoever replies.
            if ["account", "model", "reasoning"]
                .iter()
                .any(|field| args[field].as_str().is_some_and(|v| !v.trim().is_empty()))
            {
                return Err(ITS_OWN.into());
            }
            if args["hand_over"] == true {
                broker.message(conversation, chat()?, text, true)
            } else {
                broker.write(super::Letter {
                    from: conversation,
                    needed_for: "",
                    to: chat()?,
                    text,
                    reader: super::ReadBy::default(),
                    answer_goes: answer_goes(&args["answer_goes"])?,
                    answers: None,
                    comes_back: false,
                    marks: &Value::Null,
                    plans: false,
                })
            }
        }
        _ => Err(format!("{name} is not a tool of this computer.")),
    };
    with_messages(broker, context.asker(conversation), result)
}

/// Why a call must wait, with the messages waiting for its agent.
pub(super) fn with_news(broker: &Broker, asker: Asker, reason: String) -> String {
    match broker.deliver(asker) {
        Some(messages) => format!("{reason}\n\n{messages}"),
        None => reason,
    }
}

/// An answer with the messages waiting for its agent, which come with any answer.
fn with_messages(
    broker: &Broker,
    asker: Asker,
    result: Result<String, String>,
) -> Result<String, String> {
    match (result, broker.deliver(asker)) {
        (Ok(text), Some(messages)) => Ok(format!("{text}\n\n{messages}")),
        (Err(text), Some(messages)) => Err(format!("{text}\n\n{messages}")),
        (result, None) => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::activity::{ToolActivity, ToolDecoder};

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
    /// Two calls held at once: the first to go on ended the time on hold of both.
    #[test]
    fn a_reply_is_on_hold_until_the_last_of_its_calls_goes_on() {
        let broker = broker();
        broker.run_started("run-a", "a");
        let told = Arc::new(std::sync::Mutex::new(vec![]));
        let hears = told.clone();
        broker.attach("run-a", "a", None);
        broker.hears(
            "run-a",
            Arc::new(move |why| hears.lock().unwrap().push(why)),
        );
        let last = || *told.lock().unwrap().last().unwrap();
        let (one, two) = (
            OnHold::new(&broker, "a".into()),
            OnHold::new(&broker, "a".into()),
        );
        assert_eq!(last(), Some("slot"));
        drop(one);
        assert_eq!(last(), Some("slot"));
        // What its programs wait for tells nothing of its calls.
        broker.holds_reply("a");
        assert_eq!(last(), Some("slot"));
        drop(two);
        assert_eq!(last(), None);
        // What a sub-agent's calls wait for is its own time, and says nothing of the reply's.
        let said = told.lock().unwrap().len();
        let sub = Asker {
            chat: "a",
            agent: Some("one"),
        };
        drop(OnHold::new(&broker, sub));
        assert_eq!(told.lock().unwrap().len(), said);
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
        // Messages arrive after any call, one that fails too.
        for event in ["PostToolUse", "PostToolUseFailure"] {
            assert_eq!(hooks()[event][0]["hookCallbackIds"][0], MESSAGES);
            assert!(hooks()[event][0].get("matcher").is_none());
        }
    }

    /// Whichever tool it takes, an agent that makes a proposal changes the copies it works on alone.
    #[tokio::test]
    async fn the_gate_keeps_a_proposal_to_its_copies() {
        context_files::serves(std::path::Path::new("C:/data/gate"));
        let folder = "C:/data/gate/context-proposals/Context";
        let before = hooks_in(Some(folder), false)["PreToolUse"].clone();
        assert_eq!(before[0]["matcher"], GATED);
        assert_eq!(before[1]["matcher"], context_files::WRITES);
        for asks in before.as_array().unwrap() {
            assert_eq!(asks["hookCallbackIds"], json!([KEPT_GATE]));
        }
        assert_eq!(hooks_in(Some("C:/work/app"), false), hooks());
        let session = |folder: &str| {
            let mut own = Session::new(broker(), "other", "run-other");
            own.folder(Some(folder.into()));
            own
        };
        let (own, any) = (session(folder), session("C:/work/app"));
        let refused = |session: &Session, tool: &str, cwd: &str, input: Value| {
            let mut asks = hook("");
            asks["request"]["callback_id"] = json!(KEPT_GATE);
            asks["request"]["input"]["tool_name"] = json!(tool);
            asks["request"]["input"]["tool_input"] = input;
            asks["request"]["input"]["cwd"] = json!(cwd);
            let answer = session.answers(&asks).unwrap();
            let output = answer["response"]["response"]["hookSpecificOutput"].clone();
            output["permissionDecision"] == "deny"
        };
        let theirs = json!({"file_path": "C:/work/app/CLAUDE.md"});
        assert!(refused(&own, "Write", folder, theirs.clone()));
        assert!(!refused(&any, "Write", "C:/work/app", theirs));
        let copy = json!({"file_path": format!("{folder}/files/app/CLAUDE.md")});
        assert!(!refused(&own, "Edit", folder, copy));
        let command = json!({"command": "rm CLAUDE.md"});
        assert!(refused(&own, "Bash", "C:/work/app", command.clone()));
        assert!(!refused(&own, "Bash", folder, command.clone()));
        assert!(!refused(&any, "Bash", "C:/work/app", command));
        for (tool, is) in [
            ("mcp__agent_studio__chat_start", true),
            ("mcp__agent_studio__pc_wait", false),
            ("mcp__files__write", true),
        ] {
            assert_eq!(refused(&own, tool, folder, json!({})), is, "{tool}");
            assert!(!refused(&any, tool, folder, json!({})), "{tool}");
        }
    }

    /// A chat that has another worktree than before (worktrees/slots.rs) knows the paths of the one it had, whose
    /// files are another chat's by now.
    #[tokio::test]
    async fn the_gate_refuses_a_call_that_names_an_earlier_worktree() {
        use crate::worktrees::{names::Names, Place};
        let moved = hooks_in(Some("C:/trees/app/fix"), true)["PreToolUse"].clone();
        assert_eq!(moved[0]["matcher"], GATED);
        let files = regex::Regex::new(FILES).unwrap();
        for tool in FILE_TOOLS {
            assert!(files.is_match(tool));
        }
        for asks in moved.as_array().unwrap() {
            assert_eq!(asks["hookCallbackIds"], json!([GATE]));
        }
        let (chat, one, two) = ("C:/trees/app/fix", "C:/trees/app/1", "C:/trees/app/2");
        let names = Names::new(&Place::Here, chat, two, &[one.into()]).unwrap();
        let names = Arc::new(names);
        let id = uuid::Uuid::new_v4().to_string();
        names.are_of(&id);
        let (own, any) = (
            Session::new(broker(), &id, "run-own"),
            Session::new(broker(), "other", "run-other"),
        );
        let refused = |session: &Session, tool: &str, input: Value| {
            let mut asks = hook("");
            asks["request"]["input"]["tool_name"] = json!(tool);
            asks["request"]["input"]["tool_input"] = input;
            let answer = session.answers(&asks).unwrap();
            let output = &answer["response"]["response"]["hookSpecificOutput"];
            output["permissionDecisionReason"]
                .as_str()
                .map(String::from)
        };
        let read = json!({"file_path": format!("{one}/src/a.rs")});
        let run = json!({"command": format!("cd {one} && ls")});
        for (tool, input) in [
            ("Read", read.clone()),
            ("Bash", run),
            ("mcp__files__read", read),
        ] {
            let why = refused(&own, tool, input.clone()).unwrap();
            assert!(why.contains(two) && why.contains(one), "{why}");
            assert_eq!(refused(&any, tool, input), None, "{tool}");
        }
        for (tool, path) in [
            ("Read", format!("{two}/a.rs")),
            ("Grep", format!("{chat}/src")),
        ] {
            assert_eq!(
                refused(&own, tool, json!({"file_path": path})),
                None,
                "{tool}"
            );
        }
        // They go with its CLI.
        drop(names);
        assert_eq!(
            refused(&own, "Read", json!({"file_path": format!("{one}/a.rs")})),
            None
        );
    }

    #[tokio::test]
    async fn the_gate_refuses_other_chats_commands_while_one_holds_the_computer() {
        let broker = broker();
        let other = Session::new(broker.clone(), "other", "run-other");
        let allowed = other.answers(&hook("cargo build")).unwrap();
        assert_eq!(allowed["response"]["request_id"], "hook-7");
        assert_eq!(allowed["response"]["response"], json!({}));
        // It ended.
        broker.lock().grants.clear();
        broker.reserve(
            "run-bench",
            "bench",
            "Benchmark of chunk meshing",
            Some(5.0),
        );
        let refused = other.answers(&hook("cargo build")).unwrap();
        let output = &refused["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["permissionDecision"], "deny");
        let reason = output["permissionDecisionReason"].as_str().unwrap();
        assert!(reason.contains("the chat \"Chunk benchmark\""), "{reason}");
        assert!(reason.contains("mcp__agent_studio__pc_wait"), "{reason}");
        // Light commands, and the holder's own commands, still run.
        assert_eq!(
            other.answers(&hook("git status")).unwrap()["response"]["response"],
            json!({})
        );
        let holder = Session::new(broker.clone(), "bench", "run-bench");
        assert_eq!(
            holder.answers(&hook("cargo build")).unwrap()["response"]["response"],
            json!({})
        );
        // Other callbacks are not these tools'.
        let mut other_callback = hook("cargo build");
        other_callback["request"]["callback_id"] = json!("studio-after-compaction-0");
        assert!(other.answers(&other_callback).is_none());
    }

    /// What Claude Code asks the gate, in request `request`, about `agent`'s call `call` of the shell.
    fn ask(request: &str, call: &str, agent: Option<&str>, input: Value) -> Value {
        let mut hook = json!({"type":"control_request","request_id":request,"request":{"subtype":"hook_callback","callback_id":GATE,"input":{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":input,"tool_use_id":call},"tool_use_id":call}});
        if let Some(agent) = agent {
            hook["request"]["input"]["agent_id"] = json!(agent);
        }
        hook
    }
    /// A build of the chat "ui" that takes this computer's only slot, and the same once it ended.
    fn busy_slot(broker: &Arc<Broker>) -> (ToolActivity, ToolActivity) {
        broker.read_with(super::super::tests::room_for_one);
        broker.run_started("run-ui", "ui");
        let mut decoder = ToolDecoder::default();
        let mut line = |value: Value| decoder.decode("claude", &value).pop().unwrap();
        let build = line(
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"b","name":"Bash","input":{"command":"cargo build"}}]}}),
        );
        let built = line(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"done"}]}}),
        );
        broker.tool("run-ui", &build);
        (build, built)
    }
    async fn next(session: &mut Session) -> Value {
        tokio::time::timeout(Duration::from_secs(60), session.rx.recv())
            .await
            .expect("an answer")
            .unwrap()
    }
    fn refusal(answer: &Value) -> &str {
        answer["response"]["response"]["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap_or_else(|| panic!("no refusal: {answer}"))
    }

    /// Requested 2026-12-24: a build that waited 27 seconds in the median had its agent read a
    /// refusal, call pc_wait and run it again.
    #[tokio::test]
    async fn a_build_that_waits_for_a_slot_is_held_and_starts_without_a_word() {
        let broker = broker();
        let (_, built) = busy_slot(&broker);
        broker.run_started("run-other", "other");
        let mut other = Session::new(broker.clone(), "other", "run-other");
        let heard = Arc::new(std::sync::Mutex::new(vec![]));
        let tell = heard.clone();
        other.held(Arc::new(move |reason| tell.lock().unwrap().push(reason)));
        other.show(Arc::new(|_| {}));
        let held = other.gate(&ask("h1", "t1", None, json!({"command":"cargo test"})));
        assert_eq!(held, Some(None));
        // Once the computer was read, which takes a full one longer.
        let waits = async {
            while heard.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let waits = tokio::time::timeout(Duration::from_secs(60), waits).await;
        waits.expect("it waits for a slot");
        assert!(other.rx.try_recv().is_err());
        // It waits in line, which the window shows, and its reply counts the time as on hold.
        assert_eq!(broker.snapshot().slots[0].conversation_id, "other");
        assert_eq!(*heard.lock().unwrap(), [Some("slot")]);
        // Everything else answers meanwhile.
        assert!(other
            .answers(&ask("h2", "t2", Some("a"), json!({"command":"ls"})))
            .is_some());
        broker.tool("run-ui", &built);
        let answer = next(&mut other).await;
        assert_eq!(answer["response"]["request_id"], "h1");
        assert_eq!(answer["response"]["response"], json!({}));
        assert_eq!(*heard.lock().unwrap(), [Some("slot"), None]);
        assert!(broker.snapshot().slots.is_empty());
        assert_eq!(broker.snapshot().grants[0].conversation_id, "other");
    }

    #[tokio::test]
    async fn a_build_held_as_long_as_the_gate_holds_one_is_refused_and_keeps_its_place() {
        let broker = broker();
        let (_, built) = busy_slot(&broker);
        broker.run_started("run-other", "other");
        let mut other = Session::new(broker.clone(), "other", "run-other");
        other.hold = Duration::from_millis(40);
        let build = json!({"command":"cargo test"});
        assert_eq!(
            other.gate(&ask("h1", "t1", Some("a1"), build.clone())),
            Some(None)
        );
        let answer = next(&mut other).await;
        let reason = refusal(&answer).to_string();
        assert!(
            reason.starts_with("This build did not run: 1 build runs on this computer now")
                && reason.contains("Call mcp__agent_studio__pc_wait"),
            "{reason}"
        );
        assert_eq!(broker.snapshot().slots.len(), 1);
        // The sub-agent waits in its own place: Claude Code asks the gate about its pc_wait first,
        // which names the agent, and the call names itself alone.
        let mut wait = ask("h2", "t2", Some("a1"), json!({}));
        wait["request"]["input"]["tool_name"] = json!("mcp__agent_studio__pc_wait");
        assert!(other.answers(&wait).is_some());
        let mut called = call(WAIT, json!({}));
        called["request"]["message"]["params"]["_meta"] = json!({"claudecode/toolUseId":"t2"});
        other.claude(&called).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(other.rx.try_recv().is_err());
        // The chat's own agent has nothing to wait for.
        other.claude(&call(WAIT, json!({}))).unwrap();
        let (_, none) = text(&next(&mut other).await);
        assert!(none.starts_with("The computer is not reserved"), "{none}");
        broker.tool("run-ui", &built);
        let (_, free) = text(&next(&mut other).await);
        assert!(
            free.starts_with("A build slot is free for you after"),
            "{free}"
        );
        assert!(other.answers(&ask("h3", "t3", Some("a1"), build)).is_some());
        assert!(broker.snapshot().slots.is_empty());
    }

    #[tokio::test]
    async fn a_held_call_its_cli_gives_up_leaves_the_line_and_one_its_reply_leaves_is_refused() {
        let broker = broker();
        busy_slot(&broker);
        broker.run_started("run-other", "other");
        let mut other = Session::new(broker.clone(), "other", "run-other");
        let build = json!({"command":"cargo test"});
        let in_line = |count: usize| {
            let broker = broker.clone();
            async move { holds(|| broker.snapshot().slots.len(), count).await }
        };
        assert_eq!(
            other.gate(&ask("h1", "t1", None, build.clone())),
            Some(None)
        );
        in_line(1).await;
        other.observe(&json!({"type":"control_cancel_request","request_id":"other"}));
        in_line(1).await;
        other.observe(&json!({"type":"control_cancel_request","request_id":"h1"}));
        in_line(0).await;
        assert!(other.rx.try_recv().is_err());
        // The reply ends while a sub-agent it left in the background waits: that one hears why, and
        // its place is there for the reply that goes on with it.
        assert_eq!(
            other.gate(&ask("h2", "t2", Some("a1"), build.clone())),
            Some(None)
        );
        let let_go = other.let_go();
        assert_eq!(let_go.len(), 1);
        assert_eq!(let_go[0]["response"]["request_id"], "h2");
        assert!(refusal(&let_go[0]).starts_with("This build did not run"));
        assert!(other.let_go().is_empty());
        tokio::time::sleep(Duration::from_millis(50)).await;
        in_line(1).await;
        assert!(other.rx.try_recv().is_err());
        // One nobody let go of leaves with its reply.
        assert_eq!(
            other.gate(&ask("h3", "t3", None, build.clone())),
            Some(None)
        );
        in_line(2).await;
        drop(other);
        in_line(1).await;
        // One whose answer came as its reply ended has that one, and no second.
        broker.run_started("run-late", "late");
        let mut late = Session::new(broker.clone(), "late", "run-late");
        late.hold = Duration::from_millis(5);
        assert_eq!(late.gate(&ask("h4", "t4", None, build)), Some(None));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let answers = late.let_go();
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0]["response"]["request_id"], "h4");
    }

    /// A message the user sends takes over a reply whose sub-agents still work: one of them that
    /// waited in pc_wait heard nothing any more, and waited for good.
    #[tokio::test]
    async fn a_sub_agent_s_wait_ends_with_an_answer_as_its_chat_s_reply_is_taken_over() {
        let broker = broker();
        busy_slot(&broker);
        broker.run_started("run-other", "other");
        let mut other = Session::new(broker.clone(), "other", "run-other");
        other.hold = Duration::from_millis(5);
        let build = json!({"command":"cargo test"});
        assert_eq!(other.gate(&ask("h1", "t1", Some("a1"), build)), Some(None));
        next(&mut other).await;
        // Claude Code asks the gate about its pc_wait first, which names the agent.
        let mut wait = ask("h2", "t2", Some("a1"), json!({}));
        wait["request"]["input"]["tool_name"] = json!("mcp__agent_studio__pc_wait");
        assert!(other.answers(&wait).is_some());
        for (asked, name) in [("q1", "pc_wait"), ("q2", "pc_status")] {
            let mut call = call(name, json!({}));
            call["request_id"] = json!(asked);
            call["request"]["message"]["params"]["_meta"] =
                json!({"claudecode/toolUseId":if asked == "q1" { "t2" } else { "t3" }});
            assert!(other.claude(&call).is_some());
        }
        // It reads the computer for a second and more.
        let begun = std::time::Instant::now();
        while other.calls.lock().unwrap().0.len() > 1 && begun.elapsed() < Duration::from_secs(20) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        // The one that answered meanwhile has its own answer, and the wait what became of it.
        let answers = other.let_go();
        let mut texts: Vec<(String, String)> = answers
            .iter()
            .map(|a| {
                let result = &a["response"]["response"]["mcp_response"]["result"];
                let text = result["content"][0]["text"].as_str().unwrap();
                let asked = a["response"]["request_id"].as_str().unwrap();
                (asked.to_string(), text.to_string())
            })
            .collect();
        texts.sort();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert_eq!(texts[0], ("q1".to_string(), REPLY_ENDED_FIRST.to_string()));
        assert!(
            texts[1].1.contains("The computer is not reserved"),
            "{texts:?}"
        );
        assert!(other.let_go().is_empty());
        drop(other);
    }

    /// Its place stood in the line until its chat's reply ended, before its chat's own next build.
    #[tokio::test]
    async fn a_sub_agent_that_ends_leaves_the_line() {
        assert_eq!(
            hooks()["SubagentStop"][0]["hookCallbackIds"][0],
            AGENT_ENDED
        );
        let broker = broker();
        busy_slot(&broker);
        broker.run_started("run-other", "other");
        let mut other = Session::new(broker.clone(), "other", "run-other");
        other.hold = Duration::from_millis(5);
        for (hook, agent) in [("h1", "a1"), ("h2", "a2")] {
            let asks = ask(hook, hook, Some(agent), json!({"command":"cargo test"}));
            assert_eq!(other.gate(&asks), Some(None));
            next(&mut other).await;
        }
        assert_eq!(broker.snapshot().slots.len(), 2);
        let ended = |agent: Value| {
            json!({"type":"control_request","request_id":"h3","request":{
                "subtype":"hook_callback","callback_id":AGENT_ENDED,
                "input":{"hook_event_name":"SubagentStop","agent_id":agent}
            }})
        };
        let answer = other.answers(&ended(json!("a1"))).unwrap();
        assert_eq!(answer["response"]["response"], json!({}));
        assert_eq!(broker.snapshot().slots.len(), 1);
        assert_eq!(broker.lock().slots[0].agent.as_deref(), Some("a2"));
        // One that names no agent ends nothing of its chat's.
        assert!(other.answers(&ended(Value::Null)).is_some());
        assert_eq!(broker.snapshot().slots.len(), 1);
        // One stopped or failed has no hook of its end: Claude Code 2.1.358 tells it with a line.
        let stopped = |task: &str| json!({"type":"system","subtype":"task_notification","task_id":task,"status":"stopped"});
        other.observe(&stopped("be5xvle2h"));
        assert_eq!(broker.snapshot().slots.len(), 1);
        other.observe(&stopped("a2"));
        assert!(broker.snapshot().slots.is_empty());
    }

    /// Stop while a hand-over closed the chat's programs left it closing for good, and the window
    /// that waited for it never opened.
    #[tokio::test]
    async fn a_hand_over_ends_though_its_reply_was_stopped_meanwhile() {
        let broker = broker();
        broker.run_started("run-ui", "ui");
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker
            .message("bench", "ui", "Please hand over the editor.", true)
            .unwrap();
        let ui = Session::new(broker.clone(), "ui", "run-ui");
        assert!(ui.claude(&call("pc_release", json!({}))).is_some());
        let closing = || broker.lock().queue[0].asks[0].closing;
        let begun = std::time::Instant::now();
        while !closing() && begun.elapsed() < Duration::from_secs(5) {
            tokio::task::yield_now().await;
        }
        drop(ui);
        broker.run_ended("run-ui");
        holds(
            || broker.lock().queue[0].asks[0].ended.is_some() as usize,
            1,
        )
        .await;
        assert!(!closing());
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
    }

    #[test]
    fn an_agent_waits_for_a_command_it_neither_leaves_in_the_background_nor_watches_with() {
        for (tool, input, expected) in [
            ("Bash", json!({"command":"node a.mjs"}), true),
            (
                "PowerShell",
                json!({"command":"node a.mjs","timeout":600000}),
                true,
            ),
            (
                "Bash",
                json!({"command":"node a.mjs","run_in_background":true}),
                false,
            ),
            ("Monitor", json!({"command":"tail -f log"}), false),
        ] {
            assert_eq!(awaited(tool, &input), expected, "{tool} {input}");
        }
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
            other.answers(&editor).unwrap()["response"]["response"],
            json!({})
        );
        broker.reserve("run-bench", "bench", "Frame timing", None);
        let refused = other.answers(&editor).unwrap();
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
                other.answers(&mcp(tool)).unwrap()["response"]["response"],
                json!({}),
                "{tool}"
            );
        }
        let holder = Session::new(broker.clone(), "bench", "run-bench");
        assert_eq!(
            holder.answers(&editor).unwrap()["response"]["response"],
            json!({})
        );
        // What a sub-agent wants is that one's to wait for.
        let mut editor = editor;
        editor["request"]["input"]["agent_id"] = json!("child");
        let refused = Session::new(broker.clone(), "api", "run-api").answers(&editor);
        assert_ne!(refused.unwrap()["response"]["response"], json!({}));
        let state = broker.lock();
        let turned_away = &state.turned_away;
        assert!(turned_away.contains_key(&("api".into(), Some("child".into()))));
        assert!(!turned_away.contains_key(&("api".into(), None)));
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
                    ..Default::default()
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
            reader.answers(&after(None)).unwrap()["response"]["response"],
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
            reader.answers(&after(Some("agent-1"))).unwrap()["response"]["response"],
            json!({})
        );
        let answer = reader.answers(&after(None)).unwrap();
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
            reader.answers(&after(None)).unwrap()["response"]["response"],
            json!({})
        );
        // It comes with a call that failed as well, as one whose command was stopped, under the name of that.
        let mut failed = after(None);
        failed["request"]["input"]["hook_event_name"] = json!("PostToolUseFailure");
        failed["request"]["input"]["error"] = json!("Exit code 1");
        assert_eq!(
            reader.answers(&failed).unwrap()["response"]["response"],
            json!({})
        );
        broker
            .message("bench", "other", "Main moved.", false)
            .unwrap();
        let answer = reader.answers(&failed).unwrap();
        let output = &answer["response"]["response"]["hookSpecificOutput"];
        assert_eq!(output["hookEventName"], "PostToolUseFailure");
        let context = output["additionalContext"].as_str().unwrap();
        assert!(context.contains("Main moved."), "{context}");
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
    /// A broker whose measuring chat asked `other` to hand over, and what it lists of background work.
    fn asked_to_hand_over(
        listed: Vec<super::super::BackgroundWork>,
    ) -> (
        Arc<Broker>,
        Arc<std::sync::Mutex<Vec<super::super::BackgroundWork>>>,
    ) {
        let list = Arc::new(std::sync::Mutex::new(listed));
        let works = list.clone();
        let broker = Broker::new(
            Box::new(|_| {}),
            Box::new(|_| None),
            Box::new(move || works.lock().unwrap().clone()),
            None,
        );
        broker
            .set_settings(super::super::Settings {
                lull_minutes: 0.0,
                ..Default::default()
            })
            .unwrap();
        broker.run_started("run-bench", "bench");
        broker.run_started("run-other", "other");
        broker.reserve("run-bench", "bench", "Profile", None);
        broker
            .message("bench", "other", "Hand over, please.", true)
            .unwrap();
        (broker, list)
    }

    #[tokio::test]
    async fn a_claude_chat_that_hands_over_has_its_cli_stop_its_background_tasks() {
        let serve = super::super::BackgroundWork {
            conversation: "other".into(),
            id: "claude:serve".into(),
            label: "Serve the page".into(),
            task: Some("b1".into()),
            ..Default::default()
        };
        let watch = super::super::BackgroundWork {
            id: "claude:watch".into(),
            label: "Watch the checks".into(),
            monitor: true,
            task: Some("b2".into()),
            ..serve.clone()
        };
        let (broker, list) = asked_to_hand_over(vec![serve, watch]);
        let mut session = Session::new(broker.clone(), "other", "run-other");
        session.claude(&call(RELEASE, json!({}))).unwrap();
        // As the reply's own Stop does, for the command alone and never for a Monitor.
        let stop = session.rx.recv().await.unwrap();
        assert_eq!(stop["type"], "control_request");
        assert_eq!(
            stop["request"],
            json!({"subtype":"stop_task","task_id":"b1"})
        );
        assert!(stop["request_id"]
            .as_str()
            .unwrap()
            .starts_with("studio-hand-over-"));
        list.lock().unwrap().remove(0);
        let (error, text) = text(&session.rx.recv().await.unwrap());
        assert!(!error, "{text}");
        assert!(text.contains("What this chat left running: Serve the page stopped. Your Monitors go on, and the measurement waits while one works: Watch the checks."), "{text}");
    }

    /// `background` stands alone, and with no measurement that waits it stops and releases nothing.
    #[tokio::test]
    async fn a_chat_has_its_background_work_stopped_in_a_call_of_its_own() {
        let broker = broker();
        broker.run_started("run-other", "other");
        broker.take_turn("run-other", "other", "name:tools", "tools", false, "Edit");
        let mut session = Session::new(broker.clone(), "other", "run-other");
        for (arguments, says) in [
            (
                json!({"background":true,"name":"tools"}),
                "background stands alone",
            ),
            (
                json!({"background":true}),
                "No measurement waits for what this chat runs",
            ),
        ] {
            session.claude(&call(RELEASE, arguments)).unwrap();
            let (error, text) = text(&session.rx.recv().await.unwrap());
            assert!(error && text.starts_with(says), "{text}");
        }
        assert_eq!(broker.snapshot().turns.len(), 1);
    }

    #[tokio::test]
    async fn a_codex_chat_that_hands_over_has_codex_end_its_background_terminals() {
        let mut decoder = ToolDecoder::default();
        let mut item = |method: &str, status: &str| {
            let line = json!({"method":method,"params":{"threadId":"t","item":{"id":"serve",
                "type":"commandExecution","command":"npm run dev","status":status}}});
            decoder.codex_server(&line, "t").pop().unwrap()
        };
        let (serve, ended) = (
            item("item/started", "inProgress"),
            item("item/completed", "failed"),
        );
        let release = json!({"id":12,"method":"item/tool/call","params":{"threadId":"t","turnId":"u",
            "tool":RELEASE,"arguments":{}}});
        // A Codex that knows of no terminals refuses, and the hand-over goes on without it.
        for (known, outcome) in [
            (true, "`npm run dev` stopped"),
            (false, "`npm run dev` did not stop"),
        ] {
            let (broker, _) = asked_to_hand_over(vec![]);
            let mut session = Session::new(broker.clone(), "other", "run-other");
            session.thread("t");
            broker.tool("run-other", &serve);
            // The request that began it ended, and its agent calls pc_release with its next.
            session.codex_seen(&json!({"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"u"}}));
            session.codex_seen(&started(
                "t",
                "u",
                json!({"type":"dynamicToolCall","id":"call-9"}),
            ));
            session.codex(&release).unwrap();
            let list = session.rx.recv().await.unwrap();
            assert_eq!(list["method"], "thread/backgroundTerminals/list");
            assert_eq!(list["params"], json!({"threadId":"t"}));
            let answers = |request: &Value, answer: Value| {
                let mut line = answer;
                line["id"] = request["id"].clone();
                session.codex_seen(&line);
            };
            if known {
                answers(
                    &list,
                    json!({"result":{"data":[
                    {"itemId":"another","processId":"3","command":"x"},
                    {"itemId":"serve","processId":"7","command":"npm run dev"}
                ],"nextCursor":null}}),
                );
                let end = session.rx.recv().await.unwrap();
                assert_eq!(end["method"], "thread/backgroundTerminals/terminate");
                assert_eq!(end["params"], json!({"threadId":"t","processId":"7"}));
                session.codex_seen(&json!({"id":end["id"],"result":{"terminated":true}}));
                broker.tool("run-other", &ended);
            } else {
                answers(
                    &list,
                    json!({"error":{"code":-32601,"message":"unknown method"}}),
                );
            }
            let answer = answered(&mut session).await;
            let text = answer["result"]["contentItems"][0]["text"]
                .as_str()
                .unwrap();
            assert!(
                text.contains(&format!("What this chat left running: {outcome}.")),
                "{text}"
            );
            assert_eq!(broker.snapshot().reservations[0].phase, "open");
            assert!(session.asked.lock().unwrap().is_empty());
        }
    }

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
