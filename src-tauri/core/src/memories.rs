//! What the CLIs' agents remember (asked for on 2026-12-27: "I would like to see when a skill was
//! used and which memories where consulted and written as first-class features which I can see at the
//! end / on the summary of the reply"): which files are memories, what a reply's model was given
//! of them and of its instructions without asking, which of them its commands wrote (`watch`), and
//! their texts, which a window shows, changes and deletes on the computer that has them (`files`).
//!
//! What an agent opened itself and what it edited is told by the calls and the edits its reply
//! records anyway, for older replies too. Three things nothing told before, so a reply records them
//! here: the instruction files Claude Code and Codex hand their model by themselves, with their
//! tokens where the CLI counts them, the skills its user named, which load without a call, and the
//! memories a command changed, which leaves no edit: 231 of a month's replies had changed one by a
//! script alone, beside 582 that had edited one.
pub mod diff;
pub mod files;
pub(crate) mod lines;
pub mod watch;

use crate::{
    protocol::{file_changes::FilePatch, RunEvent},
    providers::SkillReference,
};
use serde::Serialize;
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::{Instant, SystemTime},
};
use tokio::sync::{mpsc, oneshot};

/// This app's hook among the CLI's `hook_callback` requests, called for each instruction file
/// Claude Code loads as it goes: a rule by the path of a file it touched, or the CLAUDE.md of a
/// folder. It is registered for a process's whole life and answered with no opinion.
const LOADED: &str = "studio-instructions";
/// How long the CLI waits for that answer, in seconds.
const TIMEOUT_SECONDS: u64 = 10;
/// How long the end of a reply waits for the last look at the memories its commands named.
const LAST_LOOK: std::time::Duration = std::time::Duration::from_secs(5);

/// The `hooks` field of a chat's `initialize` request.
pub fn hooks() -> Value {
    serde_json::json!({"InstructionsLoaded":[{"hookCallbackIds":[LOADED],"timeout":TIMEOUT_SECONDS}]})
}

/// `path` with slashes, one between two names each: a script writes `C:\\Users` for `C:\Users`.
pub(crate) fn slashed(path: &str) -> String {
    let share = path.starts_with("\\\\") || path.starts_with("//");
    let mut slashed = String::with_capacity(path.len());
    for c in path.chars() {
        let c = if c == '\\' { '/' } else { c };
        if c != '/' || !slashed.ends_with('/') {
            slashed.push(c);
        }
    }
    if share {
        slashed.insert(0, '/');
    }
    slashed
}

