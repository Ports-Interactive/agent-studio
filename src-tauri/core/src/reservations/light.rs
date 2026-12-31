//! Commands light enough to run while another chat measures this computer (chosen 2026-11-24):
//! reading files, listing folders, searching text and asking Git about the checkout, which end
//! in moments and use next to no CPU. Anything else, an unknown program included, waits. The
//! test is about load, not side effects, and leans towards waiting: a program this list does not
//! name makes the whole command wait. What agents read files with most, `sed`, `cut` and `awk`,
//! a command's `2>&1`, a comment, a POSIX shell's loops and conditions and a `$(…)` that only
//! reads are light since 2026-12-24, when 398 of the 1,245 commands measurements had held in a
//! month turned out to only read. A script block waits, unless
//! it is one a loop or a filter runs for each item and every statement in it is light (requested
//! 2026-11-27, after a PowerShell loop that only read files waited out a measurement), or an `if`'s
//! whose condition and blocks are (2026-11-28: Windows PowerShell has no `&&`, so its agents write
//! `git status; if ($?) { git log -1 }`), and so is a PowerShell variable set to a light command or
//! to a read-only .NET call. For a chat holding its repository's landing turn, Git's landing steps
//! are light as well (`is_landing_light`).

/// Programs that only read or print, by the name a command line calls them.
const PROGRAMS: &[&str] = &[
    "awk", "basename", "cat", "cd", "cmp", "column", "comm", "cut", "date", "df", "diff", "dir",
    "dirname", "echo", "egrep", "false", "fgrep", "file", "find", "fold", "gawk", "grep", "head",
    "hostname", "jq", "less", "ls", "more", "nl", "od", "paste", "popd", "printenv", "printf",
    "pushd", "pwd", "readlink", "realpath", "rg", "sed", "seq", "sleep", "sort", "stat", "strings",
    "tac", "tail", "test", "[", "[[", "tr", "true", "type", "uname", "uniq", "wc", "where",
    "which", "whoami", "xxd", // PowerShell's own aliases of the same.
    "cls", "gc", "gci", "gi", "gl", "sl", "sls", "select",
];
/// What a shell does itself, running no program.
const BUILTINS: &[&str] = &[
    ":", "break", "continue", "exit", "export", "read", "return", "set", "shift", "shopt", "unset",
    "wait",
];
/// Programs that run the command after their own options and times: `time ls`, `timeout 5s cat f`,
/// `xargs -0 grep x`, `wsl.exe -d Ubuntu --exec cargo test`.
const WRAPPERS: &[&str] = &[
    "builtin", "command", "nice", "time", "timeout", "wsl", "xargs",
];
/// PowerShell cmdlets that only read, look up or format: their verb or their whole name. A loop's
/// or a filter's own cmdlet is light once its block is (`without_blocks`).
const CMDLETS: &[&str] = &[
    "%",
    "?",
    "foreach",
    "foreach-object",
    "where",
    "format-list",
    "format-table",
    "join-path",
    "measure-object",
    "out-string",
    "resolve-path",
    "select-object",
    "select-string",
    "set-location",
    "sort-object",
    "split-path",
    "test-path",
    "where-object",
    "write-host",
    "write-output",
];
/// Git asked about the checkout, never changing it nor running its hooks.
const GIT: &[&str] = &[
    "blame",
    "branch",
    "cat-file",
    "describe",
    "diff",
    "grep",
    "log",
    "ls-files",
    "ls-tree",
    "merge-base",
    "reflog",
    "remote",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "show-ref",
    "status",
    "tag",
    "whatchanged",
];
/// Git's steps of landing a branch -- staging and committing it, fetching and merging the main
/// branch, pulling, pushing -- which a chat holding its repository's landing turn runs even while
/// another chat measures (requested 2026-11-28, after a bluevox landing waited 16.6 minutes behind
/// a measurement for a commit and a push of seconds, and its main branch moved meanwhile, which
/// cost it its whole pipeline again): a held turn holds up every chat waiting to land, and these
/// end in moments. They change the checkout and may run its hooks, so no other chat's run them.
const LANDING_GIT: &[&str] = &["add", "commit", "fetch", "merge", "pull", "push"];
/// The words an `if` leaves once its condition and blocks were read as light (`without_blocks`).
const KEYWORDS: &[&str] = &["if", "elseif", "else"];
/// The words a POSIX shell's loop or condition puts before a statement of its own: `if [ -f a ]`,
/// `then cat a`, `do grep x "$f"`.
const OPENERS: &[&str] = &["!", "do", "elif", "else", "if", "then", "until", "while"];
/// The words that end one, on their own or with where its output goes: `done < list.txt`.
const CLOSERS: &[&str] = &["done", "fi"];
/// What stands for a substitution that only reads: no program goes by it, so one that names the
/// program to run still makes its command wait.
pub(crate) const PRINTED: &str = "\u{1}";

/// What a command may run and still be light.
#[derive(Clone, Copy)]
struct Rules {
    /// Git's landing steps too (`LANDING_GIT`).
    landing: bool,
}

/// Whether a line is one a CLI hook put before the agent's command, running a script under a
/// hooks folder, as `primaryCommand` in `src/lib/tool-presentation.ts` tells them: a Codex
/// `PreToolUse` hook may prepend one to every command it lets run.
pub fn hook_line(line: &str) -> bool {
    static LINE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    LINE.get_or_init(|| {
        regex::Regex::new(
            r#"(?i)^(?:&\s*)?["']?(?:node|python3?|py|pwsh|powershell|bash|sh|deno|bun)(?:\.exe)?["']?\s+["']?[^"'\s]*[\\/]hooks?[\\/]"#,
        )
        .expect("the hook line pattern")
    })
    .is_match(line.trim())
}

/// Whether an MCP server's tools run elsewhere, so a call to one loads this computer no more than
/// a light command: claude.ai's connectors (`claude_ai_…` in Claude Code), the server through which
/// a chat's Claude Code keeps pages on claude.ai (`claude-artifacts`) and Codex's apps
/// (`codex_apps`). Every other server may drive a program here, as unreal-mcp drives an editor.
pub fn remote_server(server: &str) -> bool {
    server.starts_with("claude_ai_") || matches!(server, "claude-artifacts" | "codex_apps")
}

