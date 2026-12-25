//! What a shell command is and does, from its own text alone (src/lib/tool-presentation.ts): the line
//! that names it and the kind of thing its program does.
use super::visual::Mark;

/// The line that best names a command: its first that is not empty, after the lines a CLI hook put
/// before it to run a script of its own (`primaryCommand`). `more` tells whether others follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Primary<'a> {
    pub line: &'a str,
    pub more: bool,
}

pub fn primary(command: &str) -> Primary<'_> {
    let lines = || command.split('\n').map(str::trim);
    let named = lines().position(|line| !line.is_empty() && !is_hook_line(line));
    let Some(at) = named.or_else(|| lines().position(|line| !line.is_empty())) else {
        return Primary::default();
    };
    Primary {
        line: lines().nth(at).unwrap_or_default(),
        more: lines().skip(at + 1).any(|line| !line.is_empty()),
    }
}

/// `primary` as a row shows it, with … where other lines follow.
pub fn named(command: &str) -> String {
    let Primary { line, more } = primary(command);
    format!("{line}{}", if more { " …" } else { "" })
}

/// The lines a hook of the CLI put before a command, and the command.
pub fn apart(command: &str) -> (&str, &str) {
    let first = primary(command).line;
    let mut at = 0;
    for line in command.split_inclusive('\n') {
        if line.trim() == first {
            return command.split_at(at);
        }
        at += line.len();
    }
    ("", command)
}

/// Whether a line runs a script under a hooks folder, as those a CLI hook puts before the model's
/// command do.
fn is_hook_line(line: &str) -> bool {
    const PROGRAMS: [&str; 10] = [
        "node",
        "python3",
        "python",
        "py",
        "powershell",
        "pwsh",
        "bash",
        "sh",
        "deno",
        "bun",
    ];
    fn unquoted(text: &str) -> &str {
        text.strip_prefix(['"', '\'']).unwrap_or(text)
    }
    let line = line.to_ascii_lowercase();
    let line = line.strip_prefix('&').map_or(&*line, str::trim_start);
    let line = unquoted(line);
    PROGRAMS.iter().any(|program| {
        let Some(rest) = line.strip_prefix(program) else {
            return false;
        };
        let rest = unquoted(rest.strip_prefix(".exe").unwrap_or(rest));
        let script = rest.trim_start();
        // Another program's name can begin with one of these.
        if script.len() == rest.len() {
            return false;
        }
        let script = unquoted(script);
        let end = script.find(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        let folders = script[..end.unwrap_or(script.len())].replace('\\', "/");
        folders.contains("/hook/") || folders.contains("/hooks/")
    })
}

/// The statements of a shell line, parted at `;`, `&&`, `||` and `|` outside quotes.
fn statements(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut start, mut quote) = (0, None);
    let mut letters = line.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let doubled = letters.peek().is_some_and(|(_, next)| *next == letter);
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) => {}
            None if matches!(letter, '"' | '\'') => quote = Some(letter),
            None if matches!(letter, ';' | '|') || (letter == '&' && doubled) => {
                parts.push(&line[start..at]);
                start = at + 1;
                if doubled {
                    letters.next();
                    start += 1;
                }
            }
            None => {}
        }
    }
    parts.push(&line[start..]);
    let parts = parts.into_iter().map(str::trim);
    parts.filter(|part| !part.is_empty()).collect()
}

/// The words of a statement, each quoted one whole and without its quotes.
fn words(statement: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut rest = statement.trim_start();
    while let Some(first) = rest.chars().next() {
        let quoted = matches!(first, '"' | '\'')
            .then(|| rest[1..].find(first))
            .flatten();
        let after = match quoted {
            Some(end) => {
                words.push(&rest[1..=end]);
                end + 2
            }
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                words.push(&rest[..end]);
                end
            }
        };
        rest = rest[after..].trim_start();
    }
    words
}

/// A program by its name alone, without its folder and what Windows ends one with.
fn executable(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_lowercase();
    for end in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(name) = name.strip_suffix(end) {
            return name.to_owned();
        }
    }
    name
}

/// Whether a word sets a variable, as `FOO=1` before a program does.
fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut letters = name.chars();
    let begins = letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
    begins && letters.all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

/// Statements that only prepare the next one, as changing folder or setting a variable does.
const SETUP: [&str; 12] = [
    "cd",
    "set-location",
    "sl",
    "chdir",
    "pushd",
    "popd",
    "export",
    "set",
    "source",
    ".",
    "clear",
    "cls",
];
const PRINTING: [&str; 4] = ["echo", "write-host", "write-output", "printf"];

