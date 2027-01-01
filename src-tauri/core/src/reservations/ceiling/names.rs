//! What loads the computer, by the name of a program and what it was given: builds (`builds`), test runs,
//! checkers and bundlers (`what`), as a chat's job tells of them, or as an agent's command writes them
//! (`says`). What a script does no name tells. Its last run does (`Ceiling::read`), and here it gets the name
//! that is remembered by: of what scripts ran for long in two days, 60% of the hours were of one whose run
//! before had been long too, and that had been a few minutes earlier in half of them.
use super::super::{builds, light, shortened};
use std::borrow::Cow;

/// Programs that run a script or a package's program they are given.
const RUNTIMES: &[&str] = &[
    "bun", "deno", "node", "php", "py", "python", "python3", "pythonw", "ruby",
];
/// Their options that take the next word with them.
const TAKE_ONE: &[&str] = &[
    "-r",
    "--env-file",
    "--experimental-loader",
    "--import",
    "--loader",
    "--require",
];
/// Packages that run the script after them in another language.
const LOADERS: &[&str] = &["ts-node", "tsx", "vite-node"];
/// What tests, checks or bundles a project, by the names its commands call it, each with the subcommands
/// that do; without any it always does. What only formats is done too soon to wait for a place.
const TOOLS: &[(&str, &[&str])] = &[
    ("artisan", &["test"]),
    ("ava", &[]),
    ("cypress", &["run"]),
    ("eslint", &[]),
    ("jest", &[]),
    ("mocha", &[]),
    ("next", &["build"]),
    ("phpunit", &[]),
    ("playwright", &["test"]),
    ("pytest", &[]),
    ("rollup", &[]),
    ("rspec", &[]),
    ("svelte-check", &[]),
    ("tsc", &[]),
    ("tsup", &[]),
    ("vite", &["build"]),
    ("vitest", &[]),
    ("vue-tsc", &[]),
    ("webpack", &[]),
];
/// Packages whose program goes by another name.
const PACKAGES: &[(&str, &str)] = &[
    ("@playwright/test", "playwright"),
    ("playwright-core", "playwright"),
];
/// Options by which a tool or a script goes on until it is stopped, wherever they stand, and the subcommands
/// that say so.
const STAYING: &[&str] = &["--lsp", "--mcp", "--stdio", "--watch", "--watchall"];
const STAYS: &[&str] = &["dev", "preview", "serve", "watch"];
/// Docker's options, and those of its `compose`, that take the next word with them.
const DOCKER_TAKES_ONE: &[&str] = &[
    "--ansi",
    "--builder",
    "--config",
    "--context",
    "--env-file",
    "--file",
    "--host",
    "--log-level",
    "--parallel",
    "--profile",
    "--progress",
    "--project-directory",
    "--project-name",
    "-H",
    "-c",
    "-f",
    "-l",
    "-p",
];

/// The same of `docker compose run`.
const DOCKER_RUN_TAKES_ONE: &[&str] = &[
    "--cap-add",
    "--cap-drop",
    "--entrypoint",
    "--env",
    "--env-from-file",
    "--label",
    "--name",
    "--publish",
    "--pull",
    "--user",
    "--volume",
    "--workdir",
    "-e",
    "-l",
    "-p",
    "-u",
    "-v",
    "-w",
];

/// What a program is to the ceiling.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// It loads the computer.
    Heavy,
    /// A script, by the name its last run is remembered by.
    Script(String),
}

/// Whether what a program of the file name `name` was given is worth reading.
#[cfg(windows)]
pub fn may_weigh(name: &str) -> bool {
    let program = light::program_name(name);
    RUNTIMES.contains(&program.as_str()) || weighs_by_name(&program)
}
fn weighs_by_name(program: &str) -> bool {
    builds::builder(program) || program.starts_with("unrealeditor") || tests(program).is_some()
}

