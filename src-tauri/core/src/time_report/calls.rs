//! What a recorded call is called in a report (`toolVisual` in src/lib/tool-presentation.ts, but for
//! its icon): a title, and the command, path or pattern it was about.
use crate::{
    command_kind::named,
    relay_sync::json::{get, list, text, truthy},
};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Shown {
    pub title: String,
    /// The title is a command, shown as code.
    pub code: bool,
    pub detail: Option<String>,
}

/// The prefix of the names of Agent Studio's own tools, where an MCP server brings them.
const STUDIO: &str = "mcp__agent_studio__";
/// And of those of the claude-artifacts server, which act on claude.ai as Claude Code's own do.
const ARTIFACTS: &str = "mcp__claude-artifacts__";

/// A path with the slashes it shows with.
fn slashed(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.strip_prefix("./") {
        Some(rest) => rest.to_owned(),
        None => path,
    }
}

/// Whether a slashed path is of Windows, where names differ by more than their case.
fn of_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":/";
    drive || path.starts_with("//")
}

/// `path` within `folder`, or whole where it lies elsewhere (`relativeFilePath`).
fn within(path: &str, folder: Option<&str>) -> String {
    let path = slashed(path);
    let Some(folder) = folder else {
        return path;
    };
    let folder = format!("{}/", slashed(folder).trim_end_matches('/'));
    let begins = path.get(..folder.len()).is_some_and(|start| {
        start == folder || (of_windows(&path) && start.to_lowercase() == folder.to_lowercase())
    });
    if begins {
        path[folder.len()..].to_owned()
    } else {
        path
    }
}

/// The value a call reported under `label`.
pub(super) fn fact<'a>(tool: &'a Value, label: &str) -> Option<&'a str> {
    let mut facts = list(tool, "facts").iter();
    let fact = facts.find(|fact| text(fact, "label") == Some(label))?;
    text(fact, "value")
}

/// A call as the report names it, its paths within `folder`.
pub(super) fn shown(tool: &Value, folder: Option<&str>) -> Shown {
    let name = text(tool, "name").unwrap_or_default();
    let operation = text(tool, "operation").unwrap_or_default();
    let category = text(tool, "category").unwrap_or_default();
    let said = |field: &str| get(tool, field).and_then(Value::as_str);
    let filled = |field: &str| said(field).filter(|text| !text.is_empty());
    let own = |detail: Option<String>| Shown {
        title: name.to_owned(),
        code: false,
        detail: detail.filter(|text| !text.is_empty()),
    };
    let detailed = || own(said("detail").map(str::to_owned));
    let queried = || own(said("query").map(str::to_owned));
    let path = filled("path").map(|path| within(path, folder));
    match category {
        "hook" => {
            let of = filled("path").or_else(|| fact(tool, "Hook"));
            return own(of.map(str::to_owned));
        }
        "agent" => return own(None),
        _ => {}
    }
    if operation == "viewImage" || matches!(name, "View image" | "view_image") {
        return own(path);
    }
    // An image Codex drew, named by the prompt it drew it from.
    if operation == "generateImage" {
        return own(fact(tool, "Prompt").map(str::to_owned));
    }
    if category == "skill" {
        return own(path.or_else(|| said("detail").map(str::to_owned)));
    }
    // A shell read Codex reported without a path still shows by its command.
    let by_command = filled("command").is_some() && path.is_none();
    if (operation == "read" || matches!(name, "Read" | "Read file")) && !by_command {
        return own(path);
    }
    if operation == "monitor" {
        return Shown {
            title: said("detail").unwrap_or(name).to_owned(),
            detail: filled("command").map(named),
            code: false,
        };
    }
    if truthy(tool.get("commandRun"))
        || operation == "command"
        || matches!(name, "Run command" | "Bash")
    {
        return command(name, said("detail"), filled("command"));
    }
    if operation == "edit"
        || matches!(
            name,
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "Edit files"
        )
    {
        // Codex names the files of one change together.
        let files = fact(tool, "Files").map(|files| {
            let first = within(files.split('\n').next().unwrap_or_default(), folder);
            match files.split('\n').count() {
                1 => first,
                count => format!("{first} and {} more", count - 1),
            }
        });
        return own(path.or(files));
    }
    if matches!(operation, "glob" | "grep") {
        return queried();
    }
    if category == "search" {
        let page = list(tool, "sources").first();
        let page = page.and_then(|source| text(source, "url"));
        return match page.filter(|_| name == "Open web page") {
            Some(url) => own(Some(url.to_owned())),
            None => queried(),
        };
    }
    match operation {
        "sendMessage" | "receivedMessage" | "rest" | "listAgents" => return detailed(),
        "toolSearch" => return queried(),
        _ => {}
    }
    match name {
        "Wait for background tasks"
        | "TodoWrite"
        | "TaskCreate"
        | "TaskUpdate"
        | "studio_update_plan"
        | "EnterPlanMode"
        | "ExitPlanMode"
        | "AskUserQuestion"
        | "studio_ask_user"
        | "mcp__agent_studio__studio_ask_user" => return own(None),
        "Workflow" => return detailed(),
        _ => {}
    }
    // Agent Studio's own workflows, and the chats a chat's agent starts, reads and waits for.
    if matches!(
        operation,
        "workflow" | "workflowWait" | "chat" | "chatWait" | "timeReport"
    ) {
        return detailed();
    }
    if let Some(shown) = studio(tool, name) {
        return shown;
    }
    if let Some((server, tool)) = connected(tool, name) {
        return Shown {
            title: tool.to_owned(),
            detail: server.map(str::to_owned),
            code: false,
        };
    }
    let about = filled("query").map(str::to_owned).or(path);
    own(about.or_else(|| said("detail").map(str::to_owned)))
}

