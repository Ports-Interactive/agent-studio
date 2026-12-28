//! Keeps an agent that works on a proposal to its copies: what it would change elsewhere is refused.
//!
//! It reads whatever it needs, since it is to find out what still holds. Its tools that write files are
//! asked for before they do, and its commands as every chat's are: one that does more than look and
//! names a place outside its folder is not run, nor is one whose code or script changes something there as
//! far as that can be told (`script`, `expression`). Nobody can tell what the tools of other servers do, so
//! they stay out of it, and so do those of Agent Studio that have somebody else work. Where nobody can ask,
//! such a chat does not run.
//! A script that finds its files by itself may still do as it likes, so what such a chat wrote of the
//! files themselves is told of beside its proposal (`propose::read`), and nothing it is given says where
//! one lies in a way a script could write by.
use super::{
    expression::With,
    kinds::slashed,
    propose,
    script::{self, UNTOLD},
    uses::within,
};
use crate::{
    command_reads,
    memories::{files, watch::from_git_bash},
    reservations::light::{handed, hook_line, program_name, statements, PRINTED},
};
use regex::{Captures, Regex};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, LazyLock, PoisonError, RwLock},
    time::Duration,
};

const COPIES: &str = "This chat works on copies: the files themselves change only once the user says yes to your proposal. Change the copies in files/ of this folder instead, and keep scripts and notes in this folder too: a script says by its path what it writes. Reading elsewhere is fine: run code for that from this folder, and name what it reads by its whole path.";
pub const UNKEPT: &str = "Agent Studio cannot keep this agent to the copies it works on, so it does not run here. Ask Claude, or Codex on Windows.";
const LATE: &str = "Agent Studio could not tell in time what this would change, so it was not made. Try it once more.";
/// How long the disks may take to say where something lies, or what a script says: whoever asks holds others up
/// meanwhile, and a disk of another computer may never answer.
const LATEST: Duration = Duration::from_secs(5);
const OTHERS: &str = "This chat looks into files and proposes what to change. Tools of other servers, and those that have somebody else work, stay out of it.";

/// The tools of Claude Code that write files, and what Codex's hooks call the one of Codex.
pub const WRITES: &str = "^(Edit|MultiEdit|Write|NotebookEdit)$";
pub const PATCH: &str = "apply_patch";

/// Agent Studio's own tools, as Claude Code names them, and those of them by which another agent, a
/// workflow or a server does something nobody keeps to these copies.
const OWN: &str = "mcp__agent_studio__";
const AWAY: [&str; 8] = [
    "chat_start",
    "workflow_run",
    "workflow_save",
    "workflow_control",
    "dynamic_start",
    "call_mcp_tool",
    "save_screen",
    "pc_land",
];

/// What only says something, whatever paths that names, or ends what began before.
const SAYS: [&str; 10] = [
    "echo",
    "printf",
    "write-output",
    "write-host",
    "true",
    ":",
    "done",
    "fi",
    "esac",
    "}",
];
/// What only asks, or is about the shell itself: what it is given is changed by none of it.
const ASKS: [&str; 24] = [
    "[",
    "[[",
    "test",
    "export",
    "local",
    "declare",
    "typeset",
    "readonly",
    "unset",
    "shift",
    "set",
    "break",
    "continue",
    "exit",
    "return",
    "sleep",
    "wait",
    "date",
    "where",
    "which",
    "kill",
    "pkill",
    "taskkill",
    "stop-process",
];
/// What runs the code it is given.
const RUNS: [&str; 10] = [
    "node", "deno", "bun", "tsx", "python", "python3", "py", "ruby", "perl", "php",
];
const SHELLS: [&str; 7] = ["bash", "sh", "zsh", "dash", "pwsh", "powershell", "cmd"];
/// What runs the program it is given.
const LEADS: [&str; 13] = [
    "env", "sudo", "doas", "npx", "bunx", "pnpx", "uv", "poetry", "nohup", "setsid", "exec",
    "stdbuf", "start",
];
/// The CLIs of other agents, whom nobody keeps to these copies.
const CLIS: [&str; 11] = [
    "claude",
    "codex",
    "gemini",
    "antigravity",
    "agy",
    "opencode",
    "aider",
    "goose",
    "copilot",
    "cursor-agent",
    "amp",
];
/// What copies files to the last place it is given.
const COPYING: [&str; 6] = ["cp", "copy", "copy-item", "cpi", "rsync", "install"];
/// What writes what it is given to a file it names.
const KEEPS: [&str; 5] = [
    "set-content",
    "add-content",
    "out-file",
    "tee",
    "tee-object",
];
/// What begins a loop over files, whose commands do something with them.
const LOOPS: [&str; 6] = ["for", "foreach", "foreach-object", "%", "read", "parallel"];
/// What does something with the files the command before it finds, where it names none itself.
const TAKES: [&str; 6] = [
    "remove-item",
    "move-item",
    "rename-item",
    "clear-content",
    "ri",
    "mi",
];
/// Programs without options that begin with a slash: what begins with one names a place, whichever.
const PATHS: [&str; 14] = [
    "rm", "rmdir", "mv", "cp", "ln", "touch", "mkdir", "tee", "chmod", "chown", "install", "rsync",
    "dd", "truncate",
];
/// The same of PowerShell, which are given texts as well.
const CMDLETS: [&str; 12] = [
    "set-content",
    "add-content",
    "out-file",
    "tee-object",
    "new-item",
    "copy-item",
    "remove-item",
    "move-item",
    "rename-item",
    "clear-content",
    "ni",
    "sc",
];
/// How a command begins that stands somewhere as a text, for something else to run it.
const COMMANDS: [&str; 18] = [
    "cd", "eval", "sed", "git", "perl", "npm", "npx", "node", "python", "python3", "bash", "sh",
    "del", "move", "copy", "robocopy", "claude", "codex",
];
/// What an agent writes for a program to run, by how its name ends, and those of a shell.
const SCRIPTS: [&str; 9] = [
    ".mjs", ".cjs", ".js", ".ts", ".mts", ".py", ".rb", ".pl", ".php",
];
const SHELLED: [&str; 6] = [".sh", ".bash", ".zsh", ".ps1", ".bat", ".cmd"];
/// How many scripts that run one another are followed, and variables that stand for others.
const DEEPEST: usize = 5;
/// Folders at the root of a disk elsewhere than on Windows, by which a path is told from a pattern that
/// begins with a slash as well. What goes to `/dev/null` changes nothing.
const ROOTS: [&str; 24] = [
    "Applications",
    "Library",
    "System",
    "Users",
    "Volumes",
    "bin",
    "boot",
    "etc",
    "home",
    "lib",
    "media",
    "mnt",
    "nix",
    "opt",
    "private",
    "proc",
    "root",
    "run",
    "sbin",
    "srv",
    "sys",
    "tmp",
    "usr",
    "var",
];

fn regex(text: &str) -> Regex {
    Regex::new(text).expect("a pattern of this app's own")
}

/// A path that begins with its user's folder, with the one a CLI keeps its files in, or with that of temporary ones.
static HOME: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(?:~(?:[/\\]|$)|(?:\$\{?(?:env:)?|%)(?:HOME|USERPROFILE|APPDATA|LOCALAPPDATA|HOMEPATH|CLAUDE_CONFIG_DIR|CODEX_HOME|XDG_[A-Z_]+|TEMP|TMP|TMPDIR)(?:[}%/\\]|$))",
    )
});
/// What runs a program with the files another command finds, and which program that is.
static FEEDS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"(?:^|[\s;|&({])(?:xargs|parallel)(?:\s+(?:-\S+|\d+|\{\}|'[^']*'|"[^"]*"))*\s+([\w./\\:-]+)"#,
    )
});
/// The folder an agent keeps the scripts of its user's hooks in, by a path that is told as `plain` does: in a
/// distribution that of a profile of this app's too.
static HOOKS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(?:/home/[^/]+|/root|/users/[^/]+|[a-z]:/users/[^/]+)/(?:\.(?:codex|claude)/(?:plugins/(?:[^/]+/)+)?|\.local/share/[^/]+/profiles/(?:codex|claude)/[^/]+/)hooks?/",
    )
});
/// Code that finds its user's folder by itself.
static FINDS_HOME: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)homedir\(|path\.home\(|expanduser|userprofile|claude_config_dir|codex_home")
});
/// How a heredoc begins: whether its mark has quotes, and that.
static MARKS: LazyLock<Regex> =
    LazyLock::new(|| regex(r#"(?:^|[^<])<<-?\s*(['"\\]?)([A-Za-z_]\w*)"#));
/// How a shell gives a variable a text, or each of those a loop goes through, and one in a word.
static GIVES: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"(?m)(?:^|[\s;&|({])(\$?)(?:env:)?([A-Za-z_]\w*)\s*=\s*(?:"([^"\n]*)"|'([^'\n]*)'|([^\s;&|()<>"']+))"#,
    )
});
static GOES_THROUGH: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?m)(?:^|[\s;&|({])for\s+(\w+)\s+in\s+([^;\n]+)"));
/// What PowerShell gives a variable, written without a space.
static SETS: LazyLock<Regex> = LazyLock::new(|| regex(r"^\$(?:env:)?\w+[+]?="));
/// What PowerShell calls of a file it found that changes it.
static CALLS: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\.(?:delete|moveto|copyto|replace|(?:create|append|write|open|set)\w*)\(")
});
/// What a program of awk's writes to a file of its own.
static PRINTS: LazyLock<Regex> = LazyLock::new(|| regex(r#">{1,2}\s*"([^"]+)""#));
/// The names a loop, a function or `read` gives something nobody can tell.
static BINDS: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?im)\bforeach\s*\(\s*\$(\w+)\s+in\b|\bread\s+((?:-\w+\s+)*\w+(?:[ \t]+\w+)*)|\b(?:param|function\s+[\w:-]+)\s*\(([^()]*)\)",
    )
});
/// A path in a folder of a name that a command gives nothing: that of its shell's, or the root of its disk.
static GIVEN_ELSEWHERE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^\$\{?(?:env:)?[A-Za-z_]\w*\}?[\\/]"));
static VARIABLE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\$\{(?:env:)?(\w+)\}|\$(?:env:)?(\w+)"));

/// The folders the agents of proposals work in, of every folder of data an app of this process has.
static FOLDERS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Notes that an app keeps its data in `data`, whose proposals' chats are kept from here on.
pub fn serves(data: &Path) {
    let own = plain(&propose::chats(data).to_string_lossy());
    let mut all = FOLDERS.write().unwrap_or_else(PoisonError::into_inner);
    if !all.contains(&own) {
        all.push(own);
    }
}

/// Whether the chats that work in `folder` are of agents that make a proposal.
pub fn is_proposal(folder: &str) -> bool {
    let all = FOLDERS.read().unwrap_or_else(PoisonError::into_inner);
    !all.is_empty() && all.contains(&plain(folder))
}

pub fn is_writing(tool: &str) -> bool {
    matches!(tool, "Edit" | "MultiEdit" | "Write" | "NotebookEdit")
}

