//! How a call presents itself (src/lib/tool-presentation.ts): its icon, its title, and the command,
//! path or pattern it was about, from what its computer reported of it alone.
mod files;
#[cfg(test)]
mod tests;

pub use files::file_language;
use files::{is_code, is_image};

use super::command;
use crate::model::{Category, Tool};
use agent_studio_core::command_reads::{Act, Look, Reads, short_path, summary};
use gpui_kit::SharedString;

/// What a call's icon says it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Git,
    PullRequest,
    Package,
    Test,
    Build,
    Lint,
    Server,
    Script,
    Container,
    Network,
    Remote,
    List,
    Read,
    Search,
    Delete,
    Create,
    Move,
    Process,
    Wait,
    Write,
    AgentCli,
    Terminal,
    File,
    Code,
    Image,
    Edit,
    NewFile,
    Notebook,
    FindFiles,
    Grep,
    Web,
    Page,
    Skill,
    Agent,
    /// A message its agent wrote to another.
    Message,
    /// One that came from another.
    Received,
    Directory,
    ToolSearch,
    Plug,
    Browser,
    Screenshot,
    Monitor,
    WaitTasks,
    Plan,
    Question,
    Workflow,
    Chat,
    Chart,
    TimeReport,
    Screen,
    Artifact,
    Compare,
    Hook,
    Rest,
    Tool,
}

impl Mark {
    /// The drawing it is shown by.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::PullRequest => "git-pull-request",
            Self::Package => "package",
            Self::Test => "flask-conical",
            Self::Build => "hammer",
            Self::Lint => "wand-sparkles",
            Self::Server => "monitor-play",
            Self::Script => "play",
            Self::Container => "container",
            Self::Network => "download",
            Self::Remote => "server",
            Self::List => "folder-tree",
            Self::Read | Self::File => "file-text",
            Self::Search | Self::Grep => "text-search",
            Self::Delete => "trash",
            Self::Create => "folder-plus",
            Self::Move => "copy",
            Self::Process => "cpu",
            Self::Wait => "clock",
            Self::Write | Self::Edit => "file-pen",
            Self::AgentCli | Self::Agent => "bot",
            Self::Terminal => "square-terminal",
            Self::Code => "file-code",
            Self::Image => "image",
            Self::NewFile => "file-plus",
            Self::Notebook => "notebook-pen",
            Self::FindFiles => "folder-search",
            Self::Web => "globe",
            Self::Page => "link",
            Self::Skill => "sparkles",
            // As a message itself has them, in the chat and beside it.
            Self::Message => "arrow-up-right",
            Self::Received => "mail",
            Self::Directory => "users",
            Self::ToolSearch => "package-search",
            Self::Plug => "plug",
            Self::Browser => "app-window",
            Self::Screenshot => "camera",
            Self::Monitor => "activity",
            Self::WaitTasks => "hourglass",
            Self::Plan => "list-todo",
            Self::Question => "message-circle-question-mark",
            Self::Workflow => "workflow",
            Self::Chat => "messages-square",
            Self::Chart => "chart-column",
            Self::TimeReport => "chart-no-axes-gantt",
            Self::Screen => "layout-dashboard",
            Self::Artifact => "panels-top-left",
            Self::Compare => "columns-2",
            Self::Hook => "webhook",
            Self::Rest => "moon",
            Self::Tool => "wrench",
        }
    }
}

/// What a call's row shows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Visual {
    pub mark: Mark,
    pub title: SharedString,
    /// The title is a command, shown as code.
    pub code: bool,
    /// A command, a path or a pattern under the title.
    pub detail: Option<SharedString>,
    /// All of a title or a detail cut short, for the pointer that rests on it.
    pub hint: Option<SharedString>,
}

impl Visual {
    fn new(mark: Mark, title: impl Into<SharedString>) -> Self {
        Self {
            mark,
            title: title.into(),
            code: false,
            detail: None,
            hint: None,
        }
    }

    fn detail(mut self, detail: Option<impl Into<SharedString>>) -> Self {
        self.detail = detail.map(Into::into).filter(|text| !text.is_empty());
        self
    }

    fn hint(mut self, hint: Option<impl Into<SharedString>>) -> Self {
        self.hint = hint.map(Into::into).filter(|text| !text.is_empty());
        self
    }
}

/// The value a call reported under `label`.
pub fn fact<'a>(tool: &'a Tool, label: &str) -> Option<&'a SharedString> {
    let fact = tool.facts.iter().find(|fact| fact.label == label)?;
    Some(&fact.value)
}

pub fn is_named(tool: &Tool, names: &[&str]) -> bool {
    names.contains(&tool.name.as_ref())
}

