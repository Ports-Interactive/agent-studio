//! Presentation data from provider tool events: targets, commands, inputs and result sizes.
//! Results themselves leave through `ToolDecoder::take_outputs` for the executing computer's
//! store; configuration and skill bodies are never forwarded.
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
mod acp;
mod hooks;
mod letters;
mod output;
mod progress;
mod queue;
mod subagents;
pub(crate) use output::terminal_text;
use output::{claude_error_text, claude_exit_code, result_parts, unwrap_shell};
pub use output::{CapturedOutput, ImageSource, OutputSummary};
use progress::{ToolClock, ToolProgress};
pub use subagents::Told;

use crate::{
    live_output::{Printing, Sent, Source as PrintsTo},
    tool_output::whole::Whole,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    title: String,
    url: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentActivity {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    name: String,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    messages: Vec<subagents::AgentMessage>,
    /// Claude reported the launch as asynchronous: the child works on in the background.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    background: bool,
    /// When the sub-agent began, in milliseconds into its reply, and how long it ran, each
    /// stretch of a resumed one counted (`time_spent`).
    #[serde(skip_serializing_if = "Option::is_none")]
    start_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    elapsed_ms: Option<u64>,
    /// The model the sub-agent runs, as its CLI reports it (`subagents::reported_model`).
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    /// The reasoning effort it runs at as its CLI reports it, else the one its call asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<String>,
    /// What the chat's user wrote to it on its page while it worked (`background_work::tells`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    told: Vec<subagents::Told>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolActivity {
    pub id: String,
    pub revision: u64,
    pub category: String,
    pub name: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    /// When the record began, in milliseconds into its reply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    /// How much of `elapsed_ms` the model took to write the call, which Claude streams before
    /// the call runs: the rest is the call's own time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write_ms: Option<u64>,
    /// The call has not begun: Claude Code holds it back until calls before it in its message end,
    /// or Agent Studio's gate until there is room for its work (`queue`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// How much of `elapsed_ms` the call waited so, once it began: past `write_ms`, the rest is
    /// the call's own time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<ToolProgress>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation: Option<String>,
    command_run: bool,
    /// The script a shell call ran, unwrapped from the shell's own command line.
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shell: Option<&'static str>,
    /// Arguments of a connected or unrecognized tool, as JSON text.
    #[serde(skip_serializing_if = "Option::is_none")]
    input: Option<String>,
    /// The size of a result kept on the executing computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<OutputSummary>,
    /// The launching call returned while its task kept running. The status then follows
    /// the task, which the CLI reports once it completes, fails, or is stopped.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    /// When a rest (`REST`) ends by itself, in milliseconds since 1970 on this computer's clock. A
    /// message to the reply ends it sooner.
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<u64>,
    facts: Vec<ActivityFact>,
    sources: Vec<Source>,
    agents: Vec<AgentActivity>,
    /// The MCP server and tool a call reaches, which a reservation of the computer counts as
    /// work (`reservations`). Never shown: the call's name and facts say it.
    #[serde(skip)]
    connected: Option<(String, String)>,
    /// All its command does is look (`command_reads`), told as the command is. Who shows the call
    /// reads that from the command, so that calls saved before tell it too.
    #[serde(skip)]
    looks: bool,
    /// What a call of Claude Code's own SendMessage takes along, until its answer tells where that
    /// went (`went`).
    #[serde(skip)]
    letter: Option<letters::Letter>,
    /// The sub-agent a message went to, by its CLI's own id: a name may be another's too.
    #[serde(skip_serializing_if = "Option::is_none")]
    to_agent: Option<String>,
}
/// What a reply waits for while a record of its own runs (`time_spent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// A command or a tool that only looks: at files, folders or what Git knows of them.
    Read,
    Command,
    Tool,
    Agents,
    Hook,
    /// Another chat holds this computer for a measurement (`reservations`).
    Held,
    /// The agent rests between two checks (`REST`), using no model.
    Rest,
}
/// The operation of a record that stands for a rest: Codex's `clock.sleep`, with which a reply in
/// Persistent mode waits between its checks, for hours if need be, and which a message wakes.
pub const REST: &str = "rest";
/// The tool with which a Codex chat's agent says what it will do once it wakes. Codex's own
/// instructions for Persistent mode ask for it by this name, and leave it to the client to offer
/// (`providers::up_next`).
pub const UP_NEXT: &str = "update_up_next";
impl ToolActivity {
    /// Whether the record is a rest of the reply's own agent, or of a sub-agent of it.
    pub fn is_rest(&self) -> bool {
        self.operation.as_deref() == Some(REST)
    }
    /// Whether it is a rest of the reply's own agent, which leaves nobody at work in the reply.
    pub fn is_own_rest(&self) -> bool {
        self.is_rest() && self.parent_id.is_none()
    }
    /// The reported description of the call.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
    /// The script a shell call runs, whole.
    /// The kind of shell that runs its command, where the call says so: `bash` or `powershell`.
    pub fn shell(&self) -> Option<&'static str> {
        self.shell
    }
    pub fn command(&self) -> Option<&str> {
        self.command.as_deref()
    }
    /// Whether the call runs a command line.
    pub fn runs_command(&self) -> bool {
        self.command_run
    }
    /// Whether the call only looks at files, folders or what Git knows of them: a command by all it
    /// does, whatever its CLI calls it, and the tools that read and search files.
    pub fn only_reads(&self) -> bool {
        match self.command {
            Some(_) => self.looks && self.command_run,
            None => matches!(
                self.operation.as_deref(),
                Some("read" | "viewImage" | "glob" | "grep")
            ),
        }
    }
    /// Claude Code's sub-agent that made the call, by the call that started it.
    pub fn claude_agent(&self) -> Option<&str> {
        let agent = self.parent_id.as_deref();
        agent.filter(|_| self.id.starts_with("claude:"))
    }
    /// Claude Code's sub-agents that ended, by the same, where this is their record.
    pub fn ended_claude_agents(&self) -> Vec<&str> {
        let agents = self.agents.iter();
        agents
            .filter(|agent| self.id == "claude:agents" && agent.status != "running")
            .map(|agent| agent.id.as_str())
            .collect()
    }
    /// What the reply waits for while this record runs. Nothing for a sub-agent's own calls,
    /// which its sub-agent stands for, nor for work that went on in the background.
    pub fn wait(&self) -> Option<Wait> {
        // A call held back waits on the call that holds it, which says so itself.
        if self.parent_id.is_some() || self.waiting {
            return None;
        }
        match self.category.as_str() {
            "agent" => self
                .agents
                .iter()
                .any(|a| a.status == "running" && !a.background && a.parent_id.is_none())
                .then_some(Wait::Agents),
            _ if self.status != "running" || self.background => None,
            _ if self.is_rest() => Some(Wait::Rest),
            _ if self.operation.as_deref() == Some("pcWait") => Some(Wait::Held),
            // A workflow run's agents do the work the reply waits for.
            _ if matches!(self.operation.as_deref(), Some("workflowWait" | CHAT_WAIT)) => {
                Some(Wait::Agents)
            }
            "hook" => Some(Wait::Hook),
            _ if self.only_reads() => Some(Wait::Read),
            _ if self.command_run => Some(Wait::Command),
            _ => Some(Wait::Tool),
        }
    }
    pub fn is_monitor(&self) -> bool {
        self.operation.as_deref() == Some("monitor")
    }
    /// The server and tool of a call to an MCP server, Agent Studio's own excepted.
    pub fn connected(&self) -> Option<(&str, &str)> {
        self.connected
            .as_ref()
            .map(|(server, tool)| (server.as_str(), tool.as_str()))
    }
    /// A message another chat, or Agent Studio, sent the reply that read it
    /// (`reservations::Broker::deliver`). `from` names the sender.
    pub fn received_message(id: &str, from: &str, text: &str, hand_over: bool) -> Self {
        let restarts = text == crate::restart::NOTICE;
        let title = if restarts {
            "The computer restarts"
        } else {
            "Message from another chat"
        };
        let mut tool = fresh(id.into(), "tool", title);
        tool.status = "complete".into();
        tool.operation = Some("receivedMessage".into());
        tool.detail = Some(clean(from));
        fact(&mut tool, "Message", text);
        if hand_over {
            fact(&mut tool, "Asks", "To hand over what this chat holds");
        }
        tool
    }
    /// Dates a record of what came about just now, in a reply that began at `origin`.
    pub fn dated(mut self, origin: Option<std::time::Instant>) -> Self {
        self.start_ms = origin.map(since);
        self
    }
    /// Work a turn the CLI began by itself started in the background while no reply followed
    /// it (`background_work`): a Monitor, or a shell command, named by its description.
    pub fn background_launch(call: &str, monitor: bool, description: Option<&str>) -> Self {
        let name = if monitor { "Monitor" } else { "Run command" };
        let mut tool = fresh(format!("claude:{call}"), "tool", name);
        tool.operation = Some(if monitor { "monitor" } else { "command" }.into());
        tool.command_run = !monitor;
        tool.background = true;
        tool.detail = description.map(clean).filter(|d| !d.is_empty());
        tool
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ActivityFact {
    label: String,
    value: String,
}
fn fact(tool: &mut ToolActivity, label: &str, value: impl ToString) {
    let value = clean(&value.to_string());
    if value.is_empty() {
        return;
    }
    if let Some(existing) = tool.facts.iter_mut().find(|f| f.label == label) {
        existing.value = value;
    } else {
        tool.facts.push(ActivityFact {
            label: label.into(),
            value,
        });
    }
}
/// How long ago `origin` was, in milliseconds, as a record has it.
fn since(origin: std::time::Instant) -> u64 {
    (origin.elapsed().as_millis() as u64).min(progress::MAX_ELAPSED_MS)
}
/// Text without control characters other than line breaks and tabs, kept whole.
fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}
fn field(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(clean).filter(|s| !s.is_empty())
}
/// Why Codex drew no image for an `imageGeneration` item, in a few words: so far only the usage
/// limit of its image generation, which is apart from the chat's own.
pub(crate) fn generation_failure(item: &Value) -> Option<String> {
    match item["failure"]["type"].as_str()? {
        "usageLimitExceeded" => Some("Image generation usage limit reached".into()),
        other => Some(format!(
            "Codex could not generate the image ({})",
            clean(other)
        )),
    }
}
/// The picture Codex drew: the file it saved where the conversation runs, as its own app shows
/// it, else the bytes it returned with the item.
pub(crate) fn generated_image(item: &Value) -> Option<ImageSource> {
    if let Some(path) = field(item, "savedPath") {
        return Some(ImageSource::File { path });
    }
    let data = item["result"].as_str()?.trim();
    let data = data.split_once("base64,").map_or(data, |(_, data)| data);
    (!data.is_empty()).then(|| ImageSource::Base64 {
        media_type: "image/png".into(),
        data: data.into(),
    })
}
pub(crate) fn status(value: &str) -> &'static str {
    match value {
        "in_progress" | "inProgress" | "running" | "started" | "pending_init" | "pendingInit" => {
            "running"
        }
        "completed" | "complete" => "complete",
        "failed" | "errored" | "error" | "not_found" | "declined" => "error",
        "interrupted" | "shutdown" | "stopped" | "cancelled" => "cancelled",
        _ => "unknown",
    }
}
fn fresh(id: String, category: &str, name: &str) -> ToolActivity {
    ToolActivity {
        id,
        revision: 0,
        category: category.into(),
        name: clean(name),
        status: "running".into(),
        elapsed_ms: None,
        start_ms: None,
        write_ms: None,
        waiting: false,
        wait_ms: None,
        progress: None,
        parent_id: None,
        detail: None,
        query: None,
        path: None,
        operation: None,
        command_run: false,
        command: None,
        shell: None,
        input: None,
        output: None,
        background: false,
        until: None,
        facts: vec![],
        sources: vec![],
        agents: vec![],
        connected: None,
        looks: false,
        letter: None,
        to_agent: None,
    }
}
/// The server and tool of an MCP tool as Claude Code and Codex name it, `mcp__<server>__<tool>`,
/// Agent Studio's own server excepted.
pub(crate) fn mcp_tool(name: &str) -> Option<(&str, &str)> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    (!server.is_empty() && !tool.is_empty() && server != "agent_studio").then_some((server, tool))
}
fn is_image_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}
/// A tool that reserves this computer for a measurement (`reservations::tools`), by its name
/// without Claude's server prefix.
fn pc_name(name: &str) -> Option<&str> {
    let name = name.strip_prefix("mcp__agent_studio__").unwrap_or(name);
    crate::reservations::tools::NAMES
        .contains(&name)
        .then_some(name)
}
/// What a reservation call does, with the purpose a reservation names. Its answer, a report on
/// the computer, is kept as other calls' results are.
fn pc_tool(tool: &mut ToolActivity, name: &str, input: &Value) {
    // A named reservation, or a repository's landing turn, rather than the computer.
    let landing = input["landing"] == true;
    let named = field(input, "name");
    tool.name = match name {
        "pc_status" => "Check the computer",
        "pc_reserve" if landing => "Take the landing turn",
        "pc_reserve" if named.is_some() => "Take a turn",
        "pc_reserve" => "Reserve the computer",
        "pc_wait" => "Wait for the computer",
        "pc_stop" => "Stop a chat's programs",
        "chat_message" => "Message a chat",
        _ if landing => "Release the landing turn",
        _ if named.is_some() => "Release a turn",
        _ => "Release the computer",
    }
    .into();
    if let Some(named) = named {
        fact(tool, "Name", named);
    }
    tool.operation = Some(
        match name {
            "pc_wait" => "pcWait",
            "chat_message" => "sendMessage",
            _ => "pc",
        }
        .into(),
    );
    if let Some(detail) = field(input, "purpose").or_else(|| field(input, "chat")) {
        tool.detail = Some(detail);
    }
    if name == "chat_message" {
        if let Some(text) = field(input, "message").or_else(|| field(input, "text")) {
            fact(tool, "Message", text);
        }
        if input["hand_over"] == true {
            fact(tool, "Asks", "To hand over what it holds");
        } else if input["answer_goes"] == "here" {
            fact(tool, "Asks", "For its answer");
        }
    }
}
/// A tool every chat uses on workflows (`providers::workflow_calls::GENERAL`), by its name
/// without Claude's server prefix.
fn workflow_name(name: &str) -> Option<&str> {
    let name = name.strip_prefix("mcp__agent_studio__").unwrap_or(name);
    crate::providers::workflow_calls::GENERAL
        .contains(&name)
        .then_some(name)
}
/// What a workflow call does. A run's status read with `wait` waits for the run to end, which
/// its row says while it runs (requested 2026-11-28, after a reply ended saying it waited for a
/// workflow it had started, which nothing let it do). Its answer is kept as other calls' are.
fn workflow_tool(tool: &mut ToolActivity, name: &str, input: &Value) {
    let waits = crate::providers::workflow_calls::waits_for_end(name, input);
    tool.name = match name {
        "workflow_list" => "List workflows",
        "workflow_read" => "Read a workflow",
        "workflow_save" => "Save a workflow",
        "workflow_run" => "Run a workflow",
        "workflow_status" if waits => "Wait for a workflow run",
        "workflow_status" => "Check a workflow run",
        "workflow_control" => match input["action"].as_str() {
            Some("pause") => "Pause a workflow",
            Some("resume") => "Resume a workflow",
            _ => "Stop a workflow",
        },
        _ => "Start a dynamic workflow",
    }
    .into();
    tool.operation = Some(if waits { "workflowWait" } else { "workflow" }.into());
    // A saved workflow's name, or the title a dynamic workflow is given.
    if let Some(detail) = field(input, "name").or_else(|| field(input, "title")) {
        tool.detail = Some(detail);
    }
    if let Some(id) = field(input, "id") {
        fact(
            tool,
            if name == "workflow_status" {
                "Run"
            } else {
                "Workflow"
            },
            id,
        );
    }
}
/// A chat's wait for chats its agent had do something.
const CHAT_WAIT: &str = "chatWait";
/// A tool a chat's agent starts other chats with (`providers::chat_calls`), by its name without
/// Claude's server prefix.
fn chat_name(name: &str) -> Option<&str> {
    let name = name.strip_prefix("mcp__agent_studio__").unwrap_or(name);
    crate::providers::chat_calls::NAMES
        .contains(&name)
        .then_some(name)
}
/// What a call of one does. The chat it starts shows in the reply itself, so its row names it and
/// its details say what it was asked and with which agent.
fn chat_tool(tool: &mut ToolActivity, name: &str, input: &Value) {
    use crate::providers::chat_calls as chats;
    tool.name = match name {
        chats::START => "Start a chat",
        chats::WAIT => "Wait for chats",
        chats::STOP => "Stop a chat",
        chats::ACCOUNTS => "List accounts and models",
        _ if field(input, "chat").is_some() => "Read a chat",
        _ if ["list", "search"]
            .iter()
            .any(|key| field(input, key).is_some()) =>
        {
            "List chats"
        }
        _ => "List started chats",
    }
    .into();
    tool.operation = Some(
        if name == chats::WAIT {
            CHAT_WAIT
        } else {
            "chat"
        }
        .into(),
    );
    if let Some(title) = field(input, "title") {
        tool.detail = Some(title);
    }
    for (key, label) in [
        ("provider", "Provider"),
        ("account", "Account"),
        ("model", "Model"),
        ("reasoning", "Reasoning"),
        ("computer", "Computer"),
        ("folder", "Folder"),
        ("chat", "Chat"),
        ("search", "Text"),
        ("message", "Task"),
    ] {
        if let Some(value) = field(input, key) {
            fact(tool, label, value);
        }
    }
    if input["list"] == "history" {
        fact(tool, "List", "History");
    }
    if let Some(ids) = input["chats"].as_array() {
        let ids: Vec<_> = ids.iter().filter_map(Value::as_str).collect();
        if !ids.is_empty() {
            fact(tool, "Chats", ids.join("\n"));
        }
    }
}
/// What a call that reads where time went does (`time_report`), when `name` is one, by its name
/// without Claude's server prefix. Its answer is kept as other calls' are.
fn time_tool(tool: &mut ToolActivity, name: &str, input: &Value) -> bool {
    if name.strip_prefix("mcp__agent_studio__").unwrap_or(name) != crate::time_report::tool::NAME {
        return false;
    }
    tool.name = if crate::time_report::tool::lists(input) {
        "List chats with their time"
    } else {
        "Read the time report"
    }
    .into();
    tool.operation = Some("timeReport".into());
    for (key, label) in [("chat", "Chat"), ("find", "Text")] {
        if let Some(value) = field(input, key) {
            fact(tool, label, value);
        }
    }
    if let Some(reply) = input["reply"].as_i64() {
        fact(tool, "Reply", reply.to_string());
    }
    true
}
/// What a reservation's release says of its measurement (`reservations`): its report's
/// Measurement line, which says whether it ran beside other heavy work and whose.
fn measurement(tool: &mut ToolActivity, report: &str) {
    if tool.name != "Release the computer" {
        return;
    }
    if let Some(line) = report
        .lines()
        .find_map(|line| line.trim().strip_prefix("Measurement: "))
    {
        let line = line.trim_end_matches('.');
        let (verdict, rest) = line.split_once(", ").unwrap_or((line, ""));
        fact(tool, "Measurement", capitalize(verdict));
        if verdict == "ran beside other heavy work" {
            if let Some((_, what)) = rest.split_once(": ") {
                let what = what
                    .strip_suffix(". Tell the user, and offer to measure again")
                    .unwrap_or(what);
                fact(tool, "Ran beside", what.replace("; ", "\n"));
            }
        }
    }
}
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
/// Agent Studio's own tools, whose arguments and results other panels already show.
fn studio_tool(name: &str) -> bool {
    name.starts_with("mcp__agent_studio__")
        || matches!(
            name,
            "studio_ask_user"
                | "studio_update_plan"
                | "visualize"
                | "send_files"
                | "compare_files"
                | "show_artifact"
                | "save_screen"
                | "list_screens"
                | "read_screen"
                | "list_mcp_tools"
                | "call_mcp_tool"
        )
}
/// The title of the screen a save_screen call saves, or of the page a show_artifact call shows,
/// which its row shows.
fn screen_title(name: &str, input: &Value) -> Option<String> {
    (name.ends_with("save_screen") || name.ends_with("show_artifact"))
        .then(|| field(input, "title"))
        .flatten()
}
/// Claude tools whose inputs other panels show or that carry file bodies.
fn claude_builtin(name: &str) -> bool {
    matches!(
        name,
        "Agent"
            | "Task"
            | "Skill"
            | "Read"
            | "Glob"
            | "Grep"
            | "Monitor"
            | "ToolSearch"
            | "Bash"
            | "PowerShell"
            | "Write"
            | "Edit"
            | "MultiEdit"
            | "NotebookEdit"
            | "WebSearch"
            | "WebFetch"
            | "TodoWrite"
            | "TaskCreate"
            | "TaskUpdate"
            | "TaskGet"
            | "TaskList"
            | "TaskOutput"
            | "TaskStop"
            | "AskUserQuestion"
            | "EnterPlanMode"
            | "ExitPlanMode"
            | "Workflow"
            | "SendMessage"
            | "ListAgents"
    )
}
fn text_content(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return clean(text);
    }
    clean(
        &value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
fn source(url: &str, title: &str) -> Option<Source> {
    let parsed = reqwest::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    Some(Source {
        title: clean(title),
        url: parsed.to_string(),
    })
}
fn sources(value: &Value, output: &mut Vec<Source>) {
    if let Some(items) = value.as_array() {
        for item in items {
            sources(item, output);
        }
    } else if value.is_object() {
        if let (Some(url), Some(title)) = (value["url"].as_str(), value["title"].as_str()) {
            if let Some(item) = source(url, title) {
                if !output.iter().any(|s| s.url == item.url) {
                    output.push(item);
                }
            }
        }
        for key in ["content", "results", "links", "sources"] {
            sources(&value[key], output);
        }
        if let Some(text) = value["text"].as_str() {
            sources(&Value::String(text.into()), output);
        }
    } else if let Some(text) = value.as_str() {
        // Claude WebSearch can return a text envelope with one JSON Links array.
        for line in text.lines() {
            if let Some(links) = line.trim().strip_prefix("Links: ") {
                if let Ok(value) = serde_json::from_str::<Value>(links) {
                    sources(&value, output);
                }
            }
        }
    }
}

struct PartialTool {
    id: String,
    name: String,
    parent: Option<String>,
    json: String,
    /// When the model began to write the call.
    at: std::time::Instant,
}
#[derive(Default)]
pub struct ToolDecoder {
    tools: Vec<ToolActivity>,
    partial: HashMap<String, PartialTool>,
    tasks: HashMap<String, String>,
    clocks: HashMap<String, ToolClock>,
    progress_bindings: HashMap<String, (String, String)>,
    child_turns: HashMap<String, String>,
    agent_lifecycle: std::collections::HashSet<String>,
    /// Results waiting for `take_outputs`.
    captured: Vec<CapturedOutput>,
    /// Commands whose output can be read while they run, waiting for `take_printing`, and what Codex
    /// sent of each that runs.
    printing: Vec<Printing>,
    sent: HashMap<String, Sent>,
    /// Records whose newest state a streamed update held back, and when each sub-agent
    /// group last went out.
    held: std::collections::HashSet<String>,
    group_sent: HashMap<String, std::time::Instant>,
    /// Sub-agents of earlier replies that a SendMessage call of this one resumed, by task, until
    /// their first line names the call that started them.
    resumed: HashMap<String, subagents::Resumed>,
    /// How long the model took to write the call whose record is being made, by record.
    written: HashMap<String, u64>,
    /// When the reply began, which its records count their start from. None for a transcript
    /// read after the fact, whose records carry no times of their own.
    origin: Option<std::time::Instant>,
    /// The calls of the message each agent writes now, by the call that started the agent, and
    /// the records of those Claude Code holds back (`queue`).
    batches: HashMap<Option<String>, queue::Batch>,
    waiting: std::collections::HashSet<String>,
    /// The calls of the reply's own Claude that have not returned, by Claude's ids.
    calls: std::collections::HashSet<String>,
    /// The records of the calls Agent Studio's gate holds, by the request of the hook each waits in.
    gated: HashMap<String, String>,
    /// Sub-agents that run: since when, and what each ran before this stretch.
    agent_clocks: HashMap<String, (std::time::Instant, u64)>,
    /// What the agent said it will do after its next rest, and what it had done until then, which
    /// that rest's record says (`UP_NEXT`).
    up_next: Option<String>,
    done: Option<String>,
    /// Messages that went to other sessions, waiting for `take_letters`.
    letters: Vec<(String, String)>,
    /// The reply's own agent rests now.
    pub resting: bool,
}
impl ToolDecoder {
    /// The reply's records count their start from `origin`, the moment the reply began.
    pub fn time_from(&mut self, origin: std::time::Instant) {
        self.origin = Some(origin);
    }
    fn since_origin(&self) -> Option<u64> {
        self.origin.map(since)
    }
    pub fn owns_codex_thread(&self, thread: &str, root: &str) -> bool {
        thread == root
            || self
                .tools
                .iter()
                .any(|t| t.id == "codex:agents" && t.agents.iter().any(|a| a.id == thread))
    }
    pub fn codex_server(&mut self, value: &Value, root: &str) -> Vec<ToolActivity> {
        let mut out = vec![];
        let method = value["method"].as_str().unwrap_or_default();
        let params = &value["params"];
        let thread = params["threadId"].as_str().unwrap_or_default();
        if !self.owns_codex_thread(thread, root) {
            return out;
        }
        if self.codex_subagent(value, root, &mut out) {
            return out;
        }
        if self.codex_progress(value, &mut out) {
            return out;
        }
        let item = &params["item"];
        let kind = item["type"].as_str().unwrap_or_default();
        if !self.bind_progress(value) {
            return out;
        }
        if self.codex_hook(value, root, &mut out) {
            return out;
        }
        if self.codex_rest(value, thread == root, &mut out) {
            return out;
        }
        if matches!(method, "item/started" | "item/completed") && kind == "dynamicToolCall" {
            if let Some(id) = field(item, "id") {
                let name = field(item, "tool").unwrap_or_else(|| "Application tool".into());
                let mut tool = fresh(format!("codex:{thread}:{id}"), "tool", &name);
                tool.status = if method == "item/started" {
                    "running"
                } else if item["success"] == false {
                    "error"
                } else {
                    status(item["status"].as_str().unwrap_or_default())
                }
                .into();
                tool.elapsed_ms = progress::duration_ms(&item["durationMs"]);
                if thread != root {
                    tool.parent_id = Some(thread.into());
                }
                if let Some(pc) = pc_name(&name) {
                    pc_tool(&mut tool, pc, &item["arguments"]);
                }
                if let Some(chat) = chat_name(&name) {
                    chat_tool(&mut tool, chat, &item["arguments"]);
                }
                if let Some(workflow) = workflow_name(&name) {
                    workflow_tool(&mut tool, workflow, &item["arguments"]);
                }
                time_tool(&mut tool, &name, &item["arguments"]);
                // Agent Studio's own tools show their arguments and results in other panels.
                if studio_tool(&name) {
                    tool.detail = Some(
                        screen_title(&name, &item["arguments"])
                            .unwrap_or_else(|| "Application tool call reported by Codex.".into()),
                    );
                } else {
                    self.set_input(&mut tool, &item["arguments"]);
                    if method == "item/completed" {
                        let (text, images) = result_parts(&item["contentItems"]);
                        measurement(&mut tool, &text);
                        let mut output = CapturedOutput::new(&tool.id);
                        output.stdout = text;
                        output.images = images;
                        self.capture(&mut tool, output);
                    }
                }
                self.publish(tool, &mut out);
            }
        } else if matches!(method, "item/started" | "item/completed") {
            let normalized = match kind {
                "commandExecution" => "command_execution",
                "fileChange" => "file_change",
                "mcpToolCall" => "mcp_tool_call",
                "collabAgentToolCall" => "collab_tool_call",
                "webSearch" => "web_search",
                "imageView" => "image_view",
                "imageGeneration" => "image_generation",
                _ => return out,
            };
            let mut item = item.clone();
            item["type"] = Value::String(normalized.into());
            if let Some(id) = item["id"].as_str() {
                item["id"] = Value::String(format!("{thread}:{id}"));
            }
            if thread != root {
                item["parent_id"] = Value::String(thread.into());
            }
            if normalized == "collab_tool_call" {
                for (new, old) in [
                    ("sender_thread_id", "senderThreadId"),
                    ("receiver_thread_ids", "receiverThreadIds"),
                    ("agents_states", "agentsStates"),
                ] {
                    item[new] = item[old].clone();
                }
                item["tool"] = Value::String(
                    match item["tool"].as_str().unwrap_or_default() {
                        "spawnAgent" => "spawn_agent",
                        "sendInput" => "send_input",
                        "closeAgent" => "close_agent",
                        value => value,
                    }
                    .into(),
                );
            }
            let event = serde_json::json!({"type":if method == "item/started" {"item.started"} else {"item.completed"},"item":item});
            self.codex(&event, &mut out);
        }
        out
    }
    /// Codex's rests between two checks, and what the agent says it will do after the next one,
    /// which shows on that rest's record rather than as a call of its own. Returns whether the line
    /// was about either.
    fn codex_rest(&mut self, value: &Value, own: bool, out: &mut Vec<ToolActivity>) -> bool {
        let started = match value["method"].as_str() {
            Some("item/started") => true,
            Some("item/completed") => false,
            _ => return false,
        };
        let (params, item) = (&value["params"], &value["params"]["item"]);
        match item["type"].as_str().unwrap_or_default() {
            "sleep" => {
                let Some(id) = field(item, "id") else {
                    return true;
                };
                let thread = params["threadId"].as_str().unwrap_or_default();
                let id = format!("codex:{thread}:{id}");
                let mut tool = self.existing(&id).unwrap_or_else(|| {
                    let mut tool = fresh(id, "tool", "Rest");
                    tool.operation = Some(REST.into());
                    if own {
                        tool.detail = self.up_next.clone();
                        if let Some(done) = self.done.take() {
                            fact(&mut tool, "Done so far", done);
                        }
                    } else {
                        tool.parent_id = Some(thread.into());
                    }
                    tool
                });
                let began = item["startedAtMs"].as_u64();
                if tool.until.is_none() {
                    // A transcript read afterwards names when the rest began.
                    let from = if started { super::now_ms() } else { began };
                    tool.until = from
                        .zip(item["durationMs"].as_u64())
                        .map(|(from, rests)| from.saturating_add(rests));
                }
                if own {
                    self.resting = started;
                }
                if !started {
                    tool.status = "complete".into();
                    tool.elapsed_ms = item["completedAtMs"]
                        .as_u64()
                        .zip(began)
                        .map(|(ended, began)| ended.saturating_sub(began))
                        .filter(|ms| *ms <= progress::MAX_ELAPSED_MS);
                }
                self.publish(tool, out);
                true
            }
            "dynamicToolCall" | "mcpToolCall" if item["tool"] == UP_NEXT => {
                let refused = item["success"] == false || item["status"] == "failed";
                if own && !started && !refused {
                    let said = &item["arguments"];
                    self.up_next = field(said, "status");
                    if let Some(done) = field(said, "history_summary") {
                        self.done = Some(done);
                    }
                }
                true
            }
            // What the user writes can change what comes next, so the agent says it again.
            "userMessage" if own => {
                self.up_next = None;
                self.done = None;
                false
            }
            _ => false,
        }
    }
    #[cfg(test)]
    pub fn records(&self) -> &[ToolActivity] {
        &self.tools
    }
    /// Whether the reply's own Claude is in a call: one that has not returned, whatever it began that goes on, and
    /// whether that is over already. Its hook comes just before it returns.
    pub fn is_in_a_call(&self) -> bool {
        !self.calls.is_empty()
    }
    fn existing(&self, id: &str) -> Option<ToolActivity> {
        self.tools.iter().find(|t| t.id == id).cloned()
    }
    /// A Codex command whose process went on after its turn ended, which Codex lists among the
    /// thread's background terminals: it runs in the background, as a Claude command run so does.
    pub fn left_running(&mut self, id: &str) -> Option<ToolActivity> {
        let mut tool = self.existing(id)?;
        if tool.status != "running" || tool.background {
            return None;
        }
        tool.background = true;
        let mut out = vec![];
        self.publish(tool, &mut out);
        out.pop()
    }
    fn publish(&mut self, tool: ToolActivity, out: &mut Vec<ToolActivity>) {
        self.record(tool, out, false);
    }
    /// Keeps the newest state of `tool` and sends it on, unless `hold`: a held update waits
    /// for the next one sent for the same record, or for `tick`.
    fn record(&mut self, mut tool: ToolActivity, out: &mut Vec<ToolActivity>, hold: bool) {
        if let Some(previous) = self.existing(&tool.id) {
            if tool.category != "agent" && previous.status != "running" && tool.status == "running"
            {
                return;
            }
            if tool.progress.is_none() {
                tool.progress = previous.progress;
            }
            if previous.status != "running" && tool.elapsed_ms.is_none() {
                tool.elapsed_ms = previous.elapsed_ms;
            }
            if tool.write_ms.is_none() {
                tool.write_ms = previous.write_ms;
            }
            if tool.wait_ms.is_none() {
                tool.wait_ms = previous.wait_ms;
            }
            tool.start_ms = previous.start_ms;
        } else {
            tool.start_ms = self.since_origin();
        }
        if let Some(written) = self.written.get(&tool.id) {
            tool.write_ms = Some(*written);
        }
        // Only a call that has not begun waits: one that ended, or went on in the background,
        // has begun, whatever its turn seemed.
        tool.waiting = tool.status == "running"
            && !tool.background
            && (self.waiting.contains(&tool.id) || self.gated.values().any(|id| *id == tool.id));
        if !tool.waiting {
            self.waiting.remove(&tool.id);
            self.gated.retain(|_, id| *id != tool.id);
        }
        self.time_tool(&mut tool);
        if let Some(index) = self.tools.iter().position(|t| t.id == tool.id) {
            tool.revision = self.tools[index].revision;
            if tool == self.tools[index] {
                // An update that changes nothing still sends what an earlier one held.
                if !hold && self.held.remove(&tool.id) {
                    let tool = self.tools[index].clone();
                    self.sent(&tool, out);
                }
                return;
            }
            tool.revision += 1;
            self.tools[index] = tool.clone();
        } else {
            // Every call a reply makes is recorded, however long it runs: each record is
            // metadata, and results stay on the executing computer.
            tool.revision = 1;
            self.tools.push(tool.clone());
        }
        if hold {
            self.held.insert(tool.id);
        } else {
            self.held.remove(&tool.id);
            self.sent(&tool, out);
        }
    }
    fn sent(&mut self, tool: &ToolActivity, out: &mut Vec<ToolActivity>) {
        if tool.category == "agent" {
            self.group_sent
                .insert(tool.id.clone(), std::time::Instant::now());
        }
        out.push(tool.clone());
    }
    /// Sends what streamed updates held back.
    fn release_held(&mut self, out: &mut Vec<ToolActivity>) {
        for id in std::mem::take(&mut self.held) {
            if let Some(tool) = self.existing(&id) {
                self.sent(&tool, out);
            }
        }
    }
    /// What streamed updates held back, for a reply whose calls no longer tick.
    pub fn flush(&mut self) -> Vec<ToolActivity> {
        let mut out = vec![];
        self.release_held(&mut out);
        out
    }
    /// Whether a Claude line reports on this reply's sub-agents or native workflows: their
    /// own calls and messages, or their tasks. Background shells and monitors are left to the
    /// background work watch, which reports their outcomes itself.
    pub fn owns_claude_line(&self, value: &Value) -> bool {
        let agents = self
            .tools
            .iter()
            .find(|t| t.id == "claude:agents")
            .map(|group| &group.agents);
        let agent = |id: &str| agents.is_some_and(|agents| agents.iter().any(|a| a.id == id));
        if let Some(parent) = value["parent_tool_use_id"].as_str() {
            return agent(parent);
        }
        if value["type"] != "system" {
            return false;
        }
        let owned = |id: &str| {
            agent(id) || {
                let key = format!("claude:{id}");
                self.tools
                    .iter()
                    .any(|t| t.id == key && t.name == "Workflow")
            }
        };
        value["tool_use_id"].as_str().is_some_and(owned)
            || value["task_id"]
                .as_str()
                .and_then(|task| self.tasks.get(task))
                .is_some_and(|call| owned(call))
    }
    /// Whether a sub-agent of this reply still runs.
    pub fn agents_running(&self) -> bool {
        self.tools
            .iter()
            .any(|t| t.category == "agent" && t.agents.iter().any(|a| a.status == "running"))
    }
    /// The CLI process ended, taking this reply's running sub-agents and calls with it.
    pub fn stop_running(&mut self) -> Vec<ToolActivity> {
        let mut out = vec![];
        let running: Vec<_> = self
            .tools
            .iter()
            .filter(|t| t.status == "running" || t.agents.iter().any(|a| a.status == "running"))
            .cloned()
            .collect();
        for mut tool in running {
            for agent in tool.agents.iter_mut().filter(|a| a.status == "running") {
                agent.status = "cancelled".into();
            }
            if tool.agents.is_empty() {
                tool.status = "cancelled".into();
                self.publish(tool, &mut out);
            } else {
                self.publish_group(tool, &mut out);
            }
        }
        out
    }
    fn group(&self, provider: &str) -> ToolActivity {
        let id = format!("{provider}:agents");
        self.existing(&id)
            .unwrap_or_else(|| fresh(id, "agent", "Sub-agents"))
    }
    fn publish_group(&mut self, group: ToolActivity, out: &mut Vec<ToolActivity>) {
        self.record_group(group, out, false);
    }
    /// A group whose child text is streaming goes out at most every `STREAMED_TEXT_EVERY`.
    fn publish_streamed_group(&mut self, group: ToolActivity, out: &mut Vec<ToolActivity>) {
        self.record_group(group, out, true);
    }
    fn record_group(
        &mut self,
        mut group: ToolActivity,
        out: &mut Vec<ToolActivity>,
        streamed: bool,
    ) {
        // Each sub-agent keeps when it began and, once it stops, how long it ran.
        if let Some(now) = self.since_origin() {
            for agent in &mut group.agents {
                if agent.start_ms.is_none() {
                    agent.start_ms = Some(now);
                }
                let running = agent.status == "running";
                match self.agent_clocks.get(&agent.id) {
                    None if running => {
                        self.agent_clocks.insert(
                            agent.id.clone(),
                            (std::time::Instant::now(), agent.elapsed_ms.unwrap_or(0)),
                        );
                    }
                    Some((since, before)) if !running => {
                        agent.elapsed_ms = Some(
                            before
                                .saturating_add(since.elapsed().as_millis() as u64)
                                .min(progress::MAX_ELAPSED_MS),
                        );
                        self.agent_clocks.remove(&agent.id);
                    }
                    _ => {}
                }
            }
        }
        if !group.agents.is_empty() {
            group.status = if group.agents.iter().any(|a| a.status == "running") {
                "running"
            } else if group.agents.iter().any(|a| a.status == "error") {
                "error"
            } else if group.agents.iter().any(|a| a.status == "unknown") {
                "unknown"
            } else if group.agents.iter().any(|a| a.status == "cancelled") {
                "cancelled"
            } else {
                "complete"
            }
            .into();
        }
        let hold = streamed
            && self
                .group_sent
                .get(&group.id)
                .is_some_and(|at| at.elapsed() < subagents::STREAMED_TEXT_EVERY);
        self.record(group, out, hold);
    }
    fn agent<'a>(group: &'a mut ToolActivity, id: &str) -> Option<&'a mut AgentActivity> {
        if let Some(index) = group.agents.iter().position(|a| a.id == id) {
            return Some(&mut group.agents[index]);
        }
        group.agents.push(AgentActivity {
            id: clean(id),
            agent_id: None,
            name: format!("Sub-agent {}", group.agents.len() + 1),
            status: "running".into(),
            parent_id: None,
            task: None,
            result: None,
            messages: vec![],
            background: false,
            start_ms: None,
            elapsed_ms: None,
            model: None,
            reasoning: None,
            told: vec![],
        });
        group.agents.last_mut()
    }
    pub fn decode(&mut self, provider: &str, v: &Value) -> Vec<ToolActivity> {
        let mut out = vec![];
        if provider == "codex" {
            self.codex(v, &mut out);
        }
        if provider == "claude" {
            self.claude(v, &mut out);
        }
        out
    }
    fn codex(&mut self, v: &Value, out: &mut Vec<ToolActivity>) {
        let event = v["type"].as_str().unwrap_or_default();
        if !matches!(event, "item.started" | "item.updated" | "item.completed") {
            return;
        }
        let item = &v["item"];
        let Some(id) = field(item, "id") else {
            return;
        };
        let kind = item["type"].as_str().unwrap_or_default();
        if kind == "collab_tool_call" {
            let mut group = self.group("codex");
            let action = item["tool"].as_str().unwrap_or_default();
            if item["status"] == "failed" {
                group.status = "error".into();
                group.detail = Some("A delegation operation failed.".into());
            }
            let mut ids: Vec<String> = item["receiver_thread_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(String::from))
                .collect();
            if let Some(states) = item["agents_states"].as_object() {
                // In the order they were started, which their ids hold: Codex lists them in none.
                for id in crate::canonical::by_name(states).into_keys() {
                    if !ids.contains(id) {
                        ids.push(id.clone());
                    }
                }
            }
            for id in ids {
                if let Some(agent) = Self::agent(&mut group, &id) {
                    if action == "spawn_agent" {
                        if let Some(task) = field(item, "prompt") {
                            agent.task = Some(task);
                        }
                        agent.parent_id = field(item, "sender_thread_id");
                        // What the call asked for, until Codex reports what it resolved as it
                        // created the sub-agent (`codex_subagent`).
                        if agent.model.is_none() {
                            agent.model = field(item, "model");
                        }
                        if agent.reasoning.is_none() {
                            agent.reasoning = field(item, "reasoningEffort")
                                .or_else(|| field(item, "reasoning_effort"));
                        }
                    }
                    let state = &item["agents_states"][&id];
                    if let Some(reported) = state["status"].as_str() {
                        agent.status = status(reported).into();
                    }
                    if let Some(result) = field(state, "message") {
                        agent.result = Some(result);
                    }
                    if action == "close_agent"
                        && event == "item.completed"
                        && item["status"] != "failed"
                        && agent.status == "running"
                    {
                        agent.status = "cancelled".into();
                    }
                }
            }
            self.publish_group(group, out);
            return;
        }
        let (category, name) = match kind {
            "web_search" => ("search", "Web search"),
            "command_execution" => ("tool", "Run command"),
            "file_change" => ("tool", "Edit files"),
            "mcp_tool_call" => ("tool", "Connected tool"),
            "image_view" => ("tool", "View image"),
            "image_generation" => ("tool", "Generate image"),
            _ => return,
        };
        let id = format!("codex:{id}");
        let mut tool = self
            .existing(&id)
            .unwrap_or_else(|| fresh(id, category, name));
        if event == "item.completed" {
            tool.elapsed_ms = progress::duration_ms(&item["durationMs"])
                .or_else(|| progress::duration_ms(&item["duration_ms"]));
        }
        tool.parent_id = field(item, "parent_id");
        tool.status = if let Some(value) = item["status"].as_str() {
            status(value)
        } else if event == "item.completed" {
            "complete"
        } else {
            "running"
        }
        .into();
        if kind == "web_search" {
            tool.query = field(item, "query").or_else(|| field(&item["action"], "query"));
            if let Some(url) = item["action"]["url"].as_str() {
                if let Some(link) = source(url, url) {
                    tool.sources = vec![link];
                    tool.name = "Open web page".into();
                }
            }
            sources(item, &mut tool.sources);
        } else if kind == "image_view" {
            tool.operation = Some("viewImage".into());
            tool.path = field(item, "path");
            if event == "item.completed" {
                if let Some(path) = tool.path.clone() {
                    let mut output = CapturedOutput::new(&tool.id);
                    output.images = vec![ImageSource::File { path }];
                    self.capture(&mut tool, output);
                }
            }
        } else if kind == "image_generation" {
            // Codex's own image generation: the picture it saved, or the bytes it returned, kept
            // as this call's result, which the reply also shows as a file it sent.
            tool.operation = Some("generateImage".into());
            if let Some(prompt) = field(item, "revisedPrompt") {
                fact(&mut tool, "Prompt", prompt);
            }
            if let Some(failure) = generation_failure(item) {
                tool.status = "error".into();
                fact(&mut tool, "Failure", failure);
            } else if event == "item.completed" {
                if let Some(image) = generated_image(item) {
                    let mut output = CapturedOutput::new(&tool.id);
                    output.images = vec![image];
                    // The reply names the picture by its place, which it keeps as a sent file's.
                    output.sent = true;
                    self.capture(&mut tool, output);
                }
            }
        } else if kind == "command_execution" {
            tool.command_run = true;
            tool.operation = Some("command".into());
            if let Some(command) = item["command"].as_str() {
                let (shell, script) = unwrap_shell(command);
                self.set_command(&mut tool, &script, shell);
            }
            // It is called a read only where all of it is one: Codex calls a script that reads a
            // file on its way one too.
            let command = item["command"].as_str().filter(|_| tool.looks);
            if let Some(path) = command.and_then(direct_read_path) {
                tool.name = "Read file".into();
                tool.operation = Some("read".into());
                tool.path = Some(path);
            }
            if let Some(cwd) = field(item, "cwd") {
                fact(&mut tool, "Folder", cwd);
            }
            let exit_code = item["exitCode"]
                .as_i64()
                .or_else(|| item["exit_code"].as_i64());
            if tool.status == "running" && self.existing(&tool.id).is_none() {
                // It sends what comes, so that until then it is known that nothing did.
                self.sent_of(&tool.id);
            }
            if event == "item.completed" {
                let text = item["aggregatedOutput"]
                    .as_str()
                    .or_else(|| item["aggregated_output"].as_str())
                    .unwrap_or_default();
                // Codex leaves out the middle of what is longer than a megabyte, which it sent.
                let sent = self.sent.remove(&tool.id);
                let whole = sent.and_then(|sent| sent.completes(text));
                let known = self.existing(&tool.id).and_then(|known| known.output);
                let known =
                    known.filter(|known| whole.is_none() && known.bytes > text.len() as u64);
                if known.is_some() {
                    // Its end is told once more, without what was kept as it ended.
                    tool.output = known;
                } else {
                    let mut output = CapturedOutput::new(&tool.id);
                    output.stdout = whole.unwrap_or_else(|| text.into());
                    output.exit_code = exit_code;
                    self.capture(&mut tool, output);
                }
            }
            let actions = item["commandActions"].as_array().filter(|_| tool.looks);
            for action in actions.into_iter().flatten() {
                match action["type"].as_str().unwrap_or_default() {
                    "read" => {
                        tool.name = "Read file".into();
                        tool.operation = Some("read".into());
                        if let Some(path) = field(action, "path") {
                            tool.path = Some(path);
                        }
                    }
                    "listFiles" | "list_files" => {
                        tool.name = "List files".into();
                        tool.operation = Some("glob".into());
                        tool.path = field(action, "path");
                    }
                    "search" => {
                        tool.name = "Search files".into();
                        tool.operation = Some("grep".into());
                        tool.query = field(action, "query");
                        tool.path = field(action, "path");
                    }
                    _ => {}
                }
            }
            let reported_read = item["commandActions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|action| action["type"] == "read")
                .find_map(|action| field(action, "path").filter(|path| is_skill_path(path)));
            if let Some(path) =
                reported_read.or_else(|| item["command"].as_str().and_then(skill_read_path))
            {
                if let Some(other) = &tool.path {
                    if other != &path {
                        let other = other.clone();
                        fact(&mut tool, "Also read", other);
                    }
                }
                tool.category = "skill".into();
                tool.name = "Read skill file".into();
                tool.operation = Some("read".into());
                tool.path = Some(path);
                tool.detail = Some("A skill file read was reported by the CLI. This does not establish that every skill instruction was followed.".into());
            }
        } else if kind == "mcp_tool_call" {
            let (server, called) = (field(item, "server"), field(item, "tool"));
            if let Some(name) = &called {
                tool.name = format!("Connected tool: {name}");
            }
            if let Some(server) = &server {
                fact(&mut tool, "Connection", server);
            }
            if let (Some(server), Some(called)) = (server, called) {
                tool.connected = (server != "agent_studio").then_some((server, called));
            }
            self.set_input(&mut tool, &item["arguments"]);
            if event == "item.completed" {
                let result = &item["result"];
                let (mut text, images) = result_parts(&result["content"]);
                if text.is_empty() && !result["structuredContent"].is_null() {
                    text = serde_json::to_string_pretty(&result["structuredContent"])
                        .unwrap_or_default();
                }
                let mut output = CapturedOutput::new(&tool.id);
                output.stdout = text;
                output.images = images;
                if let Some(error) = item["error"]["message"].as_str() {
                    output.stderr = error.into();
                }
                self.capture(&mut tool, output);
            }
        } else if kind == "file_change" {
            tool.operation = Some("edit".into());
            let paths = item["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|change| field(change, "path"))
                .collect::<Vec<_>>();
            if !paths.is_empty() {
                fact(&mut tool, "Files", paths.join("\n"));
            }
        }
        self.publish(tool, out);
    }
    fn claude_tool(
        &mut self,
        id: &str,
        name: &str,
        input: &Value,
        parent: Option<String>,
        out: &mut Vec<ToolActivity>,
    ) {
        if matches!(name, "Agent" | "Task") {
            let mut group = self.group("claude");
            if let Some(agent) = Self::agent(&mut group, id) {
                if let Some(resume) = field(input, "resume") {
                    agent.agent_id = Some(resume);
                }
                if let Some(name) =
                    field(input, "description").or_else(|| field(input, "subagent_type"))
                {
                    agent.name = name;
                }
                if let Some(task) = field(input, "prompt") {
                    agent.task = Some(task);
                }
                // The effort its call asked for, until the sub-agent's own calls report the
                // one it runs at (`claude_hook_input`).
                if agent.reasoning.is_none() {
                    agent.reasoning = field(input, "effort");
                }
                agent.parent_id = parent;
            }
            self.publish_group(group, out);
            return;
        }
        let tool_id = format!("claude:{id}");
        let category = match name {
            "Skill" => "skill",
            "WebSearch" | "WebFetch" => "search",
            _ => "tool",
        };
        let mut tool = self
            .existing(&tool_id)
            .unwrap_or_else(|| fresh(tool_id, category, name));
        tool.parent_id = parent;
        if self.claude_team_tool(&mut tool, name, input) {
            self.publish(tool, out);
            return;
        }
        if let Some(pc) = pc_name(name) {
            pc_tool(&mut tool, pc, input);
            self.publish(tool, out);
            return;
        }
        if let Some(chat) = chat_name(name).filter(|_| name.starts_with("mcp__agent_studio__")) {
            chat_tool(&mut tool, chat, input);
            self.publish(tool, out);
            return;
        }
        if let Some(workflow) =
            workflow_name(name).filter(|_| name.starts_with("mcp__agent_studio__"))
        {
            workflow_tool(&mut tool, workflow, input);
            self.publish(tool, out);
            return;
        }
        if name.starts_with("mcp__agent_studio__") && time_tool(&mut tool, name, input) {
            self.publish(tool, out);
            return;
        }
        match name {
            "Skill" => {
                tool.name = field(input, "skill")
                    .map(|s| format!("Skill: {s}"))
                    .unwrap_or_else(|| "Load skill".into());
                tool.detail = Some("Skill invocation reported by Claude.".into());
                if let Some(args) = field(input, "args") {
                    fact(&mut tool, "Arguments", args);
                }
            }
            "Read" => {
                tool.operation = Some("read".into());
                if let Some(path) = field(input, "file_path") {
                    if is_skill_path(&path) {
                        tool.category = "skill".into();
                        tool.name = "Read skill file".into();
                    } else if is_image_path(&path) {
                        tool.name = "View image".into();
                        tool.operation = Some("viewImage".into());
                    }
                    tool.path = Some(path);
                }
                for (key, label) in [("offset", "Start line"), ("limit", "Line limit")] {
                    if let Some(value) = input[key].as_u64() {
                        fact(&mut tool, label, value);
                    }
                }
                if let Some(pages) = field(input, "pages") {
                    fact(&mut tool, "Pages", pages);
                }
            }
            "Glob" | "Grep" => {
                tool.name = if name == "Glob" {
                    "Find files"
                } else {
                    "Search file contents"
                }
                .into();
                tool.operation = Some(if name == "Glob" { "glob" } else { "grep" }.into());
                if let Some(pattern) = field(input, "pattern") {
                    tool.query = Some(pattern);
                }
                if let Some(path) = field(input, "path") {
                    tool.path = Some(path);
                }
                if let Some(glob) = field(input, "glob") {
                    fact(&mut tool, "File filter", glob);
                }
            }
            "mcp__agent_studio__await_background_tasks" => {
                tool.name = "Wait for background tasks".into();
                if let Some(ids) = input["task_ids"].as_array() {
                    let ids: Vec<_> = ids.iter().filter_map(Value::as_str).collect();
                    fact(&mut tool, "Tasks", ids.join(", "));
                }
            }
            "Monitor" => {
                // A background watch over a shell command.
                tool.operation = Some("monitor".into());
                if let Some(description) = field(input, "description") {
                    tool.detail = Some(description);
                }
                if let Some(command) = input["command"].as_str() {
                    self.set_command(&mut tool, command, None);
                }
            }
            "ToolSearch" => {
                tool.name = "Find tools".into();
                tool.operation = Some("toolSearch".into());
                if let Some(query) = field(input, "query") {
                    tool.query = Some(query);
                }
            }
            "Bash" | "PowerShell" => {
                tool.name = "Run command".into();
                tool.command_run = true;
                tool.operation = Some("command".into());
                if let Some(description) = field(input, "description") {
                    tool.detail = Some(description);
                }
                if let Some(command) = input["command"].as_str() {
                    let shell = if name == "Bash" { "bash" } else { "powershell" };
                    self.set_command(&mut tool, command, Some(shell));
                }
            }
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
                tool.operation = Some("edit".into());
                tool.path = field(input, "file_path").or_else(|| field(input, "notebook_path"));
            }
            "WebSearch" => {
                tool.name = "Web search".into();
                if let Some(query) = field(input, "query") {
                    tool.query = Some(query);
                }
            }
            "WebFetch" => {
                tool.name = "Open web page".into();
                if let Some(url) = input["url"].as_str() {
                    if let Some(link) = source(url, url) {
                        tool.sources = vec![link];
                    }
                }
                if let Some(prompt) = field(input, "prompt") {
                    fact(&mut tool, "Prompt", prompt);
                }
            }
            "mcp__agent_studio__save_screen" | "mcp__agent_studio__show_artifact" => {
                tool.detail = screen_title(name, input)
            }
            // The tool a chat calls as screens call it, and the place it names.
            "mcp__agent_studio__call_mcp_tool" => {
                if let (Some(server), Some(called)) = (field(input, "server"), field(input, "tool"))
                {
                    tool.detail = Some(match field(input, "where") {
                        Some(place) => format!("{called} of {server} in {place}"),
                        None => format!("{called} of {server}"),
                    });
                    // It reaches that server's tool as the chat's own MCP calls do.
                    tool.connected = Some((server, called));
                }
            }
            "mcp__agent_studio__list_mcp_tools" => tool.detail = field(input, "where"),
            // Claude Code's own artifact tools, which act on claude.ai, built in or the
            // claude-artifacts MCP server's that take their place: their action and what it acts
            // on, with their input but the page text its edits, pages and documents carry. An MCP
            // call still names its server, whose calls reservations count.
            _ if crate::providers::published_artifacts::is_artifact_tool(name) => {
                tool.connected =
                    mcp_tool(name).map(|(server, called)| (server.into(), called.into()));
                let action = crate::providers::published_artifacts::mcp_tool_action(name)
                    .map(Into::into)
                    .or_else(|| field(input, "action"))
                    .or_else(|| (name == "Artifact").then(|| "publish".into()));
                if let Some(action) = action.filter(|a| {
                    a.len() <= 40
                        && a.bytes()
                            .all(|b| b.is_ascii_lowercase() || b"_-".contains(&b))
                }) {
                    tool.operation = Some(format!("artifact:{action}"));
                }
                tool.detail = field(input, "title")
                    .or_else(|| {
                        field(input, "file_path").map(|path| {
                            path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string()
                        })
                    })
                    .or_else(|| field(input, "url"));
                let mut shown = input.clone();
                if let Some(fields) = shown.as_object_mut() {
                    for key in [
                        "edits", "data", "writes", "old_str", "new_str", "content", "ops",
                    ] {
                        fields.remove(key);
                    }
                }
                self.set_input(&mut tool, &shown);
            }
            // Connected (MCP) and unrecognized tools show the arguments they were sent.
            _ if !claude_builtin(name) && !studio_tool(name) => {
                tool.connected =
                    mcp_tool(name).map(|(server, called)| (server.into(), called.into()));
                self.set_input(&mut tool, input)
            }
            _ => {}
        }
        self.publish(tool, out);
    }
    /// The result of a finished Claude call, kept on the executing computer: `whole` where its CLI
    /// keeps all of it in a file.
    fn claude_output(
        &mut self,
        tool: &mut ToolActivity,
        block: &Value,
        result: &Value,
        whole: Option<Whole>,
    ) {
        if studio_tool(&tool.name)
            || tool.name == "Wait for background tasks"
            || matches!(tool.operation.as_deref(), Some("toolSearch" | "listAgents"))
            || tool.category == "skill" && tool.operation.as_deref() != Some("read")
        {
            return;
        }
        let failed = block["is_error"] == true;
        let (text, images) = result_parts(&block["content"]);
        // Edits show their diff; only a failure's message is worth keeping.
        if tool.operation.as_deref() == Some("edit") && !failed {
            return;
        }
        let mut output = CapturedOutput::new(&tool.id);
        output.images = images;
        output.file = whole.filter(|_| tool.operation.as_deref() == Some("command"));
        match tool.operation.as_deref() {
            Some("command") if failed => {
                let text = claude_error_text(&text);
                match claude_exit_code(text) {
                    Some((code, rest)) => {
                        output.exit_code = Some(code);
                        output.stdout = rest.into();
                    }
                    None => output.stdout = text.into(),
                }
            }
            Some("command") if result.is_object() => {
                output.stdout = result["stdout"].as_str().unwrap_or_default().into();
                output.stderr = result["stderr"].as_str().unwrap_or_default().into();
                // A launch that moved to the background has no exit status yet.
                if !tool.background {
                    if let Some(meaning) = field(result, "returnCodeInterpretation") {
                        fact(tool, "Result", meaning);
                    } else if result["interrupted"] != true {
                        output.exit_code = Some(0);
                    }
                }
                if result["interrupted"] == true {
                    fact(tool, "Interrupted", "Yes");
                }
                if let Some(summary) = git_operation(&result["gitOperation"]) {
                    fact(tool, "Git", summary);
                }
                if output.stdout.is_empty() && output.stderr.is_empty() {
                    output.stdout = text;
                }
            }
            Some("read" | "viewImage") if result["file"]["content"].is_string() => {
                output.stdout = result["file"]["content"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or(text);
                output.start_line = result["file"]["startLine"].as_u64();
            }
            Some("glob" | "grep") if result.is_object() && !failed => {
                output.stdout = match result["content"].as_str() {
                    Some(content) if !content.is_empty() => content.into(),
                    _ => result["filenames"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                output.truncated = result["truncated"] == true;
                if output.stdout.is_empty() {
                    output.stdout = text;
                }
            }
            _ if tool.category == "search" && tool.name == "Open web page" && !failed => {
                output.stdout = result["result"].as_str().map(str::to_owned).unwrap_or(text);
                if let Some(code) = result["code"].as_u64() {
                    let label = field(result, "codeText").unwrap_or_default();
                    fact(tool, "HTTP status", format!("{code} {label}").trim());
                }
            }
            _ if tool.category == "search" && !failed => {
                // Source links are shown separately; keep the summary text.
                output.stdout = text
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("Links: "))
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            _ => output.stdout = claude_error_text(&text).into(),
        }
        if tool.operation.as_deref() == Some("read") && !output.images.is_empty() {
            tool.name = "View image".into();
            tool.operation = Some("viewImage".into());
        }
        self.capture(tool, output);
    }
    fn claude(&mut self, v: &Value, out: &mut Vec<ToolActivity>) {
        self.claude_line(v, out);
        // A call that ended lets those it held back begin.
        self.start_released(out);
    }
    fn claude_line(&mut self, v: &Value, out: &mut Vec<ToolActivity>) {
        if self.claude_progress(v, out) {
            return;
        }
        if self.claude_hook(v, out) {
            return;
        }
        let kind = v["type"].as_str().unwrap_or_default();
        let parent = field(v, "parent_tool_use_id");
        if !v["parent_tool_use_id"].is_null() && parent.is_none() {
            return;
        }
        self.claude_resumed_child(v, out);
        self.claude_child_text(v, out);
        if kind == "stream_event" {
            let event = &v["event"];
            let key = format!("{}:{}", parent.as_deref().unwrap_or("root"), event["index"]);
            match event["type"].as_str().unwrap_or_default() {
                "message_start" => {
                    // Every call before it has returned, or was written in vain.
                    if parent.is_none() {
                        self.calls.clear();
                    }
                    self.begin_message(parent.clone(), field(&event["message"], "id"))
                }
                "content_block_start" => {
                    let block = &event["content_block"];
                    if matches!(block["type"].as_str(), Some("tool_use" | "server_tool_use")) {
                        if let (Some(id), Some(name)) = (field(block, "id"), field(block, "name")) {
                            // The API runs a server tool's call as it writes the message.
                            if block["type"] == "tool_use" {
                                self.enqueue(&parent, &id, &name);
                                self.calls.extend(parent.is_none().then(|| id.clone()));
                            }
                            self.claude_tool(&id, &name, &block["input"], parent.clone(), out);
                            self.partial.insert(
                                key,
                                PartialTool {
                                    id,
                                    name,
                                    parent: parent.clone(),
                                    json: String::new(),
                                    at: std::time::Instant::now(),
                                },
                            );
                        }
                    }
                }
                "content_block_delta" if event["delta"]["type"] == "input_json_delta" => {
                    if let Some(tool) = self.partial.get_mut(&key) {
                        if let Some(partial) = event["delta"]["partial_json"].as_str() {
                            tool.json.push_str(partial);
                        }
                    }
                }
                "content_block_stop" => {
                    if let Some(tool) = self.partial.remove(&key) {
                        if let Ok(input) = serde_json::from_str::<Value>(&tool.json) {
                            // The call is written, and its record says how long that took.
                            self.written.insert(
                                format!("claude:{}", tool.id),
                                (tool.at.elapsed().as_millis() as u64)
                                    .min(progress::MAX_ELAPSED_MS),
                            );
                            self.claude_tool(&tool.id, &tool.name, &input, tool.parent, out);
                            self.written.remove(&format!("claude:{}", tool.id));
                        }
                    }
                }
                _ => {}
            }
        }
        if kind == "assistant" {
            self.begin_message(parent.clone(), field(&v["message"], "id"));
        }
        if kind == "result" && parent.is_none() {
            self.calls.clear();
        }
        if matches!(kind, "assistant" | "user") {
            for block in v["message"]["content"].as_array().into_iter().flatten() {
                match block["type"].as_str().unwrap_or_default() {
                    "tool_use" | "server_tool_use" => {
                        if let (Some(id), Some(name)) = (field(block, "id"), field(block, "name")) {
                            if block["type"] == "tool_use" {
                                self.enqueue(&parent, &id, &name);
                                self.calls.extend(parent.is_none().then(|| id.clone()));
                            }
                            self.claude_tool(&id, &name, &block["input"], parent.clone(), out);
                        }
                    }
                    "tool_result" | "web_search_tool_result" => {
                        let Some(id) = field(block, "tool_use_id") else {
                            continue;
                        };
                        self.calls.remove(&id);
                        let mut group = self.group("claude");
                        if let Some(agent) = group.agents.iter_mut().find(|a| a.id == id) {
                            if agent.parent_id != parent {
                                continue;
                            }
                            if let Some(agent_id) = field(&v["tool_use_result"], "agentId") {
                                agent.agent_id = Some(agent_id);
                            }
                            // The model it ran, or runs in the background, on.
                            if let Some(model) =
                                subagents::reported_model(&v["tool_use_result"]["resolvedModel"])
                            {
                                agent.model = Some(model);
                            }
                            let failed = block["is_error"] == true;
                            let background = !failed && v["tool_use_result"]["isAsync"] == true;
                            if background {
                                // The child works on after its launch returned. Its task
                                // reports the outcome, which may already have arrived.
                                agent.background = true;
                            } else {
                                agent.status = if failed { "error" } else { "complete" }.into();
                            }
                            if !background {
                                let result = text_content(&v["tool_use_result"]["content"]);
                                if !result.is_empty() {
                                    agent.result = Some(result);
                                } else {
                                    // The calls a sub-agent makes carry no `tool_use_result`:
                                    // what their model read stands in, unframed. A report too
                                    // large for it is the sub-agent's own last message, which
                                    // its record holds already.
                                    match subagents::handed_back(&text_content(&block["content"])) {
                                        subagents::HandBack::Report(report) => {
                                            agent.result = Some(report)
                                        }
                                        subagents::HandBack::Placeholder => {}
                                    }
                                }
                            }
                            self.publish_group(group, out);
                        } else if let Some(mut tool) = self.existing(&format!("claude:{id}")) {
                            if tool.parent_id != parent {
                                continue;
                            }
                            let result = &v["tool_use_result"];
                            let answered = crate::reservations::peers::answered(v);
                            // Of a task that is not there, and of a message nobody took, Claude Code says
                            // so without calling it an error.
                            let failed = block["is_error"] == true
                                || block["content"]["type"] == "web_search_tool_result_error"
                                || tool.name == "TaskUpdate" && result["success"] == false
                                || tool.name == letters::TO_AGENT
                                    && answered.is_some_and(|own| own["success"] == false);
                            // A launch that returns while its task keeps running moved that
                            // task to the background: a shell, or a Monitor watching one. A
                            // sub-agent's result does not say so, but its task did as it started.
                            let background = !failed
                                && (tool.background
                                    || (tool.command_run
                                        && (result["isAsync"] == true
                                            || result["backgroundTaskId"].is_string()))
                                    || (tool.operation.as_deref() == Some("monitor")
                                        && result["taskId"].is_string()));
                            if background {
                                // The status follows the task: running, or the outcome it
                                // reported before this result arrived.
                                tool.background = true;
                            } else {
                                tool.background = false;
                                tool.status = if failed { "error" } else { "complete" }.into();
                            }
                            if tool.category == "search" {
                                sources(&block["content"], &mut tool.sources);
                                sources(result, &mut tool.sources);
                            }
                            if tool.operation.as_deref() == Some("listAgents") {
                                Self::claude_agent_list(&mut tool, result);
                            }
                            self.letters.extend(tool.went(answered));
                            match tool.operation.as_deref() {
                                Some("read") => {
                                    for (key, label) in [
                                        ("numLines", "Lines read"),
                                        ("startLine", "Start line"),
                                        ("totalLines", "Total lines"),
                                    ] {
                                        if let Some(count) = result["file"][key].as_u64() {
                                            fact(&mut tool, label, count);
                                        }
                                    }
                                }
                                Some("glob" | "grep") => {
                                    for (key, label) in [
                                        ("numFiles", "Files found"),
                                        ("numLines", "Matching lines"),
                                    ] {
                                        if let Some(count) = result[key].as_u64() {
                                            fact(&mut tool, label, count);
                                        }
                                    }
                                    let paths = result["filenames"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .filter_map(|p| p.as_str())
                                        .map(clean)
                                        .collect::<Vec<_>>();
                                    if !paths.is_empty() {
                                        fact(&mut tool, "Matching files", paths.join("\n"));
                                    }
                                }
                                Some("toolSearch") => {
                                    let names = block["content"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .filter(|b| b["type"] == "tool_reference")
                                        .filter_map(|b| field(b, "tool_name"))
                                        .collect::<Vec<_>>();
                                    if !names.is_empty() {
                                        fact(&mut tool, "Tools found", names.join("\n"));
                                    }
                                }
                                Some("pc") if !failed => {
                                    measurement(&mut tool, &text_content(&block["content"]));
                                }
                                // An artifact's call names it by its title, with its link, from
                                // its structured answer, which an MCP tool's text holds.
                                Some(operation)
                                    if operation.starts_with("artifact:") && !failed =>
                                {
                                    use crate::providers::published_artifacts as artifacts;
                                    let answer = artifacts::answer(&tool.name, result, block);
                                    let answer = answer.as_deref().unwrap_or(&Value::Null);
                                    if let Some(title) = field(answer, "title") {
                                        tool.detail = Some(title.replace(['\n', '\t'], " "));
                                    }
                                    if let Some(url) = answer["url"]
                                        .as_str()
                                        .filter(|url| artifacts::valid_url(url))
                                    {
                                        fact(&mut tool, "Link", url);
                                    }
                                }
                                _ => {}
                            }
                            self.claude_output(&mut tool, block, result, Whole::of(v));
                            if tool.status == "error"
                                && tool.detail.is_none()
                                && tool.output.as_ref().is_none_or(|o| o.bytes == 0)
                            {
                                tool.detail = Some(
                                    "The provider reported that this operation failed.".into(),
                                );
                            }
                            self.publish(tool, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        if kind == "system"
            && matches!(
                v["subtype"].as_str(),
                Some("task_started" | "task_progress" | "task_notification")
            )
        {
            if let Some(progress) = v["workflow_progress"].as_array() {
                let mut group = self.group("claude");
                for entry in progress.iter().filter(|e| e["type"] == "workflow_agent") {
                    let Some(id) = field(entry, "agentId") else {
                        continue;
                    };
                    if let Some(agent) = Self::agent(&mut group, &id) {
                        agent.agent_id = Some(id);
                        agent.name =
                            field(entry, "label").unwrap_or_else(|| "Workflow agent".into());
                        // An agent with an id has left the queue.
                        agent.status = match super::workflow::agent_state(entry) {
                            "pending" | "running" => "running",
                            status @ ("complete" | "error" | "cancelled") => status,
                            _ => "unknown",
                        }
                        .into();
                        agent.result = field(entry, "resultPreview");
                    }
                }
                self.publish_group(group, out);
            }
            let task = field(v, "task_id").unwrap_or_default();
            let reported = field(v, "tool_use_id");
            // SendMessage reports the task of a sub-agent it resumes under its own call, while
            // the child still answers the call that started it, so the task stays with that
            // sub-agent.
            let agents = self.group("claude").agents;
            let holds = |id: &String| agents.iter().any(|a| &a.id == id);
            let id = reported
                .clone()
                .filter(|id| holds(id))
                .or_else(|| self.tasks.get(&task).filter(|id| holds(id)).cloned())
                .or_else(|| reported.clone())
                .or_else(|| self.tasks.get(&task).cloned());
            if let Some(id) = id {
                // A workflow is an orchestrator, not another child agent.
                let key = format!("claude:{id}");
                if v["task_type"] == "local_workflow"
                    || self
                        .tools
                        .iter()
                        .any(|t| t.id == key && t.name == "Workflow")
                {
                    self.tasks.insert(task, id);
                    return;
                }
                self.tasks.insert(task.clone(), id.clone());
                // CLI shell tasks use the same task lifecycle as delegated work.
                // They belong to the existing tool, never a sub-agent result: their
                // summary can contain raw stdout/stderr and must not cross the boundary.
                if let Some(mut tool) = self.existing(&key) {
                    let shell = tool.command_run || tool.operation.as_deref() == Some("monitor");
                    if v["subtype"] == "task_started" && shell {
                        // Claude Code says which file is whose once a command ran for some seconds,
                        // or at once for one in the background.
                        if let Some(session) = field(v, "session_id") {
                            let task = task.clone();
                            self.printing.push(Printing {
                                tool_id: key.clone(),
                                source: PrintsTo::Task { session, task },
                            });
                        }
                    }
                    // A sub-agent an earlier reply started, which this reply's SendMessage call
                    // resumed: its first line gives it a record here (`claude_resumed_child`).
                    if v["subtype"] == "task_started"
                        && v["task_type"] == "local_agent"
                        && tool.operation.as_deref() == Some("sendMessage")
                        && !task.is_empty()
                    {
                        self.claude_resume(task, &tool, v);
                        return;
                    }
                    // A shell or a Monitor whose task starts in the background, which only its
                    // task says for a sub-agent's call, whose lines carry no `tool_use_result`.
                    if v["subtype"] == "task_started"
                        && v["is_backgrounded"] == true
                        && !tool.background
                        && tool.status == "running"
                        && shell
                    {
                        tool.background = true;
                        self.publish(tool, out);
                        return;
                    }
                    if v["subtype"] == "task_notification" {
                        tool.status = status(v["status"].as_str().unwrap_or_default()).into();
                        tool.elapsed_ms = None;
                        // What one in the background printed lies in a file until it has ended.
                        if let Some(whole) = Whole::of(v).filter(|_| shell && tool.background) {
                            let output = tool.printed(whole);
                            self.capture(&mut tool, output);
                        }
                        self.publish(tool, out);
                    }
                    return;
                }
                // Unknown task types cannot establish a child-agent identity.
                if !self.group("claude").agents.iter().any(|a| a.id == id)
                    && v["task_type"] != "local_agent"
                {
                    return;
                }
                let mut group = self.group("claude");
                let existed = group.agents.iter().any(|a| a.id == id);
                if let Some(agent) = Self::agent(&mut group, &id) {
                    if v["subtype"] == "task_started" {
                        // Progress describes what the child does now ("Reading beta.txt"), never
                        // what it is, and an older CLI resumed a child under that description:
                        // only a start names a child its own call left unnamed.
                        if unnamed(&agent.name) {
                            if let Some(name) = field(v, "description") {
                                agent.name = name;
                            }
                        }
                        // A child that had finished starts again when a call such as
                        // SendMessage resumes it.
                        if existed {
                            agent.status = "running".into();
                        }
                    }
                    if v["subtype"] == "task_notification" {
                        agent.status = status(v["status"].as_str().unwrap_or_default()).into();
                        if let Some(result) = field(v, "summary") {
                            agent.result = Some(result);
                        }
                    }
                }
                self.publish_group(group, out);
            }
        }
    }
}
/// Whether a sub-agent still has the placeholder name `ToolDecoder::agent` gave it.
fn unnamed(name: &str) -> bool {
    name.strip_prefix("Sub-agent ")
        .is_some_and(|n| n.parse::<usize>().is_ok())
}
/// A short description of the git operation Claude Code reports for a shell call.
fn git_operation(value: &Value) -> Option<String> {
    if let Some(push) = value.get("push") {
        return Some(match field(push, "branch") {
            Some(branch) => format!("Pushed {branch}"),
            None => "Pushed".into(),
        });
    }
    if let Some(commit) = value.get("commit") {
        let sha: String = field(commit, "sha")?.chars().take(7).collect();
        return Some(match field(commit, "branch") {
            Some(branch) => format!("Committed {sha} on {branch}"),
            None => format!("Committed {sha}"),
        });
    }
    let branch = value.get("branch")?;
    let name = field(branch, "ref")?;
    let action = field(branch, "action").unwrap_or_else(|| "Changed".into());
    let mut action = action.chars();
    let first = action.next()?.to_uppercase().collect::<String>();
    Some(format!("{first}{} branch {name}", action.as_str()))
}
fn is_skill_path(path: &str) -> bool {
    path.replace('\\', "/")
        .rsplit('/')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("SKILL.md"))
}
fn skill_read_path(command: &str) -> Option<String> {
    read_path(command, true)
}
fn direct_read_path(command: &str) -> Option<String> {
    read_path(command, false)
}
fn read_path(command: &str, skill_only: bool) -> Option<String> {
    // CLI hooks can prepend a command before the file read. Inspect real statement
    // boundaries, ignoring quoted mentions and never evaluating shell expressions.
    let command = command.trim();
    let executable = if command.starts_with(['\'', '"']) {
        command[1..].split(command.chars().next()?).next()?
    } else {
        command.split_whitespace().next()?
    };
    let shell = executable.rsplit(['/', '\\']).next()?.to_lowercase();
    let mut script = command.to_string();
    if matches!(
        shell.as_str(),
        "pwsh.exe" | "powershell.exe" | "pwsh" | "powershell" | "bash" | "sh" | "zsh"
    ) {
        for flag in [" -command ", " -lc ", " -c "] {
            if let Some(index) = command.to_lowercase().find(flag) {
                script = command[index + flag.len()..].trim().to_string();
                if (script.starts_with('"') && script.ends_with('"'))
                    || (script.starts_with('\'') && script.ends_with('\''))
                {
                    script = script[1..script.len() - 1].replace("\\\"", "\"");
                }
                break;
            }
        }
    }
    let mut start = 0;
    let mut quote = None;
    let mut escaped = false;
    let mut statements = vec![];
    for (index, c) in script.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '`' || (c == '\\' && quote == Some('"')) {
            escaped = true;
            continue;
        }
        if let Some(delimiter) = quote {
            if c == delimiter {
                quote = None;
            }
        } else if matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if matches!(c, '\n' | ';' | '|') {
            statements.push(&script[start..index]);
            start = index + c.len_utf8();
        }
    }
    statements.push(&script[start..]);
    for statement in statements {
        let statement = statement.trim();
        for marker in ["get-content ", "cat "] {
            if !statement.to_lowercase().starts_with(marker) {
                continue;
            }
            let mut value = statement[marker.len()..].trim_start();
            while let Some(flag) = ["-literalpath ", "-path ", "-raw ", "-- "]
                .iter()
                .find(|flag| value.to_lowercase().starts_with(**flag))
            {
                value = value[flag.len()..].trim_start();
            }
            let path = if value.starts_with(['\'', '"']) {
                let quote = value.chars().next()?;
                value[1..].split(quote).next()?
            } else {
                value.split([' ', '\n', '\r', ';', '|', '\'', '"']).next()?
            };
            if !path.is_empty()
                && !path.starts_with('-')
                && !path.contains(['$', '`'])
                && (!skill_only || is_skill_path(path))
            {
                return Some(clean(path));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn coordinating_the_computer_reads_as_what_each_call_does() {
        let mut d = ToolDecoder::default();
        for (id, name, input) in [
            (
                "reserve",
                "mcp__agent_studio__pc_reserve",
                json!({"purpose":"Benchmark of chunk meshing"}),
            ),
            (
                "ask",
                "mcp__agent_studio__chat_message",
                json!({"chat":"Level art","message":"Close the editor when you can.","hand_over":true}),
            ),
            (
                "stop",
                "mcp__agent_studio__pc_stop",
                json!({"chat":"Server","programs":[42]}),
            ),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}));
        }
        assert_eq!(d.tools[0].name, "Reserve the computer");
        assert_eq!(d.tools[0].detail(), Some("Benchmark of chunk meshing"));
        assert_eq!(d.tools[1].name, "Message a chat");
        assert_eq!(d.tools[1].operation.as_deref(), Some("sendMessage"));
        assert_eq!(d.tools[1].detail(), Some("Level art"));
        assert!(d.tools[1]
            .facts
            .iter()
            .any(|f| f.label == "Message" && f.value == "Close the editor when you can."));
        assert!(d.tools[1].facts.iter().any(|f| f.label == "Asks"));
        assert_eq!(d.tools[2].name, "Stop a chat's programs");
        assert_eq!(d.tools[2].detail(), Some("Server"));
        // A message the reply read is a record of its own.
        let read = ToolActivity::received_message(
            "studio-message:ui:1",
            "the chat \"Chunk benchmark\" (id 3f2a91c0)",
            "Close the editor when you can.",
            true,
        );
        assert_eq!(read.status, "complete");
        assert_eq!(read.operation.as_deref(), Some("receivedMessage"));
        assert_eq!(read.wait(), None);
        assert!(read
            .facts
            .iter()
            .any(|f| f.label == "Message" && f.value == "Close the editor when you can."));
    }
    #[test]
    fn starting_a_chat_names_it_and_waiting_for_it_waits_on_its_agents() {
        let mut d = ToolDecoder::default();
        for (id, name, input) in [
            (
                "start",
                "mcp__agent_studio__chat_start",
                json!({"title":"Review of the diff","message":"Read src/app.ts.","provider":"codex","reasoning":"high"}),
            ),
            (
                "wait",
                "mcp__agent_studio__chat_wait",
                json!({"chats":["c1","c2"]}),
            ),
            ("list", "mcp__agent_studio__chat_read", json!({})),
            ("read", "mcp__agent_studio__chat_read", json!({"chat":"c1"})),
            ("stop", "mcp__agent_studio__chat_stop", json!({"chat":"c1"})),
            ("accounts", "mcp__agent_studio__chat_accounts", json!({})),
            (
                "find",
                "mcp__agent_studio__chat_read",
                json!({"list":"history","search":"login"}),
            ),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}));
        }
        let names: Vec<&str> = d.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Start a chat",
                "Wait for chats",
                "List started chats",
                "Read a chat",
                "Stop a chat",
                "List accounts and models",
                "List chats"
            ]
        );
        let found = d.tools[6].facts.iter().map(|f| (&*f.label, &*f.value));
        assert_eq!(
            found.collect::<Vec<_>>(),
            [("Text", "login"), ("List", "History")]
        );
        assert_eq!(d.tools[0].detail(), Some("Review of the diff"));
        for (label, value) in [
            ("Task", "Read src/app.ts."),
            ("Provider", "codex"),
            ("Reasoning", "high"),
        ] {
            assert!(
                d.tools[0]
                    .facts
                    .iter()
                    .any(|f| f.label == label && f.value == value),
                "{label}"
            );
        }
        // Its time is that of the agents it waits for.
        assert_eq!(d.tools[1].operation.as_deref(), Some("chatWait"));
        assert_eq!(d.tools[1].wait(), Some(Wait::Agents));
        assert!(d.tools[1]
            .facts
            .iter()
            .any(|f| f.label == "Chats" && f.value == "c1\nc2"));
        assert_eq!(d.tools[3].wait(), Some(Wait::Tool));
        // A Codex chat's call reads the same.
        let mut codex = ToolDecoder::default();
        let started = codex.codex_server(&json!({"method":"item/started","params":{"threadId":"root","turnId":"turn","item":{"type":"dynamicToolCall","id":"call","tool":"chat_start","arguments":{"title":"Review of the diff","message":"Read it."},"status":"inProgress"}}}), "root");
        assert_eq!(started[0].name, "Start a chat");
        assert_eq!(started[0].detail(), Some("Review of the diff"));
    }
    #[test]
    fn a_read_of_the_time_report_says_what_it_reads_and_keeps_its_answer() {
        let mut d = ToolDecoder::default();
        for (id, input) in [
            ("own", json!({})),
            ("one", json!({"chat":"Fix the login","reply":-2})),
            ("list", json!({"find":""})),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"mcp__agent_studio__time_report","input":input}]}}));
        }
        let names: Vec<&str> = d.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Read the time report",
                "Read the time report",
                "List chats with their time"
            ]
        );
        for tool in &d.tools {
            assert_eq!(tool.operation.as_deref(), Some("timeReport"));
            assert_eq!(tool.wait(), Some(Wait::Tool));
        }
        let facts: Vec<(&str, &str)> = d.tools[1]
            .facts
            .iter()
            .map(|f| (f.label.as_str(), f.value.as_str()))
            .collect();
        assert_eq!(facts, [("Chat", "Fix the login"), ("Reply", "-2")]);
        // The report stays with the call, for its reader to open.
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"own","content":[{"type":"text","text":"# Time report: Fix the login"}]}]}}));
        assert_eq!(d.tools[0].status, "complete");
        assert_eq!(d.take_outputs()[0].stdout, "# Time report: Fix the login");
        // A Codex chat's call reads the same.
        let mut codex = ToolDecoder::default();
        let read = codex.codex_server(&json!({"method":"item/started","params":{"threadId":"root","turnId":"turn","item":{"type":"dynamicToolCall","id":"call","tool":"time_report","arguments":{"reply":3},"status":"inProgress"}}}), "root");
        assert_eq!(read[0].name, "Read the time report");
        assert_eq!(read[0].operation.as_deref(), Some("timeReport"));
        assert!(read[0]
            .facts
            .iter()
            .any(|f| f.label == "Reply" && f.value == "3"));
    }
    #[test]
    fn a_wait_for_a_workflow_run_reads_as_one_and_waits_on_its_agents() {
        let run = "3ed997f3-ff48-426c-9f80-dfc889a51b11";
        let mut d = ToolDecoder::default();
        for (id, name, input) in [
            (
                "run",
                "mcp__agent_studio__workflow_run",
                json!({"id":"9719a691-0f5d-4244-8d89-de5f9780e75f"}),
            ),
            (
                "check",
                "mcp__agent_studio__workflow_status",
                json!({ "id": run }),
            ),
            (
                "wait",
                "mcp__agent_studio__workflow_status",
                json!({"id": run, "wait": true}),
            ),
            (
                "save",
                "mcp__agent_studio__workflow_save",
                json!({"name":"Quarter logs","nodes":[],"edges":[]}),
            ),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}));
        }
        let names: Vec<_> = d.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Run a workflow",
                "Check a workflow run",
                "Wait for a workflow run",
                "Save a workflow"
            ]
        );
        let wait = &d.tools[2];
        assert_eq!(wait.operation.as_deref(), Some("workflowWait"));
        assert!(wait
            .facts
            .iter()
            .any(|f| f.label == "Run" && f.value == run));
        // The reply's time goes to the run's agents while it waits, never to a tool.
        assert_eq!(wait.wait(), Some(Wait::Agents));
        assert_eq!(d.tools[1].wait(), Some(Wait::Tool));
        assert_eq!(d.tools[3].detail(), Some("Quarter logs"));
        // The run's report the wait returns is kept, as other calls' results are.
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"wait","content":"{\"status\":\"completed\"}"}]}}));
        assert!(d.tools[2].output.is_some());
        assert_eq!(d.tools[2].wait(), None);
        // Codex reports the same calls by their bare names.
        let mut codex = ToolDecoder::default();
        let started = codex.codex_server(&json!({"method":"item/started","params":{"threadId":"root","turnId":"turn","item":{"type":"dynamicToolCall","id":"call","tool":"workflow_status","arguments":{"id":run,"wait":true},"status":"inProgress"}}}), "root");
        assert_eq!(started[0].name, "Wait for a workflow run");
        assert_eq!(started[0].wait(), Some(Wait::Agents));
    }
    #[test]
    fn a_workflow_paused_resumed_or_stopped_reads_as_what_was_done() {
        let run = "3ed997f3-ff48-426c-9f80-dfc889a51b11";
        let mut d = ToolDecoder::default();
        for (id, action) in [("pause", "pause"), ("resume", "resume"), ("stop", "stop")] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"mcp__agent_studio__workflow_control","input":{"id":run,"action":action}}]}}));
        }
        let names: Vec<_> = d.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(
            names,
            ["Pause a workflow", "Resume a workflow", "Stop a workflow"]
        );
        assert!(d
            .tools
            .iter()
            .all(|t| t.operation.as_deref() == Some("workflow")
                && t.facts
                    .iter()
                    .any(|f| f.label == "Workflow" && f.value == run)));
        // Codex reports the same call by its bare name.
        let mut codex = ToolDecoder::default();
        let started = codex.codex_server(&json!({"method":"item/started","params":{"threadId":"root","turnId":"turn","item":{"type":"dynamicToolCall","id":"call","tool":"workflow_control","arguments":{"id":run,"action":"stop"},"status":"inProgress"}}}), "root");
        assert_eq!(started[0].name, "Stop a workflow");
    }
    #[test]
    fn a_release_shows_whether_its_measurement_ran_beside_other_work() {
        let mut d = ToolDecoder::default();
        for (id, input) in [
            ("clean", json!({})),
            ("beside", json!({})),
            ("landing", json!({"landing":true})),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"mcp__agent_studio__pc_release","input":input}]}}));
        }
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"turn","name":"mcp__agent_studio__pc_reserve","input":{"purpose":"Mirror sources","name":"D:\\shared"}}]}}));
        let report = |measurement: &str| {
            format!("Released the computer (reserved for: Frame timing).\nThe window opened 0.0s after the reservation and stayed open 30.0s.\nMeasurement: {measurement}")
        };
        for (id, text) in [
            ("clean", report("clean, no other heavy work ran while the window was open.")),
            ("beside", report("ran beside other heavy work, so its numbers may be off: another chat ran `npm test` for 4.0s; programs of yours (chrome.exe) at 38% of the CPU, 38% at most, for 4.0s. Tell the user, and offer to measure again.")),
            ("landing", "Released the landing of github.com/a/b (Push): this chat held it 1m 0s. Nobody waits for it.".into()),
        ] {
            d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":text}]}}));
        }
        let fact = |index: usize, label: &str| {
            d.tools[index]
                .facts
                .iter()
                .find(|f| f.label == label)
                .map(|f| f.value.clone())
        };
        assert_eq!(fact(0, "Measurement").as_deref(), Some("Clean"));
        assert_eq!(fact(0, "Ran beside"), None);
        assert_eq!(
            fact(1, "Measurement").as_deref(),
            Some("Ran beside other heavy work")
        );
        assert_eq!(
            fact(1, "Ran beside").as_deref(),
            Some("another chat ran `npm test` for 4.0s\nprograms of yours (chrome.exe) at 38% of the CPU, 38% at most, for 4.0s")
        );
        assert_eq!(d.tools[2].name, "Release the landing turn");
        assert_eq!(fact(2, "Measurement"), None);
        assert_eq!(d.tools[3].name, "Take a turn");
        assert_eq!(fact(3, "Name").as_deref(), Some("D:\\shared"));
        assert_eq!(d.tools[3].detail(), Some("Mirror sources"));
    }
    #[test]
    fn tool_details_keep_targets_patterns_and_results_without_file_bodies() {
        let mut d = ToolDecoder::default();
        for (id, name, input) in [
            (
                "read",
                "Read",
                json!({"file_path":"/fixture/README.md","offset":12,"limit":8}),
            ),
            (
                "glob",
                "Glob",
                json!({"path":"/fixture/src","pattern":"**/*.svelte"}),
            ),
            (
                "grep",
                "Grep",
                json!({"path":"/fixture/src","pattern":"applyRunEvent","glob":"*.ts"}),
            ),
            ("find", "ToolSearch", json!({"query":"select:WebSearch"})),
            (
                "cmd",
                "Bash",
                json!({"description":"Run unit tests","command":"npm test -- --run"}),
            ),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}));
        }
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"read","content":"    12\tPRIVATE_BODY"}]},"tool_use_result":{"type":"text","file":{"numLines":8,"startLine":12,"totalLines":50,"content":"PRIVATE_BODY"}}}));
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"glob"}]},"tool_use_result":{"numFiles":2,"filenames":["/fixture/src/App.svelte","/fixture/src/Menu.svelte"]}}));
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"find","content":[{"type":"tool_reference","tool_name":"WebSearch"},{"type":"text","text":"PRIVATE_SCHEMA"}]}]}}));
        // File bodies and results stay out of the synced record, in the captured queue.
        let outputs = d.take_outputs();
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].tool_id, "claude:read");
        assert_eq!(outputs[0].stdout, "PRIVATE_BODY");
        assert_eq!(outputs[0].start_line, Some(12));
        assert_eq!(
            outputs[1].stdout,
            "/fixture/src/App.svelte\n/fixture/src/Menu.svelte"
        );
        assert_eq!(d.tools[0].output.as_ref().map(|o| o.lines), Some(1));
        assert!(d.tools[3].output.is_none());
        assert_eq!(d.tools[0].path.as_deref(), Some("/fixture/README.md"));
        assert!(d.tools[0]
            .facts
            .iter()
            .any(|f| f.label == "Lines read" && f.value == "8"));
        assert_eq!(d.tools[1].query.as_deref(), Some("**/*.svelte"));
        assert!(d.tools[1]
            .facts
            .iter()
            .any(|f| f.label == "Files found" && f.value == "2"));
        assert_eq!(d.tools[3].query.as_deref(), Some("select:WebSearch"));
        assert!(d.tools[3].facts.iter().any(|f| f.value == "WebSearch"));
        assert!(d.tools[4].command_run);
        assert_eq!(d.tools[4].detail.as_deref(), Some("Run unit tests"));
        assert_eq!(d.tools[4].command.as_deref(), Some("npm test -- --run"));
        assert_eq!(d.tools[4].shell, Some("bash"));
        assert!(!serde_json::to_string(&d.tools)
            .unwrap()
            .contains("PRIVATE_"));
        let codex = d.codex_server(&json!({"method":"item/completed","params":{"threadId":"root","item":{"id":"read","type":"commandExecution","command":"Get-Content -Raw -LiteralPath '/fixture/README.md'","cwd":"/fixture","exitCode":0,"status":"completed","aggregatedOutput":"PRIVATE_BODY\r\n"}}}), "root");
        assert_eq!(codex[0].path.as_deref(), Some("/fixture/README.md"));
        assert!(codex[0].command_run);
        assert_eq!(codex[0].output.as_ref().unwrap().exit_code, Some(0));
        assert!(!serde_json::to_string(&codex).unwrap().contains("PRIVATE_"));
        // Kept exactly as sent; the store cleans line endings when showing it.
        assert_eq!(d.take_outputs()[0].stdout, "PRIVATE_BODY\r\n");
    }
    #[test]
    fn claude_partial_inputs_require_real_results_and_keep_repeated_calls_separate() {
        let mut d = ToolDecoder::default();
        let start = json!({"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"s1","name":"Skill","input":{}}}});
        let first = d.decode("claude", &start);
        assert_eq!(first[0].status, "running");
        d.decode("claude", &json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"skill\":\"fixture\",\"args\":\"--fixture-arguments\"}"}}}));
        let ready = d.decode(
            "claude",
            &json!({"type":"stream_event","event":{"type":"content_block_stop","index":0}}),
        );
        assert_eq!(ready[0].name, "Skill: fixture");
        assert_eq!(ready[0].status, "running");
        assert!(ready[0].revision > first[0].revision);
        assert!(ready[0]
            .facts
            .iter()
            .any(|f| f.label == "Arguments" && f.value == "--fixture-arguments"));
        let result = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"s1","content":"PRIVATE_SKILL_BODY"}]}}));
        assert_eq!(result[0].status, "complete");
        // A skill's launch message is neither shown nor kept.
        assert!(!serde_json::to_string(&d.tools)
            .unwrap()
            .contains("PRIVATE_SKILL_BODY"));
        assert!(d.take_outputs().is_empty());
        assert!(d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"s1","name":"Skill","input":{"skill":"fixture"}}]}})).is_empty());
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"s2","name":"Skill","input":{"skill":"fixture"}}]}}));
        assert_eq!(d.tools.len(), 2);
    }
    #[test]
    fn search_keeps_queries_safe_sources_and_errors_without_raw_payloads() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"search","name":"WebSearch","input":{"query":"example domains"}}]}}));
        let events = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"search","content":"RAW_SEARCH_TEXT"}]},"tool_use_result":{"results":[{"title":"IANA","url":"https://www.iana.org/domains/example"},{"title":"bad","url":"javascript:alert(1)"},{"title":"credential","url":"https://user:secret@example.com"}],"private":"NEVER_RETURN"}}));
        assert_eq!(events[0].query.as_deref(), Some("example domains"));
        assert_eq!(events[0].sources.len(), 1);
        let serialized = serde_json::to_string(&events).unwrap();
        assert!(!serialized.contains("RAW_SEARCH_TEXT"));
        assert!(!serialized.contains("NEVER_RETURN"));
        let failed = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"search","is_error":true,"content":"PRIVATE_ERROR"}]}}));
        assert_eq!(failed[0].status, "error");
        assert!(!serde_json::to_string(&failed)
            .unwrap()
            .contains("PRIVATE_ERROR"));
        let codex = d.decode("codex", &json!({"type":"item.completed","item":{"id":"web","type":"web_search","query":"IANA","action":{"type":"search","query":"IANA"}}}));
        assert_eq!(codex[0].status, "complete");
        assert!(codex[0].sources.is_empty());
    }
    #[test]
    fn codex_delegation_tracks_individual_agents_and_terminal_results() {
        let mut d = ToolDecoder::default();
        for (id, task) in [("one", "Inspect A"), ("two", "Inspect B")] {
            d.decode("codex", &json!({"type":"item.completed","item":{"id":id,"type":"collab_tool_call","tool":"spawn_agent","sender_thread_id":"main","receiver_thread_ids":[id],"prompt":task,"status":"completed","agents_states":{id:{"status":"running","message":null}}}}));
        }
        let events = d.decode("codex", &json!({"type":"item.completed","item":{"id":"wait","type":"collab_tool_call","tool":"wait","receiver_thread_ids":["one","two"],"status":"completed","agents_states":{"one":{"status":"completed","message":"A checked"},"two":{"status":"errored","message":"B unavailable"}}}}));
        assert_eq!(events.len(), 1);
        let group = &events[0];
        assert_eq!(group.agents.len(), 2);
        assert_eq!(group.agents[0].task.as_deref(), Some("Inspect A"));
        assert_eq!(group.agents[0].result.as_deref(), Some("A checked"));
        assert_eq!(group.agents[1].status, "error");
        assert_eq!(group.status, "error");
        // Agents known by their states alone come in the order of their ids, whatever Codex's.
        let mut d = ToolDecoder::default();
        let events = d.decode("codex", &serde_json::from_str(r#"{"type":"item.completed","item":{"id":"wait","type":"collab_tool_call","tool":"wait","receiver_thread_ids":[],"status":"completed","agents_states":{"b":{"status":"completed","message":"B"},"a":{"status":"completed","message":"A"}}}}"#).unwrap());
        let results = events[0].agents.iter().map(|agent| agent.result.as_deref());
        assert_eq!(results.collect::<Vec<_>>(), [Some("A"), Some("B")]);
    }
    #[test]
    fn claude_child_tools_background_tasks_and_notifications_keep_identity() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"agent1","name":"Agent","input":{"description":"Fixture reader","prompt":"Read fixture"}}]}}));
        let child = d.decode("claude", &json!({"type":"assistant","parent_tool_use_id":"agent1","message":{"content":[{"type":"tool_use","id":"read1","name":"Read","input":{"file_path":"private.txt"}}]}}));
        assert_eq!(child[0].parent_id.as_deref(), Some("agent1"));
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"agent1","content":"Started"}]},"tool_use_result":{"isAsync":true}}));
        assert_eq!(d.group("claude").agents[0].status, "running");
        assert!(d.group("claude").agents[0].background);
        d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"task1","tool_use_id":"agent1","description":"Fixture reader"}));
        // Progress describes the child's current step; its name stays what it was started as.
        d.decode("claude", &json!({"type":"system","subtype":"task_progress","task_id":"task1","tool_use_id":"agent1","description":"Reading private.txt","last_tool_name":"Read"}));
        assert_eq!(d.group("claude").agents[0].name, "Fixture reader");
        let done = d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"task1","status":"completed","summary":"Fixture verified","output_file":"DO_NOT_OPEN"}));
        assert_eq!(done[0].agents[0].name, "Fixture reader");
        assert_eq!(done[0].agents[0].status, "complete");
        assert!(done[0].agents[0].background);
        assert_eq!(
            done[0].agents[0].result.as_deref(),
            Some("Fixture verified")
        );
        assert!(!serde_json::to_string(&done)
            .unwrap()
            .contains("DO_NOT_OPEN"));
        let wait = d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"wait1","name":"mcp__agent_studio__await_background_tasks","input":{"task_ids":["task2","task3"]}}]}}));
        assert_eq!(wait[0].name, "Wait for background tasks");
        assert_eq!(wait[0].facts[0].value, "task2, task3");
    }
    #[test]
    fn a_resumed_sub_agent_keeps_its_entry_and_name_and_runs_again() {
        // As Claude Code 2.1.284 reports it, the resumed task keeps its id but starts and ends
        // under the SendMessage call, while the child answers the Agent call. An older CLI
        // started it under the Agent call with the child's current step as its description.
        // `false` is a SendMessage call the reply did not record, as past the old 200-call
        // limit, which used to add a second sub-agent.
        for (resumer, record_message) in [("resume", true), ("resume", false), ("launch", false)] {
            let mut d = ToolDecoder::default();
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"launch","name":"Agent","input":{"description":"Builder","prompt":"Build it","run_in_background":true}}]}}));
            d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"launch","task_type":"local_agent","description":"Builder"}));
            d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"launch","content":"Launched"}]},"tool_use_result":{"isAsync":true,"status":"async_launched","agentId":"a1"}}));
            d.decode("claude", &json!({"type":"system","subtype":"task_progress","task_id":"a1","tool_use_id":"launch","description":"Running Stop my Blender instance","last_tool_name":"Bash"}));
            d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"a1","tool_use_id":"launch","status":"completed","summary":"First pass"}));
            assert_eq!(d.group("claude").agents[0].status, "complete");
            if record_message {
                d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"resume","name":"SendMessage","input":{"to":"a1","message":"Second pass","summary":"Resume the builder","type":"message"}}]}}));
            }
            d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":resumer,"task_type":"local_agent","description":"Running Stop my Blender instance"}));
            if record_message {
                d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"resume","content":"Resuming agent a1"}]},"tool_use_result":{"success":true,"resumedAgentId":"a1"}}));
            }
            let group = d.group("claude");
            assert_eq!(group.agents.len(), 1);
            assert_eq!(group.agents[0].name, "Builder");
            assert_eq!(group.agents[0].status, "running");
            assert!(group.agents[0].background);
            d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"a1","tool_use_id":resumer,"status":"completed","summary":"Second pass done"}));
            let group = d.group("claude");
            assert_eq!(group.agents.len(), 1);
            assert_eq!(group.agents[0].status, "complete");
            assert_eq!(group.agents[0].result.as_deref(), Some("Second pass done"));
            if record_message {
                let message = d.existing("claude:resume").unwrap();
                assert_eq!(message.name, "Message agent");
                assert_eq!(message.status, "complete");
            }
        }
    }
    #[test]
    fn commands_say_where_they_print_while_they_run() {
        let line = |d: &mut ToolDecoder, value: Value| d.decode("claude", &value);
        let call = |id: &str, name: &str, parent: Value| {
            json!({"type":"assistant","parent_tool_use_id":parent,"message":{"content":[
                {"type":"tool_use","id":id,"name":name,"input":{"command":"npm test"}}]}})
        };
        let started = |id: &str, task: &str, more: Value| {
            let mut value = json!({"type":"system","subtype":"task_started","session_id":"s1",
                "task_id":task,"tool_use_id":id,"task_type":"local_bash"});
            let own = value.as_object_mut().unwrap();
            own.extend(more.as_object().unwrap().clone());
            value
        };
        let own = |id: &str, task: &str| Printing {
            tool_id: format!("claude:{id}"),
            source: PrintsTo::Task {
                session: "s1".into(),
                task: task.into(),
            },
        };
        let mut d = ToolDecoder::default();
        for (id, name) in [
            ("front", "Bash"),
            ("shell", "PowerShell"),
            ("watch", "Monitor"),
        ] {
            line(&mut d, call(id, name, Value::Null));
            assert!(
                d.take_printing().is_empty(),
                "not before its task is told of"
            );
            let events = line(&mut d, started(id, &format!("b-{id}"), json!({})));
            assert!(events.is_empty(), "its record stays as it was");
            assert_eq!(d.take_printing(), [own(id, &format!("b-{id}"))]);
        }
        // One in the background, and one of a sub-agent.
        line(&mut d, call("server", "Bash", Value::Null));
        line(
            &mut d,
            started("server", "b2", json!({"is_backgrounded":true})),
        );
        assert_eq!(d.take_printing(), [own("server", "b2")]);
        line(
            &mut d,
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"agent","name":"Agent","input":{"description":"Look"}}]}}),
        );
        line(
            &mut d,
            started("agent", "a1", json!({"task_type":"local_agent"})),
        );
        line(&mut d, call("child", "Bash", json!("agent")));
        line(
            &mut d,
            started("child", "b3", json!({"owned_by_subagent":true})),
        );
        assert_eq!(d.take_printing(), [own("child", "b3")]);
    }

    #[test]
    fn what_a_command_printed_is_whole_once_it_ended() {
        let note = |path: &str, lines: u64, bytes: u64| json!({"path":path,"lines":lines,"bytes":bytes,"exitCode":0});
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"long","name":"Bash","input":{"command":"npm test"}}]}}));
        // Claude Code hands over its beginning alone, and names the file with the rest.
        let result = json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"long","content":"one"}]},
            "tool_use_result":{"stdout":"one","stderr":"","persistedOutputPath":"C:\\kept.txt"},
            "studio_output":note("C:\\kept.txt", 9000, 270_000)});
        let done = d.decode("claude", &result).remove(0);
        let summary = done.output.unwrap();
        assert_eq!((summary.lines, summary.bytes), (9000, 270_000));
        assert_eq!(summary.exit_code, Some(0));
        let output = d.take_outputs().remove(0);
        assert_eq!(output.stdout, "one", "what there is where the file is gone");
        assert_eq!(output.file.unwrap().path.to_string_lossy(), "C:\\kept.txt");
        // One in the background has its output once it ended, in place of what its launch said.
        let launch = d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"back","name":"Bash","input":{"command":"npm run e2e"}}]}}));
        assert_eq!(launch[0].status, "running");
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"back","content":"Command running in background with ID: b1"}]},"tool_use_result":{"backgroundTaskId":"b1"}}));
        d.take_outputs();
        let notice = |note: Value| json!({"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"back","status":"completed","output_file":"C:\\b1.output","studio_output":note});
        let ended = d
            .decode("claude", &notice(note("C:\\b1.output", 12, 400)))
            .remove(0);
        assert_eq!(
            (ended.status.as_str(), ended.background),
            ("complete", true)
        );
        assert_eq!(ended.output.unwrap().lines, 12);
        assert_eq!(d.take_outputs().remove(0).tool_id, "claude:back");
        // What names a file for anything else is no output of a command.
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"read","name":"Read","input":{"file_path":"a.txt"}}]}}));
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"read","content":"text"}]},"studio_output":note("C:\\kept.txt", 9, 9)}));
        assert_eq!(d.take_outputs().remove(0).file, None);
    }

    #[test]
    fn codex_output_is_read_as_it_comes_and_kept_whole() {
        let mut d = ToolDecoder::default();
        let item = |method: &str, more: Value| {
            let mut item = json!({"type":"commandExecution","id":"c1","command":"npm test"});
            item.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            json!({"method":method,"params":{"threadId":"root","turnId":"t","item":item}})
        };
        let sends = |text: &str| {
            json!({"method":"item/commandExecution/outputDelta","params":{"threadId":"root",
                "turnId":"t","itemId":"c1","delta":text}})
        };
        let begins = item("item/started", json!({"status":"inProgress"}));
        d.codex_server(&begins, "root");
        let printing = d.take_printing();
        assert_eq!(printing[0].tool_id, "codex:root:c1");
        let PrintsTo::Sent(sent) = printing[0].source.clone() else {
            panic!("Codex sends it");
        };
        assert_eq!(sent.size(), 0);
        let told = d.codex_server(&sends("PRIVATE one\n"), "root");
        assert!(!serde_json::to_string(&told).unwrap().contains("PRIVATE"));
        d.codex_server(&begins, "root");
        let rest: String = (0..200).map(|at| format!("PRIVATE line {at}\n")).collect();
        d.codex_server(&sends(&rest), "root");
        assert!(d.take_printing().is_empty(), "it is told of once");
        let whole = format!("PRIVATE one\n{rest}");
        assert_eq!(sent.size(), whole.len() as u64);
        // Codex hands a long one over without its middle.
        let cut = format!("{}{}", &whole[..1200], &whole[whole.len() - 1200..]);
        let done = item(
            "item/completed",
            json!({"status":"completed","exitCode":0,"aggregatedOutput":cut}),
        );
        let ended = d.codex_server(&done, "root").remove(0);
        assert_eq!(ended.output.unwrap().lines, 201);
        assert_eq!(d.take_outputs().remove(0).stdout, whole);
        assert!(d.codex_server(&done, "root").is_empty(), "told once more");
        assert!(d.take_outputs().is_empty());
        // A file it changes is no command.
        d.codex_server(&json!({"method":"item/started","params":{"threadId":"root","turnId":"t","item":{"type":"fileChange","id":"f","status":"inProgress"}}}), "root");
        d.codex_server(&json!({"method":"item/fileChange/outputDelta","params":{"threadId":"root","turnId":"t","itemId":"f","delta":"PRIVATE"}}), "root");
        assert!(d.take_printing().is_empty());
    }

    #[test]
    fn background_launches_follow_their_task_without_reviving_or_exposing_it() {
        let mut d = ToolDecoder::default();
        // A Monitor keeps its description and the command it watches.
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"watch","name":"Monitor","input":{"description":"Build failures","command":"tail -f build.log","timeout_ms":900000}}]}}));
        d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"watch","task_type":"local_bash","description":"Build failures"}));
        let started = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"watch","content":"Monitor started (task b1)"}]},"tool_use_result":{"taskId":"b1","timeoutMs":900000,"persistent":false}}));
        assert_eq!(started[0].name, "Monitor");
        assert_eq!(started[0].detail.as_deref(), Some("Build failures"));
        assert_eq!(started[0].command.as_deref(), Some("tail -f build.log"));
        assert_eq!(started[0].status, "running");
        assert!(started[0].background);
        let stopped = d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"b1","status":"stopped"}));
        assert_eq!(stopped[0].status, "cancelled");
        assert!(stopped[0].background);
        // A task that finished before its launch returned keeps the reported outcome.
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"fast","name":"Bash","input":{"description":"Quick check","run_in_background":true}}]}}));
        d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"b2","tool_use_id":"fast","task_type":"local_bash"}));
        d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"b2","status":"failed"}));
        let late = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"fast","content":"Command running in background"}]},"tool_use_result":{"backgroundTaskId":"b2"}}));
        assert_eq!(late[0].status, "error");
        assert!(late[0].background);
        assert!(d.tick().is_empty());
        // A failed launch, an ordinary result, and a Monitor without a task stay foreground.
        for (id, name, result) in [
            ("broken", "Bash", json!({"backgroundTaskId":"b3"})),
            ("plain", "Bash", json!({"stdout":"PRIVATE_OUTPUT"})),
            ("unwatched", "Monitor", json!({})),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":name,"input":{}}]}}));
            let error = id == "broken";
            let events = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"is_error":error,"content":"PRIVATE_OUTPUT"}]},"tool_use_result":result}));
            assert_eq!(events[0].status, if error { "error" } else { "complete" });
            assert!(!events[0].background);
            assert!(!serde_json::to_string(&events)
                .unwrap()
                .contains("background"));
        }
        // A synchronous or failed agent launch is not background work.
        for (id, error, result) in [
            ("sync", false, json!({"status":"completed"})),
            ("failed", true, json!({"isAsync":true})),
        ] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"Agent","input":{"description":id}}]}}));
            d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"is_error":error,"content":"Done"}]},"tool_use_result":result}));
        }
        let group = d.group("claude");
        assert_eq!(group.agents[0].status, "complete");
        assert_eq!(group.agents[1].status, "error");
        assert!(group.agents.iter().all(|agent| !agent.background));
    }
    #[test]
    fn a_sub_agents_background_launch_follows_its_task() {
        // Claude Code 2.1.339: a sub-agent's lines carry no `tool_use_result`, so only its task's
        // start says that its Monitor went on in the background. Such calls read as finished
        // foreground calls of 30 ms before.
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"agent","name":"Agent","input":{"description":"child probe","subagent_type":"general-purpose","prompt":"Watch"}}]}}));
        d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"agent","description":"child probe","is_backgrounded":false,"task_type":"local_agent"}));
        d.decode("claude", &json!({"type":"assistant","parent_tool_use_id":"agent","message":{"content":[{"type":"tool_use","id":"watch","name":"Monitor","input":{"command":"sleep 3; echo ok","description":"child watch","timeout_ms":20000}}]}}));
        assert!(d.decode("claude", &json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"child watch","parent_task_id":"a1"}]})).is_empty());
        let started = d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"b1","owned_by_subagent":true,"tool_use_id":"watch","description":"child watch","is_backgrounded":true,"parent_task_id":"a1","task_type":"local_bash"}));
        assert_eq!(started[0].id, "claude:watch");
        assert_eq!(
            (started[0].status.as_str(), started[0].background),
            ("running", true)
        );
        let launched = d.decode("claude", &json!({"type":"user","parent_tool_use_id":"agent","message":{"content":[{"type":"tool_result","tool_use_id":"watch","content":"Monitor started (task b1, expires in 20s unless the source ends first)"}]}}));
        assert_eq!(
            (launched[0].status.as_str(), launched[0].background),
            ("running", true)
        );
        let stopped = d.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"b1","owned_by_subagent":true,"tool_use_id":"watch","status":"stopped","summary":"child watch"}));
        assert_eq!(
            (stopped[0].status.as_str(), stopped[0].background),
            ("cancelled", true)
        );
        // A call whose task started in the foreground stays there.
        d.decode("claude", &json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"build","name":"Bash","input":{"command":"make","description":"Build"}}]}}));
        assert!(d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"b2","tool_use_id":"build","is_backgrounded":false,"task_type":"local_bash"})).is_empty());
        let built = d.decode("claude", &json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"build","content":"ok"}]},"tool_use_result":{"stdout":"ok"}}));
        assert_eq!(
            (built[0].status.as_str(), built[0].background),
            ("complete", false)
        );
        // A launch whose task started but whose call failed is not background work.
        d.decode("claude", &json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"refused","name":"Bash","input":{"command":"serve","run_in_background":true}}]}}));
        d.decode("claude", &json!({"type":"system","subtype":"task_started","task_id":"b3","tool_use_id":"refused","is_backgrounded":true,"task_type":"local_bash"}));
        let refused = d.decode("claude", &json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"refused","is_error":true,"content":"Refused"}]}}));
        assert_eq!(
            (refused[0].status.as_str(), refused[0].background),
            ("error", false)
        );
    }
    #[test]
    fn a_task_update_claude_code_refuses_has_failed() {
        let mut d = ToolDecoder::default();
        for (id, success, status) in [("a", true, "complete"), ("b", false, "error")] {
            d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"TaskUpdate","input":{"taskId":"7","status":"completed"}}]}}));
            // Claude Code 2.1.348 of a task that is not there: no `is_error`.
            let told = json!({"success":success,"taskId":"7","updatedFields":[]});
            let events = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,"content":"Told"}]},"tool_use_result":told}));
            assert_eq!(events[0].status, status);
        }
    }
    #[test]
    fn claude_agent_result_uses_content_without_harness_usage_or_continuation_instructions() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"agent1","name":"Agent","input":{"description":"Reader"}}]}}));
        let events = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"agent1","content":[{"type":"text","text":"Actual answer"},{"type":"text","text":"agentId: internal <usage>internal tool statistics</usage>"}]}]},"tool_use_result":{"status":"completed","content":[{"type":"text","text":"Actual answer"}],"agentId":"internal","totalTokens":1000}}));
        assert_eq!(events[0].agents[0].result.as_deref(), Some("Actual answer"));
        assert!(!events[0].agents[0]
            .result
            .as_ref()
            .unwrap()
            .contains("internal"));
        assert!(!serde_json::to_string(&events).unwrap().contains("<usage>"));
    }
    #[test]
    fn skill_read_detection_does_not_claim_echo_search_or_write_loaded_skills() {
        for command in [
            "Get-Content README.md; Get-Content .agents/skills/demo/SKILL.md",
            "Get-Content -LiteralPath 'C:\\skills\\demo\\SKILL.md'",
            "cat .agents/skills/demo/SKILL.md",
            "Get-Content -Raw -LiteralPath '.agents/skills/demo/SKILL.md'",
            "\"C:\\runtime\\pwsh.exe\" -Command \"node \\\"fixture-hook.cjs\\\" --record-cwd fixture\nGet-Content -Raw -LiteralPath '.agents\\skills\\demo\\SKILL.md'\"",
            "powershell.exe -Command \"Get-Content .agents/skills/demo/SKILL.md\"",
        ] {
            assert!(skill_read_path(command).is_some(), "{command}");
        }
        for command in [
            "echo 'cat .agents/skills/demo/SKILL.md'",
            "rg SKILL.md",
            "Set-Content SKILL.md 'content'",
            "Get-Content README.md",
            "echo cat SKILL.md",
            "echo 'example\nGet-Content SKILL.md'",
        ] {
            assert!(skill_read_path(command).is_none(), "{command}");
        }
    }
    #[test]
    fn a_command_is_called_a_read_only_where_all_it_does_is_look() {
        let mut d = ToolDecoder::default();
        let mut ran = |id: &str, command: &str, action: Value| {
            let item = json!({"id":id,"type":"commandExecution","command":command,"status":"inProgress","commandActions":[action]});
            let started = json!({"method":"item/started","params":{"threadId":"root","item":item}});
            d.codex_server(&started, "root").remove(0)
        };
        let read = json!({"type":"read","path":"/work/a.rs"});
        let tool = ran("1", "bash -lc 'sed -n 1,80p a.rs'", read.clone());
        assert_eq!(
            (tool.name.as_str(), tool.wait()),
            ("Read file", Some(Wait::Read))
        );
        assert_eq!(tool.path.as_deref(), Some("/work/a.rs"));
        // Codex names a file this one reads on its way too.
        let build = "pwsh.exe -Command 'node build.js; Get-Content out.log'";
        let tool = ran("2", build, json!({"type":"read","path":"/work/out.log"}));
        assert_eq!(
            (tool.name.as_str(), tool.wait()),
            ("Run command", Some(Wait::Command))
        );
        assert_eq!(
            (tool.operation.as_deref(), tool.path),
            (Some("command"), None)
        );
        let tool = ran(
            "3",
            "rg -n foo src",
            json!({"type":"search","query":"foo","path":"src"}),
        );
        assert_eq!(
            (tool.name.as_str(), tool.wait()),
            ("Search files", Some(Wait::Read))
        );
        // One nobody named the action of is told by its command alone.
        let tool = ran(
            "4",
            "git diff",
            json!({"type":"unknown","command":"git diff"}),
        );
        assert_eq!(
            (tool.name.as_str(), tool.wait()),
            ("Run command", Some(Wait::Read))
        );
    }
    #[test]
    fn app_server_reported_read_actions_identify_skill_files_without_parsing_shells() {
        let mut d = ToolDecoder::default();
        let events = d.codex_server(&json!({"method":"item/completed","params":{"threadId":"root","item":{"id":"read","type":"commandExecution","command":"a shell-specific read expression","status":"completed","commandActions":[{"type":"read","path":"/fixture/.agents/skills/test/SKILL.md","name":"SKILL.md"}],"aggregatedOutput":"PRIVATE_SKILL_BODY"}}}),"root");
        assert_eq!(events[0].category, "skill");
        assert_eq!(events[0].status, "complete");
        assert_eq!(
            events[0].path.as_deref(),
            Some("/fixture/.agents/skills/test/SKILL.md")
        );
        assert!(!serde_json::to_string(&events)
            .unwrap()
            .contains("PRIVATE_SKILL_BODY"));
    }
    #[test]
    fn claude_ai_artifact_calls_name_their_action_and_artifact() {
        let mut d = ToolDecoder::default();
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"publish","name":"Artifact","input":{"file_path":"C:\\Temp\\report\\test-page.html","icon":"chart","edits":[{"old_str":"PRIVATE_OLD","new_str":"PRIVATE_NEW"}]}}]}}));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"reply","name":"ArtifactComments","input":{"action":"reply","url":"https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax","thread_id":"t1","text":"Done"}}]}}));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"write","name":"ArtifactData","input":{"action":"write_db","db_op":"set","data":{"secret":"PRIVATE_DOCUMENT"}}}]}}));
        let publish = &d.tools[0];
        assert_eq!(publish.operation.as_deref(), Some("artifact:publish"));
        assert_eq!(publish.detail.as_deref(), Some("test-page.html"));
        // Its input is shown without the page text its edits and documents carry.
        let input = publish.input.as_deref().unwrap();
        assert!(input.contains("test-page.html") && !input.contains("PRIVATE_"));
        assert_eq!(d.tools[1].operation.as_deref(), Some("artifact:reply"));
        assert_eq!(
            d.tools[1].detail.as_deref(),
            Some("https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax")
        );
        assert_eq!(d.tools[2].operation.as_deref(), Some("artifact:write_db"));
        assert!(!d.tools[2].input.as_deref().unwrap().contains("PRIVATE_"));
        // The finished publish takes the artifact's title and link from its structured answer.
        let done = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"publish","content":"Published C:\\Temp\\report\\test-page.html at https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax (Version 1)"}]},"tool_use_result":{"url":"https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax","artifact_id":"61f14ff2-c402-429d-ad1b-42de9c796ca9","title":"Quarterly report","updated":false}}));
        assert_eq!(done[0].status, "complete");
        assert_eq!(done[0].detail.as_deref(), Some("Quarterly report"));
        assert!(done[0]
            .facts
            .iter()
            .any(|f| f.label == "Link"
                && f.value == "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax"));
        // Its result stays on this computer, as other calls' results do.
        assert_eq!(d.take_outputs()[0].tool_id, "claude:publish");
    }
    #[test]
    fn the_artifact_mcp_servers_calls_read_as_the_built_in_artifact_tools_do() {
        let mut d = ToolDecoder::default();
        let link = "https://claude.ai/artifact/D6UUK2MDNtEQ65Mn61b3ax";
        let id = "61f14ff2-c402-429d-ad1b-42de9c796ca9";
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"publish","name":"mcp__claude-artifacts__publish_version","input":{"title":"Quarterly report","icon":"chart","content":"<!DOCTYPE html><p>PRIVATE_PAGE</p>"}}]}}));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"edit","name":"mcp__claude-artifacts__edit_version","input":{"slug":id,"base_version":"1","edits":[{"old_text":"PRIVATE_OLD","new_text":"PRIVATE_NEW"}]}}]}}));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"write","name":"mcp__claude-artifacts__db_write","input":{"slug":id,"ops":[{"op":"set","path":"a/b","data":{"secret":"PRIVATE_DOCUMENT"}}]}}]}}));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"guide","name":"mcp__claude-artifacts__guide","input":{"topic":"pages"}}]}}));
        let publish = &d.tools[0];
        assert_eq!(publish.operation.as_deref(), Some("artifact:publish"));
        assert_eq!(publish.detail.as_deref(), Some("Quarterly report"));
        // Its input is shown without the page, the edits or the documents it sends.
        for tool in &d.tools[..3] {
            let input = tool.input.as_deref().unwrap();
            assert!(
                input.contains("slug") || input.contains("Quarterly"),
                "{input}"
            );
            assert!(!input.contains("PRIVATE_"), "{input}");
        }
        assert_eq!(d.tools[1].operation.as_deref(), Some("artifact:publish"));
        assert_eq!(d.tools[2].operation.as_deref(), Some("artifact:write_db"));
        // Each still names its server, whose calls reservations count; the server's guide is
        // no artifact call, only a connected tool's.
        assert_eq!(
            publish.connected(),
            Some(("claude-artifacts", "publish_version"))
        );
        assert_eq!(d.tools[3].operation, None);
        assert_eq!(d.tools[3].connected(), Some(("claude-artifacts", "guide")));
        // The finished publish takes the artifact's title and link from the JSON its text holds.
        let answer = json!({"slug":id,"title":"Quarterly report","url":link,"version":"2"});
        let text = json!([{"type":"text","text":answer.to_string()}]);
        let done = d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"edit","content":text}]},"tool_use_result":text}));
        assert_eq!(done[0].status, "complete");
        assert_eq!(done[0].detail.as_deref(), Some("Quarterly report"));
        assert!(done[0]
            .facts
            .iter()
            .any(|f| f.label == "Link" && f.value == link));
    }
    #[test]
    fn every_call_is_recorded_and_earlier_ones_keep_updating() {
        let mut d = ToolDecoder::default();
        for index in 0..1000 {
            d.decode("codex", &json!({"type":"item.started","item":{"id":index.to_string(),"type":"command_execution","status":"in_progress"}}));
        }
        let later = d.decode(
            "codex",
            &json!({"type":"item.started","item":{"id":"later","type":"command_execution"}}),
        );
        assert_eq!(later.len(), 1);
        assert_eq!(later[0].id, "codex:later");
        assert_eq!(later[0].revision, 1);
        let done = d.decode("codex", &json!({"type":"item.completed","item":{"id":"0","type":"command_execution","status":"completed","aggregated_output":"PRIVATE"}}));
        assert_eq!(done[0].status, "complete");
        assert!(!serde_json::to_string(&done).unwrap().contains("PRIVATE"));
        assert_eq!(d.tools.len(), 1001);
        assert!(d.tools.iter().all(|t| t.id != "activity-limit"));
    }
    #[test]
    fn combined_reads_retain_both_targets_and_claude_resumes_share_agent_identity() {
        let mut d = ToolDecoder::default();
        let events = d.codex_server(&json!({"method":"item/completed","params":{"threadId":"root","item":{"id":"read","type":"commandExecution","command":"Get-Content README.md; Get-Content .agents/skills/demo/SKILL.md","status":"completed"}}}),"root");
        assert_eq!(events[0].category, "skill");
        assert!(events[0]
            .facts
            .iter()
            .any(|f| f.label == "Also read" && f.value == "README.md"));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"first","name":"Agent","input":{}}]}}));
        d.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"first","content":"Answer"}]},"tool_use_result":{"agentId":"same-child"}}));
        d.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"again","name":"Agent","input":{"resume":"same-child"}}]}}));
        let group = d.group("claude");
        assert_eq!(group.agents.len(), 2);
        assert_eq!(group.agents[0].agent_id, group.agents[1].agent_id);
    }
}
#[test]
fn workflow_progress_counts_real_children_without_counting_the_orchestrator() {
    let mut d = ToolDecoder::default();
    d.decode("claude", &serde_json::json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"wfcall","name":"Workflow","input":{"name":"audit"}}]}}));
    d.decode("claude", &serde_json::json!({"type":"system","subtype":"task_started","task_id":"task","tool_use_id":"wfcall","task_type":"local_workflow"}));
    let event = serde_json::json!({"type":"system","subtype":"task_progress","task_id":"task","tool_use_id":"wfcall","workflow_progress":[{"type":"workflow_agent","index":1,"agentId":"child","label":"Reader","state":"done","resultPreview":"Checked"}]});
    d.decode("claude", &event);
    d.decode("claude", &event);
    d.decode("claude", &serde_json::json!({"type":"system","subtype":"task_notification","task_id":"task","status":"completed"}));
    let group = d.group("claude");
    assert_eq!(group.agents.len(), 1);
    assert_eq!(group.agents[0].agent_id.as_deref(), Some("child"));
    assert_eq!(group.agents[0].status, "complete");
}
/// Claude Code 2.1.353's words for a workflow's agents (probed on 2026-12-20): one still queued
/// has no id yet, `progress` is one at work, which read as unknown until then.
#[test]
fn workflow_agents_at_work_read_running() {
    let mut d = ToolDecoder::default();
    d.decode("claude", &serde_json::json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"wfcall","name":"Workflow","input":{}}]}}));
    d.decode("claude", &serde_json::json!({"type":"system","subtype":"task_started","task_id":"task","tool_use_id":"wfcall","task_type":"local_workflow"}));
    let frame = |agents: serde_json::Value| serde_json::json!({"type":"system","subtype":"task_progress","task_id":"task","tool_use_id":"wfcall","workflow_progress":agents});
    let statuses = |d: &ToolDecoder| -> Vec<(String, String)> {
        d.group("claude")
            .agents
            .iter()
            .map(|a| (a.name.clone(), a.status.clone()))
            .collect()
    };
    d.decode("claude", &frame(serde_json::json!([
        {"type":"workflow_agent","index":1,"agentId":"sleeper","label":"Sleeper","state":"start","startedAt":1,"queuedAt":1},
        {"type":"workflow_agent","index":2,"label":"Queued","state":"start","queuedAt":1}
    ])));
    assert_eq!(statuses(&d), [("Sleeper".into(), "running".into())]);
    d.decode("claude", &frame(serde_json::json!([
        {"type":"workflow_agent","index":1,"agentId":"sleeper","label":"Sleeper","state":"progress","startedAt":1,"queuedAt":1,"tokens":22113},
        {"type":"workflow_agent","index":2,"agentId":"bad","label":"Queued","state":"error","startedAt":2,"queuedAt":1,"error":"There's an issue with the selected model."}
    ])));
    assert_eq!(
        statuses(&d),
        [
            ("Sleeper".into(), "running".into()),
            ("Queued".into(), "error".into())
        ]
    );
}
