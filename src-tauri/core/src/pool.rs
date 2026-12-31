//! Parked per-conversation CLI processes. A completed or interrupted reply, or one a usage
//! limit stopped, leaves its Claude or Codex process waiting on stdin so the conversation's
//! next reply can continue in the same process, keeping its integrations, background work,
//! and token counters.
//! A process is reused only when the launch identity still matches; anything else restarts.
//! Closing a chat is the user's decision: a parked process stays until its chat moves to
//! History or is deleted, a later reply needs a different launch, or the app quits. Nothing
//! expires or evicts one, so background work such as a Monitor runs as long as it needs.
use crate::{
    providers::{Executable, RunRequest},
    worktrees::names::Names,
};
use std::{
    borrow::Cow,
    collections::HashMap,
    io,
    path::PathBuf,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
    sync::{mpsc, Notify},
};

/// How long an in-band interrupt may take before the process tree is killed instead.
pub const INTERRUPT_GRACE: Duration = Duration::from_secs(5);

pub enum Line {
    Out(String),
    Err(String),
}

/// Sees each line a process writes before anybody reads it, and answers whether nobody is to: those of the turn in
/// which Claude Code takes what the app tells its agent (`background_work::notes`).
pub type OutputObserver = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// What a turn a parked Claude process begins by itself becomes: a reply of its chat
/// (`peer_replies`). The process's output reader calls it with the process's `serial` and what
/// began the turn; true when a reply took the turn over, whose lines the reader then forwards,
/// those of the turn's start first.
pub type Adopter = Arc<dyn Fn(u64, OwnTurn<'_>) -> bool + Send + Sync>;

/// What began a turn the parked CLI took by itself, as its output tells (`turn_start`).
pub enum OwnTurn<'a> {
    /// Another session's message: the user line that brings it.
    Peer(&'a serde_json::Value),
    /// A report of its background work (a Monitor's event or end, a background command's end),
    /// which no line of the CLI's brings (Claude Code 2.1.348, probed 2026-12-16): the turn's first
    /// message of the model's own, which its transcript keeps under the same id, and when the turn
    /// began, in milliseconds since the epoch.
    Report {
        first: &'a serde_json::Value,
        at: u64,
    },
}

/// Numbers each process this app starts, so that a reply taking over a turn of a parked process's
/// own takes that process and no other (`Pool::take_serving`).
static SERIALS: AtomicU64 = AtomicU64::new(1);

/// The CLI's input pipe. Tokio's `ChildStdin::shutdown` leaves the pipe open, and a one-shot
/// run (background titles, Antigravity replies) ends only when the CLI reads the end of its
/// input. Shutting this down releases the handle without waiting for the CLI to read, so Stop
/// and deadlines still apply: a write in flight keeps its own handle until it completes, and
/// later writes fail as they would on a closed pipe.
pub struct Input(Option<ChildStdin>, Option<Arc<Names>>);

/// What a CLI is told, by the names of its own of the folder it works in (`Names`).
fn inward<'a>(names: &Option<Arc<Names>>, told: &'a [u8]) -> Cow<'a, [u8]> {
    let text = names.as_ref().zip(std::str::from_utf8(told).ok());
    match text.map(|(names, told)| names.inward(told)) {
        Some(Cow::Owned(told)) => Cow::Owned(told.into_bytes()),
        _ => Cow::Borrowed(told),
    }
}

impl Input {
    /// Writes lines the CLI is told, each whole.
    pub async fn write_all(&mut self, told: &[u8]) -> io::Result<()> {
        let told = inward(&self.1, told);
        AsyncWriteExt::write_all(self, &told).await
    }
}

impl AsyncWrite for Input {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match &mut self.0 {
            Some(stdin) => Pin::new(stdin).poll_write(cx, buf),
            None => Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.0 {
            Some(stdin) => Pin::new(stdin).poll_flush(cx),
            None => Poll::Ready(Ok(())),
        }
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.0 = None;
        Poll::Ready(Ok(()))
    }
}

/// The CLI's input while its process is parked, lent to its output reader. Between replies
/// the CLI can start a turn of its own, for a background task's notification or a message from
/// another session, and Claude Code refuses a call whose `PreToolUse` callback does not answer
/// in time ("PreToolUse hook did not respond before its timeout"), which kept such a turn from
/// running any command once chats had the reservation gate (`reservations::tools`). So the
/// reader answers what such a turn asks while no reply listens (`providers::parked`): its hooks
/// with no opinion, and Agent Studio's tools, permission prompts and forms as a reply would
/// refuse them. The reply that claims the process takes the input back once an answer being
/// written is complete.
#[derive(Default)]
struct Lent {
    state: Mutex<Lending>,
    returned: Notify,
    names: Option<Arc<Names>>,
}
#[derive(Default)]
enum Lending {
    /// Not lent: a reply holds the input, or it is closed.
    #[default]
    None,
    Here(ChildStdin),
    /// The output reader writes an answer with it.
    Out,
}
impl Lent {
    fn state(&self) -> std::sync::MutexGuard<'_, Lending> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn lend(&self, input: ChildStdin) {
        *self.state() = Lending::Here(input);
    }
    /// The input back, once an answer being written with it is complete; None when it was
    /// not lent.
    async fn reclaim(&self) -> Option<ChildStdin> {
        loop {
            // Looked at and put back under one lock, so an answer finishing in between can
            // never be overwritten, which would close the CLI's input.
            {
                let mut state = self.state();
                match std::mem::take(&mut *state) {
                    Lending::Here(input) => return Some(input),
                    Lending::None => return None,
                    Lending::Out => *state = Lending::Out,
                }
            }
            self.returned.notified().await;
        }
    }
    /// Writes `line` with the lent input. False when it is not lent: a reply claimed it.
    async fn write(&self, line: &str) -> bool {
        let mut input = {
            let mut state = self.state();
            match std::mem::take(&mut *state) {
                Lending::Here(input) => {
                    *state = Lending::Out;
                    input
                }
                other => {
                    *state = other;
                    return false;
                }
            }
        };
        // A pipe the CLI closed is its own end; the answer goes nowhere either way.
        let _ = input.write_all(&inward(&self.names, line.as_bytes())).await;
        let _ = input.flush().await;
        *self.state() = Lending::Here(input);
        self.returned.notify_one();
        true
    }
}

