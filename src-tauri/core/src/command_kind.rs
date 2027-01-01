//! What a shell command is and does, from its own text alone (`namedCommand` and `commandKind` in
//! src/lib/tool-presentation.ts): the line that names it and the kind of thing its program does. The
//! native window shows calls by it (native/src/work), and time reports count commands by it
//! (time_report.rs).

/// The kind of thing a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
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
}

/// A line of a command, and whether others follow it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line<'a> {
    pub line: &'a str,
    pub more: bool,
}

fn lines(command: &str) -> impl Iterator<Item = &str> {
    command.split('\n').map(str::trim)
}

/// The place of the first line that is not empty, after the lines a CLI hook put before the command
/// to run a script of its own.
fn first(command: &str) -> Option<usize> {
    let own = lines(command).position(|line| !line.is_empty() && !is_hook_line(line));
    own.or_else(|| lines(command).position(|line| !line.is_empty()))
}

fn at<'a>(command: &str, line: &'a str, place: usize) -> Line<'a> {
    Line {
        line,
        more: lines(command).skip(place + 1).any(|line| !line.is_empty()),
    }
}

/// Where a command begins (`primaryCommand`).
pub fn primary(command: &str) -> Line<'_> {
    let line = first(command).and_then(|place| Some((lines(command).nth(place)?, place)));
    line.map_or_else(Line::default, |(line, place)| at(command, line, place))
}

/// The line that best names a command: its first that does more than prepare the next ones, without
/// what prepares it. The folder an agent goes into before nearly every command, whole, would fill its
/// row and say nothing of it (`namedCommand`; reported 2026-12-26).
pub fn doing(command: &str) -> Line<'_> {
    let from = first(command).unwrap_or(0);
    let mut does = lines(command).enumerate().skip(from);
    let does = does.find_map(|(place, line)| {
        let line = past_setup(line);
        (!line.is_empty()).then(|| at(command, line, place))
    });
    does.unwrap_or_else(|| primary(command))
}

/// `doing` as a row shows it, with … where other lines follow.
pub fn named(command: &str) -> String {
    let Line { line, more } = doing(command);
    format!("{line}{}", if more { " …" } else { "" })
}

/// A line without the statements it begins with that only prepare the next one.
fn past_setup(line: &str) -> &str {
    let mut rest = line;
    while let Some((statement, after)) = parted(rest) {
        let goes_on = after.starts_with(';') || after.starts_with("&&");
        if !goes_on && !after.is_empty() || !is_setup(statement) {
            break;
        }
        rest = after.trim_start_matches([';', '&']).trim_start();
        // The shell reads on in the next line.
        if matches!(rest, "\\" | "`") {
            return "";
        }
    }
    rest
}

/// Whether a line runs a script under a hooks folder, as those a CLI hook puts before the model's
/// command do.
pub(crate) fn is_hook_line(line: &str) -> bool {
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

/// The first statement of a shell line, which ends at `;`, `&&`, `||` or `|` outside quotes, and the
/// rest from there on.
fn parted(line: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    let mut letters = line.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let doubled = letters.peek().is_some_and(|(_, next)| *next == letter);
        match quote {
            Some(open) if letter == open => quote = None,
            Some(_) => {}
            None if matches!(letter, '"' | '\'') => quote = Some(letter),
            None if matches!(letter, ';' | '|') || (letter == '&' && doubled) => {
                return Some((line[..at].trim(), &line[at..]));
            }
            None => {}
        }
    }
    (!line.is_empty()).then(|| (line.trim(), ""))
}

