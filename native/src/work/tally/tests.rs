use super::*;
use crate::model::{Agent, Fact};

fn tool(id: &str) -> Tool {
    Tool {
        id: id.to_owned().into(),
        name: "Read".into(),
        status: ActivityStatus::Complete,
        ..Tool::default()
    }
}

fn named(id: &str, name: &'static str) -> Tool {
    Tool {
        name: name.into(),
        ..tool(id)
    }
}

fn doing(id: &str, name: &'static str, operation: &'static str) -> Tool {
    Tool {
        operation: Some(operation.into()),
        ..named(id, name)
    }
}

fn at(path: &str, of: Tool) -> Tool {
    Tool {
        path: Some(path.to_owned().into()),
        ..of
    }
}

fn with(status: ActivityStatus, of: Tool) -> Tool {
    Tool { status, ..of }
}

fn told(label: &'static str, value: &'static str, mut of: Tool) -> Tool {
    of.facts.push(Fact {
        label: label.into(),
        value: value.into(),
    });
    of
}

/// What `calls` come to among `all` of their reply's.
fn among(calls: &[Tool], all: &[Tool], reply: Status) -> Summary {
    // Counted in two parts, as a group whose last calls may still change is.
    let (settled, loose) = calls.split_at(calls.len() / 2);
    let settled = Tally::of(settled.iter().enumerate());
    let loose = loose.iter().enumerate();
    let loose = Tally::of(loose.map(|(at, tool)| (at + calls.len() / 2, tool)));
    Summary::of(&[&loose, &settled], reply, |id| {
        let own = all
            .iter()
            .filter(|tool| tool.parent_id.as_deref() == Some(id));
        ChildCalls::of(own)
    })
}

fn summary(calls: &[Tool], reply: Status) -> Summary {
    among(calls, calls, reply)
}

fn label(calls: &[Tool]) -> String {
    summary(calls, Status::Complete).label()
}

const RUNNING: ActivityStatus = ActivityStatus::Running;
const FAILED: ActivityStatus = ActivityStatus::Error;

#[test]
fn a_reported_file_operation_counts_before_the_command_that_did_it() {
    let read = Tool {
        category: Category::Skill,
        command_run: Some(true),
        ..doing("read", "Read skill file", "read")
    };
    assert_eq!(label(&[read]), "Read 1 file");
    let skill = Tool {
        category: Category::Skill,
        ..named("skill", "Skill: review")
    };
    assert_eq!(label(&[skill]), "Used 1 skill");
    let generic = Tool {
        detail: Some("Edit files and run commands".into()),
        ..at("/fixture/app.ts", named("generic", "Unknown tool"))
    };
    assert_eq!(label(&[generic]), "Used 1 tool");
}

#[test]
fn each_kind_of_action_counts_in_the_order_it_was_first_seen() {
    let (one, two) = (
        doing("edit1", "Edit", "edit"),
        doing("edit2", "Write", "edit"),
    );
    let run = named("run", "Bash");
    let running = [one.clone(), two.clone(), with(RUNNING, run.clone())];
    let now = summary(&running, Status::Running);
    assert_eq!(now.label(), "Editing 2 files and running 1 command");
    assert!(now.running && now.issue.is_none());
    let done = [one, two, run, tool("read")];
    assert_eq!(label(&done[..3]), "Edited 2 files and ran 1 command");
    assert_eq!(
        label(&done),
        "Edited 2 files, ran 1 command, and read 1 file"
    );
    assert_eq!(label(&[]), "");
}