pub fn does(tool: &Tool, operation: &str) -> bool {
    tool.operation.as_deref() == Some(operation)
}

/// Whether a call ran a shell command.
pub fn is_command(tool: &Tool) -> bool {
    tool.command_run == Some(true)
        || does(tool, "command")
        || is_named(tool, &["Run command", "Bash"])
}

pub fn is_edit(tool: &Tool) -> bool {
    const NAMES: [&str; 5] = ["Write", "Edit", "MultiEdit", "NotebookEdit", "Edit files"];
    does(tool, "edit") || is_named(tool, &NAMES)
}

/// Whether a call of this operation ran a command that is known, which says what it is.
pub fn ran(tool: &Tool, operation: &str) -> bool {
    let command = tool.command.as_deref().is_some_and(|own| !own.is_empty());
    command && operation != "monitor" && tool.category != Category::Skill
}

/// How the call's row shows it (`toolVisual`), its paths by their last part, within `folder` where they
/// lie there. `new_file` says that the
/// file it edited was not there before.
pub fn visual(tool: &Tool, folder: Option<&str>, new_file: bool) -> Visual {
    let path = tool.path.as_deref().filter(|path| !path.is_empty());
    let within = path.map(|path| short_path(path, folder));
    let full = path.map(str::to_owned);
    let named = |mark| Visual::new(mark, tool.name.clone());
    if tool.category == Category::Hook {
        let of = tool.path.clone().filter(|path| !path.is_empty());
        return named(Mark::Hook).detail(of.or_else(|| fact(tool, "Hook").cloned()));
    }
    if tool.category == Category::Agent {
        return named(Mark::Agent);
    }
    if does(tool, "viewImage") || is_named(tool, &["View image", "view_image"]) {
        return named(Mark::Image).detail(within).hint(full);
    }
    // An image Codex drew, named by the prompt it drew it from.
    if does(tool, "generateImage") {
        return named(Mark::Image).detail(fact(tool, "Prompt").cloned());
    }
    if tool.category == Category::Skill {
        let detail = within.map(SharedString::from).or(tool.detail.clone());
        return named(Mark::Skill).detail(detail).hint(full);
    }
    // A command goes by all it does, whatever its CLI calls it.
    if ran(tool, tool.operation.as_deref().unwrap_or_default()) {
        return of_command(tool, folder);
    }
    if does(tool, "read") || is_named(tool, &["Read", "Read file"]) {
        return named(of_file(path)).detail(within).hint(full);
    }
    if does(tool, "monitor") {
        let title = tool.detail.clone().unwrap_or_else(|| tool.name.clone());
        return Visual::new(Mark::Monitor, title)
            .detail(tool.command.as_deref().map(command::named))
            .hint(tool.command.clone());
    }
    if is_command(tool) {
        return of_command(tool, folder);
    }
    if is_edit(tool) {
        return of_edit(tool, within, new_file, folder);
    }
    if does(tool, "glob") || does(tool, "grep") {
        let mark = if does(tool, "glob") {
            Mark::FindFiles
        } else {
            Mark::Grep
        };
        let place = path.map(|path| format!("in {path}"));
        let whole = [tool.query.as_ref().map(ToString::to_string), place];
        let whole: Vec<String> = whole.into_iter().flatten().collect();
        return named(mark)
            .detail(tool.query.clone())
            .hint(Some(whole.join(" ")));
    }
    if tool.category == Category::Search {
        if tool.name == "Open web page" {
            let page = tool.sources.first().map(|source| source.url.clone());
            return named(Mark::Page).detail(page.or(tool.query.clone()));
        }
        return named(Mark::Web).detail(tool.query.clone());
    }
    if let Some(visual) = of_agents(tool) {
        return visual;
    }
    if let Some(visual) = of_studio(tool) {
        return visual;
    }
    if let Some(connected) = connected(tool) {
        let mark = if holds(connected.name, &["screenshot"]) {
            Mark::Screenshot
        } else if is_browser(&connected) {
            Mark::Browser
        } else {
            Mark::Plug
        };
        return Visual::new(mark, connected.name.to_owned())
            .detail(connected.server.map(str::to_owned));
    }
    let query = tool.query.clone().filter(|query| !query.is_empty());
    let within = within.map(SharedString::from);
    named(Mark::Tool).detail(query.or(within).or(tool.detail.clone()))
}

/// The icon of a file that was read.
fn of_file(path: Option<&str>) -> Mark {
    match path.unwrap_or_default() {
        path if is_image(path) => Mark::Image,
        path if is_code(path) => Mark::Code,
        _ => Mark::File,
    }
}

