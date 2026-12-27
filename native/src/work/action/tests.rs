use super::*;
use crate::model::{Agent, Category, Fact};

fn tool(name: &'static str) -> Tool {
    Tool {
        id: "t".into(),
        name: name.into(),
        status: ActivityStatus::Complete,
        ..Tool::default()
    }
}

fn doing(name: &'static str, operation: &'static str) -> Tool {
    Tool {
        operation: Some(operation.into()),
        ..tool(name)
    }
}

fn within(tool: &Tool, outcome: Outcome) -> Action {
    let beside = Beside {
        folder: Some("/repo"),
        ..Beside::default()
    };
    action(tool, outcome, &beside)
}

/// Its verb and its target.
fn said(tool: &Tool, outcome: Outcome) -> (String, String) {
    let action = within(tool, outcome);
    let target = action.target.unwrap_or_default();
    (action.verb.to_string(), target.to_string())
}

fn says(tool: &Tool, outcome: Outcome, verb: &str, target: &str) {
    assert_eq!(said(tool, outcome), (verb.into(), target.into()));
}

use Outcome::{Background, Complete, Error, Running, Unknown};

#[test]
fn a_call_says_what_it_does_did_or_was() {
    let command = Tool {
        command: Some("npm test -- --run\necho done".into()),
        detail: Some("Run the tests".into()),
        ..doing("Run command", "command")
    };
    let running = within(&command, Running);
    assert_eq!(
        running,
        Action {
            mark: Mark::Test,
            verb: "Running".into(),
            target: Some("npm test -- --run …".into()),
            code: true,
            hint: Some("npm test -- --run\necho done".into()),
            next: None,
        }
    );
    assert_eq!(within(&command, Complete).verb, "Ran");
    // One that did not finish is named without claiming that it ran.
    assert_eq!(within(&command, Error).verb, "Command");
    let at = |path: &'static str, of: Tool| Tool {
        path: Some(path.into()),
        ..of
    };
    let image = at("/repo/screens/home.png", doing("View image", "viewImage"));
    says(&image, Running, "Viewing", "screens/home.png");
    let read = at("/repo/src/app.ts", doing("Read", "read"));
    says(&read, Running, "Reading", "src/app.ts");
    assert_eq!(within(&read, Running).mark, Mark::Code);
    let write = at("/a.ts", doing("Write", "edit"));
    says(&write, Complete, "Wrote", "/a.ts");
    let asked = |query: &'static str, of: Tool| Tool {
        query: Some(query.into()),
        ..of
    };
    let grep = asked("TODO", doing("Search file contents", "grep"));
    says(&grep, Running, "Searching for", "TODO");
    assert!(within(&grep, Running).code);
    let glob = asked("**/*.ts", doing("Find files", "glob"));
    says(&glob, Running, "Finding files matching", "**/*.ts");
    let list = at("/repo/src", doing("List files", "glob"));
    says(&list, Complete, "Listed", "src");
    let web = Tool {
        category: Category::Search,
        ..asked("svelte", tool("Web search"))
    };
    says(&web, Running, "Searching the web for", "svelte");
    let agent = |name: &'static str, status| Agent {
        name: name.into(),
        status,
        ..Agent::default()
    };
    let agents = Tool {
        category: Category::Agent,
        agents: vec![
            agent("Reader", ActivityStatus::Complete),
            agent("Writer", ActivityStatus::Running),
        ],
        ..tool("Sub-agents")
    };
    says(&agents, Running, "Working with", "Writer");
    let of = |category, name| Tool {
        category,
        ..tool(name)
    };
    let skill = of(Category::Skill, "Skill: review");
    says(&skill, Complete, "Used skill", "review");
    let hook = of(Category::Hook, "PreToolUse hook");
    says(&hook, Running, "Running", "PreToolUse hook");
    let mcp = tool("mcp__docs__search");
    says(&mcp, Running, "Using", "search");
    assert_eq!(within(&mcp, Running).hint.unwrap(), "docs");
    says(&tool("TodoWrite"), Running, "Updating the plan", "");
    says(
        &tool("AskUserQuestion"),
        Running,
        "Waiting for your answer",
        "",
    );
    says(&tool("Legacy tool"), Running, "Using", "Legacy tool");
    let server = Tool {
        command: Some("npm run dev".into()),
        background: Some(true),
        ..tool("Run command")
    };
    says(
        &server,
        Background,
        "Started in the background",
        "npm run dev",
    );
    let drawn = Tool {
        facts: vec![Fact {
            label: "Prompt".into(),
            value: "A lighthouse at dusk".into(),
        }],
        ..doing("Generate image", "generateImage")
    };
    says(&drawn, Running, "Generating an image", "");
    assert_eq!(
        within(&drawn, Running).hint.unwrap(),
        "A lighthouse at dusk"
    );
    says(&drawn, Error, "Image generation", "");
}