#[test]
fn a_file_counts_once_however_often_it_was_read_or_edited() {
    let read = |id: &str| doing(id, "Read", "read");
    let edit = |id: &str| doing(id, "Edit", "edit");
    let calls = [
        at(r"C:\fixture\app.ts", read("app")),
        at("c:/fixture/app.ts", read("app-again")),
        at(r"C:\fixture\menu.ts", read("menu")),
        // Without a path it cannot be told from another.
        read("unnamed"),
        told(
            "Files",
            "C:\\fixture\\app.ts\nC:\\fixture\\tests.ts",
            doing("patch", "Edit files", "edit"),
        ),
        at(r"C:\fixture\app.ts", edit("edit1")),
        at(r"C:\fixture\app.ts", edit("edit2")),
    ];
    assert_eq!(label(&calls), "Read 3 files and edited 2 files");
    let skill = told("Also read", "README.md", at("/f/SKILL.md", read("skill")));
    assert_eq!(label(&[skill]), "Read 2 files");
    let again = [
        at("/fixture/app.ts", edit("first")),
        with(RUNNING, at("/fixture/app.ts", edit("again"))),
    ];
    let now = summary(&again, Status::Running);
    assert_eq!(now.label(), "Editing 1 file");
}

#[test]
fn every_other_call_counts_for_itself() {
    let searches = |id| Tool {
        category: Category::Search,
        ..named(id, "Web search")
    };
    let calls = [
        named("one", "Run command"),
        named("two", "Run command"),
        named("three", "Run command"),
        doing("grep", "Search file contents", "grep"),
        doing("list", "List files", "glob"),
        searches("web1"),
        searches("web2"),
        Tool {
            name: "Open web page".into(),
            ..searches("page")
        },
        named("image", "View image"),
        named("mcp1", "Connected tool: lookup"),
        named("mcp2", "Connected tool: lookup"),
    ];
    assert_eq!(
        label(&calls),
        "Ran 3 commands, ran 2 file searches, ran 2 web searches, opened 1 web page, \
         viewed 1 image, and used 2 tools"
    );
    let hook = |of| Tool {
        category: Category::Hook,
        ..of
    };
    let hooks = [
        hook(named("hook", "PreToolUse hook")),
        hook(doing("context", "Hook context", "hookContext")),
    ];
    assert_eq!(label(&hooks), "Ran 1 hook and received context from 1 hook");
    let drawn = |id| doing(id, "Generate image", "generateImage");
    let images = [
        drawn("a"),
        drawn("b"),
        doing("shot", "View image", "viewImage"),
    ];
    assert_eq!(label(&images), "Generated 2 images and viewed 1 image");
    let messages = [
        doing("in", "Message from another chat", "receivedMessage"),
        doing("out", "Message a chat", "sendMessage"),
    ];
    assert_eq!(
        label(&messages),
        "Received 1 agent message and sent 1 agent message"
    );
    let publish = |id| {
        told(
            "Link",
            "https://claude.ai/a",
            doing(id, "Artifact", "artifact:publish"),
        )
    };
    assert_eq!(
        label(&[publish("p1"), publish("p2")]),
        "Published 1 artifact"
    );
}

#[test]
fn a_group_has_the_icon_its_first_kind_shares() {
    let command = |id: &str, text: &'static str| Tool {
        command: Some(text.into()),
        ..named(id, "Run command")
    };
    let mark = |calls: &[Tool]| summary(calls, Status::Complete).mark;
    let git = [command("a", "git status"), command("b", "git diff")];
    assert_eq!(mark(&git), Mark::Git);
    let mixed = [command("a", "git status"), command("b", "npm test")];
    assert_eq!(mark(&mixed), Mark::Terminal);
    let shot = doing("shot", "View image", "viewImage");
    assert_eq!(mark(&[command("a", "npm test"), shot]), Mark::Test);
    let reads = [at("/a.ts", tool("r")), at("/b.md", tool("s"))];
    assert_eq!(mark(&reads), Mark::File);
    assert_eq!(mark(&[]), Mark::Tool);
}