/// What the program `name`, started with `command`, is, and what the window and other chats' agents call
/// it: never by what else it was given, where a password or a key may stand. None for all the ceiling has
/// nothing to do with.
pub fn what(name: &str, command: Option<&str>) -> Option<(What, String)> {
    let program = light::program_name(name);
    let runtime = RUNTIMES.contains(&program.as_str());
    if !runtime && !weighs_by_name(&program) {
        return None;
    }
    if let Some(tested) = tests(&program) {
        return Some((What::Heavy, quoted(tested)));
    }
    let mut words = command.map(split).unwrap_or_default();
    match words.first_mut() {
        // Its first word may be anything.
        Some(first) => *first = program.clone(),
        None => words.push(program.clone()),
    }
    if !runtime {
        return builds::part_name(&words).map(|name| (What::Heavy, quoted(&name)));
    }
    let (script, given) = ran(&program, &words[1..])?;
    if let Some(tool) = tool_run(&program, script, given) {
        return Some((What::Heavy, quoted(&tool)));
    }
    let key = script_name(&program, script, given)?;
    let file = script.rsplit(['/', '\\']).next().unwrap_or(script);
    Some((What::Script(key), quoted(&format!("{program} {file}"))))
}

/// The words of a command, however they are quoted: a CLI quotes them anew for the shell it starts. In Git
/// Bash Claude Code also calls Windows' `nul` by its name there, and some of its versions close the input of
/// what a pipe begins with: that is left out.
pub fn words(text: &str) -> Vec<Cow<'_, str>> {
    static NUL: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let nul = NUL.get_or_init(|| {
        regex::Regex::new(r#"(?i)^([^<>]*>+)?nul([|&;)]*)$"#).expect("the pattern of a null file")
    });
    let parts = text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
    let mut into = false;
    let parts = parts.filter(|word| !word.is_empty()).map(|word| {
        let file = std::mem::replace(&mut into, word.ends_with('>'));
        match file || word.contains('>') {
            true => nul.replace(word, "$1/dev/null$2"),
            false => Cow::Borrowed(word),
        }
    });
    let mut words: Vec<Cow<str>> = vec![];
    for word in parts {
        match word == "/dev/null" && words.last().is_some_and(|last| last == "<") {
            true => _ = words.pop(),
            false => words.push(word),
        }
    }
    words
}
/// How many words `command` has, where they stand in `line`, the words of a shell's command line, one after
/// another. A CLI puts its own before and after them.
pub fn given(line: &[Cow<str>], command: &str) -> Option<usize> {
    let command = words(command);
    let mut runs = line.windows(command.len().max(1));
    runs.any(|run| run == command).then_some(command.len())
}

/// What a program that Cargo built tests, run by itself: `core` of `core-1f0c9a3b5d7e2468`.
fn tests(program: &str) -> Option<&str> {
    let (name, hash) = program.rsplit_once('-')?;
    let cargo = hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    (cargo && !name.is_empty()).then_some(name)
}

/// What the runtime `program` was given to run, as its command names it, with what that is given in turn:
/// a script, Python's module by its name, or `--test` for the tests a runtime runs itself. None for a line of
/// code.
fn ran<'a>(program: &str, words: &'a [String]) -> Option<(&'a str, &'a [String])> {
    let own_tests = matches!(program, "bun" | "deno");
    let mut at = 0;
    loop {
        let rest = words.get(at + 1..).unwrap_or_default();
        match words.get(at)?.as_str() {
            "--test" if program == "node" => return Some(("--test", rest)),
            "test" if own_tests => return Some(("--test", rest)),
            "run" if own_tests => at += 1,
            "-m" if program.starts_with("py") => {
                return rest
                    .split_first()
                    .map(|(module, rest)| (module.as_str(), rest));
            }
            "-" | "-c" | "-e" | "-p" | "--eval" | "--print" => return None,
            option if TAKE_ONE.contains(&option) => at += 2,
            option if option.starts_with('-') => at += 1,
            loader if LOADERS.contains(&program_of(loader).as_str()) => at += 1,
            script => return Some((script, rest)),
        }
    }
}

/// The tool a runtime runs as `script`, with what it is `given`, where that is heavy work.
fn tool_run(program: &str, script: &str, given: &[String]) -> Option<String> {
    match script {
        "--test" => Some(match program {
            "node" => "node --test".into(),
            other => format!("{other} test"),
        }),
        script => tool(&program_of(script), given),
    }
}

/// The tool of this name, with the subcommand of what it is `given` that says so, where that is heavy work.
fn tool(named: &str, given: &[String]) -> Option<String> {
    let mut packages = PACKAGES.iter();
    let known = packages.find(|(package, _)| *package == named);
    let named = known.map_or(named, |(_, tool)| tool);
    let (tool, does) = TOOLS.iter().find(|(tool, _)| *tool == named)?;
    if goes_on(tool, given) {
        return None;
    }
    match does {
        [] => Some(tool.to_string()),
        does => {
            let first = subcommand(given);
            does.contains(&first.as_str())
                .then(|| format!("{tool} {first}"))
        }
    }
}