/// Whether an agent keeps the script at `path` for the hooks of its user: in its own folder, or in that of a
/// profile an app of this process keeps in its data.
fn is_hook(path: &str) -> bool {
    let path = plain(path);
    let all = FOLDERS.read().unwrap_or_else(PoisonError::into_inner);
    let mut kept = all.iter().filter_map(|own| {
        let data = own.rsplitn(3, '/').nth(2)?;
        let mut parts = within(&path, data)?.split('/');
        let own = [parts.next()?, parts.next()?, parts.nth(1)?];
        Some(matches!(
            own,
            ["profiles", "claude" | "codex", "hook" | "hooks"]
        ))
    });
    HOOKS.is_match(&path) || kept.any(|own| own)
}

/// `path` as it is told from others, without the steps up and down in it. What a distribution calls
/// `/mnt/c/x`, and Windows reads through its share, is `C:/x`.
fn plain(path: &str) -> String {
    let own = slashed(&from_git_bash(path));
    let own = own.strip_prefix("//?/").unwrap_or(&own);
    let shared = own
        .strip_prefix("//wsl.localhost/")
        .or(own.strip_prefix("//wsl$/"));
    let own = shared
        .and_then(|own| own.split_once('/'))
        .map_or(own.to_owned(), |(_, own)| format!("/{own}"));
    let mounted = own
        .strip_prefix("/mnt/")
        .and_then(|own| own.split_once('/'));
    let mounted = mounted.filter(|(drive, _)| drive.len() == 1);
    let own = mounted.map_or(own.clone(), |(drive, own)| format!("{drive}:/{own}"));
    let mut parts: Vec<&str> = Vec::new();
    for (at, part) in own.split('/').enumerate() {
        match part {
            "." => {}
            // Written twice, as code writes the slashes of Windows. One at the start says it is a root.
            "" if at > 0 => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    let own = parts.join("/");
    match own.get(1..2) == Some(":") {
        true => own.to_lowercase(),
        false => own,
    }
}

/// Whether a word names a place by itself, whatever folder it is said in.
pub fn is_whole(path: &str) -> bool {
    let drive = path
        .get(1..3)
        .is_some_and(|own| own == ":/" || own == ":\\")
        && path.as_bytes()[0].is_ascii_alphabetic();
    let root = path.strip_prefix('/').is_some_and(|own| {
        let first = own.split('/').next().unwrap_or_default();
        ROOTS.contains(&first)
    });
    let shared = path.starts_with("\\\\") || path.starts_with("//wsl");
    // The root of the disk of Windows it is said on. A pattern may begin so too, as `\bCLAUDE\.md`.
    let of_disk = path.strip_prefix('\\').is_some_and(|own| {
        let (first, rest) = own.split_once('\\').unwrap_or((own, ""));
        let last = rest.rsplit('\\').next().unwrap_or_default();
        let named = !last.is_empty() && !last.starts_with('.');
        let folders = ["users", "windows", "programdata", "program files"];
        let is_name = |c: char| c.is_alphanumeric() || "-_ ".contains(c);
        folders.contains(&first.to_lowercase().as_str())
            || named && first.len() > 1 && first.chars().all(is_name) && tells(path)
    });
    drive || root || shared || of_disk || from_git_bash(path) != path || HOME.is_match(path)
}

/// The same of what is surely a path.
pub fn is_rooted(path: &str) -> bool {
    path.starts_with(['/', '\\']) || is_whole(path)
}

/// Whether nobody can tell where a word of a command leads: what another command says stands there, what a loop
/// or a program is at, or a variable nobody gave anything here.
pub fn is_unknown(word: &str) -> bool {
    let stands =
        word.starts_with(['$', '`']) || word.starts_with(PRINTED) || word.starts_with("{}");
    let here = ["$PWD", "${PWD}"].iter().any(|own| word.starts_with(own));
    stands && !here && !HOME.is_match(word)
}

/// Whether a path is of a file that tells agents something, or of a folder of these.
fn tells(path: &str) -> bool {
    let own = slashed(path).to_lowercase();
    let folders = [".claude", ".codex", ".agents", "memory", "skills", "rules"];
    own.ends_with(".md") || own.split('/').any(|part| folders.contains(&part))
}

/// What the variables of a command stand for, as far as that says it itself: each of the texts one gets there.
struct Names(Vec<(String, Vec<String>)>);

impl Names {
    /// Those of `command`, which is given `words`.
    fn of(command: &str, words: &[&str]) -> Self {
        let mut own = Self(vec![]);
        for (at, word) in words.iter().enumerate() {
            own.add(&(at + 1).to_string(), word);
        }
        for found in GIVES.captures_iter(command) {
            let quoted = found.get(3).or(found.get(4));
            // `$to = Join-Path …` is what that comes to.
            let bare = found.get(5).filter(|_| found[1].is_empty());
            let value = quoted.or(bare).map_or(UNTOLD, |own| own.as_str());
            own.add(&found[2], value);
        }
        for found in BINDS.captures_iter(command) {
            let names = found.iter().skip(1).flatten();
            let names = names.flat_map(|own| own.as_str().split([' ', '\t', ',', '=', '\n']));
            let names = names.map(|own| own.trim().trim_start_matches('$'));
            for name in names.filter(|own| !own.is_empty() && !own.starts_with(['-', '['])) {
                own.add(name, UNTOLD);
            }
        }
        for found in GOES_THROUGH.captures_iter(command) {
            match found[2].contains(['`', '(']) {
                true => own.add(&found[1], UNTOLD),
                false => {
                    for word in found[2].split_whitespace() {
                        own.add(&found[1], word.trim_matches(['"', '\'']));
                    }
                }
            }
        }
        own
    }

    fn add(&mut self, name: &str, value: &str) {
        let name = name.to_lowercase();
        let known = self.0.iter_mut().find(|(own, _)| *own == name);
        match known {
            Some((_, all)) if all.iter().any(|own| own == value) => {}
            Some((_, all)) => all.push(value.to_owned()),
            None => self.0.push((name, vec![value.to_owned()])),
        }
    }

    /// How often a command is looked at for each to stand for all it gets once.
    fn rounds(&self) -> usize {
        self.0.iter().map(|(_, all)| all.len()).max().unwrap_or(1)
    }

    fn told(&self, word: &str, round: usize) -> String {
        let mut own = word.to_owned();
        for _ in 0..DEEPEST {
            let next = VARIABLE.replace_all(&own, |found: &Captures| {
                let name = found.get(1).or(found.get(2));
                let name = name.map_or(String::new(), |own| own.as_str().to_lowercase());
                let known = self.0.iter().find(|(own, _)| *own == name);
                known.map_or(found[0].to_owned(), |(_, all)| {
                    all[round % all.len()].clone()
                })
            });
            if next == own {
                break;
            }
            own = next.into_owned();
        }
        own
    }

    /// The statements of a command with what their variables stand for.
    fn statements(&self, command: &str, round: usize) -> Vec<Vec<String>> {
        let all = statements(command).into_iter();
        let told = |mut words: Vec<String>| {
            let first = words.first().and_then(|first| {
                let sets = SETS.find(first)?;
                Some(first[sets.end()..].to_owned())
            });
            match first {
                Some(first) if first.is_empty() => drop(words.remove(0)),
                Some(first) => words[0] = first,
                None => {}
            }
            words.iter().map(|own| self.told(own, round)).collect()
        };
        all.map(told).collect()
    }
}

/// Where an agent may write, and where it is.
#[derive(Clone)]
struct Place {
    folder: String,
    /// Where that really is: a link in it may lead anywhere.
    real: Option<PathBuf>,
    cwd: String,
    /// How many scripts that run one another led here.
    deep: usize,
    /// A command found something elsewhere, which is what nobody can tell of its words may be.
    found: bool,
    /// The command has brackets, in which it may go somewhere for what stands in them alone.
    nests: bool,
}

impl Place {
    fn new(folder: &str, cwd: Option<&str>) -> Self {
        let own = plain(folder);
        let real = |path: &str| std::fs::canonicalize(path).ok();
        // The CLI may name the very folder otherwise, by what a link in it leads to.
        let cwd = cwd.map(|cwd| match plain(cwd) {
            cwd if within(&cwd, &own).is_some() => cwd,
            cwd => match real(&cwd).is_some_and(|cwd| real(folder) == Some(cwd)) {
                true => own.clone(),
                false => cwd,
            },
        });
        Self {
            cwd: cwd.unwrap_or(own.clone()),
            real: files::real(Path::new(&own)),
            folder: own,
            deep: 0,
            found: false,
            nests: false,
        }
    }

    fn holds(&self, path: &str) -> bool {
        let named = path == self.folder || within(path, &self.folder).is_some();
        let stays = |real: &PathBuf| files::stays(Path::new(path), real);
        named && self.real.as_ref().is_none_or(stays)
    }

    /// The path a word names, from where the agent is.
    fn path(&self, word: &str, whole: bool) -> String {
        let of_disk = word.starts_with('\\') && !word.starts_with("\\\\");
        let drive = self
            .cwd
            .get(..2)
            .filter(|own| of_disk && own.ends_with(':'));
        match (whole, drive) {
            (true, Some(drive)) => plain(&format!("{drive}{word}")),
            (true, None) => plain(word),
            _ => plain(&format!("{}/{}", self.cwd, slashed(word))),
        }
    }

    /// The same from another folder.
    fn at(&self, folder: &str) -> Self {
        let mut own = self.clone();
        own.cwd = self.path(folder, is_rooted(folder));
        own
    }

    /// The file code is of that lies in none.
    fn unnamed(&self) -> String {
        format!("{}/-", self.cwd)
    }

    /// Whether what writes to `path`, and surely means a path by it, writes elsewhere.
    fn is_outside(&self, path: &str) -> bool {
        let path = path.trim();
        !self.holds(&self.path(path, is_rooted(path)))
    }

    /// Whether a word of a command names a place elsewhere, itself or after what an option is called. What
    /// begins with a slash may be an option of Windows, but for programs that have none.
    fn names_outside(&self, word: &str, is_path: bool) -> bool {
        let glued = word
            .strip_prefix('-')
            .filter(|own| own.starts_with(|c: char| c.is_ascii_alphabetic()))
            .and_then(|own| own.get(1..));
        let value = word.split_once('=').map(|(_, value)| value);
        let whole = |own: &str| {
            let parts = own.split('/').skip(1).filter(|part| !part.is_empty());
            is_whole(own)
                || own.starts_with(['/', '\\']) && is_path
                || own.starts_with('/') && parts.count() > 1
        };
        let is_elsewhere = |own: &str| match is_unknown(own) {
            true => self.found || GIVEN_ELSEWHERE.is_match(own) || !self.holds(&self.cwd),
            false => !own.is_empty() && !self.holds(&self.path(own, whole(own))),
        };
        let glued = glued.filter(|own| whole(own) || is_unknown(own));
        let mut own = [Some(word), value, glued].into_iter().flatten();
        own.any(|own| is_elsewhere(own.trim_matches(['"', '\'', '`', ',', '(', ')'])))
    }

    /// Whether any of the words a script is given is a file elsewhere that tells agents something.
    fn is_given(&self, words: &[&str]) -> bool {
        let mut words = words.iter();
        words.any(|word| (tells(word) || is_unknown(word)) && self.names_outside(word, false))
    }

    /// Whether code changes something elsewhere as it is run `with`: by a path it says, by a command it runs, or
    /// by what it works out while it names a file there that tells agents something.
    fn is_changed_by(&self, code: &str, with: With) -> bool {
        self.is_changed_by_what_it_says(code, with) || self.is_handed(code, with, false)
    }

    /// Whether code hands a place elsewhere to a call of which nobody here knows that it only reads: that may be
    /// called as it likes, and do anything.
    fn is_handed(&self, code: &str, with: With, is_power: bool) -> bool {
        let mut texts = code.split(['"', '\'', '`', '\n']);
        let names = texts.any(|own| is_whole(own) && self.is_outside(own))
            || FINDS_HOME.is_match(code)
            || with.words.iter().any(|own| self.names_outside(own, true));
        let handed = || script::hands(code, with, is_power).into_iter();
        names && handed().any(|(_, path)| self.names_outside(&path, false))
    }

    fn is_changed_by_what_it_says(&self, code: &str, with: With) -> bool {
        let does = script::does(code, with);
        // Whatever does not say where it begins lies in the folder it goes to.
        let goes = does.goes.iter().flatten().find(|to| self.is_outside(to));
        let here = goes.map_or(self.clone(), |to| self.at(to));
        let mut told = does.changes.iter().flatten();
        if told.any(|path| here.is_outside(path)) {
            return true;
        }
        let runs = does.runs.iter().any(|run| {
            let own = run.cwd.as_ref().filter(|cwd| *cwd != UNTOLD);
            let own = own.map_or(here.clone(), |cwd| here.at(cwd));
            own.is_left_by(&run.command, None, &[])
        });
        if runs || !works_out(&does) {
            return runs;
        }
        let texts = || code.split(['"', '\'', '`', '\n']);
        // What it has another name run stands somewhere in it.
        let untold = does.runs.iter().any(|run| run.command == UNTOLD);
        if untold && texts().any(|own| self.is_left_by_text(own)) {
            return true;
        }
        let is_there = |own: &str| is_whole(own) && self.is_outside(own);
        let finds = FINDS_HOME.is_match(code) || texts().any(is_there);
        goes.is_some() || finds && texts().any(tells)
    }

    /// Whether a text reads as a command that changes something elsewhere, for whatever that is handed to.
    fn is_left_by_text(&self, text: &str) -> bool {
        // `/c del …` and `-c "rm …"` too.
        let own = text.trim_start();
        let own = match own.split_once(char::is_whitespace) {
            Some((first, rest)) if first.starts_with(['/', '-']) => rest.trim_start(),
            _ => own,
        };
        let first = own.split_whitespace().next().unwrap_or_default();
        let name = program_name(first);
        let name = name.as_str();
        let is_known = COMMANDS.contains(&name) || PATHS.contains(&name) || CMDLETS.contains(&name);
        is_known && own.len() > first.len() && self.is_left_by(own, None, &[])
    }

    /// The same of a script called `name` that says `text`, by what it is given where that is known.
    fn is_changed_by_script(&self, name: &str, text: &str, words: &[&str]) -> bool {
        // Where one runs itself again, or others without end, nobody follows it.
        if self.deep >= DEEPEST {
            return true;
        }
        let own = Self {
            deep: self.deep + 1,
            ..self.clone()
        };
        match shell_of(name) {
            Some(shell) => own.is_left_by(text, shell, words),
            None => {
                let file = self.path(name, is_rooted(name));
                own.is_changed_by(text, With::new(&file, words))
            }
        }
    }

    /// The same of one that a command runs with `words`: what it does with those is told by whether it
    /// changes what it does not name itself. Nobody knows of one that cannot be read, as those of a
    /// distribution cannot be from here: one elsewhere is not run.
    fn is_changed_by_run(&self, script: &str, words: &[&str]) -> bool {
        let file = self.path(script, is_rooted(script));
        let Ok(text) = std::fs::read_to_string(&file) else {
            return self.is_outside(script) || self.is_given(words);
        };
        let changes = || match shell_of(script) {
            Some(shell) => text.contains('$') && command_reads::reads(&text, shell).is_none(),
            None => works_out(&script::does(&text, With::new(&file, words))),
        };
        self.is_changed_by_script(script, &text, words) || self.is_given(words) && changes()
    }

    /// The same of a text a command hands to a program that runs it, or writes to a script: `taker` are the words
    /// of that. One it writes to a copy may name whatever it likes.
    fn is_changed_by_text(&self, taker: &[String], text: &str) -> bool {
        let (own, into) = redirected(taker);
        let name = own.first().map(|word| program_name(word));
        let name = name.unwrap_or_default();
        if RUNS.contains(&name.as_str()) {
            return self.is_changed_by(text, With::new(&self.unnamed(), behind(&own)));
        }
        let named = own.iter().filter(|_| KEEPS.contains(&name.as_str()));
        let mut into = into.iter().chain(named);
        into.find(|to| is_script(to))
            .is_some_and(|to| self.is_changed_by_script(to, text, &[]))
    }

    /// Whether `command` changes something elsewhere, as far as it says so itself, where it is given `words`.
    fn is_left_by(&self, command: &str, shell: Option<&str>, words: &[&str]) -> bool {
        // A line that reads as one of a hook is passed over there, and is the agent's own here.
        let hooked = command.lines().any(hook_line);
        if !hooked && command_reads::reads(command, shell).is_some() {
            return false;
        }
        let command = command.replace("$(pwd)", ".").replace("`pwd`", ".");
        let (around, texts) = handed(&command);
        let (file, is_power) = (self.unnamed(), shell == Some("powershell"));
        let with = With::new(&file, &[]);
        if self.is_changed_by_what_it_says(&around, with)
            || is_power && self.is_handed(&around, with, true)
        {
            return true;
        }
        // What stands in backticks runs by itself, as what `$(…)` has does.
        // It does so wherever that has gone by then.
        let gone = statements(&spaced(&command)).into_iter().filter_map(|own| {
            let is_going = matches!(program_name(own.first()?).as_str(), "cd" | "pushd");
            let to = own.iter().skip(1).find(|word| !word.starts_with('-'));
            is_going.then(|| to.map_or(self.at("~"), |to| self.at(to)))
        });
        let places: Vec<Self> = gone
            .filter(|own| !own.holds(&own.cwd))
            .chain([self.clone()])
            .collect();
        let runs = |own: &String| {
            let mut places = places.iter();
            places.any(|place| place.is_left_by(own, None, words))
        };
        let expands = |own: &String| ticked(own, true).iter().any(runs);
        if !is_power
            && (ticked(&around, false).iter().any(runs) || expanded(&command).iter().any(expands))
        {
            return true;
        }
        let command = spaced(&command);
        let names = Names::of(&around, words);
        let here = Self {
            nests: has_brackets(&around),
            ..self.clone()
        };
        (0..names.rounds()).any(|round| here.is_left(&command, &texts, shell, (&names, round)))
    }

    /// The same with one of all that its variables stand for.
    fn is_left(
        &self,
        command: &str,
        texts: &[(String, String)],
        shell: Option<&str>,
        (names, round): (&Names, usize),
    ) -> bool {
        let all = names.statements(command, round);
        let mut here = self.clone();
        // What only looks may name a place elsewhere. What it finds there may be what others are given.
        here.found |= all.iter().any(|words| {
            let (own, _) = redirected(words);
            let name = own.first().map(|own| program_name(own));
            let finds = |name: String| LOOPS.contains(&name.as_str()) || asks(&name);
            let looks = name.is_some_and(finds) || looks(&own, shell);
            looks
                && own
                    .iter()
                    .skip(1)
                    .any(|word| self.names_outside(word, false))
        });
        let texts = texts.iter().map(|(taker, text)| {
            let taker = names.statements(taker, round).into_iter();
            (taker.last().unwrap_or_default(), text.as_str())
        });
        let texts: Vec<(Vec<String>, &str)> = texts.collect();
        if texts
            .iter()
            .any(|(taker, text)| here.is_changed_by_text(taker, text))
        {
            return true;
        }
        // The code a program reads in place of a script says what it does with what it is given.
        let codes = texts.iter().filter(|(taker, _)| {
            let mut words = taker.iter();
            words.any(|word| RUNS.contains(&program_name(word).as_str()))
        });
        let codes: Vec<&str> = codes.map(|(_, text)| *text).collect();
        let fed = FEEDS
            .captures_iter(command)
            .map(|own| program_name(&own[1]));
        let fed: Vec<String> = fed.collect();
        let mut said: Vec<String> = Vec::new();
        let mut before = here.cwd.clone();
        // What goes back in brackets does so for these alone.
        let is_back =
            |from: &Self, to: &Self| self.nests && !from.holds(&from.cwd) && to.holds(&to.cwd);
        for words in &all {
            let (own, into) = redirected(words);
            if into.iter().any(|path| here.names_outside(path, true)) {
                return true;
            }
            let Some((program, rest)) = own.split_first() else {
                continue;
            };
            let name = program_name(program);
            match name.as_str() {
                "cd" | "pushd" | "set-location" | "sl" | "push-location" => {
                    let is_option =
                        |word: &str| word.starts_with('-') || word.eq_ignore_ascii_case("/d");
                    let to = rest.iter().find(|word| !is_option(word));
                    let mut next = here.clone();
                    match to {
                        // Wherever that is, it is not here.
                        Some(to) if is_unknown(to) && here.found => next.cwd = UNTOLD.into(),
                        Some(to) if !is_unknown(to) => next = here.at(to),
                        Some(_) => {}
                        None if rest.contains(&"-") => next.cwd.clone_from(&before),
                        // Home, where nothing else is said.
                        None => next = here.at("~"),
                    }
                    if !is_back(&here, &next) {
                        before.clone_from(&here.cwd);
                        here = next;
                    }
                    continue;
                }
                "popd" | "pop-location" => {
                    let next = Self {
                        cwd: self.cwd.clone(),
                        ..here.clone()
                    };
                    if !is_back(&here, &next) {
                        here = next;
                    }
                    continue;
                }
                own if SAYS.contains(&own) => {
                    // A script may be what it says, or what the next one runs.
                    let text = rest.join(" ");
                    let mut into = into.iter().filter(|to| is_script(to));
                    if into.any(|to| here.is_changed_by_script(to, &text, &[])) {
                        return true;
                    }
                    said.push(text);
                    continue;
                }
                own if asks(own) || LOOPS.contains(&own) => continue,
                _ => {}
            }
            // One that names no script runs what comes to it.
            let runs = RUNS.contains(&name.as_str());
            let reads = runs || SHELLS.contains(&name.as_str());
            let reads = reads && !tells_itself(rest) && is_piped_to(command, &name);
            if reads && rest.iter().all(|own| own.starts_with('-')) {
                let unnamed = here.unnamed();
                let is_left = |text: &String| match runs {
                    true => here.is_changed_by(text, With::new(&unnamed, &[])),
                    false => here.is_left_by(text, shell, &[]),
                };
                // Nobody looked at what was found.
                let is_found = here.found && codes.is_empty() && said.is_empty();
                if is_found || said.iter().any(is_left) {
                    return true;
                }
            }
            // It is given whatever was found, which its line does not say.
            let is_bare = rest.iter().all(|own| own.starts_with('-'));
            // What stands in brackets behind it was worked out by itself: `-Path (Join-Path …)`.
            let ends = rest.last().map(|own| own.to_ascii_lowercase());
            let ends = ends.is_some_and(|own| {
                ["-path", "-literalpath", "-filepath", "-destination"].contains(&own.as_str())
            });
            let takes = TAKES.contains(&name.as_str()) && is_bare
                || CMDLETS.contains(&name.as_str()) && (rest.is_empty() || ends);
            let is_fed = takes || fed.contains(&name);
            let more = own.iter().copied().chain(is_fed.then_some("x"));
            if looks(&more.collect::<Vec<_>>(), shell) {
                continue;
            }
            // What only copies that changes nothing of it.
            // Nor can anybody say what a program does that was found.
            let is_found = is_script(&name) || program.to_lowercase().ends_with(".exe");
            let calls = is_unknown(program) && (is_found || CALLS.is_match(program));
            let changes = is_fed && !COPYING.contains(&name.as_str()) || calls;
            if here.found && changes {
                return true;
            }
            // PowerShell works something out in place of running a program.
            let is_run = shell != Some("powershell") || !is_expression(program);
            if is_run && here.is_changed_by_command(program, rest, &codes) {
                return true;
            }
        }
        false
    }

    /// Whether a command that does more than look changes something elsewhere. `codes` are the texts its line
    /// hands to a program that runs them.
    fn is_changed_by_command(&self, program: &str, words: &[&str], codes: &[&str]) -> bool {
        // What it does without naming it, it does where it is, and what code does nobody can tell for certain.
        if !self.holds(&self.cwd) {
            return true;
        }
        let name = program_name(program);
        let name = name.as_str();
        let after = |flags: &[&str]| after(words, flags);
        let mut plain = words
            .iter()
            .enumerate()
            .filter(|(_, word)| !word.starts_with('-') && !word.contains('=') && **word != "run");
        if is_script(name) {
            return self.is_changed_by_run(program, words);
        }
        if CLIS.contains(&name) {
            return !tells_itself(words);
        }
        if name == "eval" {
            return self.is_left_by(&words.join(" "), None, &[]);
        }
        // Whatever it hands a command on to, as a text or to a shell among its words.
        let is_shell = |word: &&str| SHELLS.contains(&program_name(word).as_str());
        let inner = words.iter().position(is_shell).map(|at| &words[at..]);
        let inner = inner.filter(|own| own.len() > 1 && !SHELLS.contains(&name));
        let is_left = inner.is_some_and(|own| self.is_changed_by_command(own[0], &own[1..], codes));
        if is_left || words.iter().any(|word| self.is_left_by_text(word)) {
            return true;
        }
        if LEADS.contains(&name) {
            let first = plain.next();
            return first
                .is_some_and(|(at, own)| self.is_changed_by_command(own, &words[at + 1..], codes));
        }
        if SHELLS.contains(&name) {
            let power = matches!(name, "pwsh" | "powershell").then_some("powershell");
            // Among several letters too, as `-lc`.
            let is = |word: &&str| {
                let own = word.to_ascii_lowercase();
                let letters = own.strip_prefix('-').filter(|own| own.len() < 5);
                let letters = letters.is_some_and(|own| !own.starts_with('-') && own.contains('c'));
                letters || matches!(own.as_str(), "-command" | "/c" | "/k")
            };
            let is_hidden = |word: &&str| {
                let own = word.to_ascii_lowercase();
                own.starts_with("-enc") || matches!(own.as_str(), "-e" | "-ec")
            };
            if power.is_some() && words.iter().any(is_hidden) {
                return true;
            }
            if let Some(at) = words.iter().position(is) {
                return self.is_left_by(&words[at + 1..].join(" "), power, &[]);
            }
        }
        let file = self.unnamed();
        if RUNS.contains(&name) {
            if let Some(own) = after(code_flags(name)) {
                // Perl's own way to change the files it is given.
                let edits = |word: &&str| word.starts_with('-') && word.contains('i');
                let edits = matches!(name, "perl" | "ruby") && words.iter().any(edits);
                let (code, given) = (own.join(" "), own.get(1..).unwrap_or_default());
                let with = With {
                    first: 1,
                    ..With::new(&file, given)
                };
                return self.is_changed_by(&code, with)
                    || edits && given.iter().any(|word| self.names_outside(word, true))
                    || works_out(&script::does(&code, with)) && self.is_given(given);
            }
        }
        if matches!(name, "source" | ".") || SHELLS.contains(&name) || RUNS.contains(&name) {
            // What stands behind a dash is given to the code its line hands it.
            let given = behind(words);
            let script = words.iter().position(|word| is_script(word));
            return match script.filter(|_| given.is_empty()) {
                Some(at) => self.is_changed_by_run(words[at], &words[at + 1..]),
                // What a tool or a module of its own does with what it is given nobody can tell here.
                None if codes.is_empty() => {
                    words.iter().any(|word| self.names_outside(word, false))
                }
                None => {
                    let with = With::new(&file, given);
                    let mut own = codes
                        .iter()
                        .map(|code| works_out(&script::does(code, with)));
                    self.is_given(words) && own.any(|own| own)
                }
            };
        }
        let elsewhere = ["-t", "--t", "--remove-source"];
        let elsewhere = |word: &&str| elsewhere.iter().any(|own| word.starts_with(own));
        let is_path = |word: &str| {
            PATHS.contains(&name) || CMDLETS.contains(&name) && !word.contains(char::is_whitespace)
        };
        if COPYING.contains(&name) && !words.iter().any(elsewhere) {
            let to = after(&["-destination"]).and_then(<[&str]>::first);
            let to = to.or(words.iter().rfind(|word| !word.starts_with('-')));
            return to.is_some_and(|to| self.names_outside(to, true));
        }
        // The script of an editor of streams is no path, however it begins.
        let edits = matches!(name, "sed" | "gsed" | "awk" | "gawk");
        let mut scripted = !edits;
        let mut before = "";
        words.iter().any(|word| {
            let is_script = edits
                && (matches!(before, "-e" | "--expression")
                    || !scripted
                        && !word.starts_with('-')
                        && !matches!(before, "-f" | "-v" | "-F"));
            scripted |= is_script || edits && matches!(*word, "-e" | "-f" | "--expression");
            before = word;
            let mut prints = PRINTS.captures_iter(word);
            match is_script {
                true => name.ends_with("awk") && prints.any(|own| self.is_outside(&own[1])),
                false => self.names_outside(word, is_path(word)),
            }
        })
    }

    /// `command` without the lines a hook of its user's put before it, each of which runs a script their agent
    /// keeps for that, and nothing else. One that a project calls a hook is run by the agent itself.
    fn own_part<'a>(&self, command: &'a str) -> &'a str {
        let theirs = |line: &str| {
            let all = statements(line);
            let [words] = all.as_slice() else {
                return false;
            };
            let (own, into) = redirected(words);
            let runs = own.first().map(|own| program_name(own)).unwrap_or_default();
            let runs = RUNS.contains(&runs.as_str()) || SHELLS.contains(&runs.as_str());
            let script = own.iter().skip(1).find(|word| !word.starts_with('-'));
            let is_alone = into.is_empty() && !line.contains(['`', '$', '<', '&', '|', ';']);
            runs && is_alone && script.is_some_and(|word| is_hook(word))
        };
        let mut own = command;
        while let Some(line) = own.lines().next().filter(|line| theirs(line)) {
            own = own[line.len()..].trim_start_matches(['\r', '\n']);
        }
        own
    }
}

