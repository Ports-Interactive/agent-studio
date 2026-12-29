//! What a command prints while it runs, for whoever has it open (asked for on 2026-12-26: "I just
//! want to know if I could see what the command is outputting in real time and if that can affect
//! the performance of the command itself").
//!
//! Both CLIs give it anyway: Claude Code writes what a shell command prints to a file of its own as
//! it is printed, and Codex sends it as it comes. So it costs the agent no token, and the command
//! nothing: its output goes into a file or to its CLI whether or not somebody looks, and a reader
//! here only reads along (docs/decisions/reading-along-with-a-command.md). A file is read while
//! somebody has its command open and never otherwise. What a command that ended printed is its
//! result, as ever (`tool_output`), and nothing of this is saved with a chat, synced, exported or
//! replayed.
use crate::{
    protocol::activity::{terminal_text, ToolActivity},
    tool_output::whole::exited,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

/// How often a command somebody watches is looked at for more.
const LOOKS: Duration = Duration::from_millis(100);
/// How far apart the looks for a file that is not found come to be: each goes through every folder
/// Claude Code worked in, which can be hundreds.
const SEEKS: Duration = Duration::from_secs(1);
/// How long a reader who waits for more waits before they are told there is none. They ask again.
const WAIT: Duration = Duration::from_secs(25);
/// What Codex sent of a command past this many bytes lies on disk: a server can print for days.
const IN_MEMORY: usize = 1 << 20;

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What Codex sent so far of what a command prints.
#[derive(Clone)]
pub struct Sent(Arc<Mutex<Held>>);

struct Held {
    file: tempfile::SpooledTempFile,
    length: u64,
}

impl Default for Sent {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Held {
            file: tempfile::spooled_tempfile(IN_MEMORY),
            length: 0,
        })))
    }
}

impl std::fmt::Debug for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Its size alone: what a command printed belongs in no log.
        write!(f, "Sent({} bytes)", self.size())
    }
}

impl PartialEq for Sent {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Sent {
    pub fn push(&self, text: &str) {
        let mut held = lock(&self.0);
        let end = SeekFrom::Start(held.length);
        let kept = held.file.seek(end).is_ok() && held.file.write_all(text.as_bytes()).is_ok();
        if kept {
            held.length += text.len() as u64;
        }
    }

    pub fn size(&self) -> u64 {
        lock(&self.0).length
    }

    fn from(&self, from: u64) -> Vec<u8> {
        let mut held = lock(&self.0);
        let mut bytes = Vec::new();
        if held.file.seek(SeekFrom::Start(from)).is_ok() {
            let _ = held.file.read_to_end(&mut bytes);
        }
        bytes
    }

    /// All of it, where a command's result `told` is the shorter for lacking its middle, as Codex
    /// cuts one past a megabyte.
    pub fn completes(&self, told: &str) -> Option<String> {
        /// How much of either end is compared.
        const ENDS: usize = 1024;
        if self.size() <= told.len() as u64 {
            return None;
        }
        let all = String::from_utf8(self.from(0)).ok()?;
        let head = &told[..told.floor_char_boundary(ENDS.min(told.len()))];
        let tail = &told[told.ceil_char_boundary(told.len().saturating_sub(ENDS))..];
        (all.starts_with(head) && all.ends_with(tail)).then_some(all)
    }
}

/// Where what a command prints is found.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The file Claude Code writes for one of its tasks, by the session and the task it names.
    Task { session: String, task: String },
    /// What Codex sends of it.
    Sent(Sent),
}

/// A command whose output can be read from here on, as its CLI's lines tell
/// (`ToolDecoder::take_printing`).
#[derive(Clone, Debug, PartialEq)]
pub struct Printing {
    pub tool_id: String,
    pub source: Source,
}

/// Where a reader is in it, as the answer before told them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// They have every line before this byte, whole.
    pub from: u64,
    /// How much of it was printed as they were told.
    pub seen: u64,
    /// It was known where the command prints.
    pub known: bool,
}

/// What a command printed since a reader's place.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    /// The lines that ended, as a terminal leaves them.
    pub lines: String,
    /// The one it is at, as far as it has come. It comes again with the next answer.
    pub line: String,
    #[serde(flatten)]
    pub place: Place,
    /// The command has ended, and its result tells the rest.
    pub over: bool,
}

/// A command that runs.
struct Command {
    source: Source,
    /// The WSL distribution it runs in.
    distribution: Option<String>,
    /// Its file, once that was found.
    file: Mutex<Option<PathBuf>>,
    /// It goes on after its reply.
    stays: AtomicBool,
    over: CancellationToken,
}

/// The commands that run now, by their reply's run and their call.
#[derive(Default)]
pub struct Live {
    commands: Mutex<HashMap<(String, String), Arc<Command>>>,
}