pub struct Process {
    pub exe: Executable,
    pub child: Child,
    pub stdin: Input,
    pub lines: mpsc::Receiver<Line>,
    idle: Arc<AtomicBool>,
    /// The input while parked (`Lent`).
    lent: Arc<Lent>,
    /// This process among those the app started (`SERIALS`).
    pub serial: u64,
    /// What a turn of its own becomes while it is parked.
    adopter: Arc<Mutex<Option<Adopter>>>,
    /// The two names of the folder it works in, where chats have such worktrees by turns.
    pub names: Option<Arc<Names>>,
    /// Launch identity: provider, account/profile, computer, folder, executable,
    /// reasoning, and (except for Claude's in-band selection) model.
    pub fingerprint: String,
    /// Claude's acknowledged mutable settings, separate from its launch identity.
    pub claude_settings: Option<crate::providers::claude_settings::Settings>,
    pub session_id: String,
    /// False once the protocol state is unknown (an interrupt that never confirmed, a
    /// desynchronized response); such a process is killed instead of parked.
    pub healthy: bool,
    /// The turn this process just served ended at the account's usage limit, with the CLI
    /// idle and well: only that request was refused. The process parks for the reply that
    /// continues the chat after the reset, as after a finished reply. A fresh process would
    /// resume the session from its transcript, and Claude Code then attaches the project's
    /// CLAUDE.md again in full when it changed meanwhile, which can push a long chat past its
    /// compaction threshold at once.
    pub limited: bool,
    /// Codex: the loaded thread, its reported model, and the next JSON-RPC request id.
    pub thread: String,
    pub reported_model: Option<String>,
    /// Codex: the reasoning level Default means in this process, the profile's, or none when it
    /// names none, which every reply it serves at Default runs at.
    pub default_effort: Option<String>,
    /// Codex: its app-server exposes Agent Studio's waits outside code mode, so a thread it
    /// starts calls `pc_wait` directly and its turn waits for the answer
    /// (`codex_gate::direct_waits`).
    pub direct_waits: bool,
    /// Codex: the goal of the thread it serves is active, so Codex goes on with it by itself
    /// whenever the thread is idle, which the next reply follows (`codex_goals`).
    pub goal_active: bool,
    pub next_id: u64,
    pub turns: u64,
    /// Claude's running cost total as this process last reported it, which its next reply counts
    /// its own cost from. It starts at zero with a new session; a process that resumed one goes on
    /// from the total the session's last CLI saved, unknown until a result tells
    /// (`protocol::follow_cost`).
    pub cost_total: Option<f64>,
    /// Codex: the running totals of the thread this process serves, as its last reply left them:
    /// its tokens (each report's `total`) and its estimated credits, which the next reply counts
    /// its own from (`codex_usage`).
    pub codex_tokens: Option<crate::providers::codex_usage::Totals>,
    pub codex_credits: Option<f64>,
    /// Claude: the plans the conversation's replies made so far, whose tasks its session keeps
    /// (`PlanDecoder`).
    pub plans: crate::protocol::plan::Plans,
    /// Claude background work this process keeps running after the replies that started it.
    pub background: Option<Arc<crate::background_work::Watch>>,
    /// Background work an earlier reply still waited for when it handed this process to the
    /// conversation's next reply, which goes on waiting for it.
    pub carried: Option<crate::providers::visualize::Carried>,
    /// The next reply that takes this process over once its current reply returns it.
    pub hand_off: Option<tokio::sync::oneshot::Sender<Result<Process, String>>>,
    /// The lock its CLI holds while it renews the profile's login, read at launch, since the
    /// process ends outside that launch's scope (`Executable::end`).
    renewal: Option<PathBuf>,
}

impl Process {
    pub fn new(
        exe: Executable,
        child: Child,
        fingerprint: String,
        session_id: String,
    ) -> Result<Self, String> {
        Self::new_observed(exe, child, fingerprint, session_id, None)
    }
    pub fn new_observed(
        exe: Executable,
        child: Child,
        fingerprint: String,
        session_id: String,
        observer: Option<OutputObserver>,
    ) -> Result<Self, String> {
        Self::new_in(None, exe, child, fingerprint, session_id, observer)
    }
    /// The same of a CLI that works in a reused worktree, whose folder has another name outside it.
    pub fn new_in(
        names: Option<Arc<Names>>,
        exe: Executable,
        mut child: Child,
        fingerprint: String,
        session_id: String,
        observer: Option<OutputObserver>,
    ) -> Result<Self, String> {
        let stdin = child.stdin.take().ok_or("CLI stdin is unavailable")?;
        let stdout = child.stdout.take().ok_or("CLI stdout is unavailable")?;
        let stderr = child.stderr.take().ok_or("CLI stderr is unavailable")?;
        let (tx, lines) = mpsc::channel(256);
        let idle = Arc::new(AtomicBool::new(false));
        let lent = Arc::new(Lent {
            names: names.clone(),
            ..Lent::default()
        });
        let serial = SERIALS.fetch_add(1, Ordering::Relaxed);
        let adopter: Arc<Mutex<Option<Adopter>>> = Arc::default();
        // Readers live as long as the process. While parked, output is dropped so an idle
        // CLI can never fill its pipe or accumulate unbounded memory, and what a turn of its own
        // asks is answered here, since no reply is there to answer it (`Lent`), unless a reply
        // takes over a turn it began by itself (`Adopter`).
        let (out_tx, out_idle, out_lent, out_adopter) =
            (tx.clone(), idle.clone(), lent.clone(), adopter.clone());
        let distribution = exe.wsl.as_ref().map(|wsl| wsl.distribution.clone());
        let (said, input) = (names.clone(), Input(Some(stdin), names.clone()));
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            // The start of a turn the parked CLI began by itself, until its message shows what
            // began it.
            let mut started = Starting::default();
            while let Ok(Some(line)) = lines.next_line().await {
                // A line that names a file with what a command printed says what that holds.
                let line = crate::tool_output::whole::noted(line, distribution.as_deref()).await;
                let line = match &said {
                    Some(names) => names.said(line),
                    None => line,
                };
                if observer.as_ref().is_some_and(|observer| observer(&line)) {
                    continue;
                }
                if out_idle.load(Ordering::Relaxed) {
                    match crate::providers::parked::answer(&line) {
                        Some(answer) if out_lent.write(&answer).await => continue,
                        // A reply claimed the process meanwhile: it answers.
                        Some(_) if !out_idle.load(Ordering::Relaxed) => {}
                        Some(_) => continue,
                        None => {
                            let adopter = out_adopter
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .clone();
                            let Some(adopter) = adopter else { continue };
                            let Some(start) =
                                turn_start(&mut started, &line, |turn| adopter(serial, turn))
                            else {
                                continue;
                            };
                            // A reply took the turn over: it reads the turn from its start.
                            out_idle.store(false, Ordering::Relaxed);
                            for earlier in start {
                                if out_tx.send(Line::Out(earlier)).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                } else {
                    started = Starting::default();
                }
                if out_tx.send(Line::Out(line)).await.is_err() {
                    break;
                }
            }
        });
        let err_idle = idle.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if err_idle.load(Ordering::Relaxed) {
                    continue;
                }
                if tx.send(Line::Err(line)).await.is_err() {
                    break;
                }
            }
        });
        let renewal = exe.renewal_lock();
        Ok(Self {
            exe,
            child,
            stdin: input,
            lines,
            idle,
            lent,
            serial,
            adopter,
            names,
            fingerprint,
            claude_settings: None,
            session_id,
            healthy: true,
            limited: false,
            thread: String::new(),
            reported_model: None,
            default_effort: None,
            direct_waits: false,
            goal_active: false,
            next_id: 1,
            turns: 0,
            cost_total: None,
            plans: Vec::new(),
            codex_tokens: None,
            codex_credits: None,
            background: None,
            carried: None,
            hand_off: None,
            renewal,
        })
    }
    pub fn alive(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_none()
    }
    /// Whether this parked process can serve a reply with the given launch identity and
    /// native session. The session ID is the provider-reported one recorded at bind time.
    pub fn serves(
        &mut self,
        fingerprint: &str,
        session: &crate::providers::sessions::Session,
    ) -> bool {
        self.alive()
            && self.healthy
            && self.fingerprint == fingerprint
            && session.resumed
            && !session.switched_account
            && self.session_id == session.id()
    }
    fn drain(&mut self) {
        while self.lines.try_recv().is_ok() {}
    }
    /// Stop forwarding output between replies, and lend the input to the output reader,
    /// before it drops output, so that no hook callback goes unanswered.
    pub fn park(&mut self) {
        if let Some(input) = self.stdin.0.take() {
            self.lent.lend(input);
        }
        self.idle.store(true, Ordering::Relaxed);
        self.drain();
        // Parked output is dropped, so the next reply could not tell when handed-over work
        // reports and must not wait for it.
        self.carried = None;
    }
    /// Resume forwarding output for the next reply, and take the input back once an answer
    /// the output reader is writing is complete.
    pub async fn claim(&mut self) {
        self.drain();
        self.idle.store(false, Ordering::Relaxed);
        if self.stdin.0.is_none() {
            self.stdin.0 = self.lent.reclaim().await;
        }
    }
    /// Lets a reply take over the turns this process begins by itself while it is parked, for
    /// other sessions' messages and its background work's reports (`Adopter`); None leaves them
    /// unseen, as before.
    pub fn adopt_turns(&self, adopter: Option<Adopter>) {
        *self.adopter.lock().unwrap_or_else(|e| e.into_inner()) = adopter;
    }
    /// Takes the input back for the reply that took over a turn this process began by itself,
    /// whose lines its reader already forwards: unlike `claim`, nothing is drained.
    pub async fn adopted(&mut self) {
        self.idle.store(false, Ordering::Relaxed);
        if self.stdin.0.is_none() {
            self.stdin.0 = self.lent.reclaim().await;
        }
    }
    pub async fn kill(&mut self) {
        self.exe.kill(&mut self.child).await;
        // Background work belongs to the terminated process tree.
        if let Some(watch) = self.background.take() {
            watch.ended();
        }
    }
    /// Ends the CLI once nothing more is wanted from it, letting it finish what it still has
    /// under way, such as renewing its login, before its tree is killed (`Executable::end`).
    /// Stop and a process whose protocol state is unknown use `kill`.
    pub async fn finish(mut self) {
        // Quitting waits for it, whoever ends it.
        let _ending = crate::providers::Ending::start();
        // Output is dropped from now on, so the CLI never fills its pipe while it ends.
        self.idle.store(true, Ordering::Relaxed);
        let input = match self.stdin.0.take() {
            Some(input) => Some(input),
            None => {
                let back = self.lent.reclaim();
                let back = tokio::time::timeout(crate::providers::INPUT_WITHIN, back).await;
                back.ok().flatten()
            }
        };
        self.exe.end(self.child, input, None, self.renewal).await;
        if let Some(watch) = self.background.take() {
            watch.ended();
        }
    }
}