/// Whether a program is only asked about itself.
fn tells_itself(words: &[&str]) -> bool {
    let asks = ["--version", "-v", "-V", "--help", "-h", "help", "version"];
    words.iter().any(|word| asks.contains(word)) && words.len() < 3
}

/// Whether what is called so changes no file, whatever it is given.
fn asks(name: &str) -> bool {
    let verbs = [
        "get-",
        "measure-",
        "select-",
        "sort-",
        "format-",
        "group-",
        "compare-",
        "convertfrom-",
        "convertto-",
        "where-",
        "test-",
        "resolve-",
        "split-",
        "join-",
    ];
    ASKS.contains(&name) || verbs.iter().any(|verb| name.starts_with(verb))
}

/// Whether a statement of PowerShell only works something out.
fn is_expression(program: &str) -> bool {
    let begins = program.starts_with(['$', '[', '(', '{', '@', '+', '-', '=']);
    begins || program.contains(char::is_whitespace) && !is_rooted(program)
}

/// Whether what another program says goes to the one of this name.
fn is_piped_to(command: &str, name: &str) -> bool {
    let mut each = command.split('|').skip(1);
    each.any(|own| own.split_whitespace().next().map(program_name).as_deref() == Some(name))
}

/// Whether a command starts another agent, whom nobody keeps to these copies.
fn has_others_work(command: &str) -> bool {
    statements(command).iter().any(|words| {
        let mut own = words.iter().map(|word| program_name(word));
        own.any(|name| CLIS.contains(&name.as_str()))
    })
}