/// The first word something was `given` that is no option. What follows says what to test or how, as in
/// `vitest run src/watch` and `vite build --mode dev`.
fn subcommand(given: &[String]) -> String {
    let first = given.iter().find(|word| !word.starts_with('-'));
    first
        .map(|word| word.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Whether the tool or script `named` goes on until it is stopped, with what it was `given`.
fn goes_on(named: &str, given: &[String]) -> bool {
    let stays = |word: &String| {
        let word = word.to_ascii_lowercase();
        STAYING.contains(&word.as_str()) || (word == "-w" && builds::WATCH_BY_W.contains(&named))
    };
    STAYS.contains(&subcommand(given).as_str()) || given.iter().any(stays)
}

/// The name a script's last run is remembered by: as its command names it, whichever chat wrote that, with
/// the first word it was given, since a script may do several things. None for what only passes on to
/// others, as a package manager does, and for what goes on until it is stopped: something may wait for a
/// server to answer.
fn script_name(program: &str, script: &str, given: &[String]) -> Option<String> {
    let named = program_of(script);
    // As its file says, `serve.mjs`, or its package, `vite` without a word more.
    let serves = |line: &[&String]| {
        let line: Vec<&String> = line.iter().copied().chain(given).collect();
        builds::words_last(&line) == Some(true)
    };
    let (runtime, file) = (program.to_string(), script.to_string());
    if builds::PACKAGERS.contains(&named.as_str())
        || goes_on(&named, given)
        || serves(&[&runtime, &file])
        || serves(&[&named])
    {
        return None;
    }
    let path = script.replace('\\', "/").to_ascii_lowercase();
    // The same package in another checkout.
    let path = path
        .rsplit_once("node_modules/")
        .map_or(path.as_str(), |(_, inside)| inside);
    let does = given.first().filter(|word| {
        let letters = |c: char| c.is_ascii_alphabetic() || c == '-';
        word.len() <= 24 && !word.starts_with('-') && word.chars().all(letters)
    });
    let program = if program.starts_with("py") {
        "python"
    } else {
        program
    };
    let does = does.map(|word| format!(" {word}")).unwrap_or_default();
    Some(format!("{program} {path}{does}"))
}

/// What the name of a project's script holds where it tests, checks or builds.
const SCRIPT_WORDS: &[&str] = &[
    "build", "check", "e2e", "lint", "spec", "test", "tsc", "verify",
];

/// What of a command loads the computer.
enum Part {
    /// A tool, by the name `what` gives its program.
    Tool(String),
    /// A project's own script, by its name alone.
    Script,
    /// What runs where no job of a chat's tells of it, as an image that Docker builds.
    Elsewhere,
}

/// Whether `command`, as its agent wrote it, tests, checks or bundles a project. Builds have a weight of
/// their own (`builds::weight`). With `scripts` a project's own script counts by its name too
/// (`npm run test:unit`), which is all there is where nothing tells of what it starts.
pub fn says(command: &str, scripts: bool) -> bool {
    parts(command, true).iter().any(|part| match named(part) {
        Some(Part::Script) => scripts,
        said => said.is_some(),
    })
}

/// The first of `command` that tests, checks or bundles, as its agent wrote it.
pub fn weighs(command: &str) -> Option<String> {
    let heavy = |part: &Vec<String>| named(part).is_some();
    let part = parts(command, true).into_iter().find(heavy)?;
    Some(shortened(&part.join(" "), 160))
}

/// The programs `command` starts on this computer that weigh, by the names `what` gives them, and so nothing of
/// what it hands to WSL. None where something in it weighs that does not say what it starts, as a project's
/// build script does not.
pub fn starts(command: &str) -> Option<Vec<String>> {
    names(command, false)
}
/// Whether two commands do the same heavy work, by the names of all of it, what runs inside WSL too.
pub fn alike(one: &str, other: &str) -> bool {
    let all = |command: &str| {
        let sorted = |in_wsl: bool| {
            let mut names = names(command, in_wsl)?;
            names.sort();
            names.dedup();
            Some(names)
        };
        sorted(true)
            .zip(sorted(false))
            .filter(|(all, _)| !all.is_empty())
    };
    all(one).is_some_and(|names| all(other) == Some(names))
}
/// `starts`, and with `everywhere` also what runs inside WSL.
fn names(command: &str, everywhere: bool) -> Option<Vec<String>> {
    let mut names = vec![];
    for part in parts(command, everywhere) {
        let first = light::program_name(part.first()?);
        match named(&part) {
            Some(Part::Tool(name)) => names.push(name),
            // Nothing tells what it runs, so it is like no other.
            Some(Part::Elsewhere) if everywhere => return None,
            Some(Part::Elsewhere) => {}
            Some(Part::Script) => return None,
            None if builds::part_weight(&part).is_none() => {}
            None if weighs_by_name(&first) => names.push(builds::part_name(&part)?),
            None => return None,
        }
    }
    Some(names)
}

/// Each command of a line, in its words, those that its shells run among them, and those inside WSL where
/// `in_wsl`.
fn parts(command: &str, in_wsl: bool) -> Vec<Vec<String>> {
    let mut all = vec![];
    for part in light::statements_of(command, in_wsl) {
        match builds::core_of(&part, in_wsl) {
            Some(builds::Core::Line(line)) => all.extend(parts(line, in_wsl)),
            Some(builds::Core::Words(words)) => all.push(words.into_iter().cloned().collect()),
            None => {}
        }
    }
    all
}

fn named(words: &[String]) -> Option<Part> {
    let (first, given) = words.split_first()?;
    let program = light::program_name(first);
    let program = program.strip_suffix(".cmd").unwrap_or(&program);
    if let "docker" | "docker-compose" = program {
        return docker_builds(program, given).then_some(Part::Elsewhere);
    }
    if RUNTIMES.contains(&program) {
        let heavy = |(script, given)| tool_run(program, script, given);
        if let Some(name) = ran(program, given).and_then(heavy) {
            return Some(Part::Tool(name));
        }
    }
    if builds::PACKAGERS.contains(&program) {
        return packaged(program, given);
    }
    tool(program, given).map(Part::Tool)
}
fn packaged(program: &str, given: &[String]) -> Option<Part> {
    let (runs, at) = builds::packaged(program, given)?;
    let (word, given) = (&given[at], &given[at + 1..]);
    let name = builds::package(word);
    // `npx corepack pnpm@9 test`: one passes on to the next.
    if builds::PACKAGERS.contains(&name) {
        return packaged(name, given);
    }
    if runs != builds::Packaged::Script {
        if let Some(tool) = tool(&program_of(name), given).or_else(|| tool(name, given)) {
            return Some(Part::Tool(tool));
        }
    }
    (runs != builds::Packaged::Tool && says_script(word)).then_some(Part::Script)
}
/// Whether Docker builds an image with what it is `given`: `docker compose -f api.yml build`.
fn docker_builds(program: &str, given: &[String]) -> bool {
    let mut words = vec![];
    // `docker-compose`, as it was once called.
    words.extend((program == "docker-compose").then_some("compose"));
    let mut at = 0;
    while let Some(word) = given.get(at).filter(|_| words.len() < 2) {
        if !word.starts_with('-') {
            words.push(word);
        }
        at += 1 + usize::from(DOCKER_TAKES_ONE.contains(&word.as_str()));
    }
    let builds = |word: &String| matches!(word.as_str(), "--build" | "--build=true");
    match words[..] {
        ["build", ..] | ["builder" | "buildx" | "compose" | "image", "build"] => true,
        ["buildx", "bake"] => true,
        ["compose", "create" | "up"] => given[at..].iter().any(builds),
        // What follows its service is for the program there.
        ["compose", "run"] => {
            let mut rest = given[at..].iter();
            while let Some(word) = rest.next().filter(|word| word.starts_with('-')) {
                if builds(word) {
                    return true;
                }
                if DOCKER_RUN_TAKES_ONE.contains(&word.as_str()) {
                    rest.next();
                }
            }
            false
        }
        _ => false,
    }
}
fn says_script(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    !builds::script_lasts(&name) && SCRIPT_WORDS.iter().any(|word| name.contains(word))
}

/// What a script's path names: the package it lies in, or else its file.
fn program_of(script: &str) -> String {
    let path = script.replace('\\', "/").to_ascii_lowercase();
    let file = path.rsplit('/').next().unwrap_or_default();
    let file = file.split_once('.').map_or(file, |(stem, _)| stem);
    let Some((_, inside)) = path.rsplit_once("node_modules/") else {
        return file.into();
    };
    // `.bin/../vitest/vitest.mjs`, as npm's own launchers write it.
    let mut parts = inside
        .split('/')
        .filter(|part| !matches!(*part, "" | "." | ".." | ".bin"));
    match parts.next().unwrap_or_default() {
        // A package of several programs, one of which serves editors: `typescript/lib/tsserver.js`.
        "typescript" => file.trim_start_matches('_').into(),
        scope if scope.starts_with('@') => {
            format!("{scope}/{}", parts.next().unwrap_or_default())
        }
        package => package.into(),
    }
}

fn quoted(name: &str) -> String {
    format!("`{}`", shortened(&name.replace('`', "'"), 60))
}

/// The words of a command line as Windows' programs read theirs (`CommandLineToArgvW`): backslashes
/// count only before a quote.
pub(super) fn split(line: &str) -> Vec<String> {
    let (mut words, mut word, mut open, mut any) = (vec![], String::new(), false, false);
    let mut slashes = 0;
    for letter in line.chars() {
        if letter == '\\' {
            slashes += 1;
            continue;
        }
        let pairs = if letter == '"' { slashes / 2 } else { slashes };
        word.extend(std::iter::repeat_n('\\', pairs));
        let escaped = letter == '"' && slashes % 2 == 1;
        any |= slashes > 0;
        slashes = 0;
        match letter {
            '"' if !escaped => {
                open = !open;
                any = true;
            }
            ' ' | '\t' if !open => {
                if any {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            other => {
                word.push(other);
                any = true;
            }
        }
    }
    word.extend(std::iter::repeat_n('\\', slashes));
    if any || slashes > 0 {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the program that `command` starts is, by its file name and the whole of the line.
    fn told(command: &str) -> Option<(What, String)> {
        let first = split(command).first().cloned().unwrap_or_default();
        what(
            first.rsplit(['/', '\\']).next().unwrap_or_default(),
            Some(command),
        )
    }
    const NODE: &str = r#""C:\Program Files\nodejs\node.exe""#;

    #[test]
    fn a_shell_s_line_holds_the_command_it_was_given() {
        // As Claude Code starts Git Bash and Codex PowerShell, both seen on 2026-12-31.
        let bash = |run: &str| {
            let quoted = run.replace('"', r#"\""#).replace('\'', r#"'\"'\"'"#);
            let before = r#""C:\Program Files\Git\bin\..\usr\bin\bash.exe" -c "source /c/x/snapshot.sh 2>/dev/null || true && \builtin shopt -u extglob failglob 2>/dev/null || true && { eval"#;
            format!("{before} '{quoted}' < /dev/null; }} && pwd -P >| '/c/x/cwd'\"")
        };
        let powershell = |run: &str| {
            let quoted = run.replace('"', r#"\""#);
            format!("\"C:\\WINDOWS\\powershell.exe\" -Command \"try {{ [Console]::OutputEncoding=[System.Text.Encoding]::UTF8 }} catch {{}}\n{quoted}\"")
        };
        let holds = |line: &str, command: &str| given(&words(line), command);
        let agent = "cd 'C:\\a b' && echo \"it's \\\"done\\\"\" |\n  npx jest -t \"x\"";
        for line in [bash(agent), powershell(agent)] {
            assert_eq!(holds(&line, agent), Some(14), "{line}");
            assert_eq!(holds(&line, "npx jest -t x"), Some(4));
            // Not in this order, not one after another, not all of it, nothing.
            for other in ["jest npx", "npx -t", "npx jest -t x --bail", "", " "] {
                assert_eq!(holds(&line, other), None, "{other}");
            }
        }
        assert_eq!(holds("", "npx vitest run"), None);
        // Some versions close the input of what a pipe begins with.
        let piped = "node ship.mjs \"docker build .\" | tail -20";
        let closed = "node ship.mjs \"docker build .\" < /dev/null | tail -20";
        assert_eq!(holds(&bash(closed), piped), Some(8));
        // In Git Bash Windows' null file has another name.
        let quiet = "npx jest >nul 2> NUL; echo nul";
        let written = "npx jest >/dev/null 2> /dev/null; echo nul";
        assert_eq!(holds(&bash(written), quiet), Some(7));
        assert_eq!(holds(&powershell(quiet), quiet), Some(7));
        // What starts the shell is no part of what another command says.
        for shell in [bash as fn(&str) -> String, powershell] {
            let image = "powershell.exe -Command \"docker build .\"";
            assert_eq!(
                holds(&shell("node ship.mjs \"docker build .\""), image),
                None
            );
            let all = "bash.exe -c 'npx vitest run'";
            assert_eq!(holds(&shell("npx vitest run src/basic.test.ts"), all), None);
        }
    }

    #[test]
    fn builds_tests_and_checkers_are_heavy_and_named_by_nothing_else_they_were_given() {
        let node = |rest: &str| format!("{NODE} {rest}");
        let heavy = [
            (r#""C:\Users\u\.cargo\bin\cargo.exe" test --lib reservations"#.into(), "cargo test"),
            ("cargo +nightly clippy --all-targets".into(), "cargo clippy"),
            ("cargo b --release".into(), "cargo build --release"),
            // As npm's own launcher writes the path.
            (node(r#""C:\work\app\node_modules\.bin\\..\vitest\vitest.mjs" run src/a.test.ts"#), "vitest"),
            (
                node(r#""C:\work\app\node_modules\@playwright\test\cli.js" test tests/a.spec.ts --workers=2"#),
                "playwright test",
            ),
            (
                node("--max-old-space-size=8192 --import tsx ./node_modules/typescript/bin/tsc --noEmit"),
                "tsc",
            ),
            (node("node_modules/typescript/lib/_tsc.js -p ."), "tsc"),
            (
                node("/app/node_modules/.pnpm/svelte-check@4.0.0/node_modules/svelte-check/bin/svelte-check"),
                "svelte-check",
            ),
            // What it tests and how it builds are no commands of their own.
            (node("node_modules/vite/bin/vite.js build --mode dev"), "vite build"),
            (node("node_modules/vitest/vitest.mjs run watch"), "vitest"),
            (node("node_modules/vitest/vitest.mjs run src/dev"), "vitest"),
            (node("--test tests/"), "node --test"),
            ("bun test src".into(), "bun test"),
            ("python -m pytest -q".into(), "pytest"),
            ("php vendor/bin/phpunit --filter Login".into(), "phpunit"),
            (r"D:\app\target\debug\deps\core-1f0c9a3b5d7e2468.exe --test-threads=4".into(), "core"),
            ("ninja -C out".into(), "ninja"),
            ("cmake --build out --config Release".into(), "cmake --build"),
            (
                r#""D:\UE\Engine\Binaries\Win64\UnrealEditor-Cmd.exe" game.uproject -nullrhi"#.into(),
                "unrealeditor-cmd",
            ),
            // Other chats' agents read this name.
            (node("node_modules/cypress/bin/cypress run --env password=EXAMPLE42"), "cypress run"),
        ];
        for (command, name) in &heavy {
            let command: &String = command;
            assert_eq!(
                told(command),
                Some((What::Heavy, format!("`{name}`"))),
                "{command}"
            );
        }
        // What was given cannot always be read: then only a name that says it all does.
        assert!(what("ninja.exe", None).is_some());
        assert!(what("cargo.exe", None).is_none());
    }

    #[test]
    fn what_ends_at_once_or_goes_on_until_it_is_stopped_is_neither() {
        for command in [
            "cargo fmt --all --check",
            "cargo --version",
            "cargo metadata --format-version 1",
            "node node_modules/vite/bin/vite.js dev --port 1420",
            "node node_modules/vite/bin/vite.js preview",
            "node node_modules/vite/bin/vite.js --config review.config.mjs",
            "node node_modules/http-server/bin/http-server dist",
            "node node_modules/typescript/bin/tsc --watch",
            "node node_modules/typescript/bin/tsc -w",
            "node node_modules/eslint/bin/eslint.js --mcp",
            "node -e console.log(1)",
            "node -",
            "node node_modules/npm/bin/npm-cli.js run check",
            "node scripts/serve.mjs --port 80",
            "node node_modules/mcp-files/dist/index.js --stdio",
            "python -m http.server 8000",
            "git status",
            // What they run is told of by itself.
            r#"bash -c "cargo test""#,
            r#"powershell -Command "cargo build""#,
            r#"cmd /c "npx vitest run""#,
            "rustc -vV",
            "notes-2024.exe",
        ] {
            assert_eq!(told(command), None, "{command}");
        }
    }

    #[test]
    fn a_script_goes_by_its_name_and_the_first_word_it_was_given() {
        let script = |command: &str| match told(command) {
            Some((What::Script(name), label)) => (name, label),
            other => panic!("{command}: {other:?}"),
        };
        let one = |name: &str, label: &str| (name.to_string(), format!("`{label}`"));
        assert_eq!(script("node run.mjs"), one("node run.mjs", "node run.mjs"));
        assert_eq!(
            script(&format!(r"{NODE} D:\Work\QA\all.mjs --token=EXAMPLE42")),
            one("node d:/work/qa/all.mjs", "node all.mjs")
        );
        // A script may do several things, and a package lies in every checkout.
        assert_eq!(script("node cli.js bench 3").0, "node cli.js bench");
        assert_eq!(script("node cli.js status").0, "node cli.js status");
        assert_eq!(script("node cli.js EXAMPLE42").0, "node cli.js");
        assert_eq!(
            script("node C:/a/node_modules/wait-on/bin/wait-on tcp:80").0,
            script("node C:/b/node_modules/wait-on/bin/wait-on tcp:81").0
        );
        assert_eq!(
            script("python3 tools/fit.py").0,
            script("python tools/fit.py").0
        );
        assert_eq!(
            script("node node_modules/tsx/dist/cli.mjs scripts/run.ts").0,
            "node scripts/run.ts"
        );
        // Installs a browser, and formats: known by what they did, as any script.
        script("node node_modules/@playwright/test/cli.js install webkit");
        script("node node_modules/typescript/lib/tsserver.js");
    }

    #[test]
    fn a_command_says_whether_it_tests_checks_or_bundles() {
        let heavy = [
            "cd ~/olympus && pnpm vitest run src/a.test.ts",
            "npx playwright test --project=chromium",
            "npx -y vitest@3 run",
            "node node_modules/typescript/bin/tsc --noEmit",
            "vendor/bin/phpunit --filter Booking",
            "php artisan test",
            "python3 -m pytest -q",
            "bash -lc 'cd app && npx jest'",
            "timeout 900 npx eslint src",
            "bun test",
            "docker compose build api",
            "docker compose -f api.yml --profile dev build api",
            "docker compose -f api.yml up -d --build",
            "docker-compose -f api.yml build",
            "docker buildx build -t api .",
            "docker buildx --builder default build .",
            "docker compose up --build=true",
            "docker compose run --rm -e CI=1 --build web pytest",
            "npm --workspace web exec vitest run",
            "npx -p vitest vitest run",
            "yarn workspace web vitest run",
            "npx -y corepack pnpm vitest run",
            "wsl.exe -d Ubuntu --exec npx vitest run",
            "wsl -u root --cd /srv/app -- bash -lc 'npx playwright test'",
        ];
        for command in heavy {
            assert!(says(command, false), "{command}");
        }
        // By the name alone of what its project runs, where nothing else tells.
        let scripts = [
            "pnpm --filter api run typecheck:tsc",
            "pnpm -C apps/web test -- --run",
            "npm run build && echo done",
            "yarn e2e",
            "npm --workspace web run build:dev",
            "npm --cache /tmp/pkg run test",
            "corepack pnpm@9.15.9 run build",
            "yarn workspaces foreach -A run build",
            "yarn workspaces foreach -Ap --jobs 4 run build",
            "yarn workspaces foreach -A -p run build",
            "npm --workspace web run test",
            "npm run --workspace web test",
            "npm -w web test",
            "pnpm -w test",
            "yarn workspace web test",
            "wsl.exe -d Ubuntu --exec bash -lc 'pnpm run check'",
        ];
        for command in scripts {
            assert!(says(command, true) && !says(command, false), "{command}");
        }
        let light = [
            "pnpm install",
            "npm run dev",
            "pnpm run test:watch",
            "npx prettier --check src",
            "npx playwright install",
            "node scripts/patch.mjs",
            "grep -rn vitest src",
            "git commit -m 'test: build'",
            "docker compose up -d",
            "docker compose -f build.yml up -d",
            "docker compose run -d api echo --build",
            "npm run build:watch",
            "docker run build",
            "docker image ls build",
            "npm --workspace test run dev",
            "wsl --shutdown",
            "wsl.exe -l -v",
            "echo test",
        ];
        for command in light {
            assert!(!says(command, true), "{command}");
        }
        // What its programs will be called, where it says so.
        let named = |names: &[&str]| Some(names.iter().map(|name| name.to_string()).collect());
        for (command, names) in [
            (
                "cd app && npx vitest run && cargo test --lib",
                named(&["vitest", "cargo test"]),
            ),
            ("npx playwright test | tail -5", named(&["playwright test"])),
            ("wsl -- bash -lc 'npx jest'", named(&[])),
            (
                "cargo build; WSL.EXE -d Ubuntu --exec npm run test",
                named(&["cargo build"]),
            ),
            (
                "Set-Location src;wsl.exe -d Ubuntu --exec npm run test",
                named(&[]),
            ),
            (
                "timeout 600 wsl -- bash -s <<'EOF'\ncargo test\nEOF\nnpx jest",
                named(&["jest"]),
            ),
            (
                "powershell.exe -Command \"wsl --exec npm run test\"",
                named(&[]),
            ),
            (
                "@'\ncargo test\n'@ | wsl.exe -d Ubuntu --exec bash -s",
                named(&[]),
            ),
            ("cmd /c wsl.exe -d Ubuntu --exec npm run test", named(&[])),
            (
                "cmd /c wsl.exe -d Ubuntu --exec bash ./build.sh",
                named(&[]),
            ),
            (
                "UnrealEditor-Cmd.exe game.uproject -game",
                named(&["unrealeditor-cmd"]),
            ),
            ("pwsh Tools/Build.ps1; cargo build", None),
            ("npm run build", None),
            ("docker build . && npx vitest run", named(&["vitest"])),
            ("docker build .", named(&[])),
            ("node scripts/patch.mjs", named(&[])),
        ] {
            assert_eq!(starts(command), names, "{command}");
        }
        // Alike is what does the same work, whatever else it is told.
        let test = "npx eslint src";
        for (other, like) in [
            ("npx eslint src --quiet && echo done", true),
            ("npx eslint src; npx eslint web", true),
            ("docker build .; npx eslint src", false),
            ("wsl -- npx eslint src", false),
            ("npm run lint", false),
            ("echo done", false),
        ] {
            assert_eq!(alike(test, other), like, "{other}");
            assert_eq!(alike(other, test), like, "{other}");
        }
        // Nothing tells what Docker runs: like that is no other command.
        for (one, other) in [
            ("docker build .", "docker compose up --build -d"),
            ("cd web; docker build .", "cd api; docker build ."),
            ("docker build .", "docker build .; docker build ."),
        ] {
            assert!(!alike(one, other), "{one} / {other}");
        }
        assert!(!alike("echo a", "echo b") && !alike("npm run lint", "npm run lint"));
        // What goes into WSL, and what only names it.
        for (command, goes) in [
            ("wsl.exe -d Ubuntu --exec npm test", true),
            ("cd app; timeout 600 wsl -- bash -lc 'npx jest'", true),
            ("powershell.exe -Command \"wsl --exec npm run test\"", true),
            (
                "@'\ncargo test\n'@ | wsl.exe -d Ubuntu --exec bash -s",
                true,
            ),
            ("wsl.exe -d Ubuntu --exec bash -s < steps.sh", true),
            ("cmd /c wsl.exe -d Ubuntu --exec bash ./build.sh", true),
            ("MSYS_NO_PATHCONV=1 wsl.exe -e bash -lc 'ldd app'", true),
            ("cargo test --lib wsl", false),
            ("echo \"WSL: $(cat out.txt)\" # wsl.exe -- make", false),
            ("npx vitest run src/wsl.test.ts", false),
        ] {
            assert_eq!(builds::into_wsl(command), goes, "{command}");
        }
        // A build inside WSL is a build.
        let weight = builds::weight("wsl.exe -d Ubuntu --exec bash -lc 'cd app && cargo test'");
        assert_eq!(weight, Some(builds::Weight::Build));
        assert!(!light::is_light("wsl.exe -d Ubuntu --exec ls"));
    }

    #[test]
    fn a_command_line_is_read_as_windows_programs_read_theirs() {
        assert_eq!(
            split(r#""C:\a b\x.exe" -p "say \"hi\"" C:\dir\ "" end"#),
            [r"C:\a b\x.exe", "-p", r#"say "hi""#, r"C:\dir\", "", "end"]
        );
        assert_eq!(split(r#"a "b\\" c\\d"#), ["a", r"b\", r"c\\d"]);
        assert_eq!(split("  "), Vec::<String>::new());
    }
}