#[test]
fn sub_agents_count_once_apart_from_messages_and_lists() {
    let agent = |id: &'static str, agent_id: Option<&'static str>| Agent {
        id: id.into(),
        agent_id: agent_id.map(Into::into),
        status: ActivityStatus::Complete,
        ..Agent::default()
    };
    let agents = Tool {
        category: Category::Agent,
        agents: vec![
            agent("first-call", Some("same-child")),
            agent("resume-call", Some("same-child")),
            agent("writer", None),
        ],
        ..named("agents", "Sub-agents")
    };
    let calls = [
        agents,
        doing("m1", "Message agent", "sendMessage"),
        doing("m2", "Message agent", "sendMessage"),
        doing("list", "List agents", "listAgents"),
    ];
    let found = summary(&calls, Status::Complete);
    assert_eq!(
        found.label(),
        "Worked with 2 sub-agents, sent 2 agent messages, and checked 1 agent list"
    );
    assert_eq!(found.mark, Mark::Agent);
}

#[test]
fn a_failure_shows_beside_running_work_and_nothing_is_said_done_that_may_not_be() {
    let failed = with(FAILED, named("bad", "Edit"));
    let running = with(RUNNING, named("run", "Run command"));
    let found = summary(&[failed, running.clone()], Status::Running);
    assert_eq!(
        found.parts,
        [
            Part {
                text: "Edits to 1 file".into(),
                failed: Some(Outcome::Error),
            },
            Part {
                text: " and 1 command".into(),
                failed: None,
            }
        ]
    );
    assert!(found.running && found.unfinished.is_none());
    assert_eq!(found.issue, Some(Outcome::Error));
    let reads = [with(FAILED, tool("read")), tool("again")];
    assert_eq!(label(&reads), "Reads of 2 files");
    let calls = [running];
    for (reply, outcome) in [
        (Status::Complete, Outcome::Unknown),
        (Status::Cancelled, Outcome::Cancelled),
    ] {
        let found = summary(&calls, reply);
        assert_eq!(found.label(), "1 command");
        assert!(!found.running);
        assert_eq!(
            (found.issue, found.unfinished),
            (Some(outcome), Some(outcome))
        );
    }
}

#[test]
fn only_the_words_of_what_failed_stand_apart() {
    let command = |id: &str, status| with(status, named(id, "Run command"));
    let done = ActivityStatus::Complete;
    let calls = [
        at("a.ts", doing("a", "Read", "read")),
        command("lint", FAILED),
        command("test", done),
        at("b.ts", doing("b", "Read", "read")),
        named("other", "Unknown tool"),
    ];
    let texts = |calls: &[Tool], reply| -> Vec<(String, Option<Outcome>)> {
        let parts = summary(calls, reply).parts.into_iter();
        parts.map(|part| (part.text, part.failed)).collect()
    };
    let plain = |text: &str| (text.to_owned(), None);
    let failed = |text: &str| (text.to_owned(), Some(Outcome::Error));
    assert_eq!(
        texts(&calls, Status::Complete),
        [
            plain("Reads of 2 files, "),
            failed("2 commands"),
            plain(", and 1 tool"),
        ]
    );
    let edit = with(FAILED, doing("edit", "Edit", "edit"));
    let blocked = command("push", ActivityStatus::Blocked);
    assert_eq!(
        texts(&[edit, calls[0].clone(), blocked.clone()], Status::Complete),
        [
            failed("Edits to 1 file"),
            plain(", reads of 1 file, and "),
            ("1 command".into(), Some(Outcome::Blocked)),
        ]
    );
    // One with both reads as failed.
    let both = [blocked, command("lint", FAILED)];
    assert_eq!(texts(&both, Status::Complete), [failed("2 commands")]);
    // A stop beside a failure is still told beside the label.
    let stopped = [command("lint", FAILED), command("dev", RUNNING)];
    let found = summary(&stopped, Status::Cancelled);
    assert_eq!(found.unfinished, Some(Outcome::Cancelled));
    assert_eq!(found.parts[0].failed, Some(Outcome::Error));
    assert_eq!(
        texts(&calls[2..], Status::Complete),
        [plain("Ran 1 command, read 1 file, and used 1 tool")]
    );
}