/// A command as its agent wrote it, without the lines CLI hooks put before it.
pub fn own(command: &str) -> String {
    command
        .lines()
        .filter(|line| !hook_line(line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether every part of `command` is light. Parts are what `&&`, `||`, `;`, `|` and line
/// breaks separate.
pub fn is_light(command: &str) -> bool {
    light(command, Rules { landing: false })
}

/// Whether every part of `command` is light or one of Git's landing steps (`LANDING_GIT`): what a
/// chat holding its repository's landing turn runs while another chat measures.
pub fn is_landing_light(command: &str) -> bool {
    light(command, Rules { landing: true })
}

fn light(command: &str, rules: Rules) -> bool {
    let command = uncommented(command);
    let Some(command) = without_substitutions(command.trim(), rules) else {
        return false;
    };
    if command.is_empty() {
        return false;
    }
    // What a backtick or a program a variable holds runs cannot be told from here.
    if ["`", "<(", ">(", "Invoke-", "iex"]
        .iter()
        .any(|mark| command.contains(mark))
        || calls_a_variable(&command)
    {
        return false;
    }
    let Some(flat) = without_blocks(&command, rules) else {
        return false;
    };
    let parts = parts(&flat);
    !parts.is_empty() && parts.iter().all(|part| light_part(part, rules))
}

/// `command` without its comments: from a `#` that begins a word, outside quotes, to the end of its
/// line. An apostrophe in one opens no quote.
fn uncommented(command: &str) -> String {
    let (mut out, mut quote, mut begins) = (String::new(), None, true);
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '#' && begins => {
                while chars.next_if(|next| *next != '\n').is_some() {}
                continue;
            }
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
        begins = quote.is_none() && (c.is_whitespace() || matches!(c, ';' | '|' | '&'));
        out.push(c);
    }
    out
}

/// `command` with every `$(…)` that only runs light commands taken out, what it prints being a
/// word of the command around it, and every `$((…))`, which only counts. None when one runs
/// anything else, or does not close.
fn without_substitutions(command: &str, rules: Rules) -> Option<String> {
    let nested = Nested::of(command);
    let runs_light = |text: &String| {
        let counts = text.starts_with('(') && text.ends_with(')');
        counts || light(text, rules)
    };
    (nested.closed && nested.inside.iter().all(runs_light)).then_some(nested.around)
}

/// A command and the commands its `$(…)` run.
struct Nested {
    /// The command, with what each prints standing for it (`PRINTED`).
    around: String,
    /// What they run, first to last, each likewise.
    inside: Vec<String>,
    /// Every one closed; one that did not stays the text it is.
    closed: bool,
}
impl Nested {
    fn of(command: &str) -> Self {
        /// A command being read: how far, in which quote and in how many parentheses of its own.
        #[derive(Default)]
        struct Frame {
            place: usize,
            read: String,
            quote: Option<char>,
            depth: usize,
        }
        let (mut frames, mut inside, mut opened) = (vec![], vec![], 0);
        let mut frame = Frame::default();
        let mut chars = command.chars().peekable();
        while let Some(c) = chars.next() {
            // One in double quotes runs too; in single ones it is text.
            if c == '$' && frame.quote != Some('\'') && chars.next_if_eq(&'(').is_some() {
                opened += 1;
                let within = Frame {
                    place: opened,
                    ..Frame::default()
                };
                frames.push(std::mem::replace(&mut frame, within));
                continue;
            }
            match (frame.quote, c) {
                (Some(quote), _) if quote == c => frame.quote = None,
                (None, '"' | '\'') => frame.quote = Some(c),
                (None, '(') => frame.depth += 1,
                (None, ')') if frame.depth > 0 => frame.depth -= 1,
                (None, ')') => {
                    if let Some(around) = frames.pop() {
                        let within = std::mem::replace(&mut frame, around);
                        inside.push((within.place, within.read));
                        frame.read.push_str(PRINTED);
                        continue;
                    }
                }
                _ => {}
            }
            frame.read.push(c);
        }
        let closed = frames.is_empty();
        while let Some(around) = frames.pop() {
            let within = std::mem::replace(&mut frame, around);
            frame.read.push_str("$(");
            frame.read.push_str(&within.read);
        }
        inside.sort_by_key(|(place, _)| *place);
        Self {
            around: frame.read,
            inside: inside.into_iter().map(|(_, read)| read).collect(),
            closed,
        }
    }
}

/// Whether `&` runs what a variable holds, `& $exe build`, which names no program this can judge.
fn calls_a_variable(command: &str) -> bool {
    command
        .match_indices('&')
        .any(|(at, _)| command[at + 1..].trim_start().starts_with('$'))
}

/// Cmdlets, by the names a command line calls them, that run their block for each item they are
/// given, as a filter, a loop or a sort key.
const BLOCK_OWNERS: &[&str] = &[
    "%",
    "?",
    "foreach",
    "foreach-object",
    "sort-object",
    "where",
    "where-object",
];

/// `command` with its script blocks taken out once each reads as light: the block a
/// `ForEach-Object` or a `Where-Object` runs for each item (`%`, `?`, `foreach` and `where` too),
/// a `foreach (...)` loop's with its head, and an `if (...)`'s, an `elseif (...)`'s and an
/// `else`'s with their conditions, each of whose statements is itself light; the keywords stay,
/// light themselves. None when a block is anything else, such as a `while`, a function or a
/// hashtable, or holds what is not light, or when its braces do not match.
fn without_blocks(command: &str, rules: Rules) -> Option<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            out.push(c);
            index += 1;
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                out.push(c);
                index += 1;
                continue;
            }
            '}' => return None,
            '{' => {}
            _ => {
                out.push(c);
                index += 1;
                continue;
            }
        }
        let end = closing(&chars, index, '{', '}')?;
        // `{}` stands for the item in `xargs -I{} cat {}`: it holds nothing to run.
        if end == index + 1 && !out.trim_end().ends_with(')') {
            out.push_str("{}");
            index = end + 1;
            continue;
        }
        let body: String = chars[index + 1..end].iter().collect();
        if !body.trim().is_empty() && !light(&body, rules) {
            return None;
        }
        let before = out.trim_end();
        if let Some(head) = before.strip_suffix(')') {
            // `foreach ($item in $list) { ... }` and `if ($?) { ... }`: the head and the block go
            // once both read as light, and the keyword stays, light itself, for the statement to
            // have a word.
            let open = head.rfind('(')?;
            let (word, inside) = (head[..open].trim_end(), &head[open + 1..]);
            let keyword = word.rsplit(char::is_whitespace).next().unwrap_or(word);
            let light_head = match keyword.to_ascii_lowercase().as_str() {
                "foreach" => light_loop_head(inside, rules),
                "if" | "elseif" => light_condition(inside, rules),
                _ => false,
            };
            if !light_head {
                return None;
            }
            let kept = word.len();
            out.truncate(kept);
        } else {
            let owner = before.rsplit(char::is_whitespace).next().unwrap_or(before);
            let owner = owner.to_ascii_lowercase();
            if !BLOCK_OWNERS.contains(&owner.as_str()) && owner != "else" {
                return None;
            }
        }
        index = end + 1;
    }
    quote.is_none().then_some(out)
}