/// The start of a turn a parked Claude process began by itself, until what began it shows
/// (`turn_start`).
#[derive(Default)]
struct Starting {
    /// Its lines so far, once one began.
    lines: Option<Vec<String>>,
    /// It began with no message: a report of background work.
    report: bool,
    /// When it began, in milliseconds since the epoch.
    at: u64,
    /// No reply takes the turn under way, which stays unseen until its result.
    skipping: bool,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            elapsed.as_millis().min(u64::MAX as u128) as u64
        })
}

/// Reads a line a parked Claude process wrote while no reply listened, for the turns it begins by
/// itself, which `take` may take over. Returns the turn's start, without the line that showed what
/// began it, once taken. Claude Code begins a turn for another session's message with a
/// `command_lifecycle` line and its system lines, then a user line of its own whose origin is
/// `peer`. It begins one for a report of background work with its `system/init` line and no
/// message at all, so that start is kept until the turn's first message of the model's own; one
/// that began 6 ms after a reply's result can begin before the process is parked, and its first
/// message comes without its start. A turn no reply takes, or begun for anything else, stays
/// unseen until its result.
fn turn_start(
    started: &mut Starting,
    line: &str,
    take: impl FnOnce(OwnTurn<'_>) -> bool,
) -> Option<Vec<String>> {
    // Lines that begin a turn, show what began one or end it, and every line of a start kept.
    const SHOWING: [&str; 5] = [
        "\"command_lifecycle\"",
        "\"peer\"",
        "\"init\"",
        "\"type\":\"assistant\"",
        "\"result\"",
    ];
    if started.lines.is_none() && !SHOWING.iter().any(|key| line.contains(key)) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    let parent = value["parent_tool_use_id"].is_null();
    let kind = value["type"].as_str();
    match kind {
        Some("command_lifecycle") => {
            *started = Starting {
                lines: (value["state"] == "started").then(|| vec![line.to_owned()]),
                ..Starting::default()
            };
            return None;
        }
        // The turn ended, whether or not a reply took it: the next begins afresh.
        Some("result") if parent => {
            *started = Starting::default();
            return None;
        }
        // A message of another session's, even without the start, as a turn already under way
        // takes it.
        Some("user") if parent && value["origin"]["kind"] == "peer" => {
            let start = started.lines.take().unwrap_or_default();
            let taken = take(OwnTurn::Peer(&value));
            *started = Starting {
                skipping: !taken,
                ..Starting::default()
            };
            return taken.then_some(start);
        }
        _ => {}
    }
    if started.skipping {
        return None;
    }
    let first = kind == Some("assistant") && parent;
    if started.report || (first && started.lines.is_none()) {
        if !first {
            started
                .lines
                .get_or_insert_with(Vec::new)
                .push(line.to_owned());
            return None;
        }
        let start = started.lines.take().unwrap_or_default();
        let at = if started.report { started.at } else { now_ms() };
        let taken = take(OwnTurn::Report { first: &value, at });
        *started = Starting {
            skipping: !taken,
            ..Starting::default()
        };
        return taken.then_some(start);
    }
    match started.lines.as_mut() {
        Some(start) if kind == Some("system") => start.push(line.to_owned()),
        // A turn begun with no message: a report of background work.
        None if kind == Some("system") && value["subtype"] == "init" => {
            *started = Starting {
                lines: Some(vec![line.to_owned()]),
                report: true,
                at: now_ms(),
                skipping: false,
            }
        }
        // A turn begun with a command whose message is no other session's.
        Some(_) => {
            *started = Starting {
                skipping: true,
                ..Starting::default()
            }
        }
        None => {}
    }
    None
}

/// The identity a parked process must share with the reply that wants to reuse it.
pub fn fingerprint(request: &RunRequest, exe: &Executable) -> Result<String, String> {
    let scope =
        crate::providers::sessions::scope(&request.agent.provider, request.location.as_ref())?;
    Ok(serde_json::json!({
        "scope": scope,
        "provider": request.agent.provider,
        "model": if request.agent.provider == "claude" { "" } else { &request.agent.model },
        "reasoning": request.agent.reasoning,
        "autoCompactTokens": request.agent.auto_compact_tokens,
        // Claude reads Fast mode at launch; Codex takes it with each turn.
        "fastMode": if request.agent.provider == "claude" { request.agent.fast_mode } else { None },
        "fallbackModel": request.agent.fallback_model,
        "outputSchema": if request.agent.provider == "claude" && !request.compact { request.agent.output_schema.as_deref() } else { None },
        "planMode": request.agent.plan_mode,
        "claudeInstructions": request.claude_instructions,
        "codexInstructions": request.codex_instructions,
        // An orchestrator's process has the mission tools, which no other chat's has.
        "mission": request.mission.as_ref().map(|m| &m.run_id),
        "plugins": crate::plugins::for_run(request),
        "sharedContext": request.shared_context,
        // The worktree it works in, where chats have these by turns.
        "folder": request.names.as_ref().map(|names| &names.at),
        "program": exe.program,
        "prefix": crate::wsl::reusable_prefix(exe),
        "installed": installed(exe),
    })
    .to_string())
}

/// The size and modification time of the CLI file a native launch runs (npm's script, or
/// the executable itself). Updating the CLI in place changes them, so the next reply starts
/// the new version instead of reusing a process that still runs the old one, which can mean
/// a different model for the same alias. WSL's Linux file is not visible from here.
pub(crate) fn installed(exe: &Executable) -> Option<String> {
    if exe.wsl.is_some() {
        return None;
    }
    let file = exe.prefix.first().map_or(exe.program.clone(), Into::into);
    let metadata = std::fs::metadata(file).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH);
    Some(format!("{}:{}", metadata.len(), modified.ok()?.as_nanos()))
}