#[test]
fn a_launch_into_the_background_never_keeps_its_group_running() {
    let aside = |of| Tool {
        background: Some(true),
        ..of
    };
    let build = aside(with(RUNNING, named("build", "Run command")));
    let edit = doing("edit", "Edit", "edit");
    let found = summary(&[edit, build.clone()], Status::Running);
    assert_eq!(found.label(), "Edited 1 file and started 1 background task");
    assert!(!found.running && found.issue.is_none());
    let tests = with(RUNNING, named("tests", "Run command"));
    let found = summary(&[build.clone(), tests], Status::Running);
    assert_eq!(
        found.label(),
        "Started 1 background task and running 1 command"
    );
    assert!(found.running);
    assert_eq!(found.mark, Mark::Background);
    // Left running for the user is no issue, and after a stop nobody knows.
    let one = [build.clone()];
    assert_eq!(label(&one), "Started 1 background task");
    let stopped = summary(&one, Status::Cancelled);
    assert_eq!(stopped.label(), "1 background task");
    assert_eq!(stopped.issue, Some(Outcome::Unknown));
    let watch = aside(doing("watch", "Monitor", "monitor"));
    assert_eq!(label(&[build, watch]), "Started 2 background tasks");
    let agent = |id: &'static str, background| Agent {
        id: id.into(),
        status: RUNNING,
        background: Some(background),
        ..Agent::default()
    };
    let agents = |agents| Tool {
        category: Category::Agent,
        agents,
        ..with(RUNNING, named("agents", "Sub-agents"))
    };
    let read = Tool {
        parent_id: Some("reader".into()),
        ..with(RUNNING, tool("child-read"))
    };
    let alone = [agents(vec![agent("reader", true)])];
    let all = [alone[0].clone(), read];
    let found = among(&alone, &all, Status::Running);
    assert_eq!(found.label(), "Started 1 background sub-agent");
    assert!(!found.running, "its own calls run beside the reply with it");
    assert_eq!(found.mark, Mark::Agent);
    let mixed = [agents(vec![agent("reader", true), agent("writer", false)])];
    let found = summary(&mixed, Status::Running);
    assert_eq!(found.label(), "Working with 2 sub-agents");
    assert!(found.running);
}

#[test]
fn a_sub_agent_that_went_on_past_failed_calls_did_not_fail() {
    let holding = |status| {
        [Tool {
            category: Category::Agent,
            agents: vec![Agent {
                id: "child".into(),
                status,
                ..Agent::default()
            }],
            ..named("parent", "Sub-agents")
        }]
    };
    let still = summary(&holding(RUNNING), Status::Complete);
    assert_eq!(still.label(), "1 sub-agent");
    assert_eq!(still.unfinished, Some(Outcome::Unknown));
    let own = |id: &str, status| Tool {
        parent_id: Some("child".into()),
        ..with(status, tool(id))
    };
    let all = |parent: &[Tool; 1]| {
        let calls = [
            own("a", FAILED),
            own("b", FAILED),
            own("c", ActivityStatus::Cancelled),
        ];
        [&parent[..], &calls].concat()
    };
    let parent = holding(ActivityStatus::Complete);
    let found = among(&parent, &all(&parent), Status::Complete);
    assert_eq!(found.label(), "Worked with 1 sub-agent");
    assert_eq!((found.issue, found.unfinished), (None, None));
    assert_eq!(found.children, Some((Outcome::Error, 2)));
    assert_eq!(found.children_label().unwrap(), "2 calls failed");
    let one = Summary {
        children: Some((Outcome::Cancelled, 1)),
        ..found
    };
    assert_eq!(one.children_label().unwrap(), "1 call stopped");
    // Its own failure is the group's, and its calls add nothing to it.
    let parent = holding(FAILED);
    let found = among(&parent, &all(&parent), Status::Complete);
    assert_eq!(found.parts[0].failed, Some(Outcome::Error));
    assert_eq!(found.children, None);
}