/// Where what `opens` at `open` closes, the same signs inside quotes left alone.
fn closing(chars: &[char], open: usize, opens: char, closes: char) -> Option<usize> {
    let (mut depth, mut quote) = (0usize, None);
    for (index, &c) in chars.iter().enumerate().skip(open) {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            c if c == opens => depth += 1,
            c if c == closes => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// An `if`'s or an `elseif`'s condition that runs nothing heavy, `not` or `!` before it or not:
/// a variable read or compared, such as whether the last command succeeded (`$?`) or its exit
/// code (`$LASTEXITCODE -eq 0`), or a light command (`Test-Path out.txt`). Never one that calls,
/// groups or assigns.
fn light_condition(inside: &str, rules: Rules) -> bool {
    let text = inside.trim();
    let text = match text.strip_prefix('!') {
        Some(rest) => rest.trim_start(),
        None if text
            .get(..5)
            .is_some_and(|not| not.eq_ignore_ascii_case("-not ")) =>
        {
            text[5..].trim_start()
        }
        None => text,
    };
    if text.is_empty() || text.contains(['(', ')', '{', '}']) {
        return false;
    }
    let read = match parts(text).as_slice() {
        [words] => words.split_first().is_some_and(|(first, rest)| {
            first.strip_prefix('$').is_some_and(|name| {
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '?'))
            }) && rest
                .first()
                .is_none_or(|operator| OPERATORS.contains(&operator.to_ascii_lowercase().as_str()))
        }),
        _ => false,
    };
    read || light(text, rules)
}

/// A `foreach` loop's head, `$item in what`, that runs nothing heavy: what it walks is a variable,
/// a list of quoted words, or a light command.
fn light_loop_head(inside: &str, rules: Rules) -> bool {
    // Lower case keeps every byte where it was, so where ` in ` stands holds in `inside` too.
    let Some(at) = inside.to_ascii_lowercase().find(" in ") else {
        return false;
    };
    let (item, what) = (inside[..at].trim(), inside[at + 4..].trim());
    let variable = |text: &str| {
        text.strip_prefix('$').is_some_and(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':'))
        })
    };
    variable(item)
        && (variable(what) || quoted_list(what) || (!what.contains('(') && light(what, rules)))
}

/// `'a', "b"`: quoted words separated by commas, which name things rather than run them.
fn quoted_list(text: &str) -> bool {
    let mut quote = None;
    let mut inside_any = false;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                inside_any = true;
            }
            None if c == ',' || c.is_whitespace() => {}
            None => return false,
        }
    }
    quote.is_none() && inside_any
}

/// .NET members a PowerShell line may call that only read or compute, by how the call begins.
const READ_ONLY_CALLS: &[&str] = &[
    "[io.file]::readall",
    "[system.io.file]::readall",
    "[io.file]::exists",
    "[system.io.file]::exists",
    "[io.directory]::exists",
    "[system.io.directory]::exists",
    "[io.path]::",
    "[system.io.path]::",
    "[regex]::",
    "[math]::",
    "[string]::",
    "[convert]::",
    "[text.encoding]::",
    "[system.text.encoding]::",
    "[datetime]::",
    "[datetimeoffset]::",
    "[timespan]::",
];

/// The parts of a command line, split where `&&`, `||`, `;`, `|` and line breaks stand outside
/// quotes, each as its words with quotes taken away. The `&` of `2>&1`, `>&2` and `&>log` says
/// where output goes, and separates nothing.
fn parts(command: &str) -> Vec<Vec<String>> {
    let command = uncommented(command);
    let (mut parts, mut words, mut word) = (vec![], vec![], String::new());
    let (mut quote, mut quoted) = (None, false);
    let end_word = |words: &mut Vec<String>, word: &mut String, quoted: &mut bool| {
        if *quoted || !word.is_empty() {
            words.push(std::mem::take(word));
        }
        *quoted = false;
    };
    let (mut chars, mut before) = (command.chars().peekable(), None);
    while let Some(c) = chars.next() {
        // The sign before this one, unless a quote ended there.
        let redirects = before == Some('>') || chars.peek() == Some(&'>');
        before = quote.is_none().then_some(c);
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                quoted = true;
            }
            None if c == '&' && redirects => word.push(c),
            None if matches!(c, '\n' | ';' | '|' | '&') => {
                end_word(&mut words, &mut word, &mut quoted);
                if !words.is_empty() {
                    parts.push(std::mem::take(&mut words));
                }
            }
            None if c.is_whitespace() => end_word(&mut words, &mut word, &mut quoted),
            None => word.push(c),
        }
    }
    end_word(&mut words, &mut word, &mut quoted);
    if !words.is_empty() {
        parts.push(words);
    }
    parts
}