/// What a package's script does, by its name.
fn script_kind(name: &str) -> Mark {
    let name = name.to_lowercase();
    let begins = |names: &[&str]| names.iter().any(|begin| name.starts_with(begin));
    if begins(&[
        "test",
        "e2e",
        "spec",
        "vitest",
        "jest",
        "playwright",
        "cypress",
    ]) {
        Mark::Test
    } else if begins(&[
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
        Mark::Build
    } else if begins(&["lint", "format", "fmt", "prettier", "eslint", "stylelint"]) {
        Mark::Lint
    } else if begins(&["dev", "start", "serve", "preview", "watch"]) {
        Mark::Server
    } else {
        Mark::Script
    }
}

/// What a developer's tool does, run by itself or through a package manager.
fn tool_kind(tool: &str, rest: &[&str]) -> Mark {
    let first = rest.first().copied();
    match executable(tool).as_str() {
        "vitest" | "jest" | "mocha" | "pytest" | "ava" | "cypress" => Mark::Test,
        "playwright" if first == Some("test") => Mark::Test,
        "tsc" | "svelte-check" | "svelte-kit" | "webpack" | "rollup" | "esbuild" | "turbo" => {
            Mark::Build
        }
        "vite" if first == Some("build") => Mark::Build,
        "vite" => Mark::Server,
        "eslint" | "prettier" | "stylelint" | "biome" => Mark::Lint,
        "tauri" if first == Some("dev") => Mark::Server,
        "tauri" => Mark::Build,
        _ => Mark::Script,
    }
}

/// What a shell command does, judged by its first program that does something, past what prepares
/// it and what runs it for another (`commandKind`).
pub fn kind(command: &str) -> Mark {
    let all = statements(primary(command).line);
    let does = |statement: &&str| {
        let words = words(statement);
        let first = words.first().copied().unwrap_or_default();
        !SETUP.contains(&executable(first).as_str())
            && !first.starts_with("$env:")
            && !words.iter().all(|word| is_assignment(word))
    };
    let mut doing: Vec<&str> = all.iter().filter(|part| does(part)).copied().collect();
    if doing.len() > 1 {
        doing.retain(|part| {
            let first = words(part).first().map(|word| executable(word));
            !PRINTING.contains(&first.unwrap_or_default().as_str())
        });
    }
    let statement = doing.first().or(all.first()).copied().unwrap_or_default();
    let words = words(statement);
    let mut args = &words[..];
    // What only runs the command that follows it.
    while let Some(first) = args.first() {
        match executable(first).as_str() {
            "&" | "sudo" | "time" | "env" | "nohup" | "exec" | "command" => args = &args[1..],
            "timeout" if args.get(1).is_some_and(|word| is_duration(word)) => args = &args[2..],
            _ if is_assignment(first) => args = &args[1..],
            _ => break,
        }
    }
    let program = args.first().map(|word| executable(word));
    let lower: Vec<String> = args.iter().map(|word| word.to_lowercase()).collect();
    of_program(&program.unwrap_or_default(), args, &lower)
}

/// `60`, `90s`: how long `timeout` lets what follows it run.
fn is_duration(word: &str) -> bool {
    let digits = word.strip_suffix(['s', 'm', 'h']).unwrap_or(word);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// What `program` does with `args`, whose first is itself; `lower` are they in small letters.
fn of_program(program: &str, args: &[&str], lower: &[String]) -> Mark {
    let sub = lower.get(1).map(String::as_str);
    let third = lower.get(2).map(String::as_str);
    let is = |names: &[&str]| sub.is_some_and(|sub| names.contains(&sub));
    match program {
        "" => Mark::Terminal,
        "git" if sub == Some("grep") => Mark::Search,
        "git" => Mark::Git,
        "gh" => Mark::PullRequest,
        "npm" | "pnpm" | "yarn" | "bun" => match sub {
            None => Mark::Package,
            Some("run" | "run-script") => script_kind(third.unwrap_or_default()),
            Some("test" | "t" | "tst") => Mark::Test,
            Some("start") => Mark::Server,
            Some("exec" | "dlx" | "x") => {
                let rest = args.get(2..).unwrap_or_default();
                let tool = rest.iter().find(|word| !word.starts_with('-'));
                tool_kind(
                    tool.copied().unwrap_or_default(),
                    args.get(3..).unwrap_or_default(),
                )
            }
            Some(
                "install" | "i" | "ci" | "add" | "remove" | "rm" | "uninstall" | "update"
                | "upgrade" | "up" | "outdated" | "audit" | "ls" | "list" | "why" | "rebuild"
                | "dedupe" | "prune" | "link" | "pack" | "publish" | "version" | "view" | "info",
            ) => Mark::Package,
            // `yarn build` and `pnpm lint` run the package's scripts directly.
            Some(_) if program == "npm" => Mark::Package,
            Some(script) => script_kind(script),
        },
        "npx" | "bunx" | "pnpx" => {
            let mut rest = args.iter().enumerate().skip(1);
            match rest.find(|(_, word)| !word.starts_with('-')) {
                Some((at, tool)) => tool_kind(tool, &args[at + 1..]),
                None => Mark::Script,
            }
        }
        "node" | "deno" | "tsx" | "ts-node" => {
            if sub == Some("test") || args.contains(&"--test") {
                Mark::Test
            } else {
                Mark::Script
            }
        }
        "python" | "python3" | "py" => match (sub, third) {
            (Some("-m"), Some("pytest")) => Mark::Test,
            (Some("-m"), Some("pip")) => Mark::Package,
            (Some("-m"), Some("http.server")) => Mark::Server,
            _ => Mark::Script,
        },
        "pip" | "pip3" | "pipx" | "poetry" | "conda" | "winget" | "choco" | "scoop" | "brew"
        | "apt" | "apt-get" | "rustup" => Mark::Package,
        "uv" if sub == Some("run") => {
            let rest = args.get(3..).unwrap_or_default();
            tool_kind(third.unwrap_or_default(), rest)
        }
        "uv" => Mark::Package,
        "cargo" if is(&["test", "nextest", "bench"]) => Mark::Test,
        "cargo" if is(&["clippy", "fmt"]) => Mark::Lint,
        "cargo" if is(&["add", "install", "remove", "update", "uninstall"]) => Mark::Package,
        "go" if is(&["mod", "get", "install"]) => Mark::Package,
        "dotnet" if is(&["add"]) => Mark::Package,
        "go" | "dotnet" if is(&["test"]) => Mark::Test,
        "cargo" | "go" | "dotnet" if is(&["run"]) => Mark::Script,
        "cargo" | "go" | "dotnet" => Mark::Build,
        "mvn" | "gradle" | "gradlew" if args.contains(&"test") => Mark::Test,
        "mvn" | "gradle" | "gradlew" | "make" | "cmake" | "ninja" | "msbuild" | "rustc" | "gcc"
        | "g++" | "clang" | "javac" => Mark::Build,
        "ruff" | "black" | "rustfmt" | "clang-format" | "gofmt" => Mark::Lint,
        "docker" | "docker-compose" | "podman" | "kubectl" | "helm" => Mark::Container,
        "curl" | "wget" | "invoke-webrequest" | "iwr" | "invoke-restmethod" | "irm" | "http"
        | "xh" => Mark::Network,
        "ssh" | "scp" | "rsync" | "sftp" => Mark::Remote,
        "ls" | "dir" | "ll" | "get-childitem" | "gci" | "tree" | "du" | "stat" | "get-item"
        | "gi" | "get-itemproperty" | "test-path" | "pwd" | "get-location" | "which" | "where"
        | "get-command" | "gcm" | "resolve-path" | "realpath" | "wc" | "file" => Mark::List,
        "cat" | "type" | "get-content" | "gc" | "head" | "tail" | "less" | "more" | "bat"
        | "nl" | "awk" | "jq" => Mark::Read,
        "sed" if args.iter().any(|word| edits_in_place(word)) => Mark::Write,
        "sed" => Mark::Read,
        "grep" | "egrep" | "rg" | "findstr" | "select-string" | "sls" | "ag" | "ack" | "find"
        | "fd" | "locate" => Mark::Search,
        "rm" | "del" | "erase" | "rmdir" | "rd" | "remove-item" | "ri" => Mark::Delete,
        "mkdir" | "md" | "new-item" | "ni" | "touch" => Mark::Create,
        "cp" | "copy" | "copy-item" | "cpi" | "xcopy" | "robocopy" | "mv" | "move"
        | "move-item" | "mi" | "rename-item" | "ren" | "rni" | "ln" => Mark::Move,
        "set-content" | "sc" | "add-content" | "ac" | "out-file" | "tee" | "tee-object" => {
            Mark::Write
        }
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
        | "start-process" => Mark::Process,
        "sleep" | "start-sleep" | "timeout" | "wait" => Mark::Wait,
        "claude" | "codex" | "gemini" | "agy" => Mark::AgentCli,
        "vitest" | "jest" | "mocha" | "pytest" | "playwright" | "tsc" | "vite" | "eslint"
        | "prettier" | "tauri" | "svelte-check" | "svelte-kit" => {
            tool_kind(program, args.get(1..).unwrap_or_default())
        }
        _ => Mark::Terminal,
    }
}

/// `sed -i`, whichever way it is written.
fn edits_in_place(word: &str) -> bool {
    word.get(..2)
        .is_some_and(|flag| flag.eq_ignore_ascii_case("-i"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_goes_by_its_first_line_after_what_a_hook_put_before_it() {
        let of = |line, more| Primary { line, more };
        assert_eq!(primary("git status"), of("git status", false));
        let hooked = "node \"C:/Users/me/.codex/hooks/claude-context/context-hook.cjs\" \
                      --record-cwd 3f\nGet-Content notes.txt";
        assert_eq!(primary(hooked), of("Get-Content notes.txt", false));
        assert_eq!(
            primary("\ncat <<'EOF' > a.txt\nhello\nEOF"),
            of("cat <<'EOF' > a.txt", true)
        );
        assert_eq!(primary("   "), of("", false));
        assert_eq!(named("npm test\r\nnpm run build"), "npm test …");
        // A hook's own command names itself when nothing follows it.
        let alone = "& 'node.exe' C:\\me\\hook\\one.js";
        assert_eq!(primary(alone), of(alone, false));
        assert!(!is_hook_line("nodemon src/hooks/index.js"));
        assert!(!is_hook_line("node src/webhooks/index.js"));
    }

    #[test]
    fn a_command_is_what_its_program_does_past_setup_and_wrappers() {
        let cases = [
            ("git status --short", Mark::Git),
            ("cd /repo && git log --oneline -5", Mark::Git),
            ("& \"C:\\Program Files\\Git\\bin\\git.exe\" diff", Mark::Git),
            ("git grep applyRunEvent", Mark::Search),
            ("gh pr view 12", Mark::PullRequest),
            ("npm test -- --run", Mark::Test),
            ("npm run test:unit", Mark::Test),
            ("FOO=1 npm run build", Mark::Build),
            ("npm run verify", Mark::Build),
            ("npm ci", Mark::Package),
            ("pnpm lint", Mark::Lint),
            ("yarn dev", Mark::Server),
            ("npx vitest run src/lib", Mark::Test),
            ("npx --yes prettier --check .", Mark::Lint),
            ("npx playwright test tests/a.spec.ts", Mark::Test),
            (
                "cargo test --manifest-path src-tauri/Cargo.toml",
                Mark::Test,
            ),
            ("cargo clippy -- -D warnings", Mark::Lint),
            ("cargo build", Mark::Build),
            ("python -m pytest -q", Mark::Test),
            ("pip install requests", Mark::Package),
            ("node scripts/probe.mjs", Mark::Script),
            ("docker compose up -d", Mark::Container),
            ("curl -s https://example.com", Mark::Network),
            ("ssh agent-studio-vps uptime", Mark::Remote),
            (
                "Get-ChildItem -Recurse src | Select-Object -First 5",
                Mark::List,
            ),
            ("ls -la", Mark::List),
            ("Get-Content -Raw README.md", Mark::Read),
            ("sed -n 1,80p src/app.ts", Mark::Read),
            ("sed -i 's/a/b/' src/app.ts", Mark::Write),
            ("rg -n \"tool-card\" tests", Mark::Search),
            ("Remove-Item -Recurse build", Mark::Delete),
            ("mkdir -p out", Mark::Create),
            ("Copy-Item a b", Mark::Move),
            ("Get-Process agent-studio", Mark::Process),
            ("Start-Sleep -Seconds 5", Mark::Wait),
            ("timeout 60 npm test", Mark::Test),
            ("sudo apt-get install jq", Mark::Package),
            ("claude -p \"hello\"", Mark::AgentCli),
            ("$env:NODE_ENV = \"test\"; npx vitest", Mark::Test),
            ("echo \"---\" && git status", Mark::Git),
            ("echo hello", Mark::Terminal),
            ("./configure", Mark::Terminal),
            ("go test ./...", Mark::Test),
            ("dotnet add package X", Mark::Package),
            ("uv run pytest", Mark::Test),
            ("", Mark::Terminal),
        ];
        for (command, expected) in cases {
            assert_eq!(kind(command), expected, "{command}");
        }
    }

    #[test]
    fn a_line_parts_at_its_operators_and_keeps_what_is_quoted_whole() {
        assert_eq!(
            statements("a 'b; c' && d | e || f; g & h"),
            ["a 'b; c'", "d", "e", "f", "g & h"]
        );
        assert_eq!(
            words("say \"a b\" 'c d' e\"f g"),
            ["say", "a b", "c d", "e\"f", "g"]
        );
        // A quote that never closes is a letter.
        assert_eq!(words("it's \"open"), ["it's", "\"open"]);
        assert_eq!(words("\"\" x"), ["", "x"]);
    }
}