impl Live {
    fn command(&self, run: &str, tool: &str) -> Option<Arc<Command>> {
        let key = (run.to_owned(), tool.to_owned());
        lock(&self.commands).get(&key).cloned()
    }

    fn begins(&self, run: &str, printing: Printing, distribution: Option<String>) {
        let key = (run.to_owned(), printing.tool_id);
        let mut commands = lock(&self.commands);
        // A Codex command is told of once, and a task of Claude's again as it goes to the background.
        if commands
            .get(&key)
            .is_some_and(|known| known.source == printing.source)
        {
            return;
        }
        let command = Command {
            source: printing.source,
            distribution,
            file: Mutex::default(),
            stays: AtomicBool::new(false),
            over: CancellationToken::new(),
        };
        commands.insert(key, Arc::new(command));
    }

    /// The command of a call ended: whoever waits for more of it hears so.
    pub fn ended(&self, run: &str, tool: &str) {
        let key = (run.to_owned(), tool.to_owned());
        if let Some(command) = lock(&self.commands).remove(&key) {
            command.over.cancel();
        }
    }

    /// The reply of `run` ended, and with it every command that does not go on in the background.
    pub fn reply_ended(&self, run: &str) {
        lock(&self.commands).retain(|(of, _), command| {
            let goes_on = of != run || command.stays.load(Ordering::Relaxed);
            if !goes_on {
                command.over.cancel();
            }
            goes_on
        });
    }

    /// Codex sent more of a command a reply left running.
    pub fn sent(&self, run: &str, tool: &str, text: &str) {
        if let Some(Source::Sent(sent)) = self.command(run, tool).map(|it| it.source.clone()) {
            sent.push(text);
        }
    }

    /// All a Codex command printed, where its result `told` lacks its middle.
    pub fn completes(&self, run: &str, tool: &str, told: &str) -> Option<String> {
        match &self.command(run, tool)?.source {
            Source::Sent(sent) => sent.completes(told),
            Source::Task { .. } => None,
        }
    }

    /// What the command of a call printed since `after`: at once for a reader who has nothing of it
    /// yet, and once there is more for one who does, or once it ended, or after a while without.
    pub async fn read(&self, run: &str, tool: &str, after: Option<Place>) -> Part {
        let begun = tokio::time::Instant::now();
        let had = after.unwrap_or_default();
        let (mut found, mut rests) = (None, LOOKS);
        loop {
            let waits = after.is_some() && begun.elapsed() < WAIT;
            // One that ends while they wait still tells what it printed last.
            found = self.command(run, tool).or(found);
            let Some(command) = &found else {
                // What a reader had something of and is gone has ended.
                if had.known || !waits {
                    return Part {
                        place: had,
                        over: had.known,
                        ..Part::default()
                    };
                }
                tokio::time::sleep(LOOKS).await;
                continue;
            };
            // Asked before it is read, so that what it printed last is in the answer that says so.
            let over = command.over.is_cancelled();
            let part = command.clone().read(had).await;
            if over || !waits || part.place != had {
                return Part { over, ..part };
            }
            rests = match part.place.known {
                true => LOOKS,
                false => SEEKS.min(rests * 2),
            };
            tokio::select! {
                _ = tokio::time::sleep(rests) => {}
                _ = command.over.cancelled() => {}
            }
        }
    }
}

impl Command {
    async fn read(self: Arc<Self>, had: Place) -> Part {
        let nothing = Part {
            place: had,
            ..Part::default()
        };
        match &self.source {
            Source::Sent(sent) if sent.size() == had.seen => Part {
                place: Place { known: true, ..had },
                ..Part::default()
            },
            Source::Sent(sent) => part(&sent.from(had.from), had.from),
            Source::Task { session, task } => {
                let known = lock(&self.file).clone();
                let path = match known {
                    Some(path) => Some(path),
                    None => {
                        let found = task_file(session, task, self.distribution.as_deref()).await;
                        *lock(&self.file) = found.clone();
                        found
                    }
                };
                let Some(path) = path else {
                    return nothing;
                };
                let read = crate::panics::spawn_blocking(move || file_part(&path, had)).await;
                read.ok().flatten().unwrap_or(nothing)
            }
        }
    }
}

/// What the file at `path` holds since `had`, or none where it cannot be read, as once it is gone.
fn file_part(path: &Path, had: Place) -> Option<Part> {
    let size = std::fs::metadata(path).ok()?.len();
    if size == had.seen {
        return Some(Part {
            place: Place { known: true, ..had },
            ..Part::default()
        });
    }
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(had.from)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    // How one in the background ended, which its result tells, is no line of it.
    let own = exited(&bytes).map_or(0, |(own, _)| own);
    let printed = part(&bytes[..bytes.len() - own], had.from);
    Some(Part {
        place: Place {
            seen: had.from + bytes.len() as u64,
            ..printed.place
        },
        ..printed
    })
}