#[derive(Default)]
pub struct Pool(Mutex<HashMap<String, Process>>);

impl Pool {
    /// Remove the conversation's parked process so a reply can decide to reuse or replace it.
    pub fn take(&self, conversation: &str) -> Option<Process> {
        self.0.lock().ok()?.remove(conversation)
    }
    /// The conversation's parked process when it is the one numbered `serial`, whose turn of its
    /// own a reply takes over (`Adopter`).
    pub fn take_serving(&self, conversation: &str, serial: u64) -> Option<Process> {
        let mut parked = self.0.lock().ok()?;
        if parked.get(conversation)?.serial != serial {
            return None;
        }
        parked.remove(conversation)
    }
    /// Whether the conversation's process is parked now.
    pub fn holds(&self, conversation: &str) -> bool {
        self.0
            .lock()
            .is_ok_and(|parked| parked.contains_key(conversation))
    }
    /// Writes `line` to the conversation's parked process. False where none is, or a reply claims it.
    pub async fn tell(&self, conversation: &str, line: &str) -> bool {
        let lent = match self.0.lock() {
            Ok(parked) => parked.get(conversation).map(|process| process.lent.clone()),
            Err(_) => None,
        };
        match lent {
            Some(lent) => lent.write(line).await,
            None => false,
        }
    }
    pub fn len(&self) -> usize {
        self.0.lock().map(|parked| parked.len()).unwrap_or(0)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Whether a parked process runs this provider's CLI on this host rather than in WSL.
    pub fn holds_native(&self, provider: &str) -> bool {
        self.0.lock().map_or(true, |parked| {
            parked
                .values()
                .any(|process| process.exe.provider == provider && process.exe.wsl.is_none())
        })
    }
    /// Keep the process for the conversation's next reply, replacing any previous process of
    /// the same conversation. Every conversation keeps its own, however many are parked.
    pub async fn park(&self, conversation: &str, mut process: Process) {
        let replaced = match self.0.lock() {
            Ok(mut parked) => {
                // In one step: a turn it begins at once is taken over from here (`take_serving`).
                process.park();
                parked.insert(conversation.into(), process)
            }
            Err(_) => Some(process),
        };
        if let Some(replaced) = replaced {
            replaced.finish().await;
        }
    }
    /// Release a conversation's process when its chat is closed (moved to History or
    /// deleted), changes under it (a rewind or a file Undo), or has its background work stopped
    /// for a measurement (`reservations`). Returns whether one was parked.
    pub async fn release(&self, conversation: &str) -> bool {
        match self.take(conversation) {
            Some(process) => {
                process.finish().await;
                true
            }
            None => false,
        }
    }
    /// Drop processes that exited on their own, recording the background work that ended
    /// with them. Idle processes stay parked however long their chat waits.
    pub async fn sweep(&self) {
        let mut exited = Vec::new();
        if let Ok(mut parked) = self.0.lock() {
            let ids: Vec<String> = parked
                .iter_mut()
                .filter_map(|(id, process)| (!process.alive()).then(|| id.clone()))
                .collect();
            for id in ids {
                exited.extend(parked.remove(&id));
            }
        }
        for process in exited.iter_mut() {
            process.kill().await;
        }
    }
    /// Ends every parked process at once, so quitting waits for the slowest rather than all. The
    /// app is ending, which finishes no chat whose Monitor still watches (`Watch::leave`).
    pub async fn shutdown(&self) {
        let mut ending = tokio::task::JoinSet::new();
        if let Ok(mut parked) = self.0.lock() {
            for (_, process) in parked.drain() {
                if let Some(watch) = &process.background {
                    watch.leave();
                }
                ending.spawn(process.finish());
            }
        }
        while ending.join_next().await.is_some() {}
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::process::Stdio;

    fn exe() -> Executable {
        Executable {
            provider: "codex".into(),
            program: if cfg!(windows) {
                "powershell.exe".into()
            } else {
                "sh".into()
            },
            prefix: vec![],
            wsl: None,
        }
    }
    // A child that waits on stdin like an idle CLI and echoes each line back.
    fn idle_child() -> Child {
        let mut command = exe().command();
        if cfg!(windows) {
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "while ($null -ne ($line = [Console]::ReadLine())) { [Console]::WriteLine($line) }",
            ]);
        } else {
            command.args(["-c", "cat"]);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command.spawn().unwrap()
    }
    pub(crate) fn process(id: &str) -> Process {
        Process::new(exe(), idle_child(), format!("fingerprint-{id}"), id.into()).unwrap()
    }

    /// Nobody would end it once the app has: one that hears nothing of its closed input stays for good.
    #[tokio::test]
    async fn what_a_reply_parks_as_the_app_ends_it_goes_with_the_app() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::App::headless(folder.path());
        crate::manage_states(&app);
        let mut late = process("late");
        assert!(late.alive());
        let (stop, runs) = (
            tokio_util::sync::CancellationToken::new(),
            app.state::<crate::runner::Runs>(),
        );
        runs.adopt("run", "chat", stop.clone()).unwrap();
        let reply = async {
            stop.cancelled().await;
            // The pool is empty by now.
            tokio::time::sleep(Duration::from_millis(100)).await;
            app.state::<Pool>().park("chat", late).await;
            runs.forget("run");
        };
        tokio::join!(crate::release_owned_work(&app), reply);
        assert!(app.state::<Pool>().is_empty());
    }