/// The icon of a command that only looks: of one file its own, as a read's is.
fn of_looks(reads: &Reads) -> Mark {
    let files = reads.looks.iter().filter(|look| look.act == Act::Read);
    let files: Vec<Option<&str>> = files.map(|Look { path, .. }| path.as_deref()).collect();
    match (reads.act(), files.as_slice()) {
        (Act::Search, _) => Mark::Grep,
        (Act::List, _) => Mark::List,
        (Act::Git, _) => Mark::Git,
        (Act::Read, [first, rest @ ..]) if rest.iter().all(|own| own == first) => of_file(*first),
        (Act::Read, _) => Mark::File,
    }
}

/// A command under what it was described as, or itself as code. One that only looks says what it looked
/// at.
fn of_command(tool: &Tool, folder: Option<&str>) -> Visual {
    let described = tool.detail.clone().filter(|detail| !detail.is_empty());
    let Some(command) = &tool.command else {
        let title = described.unwrap_or_else(|| tool.name.clone());
        return Visual::new(Mark::Terminal, title);
    };
    if let Some((reads, looked)) = tool
        .looks()
        .and_then(|reads| Some((reads, summary(reads, folder)?)))
    {
        let title = match reads.act() {
            Act::Read => "Read",
            Act::Search => "Search",
            Act::List => "List",
            Act::Git => "Check Git",
        };
        return Visual::new(of_looks(reads), described.unwrap_or(title.into()))
            .detail(Some(looked.text()))
            .hint(Some(looked.whole));
    }
    let (mark, text) = (command::kind(command), command::named(command));
    let visual = match described {
        Some(described) => Visual::new(mark, described).detail(Some(text)),
        None => Visual {
            code: true,
            ..Visual::new(mark, text)
        },
    };
    visual.hint(Some(command.clone()))
}

fn of_edit(tool: &Tool, within: Option<String>, new_file: bool, folder: Option<&str>) -> Visual {
    let mark = match tool.name.as_ref() {
        "NotebookEdit" => Mark::Notebook,
        "Write" => Mark::NewFile,
        _ if new_file => Mark::NewFile,
        _ => Mark::Edit,
    };
    // Codex names the files of one change together.
    let files = fact(tool, "Files");
    let of_files = files.map(|files| {
        let mut lines = files.split('\n');
        let first = short_path(lines.next().unwrap_or_default(), folder);
        match lines.count() {
            0 => first,
            more => format!("{first} and {more} more"),
        }
    });
    let path = tool.path.clone().filter(|path| !path.is_empty());
    Visual::new(mark, tool.name.clone())
        .detail(within.or(of_files))
        .hint(path.or(files.cloned()))
}

/// What an agent does among others: messages, rests, plans, questions and what it waits for.
fn of_agents(tool: &Tool) -> Option<Visual> {
    let detailed = |mark| Visual::new(mark, tool.name.clone()).detail(tool.detail.clone());
    let named = |mark| Visual::new(mark, tool.name.clone());
    Some(match tool.operation.as_deref().unwrap_or_default() {
        "sendMessage" => detailed(Mark::Message),
        "receivedMessage" => detailed(Mark::Received),
        // A rest between two checks, with what the agent said it will do after it.
        "rest" => detailed(Mark::Rest),
        "listAgents" => detailed(Mark::Directory),
        "toolSearch" => named(Mark::ToolSearch).detail(tool.query.clone()),
        // Where the time of a chat went, as its agent reads it.
        "timeReport" => named(Mark::TimeReport),
        operation => match tool.name.as_ref() {
            "Wait for background tasks" => named(Mark::WaitTasks),
            "TodoWrite" | "TaskCreate" | "TaskUpdate" | "studio_update_plan" | "EnterPlanMode"
            | "ExitPlanMode" => named(Mark::Plan),
            "AskUserQuestion" | "studio_ask_user" | "mcp__agent_studio__studio_ask_user" => {
                named(Mark::Question)
            }
            "Workflow" => detailed(Mark::Workflow),
            // Agent Studio's own workflows, which a chat builds, runs and waits for, and the
            // chats its agent starts, reads and waits for.
            _ if matches!(operation, "workflow" | "workflowWait") => detailed(Mark::Workflow),
            _ if matches!(operation, "chat" | "chatWait") => detailed(Mark::Chat),
            _ => return None,
        },
    })
}

/// The prefix of the names of Agent Studio's own tools, where an MCP server brings them.
const STUDIO: &str = "mcp__agent_studio__";

