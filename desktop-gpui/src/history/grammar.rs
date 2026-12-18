//! The action grammar in activity-groups.ts. Three noun phrases per group
//! distinguish past, running and unfinished work. Live rows use running,
//! done and unfinished verb forms and select the target independently.
use super::{field, list};
use serde_json::Value;
use studio_usage::publishes_claude_ai_artifact;

pub(super) type Forms = [&'static str; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(serde::Serialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
pub(super) enum Action {
    Hook,
    HookContext,
    Read,
    Edit,
    Files,
    Command,
    Search,
    Browse,
    Agent,
    Background,
    BackgroundAgent,
    Message,
    Received,
    Directory,
    Skill,
    Image,
    Generated,
    Artifact,
    Rest,
    Tool,
}

impl Action {
    pub fn of(call: &Value) -> Self {
        let operation = field(call, "operation");
        let category = field(call, "category");
        let name = field(call, "name");
        let agents = list(call, "agents");
        if category == "hook" {
            return if operation == "hookContext" {
                Self::HookContext
            } else {
                Self::Hook
            };
        }
        if call["background"] == true {
            return Self::Background;
        }
        if category == "agent"
            && !agents.is_empty()
            && agents.iter().all(|a| a["background"] == true)
        {
            return Self::BackgroundAgent;
        }
        if operation == "viewImage" {
            return Self::Image;
        }
        if operation == "generateImage" {
            return Self::Generated;
        }
        if operation == "read" || matches!(name, "Read" | "Read file" | "Read skill file") {
            return Self::Read;
        }
        if operation == "edit"
            || matches!(
                name,
                "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "Edit files"
            )
        {
            return Self::Edit;
        }
        if matches!(operation, "glob" | "grep")
            || matches!(
                name,
                "Glob"
                    | "Grep"
                    | "List files"
                    | "Find files"
                    | "Search files"
                    | "Search file contents"
            )
        {
            return Self::Files;
        }
        if call["commandRun"] == true
            || operation == "command"
            || matches!(name, "Run command" | "Bash")
        {
            return Self::Command;
        }
        if category == "search" {
            return if name == "Open web page" {
                Self::Browse
            } else {
                Self::Search
            };
        }
        if category == "agent" {
            return Self::Agent;
        }
        match operation {
            "sendMessage" => Self::Message,
            "receivedMessage" => Self::Received,
            "listAgents" => Self::Directory,
            "rest" => Self::Rest,
            _ if category == "skill" => Self::Skill,
            _ if matches!(name, "View image" | "view_image") => Self::Image,
            _ if publishes_claude_ai_artifact(call) => Self::Artifact,
            _ => Self::Tool,
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::HookContext => "hook",
            Self::Read => "file",
            Self::Edit => "edit",
            Self::Files => "findFiles",
            Self::Command => "terminal",
            Self::Search => "web",
            Self::Browse => "page",
            Self::Agent => "agent",
            Self::Background => "background",
            Self::BackgroundAgent => "agent",
            Self::Message => "message",
            Self::Received => "message",
            Self::Directory => "directory",
            Self::Skill => "skill",
            Self::Image => "image",
            Self::Generated => "image",
            Self::Artifact => "artifact",
            Self::Rest => "rest",
            Self::Tool => "tool",
        }
    }
    pub fn phrase(self, count: usize, running: bool, issue: bool) -> String {
        let [one, many, past, present, noun] = match self {
            Self::Hook => ["hook", "hooks", "ran #", "running #", "#"],
            Self::HookContext => [
                "hook",
                "hooks",
                "received context from #",
                "receiving context from #",
                "context from #",
            ],
            Self::Read => ["file", "files", "read #", "reading #", "reads of #"],
            Self::Edit => ["file", "files", "edited #", "editing #", "edits to #"],
            Self::Files => ["file search", "file searches", "ran #", "running #", "#"],
            Self::Command => ["command", "commands", "ran #", "running #", "#"],
            Self::Search => ["web search", "web searches", "ran #", "running #", "#"],
            Self::Browse => ["web page", "web pages", "opened #", "opening #", "#"],
            Self::Agent => [
                "sub-agent",
                "sub-agents",
                "worked with #",
                "working with #",
                "#",
            ],
            Self::Background => [
                "background task",
                "background tasks",
                "started #",
                "started #",
                "#",
            ],
            Self::BackgroundAgent => [
                "background sub-agent",
                "background sub-agents",
                "started #",
                "started #",
                "#",
            ],
            Self::Message => [
                "agent message",
                "agent messages",
                "sent #",
                "sending #",
                "#",
            ],
            Self::Received => [
                "agent message",
                "agent messages",
                "received #",
                "receiving #",
                "#",
            ],
            Self::Directory => ["agent list", "agent lists", "checked #", "checking #", "#"],
            Self::Skill => ["skill", "skills", "used #", "using #", "#"],
            Self::Image => ["image", "images", "viewed #", "viewing #", "#"],
            Self::Generated => [
                "image",
                "images",
                "generated #",
                "generating #",
                "generations of #",
            ],
            Self::Artifact => [
                "artifact",
                "artifacts",
                "published #",
                "publishing #",
                "publishes of #",
            ],
            Self::Rest => ["rest", "rests", "took #", "taking #", "#"],
            Self::Tool => ["tool", "tools", "used #", "using #", "#"],
        };
        let counted = format!("{count} {}", if count == 1 { one } else { many });
        let template = if issue {
            noun
        } else if running {
            present
        } else {
            past
        };
        template.replace('#', &counted)
    }
    pub fn forms(self) -> Forms {
        match self {
            Self::Hook => ["Running", "Ran", ""],
            Self::HookContext => [
                "Receiving hook context",
                "Received hook context",
                "Hook context",
            ],
            Self::Read => ["Reading", "Read", "Read of"],
            Self::Edit => ["Editing", "Edited", "Edit to"],
            Self::Files => ["Searching for", "Searched for", "Search for"],
            Self::Command => ["Running", "Ran", "Command"],
            Self::Search => [
                "Searching the web for",
                "Searched the web for",
                "Web search for",
            ],
            Self::Browse => ["Opening", "Opened", "Web page"],
            Self::Agent => ["Working with", "Worked with", "Sub-agent"],
            Self::Background => [
                "Starting in the background",
                "Started in the background",
                "Background task",
            ],
            Self::BackgroundAgent => [
                "Starting in the background",
                "Started in the background",
                "Background sub-agent",
            ],
            Self::Message => ["Messaging", "Messaged", "Message to"],
            Self::Received => [
                "Receiving a message from",
                "Received a message from",
                "Message from",
            ],
            Self::Directory => ["Listing agents", "Listed agents", "Agent list"],
            Self::Skill => ["Using skill", "Used skill", "Skill"],
            Self::Image => ["Viewing", "Viewed", "Image"],
            Self::Generated => [
                "Generating an image",
                "Generated an image",
                "Image generation",
            ],
            Self::Artifact => ["Publishing", "Published", "Publish of"],
            Self::Rest => ["Resting", "Rested", "Rest"],
            Self::Tool => ["Using", "Used", ""],
        }
    }
}
pub(super) fn artifact(key: &str) -> Option<Forms> {
    Some(match key {
        "List artifacts" => ["Listing artifacts", "Listed artifacts", "Artifact list"],
        "List artifact types" => [
            "Listing artifact types",
            "Listed artifact types",
            "Artifact type list",
        ],
        "Read artifact type" => [
            "Reading artifact type",
            "Read artifact type",
            "Artifact type",
        ],
        "Choose artifact type" => [
            "Choosing an artifact type",
            "Chose an artifact type",
            "Artifact type choice",
        ],
        "List artifact files" => [
            "Listing the files of",
            "Listed the files of",
            "File list of",
        ],
        "Read artifact file" => ["Reading a file of", "Read a file of", "File read of"],
        "Open artifact" => ["Opening", "Opened", "Open of"],
        "Read artifact" => ["Reading", "Read", "Read of"],
        "Delete artifact" => ["Deleting", "Deleted", "Delete of"],
        "Pin artifact" => ["Pinning", "Pinned", "Pin of"],
        "Unpin artifact" => ["Unpinning", "Unpinned", "Unpin of"],
        "Read comments" => ["Reading comments on", "Read comments on", "Comments on"],
        "Reply to comment" => [
            "Replying to a comment on",
            "Replied to a comment on",
            "Reply on",
        ],
        "Resolve comment" => [
            "Resolving a comment on",
            "Resolved a comment on",
            "Resolve on",
        ],
        "Read artifact data" => ["Reading the data of", "Read the data of", "Data of"],
        "Write artifact data" => ["Writing the data of", "Wrote the data of", "Data write to"],
        _ => return None,
    })
}
pub(super) fn icon(key: &str) -> Option<Forms> {
    Some(match key {
        "monitor" => ["Watching", "Watched", "Watch"],
        "plan" => ["Updating the plan", "Updated the plan", "Plan update"],
        "question" => [
            "Waiting for your answer",
            "Received your answer",
            "Question",
        ],
        "chart" => ["Drawing a visual", "Drew a visual", "Visual"],
        "waitTasks" => [
            "Waiting for background tasks",
            "Waited for background tasks",
            "Wait for background tasks",
        ],
        "workflow" => ["Running workflow", "Ran workflow", "Workflow"],
        "toolSearch" => [
            "Searching tools for",
            "Searched tools for",
            "Tool search for",
        ],
        _ => return None,
    })
}
pub(super) fn named(key: &str) -> Option<Forms> {
    Some(match key {
        "Write" => ["Writing", "Wrote", "Write to"],
        "Find files" => [
            "Finding files matching",
            "Found files matching",
            "File search for",
        ],
        "List files" => ["Listing", "Listed", "Listing of"],
        "EnterPlanMode" => ["Entering plan mode", "Entered plan mode", "Plan mode"],
        "ExitPlanMode" => ["Presenting the plan", "Presented the plan", "Plan"],
        "Check the computer" => [
            "Checking the computer",
            "Checked the computer",
            "Computer check",
        ],
        "Reserve the computer" => [
            "Reserving the computer",
            "Reserved the computer",
            "Reservation of the computer",
        ],
        "Wait for the computer" => [
            "Waiting for the computer",
            "Waited for the computer",
            "Wait for the computer",
        ],
        "Release the computer" => [
            "Releasing the computer",
            "Released the computer",
            "Release of the computer",
        ],
        "Stop a chat's programs" => [
            "Stopping a chat's programs",
            "Stopped a chat's programs",
            "Stop of a chat's programs",
        ],
        "List workflows" => ["Listing workflows", "Listed workflows", "Workflow list"],
        "Read a workflow" => ["Reading a workflow", "Read a workflow", "Workflow read"],
        "Save a workflow" => ["Saving the workflow", "Saved the workflow", "Workflow save"],
        "Run a workflow" => [
            "Starting a workflow run",
            "Started a workflow run",
            "Workflow run",
        ],
        "Check a workflow run" => [
            "Checking a workflow run",
            "Checked a workflow run",
            "Run check",
        ],
        "Wait for a workflow run" => [
            "Waiting for a workflow run",
            "Waited for a workflow run",
            "Wait for a workflow run",
        ],
        "Start a dynamic workflow" => [
            "Starting a dynamic workflow",
            "Started a dynamic workflow",
            "Dynamic workflow",
        ],
        _ => return None,
    })
}