/// `bytes`, which were printed from `from` on: the lines that ended, and the one it is at.
fn part(bytes: &[u8], from: u64) -> Part {
    let ended = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |at| at + 1);
    let (lines, rest) = bytes.split_at(ended);
    // A line that is drawn again and again, as a progress bar is, goes on from where it was last.
    let printed = rest.iter().rposition(|byte| *byte >= b' ').unwrap_or(0);
    let again = rest[..printed].iter().rposition(|byte| *byte == b'\r');
    let again = again.unwrap_or(0);
    let line = &rest[again..];
    // A letter may be printed in part.
    let whole = match std::str::from_utf8(line) {
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        _ => line.len(),
    };
    let text = |bytes: &[u8]| terminal_text(&String::from_utf8_lossy(bytes));
    Part {
        lines: text(lines),
        line: text(&line[..whole]),
        place: Place {
            from: from + (ended + again) as u64,
            seen: from + bytes.len() as u64,
            known: true,
        },
        over: false,
    }
}

/// What the commands of one reply print, as its CLI tells of them.
#[derive(Clone)]
pub struct Reply {
    live: Arc<Live>,
    run: String,
    distribution: Option<String>,
}

impl Reply {
    pub fn new(app: &crate::App, run: &str, distribution: Option<String>) -> Option<Self> {
        Some(Self {
            live: app.try_state::<Arc<Live>>()?.inner().clone(),
            run: run.into(),
            distribution,
        })
    }

    /// A test's reply, whose commands are read from `live`.
    #[cfg(test)]
    pub fn over(live: &Arc<Live>, run: &str) -> Self {
        Self {
            live: live.clone(),
            run: run.into(),
            distribution: None,
        }
    }

    /// Its output can be read from here on.
    pub fn begin(&self, printing: Vec<Printing>) {
        for own in printing {
            self.live.begins(&self.run, own, self.distribution.clone());
        }
    }

    /// The reply told of a call: whether its command goes on, and whether it does so in the background.
    pub fn tool(&self, tool: &ToolActivity) {
        if tool.status != "running" {
            self.live.ended(&self.run, &tool.id);
        } else if tool.background {
            if let Some(command) = self.live.command(&self.run, &tool.id) {
                command.stays.store(true, Ordering::Relaxed);
            }
        }
    }

    /// The reply hands its process to the next one, where what still runs of it goes on.
    pub fn goes_on(&self) {
        for ((run, _), command) in lock(&self.live.commands).iter() {
            if *run == self.run {
                command.stays.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// Whether `name` is an identity of Claude Code's, which names one file or folder and nothing beside.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// The file Claude Code writes what the shell command of `task` prints to:
/// `<temporary folder>/claude/<folder>/<session>/tasks/<task>.output`, in `claude-<user>` but on
/// Windows (Claude Code 2.1.358, probed 2026-12-26).
async fn task_file(session: &str, task: &str, distribution: Option<&str>) -> Option<PathBuf> {
    if !plain(session) || !plain(task) {
        return None;
    }
    let folder = match distribution {
        // A distribution that does not answer keeps nobody waiting: its command's result still comes.
        Some(distribution) => {
            let folder = crate::folders::windows_path(distribution, "/tmp");
            tokio::time::timeout(Duration::from_secs(10), folder)
                .await
                .ok()?
                .ok()?
        }
        None => temporary_folder(),
    };
    let (session, file) = (session.to_owned(), format!("{task}.output"));
    let found = crate::panics::spawn_blocking(move || find(&folder, &session, &file)).await;
    found.ok().flatten()
}

/// Where Claude Code keeps what it needs for a while.
fn temporary_folder() -> PathBuf {
    let named = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(own) = named("CLAUDE_CODE_TMPDIR") {
        return own.into();
    }
    if cfg!(windows) {
        let own = named("TEMP").or_else(|| named("TMP"));
        return own.map_or_else(std::env::temp_dir, PathBuf::from);
    }
    "/tmp".into()
}

/// The file `file` of the tasks of `session` beneath Claude Code's folders in `folder`, one for each
/// folder it works in.
fn find(folder: &Path, session: &str, file: &str) -> Option<PathBuf> {
    let own = |entry: &std::fs::DirEntry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name == "claude" || name.starts_with("claude-")
    };
    let roots = std::fs::read_dir(folder).ok()?.flatten().filter(own);
    roots.into_iter().find_map(|root| {
        let mut folders = std::fs::read_dir(root.path()).ok()?.flatten();
        folders.find_map(|works_in| {
            let path = works_in.path().join(session).join("tasks").join(file);
            path.is_file().then_some(path)
        })
    })
}

#[cfg(test)]
mod tests;