/// Every command `command` runs, each as its words: its `parts`, those inside its loops,
/// conditions, script blocks, subshells and substitutions among them, without what only stands
/// before one (`do`, `if`, `$out =`, `LANG=C`, `timeout 600`). `builds` finds a build in any of them:
/// until 2026-12-24 one in a loop, in parentheses or behind `timeout` started without asking for a
/// slot, 2,738 in a month. A variable stands for the path or name it was given, and a text the
/// command writes (a heredoc) is no command of its own unless a shell runs it.
pub(crate) fn statements(command: &str) -> Vec<Vec<String>> {
    statements_of(command, true)
}
/// The same, without those it hands to WSL unless `in_wsl`.
pub(super) fn statements_of(command: &str, in_wsl: bool) -> Vec<Vec<String>> {
    let mut named: Vec<(String, String)> = vec![];
    let mut found = vec![];
    for words in written(command, in_wsl) {
        // `$build = 'Tools/Build.ps1'` runs nothing, and `& $build` runs that.
        match words.as_slice() {
            [name, equals, value] if name.starts_with('$') && equals == "=" => {
                named.push((name.to_lowercase(), value.clone()));
                continue;
            }
            [set] if assignment(set) => {
                if let Some((name, value)) = set.split_once('=') {
                    named.push((format!("${}", name.to_lowercase()), value.into()));
                }
                continue;
            }
            _ => {}
        }
        if !in_wsl && goes_into_wsl(&words) {
            continue;
        }
        let stands_for = |word: &String| {
            let name = word.starts_with('$').then(|| word.to_lowercase())?;
            let given = named.iter().rev().find(|(known, _)| *known == name)?;
            Some(given.1.clone())
        };
        let words: Vec<String> = bare(&words)
            .iter()
            .map(|word| stands_for(word).unwrap_or_else(|| word.clone()))
            .collect();
        if !words.is_empty() {
            found.push(words);
        }
    }
    found
}

/// Each statement as `command` writes it, those of nested commands and of the texts its shells run among
/// them, inside WSL only with `in_wsl`.
pub(super) fn written(command: &str, in_wsl: bool) -> Vec<Vec<String>> {
    let mut texts = std::collections::VecDeque::from([command.to_string()]);
    let mut found = vec![];
    while let Some(text) = texts.pop_front() {
        let (text, run) = without_texts(&text, in_wsl);
        texts.extend(run);
        let nested = Nested::of(&uncommented(&text));
        texts.extend(nested.inside);
        found.extend(parts(&opened(&nested.around)));
    }
    found
}

/// `words` without what only stands before the command they run.
pub(super) fn bare(mut words: &[String]) -> &[String] {
    while let Some(rest) = behind(words) {
        words = rest;
    }
    words
}
/// `words` without the first thing that only stands before the command they run; None where that comes first.
fn behind(words: &[String]) -> Option<&[String]> {
    match words {
        [first, rest @ ..] if OPENERS.contains(&first.as_str()) || assignment(first) => Some(rest),
        [name, equals, rest @ ..] if name.starts_with('$') && equals == "=" => Some(rest),
        [first, ..] if WRAPPERS.contains(&program_name(first).as_str()) => {
            Some(wrapped(words).unwrap_or_default())
        }
        _ => None,
    }
}
/// Whether `words` hand their command to WSL.
pub(super) fn goes_into_wsl(mut words: &[String]) -> bool {
    let wsl = |words: &[String]| {
        words
            .first()
            .is_some_and(|first| program_name(first) == "wsl")
    };
    while !wsl(words) {
        match behind(words) {
            Some(rest) => words = rest,
            None => return false,
        }
    }
    true
}

/// Shells, by the names a command line calls them, which run a text they are given.
const SHELLS: &[&str] = &[
    "bash",
    "cmd",
    "dash",
    "powershell",
    "pwsh",
    "sh",
    "ssh",
    "wsl",
    "zsh",
];

/// `command` without the texts it hands to what it runs, a POSIX shell's heredocs and PowerShell's
/// here-strings, whose quotes and braces say nothing of the command around them; and each of them after
/// the line that takes it.
pub(crate) fn handed(command: &str) -> (String, Vec<(String, String)>) {
    if !["<<", "@'", "@\""]
        .iter()
        .any(|sign| command.contains(sign))
    {
        return (command.to_string(), vec![]);
    }
    let lines: Vec<&str> = command.lines().collect();
    // Where the lines that may end a text stand, by what they say or begin with.
    let mut ends = std::collections::HashMap::<&str, Vec<usize>>::new();
    for (at, line) in lines.iter().enumerate() {
        let line = line.trim();
        let here = line.get(..2).filter(|here| ["'@", "\"@"].contains(here));
        ends.entry(here.unwrap_or(line)).or_default().push(at);
    }
    let (mut out, mut texts) = (Vec::<String>::new(), vec![]);
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        let written = line.trim_end();
        let here = ["@'", "@\""]
            .into_iter()
            .find(|sign| written.ends_with(sign));
        let begins = match here {
            Some(sign) => Some((format!("{}@", &sign[1..]), written.len() - 2)),
            None => heredoc(line),
        };
        // A sign that nothing ends, as `a << b` in a program's text, begins none.
        let end = begins.as_ref().and_then(|(mark, _)| {
            let ends = ends.get(mark.as_str())?;
            let next = ends.partition_point(|end| *end < at);
            ends.get(next).map(|end| end - at)
        });
        let (Some((mark, cut)), Some(length)) = (begins, end) else {
            out.push(line.to_string());
            continue;
        };
        let text = lines[at..at + length].join("\n");
        at += length + 1;
        // What follows the sign on its line, or PowerShell's end mark on its own, goes on.
        let rest = match mark.ends_with('@') {
            true => &lines[at - 1].trim_start()[2..],
            false => line[cut..].split_once(mark.as_str()).map_or("", |(_, r)| r),
        };
        let line = format!(
            "{} '' {}",
            &line[..cut],
            rest.trim_start_matches(['\'', '"'])
        );
        // The command it is given to: where its line begins, a quote may stand open.
        let from = line[..cut].rfind([';', '|', '&']).map_or(0, |at| at + 1);
        texts.push((line[from..].to_string(), text));
        out.push(line);
    }
    (out.join("\n"), texts)
}

/// The same with those of the texts a shell runs: handed to one, or written to a script the command names
/// again. One inside WSL counts only with `in_wsl`.
fn without_texts(command: &str, in_wsl: bool) -> (String, Vec<String>) {
    let (out, texts) = handed(command);
    let named = out.to_lowercase();
    let run = texts
        .into_iter()
        .filter(|(taker, _)| {
            let taken = parts(taker).into_iter().next().unwrap_or_default();
            // `cat <<'EOF' | bash`: its line goes on with a shell.
            let piped = taker
                .split_once("''")
                .and_then(|(_, next)| next.trim_start().strip_prefix('|'))
                .and_then(|next| parts(next).into_iter().next())
                .unwrap_or_default();
            if !in_wsl && (goes_into_wsl(&taken) || goes_into_wsl(&piped)) {
                return false;
            }
            let shell = |word: &String| SHELLS.contains(&program_name(word).as_str());
            let into = taken.iter().position(|word| word.ends_with('>'));
            let file = into
                .and_then(|at| taken.get(at + 1))
                .map(|file| program_name(file));
            let script = file.is_some_and(|file| {
                let known = [".sh", ".ps1", ".bat", ".cmd"];
                known.iter().any(|kind| file.ends_with(kind))
                    && named.matches(file.as_str()).count() > 1
            });
            taken.iter().chain(&piped).any(shell) || script
        })
        .map(|(_, text)| text)
        .collect();
    (out, run)
}

