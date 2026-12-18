//! Display classification of recorded commands, never an execution parser.
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PrimaryCommand<'a> {
    pub line: &'a str,
    pub more: bool,
}

pub fn primary_command(command: &str) -> PrimaryCommand<'_> {
    static HOOK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)^(?:&\s*)?["']?(?:node|python3?|py|pwsh|powershell|bash|sh|deno|bun)(?:\.exe)?["']?\s+["']?[^"'\s]*[\\/]hooks?[\\/]"#).unwrap()
    });
    let mut lines = command.split('\n').map(str::trim).filter(|s| !s.is_empty());
    let mut first = None;
    let mut more = false;
    while let Some(line) = lines.next() {
        if !HOOK.is_match(line) {
            return PrimaryCommand {
                line,
                more: lines.next().is_some(),
            };
        }
        if first.is_some() {
            more = true;
        } else {
            first = Some(line);
        }
    }
    PrimaryCommand {
        line: first.unwrap_or_default(),
        more,
    }
}

fn statements(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut quote = None;
    let mut start = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if let Some(open) = quote {
            if c == open {
                quote = None;
            }
        } else if matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if matches!(c, ';' | '|')
            || (c == '&' && chars.peek().is_some_and(|(_, n)| *n == '&'))
        {
            let text = line[start..i].trim();
            if !text.is_empty() {
                parts.push(text);
            }
            if chars.next_if(|(_, n)| *n == c).is_some() {
                start = i + 2;
            } else {
                start = i + 1;
            }
        }
    }
    let end = line[start..].trim();
    if !end.is_empty() {
        parts.push(end);
    }
    parts
}

fn words(statement: &str) -> Vec<&str> {
    static WORDS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""([^"]*)"|'([^']*)'|(\S+)"#).unwrap());
    WORDS
        .captures_iter(statement)
        .filter_map(|caps| {
            caps.get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str())
        })
        .collect()
}
fn executable(word: &str) -> String {
    let mut name = word
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .any(|s| name.ends_with(s))
    {
        name.truncate(name.len() - 4);
    }
    name
}
fn assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
fn script_kind(name: &str) -> &'static str {
    let has = |prefixes: &[&str]| prefixes.iter().any(|prefix| name.starts_with(prefix));
    if has(&[
        "test",
        "e2e",
        "spec",
        "vitest",
        "jest",
        "playwright",
        "cypress",
    ]) {
        "test"
    } else if has(&[
        "build",
        "compile",
        "check",
        "verify",
        "typecheck",
        "type-check",
        "tsc",
        "svelte-check",
        "bundle",
    ]) {
        "build"
    } else if has(&["lint", "format", "fmt", "prettier", "eslint", "stylelint"]) {
        "lint"
    } else if has(&["dev", "start", "serve", "preview", "watch"]) {
        "server"
    } else {
        "script"
    }
}
fn tool_kind(tool: &str, rest: &[&str]) -> &'static str {
    let sub = rest.first().copied().unwrap_or_default();
    match executable(tool).as_str() {
        "vitest" | "jest" | "mocha" | "pytest" | "ava" | "cypress" => "test",
        "playwright" if sub == "test" => "test",
        "tsc" | "svelte-check" | "svelte-kit" | "webpack" | "rollup" | "esbuild" | "turbo" => {
            "build"
        }
        "vite" => {
            if sub == "build" {
                "build"
            } else {
                "server"
            }
        }
        "eslint" | "prettier" | "stylelint" | "biome" => "lint",
        "tauri" => {
            if sub == "dev" {
                "server"
            } else {
                "build"
            }
        }
        _ => "script",
    }
}

