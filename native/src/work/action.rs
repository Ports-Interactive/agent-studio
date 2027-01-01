//! What a call does now, or has just done, in the words of its row while its reply runs
//! (`liveAction` in src/lib/activity-groups.ts): a verb for how it stands and what it acts on, from
//! what its computer reported of it alone.
#[cfg(test)]
mod tests;

use super::{
    command,
    outcome::Outcome,
    tally::Kind,
    visual::{Mark, Visual, connected, visual},
};
use crate::{
    format::{self, Look, Millis},
    model::{ActivityStatus, Tool},
};
use agent_studio_core::command_reads::short_path;
use gpui_kit::SharedString;

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub mark: Mark,
    pub verb: SharedString,
    pub target: Option<SharedString>,
    /// The target is a command, a path or a pattern.
    pub code: bool,
    /// All of the target, for the pointer that rests on it.
    pub hint: Option<SharedString>,
    /// What follows it, shown beneath it as a sub-agent's latest call is.
    pub next: Option<SharedString>,
}

/// What a row knows beside its call.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beside<'a> {
    /// The project's folder, which paths show within.
    pub folder: Option<&'a str>,
    /// The file the call edited was not there before.
    pub new_file: bool,
    /// The agent still writes the call's question, which cannot be answered yet.
    pub writing: bool,
    /// The time a rest's end is told beside.
    pub now: Millis,
}