/// The mark that ends the heredoc `line` begins, and where its `<<` stands.
fn heredoc(line: &str) -> Option<(String, usize)> {
    let at = line
        .find("<<")
        .filter(|at| !line[at + 2..].starts_with('<'))?;
    let rest = line[at + 2..].trim_start_matches('-').trim_start();
    let mark: String = rest
        .trim_start_matches(['\'', '"', '\\'])
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let named = mark.starts_with(|c: char| c.is_alphabetic() || c == '_');
    named.then_some((mark, at))
}

/// `command` with a line break wherever a group of commands opens or closes: a script block or a
/// subshell. A brace or a parenthesis inside a word, such as `${HOME}`, `a{b,c}` or a method's
/// call, groups none.
fn opened(command: &str) -> String {
    let (mut out, mut open, mut quote) = (String::new(), Vec::<(char, bool)>::new(), None);
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        if quote.is_some() || matches!(c, '"' | '\'') {
            quote = match quote {
                None => Some(c),
                Some(q) if q == c => None,
                quote => quote,
            };
            out.push(c);
            continue;
        }
        match c {
            '{' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push_str("{}");
            }
            '(' | '{' => {
                let begins = out.is_empty()
                    || out.ends_with(|c: char| c.is_whitespace() || ";|&!<>@".contains(c));
                // `if ($?){`, `%{` and `?{` open a block too.
                let groups = begins || (c == '{' && out.ends_with([')', '%', '?']));
                open.push((if c == '(' { ')' } else { '}' }, groups));
                out.push(if groups { '\n' } else { c });
            }
            ')' | '}' => {
                let groups = open.pop_if(|(closes, _)| *closes == c);
                out.push(if groups.is_some_and(|(_, groups)| groups) {
                    '\n'
                } else {
                    c
                });
            }
            _ => out.push(c),
        }
    }
    out
}

/// PowerShell's comparison and format operators, which a statement reading a variable may apply.
const OPERATORS: &[&str] = &[
    "-and",
    "-as",
    "-contains",
    "-eq",
    "-f",
    "-ge",
    "-gt",
    "-in",
    "-is",
    "-isnot",
    "-join",
    "-le",
    "-like",
    "-lt",
    "-match",
    "-ne",
    "-not",
    "-notcontains",
    "-notin",
    "-notlike",
    "-notmatch",
    "-or",
    "-replace",
    "-split",
];

/// A statement that only reads a variable, as a loop's or a filter's block does: `$_.FullName`,
/// `$_.Length -gt 100`, `$_ -match 'error'`. A bare `$name` is not one, since a POSIX shell runs
/// the program it holds, nor is a path built on one (`$UE/Build.bat`), nor a method's call.
fn reads_a_variable(words: &[String]) -> bool {
    let Some((first, rest)) = words.split_first() else {
        return false;
    };
    let property = first
        .strip_prefix('$')
        .and_then(|name| name.split_once('.'))
        .is_some_and(|(name, member)| !name.is_empty() && !member.is_empty());
    (first == "$_" || property)
        && !first.contains(['/', '\\'])
        && !words.iter().any(|word| word.contains('('))
        && rest
            .first()
            .is_none_or(|operator| OPERATORS.contains(&operator.to_ascii_lowercase().as_str()))
}

/// Whether one of a command's `statements` only reads.
pub(super) fn is_light_part(words: &[String]) -> bool {
    !words.is_empty() && light_part(words, Rules { landing: false })
}

