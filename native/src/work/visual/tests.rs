use super::*;
use crate::{
    assets,
    model::{Fact, message::Link},
};

fn tool(name: &'static str) -> Tool {
    Tool {
        id: "claude:t".into(),
        name: name.into(),
        ..Tool::default()
    }
}

fn doing(name: &'static str, operation: &'static str) -> Tool {
    Tool {
        operation: Some(operation.into()),
        ..tool(name)
    }
}

fn seen(tool: &Tool) -> Visual {
    visual(tool, None, false)
}

/// Its icon, its title and what stands under it.
fn shown(visual: &Visual) -> (Mark, &str, &str) {
    let detail = visual.detail.as_deref().unwrap_or_default();
    (visual.mark, &visual.title, detail)
}

#[test]
fn a_command_shows_under_its_description_or_as_code() {
    let command = |command: &'static str| Tool {
        command: Some(command.into()),
        ..tool("Run command")
    };
    let described = Tool {
        detail: Some("Show working tree".into()),
        ..command("git status")
    };
    let visual = seen(&described);
    assert_eq!(
        shown(&visual),
        (Mark::Git, "Show working tree", "git status")
    );
    assert!(!visual.code);
    let visual = seen(&command("npm test\nnpm run build"));
    assert_eq!(shown(&visual), (Mark::Test, "npm test …", ""));
    assert!(visual.code);
    assert_eq!(visual.hint.unwrap(), "npm test\nnpm run build");
    // Older calls recorded no command.
    let older = Tool {
        command_run: Some(true),
        detail: Some("Run unit tests".into()),
        ..tool("Run command")
    };
    assert_eq!(shown(&seen(&older)), (Mark::Terminal, "Run unit tests", ""));
}

#[test]
fn files_searches_images_and_edits_have_icons_of_their_own() {
    let at = |path: &'static str, of: Tool| Tool {
        path: Some(path.into()),
        ..of
    };
    let read = at(r"C:\Projects\studio\src\app.ts", doing("Read", "read"));
    let visual = visual(&read, Some(r"C:\Projects\studio"), false);
    assert_eq!(shown(&visual), (Mark::Code, "Read", "src/app.ts"));
    assert_eq!(visual.hint.unwrap(), r"C:\Projects\studio\src\app.ts");
    assert_eq!(
        seen(&at("/notes.txt", doing("Read", "read"))).mark,
        Mark::File
    );
    let shot = at("/tmp/shot.png", doing("View image", "viewImage"));
    assert_eq!(
        shown(&seen(&shot)),
        (Mark::Image, "View image", "/tmp/shot.png")
    );
    let edit = at("/a.ts", doing("Edit", "edit"));
    assert_eq!(seen(&edit).mark, Mark::Edit);
    assert_eq!(super::visual(&edit, None, true).mark, Mark::NewFile);
    let codex = Tool {
        facts: vec![Fact {
            label: "Files".into(),
            value: "/r/a.ts\n/r/b.ts".into(),
        }],
        ..doing("Edit files", "edit")
    };
    let of_both = super::visual(&codex, Some("/r"), false);
    assert_eq!(shown(&of_both).2, "a.ts and 1 more");
    let grep = Tool {
        query: Some("applyRunEvent".into()),
        path: Some("src".into()),
        ..doing("Search file contents", "grep")
    };
    let grep = seen(&grep);
    assert_eq!(shown(&grep).0, Mark::Grep);
    assert_eq!(grep.hint.unwrap(), "applyRunEvent in src");
    assert_eq!(seen(&doing("Find files", "glob")).mark, Mark::FindFiles);
    let web = Tool {
        category: Category::Search,
        query: Some("svelte runes".into()),
        ..tool("Web search")
    };
    assert_eq!(
        shown(&seen(&web)),
        (Mark::Web, "Web search", "svelte runes")
    );
    let page = Tool {
        sources: vec![Link {
            title: "Docs".into(),
            url: "https://example.com".into(),
        }],
        name: "Open web page".into(),
        ..web
    };
    assert_eq!(shown(&seen(&page)).2, "https://example.com");
}

