//! Shared labels for tool rows, the time report and the work history.
mod commands;
mod files;
pub use commands::*;
pub use files::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolVisual {
    pub icon: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub code: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}
impl ToolVisual {
    fn new(icon: &str, title: &str) -> Self {
        Self {
            icon: icon.into(),
            title: title.into(),
            code: false,
            detail: None,
            hint: None,
        }
    }
    fn with(mut self, detail: Option<&str>) -> Self {
        self.detail = detail.map(str::to_owned);
        self
    }
    fn hint(mut self, hint: Option<&str>) -> Self {
        self.hint = hint.map(str::to_owned);
        self
    }
}

const ARTIFACTS: &str = "mcp__claude-artifacts__";
const STUDIO: &str = "mcp__agent_studio__";
pub fn publishes_claude_ai_artifact(tool: &Value) -> bool {
    tool["operation"] == "artifact:publish"
        && tool["name"]
            .as_str()
            .is_some_and(|n| n == "Artifact" || n.starts_with(ARTIFACTS))
}

pub fn claude_ai_artifact_title(tool: &Value) -> Option<&'static str> {
    let action = tool["operation"]
        .as_str()
        .and_then(|operation| operation.strip_prefix("artifact:"));
    let kind = match tool["name"].as_str()? {
        "Artifact" => "Artifact",
        "ArtifactComments" => "Artifact comments",
        "ArtifactData" => "Artifact data",
        other if other.starts_with(ARTIFACTS) && action.is_some() => "Artifact",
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
        _ => kind,
    })
}

pub(crate) fn fact<'a>(tool: &'a Value, label: &str) -> Option<&'a str> {
    tool["facts"]
        .as_array()?
        .iter()
        .find(|f| f["label"] == label)?["value"]
        .as_str()
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConnectedTool<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<&'a str>,
    pub name: &'a str,
}

pub fn connected_tool(tool: &Value) -> Option<ConnectedTool<'_>> {
    let name = tool["name"].as_str()?;
    if let Some((server, name)) = name.strip_prefix("mcp__").and_then(|s| s.split_once("__"))
        && !server.is_empty()
        && !name.is_empty()
    {
        return Some(ConnectedTool {
            server: Some(server),
            name,
        });
    }
    let name = name
        .strip_prefix("Connected tool: ")
        .filter(|s| !s.is_empty())?;
    Some(ConnectedTool {
        server: fact(tool, "Connection"),
        name,
    })
}

fn command_text(command: &str) -> String {
    let PrimaryCommand { line, more } = primary_command(command);
    if more {
        format!("{line} …")
    } else {
        line.to_owned()
    }
}

pub fn tool_visual(tool: &Value, folder: Option<&str>) -> ToolVisual {
    tool_visual_with(tool, folder, false)
}