    /// A CLI takes a while to end, in which another reply can begin: it is stopped and waited for as well.
    #[tokio::test]
    async fn a_reply_that_begins_as_a_cli_still_ends_is_stopped_with_the_app() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::App::headless(folder.path());
        crate::manage_states(&app);
        // It goes on once its input has ended, for as long as this file is not there.
        let goes = folder.path().join("goes");
        let file = goes.display();
        let mut command = exe().command();
        if cfg!(windows) {
            let waits = format!("while (-not (Test-Path -LiteralPath '{file}'))");
            let does = "{ Start-Sleep -Milliseconds 20 }";
            let whole = format!("$null = [Console]::In.ReadToEnd(); {waits} {does}");
            command.args(["-NoProfile", "-NonInteractive", "-Command", &whole]);
        } else {
            let waits = format!("while [ ! -e '{file}' ]; do sleep 0.02; done");
            command.args(["-c", &format!("cat >/dev/null; {waits}")]);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let slow = Process::new(
            exe(),
            command.spawn().unwrap(),
            "slow".into(),
            "slow".into(),
        );
        let slow = slow.unwrap();
        let (first, second) = (
            tokio_util::sync::CancellationToken::new(),
            tokio_util::sync::CancellationToken::new(),
        );
        let (runs, pool) = (app.state::<crate::runner::Runs>(), app.state::<Pool>());
        runs.adopt("first", "chat", first.clone()).unwrap();
        let replies = async {
            first.cancelled().await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            pool.park("chat", slow).await;
            runs.forget("first");
            while !pool.is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            runs.adopt("second", "another", second.clone()).unwrap();
            std::fs::write(&goes, "").unwrap();
            second.cancelled().await;
            runs.forget("second");
        };
        let both = async { tokio::join!(crate::release_owned_work(&app), replies) };
        let ended = tokio::time::timeout(Duration::from_secs(60), both).await;
        assert!(ended.is_ok(), "the second reply was never stopped");
    }

    /// The window answers until it is gone: a message sent in it by then begins a reply as well.
    #[tokio::test]
    async fn a_reply_that_begins_once_all_has_ended_is_stopped_with_the_app() {
        let folder = tempfile::tempdir().unwrap();
        let app = crate::App::headless(folder.path());
        crate::manage_states(&app);
        let (stop, runs) = (
            tokio_util::sync::CancellationToken::new(),
            app.state::<crate::runner::Runs>(),
        );
        let late = async {
            // All has ended after 150 ms, or once the CLIs of other tests have, and the app is gone half a second later.
            tokio::time::sleep(Duration::from_millis(400)).await;
            runs.adopt("late", "chat", stop.clone()).unwrap();
            stop.cancelled().await;
            runs.forget("late");
        };
        // It is looked at first, so that it begins before that half second is over, however late a busy computer is.
        let both = async { tokio::join!(biased; late, crate::release_for_good(&app)) };
        let ended = tokio::time::timeout(Duration::from_secs(60), both).await;
        assert!(ended.is_ok(), "it was never stopped");
    }

    /// One that reads nothing more keeps whoever answers it waiting for good. Its end does not wait for that.
    #[tokio::test]
    async fn a_parked_cli_that_reads_no_more_is_ended() {
        let mut process = process("stuck");
        process.park();
        let held = std::mem::replace(&mut *process.lent.state(), Lending::Out);
        assert!(matches!(held, Lending::Here(_)));
        let ends = tokio::time::timeout(Duration::from_secs(30), process.finish());
        let lets_go = async {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            // It echoes until its input ends, which this is.
            drop(held);
        };
        let (ended, ()) = tokio::join!(ends, lets_go);
        assert!(ended.is_ok(), "it waits for an answer nobody reads");
    }