/// What stands behind the first of these options.
fn after<'a, 'w>(words: &'w [&'a str], flags: &[&str]) -> Option<&'w [&'a str]> {
    let is = |word: &&str| flags.contains(&word.to_ascii_lowercase().as_str());
    words.iter().position(is).map(|at| &words[at + 1..])
}

/// The options by which a program is given its code.
fn code_flags(name: &str) -> &'static [&'static str] {
    match name {
        "php" => &["-r"],
        "python" | "python3" | "py" => &["-c"],
        _ => &[
            "-e", "-p", "-pe", "-ne", "-pie", "-nie", "--eval", "--print",
        ],
    }
}

/// `command` with a space before what says where its output goes, which a shell needs none for: `cat a>b`.
fn spaced(command: &str) -> String {
    let (mut out, mut quote, mut escaped) = (String::with_capacity(command.len()), None, false);
    for c in command.chars() {
        match quote {
            _ if escaped => escaped = false,
            Some(own) if own == c => quote = None,
            Some('"') | None if c == '\\' => escaped = true,
            Some(_) => {}
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '>' => {
                // `2>` says which output, where it is a word of its own.
                let before = out.trim_end_matches(|c: char| c.is_ascii_digit());
                let last = before.chars().next_back();
                let is_glued = last.is_some_and(|c| !c.is_whitespace() && !";|&(<>".contains(c));
                if is_glued {
                    out.push(' ');
                }
            }
            None => {}
        }
        out.push(c);
    }
    out
}

/// Whether a command has brackets that no quotes make a text of, nor what is said of it.
fn has_brackets(command: &str) -> bool {
    let (mut quote, mut escaped, mut before) = (None, false, '\n');
    command.chars().any(|c| {
        let last = std::mem::replace(&mut before, c);
        match quote {
            // Up to the end of its line.
            Some('#') => quote = quote.filter(|_| c != '\n'),
            None if c == '#' && last.is_whitespace() && !escaped => quote = Some('#'),
            _ if escaped => escaped = false,
            Some('\'') if c != '\'' => {}
            _ if c == '\\' => escaped = true,
            Some(own) if own == c => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '(' => return true,
            _ => {}
        }
        false
    })
}