fn light_part(words: &[String], rules: Rules) -> bool {
    // What an `if` left once its condition and blocks read as light (`without_blocks`).
    if words
        .iter()
        .all(|word| KEYWORDS.contains(&word.to_ascii_lowercase().as_str()))
    {
        return true;
    }
    // A POSIX shell's loop or condition: the statement its word stands before, a head that only
    // names what a loop walks, or its end.
    if OPENERS.contains(&words[0].as_str()) {
        return words.len() == 1 || light_part(&words[1..], rules);
    }
    if CLOSERS.contains(&words[0].as_str()) || (words[0] == "for" && !words[1..].is_empty()) {
        return true;
    }
    // A PowerShell variable set to what follows: `$text = Get-Content log.txt -Raw`.
    let words = match words {
        [name, equals, rest @ ..] if name.starts_with('$') && equals == "=" => rest,
        _ => words,
    };
    let Some(start) = words.iter().position(|word| !assignment(word)) else {
        // Only variable assignments.
        return true;
    };
    let words = &words[start..];
    let first = words[0].to_ascii_lowercase();
    if READ_ONLY_CALLS.iter().any(|call| first.starts_with(call)) || reads_a_variable(words) {
        return true;
    }
    let program = program_name(&words[0]);
    if program == "git" {
        // Options before the subcommand, such as -C path or --no-pager. `-C` takes a value.
        let mut rest = words[1..].iter().peekable();
        while let Some(word) = rest.next_if(|word| word.starts_with('-')) {
            if word == "-C" || word == "-c" {
                rest.next();
            }
        }
        return rest.next().is_some_and(|sub| {
            let sub = sub.to_ascii_lowercase();
            if rules.landing && LANDING_GIT.contains(&sub.as_str()) {
                return true;
            }
            GIT.contains(&sub.as_str())
                // A branch, tag or remote that lists rather than changes.
                && match sub.as_str() {
                    "branch" | "tag" | "remote" => rest.all(|word| {
                        word.starts_with('-')
                            && !matches!(
                                word.as_str(),
                                "-d" | "-D" | "-m" | "-M" | "-f" | "--delete" | "--move" | "--force"
                            )
                    }),
                    _ => true,
                }
        });
    }
    // Whatever it runs, it may have to start all of WSL first.
    if program == "wsl" {
        return false;
    }
    if WRAPPERS.contains(&program.as_str()) {
        // `command -v rg` says where a program is, and runs none.
        return match wrapped(words) {
            Some(runs) => light_part(runs, rules),
            None => program == "command" && words.len() > 1,
        };
    }
    // `find … -exec grep x {} +` runs what stands after it.
    if program == "find" {
        let runs = words
            .iter()
            .position(|word| matches!(word.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir"));
        return runs.is_none_or(|at| {
            let rest = &words[at + 1..];
            !rest.is_empty() && light_part(rest, rules)
        });
    }
    PROGRAMS.contains(&program.as_str())
        || BUILTINS.contains(&program.as_str())
        || CMDLETS.contains(&program.as_str())
        || program.starts_with("get-")
        || program.starts_with("format-")
}

/// What a wrapper (`WRAPPERS`) runs: its words after its options, their values and `timeout`'s
/// time. None when it runs nothing, as `command -v`.
fn wrapped(words: &[String]) -> Option<&[String]> {
    let program = program_name(words.first()?);
    // The options whose value is a word of its own, which names no program: `xargs -I % cat %`.
    let valued: &[&str] = match program.as_str() {
        "xargs" => &[
            "-a",
            "-d",
            "-E",
            "-I",
            "-L",
            "-n",
            "-P",
            "-s",
            "--arg-file",
            "--delimiter",
            "--max-args",
            "--max-chars",
            "--max-procs",
        ],
        "timeout" => &["-k", "-s", "--kill-after", "--signal"],
        "nice" => &["-n", "--adjustment"],
        "time" => &["-f", "-o", "--format", "--output"],
        "wsl" => &[
            "-d",
            "-u",
            "--cd",
            "--distribution",
            "--distribution-id",
            "--shell-type",
            "--user",
        ],
        _ => &[],
    };
    let mut at = 1;
    while let Some(word) = words.get(at).filter(|word| word.starts_with('-')) {
        if program == "command" && matches!(word.as_str(), "-v" | "-V") {
            return None;
        }
        at += if valued.contains(&word.as_str()) {
            2
        } else {
            1
        };
    }
    at += usize::from(program == "timeout");
    words.get(at..).filter(|runs| !runs.is_empty())
}

/// `NAME=value`, which a POSIX shell sets for the command after it.
fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// The program a word names: its file name without folders or `.exe`, in lower case.
pub(crate) fn program_name(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    name.strip_suffix(".exe").map(String::from).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_a_cli_hook_put_before_the_command_is_not_the_agent_s() {
        // A user's Codex PreToolUse hook prepends one to every command it lets run.
        let command = "node \"C:/Users/u/.codex/hooks/claude-context/context-hook.cjs\" --record-cwd 2d2a\ngit status --short";
        assert!(hook_line(command.lines().next().unwrap()));
        assert_eq!(own(command), "git status --short");
        assert!(is_light(&own(command)));
        assert!(!is_light(command));
        for line in [
            "& node.exe C:\\x\\hooks\\gate.js",
            "python3 ~/.claude/hook/check.py",
            "bash ./hooks/pre.sh",
        ] {
            assert!(hook_line(line), "{line}");
        }
        for line in [
            "node build.js",
            "git status",
            "npm run hooks",
            "node scripts/webhooks.js",
        ] {
            assert!(!hook_line(line), "{line}");
        }
    }

    #[test]
    fn reading_listing_searching_and_asking_git_are_light() {
        for command in [
            "git status",
            "git -C /repo --no-pager log --oneline -5",
            "git diff --stat && git show HEAD:src/main.rs | head -40",
            "ls -la src; cat README.md",
            "rg -n \"fn main|struct Broker\" src | wc -l",
            "cd C:/work/game && git status",
            "Get-ChildItem -Recurse src | Select-Object -First 5",
            "Get-Content log.txt -Tail 20",
            "Select-String -Path *.log -Pattern error",
            "& \"C:\\Program Files\\Git\\bin\\git.exe\" status",
            "LANG=C grep -rn TODO .",
            "git branch --list",
            "git tag",
            "echo done",
            "find . -name '*.uproject'",
        ] {
            assert!(is_light(command), "{command}");
        }
    }

    /// Commands measurements held in the month before 2026-12-24, though they only read.
    #[test]
    fn what_agents_read_files_with_is_light() {
        for command in [
            "sed -n 1,400p crates/bv-render/src/gpu.rs",
            "cd \"D:/Unreal Projects/bluevox\" && sed -n '682,856p' Docs/PlayerView.md | cut -c1-900",
            "grep -rn \"TODO\" Source --include=*.cpp | cut -c1-200; tail -3 log.txt",
            "ls -la SourceArt/UI/Fonts Content/UI/Fonts 2>&1 | head -30",
            "git log --oneline -5 2>&1; cat out.txt &> /dev/null",
            "cat a.txt >&2",
            "awk '{print $1}' names.txt | sort | uniq -c",
            "diff <a.txt b.txt; od -c a.txt | head -2; df -h",
            "# what the notes say, it's all here\ncat notes.md # and why",
            "git status # not cargo build",
            "S=\"C:/tmp/x\"; cat \"$S/a.txt\"; export LANG=C; set -e",
            "for f in a.txt b.txt; do echo \"== $f\"; sed -n 1,5p \"$f\"; done | head -40",
            "for d in src tests\ndo\n  ls \"$d\"\ndone",
            "if [ -f a.txt ]; then cat a.txt; elif [[ -d b ]]; then ls b; else echo none; fi 2>&1",
            "while read -r line; do echo \"$line\"; done < list.txt",
            "until grep -q done log.txt; do sleep 5; done; tail -3 log.txt",
            "echo \"$(wc -l < a.txt) lines of $(basename \"$(pwd)\")\"",
            "n=$(ls out | wc -l); if [ \"$n\" -ge 4 ]; then echo $((n * 2)); fi",
            "sleep 60; tail -5 build.log",
            "time cat a.txt; timeout 5s grep x b.txt; timeout 10 ls",
            "find . -name '*.rs' | xargs grep -n unsafe",
            "find . -name '*.md' -print0 | xargs -0 -n 1 wc -l",
            "find . -name '*.md' | xargs -I{} head -1 {}",
            "ls | xargs -d '\\n' wc -c",
            "find src -name '*.rs' -exec grep -l unsafe {} +",
            "find . -name '*.md' | xargs -I % head -1 %",
            "ls | xargs -P 4 -n 1 wc -c",
            "timeout -k 5 -s KILL 60 grep -rn TODO .",
            "nice -n 10 cat a.txt; time -p ls",
            "command -v rg; command cat a.txt",
        ] {
            assert!(is_light(command), "{command}");
        }
        for command in [
            "sed -n 1,5p a.txt && cargo build",
            "ls 2>&1 && cargo test",
            "cargo build 2>&1 | tail -5",
            "cat a.txt & cargo build",
            "for f in a b; do cargo test -p \"$f\"; done",
            "if [ -f a.txt ]; then make; fi",
            "while true; do node poll.mjs; done",
            "echo \"$(cargo metadata)\"",
            "$(cat tool.txt) build",
            "$(which cargo) build",
            "time cargo test",
            "timeout 600 npm run verify",
            "timeout 5",
            "find . -name Cargo.toml -exec cargo build --manifest-path {} +",
            "find . | xargs -I{} node {}",
            // What stands for an item names no program, and may read as one that is light.
            "find . -name Cargo.toml | xargs -I % cargo build --manifest-path %",
            "find . | xargs -I FILE node FILE",
            "find . | xargs -I ? make ?",
            "time -o file cargo test",
            "xargs",
            "# cargo build\nnode a.mjs",
            "for f in $(ls); do $f; done",
        ] {
            assert!(!is_light(command), "{command}");
        }
        // The pages a chat keeps on claude.ai are no work of this computer.
        assert!(remote_server("claude-artifacts") && !remote_server("unreal-mcp"));
    }

    #[test]
    fn every_command_a_line_runs_is_found_wherever_it_stands() {
        let of = |command: &str| -> Vec<String> {
            let found = statements(command);
            found.iter().map(|words| words.join(" ")).collect()
        };
        for (command, expected) in [
            ("cd a && cargo test", vec!["cd a", "cargo test"]),
            (
                "(cd a; make -j) 2>&1 | tail -3",
                vec!["cd a", "make -j", "2>&1", "tail -3"],
            ),
            ("timeout -k 5 600 cargo build", vec!["cargo build"]),
            ("LANG=C time make; command -v make", vec!["make"]),
            (
                "for p in a b; do cargo test -p $p; done",
                vec!["for p in a b", "cargo test -p $p", "done"],
            ),
            (
                "if [ -f a ]; then make; else ninja; fi",
                vec!["[ -f a ]", "make", "ninja", "fi"],
            ),
            ("if ($?){ cargo test }", vec!["$?", "cargo test"]),
            ("if($?){cargo test}", vec!["if($?)", "cargo test"]),
            (
                "gci | % { cargo test -p $_.Name }",
                vec!["gci", "%", "cargo test -p $_.Name"],
            ),
            ("$out = cargo test 2>&1", vec!["cargo test 2>&1"]),
            // What a substitution prints stands for it, and it is a command of its own.
            ("A=\"$(dirname \"$B\")/x\" make", vec!["make", "dirname $B"]),
            (
                "n=$(cargo test -- $(ls)); echo $n",
                vec!["echo \u{1}", "cargo test -- \u{1}", "ls"],
            ),
            // A word's own braces and parentheses group nothing.
            (
                "ls ${HOME}/{a,b} a{b,c}; $x.Do(1) ",
                vec!["ls ${HOME}/{a,b} a{b,c}", "$x.Do(1)"],
            ),
            (
                "echo 'a; (make)' \"b; {make}\"",
                vec!["echo a; (make) b; {make}"],
            ),
            (
                "find . | xargs -I{} cargo build {}",
                vec!["find .", "cargo build {}"],
            ),
            // A variable that names a script runs nothing until it is called.
            (
                "$b = 'Tools/Build.ps1'; & $b -Check",
                vec!["Tools/Build.ps1 -Check"],
            ),
            ("B=tools/build.sh; bash $B", vec!["bash tools/build.sh"]),
            (
                "$f = 'Tools/Build.ps1'; Get-Content $f",
                vec!["Get-Content Tools/Build.ps1"],
            ),
        ] {
            let mut found = of(command);
            found.retain(|words| !words.is_empty());
            assert_eq!(found, expected, "{command}");
        }
    }

    /// Text that only names a build waited for a slot as one, and what followed a text with a stray
    /// quote was lost.
    #[test]
    fn a_text_a_command_writes_is_no_command_unless_a_shell_runs_it() {
        let of = |command: &str| -> Vec<String> {
            let found = statements(command);
            found.iter().map(|words| words.join(" ")).collect()
        };
        let writes = "cat > notes.md <<'EOF'\nIt's done:\ncargo test --release\nEOF\ncargo fmt";
        assert_eq!(of(writes), ["cat > notes.md ", "cargo fmt"]);
        let after = "node - <<EOF && cargo check\nmake(\"x\", {\nEOF";
        assert_eq!(of(after), ["node - ", "cargo check"]);
        for run in [
            "bash <<'EOF'\ncargo test\nEOF",
            "wsl -d Ubuntu -- bash -s <<-'EOF'\ncargo test\nEOF",
            "cat > /tmp/run.sh <<'EOF'\ncargo test\nEOF\nbash /tmp/run.sh",
            "cat <<'EOF' > /tmp/run.sh\ncargo test\nEOF\nbash /tmp/run.sh",
            "cat <<'EOF' | bash -s\ncargo test\nEOF",
        ] {
            assert!(
                of(run).contains(&"cargo test".to_string()),
                "{run}: {:?}",
                of(run)
            );
        }
        let commits = "git commit -m @'\nThe gate's build: don't\ncargo test\n'@; cargo clippy";
        assert_eq!(of(commits), ["git commit -m ", "cargo clippy"]);
        // A shift, and a mark nothing ends, begin no text.
        assert!(of("echo $((1 << 4)); make").contains(&"make".to_string()));
        assert!(of("node -e 'a << b'\nmake").contains(&"make".to_string()));
    }

    #[test]
    fn builds_runs_unknown_programs_and_hidden_commands_wait() {
        for command in [
            "",
            "Build.bat BluevoxEditor Win64 Development -Project=game.uproject",
            "RunUAT.bat BuildCookRun -project=game.uproject",
            "UnrealEditor.exe game.uproject -game -benchmark",
            "cargo build --release",
            "npm run verify",
            "git status && cargo test",
            "git commit -m wip",
            "git push origin development",
            "git checkout main",
            "git branch -D old",
            "git tag -d v1",
            "ls $(cargo metadata)",
            "echo `make`",
            "Get-ChildItem | ForEach-Object { & .\\build.ps1 }",
            "Invoke-Expression $script",
            "iex (Get-Content run.ps1 -Raw)",
            "python bench.py",
            "sudo ls",
            "./bench.sh",
        ] {
            assert!(!is_light(command), "{command}");
        }
    }

    #[test]
    fn a_loop_or_a_filter_whose_block_only_reads_is_light_and_any_other_block_waits() {
        for command in [
            "Get-ChildItem *.log | ForEach-Object { Get-Content $_.FullName -Tail 5 }",
            "Get-ChildItem -Recurse | Where-Object { $_.Length -gt 1000000 } | Select-Object FullName",
            "gci | ? { $_.Name -match '\\.log$' } | % { $_.FullName }",
            "foreach ($f in Get-ChildItem *.log) { Get-Content $f -Tail 3 }",
            "foreach ($name in 'a.txt', 'b.txt') { Test-Path $name }",
            "foreach ($f in $files) { Select-String -Path $f -Pattern TODO }; git status",
            "$text = Get-Content log.txt -Raw; $text.Length",
            "$lines = [IO.File]::ReadAllLines('log.txt'); $lines.Count",
            "Get-ChildItem | Sort-Object { $_.LastWriteTime } | Select-Object -Last 3",
            "git log --format='%h {%s}' -3",
        ] {
            assert!(is_light(command), "{command}");
        }
        for command in [
            "Get-ChildItem | ForEach-Object { & .\\build.ps1 }",
            "foreach ($p in $projects) { cargo build }",
            "if (Test-Path x) { Remove-Item x }",
            "Measure-Command { npm run verify }",
            "function f { ls }; f",
            "& $exe build",
            "$cmd = 'cargo build'; & $cmd",
            "UE=/d/UE; $UE/Build.bat Game Win64",
            "BUILD='cargo build'; $BUILD",
            "foreach ($f in (Get-Item x).Children) { cat $f }",
            "Get-ChildItem | ForEach-Object { $_.Delete() }",
            "Get-ChildItem | ForEach-Object { }  | ForEach-Object { make }",
            "echo ${HOME}",
            "ls }",
            "ls {",
        ] {
            assert!(!is_light(command), "{command}");
        }
    }

    #[test]
    fn an_if_whose_condition_and_blocks_are_light_is_light() {
        // Windows PowerShell has no `&&`: its agents chain with `; if ($?) { ... }`.
        for command in [
            "git status; if ($?) { git log --oneline -1 }",
            "Set-Location C:/work/game; git status --short; if ($?) { git log -3 }; git diff --stat",
            "if ($LASTEXITCODE -eq 0) { Write-Output ok } else { Write-Output failed }",
            "if (-not $?) { echo failed } elseif ($x.Count -gt 0) { echo some } else { echo none }",
            "if (!$?) { Get-Content error.log -Tail 20 }",
            "if (Test-Path out.txt) { Get-Content out.txt }",
            "if($?){git log -1}",
        ] {
            assert!(is_light(command), "{command}");
        }
        for command in [
            "if ($?) { cargo build }",
            "if (Test-Path x) { Remove-Item x }",
            "if ((Get-Item x).Length -gt 0) { cat x }",
            "if ($r = cargo build) { ls }",
            "if (cargo build) { ls }",
            "if ($?) { ls } else { npm run verify }",
            "while ($true) { ls }",
            "if ($?) { & $exe }",
            "if cargo build; then ls; fi",
        ] {
            assert!(!is_light(command), "{command}");
        }
    }

    #[test]
    fn git_s_landing_steps_are_light_only_for_a_chat_landing() {
        // What a bluevox landing ran on 2026-11-28, which waited 16.6 minutes behind a measurement.
        let landing = "Set-Location \"D:\\Unreal Projects\\bluevox\\.claude\\worktrees\\train\"; git add -- Docs/CurrentState.md; if ($?) { git -c user.name=\"Vinicius Portela\" -c user.email=\"v@example.com\" commit -q -m \"CurrentState: checked again\" }; git log --oneline -1; git status --short";
        for command in [
            landing,
            "git add -A && git commit -q -F message.txt",
            "git fetch origin; git merge-base --is-ancestor origin/main HEAD; if ($LASTEXITCODE -eq 0) { git push origin HEAD:main }",
            "git merge --no-edit origin/main",
            "git -C ../worktree pull --ff-only",
            "git push origin HEAD:refs/heads/development",
        ] {
            assert!(!is_light(command), "{command}");
            assert!(is_landing_light(command), "{command}");
        }
        for command in [
            "git checkout main",
            "git rebase origin/main",
            "git lfs pull",
            "git gc",
            "git push origin HEAD:main; cargo test",
            "git commit -m wip && npm run verify",
        ] {
            assert!(!is_landing_light(command), "{command}");
        }
        // What is light is light for a landing chat too.
        assert!(is_landing_light("git status"));
    }

    #[test]
    fn only_assignments_are_light_and_names_ignore_paths_and_case() {
        assert!(is_light("A=1 B=2"));
        assert_eq!(program_name("C:\\Tools\\RG.EXE"), "rg");
        assert_eq!(program_name("/usr/bin/git"), "git");
        assert!(assignment("FOO_1=bar") && !assignment("1A=b") && !assignment("=b"));
    }

    #[test]
    fn parts_split_outside_quotes_and_keep_quoted_words_whole() {
        assert_eq!(
            parts("rg \"a|b\" src && echo 'x; y' | wc"),
            vec![
                vec!["rg".to_string(), "a|b".into(), "src".into()],
                vec!["echo".into(), "x; y".into()],
                vec!["wc".into()],
            ]
        );
        assert_eq!(
            parts("echo \"\""),
            vec![vec!["echo".to_string(), String::new()]]
        );
        assert!(parts("  ;; ").is_empty());
        // Where output goes separates nothing, and a comment names nothing to run.
        assert_eq!(
            parts("cargo build 2>&1 | tail # it's done\nls &>a.txt & pwd"),
            vec![
                vec!["cargo".to_string(), "build".into(), "2>&1".into()],
                vec!["tail".into()],
                vec!["ls".into(), "&>a.txt".into()],
                vec!["pwd".into()],
            ]
        );
    }
}