#[test]
fn a_command_that_only_looks_says_what_it_looks_at() {
    let ran = |name: &'static str, operation: &'static str, command: &'static str| Tool {
        command: Some(command.into()),
        command_run: Some(true),
        ..doing(name, operation)
    };
    let read = ran(
        "Run command",
        "command",
        "cd /repo && sed -n '95,330p' native/src/chat/items.rs",
    );
    says(&read, Running, "Reading", "…/chat/items.rs 95–330");
    assert_eq!(
        within(&read, Running).hint.unwrap(),
        "native/src/chat/items.rs 95–330"
    );
    let search = ran(
        "Run command",
        "command",
        "grep -rn \"fn main\" src | head -5",
    );
    says(&search, Complete, "Searched for", "\"fn main\" in src");
    says(
        &ran("List files", "glob", "ls -la"),
        Error,
        "Listing of",
        "repo",
    );
    let git = ran("Run command", "command", "git diff --stat main");
    says(&git, Running, "Checking", "git diff main");
    // Codex calls it a list for the last thing of several it does.
    let both = ran("List files", "glob", "cat a.rs; ls src");
    says(&both, Complete, "Read", "a.rs, src");
    let build = ran(
        "Run command",
        "command",
        "cd /repo/native && cargo build | tail -5",
    );
    says(&build, Running, "Running", "cargo build | tail -5");
}

#[test]
fn a_question_still_written_says_so() {
    let asking = tool("mcp__agent_studio__studio_ask_user");
    let beside = Beside {
        writing: true,
        ..Beside::default()
    };
    let written = action(&asking, Running, &beside);
    assert_eq!(written.verb, "Writing a question");
    assert_eq!(
        action(&asking, Complete, &beside).verb,
        "Received your answer"
    );
}

#[test]
fn agent_studios_own_calls_say_what_they_are_for() {
    let detailed = |detail: &'static str, of: Tool| Tool {
        detail: Some(detail.into()),
        ..of
    };
    let chat = "the chat \"Chunk benchmark\" (id 3f2a91c0)";
    let received = detailed(chat, doing("Message from another chat", "receivedMessage"));
    says(&received, Complete, "Received a message from", chat);
    let sent = detailed("Fix inventory UI", doing("Message a chat", "sendMessage"));
    says(&sent, Complete, "Messaged", "Fix inventory UI");
    let stop = doing("Stop a chat's programs", "pc");
    says(&stop, Running, "Stopping a chat's programs", "");
    let wait = doing("Wait for a workflow run", "workflowWait");
    says(&wait, Running, "Waiting for a workflow run", "");
    says(&wait, Complete, "Waited for a workflow run", "");
    let save = detailed("Quarter logs", doing("Save a workflow", "workflow"));
    says(&save, Complete, "Saved the workflow", "Quarter logs");
    let start = detailed("Review of the diff", doing("Start a chat", "chat"));
    says(&start, Running, "Starting the chat", "Review of the diff");
    says(&start, Complete, "Started the chat", "Review of the diff");
    let chats = doing("Wait for chats", "chatWait");
    says(&chats, Running, "Waiting for its chats", "");
    let publish = detailed("Report", doing("Artifact", "artifact:publish"));
    says(&publish, Running, "Publishing", "Report");
    let pin = detailed("Report", doing("Artifact", "artifact:pin"));
    says(&pin, Complete, "Pinned", "Report");
}