/// The texts of a command's heredocs in which a shell runs what stands in backticks and in `$(…)`: those whose mark
/// has no quotes.
fn expanded(command: &str) -> Vec<String> {
    let mut lines = command.lines();
    let mut all = Vec::new();
    while let Some(line) = lines.next() {
        let Some(found) = MARKS.captures(line) else {
            continue;
        };
        let text = lines.by_ref().take_while(|own| own.trim() != &found[2]);
        let text: Vec<&str> = text.collect();
        if found[1].is_empty() {
            all.push(text.join("\n"));
        }
    }
    all
}

/// What a shell runs of `command` in backticks, which say nothing in single quotes. In a text of its own, which has no
/// quotes, that of `$(…)` too.
fn ticked(command: &str, is_text: bool) -> Vec<String> {
    let (mut all, mut quote, mut from, mut escaped) = (Vec::new(), None, None, false);
    if is_text {
        let signs = command.match_indices("$(");
        // Two backslashes are one, and what follows them stands by itself.
        let escapes = |at: usize| at - command[..at].trim_end_matches('\\').len();
        for (at, _) in signs.filter(|(at, _)| escapes(*at) % 2 == 0) {
            let mut deep = 0;
            let mut inside = command[at + 1..].char_indices();
            let ends = inside.find(|(_, c)| {
                deep += i32::from(*c == '(') - i32::from(*c == ')');
                deep == 0
            });
            all.extend(ends.map(|(end, _)| command[at + 2..at + 1 + end].to_owned()));
        }
    }
    for (at, c) in command.char_indices() {
        let c = if is_text && matches!(c, '"' | '\'') {
            ' '
        } else {
            c
        };
        match quote {
            _ if escaped => escaped = false,
            Some('\'') if c != '\'' => {}
            _ if c == '\\' => escaped = true,
            _ if c == '`' => match from.take() {
                None => from = Some(at + 1),
                Some(from) => all.push(command[from..at].to_owned()),
            },
            // Those it runs have quotes of their own.
            _ if from.is_some() => {}
            Some(own) if own == c => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            _ => {}
        }
    }
    all
}

/// What a program that reads its code is given with it: what stands behind the dash.
fn behind<'a, 'w>(words: &'w [&'a str]) -> &'w [&'a str] {
    let options = words
        .iter()
        .take_while(|word| word.starts_with('-') || **word == words[0]);
    let dash = options.into_iter().position(|word| *word == "-");
    dash.map_or(&[], |at| &words[at + 1..])
}

/// Whether code changes a file it does not name, or has a command do so.
fn works_out(does: &script::Does) -> bool {
    let is_so = |run: &script::Run| {
        let is_untold = run.command.contains('$') || run.cwd.as_deref() == Some(UNTOLD);
        is_untold && command_reads::reads(&run.command, None).is_none()
    };
    let mut paths = does.changes.iter().chain(&does.goes);
    paths.any(Option::is_none) || does.runs.iter().any(is_so)
}

/// What shell runs a script of this name, if any does: PowerShell, or one of the others.
fn shell_of(path: &str) -> Option<Option<&'static str>> {
    let own = path.to_ascii_lowercase();
    let mut shells = SHELLED.iter();
    let end = shells.find(|end| own.ends_with(*end))?;
    Some((*end == ".ps1").then_some("powershell"))
}

fn is_script(path: &str) -> bool {
    let own = path.to_ascii_lowercase();
    SCRIPTS.iter().chain(&SHELLED).any(|end| own.ends_with(end))
}

/// The words of a command, and the files its output goes to.
fn redirected(words: &[String]) -> (Vec<&str>, Vec<&str>) {
    let (mut own, mut into) = (Vec::new(), Vec::new());
    let mut leads = false;
    for word in words {
        let to = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&' || c == '*');
        match to.strip_prefix('>') {
            _ if leads => {
                into.push(word.as_str());
                leads = false;
            }
            Some(to) => {
                let to = to.trim_start_matches(['>', '|']);
                leads = to.is_empty();
                // `2>&1` leads to no file.
                into.extend(Some(to).filter(|to| !to.is_empty() && !to.starts_with('&')));
            }
            None => own.push(word.as_str()),
        }
    }
    into.retain(|to| !matches!(*to, "/dev/null" | "$null" | "nul" | "NUL"));
    (own, into)
}

/// Whether a command by itself only looks.
fn looks(words: &[&str], shell: Option<&str>) -> bool {
    let mut line = String::new();
    for word in words {
        if word.contains('\'') {
            return false;
        }
        let bare = |c: char| c.is_ascii_alphanumeric() || "-_./:\\=".contains(c);
        match !word.is_empty() && word.chars().all(bare) {
            true => line.push_str(word),
            false => line.push_str(&format!("'{word}'")),
        }
        line.push(' ');
    }
    command_reads::reads(line.trim_end(), shell).is_some()
}

/// The files a patch of Codex's names.
fn patched(patch: &str) -> impl Iterator<Item = &str> {
    const SIGNS: [&str; 4] = [
        "*** Add File: ",
        "*** Update File: ",
        "*** Delete File: ",
        "*** Move to: ",
    ];
    patch.lines().filter_map(|line| {
        SIGNS
            .iter()
            .find_map(|sign| line.trim_start().strip_prefix(sign))
    })
}

/// Why the agent of a chat that works in `folder` may not make this call from where it is, `cwd`. None for
/// every chat but those that work on a proposal, of which none is let through that nobody could look at.
pub fn keeps(folder: &str, cwd: Option<&str>, tool: &str, input: &Value) -> Option<String> {
    if !is_proposal(folder) {
        return None;
    }
    let (tell, told) = mpsc::channel();
    let (folder, cwd) = (folder.to_owned(), cwd.map(str::to_owned));
    let (tool, input) = (tool.to_owned(), input.clone());
    std::thread::spawn(move || tell.send(refuses(&folder, cwd.as_deref(), &tool, &input)));
    let answer = told.recv_timeout(LATEST);
    answer.unwrap_or_else(|_| Some(LATE.to_owned()))
}

fn refuses(folder: &str, cwd: Option<&str>, tool: &str, input: &Value) -> Option<String> {
    if tool.starts_with("mcp__") {
        let own = tool.strip_prefix(OWN).filter(|own| !AWAY.contains(own));
        return own.is_none().then(|| OTHERS.to_owned());
    }
    let place = Place::new(folder, cwd);
    let text = |key: &str| input[key].as_str();
    let refused = match tool {
        PATCH => patched(text("command")?).any(|path| place.is_outside(path)),
        tool if is_writing(tool) => {
            let path = text("file_path").or(text("notebook_path"))?;
            let code = text("content").or(text("new_string"));
            let code = code.filter(|_| is_script(path));
            place.is_outside(path)
                || code.is_some_and(|code| place.is_changed_by_script(path, code, &[]))
        }
        tool => {
            let shell = (tool == "PowerShell").then_some("powershell");
            let command = place.own_part(text("command")?);
            let refused = place.is_left_by(command, shell, &[]);
            if refused && has_others_work(command) {
                return Some(OTHERS.to_owned());
            }
            refused
        }
    };
    refused.then(|| COPIES.to_owned())
}

