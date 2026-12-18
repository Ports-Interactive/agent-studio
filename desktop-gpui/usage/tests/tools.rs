pub mod common;
use serde_json::json;
use studio_usage::*;

#[test]
fn compare_wrapped_commands_and_hooks_to_v1() {
    let mut input = Vec::new();
    for prefix in [
        "",
        "& ",
        "time env SHOW=1 ",
        "cd /project; printf 'a && b'; ",
        "node fixtures/hooks/input.mjs --scan \r\n",
        "$env:TZ='UTC';timeout 1h ",
    ] {
        for command in [
            "git diff",
            "git grep View",
            "gh api",
            "npm test",
            "npm run test:all",
            "npm ci",
            "pnpm dlx prettier",
            "npx --yes playwright test",
            "npm exec --yes playwright test",
            "pnpm check",
            "bunx tsc",
            "yarn start",
            "npm run lint",
            "pnpm run publish",
            "npm",
            "cargo nextest",
            "cargo build",
            "cargo run",
            "cargo fmt",
            "cargo add",
            "go mod",
            "go test",
            "go build",
            "dotnet test",
            "dotnet build",
            "dotnet run",
            "uv run pytest",
            "python3 -m pip",
            "python -m http.server",
            "mvn test",
            "make",
            "clang-format",
            "podman run",
            "ssh local",
            "curl",
            "Get-ChildItem | Select-Object",
            "Get-Content test.md",
            "sed -i test",
            "rg --files",
            "Remove-Item",
            "New-Item",
            "Move-Item",
            "Set-Content",
            "Get-Process",
            "Start-Sleep",
            "claude",
            "codex",
            "gemini",
            "agy",
            "unknown",
            "",
            "\"C:\\Program Files\\Git\\bin\\git.exe\" status",
            "node --test\necho ok\n",
            "  \n\n",
            "echo \"a;b\"; sudo time command cat notes",
        ] {
            let command = format!("{prefix}{command}");
            input.push((
                json!({"kind":"command","command":command}),
                json!([primary_command(&command), command_kind(&command)]),
            ));
        }
    }
    common::compare(input)
}

#[test]
fn compare_project_and_file_classification_to_v1() {
    let mut input = Vec::new();
    for path in [
        "Makefile",
        "readme.md",
        "LICENSE",
        "GNUmakefile",
        ".env.local",
        ".npmrc",
        "My.Test.ts",
        "test_table.py",
        "test_.py",
        "dockerfile.stage",
        "compose.YAML",
        "yarn.lock",
        "package-lock.json",
        "settings.lock.toml",
        "a.lockb",
        "a.compose.yaml",
        ".gitignore",
        ".gitconfig",
        "notes.mk",
        "CMakeLists.txt",
        "data.xml",
        "icon.JPG",
        "file.prisma",
        "readme.MD",
        "types.gql",
        "dump.geojson",
        "plot.woff2",
        "tool.wasm",
        "test.sh",
        "run.test.sh",
        "records.xlsx",
        "build.cs",
        "café/видео.mp4",
        "notebook.ipynb",
        "one.TAR.Zst",
        "code.lua",
        "sample.psm1",
        "b.lean",
    ] {
        for prefix in [
            "C:\\Projects\\App\\",
            "./",
            "/tmp/app/",
            "\\\\server\\studio\\app\\",
        ] {
            let path = format!("{prefix}{path}");
            for base in [
                None,
                Some("c:/Projects/app/"),
                Some("/tmp/app"),
                Some("//server/studio/App"),
            ] {
                input.push((
                    json!({"kind":"file","path":path,"base":base}),
                    json!([
                        file_language(&path),
                        file_type_icon(&path),
                        relative_file_path(&path, base)
                    ]),
                ));
            }
        }
    }
    for paths in [
        &["foo.txt"][..],
        &["/tmp/foo.rs", "/tmp/foo.rs"],
        &["c:/Project/a/b.rs", "C:\\project\\c.txt"],
        &["a/x", "a/y"],
        &["/tmp/a/x", "/tmp/a/y"],
        &["//host/share/a", "//host/share/b"],
        &["//host/share/bin/a", "//Host/share/bin/a2"],
        &["/tmp/bin/a", "C:/Temp/bin/b"],
    ] {
        for folder in [None, Some("C:\\Project\\")] {
            input.push((
                json!({"kind":"base","paths":paths,"folder":folder}),
                json!(file_change_base(paths, folder)),
            ));
        }
    }
    common::compare(input)
}