/// What Agent Studio's own tools and Claude Code's artifact tools do.
fn of_studio(tool: &Tool) -> Option<Visual> {
    let own = tool.name.strip_prefix(STUDIO);
    let titled = |mark, title: &'static str| Some(Visual::new(mark, title));
    match own.unwrap_or(&tool.name) {
        "visualize" => return titled(Mark::Chart, "Visualize"),
        // The files a reply shows, alone or side by side.
        "send_files" => return titled(Mark::Image, "Send files"),
        "compare_files" => return titled(Mark::Compare, "Compare files"),
        "show_artifact" => {
            return titled(Mark::Artifact, "Show artifact")
                .map(|visual| visual.detail(tool.detail.clone()));
        }
        _ => {}
    }
    // Claude Code's own act on claude.ai, by their action.
    if let Some(title) = artifact_title(tool) {
        return Some(Visual::new(Mark::Artifact, title).detail(tool.detail.clone()));
    }
    match own.unwrap_or(&tool.name) {
        // The MCP servers a chat reaches as screens call them, in another place of its computer. A
        // Codex dynamic call's detail only says that Codex reported it.
        name @ ("list_mcp_tools" | "call_mcp_tool") => {
            let title = if name == "call_mcp_tool" {
                "Call MCP tool"
            } else {
                "List MCP tools"
            };
            let detail = own.and(tool.detail.clone());
            Some(Visual::new(Mark::Plug, title).detail(detail))
        }
        // A saved screen's title is the one input its call shows.
        "save_screen" => {
            titled(Mark::Screen, "Save screen").map(|visual| visual.detail(tool.detail.clone()))
        }
        "list_screens" => titled(Mark::Screen, "List screens"),
        "read_screen" => titled(Mark::Screen, "Read screen"),
        _ => None,
    }
}

/// The prefix of the names of the claude-artifacts MCP server's tools, which Claude Code gives a
/// login in place of its built-in Artifact tools. The computer that runs the chat names the action
/// of each that does what a built-in one does.
const ARTIFACT_SERVER: &str = "mcp__claude-artifacts__";

fn artifact_action(tool: &Tool) -> Option<&str> {
    tool.operation.as_deref()?.strip_prefix("artifact:")
}

/// Whether a call publishes to claude.ai with Claude Code's own artifact tools, built in or MCP.
pub fn publishes_artifact(tool: &Tool) -> bool {
    artifact_action(tool) == Some("publish")
        && (tool.name == "Artifact" || tool.name.starts_with(ARTIFACT_SERVER))
}

/// The title of a call of Claude Code's own artifact tools, which act on claude.ai
/// (`claudeAiArtifactTitle`).
pub fn artifact_title(tool: &Tool) -> Option<&'static str> {
    let action = artifact_action(tool);
    let tool = match tool.name.as_ref() {
        "Artifact" => "Artifact",
        "ArtifactComments" => "Artifact comments",
        "ArtifactData" => "Artifact data",
        name if name.starts_with(ARTIFACT_SERVER) && action.is_some() => "Artifact",
        _ => return None,
    };
    Some(match action.unwrap_or_default() {
        "publish" => "Publish artifact",
        "list" => "List artifacts",
        "read" => "Read artifact",
        "open" => "Open artifact",
        "delete" => "Delete artifact",
        "pin" => "Pin artifact",
        "unpin" => "Unpin artifact",
        "list_files" => "List artifact files",
        "read_file" => "Read artifact file",
        "list_types" => "List artifact types",
        "describe_type" => "Read artifact type",
        "quickstart" => "Choose artifact type",
        "comments" => "Read comments",
        "reply" => "Reply to comment",
        "resolve" => "Resolve comment",
        "read_db" => "Read artifact data",
        "write_db" => "Write artifact data",
        _ => tool,
    })
}

/// A connected (MCP) tool's server and name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Connected<'a> {
    pub server: Option<&'a str>,
    pub name: &'a str,
}

pub fn connected(tool: &Tool) -> Option<Connected<'_>> {
    if let Some(rest) = tool.name.strip_prefix("mcp__")
        // A server's name has at least a letter.
        && let Some(at) = rest.get(1..).and_then(|rest| rest.find("__"))
        && rest.len() > at + 3
    {
        return Some(Connected {
            server: Some(&rest[..at + 1]),
            name: &rest[at + 3..],
        });
    }
    let name = tool.name.strip_prefix("Connected tool: ")?;
    (!name.is_empty()).then(|| Connected {
        server: fact(tool, "Connection").map(AsRef::as_ref),
        name,
    })
}

fn holds(text: &str, any: &[&str]) -> bool {
    let text = text.to_lowercase();
    any.iter().any(|part| text.contains(part))
}

fn is_browser(tool: &Connected) -> bool {
    const NAMES: [&str; 5] = ["browser", "chrome", "playwright", "puppeteer", "devtools"];
    holds(tool.server.unwrap_or_default(), &NAMES) || holds(tool.name, &NAMES)
}