pub fn tool_visual_with(tool: &Value, folder: Option<&str>, new_file: bool) -> ToolVisual {
    let name = tool["name"].as_str().unwrap_or_default();
    let category = tool["category"].as_str().unwrap_or_default();
    let operation = tool["operation"].as_str().unwrap_or_default();
    let original = tool["path"].as_str();
    let full = original.filter(|s| !s.is_empty());
    let path = full.map(|p| relative_file_path(p, folder));
    let detail = tool["detail"].as_str();
    let query = tool["query"].as_str();
    let command = tool["command"].as_str().filter(|s| !s.is_empty());
    let visible = |icon: &str| ToolVisual::new(icon, name);

    if category == "hook" {
        return visible("hook").with(full.or_else(|| fact(tool, "Hook")));
    }
    if category == "agent" {
        return visible("agent");
    }
    if operation == "viewImage" || matches!(name, "View image" | "view_image") {
        return visible("image").with(path.as_deref()).hint(original);
    }
    if operation == "generateImage" {
        return visible("image").with(fact(tool, "Prompt"));
    }
    if category == "skill" {
        return visible("skill")
            .with(path.as_deref().or(detail))
            .hint(original);
    }
    if (operation == "read" || matches!(name, "Read" | "Read file"))
        && (command.is_none() || full.is_some())
    {
        return visible(files::read_icon(full.unwrap_or_default()))
            .with(path.as_deref())
            .hint(original);
    }
    if operation == "monitor" {
        return ToolVisual::new("monitor", detail.unwrap_or(name))
            .with(command.map(command_text).as_deref())
            .hint(tool["command"].as_str());
    }
    if operation == "command"
        || matches!(name, "Run command" | "Bash")
        || tool["commandRun"]
            .as_bool()
            .unwrap_or_else(|| tool["commandRun"].is_object())
    {
        let Some(cmd) = command else {
            return ToolVisual::new("terminal", detail.unwrap_or(name));
        };
        let text = command_text(cmd);
        let kind = command_kind(cmd);
        if let Some(label) = detail.filter(|s| !s.is_empty()) {
            return ToolVisual::new(kind, label).with(Some(&text)).hint(command);
        }
        return ToolVisual {
            code: true,
            ..ToolVisual::new(kind, &text).hint(command)
        };
    }
    if operation == "edit"
        || matches!(
            name,
            "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "Edit files"
        )
    {
        let files = fact(tool, "Files");
        let icon = if name == "NotebookEdit" {
            "notebook"
        } else if new_file || name == "Write" {
            "newFile"
        } else {
            "edit"
        };
        let path = path.or_else(|| {
            let mut paths = files?.split('\n');
            let first = relative_file_path(paths.next()?, folder);
            Some(match paths.count() {
                0 => first,
                n => format!("{first} and {n} more"),
            })
        });
        return visible(icon)
            .with(path.as_deref())
            .hint(original.or_else(|| files.filter(|s| !s.is_empty())));
    }
    if matches!(operation, "glob" | "grep") {
        let hint = [
            query.filter(|s| !s.is_empty()),
            full.map(|p| format!("in {p}")).as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        return visible(if operation == "glob" {
            "findFiles"
        } else {
            "grep"
        })
        .with(query)
        .hint(Some(&hint));
    }
    if category == "search" {
        return if name == "Open web page" {
            visible("page").with(tool["sources"][0]["url"].as_str().or(query))
        } else {
            visible("web").with(query)
        };
    }
    match operation {
        "sendMessage" | "receivedMessage" => return visible("message").with(detail),
        "rest" => return visible("rest").with(detail),
        "listAgents" => return visible("directory").with(detail),
        "toolSearch" => return visible("toolSearch").with(query),
        _ => {}
    }
    match name {
        "Wait for background tasks" => return visible("waitTasks"),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "studio_update_plan" | "EnterPlanMode"
        | "ExitPlanMode" => return visible("plan"),
        "AskUserQuestion" | "studio_ask_user" | "mcp__agent_studio__studio_ask_user" => {
            return visible("question");
        }
        "Workflow" => return visible("workflow").with(detail),
        _ if matches!(operation, "workflow" | "workflowWait") => {
            return visible("workflow").with(detail);
        }
        "visualize" | "mcp__agent_studio__visualize" => {
            return ToolVisual::new("chart", "Visualize");
        }
        "send_files" | "mcp__agent_studio__send_files" => {
            return ToolVisual::new("image", "Send files");
        }
        "compare_files" | "mcp__agent_studio__compare_files" => {
            return ToolVisual::new("compare", "Compare files");
        }
        "show_artifact" | "mcp__agent_studio__show_artifact" => {
            return ToolVisual::new("artifact", "Show artifact").with(detail);
        }
        _ => {}
    }
    if let Some(title) = claude_ai_artifact_title(tool) {
        return ToolVisual::new("artifact", title).with(detail);
    }
    match name.strip_prefix(STUDIO).unwrap_or(name) {
        "save_screen" => return ToolVisual::new("screen", "Save screen").with(detail),
        "list_screens" => return ToolVisual::new("screen", "List screens"),
        "read_screen" => return ToolVisual::new("screen", "Read screen"),
        key @ ("list_mcp_tools" | "call_mcp_tool") => {
            return ToolVisual::new(
                "plug",
                if key == "list_mcp_tools" {
                    "List MCP tools"
                } else {
                    "Call MCP tool"
                },
            )
            .with(detail.filter(|_| name.starts_with(STUDIO)));
        }
        _ => {}
    }
    if let Some(ConnectedTool { server, name }) = connected_tool(tool) {
        let lower = name.to_ascii_lowercase();
        let tool = format!(
            "{} {lower}",
            server.unwrap_or_default().to_ascii_lowercase()
        );
        let icon = if lower.contains("screenshot") {
            "screenshot"
        } else if ["browser", "chrome", "playwright", "puppeteer", "devtools"]
            .iter()
            .any(|s| tool.contains(s))
        {
            "browser"
        } else {
            "plug"
        };
        return ToolVisual::new(icon, name).with(server);
    }
    visible("tool").with(
        query
            .filter(|s| !s.is_empty())
            .or(path.as_deref().filter(|s| !s.is_empty()))
            .or(detail),
    )
}