#[test]
fn compare_tool_history_labels_to_v1() {
    let mut input = Vec::new();
    let mut tools = vec![
        json!({"name":"Hook","category":"hook","facts":[{"label":"Hook","value":"pre"}]}),
        json!({"name":"Worker","category":"agent"}),
        json!({"name":"read","category":"skill","detail":"Style guide"}),
        json!({"name":"Read","path":"/work/main.rs"}),
        json!({"name":"Read","path":"/work/layer.webp"}),
        json!({"name":"Read file","command":"cat /src","commandRun":true}),
        json!({"name":"Generate","operation":"generateImage","facts":[{"label":"Prompt","value":"cat"}]}),
        json!({"name":"Monitor","operation":"monitor","command":"node hooks/run.js\nnpm start\nset","detail":"Track"}),
        json!({"name":"Bash","command":"npm test\r\nnpm run build"}),
        json!({"name":"Run command","detail":"Tests","command":"cargo test"}),
        json!({"name":"Edit files","facts":[{"label":"Files","value":"/work/one.ts\n/work/two.ts"}]}),
        json!({"name":"Open web page","category":"search","sources":[{"url":"https://example.invalid/"}]}),
        json!({"name":"Web search","category":"search","query":"Query"}),
        json!({"name":"Connected tool: search","facts":[{"label":"Connection","value":"HTTP"}]}),
        json!({"name":"mcp__chrome-devtools__take_screenshot"}),
        json!({"name":"mcp__Claude_Browser__navigate"}),
        json!({"name":"mcp__agent_studio__unknown"}),
        json!({"name":"Connected tool: lookup"}),
    ];
    for name in [
        "View image",
        "view_image",
        "Read",
        "Run command",
        "Bash",
        "Write",
        "Edit",
        "MultiEdit",
        "NotebookEdit",
        "Edit files",
        "Wait for background tasks",
        "TodoWrite",
        "TaskCreate",
        "TaskUpdate",
        "studio_update_plan",
        "EnterPlanMode",
        "ExitPlanMode",
        "AskUserQuestion",
        "studio_ask_user",
        "Workflow",
        "Legacy",
    ] {
        tools.push(json!({"name":name,"path":"/work/src/main.rs","detail":"View"}));
    }
    for name in [
        "visualize",
        "send_files",
        "compare_files",
        "show_artifact",
        "studio_ask_user",
        "list_mcp_tools",
        "call_mcp_tool",
        "save_screen",
        "list_screens",
        "read_screen",
    ] {
        for prefix in ["", "mcp__agent_studio__"] {
            tools.push(json!({"name":format!("{prefix}{name}"),"detail":"Control"}));
        }
    }
    for operation in [
        "read",
        "monitor",
        "edit",
        "glob",
        "grep",
        "sendMessage",
        "receivedMessage",
        "rest",
        "listAgents",
        "toolSearch",
        "workflow",
        "workflowWait",
        "unknown",
    ] {
        tools.push(json!({"name":"Tool","operation":operation,"path":"/work/src/main.rs","detail":"Task","query":"Theory"}));
    }
    for name in [
        "Artifact",
        "ArtifactComments",
        "ArtifactData",
        "mcp__claude-artifacts__tool",
    ] {
        for action in [
            "publish",
            "list",
            "read",
            "open",
            "delete",
            "pin",
            "unpin",
            "list_files",
            "read_file",
            "list_types",
            "describe_type",
            "quickstart",
            "comments",
            "reply",
            "resolve",
            "read_db",
            "write_db",
            "unknown",
        ] {
            tools.push(
                json!({"name":name,"operation":format!("artifact:{action}"),"detail":"Memo"}),
            );
        }
    }
    for tool in tools {
        for new_file in [true, false] {
            input.push((
                json!({"kind":"tool","tool":tool,"options":{"folder":"/work","newFile":new_file}}),
                json!([
                    tool_visual_with(&tool, Some("/work"), new_file),
                    connected_tool(&tool),
                    claude_ai_artifact_title(&tool),
                    publishes_claude_ai_artifact(&tool)
                ]),
            ));
        }
    }
    common::compare(input)
}