/// A command under what it was described as, or itself as code.
fn command(name: &str, described: Option<&str>, command: Option<&str>) -> Shown {
    let Some(command) = command else {
        return Shown {
            title: described.unwrap_or(name).to_owned(),
            ..Shown::default()
        };
    };
    match described.filter(|text| !text.is_empty()) {
        Some(described) => Shown {
            title: described.to_owned(),
            detail: Some(named(command)),
            code: false,
        },
        None => Shown {
            title: named(command),
            detail: None,
            code: true,
        },
    }
}

/// What Agent Studio's own tools and Claude Code's artifact tools do.
fn studio(tool: &Value, name: &str) -> Option<Shown> {
    let detail = || text(tool, "detail").map(str::to_owned);
    let titled = |title: &str, detail: Option<String>| {
        Some(Shown {
            title: title.to_owned(),
            detail: detail.filter(|text| !text.is_empty()),
            code: false,
        })
    };
    let brought = name.strip_prefix(STUDIO);
    match brought.unwrap_or(name) {
        "visualize" => return titled("Visualize", None),
        "send_files" => return titled("Send files", None),
        "compare_files" => return titled("Compare files", None),
        "show_artifact" => return titled("Show artifact", detail()),
        _ => {}
    }
    if let Some(title) = artifact(tool, name) {
        return titled(title, detail());
    }
    match brought.unwrap_or(name) {
        // A Codex dynamic call's detail only says that Codex reported it.
        "list_mcp_tools" => titled("List MCP tools", brought.and_then(|_| detail())),
        "call_mcp_tool" => titled("Call MCP tool", brought.and_then(|_| detail())),
        "save_screen" => titled("Save screen", detail()),
        "list_screens" => titled("List screens", None),
        "read_screen" => titled("Read screen", None),
        _ => None,
    }
}

/// The title of a call of Claude Code's own artifact tools, which act on claude.ai
/// (`claudeAiArtifactTitle`).
fn artifact(tool: &Value, name: &str) -> Option<&'static str> {
    let action = text(tool, "operation").and_then(|operation| operation.strip_prefix("artifact:"));
    let tool = match name {
        "Artifact" => "Artifact",
        "ArtifactComments" => "Artifact comments",
        "ArtifactData" => "Artifact data",
        name if name.starts_with(ARTIFACTS) && action.is_some() => "Artifact",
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

/// A connected (MCP) tool's server and name (`connectedTool`).
fn connected<'a>(tool: &'a Value, name: &'a str) -> Option<(Option<&'a str>, &'a str)> {
    if let Some(rest) = name.strip_prefix("mcp__") {
        // A server's name has at least a letter, and so has a tool's.
        let from = rest.chars().next().map_or(0, char::len_utf8);
        let at = rest[from..].find("__").map(|at| at + from);
        if let Some(at) = at.filter(|at| rest.len() > at + 2) {
            return Some((Some(&rest[..at]), &rest[at + 2..]));
        }
    }
    let name = name.strip_prefix("Connected tool: ")?;
    (!name.is_empty()).then(|| (fact(tool, "Connection"), name))
}