#[test]
fn connected_and_own_tools_go_by_what_they_are() {
    let shot = seen(&tool("mcp__chrome-devtools__take_screenshot"));
    assert_eq!(
        shown(&shot),
        (Mark::Screenshot, "take_screenshot", "chrome-devtools")
    );
    assert_eq!(
        seen(&tool("mcp__Claude_Browser__navigate")).mark,
        Mark::Browser
    );
    let codex = Tool {
        facts: vec![Fact {
            label: "Connection".into(),
            value: "docs".into(),
        }],
        ..tool("Connected tool: search")
    };
    assert_eq!(shown(&seen(&codex)), (Mark::Plug, "search", "docs"));
    let of = |category, name| {
        let tool = Tool {
            category,
            ..tool(name)
        };
        seen(&tool).mark
    };
    assert_eq!(of(Category::Agent, "Sub-agents"), Mark::Agent);
    assert_eq!(of(Category::Hook, "PreToolUse hook"), Mark::Hook);
    assert_eq!(
        seen(&tool("Wait for background tasks")).mark,
        Mark::WaitTasks
    );
    // Agent Studio's own, from Claude's server or as Codex's dynamic tools.
    for name in ["mcp__agent_studio__send_files", "send_files"] {
        assert_eq!(shown(&seen(&tool(name))), (Mark::Image, "Send files", ""));
    }
    for name in ["mcp__agent_studio__compare_files", "compare_files"] {
        let visual = seen(&tool(name));
        assert_eq!(shown(&visual), (Mark::Compare, "Compare files", ""));
    }
    assert_eq!(seen(&tool("Legacy tool")).mark, Mark::Tool);
    assert_eq!(connected(&tool("Bash")), None);
    assert_eq!(connected(&tool("mcp____x")), None);
    let publish = doing("Artifact", "artifact:publish");
    assert_eq!(shown(&seen(&publish)).1, "Publish artifact");
    assert!(publishes_artifact(&publish));
    let server = doing("mcp__claude-artifacts__publish_version", "artifact:publish");
    assert_eq!(shown(&seen(&server)).1, "Publish artifact");
    assert!(publishes_artifact(&server));
    let unknown = tool("mcp__claude-artifacts__guide");
    assert_eq!(
        shown(&seen(&unknown)),
        (Mark::Plug, "guide", "claude-artifacts")
    );
}

#[test]
fn each_edited_file_has_the_icon_of_its_type() {
    let cases = [
        ("src/lib/theme.css", Mark::Style),
        ("src/lib/styles.scss", Mark::Style),
        ("src/app.html", Mark::Markup),
        ("static/page.xml", Mark::Markup),
        ("src/lib/components/FileChanges.svelte", Mark::Component),
        ("web/App.tsx", Mark::Component),
        ("src/lib/tool-presentation.ts", Mark::Code),
        ("src-tauri/src/lib.rs", Mark::Code),
        ("scripts/brand-icons.mjs", Mark::Code),
        ("src/lib/file-changes.test.ts", Mark::Test),
        ("tests/file-changes.spec.ts", Mark::Test),
        ("runner_test.go", Mark::Test),
        ("test_menu.py", Mark::Test),
        ("package.json", Mark::Data),
        ("package-lock.json", Mark::Lock),
        ("pnpm-lock.yaml", Mark::Lock),
        ("src-tauri/Cargo.lock", Mark::Lock),
        ("src-tauri/Cargo.toml", Mark::Config),
        (".github/workflows/release.yml", Mark::Config),
        (".env.production", Mark::Config),
        (".prettierrc", Mark::Config),
        ("scripts/vps/install.sh", Mark::Shell),
        ("scripts/start-windows.ps1", Mark::Shell),
        ("relay/Dockerfile", Mark::Container),
        ("compose.yaml", Mark::Container),
        (".gitattributes", Mark::Git),
        ("Makefile", Mark::Build),
        ("docs/CAPABILITIES.md", Mark::File),
        ("LICENSE", Mark::File),
        ("notes.unknown", Mark::File),
        ("static/favicon.svg", Mark::Image),
        ("artifacts/file-changes.png", Mark::Image),
        ("analysis.ipynb", Mark::Notebook),
        ("db/schema.sql", Mark::Database),
        ("data/report.csv", Mark::Spreadsheet),
        ("static/fonts/Geist.woff2", Mark::Font),
        ("release/installer.zip", Mark::Archive),
        ("docs/demo.mp4", Mark::Media),
        ("target/debug/studio.exe", Mark::Binary),
        (r"C:\Projects\studio\src\lib\Theme.CSS", Mark::Style),
        ("unlock.ts", Mark::Code),
    ];
    for (path, mark) in cases {
        assert_eq!(file_mark(path), mark, "{path}");
    }
}

#[test]
fn a_file_is_colored_by_its_extension() {
    assert_eq!(file_language("src/lib/activity.ts"), Some("typescript"));
    assert_eq!(file_language("src-tauri/src/lib.rs"), Some("rust"));
    assert_eq!(file_language(r"C:\x\Component.svelte"), Some("xml"));
    assert_eq!(file_language("Makefile"), Some("makefile"));
    assert_eq!(file_language("notes.unknown"), None);
    assert_eq!(file_language(""), None);
}

#[test]
fn every_mark_has_its_drawing() {
    use Mark::*;
    let all = [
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
        Component,
        Markup,
        Style,
        Data,
        Config,
        Shell,
        Database,
        Spreadsheet,
        Font,
        Archive,
        Lock,
        Media,
        Binary,
        FindFiles,
        Grep,
        Web,
        Page,
        Skill,
        Agent,
        Message,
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
        Background,
        Rest,
        Tool,
    ];
    for mark in all.into_iter().filter(|mark| *mark != Git) {
        assert!(assets::has_icon(mark.icon()), "{mark:?}");
    }
}