#[test]
fn a_call_held_back_waits_in_a_form_for_every_running_one() {
    let image = Tool {
        path: Some("/repo/review/s2.jpg".into()),
        waiting: Some(true),
        ..doing("View image", "viewImage")
    };
    says(&image, Running, "Waiting to view", "review/s2.jpg");
    // Once it ended, or its reply did, it reads as any other.
    assert_eq!(within(&image, Complete).verb, "Viewed");
    assert_eq!(within(&image, Unknown).verb, "Image");
    let kinds = [
        Kind::Hook,
        Kind::HookContext,
        Kind::Read,
        Kind::Edit,
        Kind::Files,
        Kind::Folder,
        Kind::Git,
        Kind::Command,
        Kind::Search,
        Kind::Browse,
        Kind::Agent,
        Kind::Background,
        Kind::BackgroundAgent,
        Kind::Message,
        Kind::Received,
        Kind::Directory,
        Kind::Skill,
        Kind::Image,
        Kind::Generated,
        Kind::Artifact,
        Kind::Rest,
        Kind::Tool,
    ];
    let artifacts = [
        "List artifacts",
        "Choose artifact type",
        "Read artifact file",
        "Delete artifact",
        "Pin artifact",
        "Unpin artifact",
        "Reply to comment",
        "Resolve comment",
        "Write artifact data",
    ];
    let names = [
        "Write",
        "Find files",
        "EnterPlanMode",
        "ExitPlanMode",
        "Check the computer",
        "Reserve the computer",
        "Wait for the computer",
        "Release the computer",
        "Stop a chat's programs",
        "Save a workflow",
        "Run a workflow",
        "Wait for chats",
        "List started chats",
        "Read the time report",
        "List chats with their time",
    ];
    let marks = [
        Mark::Monitor,
        Mark::Plan,
        Mark::Question,
        Mark::Chart,
        Mark::WaitTasks,
        Mark::Workflow,
        Mark::ToolSearch,
    ];
    let forms = kinds.map(of_kind).into_iter();
    let forms = forms.chain(artifacts.map(|title| of_artifact(title).unwrap()));
    let forms = forms.chain(names.map(|name| of_name(name).unwrap()));
    for form in forms.chain(marks.map(|mark| of_mark(mark).unwrap())) {
        let waiting = waiting_verb(form[0]);
        assert!(waiting.starts_with("Waiting "), "{waiting}");
        if !form[0].starts_with("Waiting") {
            let rest = waiting.strip_prefix("Waiting to ").unwrap();
            assert!(
                rest.starts_with(|c: char| c.is_ascii_lowercase()),
                "{waiting}"
            );
        }
    }
}

#[test]
fn an_agent_reads_where_time_went_under_the_icon_of_the_report() {
    let read = doing("Read the time report", "timeReport");
    says(&read, Running, "Reading the time report", "");
    says(&read, Complete, "Read the time report", "");
    assert_eq!(within(&read, Running).mark, Mark::TimeReport);
    let list = doing("List chats with their time", "timeReport");
    says(&list, Complete, "Listed chats with their time", "");
}

#[test]
fn a_rest_is_named_by_its_end_with_the_day_once_that_is_another() {
    use chrono::{Local, TimeZone};
    format::set_locale("en-US");
    let at = |day, hour, minute| {
        let time = Local.with_ymd_and_hms(2026, 12, day, hour, minute, 0);
        time.earliest().unwrap().timestamp_millis()
    };
    let plain = |text: String| text.replace('\u{202f}', " ");
    let now = at(16, 16, 0);
    let until = at(16, 16, 20);
    assert_eq!(plain(resting(until, now)), "Resting until 4:20 PM");
    assert_eq!(resting(until, until), "Resting");
    assert_eq!(plain(time_beside(at(17, 4, 20), now)), "Thursday 4:20 AM");
    assert_eq!(plain(time_beside(at(30, 4, 20), now)), "Dec 30 4:20 AM");
    let rest = Tool {
        until: Some(until as u64),
        detail: Some("Check again".into()),
        ..doing("Rest", "rest")
    };
    let beside = Beside {
        now,
        ..Beside::default()
    };
    let running = action(&rest, Running, &beside);
    assert_eq!(plain(running.verb.to_string()), "Resting until 4:20 PM");
    assert_eq!(running.next.unwrap(), "Check again");
    says(&rest, Complete, "Rested", "Check again");
}