/// What a call does while it runs, what it did, and what it was where nobody knows that it did it.
type Forms = [&'static str; 3];

fn of_kind(kind: Kind) -> Forms {
    match kind {
        Kind::Hook => ["Running", "Ran", ""],
        Kind::HookContext => [
            "Receiving hook context",
            "Received hook context",
            "Hook context",
        ],
        Kind::Read => ["Reading", "Read", "Read of"],
        Kind::Edit => ["Editing", "Edited", "Edit to"],
        Kind::Files => ["Searching for", "Searched for", "Search for"],
        Kind::Folder => ["Listing", "Listed", "Listing of"],
        Kind::Git => ["Checking", "Checked", "Check of"],
        Kind::Command => ["Running", "Ran", "Command"],
        Kind::Search => [
            "Searching the web for",
            "Searched the web for",
            "Web search for",
        ],
        Kind::Browse => ["Opening", "Opened", "Web page"],
        Kind::Agent => ["Working with", "Worked with", "Sub-agent"],
        Kind::Background => [
            "Starting in the background",
            "Started in the background",
            "Background task",
        ],
        Kind::BackgroundAgent => [
            "Starting in the background",
            "Started in the background",
            "Background sub-agent",
        ],
        Kind::Message => ["Messaging", "Messaged", "Message to"],
        Kind::Received => [
            "Receiving a message from",
            "Received a message from",
            "Message from",
        ],
        Kind::Directory => ["Listing agents", "Listed agents", "Agent list"],
        Kind::Skill => ["Using skill", "Used skill", "Skill"],
        Kind::Image => ["Viewing", "Viewed", "Image"],
        Kind::Generated => [
            "Generating an image",
            "Generated an image",
            "Image generation",
        ],
        Kind::Artifact => ["Publishing", "Published", "Publish of"],
        Kind::Rest => ["Resting", "Rested", "Rest"],
        Kind::Tool => ["Using", "Used", ""],
    }
}

/// Claude Code's other artifact actions by their call's title, which name the artifact they act on.
fn of_artifact(title: &str) -> Option<Forms> {
    Some(match title {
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

/// Tools that say better than their kind what they do.
fn of_name(name: &str) -> Option<Forms> {
    Some(match name {
        "Write" => ["Writing", "Wrote", "Write to"],
        "Find files" => [
            "Finding files matching",
            "Found files matching",
            "File search for",
        ],
        "List files" => ["Listing", "Listed", "Listing of"],
        "EnterPlanMode" => ["Entering plan mode", "Entered plan mode", "Plan mode"],
        "ExitPlanMode" => ["Presenting the plan", "Presented the plan", "Plan"],
        // Reserving this computer for a measurement (the core's reservations.rs).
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
        // Agent Studio's own workflows (providers/workflow_calls.rs).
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
        // The chats its agent starts (providers/chat_calls.rs).
        "Start a chat" => ["Starting the chat", "Started the chat", "Start of the chat"],
        "Wait for chats" => [
            "Waiting for its chats",
            "Waited for its chats",
            "Wait for its chats",
        ],
        "List started chats" => ["Listing its chats", "Listed its chats", "List of its chats"],
        "List chats" => [
            "Listing your chats",
            "Listed your chats",
            "List of your chats",
        ],
        "Read a chat" => ["Reading a chat", "Read a chat", "Read of a chat"],
        "Stop a chat" => ["Stopping a chat", "Stopped a chat", "Stop of a chat"],
        "List accounts and models" => [
            "Listing accounts and models",
            "Listed accounts and models",
            "List of accounts and models",
        ],
        // Where time went, as its agent reads it (the core's time_report.rs).
        "Read the time report" => [
            "Reading the time report",
            "Read the time report",
            "Read of the time report",
        ],
        "List chats with their time" => [
            "Listing chats with their time",
            "Listed chats with their time",
            "List of chats with their time",
        ],
        _ => return None,
    })
}

fn of_mark(mark: Mark) -> Option<Forms> {
    Some(match mark {
        Mark::Monitor => ["Watching", "Watched", "Watch"],
        Mark::Plan => ["Updating the plan", "Updated the plan", "Plan update"],
        Mark::Question => [
            "Waiting for your answer",
            "Received your answer",
            "Question",
        ],
        Mark::Chart => ["Drawing a visual", "Drew a visual", "Visual"],
        Mark::WaitTasks => [
            "Waiting for background tasks",
            "Waited for background tasks",
            "Wait for background tasks",
        ],
        Mark::Workflow => ["Running workflow", "Ran workflow", "Workflow"],
        Mark::ToolSearch => [
            "Searching tools for",
            "Searched tools for",
            "Tool search for",
        ],
        _ => return None,
    })
}

/// What a call Claude Code holds back until those before it in its message end is to do
/// (`waitingVerb`): Waiting to view, Waiting to run. One that waits by itself reads as it is.
pub fn waiting_verb(running: &str) -> String {
    let (first, rest) = running.split_once(' ').unwrap_or((running, ""));
    let base = match first {
        "Checking" => "check",
        "Choosing" => "choose",
        "Deleting" => "delete",
        "Drawing" => "draw",
        "Editing" => "edit",
        "Entering" => "enter",
        "Finding" => "find",
        "Generating" => "generate",
        "Listing" => "list",
        "Messaging" => "message",
        "Opening" => "open",
        "Pinning" => "pin",
        "Presenting" => "present",
        "Publishing" => "publish",
        "Reading" => "read",
        "Receiving" => "receive",
        "Releasing" => "release",
        "Replying" => "reply",
        "Reserving" => "reserve",
        "Resolving" => "resolve",
        "Resting" => "rest",
        "Running" => "run",
        "Saving" => "save",
        "Searching" => "search",
        "Starting" => "start",
        "Stopping" => "stop",
        "Unpinning" => "unpin",
        "Updating" => "update",
        "Using" => "use",
        "Viewing" => "view",
        "Watching" => "watch",
        "Working" => "work",
        "Writing" => "write",
        _ => return running.to_owned(),
    };
    let verb = format!("Waiting to {base} {rest}");
    verb.trim_end().to_owned()
}

/// A time as a reader needs it beside `from` (`timeBeside`): its hour on the same day, with its
/// weekday within the week either way, and with its date further off.
pub fn time_beside(at: Millis, from: Millis) -> String {
    let time = format::time(at, Look::Time);
    if format::start_of_day(at) == format::start_of_day(from) {
        return time;
    }
    let near = (at - from).abs() < 6 * 86_400_000;
    let day = if near { Look::Weekday } else { Look::MonthDay };
    format!("{} {time}", format::time(at, day))
}

/// What an agent that rests until `until` does (`restingLabel`): one past its end is about to go on.
pub fn resting(until: Millis, now: Millis) -> String {
    if until > now {
        format!("Resting until {}", time_beside(until, now))
    } else {
        "Resting".into()
    }
}

fn filled(text: Option<&SharedString>) -> Option<SharedString> {
    text.filter(|text| !text.is_empty()).cloned()
}

/// What the call's row says of it.
pub fn action(tool: &Tool, outcome: Outcome, beside: &Beside) -> Action {
    let visual = visual(tool, beside.folder, beside.new_file);
    let mark = visual.mark;
    let runs = outcome == Outcome::Running;
    let said = |verb: SharedString| Action {
        mark,
        verb,
        target: None,
        code: false,
        hint: None,
        next: None,
    };
    if beside.writing && runs && mark == Mark::Question {
        return said("Writing a question".into());
    }
    let kind = Kind::of(tool);
    if kind == Kind::Rest && runs {
        let verb = match tool.until {
            Some(until) => resting(until as Millis, beside.now).into(),
            None => of_kind(kind)[0].into(),
        };
        return Action {
            next: filled(tool.detail.as_ref()),
            ..said(verb)
        };
    }
    let own = || {
        let written = (mark == Mark::NewFile).then(|| of_name("Write")).flatten();
        let named = of_name(&tool.name).or(written);
        let general = kind == Kind::Tool;
        let artifact = || artifact_forms(&visual).filter(|_| general);
        let marked = || of_mark(mark).filter(|_| general || mark == Mark::Monitor);
        named.or_else(artifact).or_else(marked)
    };
    let forms = match kind {
        Kind::Background | Kind::BackgroundAgent => None,
        // Codex may call a command that reads by one thing of several it does.
        _ if tool.looks().is_some() => None,
        _ => own(),
    };
    let forms = forms.unwrap_or_else(|| of_kind(kind));
    let verb = match outcome {
        Outcome::Running if tool.waiting == Some(true) => waiting_verb(forms[0]).into(),
        Outcome::Running => forms[0].into(),
        Outcome::Complete | Outcome::Background | Outcome::Left => forms[1].into(),
        _ => forms[2].into(),
    };
    let (target, code, hint) = target(tool, kind, &visual, beside.folder);
    Action {
        target: target.filter(|target| !target.is_empty()),
        code,
        hint,
        ..said(verb)
    }
}

fn artifact_forms(visual: &Visual) -> Option<Forms> {
    (visual.mark == Mark::Artifact)
        .then(|| of_artifact(&visual.title))
        .flatten()
}

type Target = (Option<SharedString>, bool, Option<SharedString>);

/// What a call acts on, whether that is code, and all of it (`liveTarget`).
fn target(tool: &Tool, kind: Kind, visual: &Visual, folder: Option<&str>) -> Target {
    let detail = || filled(tool.detail.as_ref());
    let command = || match &tool.command {
        None => (detail(), false, None),
        Some(command) => {
            let named = command::named(command).into();
            (Some(named), true, Some(command.clone()))
        }
    };
    let seen = || match visual.code {
        // A command that only looks and names nothing it looked at still shows itself.
        true => command(),
        false => (visual.detail.clone(), true, visual.hint.clone()),
    };
    match kind {
        Kind::Command | Kind::Background => command(),
        Kind::Read | Kind::Edit | Kind::Image | Kind::Folder | Kind::Git => seen(),
        Kind::Files if tool.looks().is_some() => seen(),
        Kind::Files => match filled(tool.query.as_ref()) {
            Some(query) => (Some(query), true, visual.hint.clone()),
            None => {
                let path = filled(tool.path.as_ref());
                let within = path.as_ref().map(|path| short_path(path, folder).into());
                (within, true, path)
            }
        },
        Kind::Search => (tool.query.clone(), false, None),
        Kind::Browse => (visual.detail.clone(), false, visual.detail.clone()),
        Kind::Agent | Kind::BackgroundAgent => {
            let names = |running: bool| -> Vec<&str> {
                let agents = tool.agents.iter();
                let agents =
                    agents.filter(|agent| !running || agent.status == ActivityStatus::Running);
                agents.map(|agent| agent.name.as_ref()).collect()
            };
            let running = names(true);
            let names = if running.is_empty() {
                names(false)
            } else {
                running
            };
            (Some(names.join(", ").into()), false, None)
        }
        Kind::Message | Kind::Received => (detail(), false, None),
        Kind::Skill => {
            let name = tool.name.strip_prefix("Skill: ");
            (name.map(|name| name.to_owned().into()), false, None)
        }
        Kind::Hook => (Some(tool.name.clone()), false, None),
        Kind::HookContext => (visual.detail.clone(), true, None),
        Kind::Generated => (None, false, visual.detail.clone()),
        Kind::Artifact => (visual.detail.clone(), false, None),
        Kind::Rest => (detail(), false, detail()),
        Kind::Directory => (None, false, None),
        Kind::Tool => {
            // An artifact call names its artifact, those of the claude-artifacts MCP server too.
            if artifact_forms(visual).is_some() {
                return (detail(), false, None);
            }
            if let Some(connected) = connected(tool) {
                let server = connected.server.map(|server| server.to_owned().into());
                return (Some(connected.name.to_owned().into()), false, server);
            }
            match visual.mark {
                // The workflow, or the chat it starts.
                Mark::Workflow | Mark::Chat => (detail(), false, None),
                Mark::ToolSearch => (tool.query.clone(), false, None),
                mark if of_mark(mark).or(of_name(&tool.name)).is_some() => (None, false, None),
                _ => (Some(visual.title.clone()), false, None),
            }
        }
    }
}