/// The folder of a slashed path in which an agent keeps its memory, if it lies in one: Claude's
/// auto memory in `projects/<project>/memory/` of its configuration, its sub-agents'
/// `agent-memory/` and `agent-memory-local/`, and Codex's `memories/`, in the CLIs' own folders
/// and in Agent Studio's separate profiles. `memoryFolder` in src/lib/file-changes.ts is the same.
pub fn folder_of(path: &str) -> Option<&str> {
    let parts: Vec<&str> = path.split('/').collect();
    let is = |at: usize, name: &str| {
        let part = parts.get(at);
        part.is_some_and(|part| part.eq_ignore_ascii_case(name))
    };
    // A project's key is its path with every other character a dash.
    let is_project = |at: usize| {
        let key = parts
            .get(at)
            .map(|part| part.as_bytes())
            .unwrap_or_default();
        let drive =
            key.first().is_some_and(u8::is_ascii_alphabetic) && key.get(1..3) == Some(b"--");
        (key.first() == Some(&b'-') || drive)
            && key
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
    };
    let is_profile = |at: usize, provider: &str| {
        is(at, "profiles")
            && is(at + 1, provider)
            && parts.get(at + 2).is_some_and(|id| !id.is_empty())
    };
    let is_agents = |at: usize| is(at, "agent-memory") || is(at, "agent-memory-local");
    let ends = (0..parts.len()).find_map(|at| {
        if is(at, "projects") && is_project(at + 1) && is(at + 2, "memory") {
            Some(at + 3)
        } else if is(at, ".claude") && is_agents(at + 1)
            || is(at, ".codex") && is(at + 1, "memories")
        {
            Some(at + 2)
        } else if is_profile(at, "claude") && is_agents(at + 3)
            || is_profile(at, "codex") && is(at + 3, "memories")
        {
            Some(at + 4)
        } else {
            None
        }
    })?;
    // The folder itself is no file in it.
    (ends < parts.len()).then(|| {
        let length: usize = parts[..ends].iter().map(|part| part.len() + 1).sum();
        &path[..length - 1]
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The list of its memories an agent keeps in their folder, which Claude Code gives its model at
/// every start.
pub fn is_list(path: &str) -> bool {
    let path = slashed(path);
    folder_of(&path).is_some() && file_name(&path).eq_ignore_ascii_case("memory.md")
}

/// Whether a file is a memory: one of a memory folder, or a CLAUDE.md or CLAUDE.local.md, which
/// Claude Code loads as memory wherever it is (`memoryFile` in src/lib/file-changes.ts). A folder its user
/// set for Claude Code (`autoMemoryDirectory`) is not known as one: what is written there counts among
/// the files.
pub fn is_memory(path: &str) -> bool {
    // Every file of every edit is asked after, and nearly none has either word.
    let holds = |word: &[u8]| {
        let mut parts = path.as_bytes().windows(word.len());
        parts.any(|part| part.eq_ignore_ascii_case(word))
    };
    if !holds(b"memor") && !holds(b"claude") {
        return false;
    }
    let path = slashed(path);
    let name = file_name(&path);
    folder_of(&path).is_some()
        || name.eq_ignore_ascii_case("claude.md")
        || name.eq_ignore_ascii_case("claude.local.md")
}

/// What a memory is told from every other by. The accounts of a computer may share one folder of
/// projects, each naming it by a path of its own, so that one goes by its project and its name.
pub fn key_of(path: &str) -> String {
    let path = slashed(path);
    let key = folder_of(&path).and_then(|folder| {
        let project = folder.rsplit('/').nth(1)?;
        let kept = file_name(folder).eq_ignore_ascii_case("memory");
        kept.then(|| format!("{project}{}", &path[folder.len()..]))
    });
    // Windows names a file alike in any case, and Git Bash writes its drives as folders. A project's
    // key begins with its drive.
    let drive = |text: &str| {
        let text = text.as_bytes();
        let own = |at: usize| text.get(at).is_some_and(u8::is_ascii_alphabetic);
        own(0) && matches!(text.get(1..3), Some(b":/" | b"--"))
            || text.first() == Some(&b'/') && own(1) && text.get(2) == Some(&b'/')
    };
    let windows = path.starts_with("//") || drive(&path) || key.as_deref().is_some_and(drive);
    let key = key.unwrap_or(path);
    match windows {
        true => key.to_lowercase(),
        false => key,
    }
}

/// What a memory's file says of itself, `description` in its head, and its text below that.
pub fn told(text: &str) -> (Option<String>, &str) {
    let rest = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let Some(rest) = rest.strip_prefix("---") else {
        return (None, text);
    };
    let Some(end) = rest.find("\n---") else {
        return (None, text);
    };
    let head = &rest[..end];
    let body = &rest[end + 4..];
    let body = body
        .trim_start_matches('-')
        .trim_start_matches(['\r', '\n']);
    let about = head.lines().find_map(|line| {
        let about = line.strip_prefix("description:")?.trim();
        // A text with a colon stands in quotes, as YAML has it.
        let quoted = about
            .strip_prefix('"')
            .and_then(|about| about.strip_suffix('"'))
            .map(|about| about.replace("\\\"", "\"").replace("\\\\", "\\"));
        let single = || {
            let about = about.strip_prefix('\'')?.strip_suffix('\'')?;
            Some(about.replace("''", "'"))
        };
        Some(quoted.or_else(single).unwrap_or_else(|| about.to_owned()))
    });
    (about.filter(|about| !about.is_empty()), body)
}

/// An instruction file, a rule or a list of memories a reply's model had without its agent asking.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Given {
    pub path: String,
    /// Whose it is, as its CLI says it: `User`, `Project`, `Local`, `Managed`, `AutoMem`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// How much of the context it takes, by the CLI's own count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// The file that had it load, for one that came while the reply ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// How far into the reply it came, in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// A skill the reply's user named, which its CLI loaded without its agent asking.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    pub name: String,
    /// Its file, where the message named that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// A memory a command changed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wrote {
    /// The call that ran it.
    pub id: String,
    /// How far into the reply it began, in milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    pub file: FilePatch,
}

/// What a reply records of them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub version: u32,
    pub revision: u64,
    pub run_id: String,
    pub given: Vec<Given>,
    pub wrote: Vec<Wrote>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<Named>,
}

impl Record {
    fn new(run_id: &str) -> Self {
        Self {
            version: 1,
            revision: 0,
            run_id: run_id.into(),
            given: vec![],
            wrote: vec![],
            named: vec![],
        }
    }

    /// The files the CLI says its session began with, in place of those it said before. What
    /// came by the way stays.
    fn begins_with(&mut self, files: Vec<Given>) -> bool {
        let came = self.given.iter().filter(|own| own.by.is_some());
        let came = came.filter(|own| files.iter().all(|file| file.path != own.path));
        let came: Vec<Given> = came.cloned().collect();
        let given = [files, came].concat();
        if given == self.given {
            return false;
        }
        self.given = given;
        true
    }

    fn names(&mut self, skill: Named) -> bool {
        if self.named.iter().any(|own| own.name == skill.name) {
            return false;
        }
        self.named.push(skill);
        true
    }

    fn comes(&mut self, file: Given) -> bool {
        let known = self.given.iter().position(|own| own.path == file.path);
        match known {
            // What its session began with it has anyway.
            Some(at) if self.given[at].by.is_none() => return false,
            // It comes again once a compaction took it.
            Some(at) => drop(self.given.remove(at)),
            None => {}
        }
        self.given.push(file);
        true
    }
}

/// The files of an answer to `get_context_usage`, which a running reply asks anyway
/// (`compact_window`).
fn counted(answer: &Value) -> Option<Vec<Given>> {
    let files = answer["memoryFiles"].as_array()?;
    let given = files.iter().filter_map(|file| {
        Some(Given {
            path: name(&file["path"])?,
            kind: name(&file["type"]),
            tokens: file["tokens"].as_u64(),
            by: None,
            at: None,
        })
    });
    Some(given.collect())
}

/// A path or a word a CLI named, in one line.
fn name(value: &Value) -> Option<String> {
    let name = value.as_str()?;
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// What is told to whoever looks at the memories a reply's commands name.
enum Told {
    /// The session keeps its memories in this folder, as its CLI names it.
    Folder(String),
    /// A command that only reads names these memories, which another may change as quickly.
    Reads(String),
    Begins {
        id: String,
        at: Option<u64>,
        since: SystemTime,
        command: String,
    },
    Ended(String),
    /// The reply ends: whoever asks hears once all before it was looked at.
    Last(oneshot::Sender<()>),
}

/// What a running reply is told of, and records.
#[derive(Clone)]
pub struct Reply {
    began: Instant,
    record: Arc<Mutex<Record>>,
    tell: Arc<dyn Fn(RunEvent) + Send + Sync>,
    looks: mpsc::UnboundedSender<Told>,
    /// The commands that are followed to their end.
    running: Arc<Mutex<Vec<String>>>,
    /// What stood after the slash its message began with, until the CLI says whether that is a skill.
    slashed: Arc<Mutex<Option<String>>>,
    /// The reply ended: what is found from then on, as on a disk that took too long to answer, would
    /// change a message its reader may have changed since.
    over: Arc<AtomicBool>,
}

/// The folders of memories these texts name that are yet to be looked at, each with where this
/// computer reads it.
async fn new_folders(
    watch: &mut watch::Watch,
    wsl: Option<&str>,
    texts: &[String],
) -> Vec<(String, Option<std::path::PathBuf>)> {
    if watch.wants_home(texts) {
        watch.home(files::home(wsl).await.unwrap_or_default());
    }
    let mut folders = Vec::new();
    for folder in watch.folders_in(texts) {
        if !watch.knows(&folder) {
            let here = files::here(wsl, &folder).await;
            folders.push((folder, here));
        }
    }
    folders
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Reply {
    /// Follows the reply `run`, whose CLI runs in the WSL distribution `wsl` if in any and in the
    /// folder `cwd`, and tells what it records through `tell`. The files are looked at one after
    /// another, away from the reply, which waits for none of it but at its end.
    pub fn new(
        run: &str,
        wsl: Option<String>,
        cwd: Option<String>,
        began: Instant,
        tell: impl Fn(RunEvent) + Send + Sync + 'static,
    ) -> Self {
        let (looks, mut told) = mpsc::unbounded_channel();
        let own = Self {
            began,
            record: Arc::new(Mutex::new(Record::new(run))),
            tell: Arc::new(tell),
            looks,
            running: Arc::default(),
            slashed: Arc::default(),
            over: Arc::default(),
        };
        let (record, tell) = (own.record.clone(), own.tell.clone());
        let over = own.over.clone();
        tokio::spawn(async move {
            let mut watch = Some(watch::Watch::new(wsl.clone(), cwd));
            while let Some(told) = told.recv().await {
                let Some(mut own) = watch.take() else { break };
                let looked = match told {
                    Told::Last(heard) => {
                        let _ = heard.send(());
                        watch = Some(own);
                        continue;
                    }
                    Told::Folder(folder) => {
                        let mut here = None;
                        if !own.knows(&folder) {
                            here = files::here(wsl.as_deref(), &folder).await;
                        }
                        crate::panics::spawn_blocking(move || {
                            own.folder(&folder, here);
                            own.look_around();
                            (own, vec![])
                        })
                    }
                    Told::Reads(command) => {
                        let folders = new_folders(&mut own, wsl.as_deref(), &[command]).await;
                        crate::panics::spawn_blocking(move || {
                            for (folder, here) in folders {
                                own.folder(&folder, here);
                            }
                            own.look_around();
                            (own, vec![])
                        })
                    }
                    Told::Begins {
                        id,
                        at,
                        since,
                        command,
                    } => {
                        let read = crate::panics::spawn_blocking(move || {
                            let texts = own.texts(&command);
                            (own, texts)
                        });
                        let Ok((mut own, texts)) = read.await else {
                            break;
                        };
                        let folders = new_folders(&mut own, wsl.as_deref(), &texts).await;
                        crate::panics::spawn_blocking(move || {
                            for (folder, here) in folders {
                                own.folder(&folder, here);
                            }
                            own.begins(&id, at, since, &texts);
                            (own, vec![])
                        })
                    }
                    Told::Ended(id) => crate::panics::spawn_blocking(move || {
                        let wrote = own.ended(&id);
                        (own, wrote)
                    }),
                };
                let Ok((own, wrote)) = looked.await else {
                    break;
                };
                watch = Some(own);
                if !wrote.is_empty() {
                    let mut record = lock(&record);
                    if over.load(Ordering::Relaxed) {
                        break;
                    }
                    record.wrote.extend(wrote);
                    record.revision += 1;
                    tell(RunEvent::Memory {
                        memory: record.clone(),
                    });
                }
            }
        });
        own
    }

    fn records(&self, change: impl FnOnce(&mut Record) -> bool) {
        let mut record = lock(&self.record);
        if change(&mut record) {
            record.revision += 1;
            (self.tell)(RunEvent::Memory {
                memory: record.clone(),
            });
        }
    }

    /// Takes what its user wrote: `/review the change` has Claude Code load the skill by itself.
    pub fn asked(&self, text: &str) {
        let name = text.trim_start().strip_prefix('/');
        let name = name.and_then(|rest| rest.split_whitespace().next());
        *lock(&self.slashed) = name.map(str::to_owned);
    }

    /// Takes the skills a message names by their files, as Codex is given them.
    pub fn skills(&self, skills: &[SkillReference]) {
        for skill in skills {
            let skill = Named {
                name: skill.name.clone(),
                path: Some(skill.path.clone()),
            };
            self.records(|record| record.names(skill));
        }
    }

    /// Takes a line of a Claude CLI: where the session keeps its memories, the files it began
    /// with, and each that came by the way.
    pub fn claude(&self, line: &Value) {
        match line["type"].as_str() {
            Some("system") if line["subtype"] == "init" => {
                if let Some(folder) = name(&line["memory_paths"]["auto"]) {
                    let _ = self.looks.send(Told::Folder(folder));
                }
                let skills = line["skills"].as_array().into_iter().flatten();
                let mut skills = skills.filter_map(Value::as_str);
                let slashed = lock(&self.slashed).take();
                if let Some(name) = slashed.filter(|name| skills.any(|own| own == name)) {
                    self.records(|record| record.names(Named { name, path: None }));
                }
            }
            Some("control_response") if line["response"]["subtype"] == "success" => {
                if let Some(files) = counted(&line["response"]["response"]) {
                    self.records(|record| record.begins_with(files));
                }
            }
            Some("control_request") => {
                let request = &line["request"];
                let input = &request["input"];
                // What a sub-agent works on loads into its own context, not into its chat's.
                let own = input["agent_id"].as_str().is_none_or(str::is_empty);
                if !own || request["callback_id"] != LOADED {
                    return;
                }
                // The others came as the session began, or again after a compaction, and the
                // CLI's answer names them.
                let by = name(&input["trigger_file_path"]);
                let (Some(path), Some(by)) = (name(&input["file_path"]), by) else {
                    return;
                };
                let file = Given {
                    path,
                    kind: name(&input["memory_type"]),
                    tokens: None,
                    by: Some(by),
                    at: Some(self.began.elapsed().as_millis() as u64),
                };
                self.records(|record| record.comes(file));
            }
            _ => {}
        }
    }

    /// Takes the instruction files a Codex thread says it began with (`instructionSources`).
    pub fn codex(&self, sources: &Value) {
        let files = sources.as_array().into_iter().flatten();
        let files = files.filter_map(|path| {
            Some(Given {
                path: name(path)?,
                kind: None,
                tokens: None,
                by: None,
                at: None,
            })
        });
        let files: Vec<Given> = files.collect();
        if !files.is_empty() {
            self.records(|record| record.begins_with(files));
        }
    }

    /// Follows a call of the reply: a command that may write is looked at as it begins and as it
    /// ends.
    pub fn tool(&self, tool: &crate::protocol::activity::ToolActivity) {
        let mut running = lock(&self.running);
        let followed = running.iter().position(|id| *id == tool.id);
        match (tool.status == "running", followed) {
            (true, None) => {
                let command = tool.command().filter(|_| tool.runs_command());
                let Some(command) = command.filter(|_| !tool.waiting) else {
                    return;
                };
                if tool.only_reads() {
                    // Every folder of memories has that in its name.
                    if command.contains("memor") {
                        let _ = self.looks.send(Told::Reads(command.to_owned()));
                    }
                    return;
                }
                running.push(tool.id.clone());
                let _ = self.looks.send(Told::Begins {
                    id: tool.id.clone(),
                    at: tool.start_ms,
                    since: SystemTime::now(),
                    command: command.to_owned(),
                });
            }
            (false, Some(at)) => {
                running.remove(at);
                let _ = self.looks.send(Told::Ended(tool.id.clone()));
            }
            _ => {}
        }
    }

    /// Waits until the memories were looked at a last time, for the reply to end with what its
    /// commands wrote.
    pub async fn ends(&self) {
        let left = std::mem::take(&mut *lock(&self.running));
        for id in left {
            let _ = self.looks.send(Told::Ended(id));
        }
        let (heard, hears) = oneshot::channel();
        if self.looks.send(Told::Last(heard)).is_ok() {
            let _ = tokio::time::timeout(LAST_LOOK, hears).await;
        }
        // Held as anything is told: what is on its way is told before this.
        let _record = lock(&self.record);
        self.over.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
