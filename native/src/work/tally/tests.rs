use super::*;
use crate::model::Agent;

fn named(name: &'static str) -> Tool {
    Tool {
        name: name.into(),
        ..Tool::default()
    }
}

fn doing(name: &'static str, operation: &'static str) -> Tool {
    Tool {
        operation: Some(operation.into()),
        ..named(name)
    }
}

fn of(category: Category, tool: Tool) -> Tool {
    Tool { category, ..tool }
}

#[test]
fn a_reported_file_operation_goes_before_the_command_that_did_it() {
    let read = Tool {
        command_run: Some(true),
        ..of(Category::Skill, doing("Read skill file", "read"))
    };
    assert_eq!(Kind::of(&read), Kind::Read);
    assert_eq!(
        Kind::of(&of(Category::Skill, named("Skill: review"))),
        Kind::Skill
    );
    let generic = Tool {
        detail: Some("Edit files and run commands".into()),
        path: Some("/fixture/app.ts".into()),
        ..named("Unknown tool")
    };
    assert_eq!(Kind::of(&generic), Kind::Tool);
}

#[test]
fn a_call_is_of_the_kind_it_reports() {
    for (tool, kind) in [
        (doing("Write", "edit"), Kind::Edit),
        (named("Bash"), Kind::Command),
        (named("Run command"), Kind::Command),
        (doing("Search file contents", "grep"), Kind::Files),
        (doing("List files", "glob"), Kind::Files),
        (of(Category::Search, named("Web search")), Kind::Search),
        (of(Category::Search, named("Open web page")), Kind::Browse),
        (named("View image"), Kind::Image),
        (doing("View image", "viewImage"), Kind::Image),
        (doing("Generate image", "generateImage"), Kind::Generated),
        (named("Connected tool: lookup"), Kind::Tool),
        (of(Category::Hook, named("PreToolUse hook")), Kind::Hook),
        (
            of(Category::Hook, doing("Hook context", "hookContext")),
            Kind::HookContext,
        ),
        (
            doing("Message from another chat", "receivedMessage"),
            Kind::Received,
        ),
        (doing("Message a chat", "sendMessage"), Kind::Message),
        (doing("List agents", "listAgents"), Kind::Directory),
        (doing("Artifact", "artifact:publish"), Kind::Artifact),
    ] {
        assert_eq!(Kind::of(&tool), kind, "{}", tool.name);
    }
}

#[test]
fn a_command_goes_by_all_it_does() {
    let ran = |command: &'static str| Tool {
        command: Some(command.into()),
        command_run: Some(true),
        ..doing("Read file", "read")
    };
    for (command, kind) in [
        ("cd /repo && cat a.rs", Kind::Read),
        ("rg foo", Kind::Files),
        ("ls src; pwd", Kind::Folder),
        ("git log --oneline", Kind::Git),
        ("git push", Kind::Command),
        ("npm run build; cat out.log", Kind::Command),
    ] {
        assert_eq!(Kind::of(&ran(command)), kind, "{command}");
    }
    let watch = Tool {
        name: "Monitor".into(),
        operation: Some("monitor".into()),
        ..ran("tail -f out.log")
    };
    assert_ne!(Kind::of(&watch), Kind::Read);
}

#[test]
fn a_launch_into_the_background_is_told_from_work_the_reply_waits_on() {
    let mut run = named("Bash");
    run.background = Some(true);
    assert_eq!(Kind::of(&run), Kind::Background);
    let agent = |background| Agent {
        background: Some(background),
        ..Agent::default()
    };
    let agents = |agents| Tool {
        agents,
        ..of(Category::Agent, named("Sub-agents"))
    };
    let both = agents(vec![agent(true), agent(false)]);
    assert_eq!(Kind::of(&both), Kind::Agent);
    assert_eq!(Kind::of(&agents(vec![agent(true)])), Kind::BackgroundAgent);
}