pub fn command_kind(command: &str) -> &'static str {
    let all = statements(primary_command(command).line);
    let mut list = all
        .iter()
        .map(|s| words(s))
        .filter(|args| {
            let first = args.first().copied().unwrap_or_default();
            !matches!(
                executable(first).as_str(),
                "cd" | "set-location"
                    | "sl"
                    | "chdir"
                    | "pushd"
                    | "popd"
                    | "export"
                    | "set"
                    | "source"
                    | "."
                    | "clear"
                    | "cls"
            ) && !first.starts_with("$env:")
                && !args.iter().all(|a| assignment(a))
        })
        .collect::<Vec<_>>();
    if list.len() > 1 {
        list.retain(|args| {
            !matches!(
                executable(args.first().copied().unwrap_or_default()).as_str(),
                "echo" | "write-host" | "write-output" | "printf"
            )
        });
    }
    let selected = list
        .into_iter()
        .next()
        .unwrap_or_else(|| words(all.first().copied().unwrap_or_default()));
    let mut args = selected.as_slice();
    while let Some(&first) = args.first() {
        let wrapper = executable(first);
        if matches!(
            wrapper.as_str(),
            "&" | "sudo" | "time" | "env" | "nohup" | "exec" | "command"
        ) || assignment(first)
        {
            args = &args[1..];
        } else if wrapper == "timeout"
            && args.get(1).is_some_and(|arg| {
                let digits = arg.strip_suffix(['s', 'm', 'h']).unwrap_or(arg);
                !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())
            })
        {
            args = &args[2..];
        } else {
            break;
        }
    }
    let arg = |n: usize| args.get(n).copied().unwrap_or_default();
    let tail = |n: usize| args.get(n..).unwrap_or_default();
    let program = executable(arg(0));
    let sub = arg(1).to_ascii_lowercase();
    let third = arg(2).to_ascii_lowercase();
    let sub = sub.as_str();
    match program.as_str() {
        "git" => {
            if sub == "grep" {
                "search"
            } else {
                "git"
            }
        }
        "gh" => "pullRequest",
        "npm" | "pnpm" | "yarn" | "bun" => match sub {
            _ if args.len() < 2 => "package",
            "run" | "run-script" => script_kind(&third),
            "test" | "t" | "tst" => "test",
            "start" => "server",
            "exec" | "dlx" | "x" => tool_kind(
                tail(2)
                    .iter()
                    .find(|arg| !arg.starts_with('-'))
                    .copied()
                    .unwrap_or_default(),
                tail(3),
            ),
            "install" | "i" | "ci" | "add" | "remove" | "rm" | "uninstall" | "update"
            | "upgrade" | "up" | "outdated" | "audit" | "ls" | "list" | "why" | "rebuild"
            | "dedupe" | "prune" | "link" | "pack" | "publish" | "version" | "view" | "info" => {
                "package"
            }
            _ if program == "npm" => "package",
            _ => script_kind(sub),
        },
        "npx" | "bunx" | "pnpx" => args
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, a)| !a.starts_with('-'))
            .map_or("script", |(n, tool)| tool_kind(tool, tail(n + 1))),
        "node" | "deno" | "tsx" | "ts-node" => {
            if args.contains(&"--test") || sub == "test" {
                "test"
            } else {
                "script"
            }
        }
        "python" | "python3" | "py" => match (sub, third.as_str()) {
            ("-m", "pytest") => "test",
            ("-m", "pip") => "package",
            ("-m", "http.server") => "server",
            _ => "script",
        },
        "uv" => {
            if sub == "run" {
                tool_kind(&third, tail(3))
            } else {
                "package"
            }
        }
        "cargo" => match sub {
            "test" | "nextest" | "bench" => "test",
            "clippy" | "fmt" => "lint",
            "add" | "install" | "remove" | "update" | "uninstall" => "package",
            "run" => "script",
            _ => "build",
        },
        "go" => match sub {
            "test" => "test",
            "mod" | "get" | "install" => "package",
            "run" => "script",
            _ => "build",
        },
        "dotnet" => match sub {
            "test" => "test",
            "run" => "script",
            "add" => "package",
            _ => "build",
        },
        "mvn" | "gradle" | "gradlew" => {
            if args.contains(&"test") {
                "test"
            } else {
                "build"
            }
        }
        "sed" => {
            if args.iter().any(|s| s.starts_with("-i")) {
                "write"
            } else {
                "read"
            }
        }
        "pip" | "pip3" | "pipx" | "poetry" | "conda" | "winget" | "choco" | "scoop" | "brew"
        | "apt" | "apt-get" | "rustup" => "package",
        "make" | "cmake" | "ninja" | "msbuild" | "rustc" | "gcc" | "g++" | "clang" | "javac" => {
            "build"
        }
        "ruff" | "black" | "rustfmt" | "clang-format" | "gofmt" => "lint",
        "docker" | "docker-compose" | "podman" | "kubectl" | "helm" => "container",
        "curl" | "wget" | "invoke-webrequest" | "iwr" | "invoke-restmethod" | "irm" | "http"
        | "xh" => "network",
        "ssh" | "scp" | "rsync" | "sftp" => "remote",
        "ls" | "dir" | "ll" | "get-childitem" | "gci" | "tree" | "du" | "stat" | "get-item"
        | "gi" | "get-itemproperty" | "test-path" | "pwd" | "get-location" | "which" | "where"
        | "get-command" | "gcm" | "resolve-path" | "realpath" | "wc" | "file" => "list",
        "cat" | "type" | "get-content" | "gc" | "head" | "tail" | "less" | "more" | "bat"
        | "nl" | "awk" | "jq" => "read",
        "grep" | "egrep" | "rg" | "findstr" | "select-string" | "sls" | "ag" | "ack" | "find"
        | "fd" | "locate" => "search",
        "rm" | "del" | "erase" | "rmdir" | "rd" | "remove-item" | "ri" => "delete",
        "mkdir" | "md" | "new-item" | "ni" | "touch" => "create",
        "cp" | "copy" | "copy-item" | "cpi" | "xcopy" | "robocopy" | "mv" | "move"
        | "move-item" | "mi" | "rename-item" | "ren" | "rni" | "ln" => "move",
        "set-content" | "sc" | "add-content" | "ac" | "out-file" | "tee" | "tee-object" => "write",
        "ps"
        | "get-process"
        | "gps"
        | "tasklist"
        | "kill"
        | "taskkill"
        | "stop-process"
        | "spps"
        | "pkill"
        | "killall"
        | "top"
        | "htop"
        | "lsof"
        | "netstat"
        | "get-nettcpconnection"
        | "start-process" => "process",
        "sleep" | "start-sleep" | "timeout" | "wait" => "wait",
        "claude" | "codex" | "gemini" | "agy" => "agentCli",
        "vitest" | "jest" | "mocha" | "pytest" | "playwright" | "tsc" | "vite" | "eslint"
        | "prettier" | "tauri" | "svelte-check" | "svelte-kit" => tool_kind(&program, tail(1)),
        _ => "terminal",
    }
}