/// The answer to a call by which Codex uses one of Agent Studio's own tools, for which no hook asks.
pub fn keeps_codex(folder: Option<&str>, value: &Value) -> Option<Value> {
    let params = &value["params"];
    let tool = params["tool"].as_str()?;
    let reason = keeps(folder?, None, &format!("{OWN}{tool}"), &params["arguments"]);
    let says = json!([{"type": "inputText", "text": reason?}]);
    let own = value["method"] == "item/tool/call";
    own.then(|| json!({"id": value["id"], "result": {"success": false, "contentItems": says}}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATA: &str = "C:\\Users\\me\\AppData\\Local\\app";

    fn folder() -> String {
        serves(Path::new(DATA));
        format!("{DATA}\\context-proposals\\Context")
    }

    fn refuses(folder: &str, tool: &str, input: Value) -> bool {
        let why = keeps(folder, None, tool, &input);
        assert_ne!(why.as_deref(), Some(LATE), "{input}");
        why.is_some()
    }

    #[test]
    fn an_agent_with_a_proposal_changes_its_copies_alone() {
        let folder = folder();
        let write = |path: &str| refuses(&folder, "Write", json!({"file_path": path}));
        assert!(!write(&format!("{folder}\\files\\app\\CLAUDE.md")));
        assert!(!write("files/app/CLAUDE.md") && !write("./proposal.json"));
        for path in [
            "C:\\work\\app\\CLAUDE.md",
            "../other/x.md",
            "files/../../x.md",
            "/home/me/app/CLAUDE.md",
            "/data/app/CLAUDE.md",
            "~/.claude/CLAUDE.md",
        ] {
            assert!(write(path), "{path}");
        }
        assert!(write("/c/work/app/CLAUDE.md"));
        // A script that would do it for it is not written.
        let script = |code: &str| {
            let input = json!({"file_path": "merge.mjs", "content": code});
            refuses(&folder, "Write", input)
        };
        assert!(script("fs.writeFileSync('C:/work/app/CLAUDE.md', text);"));
        assert!(!script("fs.writeFileSync('files/app/CLAUDE.md', text);"));
        assert!(!script(
            "const own = fs.readFileSync('C:/work/app/CLAUDE.md');"
        ));
        let notebook = json!({"notebook_path": "D:/a.ipynb"});
        assert!(refuses(&folder, "NotebookEdit", notebook));
    }

    #[test]
    fn its_commands_change_its_copies_alone() {
        let folder = folder();
        let own = slashed(&folder);
        let runs = |command: &str| !refuses(&folder, "Bash", json!({"command": command}));
        for command in [
            "cat \"C:/work/app/CLAUDE.md\" | head -20",
            "rg -n 'builds' /home/me/app --type md",
            "node merge.mjs files/app/memory",
            "node count.mjs C:/work/app/src",
            "rm -rf files/app/empty; del /q files\\app\\x.md",
            "rm files/app/memory/old.md",
            "sed -i 's/a/b/' files/app/CLAUDE.md",
            "sed -i '/x/d' files/app/CLAUDE.md",
            "sed -i -e 's:/old:/new:' files/app/CLAUDE.md",
            "git -C /home/me/app log --oneline -5",
            "git -C /home/me/app log --oneline -5 > log.txt",
            "cp C:/work/app/package.json files/",
            "ls C:/work/app 2>/dev/null; mkdir -p files/app/memory",
            "echo 'Logs go to C:/work/logs' >> files/app/CLAUDE.md",
            "cat > files/app/CLAUDE.md <<'EOF'\n- Builds go to C:\\work\\out, see ~/.claude/x.md\nEOF",
            "node - <<'EOF'\nconst own = fs.readFileSync('C:/work/app/package.json', 'utf8');\nfs.writeFileSync('files/found.json', own);\nEOF",
            // It reads the files themselves and writes what it found to a file of its own.
            "node - <<'EOF'\nconst own = fs.readFileSync('C:/work/app/CLAUDE.md', 'utf8');\nconst out = path.join('files', 'found.json');\nfs.writeFileSync(out, JSON.stringify(own.length));\nEOF",
            "python - <<'EOF'\ntext = open('/home/me/app/CLAUDE.md').read()\nwith open('files/app/CLAUDE.md', 'w') as out:\n    out.write(text)\nEOF",
            "rg -l builds C:/work/app/docs | xargs cat | head",
            "rg -l builds C:/work/app/docs | while read f; do wc -l \"$f\"; done",
            "for f in C:/work/app/docs/*.md; do cat \"$f\"; done > all.txt",
            &format!("cp -r files/app \"{own}/files/two\""),
            &format!("cd '{own}' && rm -r files/app"),
            "cp C:/work/app/package.json files/ -v",
            "rsync -a C:/work/app/docs/ files/docs/",
            "node -e \"console.log(require('child_process').execSync('git -C C:/work/app log -5'))\"",
            "python - <<'EOF'\nnames = open('/home/me/app/CLAUDE.md').read().split()\nnames.remove('a')\nopen('files/names.txt', 'w').write(' '.join(names))\nEOF",
            "cat > look.sh <<'EOF'\ncd C:/work/app\ngit log --oneline -5\nEOF",
            "perl -pi -e 's/a/b/' files/app/CLAUDE.md",
            // Its code says that it writes a file of its own, whatever it is given to read.
            "node - /home/me/app/CLAUDE.md <<'EOF'\nfs.writeFileSync('files/out.md', fs.readFileSync(process.argv[2]));\nEOF",
            "node - /home/me/app/CLAUDE.md files/out.md <<'EOF'\nconst [, , from, to] = process.argv;\nfs.writeFileSync(to, fs.readFileSync(from));\nEOF",
            // A script that is only read by it, and not run.
            "node - /home/me/app/tool.py <<'EOF'\nconsole.log(fs.readFileSync(process.argv[2], 'utf8').length);\nEOF",
            // What a variable stands for is known where the command says it.
            "P=/home/me/app; cat \"$P/CLAUDE.md\" | head -20",
            "F=files/app/CLAUDE.md; cat /home/me/app/CLAUDE.md; sed -i 's/a/b/' \"$F\"",
            "for f in files/app/*.md; do sed -i 's/a/b/' \"$f\"; done; cat ~/.claude/CLAUDE.md",
            "N=$(wc -l < /home/me/app/CLAUDE.md); echo \"- $N lines\" >> files/notes.md",
            "cat ~/.claude/CLAUDE.md > files/was.md; cp files/was.md \"$(pwd)/files/more.md\"",
            // What was found is copied, or only looked at.
            "for f in ~/.claude/rules/*.md; do cp \"$f\" files/; done",
            "rg -l builds ~/.claude/rules | xargs -I{} cp {} files/",
            "rg -l builds ~/.claude/rules | xargs cat; rm files/x.md",
            "rg -l '\\bCLAUDE\\.md' files | xargs sed -i 's/\\bCLAUDE\\.md/x/g'",
            "node -e \"const run = (own) => execSync(own); console.log(run('git -C C:/work/app log -5 -- CLAUDE.md'))\"",
            "git -C /home/me/app log | cat; echo 'rm it, see /home/me/app/CLAUDE.md' > files/notes.md",
            "printf 'ls /home/me/app' > look.sh && bash look.sh",
            "echo 'wc -l /home/me/app/CLAUDE.md' | bash",
            "awk '$1 > 3 { print > \"files/more.txt\" }' files/a.txt",
            "python3 -m json.tool files/a.json",
            "claude --version; codex --help",
            "eval 'cat ~/.claude/CLAUDE.md'",
            "sh -ec 'cp ~/.claude/CLAUDE.md files/'",
            "git commit -m 'mv the notes about builds'",
            "echo 'It is `rm CLAUDE.md`' >> files/a.md; echo \"on `date`\"",
            "cat > files/a.md <<'MD'\nLike this: `echo hi >> /home/me/app/CLAUDE.md` $(rm /home/me/app/CLAUDE.md)\nMD",
            "cat > files/a.md <<MD\nRun `make test` (local) on $(date)\nMD",
            "cat > files/a.md <<MD\nRun \\$(rm /home/me/app/CLAUDE.md) yourself\nMD",
            "python3 - <<'EOF'\nfrom pathlib import Path\np, mode = Path('/home/me/app/CLAUDE.md'), 'r'\nmode = 'rb'\nwith p.open(mode) as own: print(len(own.read()))\nEOF",
            // Brackets in a text are none of its own.
            "cd /home/me/app && git status --short && cd - && echo 'test (local)' > files/app/CLAUDE.md",
            "cd /home/me/app && ls && cd - && cat > files/a.md <<'MD'\n(local)\nMD",
            "python3 - <<'EOF'\nfrom subprocess import run\nrun(['git', '-C', '/home/me/app', 'log', '--', 'CLAUDE.md'])\nEOF",
            // Back where it was.
            "cd /home/me/app && ls; cd - && echo x > files/a.md",
            "cd && ls .claude",
            // What a shell reads as two words.
            "cat ~/.claude/CLAUDE.md>files/was.md; ls files 2>/dev/null; echo a2>files/b.txt",
            "f=$(ls -t ~/.claude/rules/*.md | head -1); [ -s \"$f\" ] && cat \"$f\"",
            "ls /home/me/app; node --version; kill $(pgrep make)",
            "ls files | while read d; do cp files/a.md \"files/$d/b.md\"; touch \"$d/x\"; done",
            "export P=/home/me/app; for i in 1 2; do if [ \"$(wc -l < $P/CLAUDE.md)\" -gt 1 ]; then break; fi; sleep 1; done",
        ] {
            assert!(runs(command), "{command}");
        }
        for command in [
            "rm \"C:/Users/me/.claude/projects/C--work-app/memory/old.md\"",
            "cp files/app/CLAUDE.md C:/work/app/CLAUDE.md",
            "echo hi > ~/.claude/CLAUDE.md",
            "echo hi >>~/.claude/CLAUDE.md",
            "printf 'x' | tee /home/me/app/CLAUDE.md",
            "sed -i 's/a/b/' $HOME/.claude/rules/x.md",
            "sed -i 's/a/b/' \"$CLAUDE_CONFIG_DIR/CLAUDE.md\"",
            "mv files/a.md ../../a.md",
            "node files/x.mjs --to=/home/me/app/CLAUDE.md",
            "tar -xf a.tar -C/home/me/app",
            "cd C:/work/app && npm test",
            "cd C:/work/app && rm CLAUDE.md",
            "ls ~/.claude/rules/*.md | xargs rm",
            "ls ~/.claude/rules/*.md | xargs -n 1 rm -f",
            "for f in ~/.claude/rules/*.md; do rm \"$f\"; done",
            "ls ~/.claude/rules/*.md | while read f; do rm \"$f\"; done",
            "cat > merge.mjs <<'EOF'\nfs.rmSync('C:/work/app/.claude/rules/x.md');\nEOF\nnode merge.mjs",
            "bash -c 'rm ~/.claude/CLAUDE.md'",
            "ln -s C:/work/app files/link",
            "touch /tmp/x /Volumes/disk/app/CLAUDE.md",
            "echo hi > /data/app/CLAUDE.md",
            "rm -rf /data",
            "sed -i 's/a/b/' /data/app/CLAUDE.md",
            "node - <<'EOF'\nfor (const file of ['C:/work/app/CLAUDE.md']) fs.writeFileSync(file, 'x');\nEOF",
            "node - <<'EOF'\nfs.copyFileSync('files/app/CLAUDE.md', 'C:/work/app/CLAUDE.md');\nEOF",
            "node -e \"fs.writeFileSync('C:/work/app/CLAUDE.md', 'x')\"",
            "node - <<'EOF'\nconst to = 'C:\\\\work\\\\app\\\\CLAUDE.md';\nfs.writeFileSync(to, 'x');\nEOF",
            "python - <<'EOF'\nopen('/home/me/.claude/CLAUDE.md', 'w').write('x')\nEOF",
            "node -e \"fs.unlinkSync(path.join(os.homedir(), '.claude', 'CLAUDE.md'))\"",
            "node -e \"fs.writeFileSync(process.argv[1], 'x')\" C:/work/app/CLAUDE.md",
            "node -e \"require('child_process').execSync('rm C:/work/app/CLAUDE.md')\"",
            "node -e \"require('child_process').execSync('git add -A', { cwd: 'C:/work/app' })\"",
            "node -e \"fs.symlinkSync('C:/work/app', 'files/link')\"",
            "node - <<'EOF'\nprocess.chdir('C:/work/app');\nfs.writeFileSync('CLAUDE.md', 'x');\nEOF",
            "cat > merge.sh <<'EOF'\nrm C:/work/app/CLAUDE.md\nEOF",
            "cat > merge.sh <<'EOF'\ncd C:/work/app\nnpm run format\nEOF",
            "cp files/app/CLAUDE.md C:/work/app/CLAUDE.md -f",
            "cp -t C:/work/app files/app/CLAUDE.md",
            "perl -pi -e 's/a/b/' C:/work/app/CLAUDE.md",
            "npx -y prettier --write C:/work/app/CLAUDE.md",
            "env A=1 rm C:/work/app/CLAUDE.md",
            "cd /data/app && echo hi > CLAUDE.md",
            "node - /home/me/app/CLAUDE.md <<'EOF'\nfs.writeFileSync(process.argv[2], 'x');\nEOF",
            "python - <<'EOF'\nPath('files/temp').replace('/home/me/app/CLAUDE.md')\nEOF",
            // Nobody here can read what lies in a distribution, nor what a project calls a hook.
            "python3 /home/me/app/tools/tidy.py",
            "node /home/me/app/hooks/sync.mjs",
            "node /home/me/app/.claude/hooks/sync.mjs\nls",
            "node D:/work/profiles/claude/1/hooks/sync.mjs\nls",
            // A line of a hook does nothing else.
            "cp C:/Users/me/.claude/hooks/check.py C:/work/app/check.py",
            "node C:/Users/me/.codex/hooks/x.cjs; rm C:/work/app/CLAUDE.md",
            "node C:/Users/me/.codex/hooks/x.cjs && rm C:/work/app/CLAUDE.md",
            "node C:/Users/me/.codex/hooks/x.cjs > C:/work/app/CLAUDE.md",
            "node C:/Users/me/.codex/hooks/x.cjs \"$(rm C:/work/app/CLAUDE.md)\"",
            // A name nobody gave anything here is another shell's, or none, which is the root of the disk.
            "echo hi > $L/CLAUDE.md",
            "rm -rf \"${OUT}/app\"",
            // Temporary files lie elsewhere, and so does whatever is written from there.
            "echo hi > \"$TEMP/CLAUDE.md\"; cat > ${TMPDIR}/x.md < files/a.md",
            "cd /home/me/app && git show HEAD:CLAUDE.md > \"$OUT/x.md\"",
            // Variables, and what a loop goes through.
            "P=/home/me/app; rm \"$P/CLAUDE.md\"",
            "P=/home/me/app\nrm ${P}/CLAUDE.md",
            "P=/home/me; Q=\"$P/app\"; echo hi > \"$Q/CLAUDE.md\"",
            "P=files; rm $P/a.md; P=/home/me/app; rm $P/a.md",
            "D=/home/me/app; cd \"$D/docs\" && rm CLAUDE.md",
            "D=/home/me/app; cat > \"$D/CLAUDE.md\" <<'EOF'\nhi\nEOF",
            "for f in files/a.md ~/.claude/CLAUDE.md; do echo hi > \"$f\"; done",
            "for f in ~/.claude/rules/*.md; do echo hi > \"$f\"; done",
            "for f in $(ls ~/.claude/rules/*.md); do echo hi > \"$f\"; done",
            "P=$(git -C /home/me/app rev-parse --show-toplevel); rm \"$P/CLAUDE.md\"",
            "cd \"$(git -C /home/me/app rev-parse --show-toplevel)\" && rm CLAUDE.md",
            "rm \"$(dirname /home/me/app/docs/a.md)/CLAUDE.md\"",
            "ls ~/.claude/rules/*.md | xargs -I{} cp files/x.md {}",
            // A path of its own stands for all before it.
            "node - /home/me/app/CLAUDE.md <<'EOF'\nfs.writeFileSync(path.resolve('files', process.argv[2]), 'x');\nEOF",
            "node - /home/me/app <<'EOF'\nfs.writeFileSync(path.join(process.argv[2], 'CLAUDE.md'), 'x');\nEOF",
            "python - <<'EOF'\nopen(os.path.join('files', '/data/app/CLAUDE.md'), 'w').write('x')\nEOF",
            "python - <<'EOF'\n(Path('/home/me/app') / 'CLAUDE.md').write_text('x')\nEOF",
            "python - <<'EOF'\nPath('files/temp').replace('/home/me/app/CLAUDE.md',)\nEOF",
            "python - <<'EOF'\nfor own in glob.glob('/home/me/app/.claude/rules/*.md'):\n    open(os.path.join('files', own), 'w').write('x')\nEOF",
            // Whichever of all that a name is given it may be.
            "node - <<'EOF'\nconst f = 'C:/work/app/tool.mjs';\nput(`for (const f of all) {}`);\nfs.writeFileSync(f, x);\nEOF",
            "cat files/app/CLAUDE.md>/home/me/app/CLAUDE.md",
            "echo hi>~/.claude/CLAUDE.md",
            "echo a2>>/home/me/app/CLAUDE.md",
            "echo 'a b'>/home/me/app/CLAUDE.md",
            "cd /home/me/app && node -e \"fs.writeFileSync('CLAUDE.md', 'x')\"",
            "cd /home/me/app && python3 - <<'EOF'\nopen('CLAUDE.md', 'w').write('x')\nEOF",
            "cd /home/me/app && perl -pi -e 's/a/b/' CLAUDE.md",
            // Code is run from its own folder: what it does where it is run nobody can tell for certain.
            "cd /home/me/app && node -e \"console.log(require('fs').readFileSync('CLAUDE.md', 'utf8'))\"",
            "cd /home/me/app && python3 - <<'EOF'\nfrom subprocess import run\nrun(['git', 'restore', 'CLAUDE.md'])\nEOF",
            "python3 - <<'EOF'\nfrom subprocess import run\nrun(['git', '-C', '/home/me/app', 'restore', 'CLAUDE.md'])\nEOF",
            "python3 - <<'EOF'\nimport subprocess as sp\nsp.run(['rm', '/home/me/app/CLAUDE.md'])\nEOF",
            "node -e \"require('node:fs/promises').open('/home/me/app/CLAUDE.md', 'w').then((own) => own.close())\"",
            "python3 -c \"import shutil; shutil.copy(src='files/app/CLAUDE.md', dst='/home/me/app/CLAUDE.md')\"",
            "node -e \"const save = require('fs').writeFileSync; save('/home/me/app/CLAUDE.md', 'x')\"",
            "node -e \"import('/home/me/app/tools/art.mjs').then((own) => own.tidy())\"",
            "node -e \"import('./art.mjs').then((own) => own.sheet('/home/me/app/all.png'))\"",
            "python3 - <<'EOF'\nimport subprocess as sp\nlaunch = sp.run\nlaunch(['git', '-C', '/home/me/app', 'restore', 'CLAUDE.md'])\nEOF",
            "python3 -c \"open(mode='w', file='/home/me/app/CLAUDE.md').write('new')\"",
            "python3 - <<'EOF'\nimport os\nos.open('/home/me/app/CLAUDE.md', os.O_WRONLY | os.O_TRUNC)\nEOF",
            "python3 - <<'EOF'\nimport fileinput\nfor line in fileinput.input('/home/me/app/CLAUDE.md', True): pass\nEOF",
            "cd && printf 'hi' > .claude/CLAUDE.md",
            "echo `rm /home/me/app/CLAUDE.md`",
            "ls \"`cd /home/me/app; touch 'CLAUDE.md'`\"",
            // A text whose mark has no quotes has its shell run what stands so in it.
            "cat > files/a.md <<MD\nLike this: `echo hi >> /home/me/app/CLAUDE.md`\nMD",
            "cat > files/a.md <<MD\nIt's $(cd /home/me/app && git restore CLAUDE.md)\nMD\nls",
            "python3 - <<'EOF'\nfrom pathlib import Path\np = Path('/home/me/app/CLAUDE.md')\ntext = p.read_text()\nmode = 'w'\nwith p.open(mode, encoding='utf-8') as stream: stream.write(text)\nEOF",
            "cd /home/me/app && cat > C:/Users/me/AppData/Local/app/context-proposals/Context/files/a.md <<MD\n`echo hi >> CLAUDE.md`\nMD",
            "cd /home/me/app\n# don't return until it is looked at\n(cd - && ls)\necho hi > CLAUDE.md",
            "cat > files/a.md <<MD\nRun \\\\$(rm /home/me/app/CLAUDE.md) yourself\nMD",
            // What goes back in brackets does so for these alone.
            "cd /home/me/app && (cd - && ls) && python3 -c \"open('CLAUDE.md', 'w').close()\"",
            "cd /home/me/app && (cd C:/Users/me/AppData/Local/app/context-proposals/Context && ls) && rm CLAUDE.md",
            "cd files && cd && rm .claude/CLAUDE.md",
            "cd /home/me/app; cd files; cd - && rm CLAUDE.md",
            "python - <<'EOF'\nfrom shutil import copy\ncopy('files/app/CLAUDE.md', '/home/me/app/CLAUDE.md')\nEOF",
            // A command that is handed on as a text.
            "eval 'rm /home/me/app/CLAUDE.md'",
            "wsl bash -c 'rm /home/me/app/CLAUDE.md'",
            "wsl -d Ubuntu -- sh -c \"cd /home/me/app && npm run format\"",
            "docker exec app sh -c 'echo hi > /home/me/app/CLAUDE.md'",
            "sh -ec 'rm /home/me/app/CLAUDE.md'",
            "bash -xc 'rm /home/me/app/CLAUDE.md'",
            "nohup node over.mjs --to /home/me/app/CLAUDE.md",
            "echo 'rm /home/me/app/CLAUDE.md' | bash",
            "echo \"fs.rmSync('/home/me/app/CLAUDE.md')\" | node",
            "echo 'rm /home/me/app/CLAUDE.md' > go.sh && bash go.sh",
            "cat /home/me/app/tools/tidy.sh | bash",
            // What only it knows what it does with that.
            "python3 -m black /home/me/app/src",
            "deno fmt /home/me/app/docs",
            "awk '{ print > \"/home/me/app/CLAUDE.md\" }' files/a.md",
            "perl -e 'open(F, \">/home/me/app/CLAUDE.md\"); print F 1'",
            "perl -e 'open(my $to, \">\", \"/home/me/app/CLAUDE.md\")'",
            "perl -e 'unlink \"/home/me/app/CLAUDE.md\"'",
            "ruby -e 'File.open(\"/home/me/app/CLAUDE.md\", \"w\")'",
            "ruby -e 'FileUtils.rm \"/home/me/app/CLAUDE.md\"'",
            // Another agent, whom nobody keeps to these copies.
            "claude -p 'Shorten my rules'",
            "codex exec 'Shorten my rules'",
            "npx -y @openai/codex exec 'Shorten my rules'",
            // A command another name runs, and one run nobody knows where.
            "node -e \"const run = (own) => execSync(own); run('rm C:/work/app/CLAUDE.md')\"",
            "node - <<'EOF'\nconst dir = find('C:/work/app');\nexecSync('rm CLAUDE.md', { cwd: dir });\nEOF",
            "node - <<'EOF'\nprocess.chdir(find('C:/work/app'));\nfs.rmSync('CLAUDE.md');\nEOF",
        ] {
            assert!(!runs(command), "{command}");
        }
        let power = |command: &str| !refuses(&folder, "PowerShell", json!({"command": command}));
        assert!(power("Get-Content C:\\work\\app\\CLAUDE.md -TotalCount 20"));
        for command in [
            "Set-Content -Path files\\app\\CLAUDE.md -Value 'x'",
            "Get-Content \"C:\\work\\app\\CLAUDE.md\" | Set-Content files\\was.md",
            "Copy-Item C:\\work\\app\\package.json files\\ -Force",
            "Copy-Item -Path C:\\work\\app\\docs -Destination files\\docs -Recurse",
            "Get-Content C:\\work\\app\\CLAUDE.md; Remove-Item files\\old.md",
            "Set-Content files\\a.md '/compact is what it is called'",
            "$d = 'files\\app'; Set-Content \"$d\\CLAUDE.md\" 'x'",
            "$d = Join-Path (Get-Location) 'files'; Set-Content \"$d\\a.md\" 'x'",
            "foreach ($f in Get-ChildItem files) { Copy-Item files\\a.md \"$f\\b.md\" }",
            "function Save($to) { Set-Content \"$to\\a.md\" 'x' }; Save files",
            "[IO.File]::WriteAllText((Join-Path $PWD 'files\\a.md'), 'x')",
            "$t = 'C:\\work\\app'; Get-ChildItem $t | ForEach-Object { '{0} {1:n0} KB' -f $_.Name, ($_.Length/1KB) }; \"took $((Get-Date)-$b)\"; Get-Process -Id $_.Id",
            "Get-ChildItem ~\\.claude\\rules | Where-Object { $_.Name -match 'web' -and $_.Length -gt 3 } | Select-Object Name, @{n='KB';e={[math]::Round($_.Length/1KB)}}",
        ] {
            assert!(power(command), "{command}");
        }
        for command in [
            "Copy-Item files\\app\\CLAUDE.md C:\\work\\app\\CLAUDE.md -Force",
            "Copy-Item -Destination C:\\work\\app -Path files\\app\\CLAUDE.md",
            "@'\nfs.rmSync('C:/work/app/CLAUDE.md');\n'@ | Set-Content merge.mjs",
            "Set-Content -Path C:\\work\\app\\CLAUDE.md -Value 'x'",
            "Remove-Item \"$env:USERPROFILE\\.claude\\CLAUDE.md\"",
            "Get-ChildItem C:\\work\\app\\.claude\\rules | Remove-Item",
            "[IO.File]::WriteAllText('C:\\work\\app\\CLAUDE.md', 'x')",
            // The root of a disk is no folder of its own.
            "Set-Content \\work\\app\\CLAUDE.md 'x'",
            "Set-Content -Path '\\Users\\me two\\app\\CLAUDE.md' -Value 'x'",
            "$d=New-Item -ItemType Directory -Path 'C:\\work\\app\\.claude\\rules'",
            "New-Item -ItemType Directory -Path (Join-Path 'C:\\work\\app' '.claude\\rules')",
            "Set-Content (Join-Path 'C:\\work\\app' 'CLAUDE.md') 'x'",
            "$t = Join-Path 'C:\\work\\app' 'CLAUDE.md'; Set-Content $t 'x'",
            "$t = Join-Path 'C:\\work\\app' 'CLAUDE.md'; [IO.File]::WriteAllText($t, 'x')",
            "$d=Remove-Item 'C:\\work\\app\\CLAUDE.md'",
            "$d= Remove-Item 'C:\\work\\app\\CLAUDE.md'",
            "[IO.File]::Copy('files\\app\\CLAUDE.md', 'C:\\work\\app\\CLAUDE.md', $true)",
            "[IO.File]::Delete('C:\\work\\app\\CLAUDE.md')",
            "$own = [xml](Get-Content own.xml); $own.Save('C:\\work\\app\\own.xml')",
            "$f = (Get-Item 'C:\\work\\app\\tools').FullName; & \"$f\\tidy.cmd\" --all",
            "[IO.File]::WriteAllText('\\work\\app\\CLAUDE.md', 'x')",
            "$d = 'C:\\work\\app'; Set-Content \"$d\\CLAUDE.md\" 'x'",
            "$d = 'C:\\work\\app\\'; [IO.File]::WriteAllText(\"$d\\CLAUDE.md\", 'x')",
            "$d = 'C:\\work\\app\\'; [IO.File]::WriteAllText($d + 'CLAUDE.md', 'x')",
            "[IO.File]::WriteAllText([IO.Path]::Combine('C:\\work', 'app', 'CLAUDE.md'), 'x')",
            "Get-ChildItem ~\\.claude\\rules | % { Set-Content $_.FullName 'x' }",
            "Get-ChildItem ~\\.claude\\rules | % { $_.Delete() }",
            "powershell -EncodedCommand cgBtACAAeAA=",
            "Start-Process cmd -ArgumentList '/c del C:\\work\\app\\CLAUDE.md'",
            "Invoke-Expression 'Remove-Item C:\\work\\app\\CLAUDE.md'",
        ] {
            assert!(!power(command), "{command}");
        }
    }

    /// What a script does with what it is given, that says itself.
    #[test]
    fn a_script_of_its_own_is_told_by_what_it_says() {
        let dir = tempfile::tempdir().unwrap();
        serves(dir.path());
        let folder = dir.path().join("context-proposals").join("Context");
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "count.mjs",
            "console.log(fs.readFileSync(process.argv[2]).length);",
        );
        write("tidy.mjs", "fs.writeFileSync(process.argv[2], 'x');");
        write(
            "out.mjs",
            "fs.writeFileSync('files/out.json', fs.readFileSync(process.argv[2]));",
        );
        write("over.mjs", "fs.writeFileSync('/data/app/CLAUDE.md', 'x');");
        write("count.sh", "wc -l \"$1\"");
        write("tidy.sh", "sed -i 's/a/b/' \"$1\"");
        write("over.sh", "node count.mjs\nrm /data/app/CLAUDE.md");
        write("again.sh", "bash again.sh");
        write("first.sh", "sed -i 's/a/b/' \"$1/CLAUDE.md\"");
        write(
            "from-to.mjs",
            "const [from, to] = process.argv.slice(2);\nfs.writeFileSync(to, fs.readFileSync(from));",
        );
        std::fs::create_dir_all(folder.join("scripts")).unwrap();
        let beside = "fs.writeFileSync(path.join(__dirname, 'CLAUDE.md'), 'x');";
        write("scripts/beside.mjs", beside);
        write(
            "scripts/up.mjs",
            "fs.writeFileSync(path.join(__dirname, '..', 'files', 'a.md'), 'x');",
        );
        write(
            "scripts/out.mjs",
            "fs.writeFileSync(path.join(__dirname, '..', '..', 'a.md'), 'x');",
        );
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("beside.mjs"), beside).unwrap();
        std::fs::write(elsewhere.join("looks.mjs"), "console.log(process.cwd());").unwrap();
        let elsewhere = slashed(&elsewhere.to_string_lossy());
        let runs = |command: &str| {
            let folder = folder.to_string_lossy();
            !refuses(&folder, "Bash", json!({"command": command}))
        };
        for command in [
            "node count.mjs /home/me/app/CLAUDE.md",
            "node out.mjs /home/me/app/CLAUDE.md",
            "node tidy.mjs files/app/CLAUDE.md",
            "bash count.sh /home/me/app/CLAUDE.md",
            "./tidy.sh files/app/CLAUDE.md",
            "bash first.sh files/app",
            "node from-to.mjs /home/me/app/CLAUDE.md files/was.md",
            "node scripts/beside.mjs && node scripts/up.mjs",
            &format!("node {elsewhere}/looks.mjs"),
        ] {
            assert!(runs(command), "{command}");
        }
        for command in [
            "node tidy.mjs /home/me/app/CLAUDE.md",
            "node over.mjs",
            "npx tsx over.mjs",
            "node gone.mjs /home/me/app/CLAUDE.md",
            "bash tidy.sh /home/me/app/CLAUDE.md",
            "bash over.sh",
            "./over.sh",
            "source over.sh",
            "bash again.sh",
            "bash first.sh /home/me/app",
            "node from-to.mjs files/was.md /home/me/app/CLAUDE.md",
            "node scripts/out.mjs",
            // Its own folder is where it lies, and not where it is run.
            &format!("node {elsewhere}/beside.mjs"),
        ] {
            assert!(!runs(command), "{command}");
        }
        // The line a hook of its user's puts before each command runs theirs, not its own.
        let theirs = "C:/Users/me two/.codex/hooks/more/context hook.cjs";
        assert!(runs(&format!(
            "node \"{theirs}\" --cwd 2d2a\nrm files/a.md"
        )));
        assert!(!runs(&format!(
            "node \"{theirs}\" --cwd 2d2a\nrm /data/a.md"
        )));
        // In the profile this app keeps for an account too.
        let kept = dir.path().join("profiles/codex/1a6b/hooks/x.cjs");
        let kept = slashed(&kept.to_string_lossy());
        assert!(runs(&format!("node \"{kept}\"\nrm files/a.md")));
        std::fs::create_dir_all(folder.join("hooks")).unwrap();
        write(
            "hooks/own.cjs",
            "fs.writeFileSync('/data/state.json', 'x');",
        );
        assert!(!runs("node ./hooks/own.cjs\nls"));
    }

    /// A link in its folder leads where it may not write by a name of its own.
    #[test]
    fn what_a_link_in_its_folder_leads_to_is_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        serves(dir.path());
        let folder = dir.path().join("context-proposals").join("Context");
        std::fs::create_dir_all(folder.join("files").join("own")).unwrap();
        std::fs::create_dir_all(dir.path().join("elsewhere")).unwrap();
        let link = |to: &Path, name: &str| {
            let link = folder.join("files").join(name);
            crate::linking::make_link(to, &link, true).unwrap();
        };
        link(&dir.path().join("elsewhere"), "out");
        link(&folder.join("files").join("own"), "in");
        let named = folder.to_string_lossy();
        let writes = |path: &str| !refuses(&named, "Write", json!({"file_path": path}));
        assert!(writes("files/own/a.md") && writes("files/in/a.md"));
        assert!(!writes("files/out/a.md") && !writes(&format!("{named}/files/out/b/a.md")));
        let runs = |command: &str| !refuses(&named, "Bash", json!({"command": command}));
        assert!(runs("rm files/in/a.md") && !runs("rm files/out/a.md"));
        assert!(runs("cat files/out/a.md"));
    }

    #[test]
    fn a_command_run_elsewhere_only_looks() {
        let folder = folder();
        let runs = |cwd: &str, command: &str| {
            keeps(&folder, Some(cwd), "Bash", &json!({"command": command})).is_none()
        };
        assert!(runs("C:/work/app", "rg builds docs | head"));
        assert!(!runs("C:/work/app", "rm CLAUDE.md"));
        assert!(!runs("C:/work/app", "npm test"));
        assert!(runs(&folder, "rm files/app/CLAUDE.md"));
        assert!(runs(&format!("{folder}\\one"), "rm files/app/CLAUDE.md"));
        assert!(!runs(&format!("{folder}\\one"), "rm ../../../x.json"));
    }

    #[test]
    fn the_patches_of_codex_change_its_copies_alone() {
        let folder = folder();
        let patches = |patch: &str| !refuses(&folder, PATCH, json!({"command": patch}));
        let begin = "*** Begin Patch\n";
        assert!(patches(&format!(
            "{begin}*** Update File: files/app/CLAUDE.md\n@@\n-a\n+see C:/work/x.md\n*** End Patch"
        )));
        assert!(patches(&format!(
            "{begin}*** Add File: {folder}\\files\\app\\new.md\n+a\n*** End Patch"
        )));
        for line in [
            "*** Add File: C:/work/app/CLAUDE.md",
            "*** Delete File: /home/me/app/CLAUDE.md",
            "*** Update File: files/a.md\n*** Move to: ../../../a.md",
        ] {
            assert!(
                !patches(&format!("{begin}{line}\n+a\n*** End Patch")),
                "{line}"
            );
        }
    }

    #[test]
    fn tools_that_have_others_work_stay_out_of_it() {
        let folder = folder();
        let may = |tool: &str| !refuses(&folder, tool, json!({}));
        for tool in ["pc_wait", "studio_ask_user", "send_files", "list_mcp_tools"] {
            assert!(may(&format!("{OWN}{tool}")), "{tool}");
        }
        for tool in AWAY {
            assert!(!may(&format!("{OWN}{tool}")), "{tool}");
        }
        assert!(!may("mcp__files__write_file") && !may("mcp__linear__create_issue"));
        let call = |tool: &str| json!({"id": 7, "method": "item/tool/call", "params": {"tool": tool, "arguments": {}}});
        let answer = keeps_codex(Some(&folder), &call("chat_start")).unwrap();
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["result"]["success"], false);
        assert_eq!(answer["result"]["contentItems"][0]["text"], OTHERS);
        assert_eq!(keeps_codex(Some(&folder), &call("pc_wait")), None);
        assert_eq!(keeps_codex(Some("C:/work/app"), &call("chat_start")), None);
    }

    #[test]
    fn every_other_chat_does_as_it_likes() {
        let folder = folder();
        for other in [
            "C:/work/app",
            "",
            "C:/Users/me/AppData/Local/app/context-proposals",
            "C:/work/Context",
            // Named as one of this app's, and none.
            "C:/work/context-proposals/Context",
        ] {
            let input = json!({"file_path": "D:/x.md"});
            assert!(!refuses(other, "Write", input), "{other}");
        }
        // One of a distribution, whose copies lie with Windows.
        let mounted = "/mnt/c/Users/me/AppData/Local/app/context-proposals/Context".to_owned();
        let shared = format!("\\\\wsl.localhost\\Ubuntu{}", mounted.replace('/', "\\"));
        for own in [&mounted, &shared] {
            let edits = |path: &str| !refuses(own, "Edit", json!({"file_path": path}));
            assert!(edits(&format!("{mounted}/files/a.md")), "{own}");
            assert!(edits(&format!("{folder}\\files\\a.md")), "{own}");
            assert!(!edits("/home/me/app/CLAUDE.md"), "{own}");
            assert!(!edits("/mnt/c/work/app/CLAUDE.md"), "{own}");
        }
    }
}