    #[tokio::test]
    async fn account_observer_receives_output_while_parked_without_replaying_chat_lines() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut process = Process::new_observed(
            exe(),
            idle_child(),
            "live".into(),
            "session".into(),
            Some(Arc::new(move |line| {
                tx.send(line.to_owned()).unwrap();
                false
            })),
        )
        .unwrap();
        process.park();
        assert!(
            process
                .lent
                .write("{\"method\":\"account/updated\"}\n")
                .await
        );
        let observed = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(observed.contains("account/updated"));
        assert!(process.lines.try_recv().is_err());
        process.claim().await;
        process.stdin.write_all(b"active\n").await.unwrap();
        assert!(
            matches!(tokio::time::timeout(Duration::from_secs(10),process.lines.recv()).await.unwrap(),Some(Line::Out(line)) if line == "active")
        );
        process.kill().await;
    }

    /// A chat that has a worktree by turns is known by its own folder everywhere, and by the worktree's to its CLI.
    #[tokio::test]
    async fn a_cli_calls_its_folder_by_another_name_than_everybody_else() {
        let own = "E:/trees/agent-studio-worktrees/app/fix-login-1a2b3c";
        let at = "E:/trees/agent-studio-worktrees/app/4";
        let names = Names::new(&crate::worktrees::Place::Here, own, at, &[]).unwrap();
        // This one says how many letters it reads, too.
        let mut command = exe().command();
        if cfg!(windows) {
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "while ($null -ne ($line = [Console]::ReadLine())) { [Console]::WriteLine(\"$($line.Length) $line\") }",
            ]);
        } else {
            let echo = "while IFS= read -r line; do printf '%s %s\\n' \"${#line}\" \"$line\"; done";
            command.args(["-c", echo]);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = command.spawn().unwrap();
        // Of what a parked one says nothing else is kept.
        let (says, mut said) = tokio::sync::mpsc::unbounded_channel();
        let mut process = Process::new_in(
            Some(Arc::new(names)),
            exe(),
            child,
            String::new(),
            String::new(),
            Some(Arc::new(move |line: &str| {
                let _ = says.send(line.to_owned());
                false
            })),
        )
        .unwrap();
        let tells = |folder: &str| format!(r#"{{"file":"{folder}/a.rs"}}"#);
        // PowerShell takes its time to start on a full computer.
        let mut answers = async || {
            let line = tokio::time::timeout(Duration::from_secs(180), said.recv());
            line.await.unwrap().unwrap()
        };
        let told = format!("{}\n", tells(own));
        let expected = format!("{} {}", tells(at).len(), tells(own));
        process.stdin.write_all(told.as_bytes()).await.unwrap();
        assert_eq!(answers().await, expected);
        assert!(matches!(process.lines.recv().await, Some(Line::Out(line)) if line == expected));
        // What a parked one is told goes another way.
        let pool = Pool::default();
        pool.park("chat", process).await;
        assert!(pool.tell("chat", &told).await);
        assert_eq!(answers().await, expected);
        pool.release("chat").await;
    }

    #[tokio::test]
    async fn parked_output_is_dropped_and_claimed_output_is_forwarded() {
        let mut process = process("echo");
        process.stdin.write_all(b"live\n").await.unwrap();
        let line = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
            .await
            .unwrap();
        assert!(matches!(line, Some(Line::Out(text)) if text == "live"));
        process.park();
        assert!(process.lent.write("idle\n").await);
        tokio::time::sleep(Duration::from_millis(300)).await;
        process.claim().await;
        process.stdin.write_all(b"again\n").await.unwrap();
        let line = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
            .await
            .unwrap();
        assert!(matches!(line, Some(Line::Out(text)) if text == "again"));
        assert!(process.alive());
        process.kill().await;
        assert!(!process.alive());
    }

    #[tokio::test]
    async fn hook_callbacks_asked_while_parked_get_no_opinion_and_a_claimed_process_gets_its_own() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut process = Process::new_observed(
            exe(),
            idle_child(),
            "live".into(),
            "session".into(),
            Some(Arc::new(move |line| {
                tx.send(line.to_owned()).unwrap();
                false
            })),
        )
        .unwrap();
        let hook = |id: &str| {
            format!(
                "{}\n",
                serde_json::json!({"type":"control_request","request_id":id,"request":{
                    "subtype":"hook_callback","callback_id":"studio-pc-gate",
                    "input":{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo build"}}
                }})
            )
        };
        // Between replies the echoing child asks a hook, as a turn of the CLI's own does, and the
        // reader answers it with no opinion, which the child echoes back.
        process.park();
        assert!(process.lent.write(&hook("hook-1")).await);
        let mut answered = None;
        while answered.is_none() {
            let line = tokio::time::timeout(Duration::from_secs(10), rx.recv())
                .await
                .unwrap()
                .unwrap();
            if line.contains("control_response") {
                answered = Some(line);
            }
        }
        let answer: serde_json::Value = serde_json::from_str(&answered.unwrap()).unwrap();
        assert_eq!(answer["response"]["request_id"], "hook-1");
        assert_eq!(answer["response"]["subtype"], "success");
        assert_eq!(answer["response"]["response"], serde_json::json!({}));
        assert!(process.lines.try_recv().is_err());
        // Claimed, the input is the reply's again, and a hook goes to the reply to answer.
        process.claim().await;
        process
            .stdin
            .write_all(hook("hook-2").as_bytes())
            .await
            .unwrap();
        let line = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
            .await
            .unwrap();
        assert!(matches!(line, Some(Line::Out(text)) if text.contains("hook-2")));
        tokio::time::sleep(Duration::from_millis(300)).await;
        while let Ok(seen) = rx.try_recv() {
            assert!(!seen.contains("control_response"), "{seen}");
        }
        process.kill().await;
    }

    #[tokio::test]
    async fn reclaiming_waits_for_an_answer_being_written() {
        let mut child = idle_child();
        let input = child.stdin.take().unwrap();
        let lent = Arc::new(Lent::default());
        *lent.state() = Lending::Out;
        let waiting = tokio::spawn({
            let lent = lent.clone();
            async move { lent.reclaim().await.is_some() }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!waiting.is_finished());
        // The answer is written: its input comes back, and the reply waiting for it takes it.
        *lent.state() = Lending::Here(input);
        lent.returned.notify_one();
        assert!(tokio::time::timeout(Duration::from_secs(10), waiting)
            .await
            .unwrap()
            .unwrap());
        // Taken back, nothing is lent: no answer is written and nothing more comes back.
        assert!(!lent.write("late\n").await);
        assert!(lent.reclaim().await.is_none());
        let _ = child.kill().await;
    }

    #[tokio::test]
    async fn a_parked_process_finishes_with_its_lent_input() {
        let mut process = process("finish");
        process.park();
        assert!(process.stdin.0.is_none());
        // finish closes the input it takes back, so the echoing child ends by itself.
        tokio::time::timeout(Duration::from_secs(30), process.finish())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn closing_a_chat_ends_what_its_monitor_watches_and_ending_the_app_does_not() {
        use crate::background_work::{Event, Watch};
        use crate::protocol::activity::ToolActivity;
        let pool = Pool::default();
        let mut told = Vec::new();
        for id in ["closed", "left"] {
            let lists = Arc::new(Mutex::new(Vec::new()));
            let sink = lists.clone();
            let watch = Watch::new(
                id,
                Box::new(move |event| {
                    if let Event::Snapshot(snapshot) = event {
                        let mut lists = sink.lock().unwrap();
                        lists.push((snapshot.runs.len(), snapshot.monitored));
                    }
                }),
            );
            watch.tool("run", &ToolActivity::background_launch("call", true, None));
            let mut parked = process(id);
            parked.background = Some(watch);
            pool.park(id, parked).await;
            told.push(lists);
        }
        pool.release("closed").await;
        pool.shutdown().await;
        let told: Vec<_> = told.iter().map(|t| t.lock().unwrap().clone()).collect();
        assert_eq!(told, [[(1, true), (0, false)], [(1, true), (0, true)]]);
    }

    #[tokio::test]
    async fn shutting_down_input_ends_it_so_a_one_shot_cli_exits() {
        use tokio::io::AsyncWriteExt;
        let mut process = process("one-shot");
        // Larger than the pipe buffer: the write is still in flight when the input closes.
        let prompt = "x".repeat(200_000);
        process
            .stdin
            .write_all(format!("{prompt}\n").as_bytes())
            .await
            .unwrap();
        process.stdin.shutdown().await.unwrap();
        // The child reads all of it, answers and exits at the end of its input.
        let mut output = vec![];
        while let Some(line) = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
            .await
            .expect("the child must see the end of its input")
        {
            if let Line::Out(text) = line {
                output.push(text);
            }
        }
        assert!(output == [prompt], "the whole input arrives before it ends");
        assert!(process.stdin.write_all(b"late\n").await.is_err());
        process.kill().await;
    }

    fn running(pid: u32) -> bool {
        #[cfg(windows)]
        {
            let output = std::process::Command::new("tasklist.exe")
                .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
        }
        #[cfg(unix)]
        {
            unsafe { libc::kill(pid as i32, 0) == 0 }
        }
    }

    #[tokio::test]
    async fn pool_reuses_by_conversation_and_keeps_every_parked_process() {
        let pool = Pool::default();
        assert!(!pool.holds_native("codex"));
        let first = process("a");
        let first_pid = first.child.id().unwrap();
        pool.park("a", first).await;
        // A Codex update waits while a parked process runs this host's CLI.
        assert!(pool.holds_native("codex") && !pool.holds_native("claude"));
        pool.park("a", process("a2")).await;
        assert!(
            !running(first_pid),
            "re-parking a conversation kills its previous process"
        );
        assert_eq!(pool.len(), 1);
        let current = pool.take("a").unwrap();
        assert_eq!(current.fingerprint, "fingerprint-a2");
        assert!(pool.take("a").is_none());
        pool.park("a", current).await;
        // Only the user closes a chat: parking more conversations evicts none of them.
        for id in ["b", "c", "d", "e", "f"] {
            pool.park(id, process(id)).await;
        }
        assert_eq!(pool.len(), 6);
        let mut oldest = pool.take("a").unwrap();
        assert!(oldest.alive());
        oldest.kill().await;
        let released = pool.take("b").unwrap();
        let released_pid = released.child.id().unwrap();
        pool.park("b", released).await;
        pool.release("b").await;
        assert!(!running(released_pid));
        assert!(pool.take("b").is_none());
        pool.shutdown().await;
        assert_eq!(pool.len(), 0);
        assert!(!pool.holds_native("codex"));
    }

    #[tokio::test(start_paused = true)]
    async fn sweep_keeps_idle_processes_and_drops_exited_ones() {
        let pool = Pool::default();
        pool.park("idle", process("idle")).await;
        let mut exited = process("exited");
        exited.child.kill().await.unwrap();
        pool.park("exited", exited).await;
        // A day without a reply closes nothing; the user decides when a chat is done.
        tokio::time::advance(Duration::from_secs(24 * 60 * 60)).await;
        pool.sweep().await;
        assert!(pool.take("exited").is_none());
        let mut idle = pool.take("idle").unwrap();
        assert!(idle.alive());
        idle.kill().await;
    }

    #[tokio::test]
    async fn a_parked_process_serves_only_the_session_the_provider_reported() {
        let root = tempfile::tempdir().unwrap();
        let conversation = uuid::Uuid::new_v4().to_string();
        let mut request: RunRequest = serde_json::from_value(serde_json::json!({"runId":uuid::Uuid::new_v4(),"conversationId":conversation,"agent":{"provider":"codex","model":"fixture","reasoning":"low","instructions":""},"messages":[{"role":"user","text":"First"}]})).unwrap();
        request.native_session =
            crate::providers::sessions::Session::prepare(root.path(), &request).unwrap();
        let identity = fingerprint(&request, &exe()).unwrap();
        let first = request.native_session.take().unwrap();
        let mut process = process("codex");
        process.session_id = first.id().to_string();
        // Codex names its own thread; the binding records that identity.
        let thread = uuid::Uuid::new_v4().to_string();
        first.bind(&thread, true).unwrap();
        drop(first);
        request.messages.push(
            serde_json::from_value(serde_json::json!({"role":"assistant","text":"READY"})).unwrap(),
        );
        request.messages.push(
            serde_json::from_value(serde_json::json!({"role":"user","text":"Second"})).unwrap(),
        );
        let second = crate::providers::sessions::Session::prepare(root.path(), &request)
            .unwrap()
            .unwrap();
        assert!(second.resumed);
        assert!(!second.switched_account);
        assert_eq!(second.id(), thread);
        assert_eq!(process.fingerprint, "fingerprint-codex");
        process.fingerprint = identity.clone();
        assert!(
            !process.serves(&identity, &second),
            "the pre-bind identity must not match the reported thread"
        );
        process.session_id = thread.clone();
        assert!(process.serves(&identity, &second));
        let mut changed = request.clone();
        changed.agent.model = "other".into();
        assert!(!process.serves(&fingerprint(&changed, &exe()).unwrap(), &second));
        process.healthy = false;
        assert!(!process.serves(&identity, &second));
        process.healthy = true;
        process.kill().await;
        assert!(!process.serves(&identity, &second));
    }

    #[test]
    fn fingerprint_covers_model_reasoning_and_executable() {
        let request: RunRequest = serde_json::from_value(serde_json::json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"codex","model":"fixture","reasoning":"high","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        let mut other = exe();
        let base = fingerprint(&request, &exe()).unwrap();
        other.prefix = vec!["--wsl".into()];
        assert_ne!(base, fingerprint(&request, &other).unwrap());
        let mut changed = request.clone();
        changed.agent.reasoning = "low".into();
        assert_ne!(base, fingerprint(&changed, &exe()).unwrap());
        changed.agent.reasoning = "high".into();
        changed.agent.model = "other".into();
        assert_ne!(base, fingerprint(&changed, &exe()).unwrap());
        changed.agent.model = "fixture".into();
        changed.agent.instructions = "changed".into();
        assert_eq!(
            base,
            fingerprint(&changed, &exe()).unwrap(),
            "instructions travel in-band and do not restart the process"
        );
        for fast in [Some(true), Some(false)] {
            changed.agent.fast_mode = fast;
            assert_eq!(
                base,
                fingerprint(&changed, &exe()).unwrap(),
                "Codex takes Fast mode with each turn"
            );
        }
    }

    #[test]
    fn an_updated_cli_file_is_a_new_launch_identity() {
        let request: RunRequest = serde_json::from_value(serde_json::json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"opus","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("claude.exe");
        std::fs::write(&program, "2.1.278").unwrap();
        let native = Executable {
            provider: "claude".into(),
            program: program.clone(),
            prefix: vec![],
            wsl: None,
        };
        let base = fingerprint(&request, &native).unwrap();
        assert_eq!(base, fingerprint(&request, &native).unwrap());
        std::fs::write(&program, "2.1.281 ").unwrap();
        assert_ne!(base, fingerprint(&request, &native).unwrap());
        // npm installs run their script through Node, so the script is what an update changes.
        let script = dir.path().join("cli.js");
        std::fs::write(&script, "2.1.278").unwrap();
        let npm = Executable {
            prefix: vec![script.to_string_lossy().into_owned()],
            ..native
        };
        let base = fingerprint(&request, &npm).unwrap();
        std::fs::write(&script, "2.1.281 ").unwrap();
        assert_ne!(base, fingerprint(&request, &npm).unwrap());
    }

    #[test]
    fn claude_only_excludes_native_mutable_settings_from_launch_identity() {
        let mut request: RunRequest = serde_json::from_value(serde_json::json!({"runId":uuid::Uuid::new_v4(),"agent":{"provider":"claude","model":"sonnet","reasoning":"high","instructions":""},"messages":[{"role":"user","text":"hi"}]})).unwrap();
        let base = fingerprint(&request, &exe()).unwrap();
        request.agent.model = "opus".into();
        request.agent.max_thinking_tokens = Some(4096);
        assert_eq!(base, fingerprint(&request, &exe()).unwrap());
        request.agent.reasoning = "low".into();
        assert_ne!(base, fingerprint(&request, &exe()).unwrap());
        request.agent.reasoning = "high".into();
        request.agent.plan_mode = true;
        assert_ne!(base, fingerprint(&request, &exe()).unwrap());
        request.agent.plan_mode = false;
        request.agent.auto_compact_tokens = Some(200000);
        assert_ne!(base, fingerprint(&request, &exe()).unwrap());
        request.agent.auto_compact_tokens = None;
        request.agent.output_schema = Some("{\"type\":\"object\"}".into());
        assert_ne!(base, fingerprint(&request, &exe()).unwrap());
        request.agent.output_schema = None;
        request.agent.fast_mode = Some(true);
        assert_ne!(base, fingerprint(&request, &exe()).unwrap());
    }

    // Lines a parked Claude Code 2.1.337 wrote as it began a turn for another session's message.
    const LIFECYCLE: &str = r#"{"type":"command_lifecycle","command_uuid":"m1","state":"started"}"#;
    const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"s"}"#;
    const STATUS: &str = r#"{"type":"system","subtype":"status","status":null}"#;
    const PEER: &str = r#"{"type":"user","uuid":"m1","parent_tool_use_id":null,"isReplay":true,"origin":{"kind":"peer","from":"uds:x","name":"Builder"},"message":{"role":"user","content":"Hi"}}"#;

    /// The id of the line that showed what began a turn, and whether it was a report's.
    fn offered(turn: OwnTurn<'_>) -> (String, bool) {
        match turn {
            OwnTurn::Peer(message) => (message["uuid"].as_str().unwrap().into(), false),
            OwnTurn::Report { first, .. } => (first["uuid"].as_str().unwrap().into(), true),
        }
    }

    #[test]
    fn a_turn_the_parked_cli_begins_for_another_session_s_message_is_offered_with_its_start() {
        let mut started = Starting::default();
        for line in [LIFECYCLE, INIT, STATUS] {
            assert!(turn_start(&mut started, line, |_| unreachable!()).is_none());
        }
        let mut taken = None;
        let start = turn_start(&mut started, PEER, |turn| {
            taken = Some(offered(turn));
            true
        })
        .unwrap();
        assert_eq!(taken.unwrap(), ("m1".to_owned(), false));
        assert_eq!(start, [LIFECYCLE, INIT, STATUS]);
        assert!(started.lines.is_none());
        // A turn begun with a command for anything else is not offered.
        let other = r#"{"type":"user","uuid":"b","parent_tool_use_id":null,"message":{"role":"user","content":"Queued"}}"#;
        for line in [LIFECYCLE, INIT] {
            turn_start(&mut started, line, |_| unreachable!());
        }
        assert!(turn_start(&mut started, other, |_| panic!("offered a queued message")).is_none());
        assert!(started.lines.is_none());
        // One no reply takes stays unseen, and a start other output interrupts is dropped.
        turn_start(&mut started, LIFECYCLE, |_| unreachable!());
        assert!(turn_start(&mut started, PEER, |_| false).is_none());
        turn_start(&mut started, LIFECYCLE, |_| unreachable!());
        turn_start(
            &mut started,
            r#"{"type":"stream_event"}"#,
            |_| unreachable!(),
        );
        assert!(started.lines.is_none());
        // A message taken without its start comes alone.
        assert!(turn_start(&mut started, PEER, |_| true).unwrap().is_empty());
    }

    // Lines a parked Claude Code 2.1.348 wrote as it began a turn for a Monitor's event (probed
    // 2026-12-16): no command and no message, then the model's first one.
    const REQUEST: &str = r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_1"}},"parent_tool_use_id":null,"uuid":"e1"}"#;
    const FIRST: &str = r#"{"type":"assistant","message":{"id":"msg_1","content":[{"type":"text","text":"The watcher reported."}]},"parent_tool_use_id":null,"uuid":"d1f03fb2-d625-48e0-9187-825c94e20ac4"}"#;

    #[test]
    fn a_turn_the_parked_cli_begins_for_its_background_work_is_offered_at_its_first_message() {
        let mut started = Starting::default();
        let before = now_ms();
        let child = r#"{"type":"assistant","message":{"content":[]},"parent_tool_use_id":"agent","uuid":"c"}"#;
        for line in [INIT, STATUS, REQUEST, child] {
            assert!(turn_start(&mut started, line, |_| unreachable!()).is_none());
        }
        let mut taken = None;
        let start = turn_start(&mut started, FIRST, |turn| {
            if let OwnTurn::Report { at, .. } = &turn {
                assert!(*at >= before && *at <= now_ms());
            }
            taken = Some(offered(turn));
            true
        })
        .unwrap();
        assert_eq!(
            taken.unwrap(),
            ("d1f03fb2-d625-48e0-9187-825c94e20ac4".to_owned(), true)
        );
        // Its whole start, a sub-agent's lines included, in order.
        assert_eq!(start, [INIT, STATUS, REQUEST, child]);
        assert!(started.lines.is_none() && !started.report);
        // One that ends without a message of the model's own, or that no reply takes, stays
        // unseen; the next starts afresh.
        let result = r#"{"type":"result","subtype":"success","parent_tool_use_id":null}"#;
        for line in [INIT, REQUEST, result] {
            assert!(turn_start(&mut started, line, |_| unreachable!()).is_none());
        }
        assert!(started.lines.is_none() && !started.report);
        turn_start(&mut started, INIT, |_| unreachable!());
        assert!(turn_start(&mut started, FIRST, |_| false).is_none());
        assert!(started.lines.is_none() && !started.report);
        // The rest of a turn no reply took is never offered, until its result.
        assert!(turn_start(&mut started, FIRST, |_| unreachable!()).is_none());
        turn_start(&mut started, result, |_| unreachable!());
        // One begun before its process was parked comes without its start.
        let missed = turn_start(&mut started, FIRST, |turn| offered(turn).1).unwrap();
        assert!(missed.is_empty());
        // A turn begun with a command whose message is no other session's stays unseen.
        for line in [LIFECYCLE, INIT, REQUEST, FIRST] {
            assert!(turn_start(&mut started, line, |_| unreachable!()).is_none());
        }
        turn_start(&mut started, result, |_| unreachable!());
        // A message of another session's begins with a command, never as a report.
        for line in [LIFECYCLE, INIT, STATUS] {
            turn_start(&mut started, line, |_| unreachable!());
        }
        assert!(!started.report);
        assert_eq!(
            turn_start(&mut started, PEER, |turn| !offered(turn).1)
                .unwrap()
                .len(),
            3
        );
    }

    #[tokio::test]
    async fn a_reply_takes_over_a_turn_the_parked_cli_begins_and_reads_it_from_its_start() {
        let mut process = process("peer");
        let serial = process.serial;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        process.adopt_turns(Some(Arc::new(move |taken, turn| {
            tx.send((taken, offered(turn).0)).unwrap();
            true
        })));
        process.park();
        let assistant = r#"{"type":"assistant","message":{"content":[]}}"#;
        let lines = [LIFECYCLE, INIT, STATUS, PEER, assistant];
        for line in lines {
            assert!(process.lent.write(&format!("{line}\n")).await);
        }
        let (offered, id) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!((offered, id.as_str()), (serial, "m1"));
        process.adopted().await;
        for expected in lines {
            let line = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
                .await
                .unwrap();
            assert!(matches!(line, Some(Line::Out(text)) if text == expected));
        }
        // The input is the reply's again.
        process.stdin.write_all(b"answer\n").await.unwrap();
        let line = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
            .await
            .unwrap();
        assert!(matches!(line, Some(Line::Out(text)) if text == "answer"));
        process.kill().await;
    }

    #[tokio::test]
    async fn a_reply_takes_over_a_turn_the_parked_cli_begins_for_its_background_work() {
        let mut process = process("report");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        process.adopt_turns(Some(Arc::new(move |_, turn| {
            tx.send(offered(turn)).unwrap();
            true
        })));
        process.park();
        let lines = [INIT, STATUS, REQUEST, FIRST];
        for line in lines {
            assert!(process.lent.write(&format!("{line}\n")).await);
        }
        let taken = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            taken,
            ("d1f03fb2-d625-48e0-9187-825c94e20ac4".to_owned(), true)
        );
        process.adopted().await;
        for expected in lines {
            let line = tokio::time::timeout(Duration::from_secs(10), process.lines.recv())
                .await
                .unwrap();
            assert!(matches!(line, Some(Line::Out(text)) if text == expected));
        }
        process.kill().await;
    }

    #[tokio::test]
    async fn a_turn_is_taken_over_only_on_the_process_that_began_it() {
        let pool = Pool::default();
        let (first, second) = (process("first"), process("second"));
        let (old, new) = (first.serial, second.serial);
        pool.park("chat", first).await;
        // A later reply's process took its place meanwhile.
        pool.park("chat", second).await;
        assert!(pool.take_serving("chat", old).is_none());
        assert!(pool.take_serving("other", new).is_none());
        let mut taken = pool.take_serving("chat", new).unwrap();
        assert_eq!(pool.len(), 0);
        taken.kill().await;
    }
}