/// The statements of a shell line.
pub fn statements(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = line;
    while let Some((statement, after)) = parted(rest) {
        parts.push(statement);
        let doubled = after.len() > 1 && after.as_bytes()[0] == after.as_bytes()[1];
        rest = after.get(if doubled { 2 } else { 1 }..).unwrap_or("");
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// The words of a statement, each quoted one whole and without its quotes.
pub fn words(statement: &str) -> Vec<&str> {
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
pub fn executable(word: &str) -> String {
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

/// Whether a statement only prepares the next one.
fn is_setup(statement: &str) -> bool {
    let words = words(statement);
    let first = words.first().copied().unwrap_or_default();
    SETUP.contains(&executable(first).as_str())
        || first.starts_with("$env:")
        || words.iter().all(|word| is_assignment(word))
}

/// What a package's script does, by its name.
fn script_kind(name: &str) -> Kind {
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
        Kind::Test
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
        Kind::Build
    } else if begins(&["lint", "format", "fmt", "prettier", "eslint", "stylelint"]) {
        Kind::Lint
    } else if begins(&["dev", "start", "serve", "preview", "watch"]) {
        Kind::Server
    } else {
        Kind::Script
    }
}

/// What a developer's tool does, run by itself or through a package manager.
fn tool_kind(tool: &str, rest: &[&str]) -> Kind {
    let first = rest.first().copied();
    match executable(tool).as_str() {
        "vitest" | "jest" | "mocha" | "pytest" | "ava" | "cypress" => Kind::Test,
        "playwright" if first == Some("test") => Kind::Test,
        "tsc" | "svelte-check" | "svelte-kit" | "webpack" | "rollup" | "esbuild" | "turbo" => {
            Kind::Build
        }
        "vite" if first == Some("build") => Kind::Build,
        "vite" => Kind::Server,
        "eslint" | "prettier" | "stylelint" | "biome" => Kind::Lint,
        "tauri" if first == Some("dev") => Kind::Server,
        "tauri" => Kind::Build,
        _ => Kind::Script,
    }
}

/// What a shell command does, judged by its first program that does something, past what prepares
/// it and what runs it for another (`commandKind`).
pub fn kind(command: &str) -> Kind {
    let all = statements(doing(command).line);
    let mut doing: Vec<&str> = all.clone();
    doing.retain(|part| !is_setup(part));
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
fn of_program(program: &str, args: &[&str], lower: &[String]) -> Kind {
    let sub = lower.get(1).map(String::as_str);
    let third = lower.get(2).map(String::as_str);
    let is = |names: &[&str]| sub.is_some_and(|sub| names.contains(&sub));
    match program {
        "" => Kind::Terminal,
        "git" if sub == Some("grep") => Kind::Search,
        "git" => Kind::Git,
        "gh" => Kind::PullRequest,
        "npm" | "pnpm" | "yarn" | "bun" => match sub {
            None => Kind::Package,
            Some("run" | "run-script") => script_kind(third.unwrap_or_default()),
            Some("test" | "t" | "tst") => Kind::Test,
            Some("start") => Kind::Server,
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
            ) => Kind::Package,
            // `yarn build` and `pnpm lint` run the package's scripts directly.
            Some(_) if program == "npm" => Kind::Package,
            Some(script) => script_kind(script),
        },
        "npx" | "bunx" | "pnpx" => {
            let mut rest = args.iter().enumerate().skip(1);
            match rest.find(|(_, word)| !word.starts_with('-')) {
                Some((at, tool)) => tool_kind(tool, &args[at + 1..]),
                None => Kind::Script,
            }
        }
        "node" | "deno" | "tsx" | "ts-node" => {
            if sub == Some("test") || args.contains(&"--test") {
                Kind::Test
            } else {
                Kind::Script
            }
        }
        "python" | "python3" | "py" => match (sub, third) {
            (Some("-m"), Some("pytest")) => Kind::Test,
            (Some("-m"), Some("pip")) => Kind::Package,
            (Some("-m"), Some("http.server")) => Kind::Server,
            _ => Kind::Script,
        },
        "pip" | "pip3" | "pipx" | "poetry" | "conda" | "winget" | "choco" | "scoop" | "brew"
        | "apt" | "apt-get" | "rustup" => Kind::Package,
        "uv" if sub == Some("run") => {
            let rest = args.get(3..).unwrap_or_default();
            tool_kind(third.unwrap_or_default(), rest)
        }
        "uv" => Kind::Package,
        "cargo" if is(&["test", "nextest", "bench"]) => Kind::Test,
        "cargo" if is(&["clippy", "fmt"]) => Kind::Lint,
        "cargo" if is(&["add", "install", "remove", "update", "uninstall"]) => Kind::Package,
        "go" if is(&["mod", "get", "install"]) => Kind::Package,
        "dotnet" if is(&["add"]) => Kind::Package,
        "go" | "dotnet" if is(&["test"]) => Kind::Test,
        "cargo" | "go" | "dotnet" if is(&["run"]) => Kind::Script,
        "cargo" | "go" | "dotnet" => Kind::Build,
        "mvn" | "gradle" | "gradlew" if args.contains(&"test") => Kind::Test,
        "mvn" | "gradle" | "gradlew" | "make" | "cmake" | "ninja" | "msbuild" | "rustc" | "gcc"
        | "g++" | "clang" | "javac" => Kind::Build,
        "ruff" | "black" | "rustfmt" | "clang-format" | "gofmt" => Kind::Lint,
        "docker" | "docker-compose" | "podman" | "kubectl" | "helm" => Kind::Container,
        "curl" | "wget" | "invoke-webrequest" | "iwr" | "invoke-restmethod" | "irm" | "http"
        | "xh" => Kind::Network,
        "ssh" | "scp" | "rsync" | "sftp" => Kind::Remote,
        "ls" | "dir" | "ll" | "get-childitem" | "gci" | "tree" | "du" | "stat" | "get-item"
        | "gi" | "get-itemproperty" | "test-path" | "pwd" | "get-location" | "which" | "where"
        | "get-command" | "gcm" | "resolve-path" | "realpath" | "wc" | "file" => Kind::List,
        "cat" | "type" | "get-content" | "gc" | "head" | "tail" | "less" | "more" | "bat"
        | "nl" | "awk" | "jq" => Kind::Read,
        "sed" if args.iter().any(|word| edits_in_place(word)) => Kind::Write,
        "sed" => Kind::Read,
        "grep" | "egrep" | "rg" | "findstr" | "select-string" | "sls" | "ag" | "ack" | "find"
        | "fd" | "locate" => Kind::Search,
        "rm" | "del" | "erase" | "rmdir" | "rd" | "remove-item" | "ri" => Kind::Delete,
        "mkdir" | "md" | "new-item" | "ni" | "touch" => Kind::Create,
        "cp" | "copy" | "copy-item" | "cpi" | "xcopy" | "robocopy" | "mv" | "move"
        | "move-item" | "mi" | "rename-item" | "ren" | "rni" | "ln" => Kind::Move,
        "set-content" | "sc" | "add-content" | "ac" | "out-file" | "tee" | "tee-object" => {
            Kind::Write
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
        | "start-process" => Kind::Process,
        "sleep" | "start-sleep" | "timeout" | "wait" => Kind::Wait,
        "claude" | "codex" | "gemini" | "agy" => Kind::AgentCli,
        "vitest" | "jest" | "mocha" | "pytest" | "playwright" | "tsc" | "vite" | "eslint"
        | "prettier" | "tauri" | "svelte-check" | "svelte-kit" => {
            tool_kind(program, args.get(1..).unwrap_or_default())
        }
        _ => Kind::Terminal,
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
        let of = |line, more| Line { line, more };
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
    fn a_command_is_named_by_what_it_does_past_the_folder_it_goes_into() {
        let cases = [
            ("cd /e/work/one && npm test", "npm test"),
            (
                "cd \"/c/My work; all\" && A=1 npm test | tail -5",
                "A=1 npm test | tail -5",
            ),
            ("set -euo pipefail; export A=1; cargo build", "cargo build"),
            ("cd /e/work/one\ncargo build\ncargo test", "cargo build …"),
            ("cd /e/work/one && \\\n  cargo build", "cargo build"),
            (
                "$env:A = \"1\"; Set-Location C:\\work; npx vitest",
                "npx vitest",
            ),
            // Going there is all this does, and what this one goes on with is told by its first part.
            ("cd /e/work/one", "cd /e/work/one"),
            ("cd /e/work/one || exit 1", "cd /e/work/one || exit 1"),
            ("A=1 B=2", "A=1 B=2"),
            ("echo one && cd two && ls", "echo one && cd two && ls"),
            ("", ""),
        ];
        for (command, expected) in cases {
            assert_eq!(named(command), expected, "{command}");
        }
        assert_eq!(kind("cd /e/work/one\ncargo test"), Kind::Test);
    }

    #[test]
    fn a_command_is_what_its_program_does_past_setup_and_wrappers() {
        let cases = [
            ("git status --short", Kind::Git),
            ("cd /repo && git log --oneline -5", Kind::Git),
            ("& \"C:\\Program Files\\Git\\bin\\git.exe\" diff", Kind::Git),
            ("git grep applyRunEvent", Kind::Search),
            ("gh pr view 12", Kind::PullRequest),
            ("npm test -- --run", Kind::Test),
            ("npm run test:unit", Kind::Test),
            ("FOO=1 npm run build", Kind::Build),
            ("npm run verify", Kind::Build),
            ("npm ci", Kind::Package),
            ("pnpm lint", Kind::Lint),
            ("yarn dev", Kind::Server),
            ("npx vitest run src/lib", Kind::Test),
            ("npx --yes prettier --check .", Kind::Lint),
            ("npx playwright test tests/a.spec.ts", Kind::Test),
            (
                "cargo test --manifest-path src-tauri/Cargo.toml",
                Kind::Test,
            ),
            ("cargo clippy -- -D warnings", Kind::Lint),
            ("cargo build", Kind::Build),
            ("python -m pytest -q", Kind::Test),
            ("pip install requests", Kind::Package),
            ("node scripts/probe.mjs", Kind::Script),
            ("docker compose up -d", Kind::Container),
            ("curl -s https://example.com", Kind::Network),
            ("ssh agent-studio-vps uptime", Kind::Remote),
            (
                "Get-ChildItem -Recurse src | Select-Object -First 5",
                Kind::List,
            ),
            ("ls -la", Kind::List),
            ("Get-Content -Raw README.md", Kind::Read),
            ("sed -n 1,80p src/app.ts", Kind::Read),
            ("sed -i 's/a/b/' src/app.ts", Kind::Write),
            ("rg -n \"tool-card\" tests", Kind::Search),
            ("Remove-Item -Recurse build", Kind::Delete),
            ("mkdir -p out", Kind::Create),
            ("Copy-Item a b", Kind::Move),
            ("Get-Process agent-studio", Kind::Process),
            ("Start-Sleep -Seconds 5", Kind::Wait),
            ("timeout 60 npm test", Kind::Test),
            ("sudo apt-get install jq", Kind::Package),
            ("claude -p \"hello\"", Kind::AgentCli),
            ("$env:NODE_ENV = \"test\"; npx vitest", Kind::Test),
            ("echo \"---\" && git status", Kind::Git),
            ("echo hello", Kind::Terminal),
            ("./configure", Kind::Terminal),
            ("go test ./...", Kind::Test),
            ("dotnet add package X", Kind::Package),
            ("uv run pytest", Kind::Test),
            ("", Kind::Terminal),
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
