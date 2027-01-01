//! Reserving this computer for a performance measurement (docs/promises/reservations.md; requested
//! 2026-11-24, after chats threw benchmark results away because other chats started Unreal
//! sessions while they measured). Chats work side by side as before; only a measurement takes the
//! computer for itself, and it does so as a reservation rather than by waiting for quiet, which
//! never comes while several chats work.
//!
//! A chat reserves the computer (`pc_reserve`). First in line, it waits for a lull: its window
//! opens at the first moment no other chat runs busy work, a command, an MCP tool call or
//! background work a running reply of its own still waits on, while other chats work on. Work that
//! has kept less than a quarter of a core busy for ten seconds is idle and never keeps the window
//! closed (`machine::IDLE_CORE`, read from each chat job's CPU time, inside WSL by a reading
//! there), so a watcher between its polls or a server waiting for requests does not; the report
//! says whether such work woke while the window was open. Only once that has not come within a set
//! wait (`Settings::lull_minutes`, a few minutes; requested 2026-11-24, since holding everyone at
//! once cost other chats hours) does it hold their new work: from then on they start no more than
//! brings its window no later (`soon`), and once that opens no command other than a light one
//! (`light`). Claude chats' commands are refused before they start by a `PreToolUse` hook
//! (`tools::gate`), which tells them to call `pc_wait`, a tool that returns once theirs may run. The chat that reserved
//! waits for its window with `pc_wait` too. While the window is open the computer is measured
//! (`machine`), and releasing it (`pc_release`, or the end of the reply that reserved it) gives a
//! report: what kept the window closed and for how long, what else ran while it was open, what
//! the computer did, whether the measurement ran beside other heavy work and whose, and how long
//! the other chats waited and because of what. Each report is kept in app data
//! `reservations/history.jsonl`, and so is each turn, each wait for a slot or for room and each merge
//! train as it ends (`kind`: `turn`, `wait`, `train`): what a change of these rules is replayed on
//! before it is written. Reservations take turns, first come first served, and nothing is
//! capped: a reservation, a wait and a queue last as long as their chats need.
//!
//! The same broker keeps the computer usable while many chats work (`ceiling`): so many heavy programs
//! run at once and no more, whatever started them, and the next waits at its birth. It hands out build
//! slots (`builds`): a chat's build waits at its gate while the
//! builds already running leave no room for it, and named reservations (`named`), such as a
//! repository's landing turn, which one chat at a time holds across its calls. It runs merge trains
//! (`train`): the branches chats queue with `pc_land` land together, one repository's at a time,
//! by its own script, under its landing turn. A measurement of GPU work alone (`Scope::Gpu`) holds
//! only what renders: other chats' builds and headless tests run on beside it.
//!
//! Chats coordinate by themselves (`chat_message`): a message reaches a replying chat with its
//! next tool call, or at once while its reply only waits (`tools::Mail`). The chat holding the
//! computer may ask a replying chat to hand over what it holds, such as an editor it still works
//! with: that chat's commands then run again while it finishes, the window waits for it, and once
//! it hands over (`pc_release`) Agent Studio closes the programs it left running (`programs`) and
//! holds its commands like the others'. Programs a chat that no longer replies left running are
//! stopped with `pc_stop`. A process such a program starts while the window is open waits, frozen
//! at birth, until the reservation ends (`hold`).
//!
//! What Agent Studio runs for workflows asks the same gate (`Ticket`, requested 2026-12-03: "Are
//! workflows aware of the reservations? It should"): a workflow's command and a Screen action
//! step's action wait for a measurement, a build slot or room for a run as a chat's commands wait,
//! then count among the work a window waits for and hold their grant until they end. Each goes by
//! an id of its own (`WORKFLOW`, `SCREEN`) where a chat goes by its conversation.
mod asked;
mod awaits;
mod behind;
pub mod builds;
mod ceiling;
pub mod codex_gate;
mod fit;
mod hold;
pub mod jobs;
pub(crate) mod light;
#[cfg(any(windows, test))]
mod lineage;
pub mod machine;
pub mod named;
mod notices;
pub mod peers;
pub mod programs;
mod soon;
pub mod tools;
pub mod train;

pub use asked::{Answer, Letter, Open, Question, ReadBy, Unread, Why};
use awaits::TurnedAway;
pub use behind::Halt;
use behind::{Halted, Stuck};
use ceiling::{Bounds, Ceiling};
use fit::{Room, Short, Use, Usual};
use soon::{LastRead, Lets, Load, Timed, LONG, SOON};

use crate::protocol::activity::ToolActivity;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// The event this computer's window follows reservations with.
pub const EVENT: &str = "studio-pc";
/// How often a reservation looks at the computer while it waits or is open, and builds waiting
/// for a slot look at what runs.
const TICK: Duration = Duration::from_secs(2);
/// How long a window or a turn a sub-agent asked for goes unheard before its chat's own agent hears
/// of it: that sub-agent may be gone, of which Codex says nothing.
const UNHEARD: Duration = Duration::from_secs(60);
/// How long work goes on, or waits for its place, before the windows show it, so that what ends at once never
/// flickers. What waited longer shows as it starts, where its wait stood.
pub const SHOWN_AFTER: Duration = Duration::from_secs(2);
/// How long a build slot a chat was given waits for its build to start.
const GRANT: Duration = Duration::from_secs(120);
/// How long other chats' work in progress must stay idle (`machine::IDLE_CORE`) before a window
/// stops waiting for it.
const IDLE_FOR: Duration = Duration::from_secs(10);
/// A reading of a chat's work older than this no longer tells whether it is idle.
const STALE: Duration = Duration::from_secs(15);
/// How long the holder's `pc_wait` waits, while its reservation holds other chats' new work with
/// its window still closed, before it says what the window waits for, so that its agent waits
/// again or releases (requested 2026-12-05, after two windows that never opened held three and
/// four chats for 41 and 71 minutes while their agent waited in `pc_wait`). Nothing ends by it.
const HOLD_REPORT: Duration = Duration::from_secs(10 * 60);
/// How often an open window reads inside WSL the idle work of WSL chats it opened beside, to
/// notice when that work wakes: a reading costs a launch of a script and a second of sampling
/// there, so an open window reads only the chats it has to, and no more often than this.
const WSL_DURING: Duration = Duration::from_secs(10);
/// The file beside the history that keeps this computer's settings of reservations.
const SETTINGS: &str = "settings.json";
/// How long a turn's holder may run a build, a test run or other work that uses no CPU before it
/// hears that its work may have stalled, and before its turn goes to the next chat in line, when
/// one waits (requested 2026-11-26, after a build hung 94 minutes on a full page file while its
/// chat held a landing turn and four chats waited).
const STALL_WARN: Duration = Duration::from_secs(10 * 60);
const STALL_RELEASE: Duration = Duration::from_secs(20 * 60);
/// How often the computer is read only to watch the turns' holders.
const STALL_READ: Duration = Duration::from_secs(10);
/// How long an agent rests between two checks (Codex's Persistent mode) while other chats wait for
/// what its chat holds before it hears so, which wakes it: its rest can last for hours, and one that
/// looks at its measurement every few seconds rests too.
const REST_HOLDS: Duration = Duration::from_secs(60);
/// How long a turn outlives the reply that took it, for its chat's next reply to take on
/// (requested 2026-11-26: a message the user sent ended a reply waiting on its build, and its
/// chat lost its landing turn and its place, going back to the end of the line).
const TURN_KEEP: Duration = Duration::from_secs(5 * 60);
/// What the jobs Agent Studio runs for workflows go by where a chat goes by its conversation: a
/// workflow's command (a Command step's, a Watch trigger's look) as `workflow:<run or
/// workflow>:<job>`, a Screen action step's action as `screen:<screen>:<job>`. Each job apart,
/// since each holds its own grant.
pub const WORKFLOW: &str = "workflow:";
pub const SCREEN: &str = "screen:";

/// Whether `id` names a job Agent Studio runs for a workflow (`WORKFLOW`, `SCREEN`), rather
/// than a chat.
pub(crate) fn is_job(id: &str) -> bool {
    id.starts_with(WORKFLOW) || id.starts_with(SCREEN)
}

/// When a process began, as `jobs::Birth` has it, in milliseconds since 1970.
pub(crate) fn began_at(began: u64) -> u64 {
    hold::epoch_ms(began)
}

/// This computer's settings of reservations (app data `reservations/settings.json`, never
/// synced), which Settings → Reservations changes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// How long a reservation first in line waits for a lull, a moment when no other chat runs
    /// heavy work, before it holds other chats' new work. Zero holds it at once.
    pub lull_minutes: f64,
    /// How many heavy programs chats run at once (`ceiling`), 0 for any number. None for what suits this
    /// computer, as before anybody chose.
    #[serde(default)]
    pub heavy: Option<u32>,
    /// The memory that stays free for the user, in gigabytes: heavy work starts only while more is free. None
    /// for what suits this computer.
    #[serde(default)]
    pub free_gb: Option<f64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            lull_minutes: 3.0,
            heavy: None,
            free_gb: None,
        }
    }
}
/// What suits this computer where its settings leave it open, for the window to name (`Settings`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suits {
    pub heavy: usize,
    /// None where its memory cannot be read, as on a Mac: then none is kept free.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_gb: Option<u64>,
}
impl Settings {
    fn valid(self) -> Option<Self> {
        let whole = |value: f64| value.is_finite() && value >= 0.0;
        (whole(self.lull_minutes) && self.free_gb.is_none_or(whole)).then_some(self)
    }
    /// What suits this computer.
    pub fn suits() -> Suits {
        let bounds = Bounds::here();
        Suits {
            heavy: bounds.most,
            free_gb: machine::memory().map(|_| bounds.keep >> 30),
        }
    }
    /// How much chats may take of this computer. What a test's settings leave open binds nothing.
    fn bounds(&self) -> Bounds {
        let usual = match cfg!(test) {
            true => Bounds::default(),
            false => Bounds::here(),
        };
        Bounds::of(self, usual)
    }
    fn lull(self) -> Duration {
        Duration::from_secs_f64(self.lull_minutes * 60.0)
    }
}

/// Background work a chat's CLI keeps running (`background_work`), as reservations see it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BackgroundWork {
    pub conversation: String,
    /// The tool activity identity of the call that launched it.
    pub id: String,
    pub label: String,
    /// Whether it goes on until it is stopped, or ends by itself, where its command says
    /// (`builds::lasts`).
    pub lasts: Option<bool>,
    /// A Monitor, which watches something rather than works.
    pub monitor: bool,
    /// The CLI's own id of it, by which it stops it.
    pub task: Option<String>,
    /// How long it has run.
    pub ran: Duration,
}
impl BackgroundWork {
    /// Of `run`, as `conversation`'s watch lists it.
    pub fn of(conversation: &str, run: crate::background_work::Run) -> Self {
        Self {
            conversation: conversation.into(),
            id: run.id,
            label: run.label,
            lasts: run.lasts,
            monitor: run.kind == "monitor",
            task: run.task,
            ran: Duration::from_millis(run.elapsed_ms),
        }
    }
}

pub type Emit = Box<dyn Fn(&Snapshot) + Send + Sync>;
pub type Titles = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
pub type Background = Box<dyn Fn() -> Vec<BackgroundWork> + Send + Sync>;
/// Shows a record in a reply's Work history: the messages it read.
pub type Sink = Arc<dyn Fn(ToolActivity) + Send + Sync>;
/// Whether a chat belongs to a workflow rather than to its user (`Broker::set_aside`).
pub type Aside = Box<dyn Fn(&str) -> bool + Send + Sync>;
/// Releases the CLI a chat keeps between replies, with the background work it runs. Returns
/// whether one was kept.
pub type Release =
    Box<dyn Fn(String) -> futures_util::future::BoxFuture<'static, bool> + Send + Sync>;

/// What keeps a window closed while a chat asked to hand over finishes.
const HANDING_OVER: &str = "handing over";
/// What the key of such an ask begins with, before its chat.
const ASK: &str = "ask:";
/// How an ask to hand over ended.
const HANDED_OVER: &str = "handed over";
const REPLY_ENDED: &str = "reply ended";

/// What this computer's window shows of the reservations.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Counts the states in the order they came to be, so that the window keeps the newest one it
    /// was told, whichever reached it last (`Broker::tell`).
    pub revision: u64,
    pub reservations: Vec<View>,
    /// Named reservations, each name's holder before those waiting for it.
    pub turns: Vec<TurnView>,
    /// Chats whose builds wait for a slot and whose heavy programs wait for a place (`ceiling`), in the
    /// order they go.
    pub slots: Vec<SlotView>,
    /// While heavy programs wait for a place: those that have one, and how many there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heavy: Option<HeavyView>,
    /// Chats waiting in `pc_wait` for a reservation of the computer to end, which their rows in
    /// the sidebar mark (requested 2026-11-26).
    pub waiting: Vec<String>,
    /// The same waits, each with when it began and what its chat asked to run that waits for the
    /// reservation to end, which the waiting chat's card and the Reservations window say
    /// (requested 2026-11-28: "I can't know what they're waiting or who they're waiting").
    pub waits: Vec<WaitView>,
    /// The memory chats' builds and runs hold now (`builds::grant`).
    pub grants: Vec<GrantView>,
    /// The builds and runs under way, earliest first, which the rows of their chats in the sidebar
    /// mark and their running replies' cards say (requested 2026-12-16).
    pub works: Vec<WorkView>,
    /// Repositories' merge trains: the cars waiting and the train running (`train`).
    pub trains: Vec<TrainView>,
    /// While builds or runs wait for room: the builds running now and the memory new work may start on,
    /// which say what they wait for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builds: Option<BuildsView>,
    /// Messages chats sent each other (`chat_message`) that their readers have not read yet,
    /// oldest first: the sidebar shows each travel from its sender's row to its reader's, which
    /// marks it until it is read (requested 2026-12-06).
    pub messages: Vec<MailView>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailView {
    pub id: u64,
    pub from: String,
    pub to: String,
    pub sent_at: u64,
    /// The chat holding the computer asks its reader to hand over what it holds.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hand_over: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitView {
    pub conversation_id: String,
    /// When its wait began.
    pub since: u64,
    /// The command or MCP tool call the reservation refused the chat last, which it runs again
    /// once the reservation ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildsView {
    /// Chats' builds running now, then builds of others their compilers show.
    pub running: Vec<RunningView>,
    /// Free memory less what the work under way may still take, when known (`Room::shown`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeavyView {
    /// How many run at once; 0 for any number.
    pub most: usize,
    /// What has the places: commands by what their agents call them, and what runs beyond those.
    pub running: Vec<RunningView>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningView {
    /// The chat whose build it is; none for a build outside Agent Studio, which `label` names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub label: String,
    /// When it began, where that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// Among the builds: `HeavyView::running` has it as well, by its program or its command.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_heavy: bool,
    /// It waited for its place before it began.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waited: bool,
}
impl From<ceiling::Works> for RunningView {
    fn from(works: ceiling::Works) -> Self {
        Self {
            conversation_id: Some(works.chat),
            label: works.label,
            since: Some(works.since),
            in_heavy: false,
            waited: works.waited,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainView {
    /// The id the repository's trains go by in turns, slots and grants (`train::PREFIX`).
    pub id: String,
    pub repository: String,
    /// When the train running now started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// The cars on the train running first, then those waiting, earliest first.
    pub cars: Vec<CarView>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarView {
    pub id: String,
    pub conversation_id: String,
    pub purpose: String,
    pub branch: String,
    pub sha: String,
    pub queued_at: u64,
    /// It is on the train running now.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub riding: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantView {
    pub conversation_id: String,
    /// `build`, `light` (a build of a few files) or `run` (a game, an editor or a test run).
    pub weight: &'static str,
    pub bytes: u64,
    pub since: u64,
    /// The work that took it: its call's description and command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}
/// A build or a run under way (requested 2026-12-16, after a chat whose wait for a slot had ended
/// showed nothing while its build ran). A grant tells something else: it outlives a short build by
/// up to `builds::RAMP`, and a chat holds one, whatever it runs side by side.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkView {
    /// The chat, the workflow's job or the merge train whose work it is.
    pub conversation_id: String,
    /// `build`, `light` (a build of a few files) or `run` (a game, an editor or a test run).
    pub weight: &'static str,
    /// What a run is (`builds::run_kind`): `tests`, a `game` or an `editor`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<&'static str>,
    /// Its call's description and command.
    pub label: String,
    pub since: u64,
    /// The memory its grant sets aside for it, while it holds one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// How long it waited for its slot, or for room, before it started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waited_ms: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnView {
    pub id: String,
    pub name: String,
    pub landing: bool,
    pub conversation_id: String,
    pub purpose: String,
    pub asked_at: u64,
    /// When this chat's turn came: it holds the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_at: Option<u64>,
    /// Since when the work its holder runs has used no CPU, once that told the holder it may have
    /// stalled (`STALL_WARN`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stalled_at: Option<u64>,
    /// The reply that took it ended: when it ends unless a reply of its chat takes it on
    /// (`TURN_KEEP`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_until: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    /// The place in line: each agent of a chat has its own.
    pub id: String,
    pub conversation_id: String,
    /// The build it asked to run.
    pub label: String,
    /// `build`, `light` (a build of a few files), `run` (a game, an editor or a test run), or `heavy` for
    /// other heavy work, that of a program held at its birth included (`ceiling`).
    pub weight: &'static str,
    pub since: u64,
    /// A slot is free for it, until its build starts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub granted: bool,
    /// Why it waits, as the last look found: `line` (builds before it), `memory` (too little free
    /// beside those that run), `processor` (they usually keep it busy), `ramp` (the last build is still
    /// taking its memory), `compilers` (room for two compilers), `room` (what a run or a build of a few
    /// files needs free) or `slots` (memory cannot be read, and as many run as the cores allow). All heavy
    /// work waits for a place besides: `busy` (as many run as may), `free` (it would leave less memory free
    /// than stays for the user), `turn` (others go before it), or `computer` (another chat measures).
    pub why: &'static str,
    /// The free memory it needs to start, where it waits for memory, or what stays free, where it waits for
    /// that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub need: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub id: String,
    pub conversation_id: String,
    pub purpose: String,
    /// `computer`, or `gpu` for a measurement of GPU work alone, beside which other chats' builds
    /// and headless tests run on.
    pub scope: &'static str,
    /// `queued` behind another; first in line, `lull` while it waits for a moment when no other
    /// chat runs heavy work, `draining` while it holds other chats' new work and theirs finishes,
    /// or `open`.
    pub phase: &'static str,
    pub asked_at: u64,
    /// While it waits for a lull: when it holds other chats' new work if none comes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holds_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    /// What the window still waits for.
    pub waiting_for: Vec<Blocker>,
    /// The chats that wait for this reservation to end.
    pub held: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocker {
    pub conversation_id: String,
    pub label: String,
    /// A chat asked to hand over what it holds, rather than a command.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hand_over: bool,
    /// Since when it keeps the window closed.
    pub since: u64,
}

/// A report on a reservation that ended, for the chat that held it and the history.
#[derive(Clone, Debug)]
pub struct Report {
    pub text: String,
    pub record: Value,
}

pub struct Broker {
    state: Mutex<State>,
    version: watch::Sender<u64>,
    /// The states made so far (`Snapshot::revision`).
    revisions: AtomicU64,
    /// The newest state the window was told, locked while it is told one (`tell`).
    told: Mutex<u64>,
    emit: Emit,
    titles: Titles,
    background: Background,
    history: Option<PathBuf>,
    release: std::sync::OnceLock<Release>,
    /// Tells the app that a question between chats waits for an answer, or a chat is to go on (`asked`).
    asked: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    settings: Mutex<Settings>,
    /// How it reads the computer: `machine::read`, or nothing in tests, which give their own.
    read: Mutex<fn() -> Option<machine::Reading>>,
    /// How it runs a merge train: `train::run`, unless a test gives its own.
    runner: Mutex<Option<train::Runner>>,
    /// The broker itself, for the loop that looks at the computer.
    me: std::sync::Weak<Broker>,
    /// Which chat each process belongs to.
    pub jobs: jobs::Jobs,
    /// The PowerShells chats start, until they got going (powershell.rs).
    pub shells: crate::powershell::Shells,
    /// Which chats are workflows' (`set_aside`).
    aside: std::sync::OnceLock<Aside>,
    /// Held while a chat's replies are told whether they wait for a place (`holds_reply`).
    telling: Mutex<()>,
    /// The chats whose programs changed the line, while they wait to be told of (`told_of_line`).
    line_news: Mutex<Option<Vec<String>>>,
    /// What the window was last told has the places for heavy work.
    shown: Mutex<Vec<RunningView>>,
}

/// What a reservation of the computer holds (requested 2026-11-27, after a measurement of frame
/// times held every other chat's builds and test runs, which never touch the GPU).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everything: other chats' new work waits, light commands apart.
    Computer,
    /// GPU work alone: only other chats' games, editors and browser tests wait or keep the window
    /// closed, and their builds and headless tests run on.
    Gpu,
}
impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::Computer => "computer",
            Scope::Gpu => "gpu",
        }
    }
}

#[derive(Default)]
struct State {
    /// The replies running on this computer, by run id.
    runs: HashMap<String, Run>,
    /// First come first served: the first holds the computer, the rest wait their turn.
    queue: Vec<Reservation>,
    /// Chats waiting in `pc_wait` for the computer to be free, kept until no reservation they
    /// overlap is left to report them.
    waits: Vec<Wait>,
    /// The `pc_wait` calls that run now, each by its chat and the sub-agent that made it. They hear
    /// what comes themselves; an agent that does not wait hears it as a message (`grant_news`).
    listening: Vec<(String, Option<String>)>,
    /// Calls the gate refused, which Claude Code reports as started before it asks the gate:
    /// they never ran, so they count for nothing until they end.
    refused: HashSet<String>,
    /// What the gate turned back from each agent (`Asker::who`), which its `pc_wait` ends for: it
    /// outlives the measurement that refused it, and the slot kept for it that nobody took.
    turned_away: HashMap<(String, Option<String>), Vec<TurnedAway>>,
    /// Messages their chats have not read yet, oldest first.
    messages: Vec<Message>,
    /// What chats asked others that reply (`asked`).
    questions: Vec<asked::Question>,
    /// What replies left of that as they ended, which the app sees to.
    unread: Vec<Arc<Unread>>,
    /// The replies whose own agent read that the computer restarts, or that it does not after all
    /// (`notices`), and of which restart.
    heard: HashMap<(notices::Urgent, String), u64>,
    /// Which restart is on its way, or was last.
    restarts: u64,
    /// Messages chats' Claude sessions sent each other with Claude Code's own SendMessage
    /// (`peers`), oldest first.
    natives: Vec<Native>,
    /// Each chat's Claude session, with the pipe it takes such messages on, by conversation.
    peers: HashMap<String, peers::Peer>,
    /// When such messages were read lately, by Claude Code's id, since their sender's report of
    /// them can come after.
    taken: HashMap<String, Instant>,
    /// The replies that read messages, by run id.
    readers: HashMap<String, Reader>,
    /// What chats stopped before they reserved, for the reservation each makes next.
    prepared: Vec<Stopping>,
    /// Named reservations in the order they were asked for: the first of each name holds it.
    turns: Vec<Turn>,
    /// Builds waiting for a slot and runs waiting for room, first come first served, a place for
    /// each agent (`Asker`).
    slots: Vec<SlotWait>,
    /// The programs of all chats that may be heavy, and those held until there is a place for them.
    ceiling: Ceiling,
    /// How much chats may take of this computer.
    bounds: Bounds,
    /// When the last build started, which the next one beside it gives time to grow.
    last_build: Option<Instant>,
    /// The memory each build or run was granted as it started, held until it ends, so that what
    /// starts beside it leaves it room (`builds::grant`, requested 2026-11-26), oldest first.
    grants: Vec<Grant>,
    /// How many calls of a chat's own agent the gate holds (`Broker::holds_call`), where any.
    calls_held: HashMap<String, usize>,
    /// What replies left running in the background as they ended, which the window shows until
    /// their chats' CLIs no longer list it (`works`).
    left: Vec<Left>,
    /// When the computer was last read to watch the turns' holders (`STALL_READ`).
    stall_read_at: Option<Instant>,
    /// When each chat last released the computer, and in which reply.
    released: HashMap<String, (String, Instant)>,
    /// What readings found of each chat's work, which a window does not wait for while idle.
    idle: HashMap<String, Idle>,
    /// When each call of the last `IDLE_FOR` began: too lately for a reading to call it idle.
    began: HashMap<String, Instant>,
    /// The last reading of the computer, with the chats' jobs then, from which the next measures
    /// each chat's work (`machine::work`).
    last: Option<(machine::Reading, jobs::Members)>,
    /// The chats whose CLIs run inside a WSL distribution, whose work a reading there tells.
    in_wsl: HashSet<String>,
    /// The workflows' jobs that will run inside one, while they ask the gate (`Ticket::inside_wsl`).
    jobs_in_wsl: HashSet<String>,
    /// A reading inside WSL is under way (`programs::wsl_work`), and when the last began.
    reading_wsl: bool,
    read_wsl_at: Option<Instant>,
    /// What readings of this computer found of WSL's virtual machine (`machine::wsl_cores`): no
    /// WSL chat's work there does more, so it judges that work when no reading inside WSL can.
    wsl_machine: Option<Streak>,
    /// The WSL distributions whose last reading inside them got no answer, since when.
    silent: HashMap<String, Instant>,
    /// `HOLD_REPORT`, unless a test waits less.
    hold_report: Option<Duration>,
    /// The memory each kind of run (`builds::signature`) and of build in a repository
    /// (`build_kind`) took at its most, its last `builds::PEAKS_KEPT` times, kept beside the
    /// history (`PEAKS`).
    peaks: HashMap<String, Vec<u64>>,
    /// What each kind of build held on average while it ran, and the thousandths of a processor thread
    /// it wanted, as often (`fit::MEANS`, `fit::WANTED`).
    means: HashMap<String, Vec<u64>>,
    threads: HashMap<String, Vec<u64>>,
    /// How long each kind of build and run took the last times, in milliseconds (`soon::kind`), kept
    /// beside the history (`soon::TIMES`).
    times: HashMap<String, Vec<u64>>,
    /// Each repository's merge train, by the id its trains go by (`train::PREFIX`).
    lines: HashMap<String, train::Line>,
    /// What the last trains landed, newest last, for chats to hear what moved a main branch.
    landings: Vec<train::Landing>,
    /// Records for the history that the next `flush` writes: waits for a slot that ended.
    pending: Vec<Value>,
    /// While builds or runs wait for room: what the last look found builds running, for the
    /// window (`note_builds`).
    building: Option<BuildsView>,
    next: u64,
    /// The app quits: no program is held any more.
    quits: bool,
    ticking: bool,
    /// Since when the agent of each reply rests (`REST_HOLDS`), by run id.
    resting: HashMap<String, Instant>,
    /// The turns and reservations whose resting holder heard that other chats wait.
    woken: HashSet<String>,
}
/// What readings found of a chat's work: on this computer (`machine::work`), and inside WSL for a
/// chat whose CLI runs there (`programs::wsl_work`), whose processes this computer sees only as
/// WSL's virtual machine.
#[derive(Default)]
struct Idle {
    here: Option<Streak>,
    wsl: Option<Streak>,
}
#[derive(Clone, Copy, Debug)]
struct Streak {
    /// Since when its readings found it idle; None while the last found it busy.
    since: Option<Instant>,
    /// When it was last read, and since when that reading tells.
    read: Instant,
    from: Instant,
    /// When a reading last found it busy.
    busy: Option<Instant>,
}
impl Streak {
    /// After `previous`, a reading of the time between `from` and `now` that found the work busy or
    /// idle. A reading too old to tell starts afresh.
    fn heard(previous: Option<Streak>, busy: bool, from: Instant, now: Instant) -> Streak {
        let previous = previous.filter(|s| now.saturating_duration_since(s.read) <= STALE);
        Streak {
            since: (!busy).then(|| previous.and_then(|s| s.since).unwrap_or(from)),
            read: now,
            from,
            busy: if busy {
                Some(now)
            } else {
                previous.and_then(|s| s.busy)
            },
        }
    }
    /// Idle for `IDLE_FOR`, by a reading recent enough to tell.
    fn idle(&self, now: Instant) -> bool {
        self.fresh(now)
            && self
                .since
                .is_some_and(|since| now.saturating_duration_since(since) >= IDLE_FOR)
    }
    /// Read recently enough to tell anything.
    fn fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.read) <= STALE
    }
}
/// A chat's turn at a named reservation (`named`).
struct Turn {
    id: String,
    key: String,
    name: String,
    landing: bool,
    conversation: String,
    /// The sub-agent that asked for it; none for the chat's own agent.
    agent: Option<String>,
    run_id: String,
    purpose: String,
    asked: Instant,
    asked_at: u64,
    granted: Option<Instant>,
    granted_at: Option<u64>,
    /// The reply that took it ended: since when it waits for its chat's next reply (`TURN_KEEP`).
    orphaned: Option<Instant>,
    /// Since when the work its holder runs has used no CPU (`watch_turns`), and whether the holder
    /// heard it may have stalled.
    quiet_since: Option<Instant>,
    warned: bool,
    /// The agent that asked for it heard that it came (`grant_news`), or its chat's own agent did,
    /// whose wait may hear it first (`awaits`).
    told: bool,
    own_heard: bool,
}
/// Whether `conversation` holds a landing turn now, so that Git's landing steps it runs are light
/// (`light::is_landing_light`): a held turn holds up every chat waiting to land.
fn landing_in(turns: &[Turn], conversation: &str) -> bool {
    turns
        .iter()
        .any(|t| t.landing && t.granted.is_some() && t.conversation == conversation)
}
/// The chat whose CLI takes other sessions' messages on `socket` (`peers`).
fn chat_of_socket(state: &State, socket: &str) -> Option<String> {
    state
        .peers
        .iter()
        .find(|(_, peer)| peer.socket.as_deref() == Some(socket))
        .map(|(conversation, _)| conversation.clone())
}
/// The chat a SendMessage call's session is, with the pipe its message went to.
fn peer_chat(state: &State, target: &peers::Target) -> Option<(String, Option<String>)> {
    match target {
        peers::Target::Socket(socket) => {
            chat_of_socket(state, socket).map(|chat| (chat, Some(socket.clone())))
        }
        peers::Target::Session(session) => state
            .peers
            .iter()
            .find(|(_, peer)| peer.session == *session)
            .map(|(conversation, peer)| (conversation.clone(), peer.socket.clone())),
    }
}
/// What a chat refused a Git landing step hears, when it holds no landing turn.
const LANDING_STEPS: &str = " Git's landing steps (add, commit, fetch, merge, pull and push) run even then for a chat that holds its repository's landing turn: once your pipeline has passed and you land, take it with pc_reserve and landing: true, then run them.";
/// Who asks this computer for something: a chat's own agent, or one of its sub-agents by the id its
/// CLI gives that one. Each waits in line for its own work (requested 2026-12-24: a chat's
/// sub-agents shared one place, so a slot that came told them all, and one took it while the others
/// were refused again and went to the end of the line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asker<'a> {
    pub chat: &'a str,
    pub agent: Option<&'a str>,
}
impl Asker<'_> {
    /// Who it is, to keep.
    fn who(&self) -> (String, Option<String>) {
        (self.chat.into(), self.agent.map(String::from))
    }
}
impl<'a> From<&'a str> for Asker<'a> {
    /// The chat's own agent.
    fn from(chat: &'a str) -> Self {
        Self { chat, agent: None }
    }
}

impl<'a> From<&'a String> for Asker<'a> {
    fn from(chat: &'a String) -> Self {
        Self::from(chat.as_str())
    }
}

/// A command an agent wants to start, as its CLI's gate asks (`Broker::start`).
pub struct Start<'a> {
    pub asker: Asker<'a>,
    pub command: &'a str,
    /// Where it runs, as its CLI reports it, then its chat's folder: a build is sized by what builds
    /// of its kind took in the repository of the first this computer reads (`build_kind`).
    pub folders: &'a [&'a Path],
    /// The tool activity identity of the call asking, which never ran when it must wait.
    pub call: Option<&'a str>,
    /// The name the asking agent calls `pc_wait` by.
    pub wait: &'a str,
    /// Its agent waits for it to end, rather than leaving it in the background or watching with it.
    pub awaited: bool,
}
/// A build or a run an agent asks to start, as `Broker::start` reads its command.
struct Weighed {
    weight: builds::Weight,
    /// The programs it starts, where it says so (`ceiling::starts`).
    names: Option<Vec<String>>,
    /// Its chat runs on Windows and this goes into WSL, where no reading of its chat's tells what it does.
    in_wsl: bool,
    renders: bool,
    load: Load,
    /// A build's kind by the memory it takes (`build_kind`).
    kind: Option<String>,
    /// Its kind by how long it takes (`soon::kind`).
    pace: Option<String>,
}
/// Why the gate keeps a command from starting.
#[derive(Debug)]
pub struct Refusal {
    /// What its agent hears.
    pub reason: String,
    /// Its place in line, when all it waits for is a build slot or room to run in.
    pub place: Option<u64>,
}

/// A measurement holds the work the gate looked for room for (`Broker::slot`).
struct HeldNow;

/// A call the gate turned back, by its tool activity identity, with the reply that reported it and
/// how: it never ran, and counts for nothing. One the gate held rather than refused begins as it was
/// reported, once there is room for its work (`Broker::begins`).
struct HeldCall {
    id: String,
    reported: Option<(String, Call)>,
}
/// An agent whose build waits for a slot (`builds`), or whose run waits for room.
struct SlotWait {
    /// Its place in line, by which the gate and the window tell it from others of its chat.
    id: u64,
    conversation: String,
    /// The sub-agent whose work it is; none for the chat's own agent.
    agent: Option<String>,
    /// The call that asked last, and what it wants to run.
    held: Option<HeldCall>,
    command: String,
    /// The gate still holds that call, whose place this is then: another at once has one of its own.
    at_gate: bool,
    label: String,
    weight: builds::Weight,
    /// It draws on the GPU (`builds::renders`), so a measurement of GPU work alone holds it too.
    renders: bool,
    /// Whether it usually ends soon, so that it takes its slot while older work keeps a
    /// measurement's window closed.
    load: Load,
    since: Instant,
    since_at: u64,
    /// When a slot was kept for it, with the memory it is granted when it starts, and whether at its user's
    /// word, however little is free (`Broker::run_now`).
    granted: Option<Instant>,
    bytes: u64,
    by_user: bool,
    /// What must be free for it: what a run of its kind needs (`builds::run_need`), what a build of a
    /// measured kind may take (`Usual::need`), `builds::BESIDE_FREE` or `builds::LIGHT_FREE`.
    need: u64,
    /// Its kind, and what builds of that kind usually take once any was measured (`Broker::usual`): such
    /// a build is granted that and waits neither for the last build to grow nor for room for two
    /// compilers.
    signature: Option<String>,
    usual: Option<Usual>,
    /// Why it waited at the last look, for the window and the history (`SlotView::why`).
    why: &'static str,
    /// Its chat heard that a slot, or room, was kept for it (`grant_news`).
    told: bool,
}
impl SlotWait {
    fn of(&self, asker: Asker) -> bool {
        self.conversation == asker.chat && self.agent.as_deref() == asker.agent
    }
    /// Whether it is where `asker` waits with work of `weight`: its builds wait in one place, and its
    /// runs, which take no slot, in another.
    fn is_for(&self, asker: Asker, weight: builds::Weight) -> bool {
        self.of(asker) && self.weight == weight
    }
    /// What its agent hears once a slot, room or a place is kept for it, which came `after` a while and stays for
    /// `left`.
    fn came(&self, after: &str, left: &str) -> String {
        match self.weight {
            builds::Weight::Run => format!("Room for your game or test run is free{after}: run it now. The room waits {left} for it."),
            builds::Weight::Heavy => format!("There is a place for {}{after}: run it now. The place waits {left} for it.", self.which()),
            _ => format!("A build slot is free for you{after}: run your build now. The slot waits {left} for it."),
        }
    }
    /// Its command, as its agent tells it from others it waits with: what is kept for one the others can't take.
    fn which(&self) -> String {
        let heavy = ceiling::weighs(&self.command).map(|part| format!("`{part}`"));
        format!("your command ({})", heavy.unwrap_or(self.label.clone()))
    }
    /// Memory is kept for it, as `Grant::sized`.
    fn keeps_memory(&self) -> bool {
        self.granted.is_some() && self.weight != builds::Weight::Heavy
    }
    /// What its work is taken to use once it starts on the slot kept for it.
    fn takes(&self) -> Usual {
        Usual::granted(self.weight, self.bytes, self.usual)
    }
    /// How long it waited: until a slot was kept for it, or until `now`.
    fn waited(&self, now: Instant) -> Duration {
        self.granted
            .unwrap_or(now)
            .saturating_duration_since(self.since)
    }
}
/// Memory an agent's build or run was granted (`builds::grant`), held until that work ends: its
/// call ended (or never started), the chat's compilers stopped and `builds::RAMP` passed.
struct Grant {
    id: u64,
    conversation: String,
    /// The sub-agent whose work it is; none for the chat's own agent.
    agent: Option<String>,
    /// No other work of its chat held memory beside it, so what the chat's processes used was its
    /// own (`keep_peak`).
    alone: bool,
    /// The process its command runs as, which its first heavy program told (`ceiling::runs_its_command`):
    /// what runs under it runs in the place it took. The programs it starts, where it says so.
    top: Option<(u32, u64)>,
    names: Option<Vec<String>>,
    /// Its command as its agent wrote it; empty for a merge train's. `sure` once the line of that process
    /// said that it runs this, and not the name of a program alone.
    command: String,
    sure: bool,
    /// It went into WSL from a chat on Windows (`Weighed::in_wsl`).
    in_wsl: bool,
    weight: builds::Weight,
    bytes: u64,
    /// What its work usually uses, which new work leaves free beside it (`Room`), and what this one was
    /// read to use.
    usual: Usual,
    used: Use,
    at: Instant,
    at_ms: u64,
    /// How long its work waited for its slot, or for room, before it started, and how long it stood in line
    /// until its agent came for that.
    waited: Duration,
    stood: Duration,
    /// The call that asked for it, which may be reported as running only later.
    asked: Option<String>,
    /// The call that took it, once it reported running.
    call: Option<String>,
    /// That call ended, or the reply that asked for it did; a background build goes on, and so
    /// does its grant while its compilers run.
    ended: bool,
    /// A merge train's: held until its build has compiled, however long it takes to start.
    train: bool,
    /// Its chat's compilers ran since it was granted.
    compiled: bool,
    /// A run's kind (`builds::signature`) or a build's in its repository (`build_kind`), and the
    /// most its chat's processes used since it began beyond what they used as it began (`base`),
    /// which its kind's peaks keep when it ends. That base is not its work's: `available` counts
    /// what its chat's processes use beyond it as taken.
    signature: Option<String>,
    base: Option<u64>,
    peak: u64,
    /// Its work's kind by how long it takes, which keeps its time as its call ends (`soon::kind`).
    pace: Option<String>,
    /// The work that took it, for the window: its command, then its call's label once reported.
    label: Option<String>,
}
/// The calls replies left running in the background as they ended (`Left`).
fn left_running(state: &State) -> HashSet<String> {
    state.left.iter().map(|left| left.id.clone()).collect()
}
/// What work is granted as it starts (`Broker::hold_grant`).
struct Granting {
    weight: builds::Weight,
    names: Option<Vec<String>>,
    in_wsl: bool,
    bytes: u64,
    usual: Usual,
    waited: Duration,
    stood: Duration,
    signature: Option<String>,
    pace: Option<String>,
    base: Option<u64>,
}
/// The grant the call `call` of `chat` took: the one it asked for, else one whose call nothing
/// names.
fn grant_of_call<'a>(grants: &'a mut [Grant], chat: &str, call: &str) -> Option<&'a mut Grant> {
    let mut of_chat = grants.iter_mut().filter(|g| g.conversation == chat);
    let mut unnamed = None;
    of_chat
        .find_map(|grant| {
            if [&grant.call, &grant.asked]
                .iter()
                .any(|id| id.as_deref() == Some(call))
            {
                return Some(grant);
            }
            if grant.call.is_none() && grant.asked.is_none() && !grant.ended {
                unnamed.get_or_insert(grant);
            }
            None
        })
        .or(unnamed)
}
impl Grant {
    /// Whether the call that took it is one of `calls`.
    fn is_of(&self, calls: &HashSet<String>) -> bool {
        self.call.as_ref().is_some_and(|call| calls.contains(call))
    }
    fn of(&self, asker: Asker) -> bool {
        self.conversation == asker.chat && self.agent.as_deref() == asker.agent
    }
    /// How long its work waited before it started, for the window: a second or more.
    fn waited_ms(&self) -> Option<u64> {
        (self.waited >= Duration::from_secs(1)).then(|| ms(self.waited))
    }
    /// It was granted memory: what asked for a place alone holds none.
    fn sized(&self) -> bool {
        self.weight != builds::Weight::Heavy
    }
}
/// A build running on the computer now.
struct Running {
    conversation: Option<String>,
    label: String,
    /// It is part of what has a place among the heavy work (`ceiling::known`).
    known: bool,
}
/// A message to a chat, from another chat or from Agent Studio.
#[derive(Clone)]
struct Message {
    from: Option<String>,
    to: String,
    /// The sub-agent of that chat it is for: what came for that one's own work. None for the chat's
    /// own agent, which reads everything else.
    agent: Option<String>,
    text: String,
    /// The chat holding the computer asks the reader to hand over what it holds.
    hand_over: bool,
    /// Where what its reader answers goes, where the chat that sent it said so.
    answer_goes: Option<Answer>,
    /// What the app sees to where its reader's reply ends before it read it.
    keeps: Option<Arc<Unread>>,
    /// A chat's message: its number and when it was sent, for the window (`MailView`).
    sent: Option<Sent>,
    /// The reservation whose window waits for nothing but background work, which it tells of
    /// (`behind`) for as long as that is so.
    about: Option<String>,
    /// The chat's sub-agents that read it as they waited (`reaches`), and left it to the chat's own.
    read_by: Vec<String>,
    /// It says what became of a branch of its chat on a merge train, which outlives the reply it came
    /// for, and its chat's own agent heard of it already, though it is for another.
    branch: bool,
    own_heard: bool,
    /// Every agent of the chat reads it, each once, and a Codex chat's at once (`notices`): it stays
    /// until the reply ends, and `own_heard` says that the chat's own read it.
    urgent: Option<notices::Urgent>,
    /// The sub-agents such a message is for, where not every one is to read it.
    among: Option<Vec<String>>,
    /// What its reply shows of it, where that is less than its agent reads.
    says: Option<String>,
    /// Its reply shows it.
    shown: bool,
    /// When it came.
    came: Instant,
}
/// What an agent read, as text, with the messages it was as they waited: its CLI may yet refuse it.
pub(crate) struct Taken {
    pub text: String,
    messages: Vec<Message>,
    /// What its chat's own agent hears of a restart with it (`Broker::heard`), and of which.
    heard: HashSet<notices::Urgent>,
    restart: u64,
    at: Instant,
}
impl Message {
    /// What Agent Studio tells the own agent of the chat `to`.
    fn notice(to: &str, text: String) -> Self {
        Self {
            from: None,
            to: to.into(),
            agent: None,
            text,
            hand_over: false,
            answer_goes: None,
            keeps: None,
            sent: None,
            about: None,
            read_by: vec![],
            branch: false,
            own_heard: false,
            urgent: None,
            among: None,
            says: None,
            shown: false,
            came: Instant::now(),
        }
    }
    /// Whether `asker` reads it: what came for that agent. One that `waits` in `pc_wait` for a chat
    /// whose own agent may only read once it is done reads what other chats write to that chat too,
    /// once and leaving it there, but of what Agent Studio tells the chat's own agent only what every
    /// agent of it is to know (`notices`), waiting or not. That one reads what became of a branch whose
    /// agent left it unread for a while (`UNHEARD`).
    fn reaches(&self, asker: Asker, waits: bool) -> bool {
        self.to == asker.chat
            && match (self.agent.as_deref(), asker.agent) {
                (None, Some(agent)) => {
                    let of_chats = self.from.is_some() || self.about.is_some();
                    let is_one = |own: &Vec<String>| own.iter().any(|own| own == agent);
                    let told = self.urgent.is_some() && self.among.as_ref().is_none_or(is_one);
                    (told || (waits && of_chats)) && !is_one(&self.read_by)
                }
                (Some(_), None) => self.branch && !self.own_heard && self.came.elapsed() >= UNHEARD,
                (None, None) => !(self.urgent.is_some() && self.own_heard),
                (its, asks) => its == asks,
            }
    }
}
#[derive(Clone, Copy)]
struct Sent {
    id: u64,
    at: u64,
}
/// A message one chat's Claude session sent another chat's with Claude Code's own SendMessage
/// (`peers`), which that session reads by itself. The window shows it as it shows a chat's
/// message, until a moment after its reader took it (`READ_SHOWN`).
struct Native {
    /// Claude Code's id of the message.
    id: String,
    from: String,
    to: String,
    /// The pipe it went to: its reader's CLI then.
    socket: Option<String>,
    sent: Sent,
    /// When its reader's CLI took it.
    read: Option<Instant>,
    /// Since when its reader has had no reply running here that could still read it
    /// (`UNREAD_KEPT`).
    idle: Option<Instant>,
}
/// How long a message a chat's Claude session sent another stays in the window after its reader
/// took it, which an idle reader does at once: long enough for the sidebar to show it travel to
/// its reader's row and land there (`src/lib/sidebar-motion.ts`, at most 820 ms on the way).
const READ_SHOWN: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_millis(1800)
};
/// How long such a message stays unread in the window while its reader does not reply. An idle CLI
/// takes a message at once and begins a turn with it, so one it has not taken by then was turned
/// away without a word this app knows (`peers::turned_away`), and its agent never reads it. The CLI
/// replays it only once its model begins to answer, which can take a while.
const UNREAD_KEPT: Duration = if cfg!(test) {
    Duration::from_millis(300)
} else {
    Duration::from_secs(60)
};
/// How long the id of such a message read is kept, for its sender's report that may follow.
const TAKEN_KEPT: Duration = Duration::from_secs(120);
/// A reply that reads messages: where it shows them, and for Codex the thread of its own agent,
/// whose commands alone take them.
struct Reader {
    conversation: String,
    sink: Option<Sink>,
    thread: Option<String>,
    /// Where it hears what its own agent waits for at the gate (`Broker::on_hold`).
    held: Option<tools::Held>,
    /// How its CLI stops what the chat runs in the background (`Broker::halt`).
    halt: Option<Halt>,
}
/// A chat asked to hand over what it holds before a window opens.
struct Ask {
    conversation: String,
    asked: Instant,
    read: Option<Instant>,
    /// The chat's sub-agents that heard of it as they waited (`awaits`).
    heard: Vec<String>,
    /// When and how it ended.
    ended: Option<(Instant, &'static str)>,
    /// What it left running is being closed.
    closing: bool,
    closed: Vec<programs::Stopped>,
    /// What it ran in the background, which its CLI was asked to stop.
    halted: Vec<Halted>,
}
/// Programs a chat stopped while a reservation held the computer.
struct Stopping {
    by: String,
    conversation: String,
    outcomes: Vec<programs::Stopped>,
    /// Its background work stopped with its CLI.
    background: bool,
}
struct Run {
    conversation: String,
    /// The commands it runs, by tool activity identity.
    calls: HashMap<String, Call>,
    /// The replies whose process and work it took over.
    before: Vec<String>,
    /// When it took up a turn that its chat's CLI had begun by itself, whose first commands may be older.
    took_up: Option<Instant>,
}
impl Run {
    /// A run of `conversation` that runs nothing yet.
    fn of(conversation: &str) -> Self {
        Self {
            conversation: conversation.into(),
            calls: HashMap::new(),
            before: vec![],
            took_up: None,
        }
    }
}
/// What a chat asks to start while another may hold the computer.
#[derive(Clone, Copy)]
enum Asked {
    Command,
    /// A call of an MCP server's tool.
    Tool,
}
struct Call {
    label: String,
    /// The command it runs, as its agent wrote it; empty for a tool of a server's. `silent` where the line of
    /// its shell does not say it: Claude Code hands PowerShell a command another way.
    command: String,
    silent: bool,
    light: bool,
    /// It draws on the GPU (`builds::renders`), so a measurement of GPU work alone waits for it.
    renders: bool,
    /// What it asks of the computer (`builds::weight`): a build takes a build slot while it runs,
    /// and any weighed call holds its chat's grant.
    weight: Option<builds::Weight>,
    /// What a run is (`builds::run_kind`).
    run: Option<&'static str>,
    /// It goes on in the background, its call returned. Codex tells so of none while its reply runs:
    /// it does once the agent that called it went on (`Broker::codex_stepped`), which ended the
    /// request that asked for it first (`stepped`).
    background: bool,
    stepped: bool,
    /// A Monitor, which watches something rather than works.
    monitor: bool,
    /// Whether it goes on until it is stopped, or ends by itself, where its command says
    /// (`builds::lasts`).
    lasts: Option<bool>,
    /// When it was first reported as the build or the run it is.
    since: u64,
    /// When it began: as it was first reported, or as the gate let it start.
    begun: Instant,
    /// How long it usually takes at most, as the gate read it (`Load`); `SOON` until then.
    takes: Duration,
    /// The gate let it start, and its CLI has not reported it yet (`soon::count`).
    unreported: bool,
    /// Claude Code's sub-agent that runs it (`ToolActivity::claude_agent`), or the one that asked the gate for
    /// it, until its CLI reports it.
    agent: Option<String>,
    /// The lengths of the command and description it was read from: Claude streams a call's
    /// input, so its first report may name neither.
    read: (usize, usize),
}
/// A build or a run a reply left running in the background as it ended (`Broker::leave`): its
/// call, by tool activity identity, which its chat's CLI lists as background work until it ends.
struct Left {
    id: String,
    conversation: String,
    call: Call,
}
struct Wait {
    id: u64,
    conversation: String,
    from: Instant,
    until: Option<Instant>,
}
struct Reservation {
    id: String,
    conversation: String,
    /// The sub-agent that reserved, which measures; none for the chat's own agent.
    agent: Option<String>,
    run_id: String,
    purpose: String,
    scope: Scope,
    minutes: Option<f64>,
    asked: Instant,
    asked_at: u64,
    /// When it came first in line.
    first: Option<Instant>,
    /// When it began to hold other chats' new work: its lull wait ran out, or its window opened.
    holding: Option<Instant>,
    /// What of that work it lets start all the same, by what keeps its window closed.
    lets: Lets,
    /// In which round each of other chats' work began, by its key: 0 for what ran until it began to hold
    /// them, 1 for what was let in beside that, 2 for what was let in beside that alone, and so on.
    rounds: HashMap<String, u32>,
    /// The round of what is let in now.
    round: u32,
    /// How long what has run longest of what keeps the window closed has run, but for servers.
    age: Option<Duration>,
    /// What readings tell of each thing other chats run, by its key.
    seen: HashMap<String, soon::Seen>,
    /// When something of each chat was last seen that has ended since, and a light command that had just begun.
    ended: HashMap<String, Instant>,
    looked: HashMap<String, Instant>,
    /// Its window opened once, and closed again for a chat it asked to hand over.
    had_opened: bool,
    opened: Option<Instant>,
    opened_at: Option<u64>,
    /// The opening of its window the agent that reserved heard of (`grant_news`), and its chat's own
    /// agent, where that is another.
    told: Option<Instant>,
    own_heard: Option<Instant>,
    /// What kept the window closed, and for how long.
    blockers: Vec<Span>,
    /// Other chats' work that ran while the window was open.
    others: Vec<Span>,
    /// Commands of other chats refused while it held the computer.
    refused: u32,
    /// Those commands' calls, which its report leaves out of what ran.
    refused_calls: HashSet<String>,
    /// What each chat it refused asked to run last, which the window shows beside its wait.
    wanted: HashMap<String, String>,
    /// Chats it asked to hand over what they hold.
    asks: Vec<Ask>,
    /// Programs chats stopped while it held the computer.
    stopped: Vec<Stopping>,
    /// Processes other chats' programs started while its window was open, held until it ends.
    frozen: Vec<Frozen>,
    measure: machine::Window,
    /// How long its window has waited for nothing but work that goes on until it is stopped.
    stuck: Stuck,
}
/// A process another chat's program started while a window was open (`hold`).
struct Frozen {
    conversation: String,
    name: String,
    /// Suspended until the reservation ends, or until its program is stopped.
    held: Option<hold::Held>,
    /// What it is to the ceiling, where that follows it.
    program: Option<ceiling::Program>,
}
#[derive(Clone, Debug)]
struct Span {
    key: String,
    conversation: String,
    label: String,
    /// Background work its CLI keeps, rather than a call a reply runs.
    background: bool,
    /// Its chat's work was idle as it began: work the window opened beside.
    idle: bool,
    /// A reading found its chat's work busy after it began idle.
    woke: bool,
    from: Instant,
    until: Option<Instant>,
    /// It kept the window closed as older work (`Reservation::is_older`).
    older: bool,
    /// It was let in beside that as it began (`Reservation::let_in`).
    let_in: bool,
}
/// Work another chat runs now.
#[derive(Clone)]
struct Item {
    key: String,
    conversation: String,
    label: String,
    light: bool,
    /// It draws on the GPU (`builds::renders`).
    renders: bool,
    /// Its reply still runs, so it is work in progress rather than something left running.
    in_progress: bool,
    /// It goes on in the background: the call of a running reply returned, or its CLI keeps it
    /// (`kept`).
    background: bool,
    /// Background work its CLI keeps, which no call of a running reply stands for.
    kept: bool,
    /// Its chat handed it over, and it did not stop (`Reservation::lets_go`).
    let_go: bool,
    /// Whether it goes on until it is stopped, or ends by itself, where that is known.
    lasts: Option<bool>,
    /// Its chat's work has stayed idle (`Idle`), so a window does not wait for it, unless it may go on
    /// all the same (`Call::may_go_on`).
    idle: bool,
    /// The last reading found its chat's work idle, for however short a time.
    quiet: bool,
    /// How long it has run, as far as that is known, and how long it usually takes at most
    /// (`Call::takes`).
    ran: Duration,
    takes: Duration,
}

impl Broker {
    pub fn new(
        emit: Emit,
        titles: Titles,
        background: Background,
        history: Option<PathBuf>,
    ) -> Arc<Self> {
        // Processes a run that ended without resuming them held wait no longer, and the grants
        // it wrote hold nothing now.
        if let Some(history) = &history {
            hold::resume_saved(&history.with_file_name(FROZEN));
            let _ = std::fs::remove_dir_all(history.with_file_name(GRANTS));
        }
        let settings = history
            .as_ref()
            .and_then(|history| std::fs::read(history.with_file_name(SETTINGS)).ok())
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .and_then(Settings::valid)
            .unwrap_or_default();
        let kinds = |file: &str| {
            history
                .as_ref()
                .and_then(|history| std::fs::read(history.with_file_name(file)).ok())
                .and_then(|bytes| serde_json::from_slice::<HashMap<String, Vec<u64>>>(&bytes).ok())
                .unwrap_or_default()
        };
        let (peaks, times) = (kinds(PEAKS), kinds(soon::TIMES));
        let (means, threads) = (kinds(fit::MEANS), kinds(fit::WANTED));
        let broker = Arc::new_cyclic(|me| Self {
            state: Mutex::new(State {
                bounds: settings.bounds(),
                peaks,
                means,
                threads,
                times,
                ..State::default()
            }),
            version: watch::channel(0).0,
            revisions: AtomicU64::new(0),
            told: Mutex::new(0),
            emit,
            titles,
            background,
            history,
            release: std::sync::OnceLock::new(),
            asked: std::sync::OnceLock::new(),
            settings: Mutex::new(settings),
            read: Mutex::new(if cfg!(test) { || None } else { machine::read }),
            runner: Mutex::new(None),
            me: me.clone(),
            jobs: jobs::Jobs::default(),
            aside: std::sync::OnceLock::new(),
            telling: Mutex::new(()),
            line_news: Mutex::new(None),
            shown: Mutex::new(vec![]),
            shells: crate::powershell::Shells::default(),
        });
        broker.follows_programs();
        broker
    }

    /// Hears of every process that begins and ends in a chat's job. What hears of them waits for nobody, so
    /// that a program that may have to wait is held the moment it began, whoever is at the state just then, and
    /// another decides what becomes of it, a tenth of a millisecond later as a rule.
    fn follows_programs(self: &Arc<Self>) {
        let (tell, told) = std::sync::mpsc::channel();
        let weak = Arc::downgrade(self);
        let decides = move || {
            jobs::goes_ahead();
            for (news, followed) in told {
                let Some(broker) = weak.upgrade() else {
                    return;
                };
                match news {
                    jobs::News::Began(birth) => broker.born(birth, followed),
                    jobs::News::Ended(pid) => broker.gone(pid),
                }
            }
        };
        let decides = std::thread::Builder::new()
            .name("chat-job-news".into())
            .spawn(decides);
        if decides.is_err() {
            return;
        }
        self.jobs.watch(move |news| {
            let followed = match &news {
                jobs::News::Began(birth) => ceiling::Program::of(birth, Instant::now()),
                jobs::News::Ended(_) => None,
            };
            let followed = followed.map(|program| {
                let held = hold::suspend(program.pid, program.began, program.file.clone());
                (program, held)
            });
            let _ = tell.send((news, followed));
        });
    }

    /// A process began in a chat's job: it waits for another chat's window to close, or, as heavy work,
    /// for a place (`ceiling`), or else runs on.
    fn born(&self, birth: jobs::Birth, followed: Option<(ceiling::Program, Option<hold::Held>)>) {
        self.shells.born(&birth, |chat| self.run_of(chat));
        if self.waits_for_window(&birth) {
            return;
        }
        if let Some((program, held)) = followed {
            self.weighs(program, held);
        }
    }

    /// While another chat's window is open a process that begins in a chat's job waits, frozen,
    /// until that reservation ends (`hold`), unless it is plumbing or its chat's CLI's own:
    /// anything a replying chat's CLI started, which its gate looks after, or what the CLI of a
    /// chat that no longer replies started itself since the window opened, such as an MCP server
    /// it connects again. What a program or background work begun before then starts waits. A
    /// chat asked to hand over works on.
    fn waits_for_window(&self, birth: &jobs::Birth) -> bool {
        let conversation = birth.conversation.clone();
        let (replying, opened_at) = {
            let state = self.lock();
            let Some(first) = state.queue.first().filter(|_| !state.quits) else {
                return false;
            };
            // A measurement of GPU work alone lets what does not render run, and what starts
            // inside a program cannot be told apart.
            if first.opened.is_none()
                || first.scope == Scope::Gpu
                || first.conversation == conversation
                || first
                    .asks
                    .iter()
                    .any(|a| a.conversation == conversation && a.ended.is_none())
            {
                return false;
            }
            (
                state.runs.values().any(|r| r.conversation == conversation),
                first.opened_at.unwrap_or_default(),
            )
        };
        let own = if replying {
            birth.in_progress
        } else {
            // The process the CLI started on the way to this one, or this one.
            birth
                .since
                .is_some_and(|since| since == birth.began || hold::epoch_ms(since) >= opened_at)
        };
        if own || hold::plumbing(&birth.name) {
            return false;
        }
        // At once, before it does much.
        let Some(held) = hold::suspend(birth.pid, birth.began, birth.name.clone()) else {
            return false;
        };
        let mut state = self.lock();
        // The window may have closed meanwhile: then it runs.
        if let Some(first) = state
            .queue
            .first_mut()
            .filter(|r| r.opened.is_some() && r.conversation != conversation)
        {
            first.frozen.push(Frozen {
                conversation,
                name: held.name.clone(),
                held: Some(held),
                program: ceiling::Program::of(birth, Instant::now()),
            });
            self.save_frozen(&state);
            return true;
        }
        false
    }

    /// Keeps which processes wait (`hold::save`).
    fn save_frozen(&self, state: &State) {
        let Some(history) = &self.history else {
            return;
        };
        let held: Vec<(u32, u64)> = state
            .queue
            .iter()
            .flat_map(|r| r.frozen.iter().filter_map(|f| f.held.as_ref()))
            .chain(state.ceiling.held.iter().filter_map(|w| w.held.as_ref()))
            .map(|held| (held.pid, held.began))
            .collect();
        hold::save(&history.with_file_name(FROZEN), &held);
    }

    /// Lets the processes held among `processes` run again, so that their programs can be
    /// stopped.
    fn thaw(&self, processes: &[(u32, u64)]) {
        let mut state = self.lock();
        let mut thawed = false;
        for frozen in state.queue.iter_mut().flat_map(|r| r.frozen.iter_mut()) {
            if frozen
                .held
                .as_ref()
                .is_some_and(|h| processes.contains(&(h.pid, h.began)))
            {
                frozen.held.take();
                thawed = true;
            }
        }
        // Its end takes it out of line (`gone`).
        for waiting in &mut state.ceiling.held {
            let of = |h: &hold::Held| processes.contains(&(h.pid, h.began));
            thawed |= waiting.held.take_if(|held| of(held)).is_some();
        }
        if thawed {
            self.save_frozen(&state);
        }
    }

    /// Lets every process held run again: the app quits.
    pub fn thaw_all(&self) {
        let mut state = self.lock();
        state.quits = true;
        for frozen in state.queue.iter_mut().flat_map(|r| r.frozen.iter_mut()) {
            frozen.held.take();
        }
        for waiting in &mut state.ceiling.held {
            waiting.held.take();
        }
        self.save_frozen(&state);
    }

    /// How `pc_stop` releases a chat's CLI with its background work.
    pub fn set_release(&self, release: Release) {
        let _ = self.release.set(release);
    }

    /// A reading of the computer.
    fn read(&self) -> Option<machine::Reading> {
        (*self.read.lock().unwrap_or_else(|e| e.into_inner()))()
    }

    /// Reads the computer with `read`, as a test gives it.
    #[cfg(test)]
    pub fn read_with(&self, read: fn() -> Option<machine::Reading>) {
        *self.read.lock().unwrap_or_else(|e| e.into_inner()) = read;
    }

    /// Runs merge trains with `runner`, as a test gives it.
    #[cfg(test)]
    pub fn run_trains_with(&self, runner: train::Runner) {
        *self.runner.lock().unwrap_or_else(|e| e.into_inner()) = Some(runner);
    }

    /// Watches the turns as a tick at `now` does, with each chat's work as `work` read it.
    #[cfg(test)]
    pub fn watch_at(
        &self,
        work: Option<&HashMap<String, f64>>,
        background: &[BackgroundWork],
        now: Instant,
    ) {
        let (reports, snapshot) = {
            let mut state = self.lock();
            let (reports, mut changed) = self.watch_turns(&mut state, work, background, now);
            changed |= wake_holders(&mut state, now);
            (reports, changed.then(|| self.view(&state)))
        };
        for report in &reports {
            self.keep(report);
        }
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
    }

    /// This computer's settings of reservations.
    pub fn settings(&self) -> Settings {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes this computer's settings, which apply at once: a reservation waiting for a lull
    /// may hold other chats' work from now on, or wait longer.
    pub fn set_settings(&self, settings: Settings) -> Result<Settings, String> {
        let settings = settings
            .valid()
            .ok_or("Minutes and gigabytes are numbers, zero or more.")?;
        if let Some(history) = &self.history {
            let path = history.with_file_name(SETTINGS);
            let folder = path
                .parent()
                .ok_or("Cannot save the reservations setting")?;
            std::fs::create_dir_all(folder).map_err(|_| "Cannot save the reservations setting")?;
            let mut file = tempfile::NamedTempFile::new_in(folder)
                .map_err(|_| "Cannot save the reservations setting")?;
            use std::io::Write;
            file.write_all(&serde_json::to_vec(&settings).unwrap_or_default())
                .and_then(|_| file.as_file().sync_all())
                .map_err(|_| "Cannot save the reservations setting")?;
            file.persist(path)
                .map_err(|_| "Cannot finish saving the reservations setting")?;
        }
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = settings;
        let (snapshot, went) = {
            let mut state = self.lock();
            let now = Instant::now();
            self.settled(&mut state, now);
            state.bounds = settings.bounds();
            let went = self.let_in(&mut state, now);
            (self.view(&state), went)
        };
        for chat in &went.chats {
            self.holds_reply(chat);
        }
        self.flush();
        self.publish(snapshot);
        if went.gate {
            self.regrant();
        }
        if !went.unknown.is_empty() {
            self.told_of_line(went.unknown);
        }
        Ok(settings)
    }

    /// A reply of `conversation` reads its messages, shown with `sink` when it has one.
    pub fn attach(&self, run_id: &str, conversation: &str, sink: Option<Sink>) {
        let mut state = self.lock();
        let reader = state
            .readers
            .entry(run_id.into())
            .or_insert_with(|| Reader {
                conversation: conversation.into(),
                sink: None,
                thread: None,
                held: None,
                halt: None,
            });
        reader.sink = sink;
    }

    /// Where the reply `run_id` hears what its own agent waits for at the gate.
    pub fn hears(&self, run_id: &str, held: tools::Held) {
        if let Some(reader) = self.lock().readers.get_mut(run_id) {
            reader.held = Some(held);
        }
    }

    /// The gate `holds` one more call of `asker`, or one less. A sub-agent's is that sub-agent's time.
    fn holds_call(&self, asker: Asker, holds: bool) {
        if asker.agent.is_some() {
            return;
        }
        {
            let mut state = self.lock();
            let calls = state.calls_held.entry(asker.chat.into()).or_default();
            match holds {
                true => *calls += 1,
                false => *calls -= 1,
            }
            if *calls == 0 {
                state.calls_held.remove(asker.chat);
            }
        }
        self.holds_reply(asker.chat);
    }
    /// `chat`'s own agent waits for `reason`, or for nothing any more: its reply counts the time it does.
    fn on_hold(&self, chat: &str, reason: Option<&'static str>) {
        let heard: Vec<tools::Held> = self
            .lock()
            .readers
            .values()
            .filter(|r| r.conversation == chat)
            .filter_map(|r| r.held.clone())
            .collect();
        for held in heard {
            held(reason);
        }
    }

    /// The sub-agent `asker` ended: a build it waited a slot for will not start, and nobody reads
    /// what came for it. What it reserved, and the branches it queued, are its chat's own agent's to
    /// hear of now.
    pub fn agent_ended(&self, asker: Asker) {
        if asker.agent.is_none() {
            return;
        }
        let (snapshot, left) = {
            let mut state = self.lock();
            let state = &mut *state;
            let its = |chat: &str, agent: &Option<String>| {
                chat == asker.chat && agent.as_deref() == asker.agent
            };
            state.turned_away.remove(&asker.who());
            let stays = |m: &Message| m.branch && !m.own_heard;
            state.messages.retain(|m| stays(m) || !its(&m.to, &m.agent));
            let messages = state.messages.iter_mut().map(|m| (&m.to, &mut m.agent));
            let queue = state.queue.iter_mut();
            let queue = queue.map(|r| (&r.conversation, &mut r.agent));
            let turns = state.turns.iter_mut();
            let turns = turns.map(|t| (&t.conversation, &mut t.agent));
            let cars = cars_mut(&mut state.lines);
            let cars = cars.map(|car| (&car.conversation, &mut car.agent));
            let mut left = false;
            for (chat, agent) in messages.chain(queue).chain(turns).chain(cars) {
                if its(chat, agent) {
                    *agent = None;
                    left = true;
                }
            }
            let waiting = state.slots.len();
            end_slot_waits(state, |w| w.of(asker), "agent");
            let snapshot = (state.slots.len() != waiting).then(|| self.view(state));
            (snapshot, left)
        };
        self.flush();
        if left {
            // Its chat's own agent may wait, and hears of it now.
            self.version.send_modify(|version| *version += 1);
        }
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
            self.regrant();
        }
    }

    pub fn detach(&self, run_id: &str) {
        self.lock().readers.remove(run_id);
    }

    /// The Codex thread a reply's own agent works in.
    pub fn thread(&self, run_id: &str, thread: &str) {
        if let Some(reader) = self.lock().readers.get_mut(run_id) {
            reader.thread = Some(thread.into());
        }
    }

    /// Whether `thread` is the one `conversation`'s own Codex agent works in, rather than a
    /// sub-agent's, which does not read its messages.
    pub fn main_thread(&self, conversation: &str, thread: &str) -> bool {
        self.lock()
            .readers
            .values()
            .any(|r| r.conversation == conversation && r.thread.as_deref() == Some(thread))
    }

    /// `thread` when it is that of a sub-agent of the Codex chat `conversation`, whose own agent works
    /// in another.
    pub fn sub_agent<'t>(&self, conversation: &str, thread: Option<&'t str>) -> Option<&'t str> {
        let thread = thread?;
        let state = self.lock();
        let mut own = state
            .readers
            .values()
            .filter(|r| r.conversation == conversation)
            .filter_map(|r| r.thread.as_deref())
            .peekable();
        (own.peek().is_some() && own.all(|own| own != thread)).then_some(thread)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Tells the window, then those waiting, that something changed. The window first: a chat that
    /// waits reads a message as soon as it wakes, and the window is to hear that it was sent before
    /// it hears that it was read.
    fn publish(&self, snapshot: Snapshot) {
        self.tell(&snapshot);
        self.version.send_modify(|version| *version += 1);
    }

    /// Tells the window how things stand, unless it was told a newer state. States are made while
    /// the broker's is locked and told afterwards, some once the history is written, so two can
    /// reach this in either order. The window shows the last one it is told until something else
    /// changes: an older one told last left a message's envelope showing long after it was read
    /// (reported 2026-12-08: "one time the message icon stayed there forever").
    fn tell(&self, snapshot: &Snapshot) {
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        if snapshot.revision > *told {
            *told = snapshot.revision;
            let first = snapshot.reservations.first();
            let measures = first.filter(|first| first.phase == "open");
            let measures = measures.map(|first| first.conversation_id.as_str());
            self.jobs.measures(measures);
            let heavy = snapshot.heavy.iter().flat_map(|heavy| &heavy.running);
            *self.shown.lock().unwrap_or_else(|e| e.into_inner()) = heavy.cloned().collect();
            (self.emit)(snapshot);
        }
    }

    /// A reply of `conversation` began on this computer. It takes on the turns its chat's last
    /// reply left (`TURN_KEEP`).
    pub fn run_started(&self, run_id: &str, conversation: &str) {
        let (snapshot, left) = {
            let mut state = self.lock();
            let before = notices::takes_on(&mut state, conversation, run_id);
            let left = asked::leaves(&mut state, conversation, &before);
            let run = Run {
                before,
                ..Run::of(conversation)
            };
            state.runs.insert(run_id.into(), run);
            let mut taken = false;
            for turn in state
                .turns
                .iter_mut()
                .filter(|t| t.conversation == conversation && t.orphaned.is_some())
            {
                turn.run_id = run_id.into();
                turn.orphaned = None;
                taken = true;
            }
            // It may read what other sessions sent its chat.
            for native in state.natives.iter_mut().filter(|n| n.to == conversation) {
                native.idle = None;
            }
            ((taken || left).then(|| self.view(&state)), left)
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
        if left {
            self.asks_the_app();
        }
    }

    /// `conversation` was closed (moved to History or deleted): the turns it held or waited for,
    /// its builds waiting for a slot, its work's grant and its cars waiting for a train go at once.
    pub fn chat_closed(&self, conversation: &str) {
        let (reports, snapshot) = {
            let mut state = self.lock();
            let now = Instant::now();
            let reports = self.end_turns(
                &mut state,
                |t| t.conversation == conversation,
                now,
                "closed",
            );
            let waiting = state.slots.len();
            end_slot_waits(&mut state, |w| w.conversation == conversation, "closed");
            let granted = self.end_grants(&mut state, |g| g.conversation == conversation);
            let left = state.left.len();
            state.left.retain(|l| l.conversation != conversation);
            let mut cars = 0;
            for line in state.lines.values_mut() {
                let before = line.waiting.len();
                line.waiting.retain(|car| car.conversation != conversation);
                cars += before - line.waiting.len();
            }
            // Its CLI goes, and with it what other chats' sessions sent it unread.
            state.peers.remove(conversation);
            let natives = state.natives.len();
            state.natives.retain(|n| n.to != conversation);
            let mailed = natives != state.natives.len();
            if reports.is_empty()
                && waiting == state.slots.len()
                && !granted
                && left == state.left.len()
                && cars == 0
                && !mailed
            {
                return;
            }
            (reports, self.view(&state))
        };
        for report in &reports {
            self.keep(report);
        }
        self.flush();
        self.publish(snapshot);
        self.look();
    }

    /// A call a running reply reported. Commands, monitors and calls of MCP servers' tools count
    /// while they run.
    pub fn tool(&self, run_id: &str, tool: &ToolActivity) {
        if tool.is_own_rest() {
            let mut state = self.lock();
            if tool.status != "running" {
                state.resting.remove(run_id);
            } else if state.runs.contains_key(run_id) {
                state
                    .resting
                    .entry(run_id.into())
                    .or_insert_with(Instant::now);
            }
            return;
        }
        let ended = tool.ended_claude_agents();
        if !ended.is_empty() {
            return self.agents_ended(run_id, &ended);
        }
        if !(tool.runs_command() || tool.is_monitor() || tool.connected().is_some()) {
            return;
        }
        // A call held back until those before it in its message end has not begun. Counted as
        // running, one behind its own `pc_wait` took the slot that wait was for, and four of them
        // stopped every build of this computer for two hours (2026-12-22); behind a refusal, one
        // kept the window closed that its wait waited for.
        if tool.waiting {
            return;
        }
        let (mut regrant, mut unknown) = (false, false);
        let update = {
            // Whether it builds or runs, which the window shows while it goes on (`works`).
            let mut weighed = false;
            let mut state = self.lock();
            let state = &mut *state;
            if state.refused.contains(&tool.id) {
                if tool.status != "running" {
                    state.refused.remove(&tool.id);
                    return;
                }
                // Codex may report a call only once its gate holds it, which begins it as reported.
                let held = state
                    .slots
                    .iter_mut()
                    .filter_map(|w| w.held.as_mut())
                    .find(|h| h.id == tool.id && h.reported.is_none());
                if let (Some(held), Some(run)) = (held, state.runs.get(run_id)) {
                    let call = reported_call(tool, &state.turns, &run.conversation);
                    held.reported = Some((run_id.into(), call));
                }
                return;
            }
            let Some(run) = state.runs.get_mut(run_id) else {
                return;
            };
            if tool.status == "running" {
                let known = run.calls.get(&tool.id);
                // The first report of a call the gate counts already tells that it runs, also where it
                // names nothing new, as of an MCP tool.
                if known.is_some_and(|call| {
                    !call.unreported
                        && call.read == lengths(tool)
                        && (call.background || !tool.background)
                }) {
                    return;
                }
                let mut call = reported_call(tool, &state.turns, &run.conversation);
                if let Some(known) = known {
                    call.background |= known.background;
                    call.stepped = known.stepped;
                    call.begun = known.begun;
                    call.takes = known.takes;
                }
                // It is what the gate let it start as: that may see more in a command than a report does.
                let its = |g: &&Grant| g.asked.as_deref() == Some(tool.id.as_str());
                let let_start = state.grants.iter().find(its).map(|grant| grant.weight);
                call.weight = call.weight.or(let_start);
                unknown = !call.light && !call.monitor;
                let weight = call.weight;
                let earlier = run.calls.insert(tool.id.clone(), call);
                let begins = earlier.is_none();
                // Its description may follow its command, which began it.
                if let Some(earlier) = earlier.filter(|call| call.weight.is_some()) {
                    weighed = true;
                    if let Some(call) = run.calls.get_mut(&tool.id) {
                        call.since = earlier.since;
                    }
                }
                // The call that took its chat's grant holds it, and names it.
                if weight.is_some() {
                    weighed = true;
                    if let Some(grant) =
                        grant_of_call(&mut state.grants, &run.conversation, &tool.id)
                    {
                        grant.call = Some(tool.id.clone());
                        grant.label = Some(label_of(tool));
                    }
                }
                if begins {
                    began(state, &tool.id);
                }
            } else {
                let call = run.calls.remove(&tool.id);
                // It asked for its place, though nothing may have reported it since. Its end may be told of
                // again before the place it had is gone.
                let id = Some(tool.id.as_str());
                let its = |g: &&mut Grant| g.call.as_deref() == id || g.asked.as_deref() == id;
                let grant = state.grants.iter_mut().find(its).filter(|g| !g.ended);
                if call.is_none() && grant.is_none() {
                    return;
                }
                weighed = call.is_none_or(|call| call.weight.is_some());
                regrant = weighed;
                let mut took = None;
                if let Some(grant) = grant {
                    grant.ended = true;
                    // The place it had is free.
                    regrant = true;
                    let failed = tool.status == "error";
                    let pace = grant.pace.clone();
                    took = pace
                        .filter(|_| failed || tool.status == "complete")
                        .map(|pace| (pace, grant.at.elapsed(), failed));
                }
                if let Some((pace, took, failed)) = took {
                    self.keep_time(state, pace, took, failed);
                }
            }
            regrant &= !state.slots.is_empty()
                || !state.grants.is_empty()
                || !state.ceiling.held.is_empty();
            match self.settled(state, Instant::now()) {
                None if weighed => Some(self.view(state)),
                settled => settled,
            }
        };
        if let Some(snapshot) = update {
            self.publish(snapshot);
        }
        // A build that ended leaves its slot to the next in line.
        if regrant {
            self.regrant();
        }
        // Only readings tell whether what no name calls heavy is.
        if unknown {
            self.look();
        }
    }

    /// The sub-agents `ended` of the chat of the reply `run_id` ended, and so did what each ran in the
    /// foreground: of a command one was stopped in, its CLI may report no end.
    fn agents_ended(&self, run_id: &str, ended: &[&str]) {
        let snapshot = {
            let mut state = self.lock();
            let Some(run) = state.runs.get(run_id) else {
                return;
            };
            let chat = run.conversation.clone();
            let theirs = |call: &Call| {
                let agent = call.agent.as_deref();
                !call.background && agent.is_some_and(|agent| ended.contains(&agent))
            };
            let mut runs = 0;
            for run in state.runs.values_mut().filter(|r| r.conversation == chat) {
                let ran = run.calls.len();
                run.calls.retain(|_, call| !theirs(call));
                runs += ran - run.calls.len();
            }
            if runs == 0 {
                return;
            }
            let settled = self.settled(&mut state, Instant::now());
            settled.unwrap_or_else(|| self.view(&state))
        };
        self.publish(snapshot);
        self.regrant();
    }

    /// Follows `tool` of a reply of `conversation` that handed its process to the next one while its
    /// sub-agents worked (`background_work::Watch::route`), whose commands are that one's since
    /// (`leave`).
    pub fn routed(&self, conversation: &str, tool: &ToolActivity) {
        let run = {
            let state = self.lock();
            let mut runs: Vec<(&String, &Run)> = state.runs.iter().collect();
            runs.retain(|(_, run)| run.conversation == conversation);
            // As the one gives way to the other, the one that has the call.
            let run = runs
                .iter()
                .max_by_key(|(_, run)| run.calls.contains_key(&tool.id));
            run.map(|(id, _)| id.to_string())
        };
        if let Some(run) = run {
            self.tool(&run, tool);
        }
    }

    /// Looks at the builds running now and keeps slots for those waiting that fit.
    fn regrant(&self) {
        let Some(broker) = self.me.upgrade() else {
            return;
        };
        crate::runtime::spawn(async move {
            let read = *broker.read.lock().unwrap_or_else(|e| e.into_inner());
            let reading = crate::panics::spawn_blocking(read).await.ok().flatten();
            let members = reading.as_ref().map(|_| broker.jobs.members());
            let owners = reading
                .as_ref()
                .zip(members.as_ref())
                .map(|(r, m)| machine::Owners::new(r, m, std::process::id()));
            let (snapshot, rides, went) = {
                let mut state = broker.lock();
                let now = Instant::now();
                let went = broker.let_in(&mut state, now);
                let (mut changed, rides) =
                    broker.grant(&mut state, reading.as_ref(), owners.as_ref(), now);
                // What came first at the gate may wait for something else than a place.
                let more = broker.let_in(&mut state, now);
                changed |= went.changed || more.changed;
                let went: Vec<String> = went.chats.into_iter().chain(more.chats).collect();
                (changed.then(|| broker.view(&state)), rides, went)
            };
            for chat in &went {
                broker.holds_reply(chat);
            }
            broker.flush();
            if let Some(snapshot) = snapshot {
                broker.publish(snapshot);
            }
            broker.ride(rides);
        });
    }

    /// Lets go of the grants whose work ended, then keeps slots for the builds and runs waiting
    /// that fit beside what runs now, as `reading` shows it with its `owners`, and starts the
    /// merge trains whose turn and slot came. Returns whether anything changed, and the trains to
    /// run.
    fn grant(
        &self,
        state: &mut State,
        reading: Option<&machine::Reading>,
        owners: Option<&machine::Owners>,
        now: Instant,
    ) -> (bool, Vec<train::Ride>) {
        let mut changed = self.settle_grants(state, reading, owners, now);
        changed |= self.board(state, now);
        if !state.slots.is_empty() {
            let running = running_builds(state, reading.zip(owners), None);
            let mut room = Self::finds(state, reading, owners, running.len());
            changed |= Self::grant_slots(state, &mut room, now);
            changed |= note_builds(state, &running, room.shown());
        } else if state.building.take().is_some() {
            changed = true;
        }
        let rides = self.depart(state, now);
        changed |= !rides.is_empty();
        (changed, rides)
    }

    /// The reply `run_id` ended: its commands with it, and a reservation it held.
    pub fn run_ended(&self, run_id: &str) {
        let (report, snapshot, kept, unread, left) = {
            let mut state = self.lock();
            let now = Instant::now();
            let (ended, worked) = match state.runs.remove(run_id) {
                Some(run) => {
                    let worked = run.calls.values().any(|call| call.weight.is_some());
                    (Some(self.leave(&mut state, run)), worked)
                }
                None => (None, false),
            };
            state.readers.remove(run_id);
            state.resting.remove(run_id);
            let report = state
                .queue
                .iter()
                .position(|r| r.run_id == run_id)
                .map(|index| self.end(&mut state, index, now, "reply"));
            // The names it held or waited for are those of the reply that took its chat over, as a
            // message to one that only waits does before that one ends, or wait a few minutes for the
            // chat's next (`TURN_KEEP`), and go after that (`watch_turns`).
            let next = ended.as_ref().and_then(|chat| {
                let mut runs = state.runs.iter();
                let next = runs.find(|(_, run)| run.conversation == *chat);
                next.map(|(id, _)| id.clone())
            });
            let mut kept = false;
            for turn in state
                .turns
                .iter_mut()
                .filter(|t| t.run_id == run_id && t.orphaned.is_none())
            {
                match &next {
                    Some(next) => turn.run_id = next.clone(),
                    None => {
                        turn.orphaned = Some(now);
                        kept = true;
                    }
                }
            }
            // Unless another reply of its chat took over, what the chat was asked ends with it.
            let asks_ended = match ended {
                Some(conversation)
                    if !state.runs.values().any(|r| r.conversation == conversation) =>
                {
                    self.reply_gone(&mut state, &conversation, run_id, now)
                }
                _ => false,
            };
            let changed = self.settled(&mut state, now);
            let snapshot = match (&report, changed) {
                (_, Some(snapshot)) => Some(snapshot),
                (Some(_), None) => Some(self.view(&state)),
                (None, None) if asks_ended || kept || worked => Some(self.view(&state)),
                (None, None) => None,
            };
            let unread = state.natives.iter().any(|n| n.idle == Some(now));
            let left = !state.unread.is_empty();
            (report, snapshot, kept, unread, left)
        };
        if left {
            self.asks_the_app();
        }
        if let Some(report) = &report {
            self.keep(report);
        }
        self.flush();
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
        // A kept turn ends once no reply of its chat took it on in time.
        if kept {
            self.look();
        }
        if unread {
            self.sweep_after(UNREAD_KEPT);
        }
    }

    /// Keeps what the reply `run` left running in the background as it ended (`Left`): a build,
    /// which takes its slot without it, and a game, an editor or tests while another reply of its
    /// chat took it over. Those left when its chat stops replying are no work of its any more, as a
    /// server left running is not (`reply_gone`). What its sub-agents run in the foreground goes on with
    /// the reply that took it over (`routed`). Returns its chat.
    fn leave(&self, state: &mut State, run: Run) -> String {
        let replies = state
            .runs
            .values()
            .any(|r| r.conversation == run.conversation);
        let kept = |call: &Call| match call.weight {
            None => false,
            Some(builds::Weight::Run | builds::Weight::Heavy) => replies,
            Some(_) => true,
        };
        let taken = |call: &Call| call.agent.is_some();
        if run.calls.values().any(|call| kept(call) || taken(call)) {
            let background = (self.background)();
            for (id, call) in run.calls {
                if background.iter().any(|work| work.id == id) {
                    if kept(&call) {
                        state.left.push(Left {
                            id,
                            conversation: run.conversation.clone(),
                            call,
                        });
                    }
                } else if taken(&call) {
                    let mut runs = state.runs.values_mut();
                    if let Some(next) = runs.find(|r| r.conversation == run.conversation) {
                        next.calls.entry(id).or_insert(call);
                    }
                }
            }
        }
        run.conversation
    }

    /// Background work moved: what a reservation waits for may have changed, and what a reply left
    /// running may have ended.
    pub fn changed(&self) {
        let update = {
            let mut state = self.lock();
            if state.queue.is_empty() && state.left.is_empty() {
                return;
            }
            let left = state.left.len();
            if left > 0 {
                let background = (self.background)();
                state
                    .left
                    .retain(|left| background.iter().any(|work| work.id == left.id));
            }
            match self.settled(&mut state, Instant::now()) {
                None if left != state.left.len() => Some(self.view(&state)),
                settled => settled,
            }
        };
        if let Some(snapshot) = update {
            self.publish(snapshot);
        }
    }

    /// `conversation` no longer replies, whose last reply here was `run`: what it was asked to hand
    /// over ends, and the messages it did not read go back to their senders as a notice, but for what
    /// the app sees to (`asked`). Returns whether an ask ended or a chat's message went, which the
    /// window shows.
    fn reply_gone(&self, state: &mut State, conversation: &str, run: &str, now: Instant) -> bool {
        let mut ended = false;
        // What it stopped without reserving afterwards reports nowhere.
        state.prepared.retain(|s| s.by != conversation);
        // A build it waited a slot for will not start.
        state
            .turned_away
            .retain(|(chat, _), _| chat != conversation);
        let waiting = state.slots.len();
        end_slot_waits(state, |w| w.conversation == conversation, "reply");
        ended |= state.slots.len() != waiting;
        // A game, an editor or tests still left running are no work of its any more.
        state.left.retain(|left| {
            let build = matches!(
                left.call.weight,
                Some(builds::Weight::Build | builds::Weight::Light)
            );
            left.conversation != conversation || build
        });
        // Its work's grant ends with that work: a build left in the background holds it while it
        // compiles, but not while the program it built runs on, as `cargo run`'s may for hours
        // (`settle_grants`).
        for grant in state.grants.iter_mut() {
            grant.ended |= grant.conversation == conversation;
        }
        for reservation in state.queue.iter_mut() {
            for ask in reservation
                .asks
                .iter_mut()
                .filter(|a| a.conversation == conversation && a.ended.is_none() && !a.closing)
            {
                ask.ended = Some((now, REPLY_ENDED));
                ended = true;
            }
        }
        // What became of its branches on a merge train waits for its next reply, whose own agent
        // hears of those still on their way too, and of the turns its sub-agents asked for.
        let messages = std::mem::take(&mut state.messages);
        let (unread, rest): (Vec<Message>, Vec<Message>) = messages
            .into_iter()
            .partition(|m| m.to == conversation && (!m.branch || m.own_heard));
        state.messages = rest;
        let branches = state.messages.iter_mut().filter(|m| m.to == conversation);
        let branches = branches.map(|m| &mut m.agent);
        let turns = state.turns.iter_mut();
        let turns = turns.filter(|t| t.conversation == conversation);
        let turns = turns.map(|t| &mut t.agent);
        let cars = cars_mut(&mut state.lines).filter(|car| car.conversation == conversation);
        let cars = cars.map(|car| &mut car.agent);
        for agent in branches.chain(turns).chain(cars) {
            *agent = None;
        }
        // What other sessions sent its own its CLI may still take, in a turn it begins by itself.
        for native in state.natives.iter_mut() {
            if native.to == conversation && native.read.is_none() {
                native.idle = Some(now);
            }
        }
        ended |= unread.iter().any(|m| m.sent.is_some());
        for message in unread {
            let read = !message.read_by.is_empty();
            if read || asked::outlives(state, &message, run) {
                continue;
            }
            let Some(from) = message.from else {
                continue;
            };
            if state.runs.values().any(|r| r.conversation == from) {
                let text = format!(
                    "Your message to {} was not read: its reply ended first. pc_status lists what it left running, which pc_stop stops.",
                    self.named(conversation)
                );
                state.messages.push(Message::notice(&from, text));
            }
        }
        self.left_unanswered(state, conversation, run);
        ended
    }

    /// Sends `text` from `from` to the chat `to` names, which reads it with its next tool call.
    /// With `hand_over`, the chat holding the computer asks that chat to hand over what it holds:
    /// its commands run again until it does, and the window waits for it.
    pub fn message(
        &self,
        from: &str,
        to: &str,
        text: &str,
        hand_over: bool,
    ) -> Result<String, String> {
        let letter = Letter {
            from,
            needed_for: "",
            to,
            text,
            reader: ReadBy::default(),
            answer_goes: None,
            answers: None,
            comes_back: false,
            marks: &serde_json::Value::Null,
            plans: false,
        };
        self.sends(letter, hand_over)
    }

    fn sends(&self, letter: Letter, hand_over: bool) -> Result<String, String> {
        let from = letter.from;
        let to = self.resolve(letter.to)?;
        if to == from {
            return Err("That is this chat.".into());
        }
        if is_job(&to) {
            return Err(format!(
                "{} reads no messages: it ends by itself, and pc_status lists it while it runs.",
                capitalized(&self.named(&to))
            ));
        }
        let snapshot = {
            let mut state = self.lock();
            if !asked::reads(&state, &to, letter.reader) {
                return Err(format!(
                    "{} is not replying now, so it cannot read messages. pc_status lists what it left running, which pc_stop stops.",
                    capitalized(&self.named(&to))
                ));
            }
            let now = Instant::now();
            if hand_over {
                let Some(first) = state.queue.first_mut().filter(|r| r.conversation == from) else {
                    return Err("Only the chat holding the computer, first in line, asks another to hand over: reserve it with pc_reserve, and ask once pc_status says this chat holds it.".into());
                };
                if !first
                    .asks
                    .iter()
                    .any(|a| a.conversation == to && a.ended.is_none())
                {
                    first.asks.push(Ask {
                        conversation: to.clone(),
                        asked: now,
                        read: None,
                        heard: vec![],
                        ended: None,
                        closing: false,
                        closed: vec![],
                        halted: vec![],
                    });
                }
                // An open window closes again until the chat hands over.
                if first.opened.take().is_some() {
                    first.opened_at = None;
                    first.measure = machine::Window::default();
                    first.others.clear();
                }
            }
            state.next += 1;
            let sent = Sent {
                id: state.next,
                at: epoch_ms(),
            };
            let letter = Letter {
                to: &to,
                text: letter.text.trim(),
                ..letter
            };
            let keeps = self.wrote(&mut state, sent.id, &letter);
            state.messages.push(Message {
                from: Some(from.into()),
                hand_over,
                answer_goes: letter.answer_goes,
                keeps,
                sent: Some(sent),
                ..Message::notice(&to, letter.text.into())
            });
            self.settled(&mut state, now);
            self.view(&state)
        };
        self.publish(snapshot);
        let asks = letter.answer_goes == Some(Answer::Here);
        if asks {
            self.asks_the_app();
        }
        Ok(if hand_over {
            format!(
                "Sent: {} reads it with its next tool call, and its commands run again until it hands over. Your window stays closed until it hands over or its reply ends: call pc_wait.",
                self.named(&to)
            )
        } else {
            format!(
                "Sent: {} reads it with its next tool call.",
                self.named(&to)
            )
        })
    }

    /// Whether `name` names a job of a workflow or a screen, which reads no messages, as `message` says.
    /// What a chat's name or id stands for the app tells, among all chats of the user's
    /// (`started_chats::listed`).
    pub fn names_a_job(&self, name: &str) -> bool {
        self.resolve(name).is_ok_and(|chat| is_job(&chat))
    }

    /// Whether a message waits for `conversation` to read it, of those that came `since`.
    fn has_mail(&self, conversation: &str, since: Option<Instant>) -> bool {
        let mut state = self.lock();
        self.grant_news(&mut state, conversation.into());
        let mut messages = state.messages.iter();
        messages.any(|m| {
            m.reaches(conversation.into(), false) && since.is_none_or(|since| m.came > since)
        })
    }

    /// What came for `asker` that no `pc_wait` runs to hear: its chat's window opened or turn came,
    /// which the chat's own agent hears, or a slot or room was kept for its work. It hears it as a
    /// message, with its next tool call or at once while its reply only waits (requested
    /// 2026-12-16: an agent may
    /// work on rather than wait, as a Codex agent does beside a wait it left running, as long as
    /// it keeps no other chat waiting; until then only `pc_wait` told it, and a chat that held the
    /// computer, a turn or a kept slot without knowing it held the others up for nothing).
    fn grant_news(&self, state: &mut State, asker: Asker) {
        behind::forget_stale(state);
        let conversation = asker.chat;
        // A wait of this agent's own tells it. What comes for its chat, a window or a turn, is for the
        // agent that asked for it to hear, whatever others of its chat wait for meanwhile; and for its
        // chat's own, though it waits, once that one left it unheard for a while (`UNHEARD`).
        let listens = state
            .listening
            .iter()
            .any(|(chat, agent)| chat == conversation && agent.as_deref() == asker.agent);
        let own = asker.agent.is_none();
        // Whether what came is this agent's own to hear, or another's; None where it is not to hear it.
        let whose = |chat: &str, agent: &Option<String>, came: Instant| {
            let its = agent.as_deref() == asker.agent;
            let hears = match its {
                true => !listens,
                false => own && came.elapsed() >= UNHEARD,
            };
            (chat == conversation && hears).then_some(its)
        };
        let mut news = vec![];
        if let Some(mine) = state.queue.first_mut() {
            let heard = mine.told == mine.opened || (own && mine.own_heard == mine.opened);
            let opened = mine.opened.filter(|_| !heard);
            match opened.and_then(|at| whose(&mine.conversation, &mine.agent, at)) {
                Some(true) => {
                    mine.told = mine.opened;
                    news.push(format!(
                        "The window of your reservation ({}) is open: no other chat runs busy work now, and their new commands and MCP tool calls wait until you call pc_release. Run every measured run of the series now, then release at once.{}",
                        mine.purpose,
                        self.beside_text(mine)
                    ));
                }
                Some(false) => {
                    mine.own_heard = mine.opened;
                    news.push(self.another_s_window(mine, ""));
                }
                None => {}
            }
        }
        for turn in state.turns.iter_mut() {
            let heard = turn.told || (own && turn.own_heard);
            let granted = turn.granted.filter(|_| !heard);
            match granted.and_then(|at| whose(&turn.conversation, &turn.agent, at)) {
                Some(true) => {
                    turn.told = true;
                    news.push(format!(
                        "Your turn came: this chat holds {} now ({}). Release it with pc_release ({}) as soon as you are done.",
                        turn.name,
                        turn.purpose,
                        release_hint(turn)
                    ));
                }
                Some(false) => {
                    turn.own_heard = true;
                    news.push(another_s_turn(turn, ""));
                }
                None => {}
            }
        }
        for wait in state
            .slots
            .iter_mut()
            .filter(|w| w.of(asker) && !w.told && !listens && !w.at_gate)
        {
            let Some(at) = wait.granted else { continue };
            wait.told = true;
            let left = duration(GRANT.saturating_sub(at.elapsed()));
            news.push(wait.came("", &left));
        }
        if own && !listens {
            news.extend(ceiling::held_news(state, conversation));
        }
        state.messages.extend(news.into_iter().map(|text| Message {
            agent: asker.agent.map(String::from),
            ..Message::notice(conversation, text)
        }));
    }

    /// Takes the messages waiting for `asker`, as text for that agent, and shows a chat's own in its
    /// reply's Work history. None when none waits.
    pub fn deliver<'a>(&self, asker: impl Into<Asker<'a>>) -> Option<String> {
        let asker = asker.into();
        let (taken, _) = self.take_messages(asker, false)?;
        Some(self.heard(asker.chat, taken))
    }

    /// `deliver`, for one that `waits` in `pc_wait` too (`Message::reaches`), and whether any said what
    /// became of a branch on a merge train. What it hears of a restart counts once it was `heard`.
    fn take_messages(&self, asker: Asker, waits: bool) -> Option<(Taken, bool)> {
        let conversation = asker.chat;
        let (taken, branch, sink, shown, snapshot) = {
            let mut state = self.lock();
            self.grant_news(&mut state, asker);
            let mine = |m: &Message| m.reaches(asker, waits);
            if !state.messages.iter().any(mine) {
                return None;
            }
            let now = Instant::now();
            let mut texts = vec![];
            let mut shown = vec![];
            let mut taken = vec![];
            let mut heard = HashSet::new();
            let (mut branch, mut sent) = (false, false);
            for mut message in std::mem::take(&mut state.messages) {
                if !mine(&message) {
                    state.messages.push(message);
                    continue;
                }
                taken.push(message.clone());
                branch |= message.branch;
                sent |= message.sent.is_some();
                if message.about.is_some() {
                    if let Some(first) = state.queue.first_mut() {
                        first.stuck.read(conversation, now);
                    }
                }
                state.next += 1;
                let from = message
                    .from
                    .as_deref()
                    .map(|from| self.named(from))
                    .unwrap_or_else(|| "Agent Studio".into());
                let ask = message.hand_over.then(|| {
                    state
                        .queue
                        .first_mut()
                        .filter(|r| Some(r.conversation.as_str()) == message.from.as_deref())
                });
                texts.push(match ask.flatten() {
                    Some(first) => {
                        if let Some(ask) = first
                            .asks
                            .iter_mut()
                            .find(|a| a.conversation == conversation && a.ended.is_none())
                        {
                            ask.read.get_or_insert(now);
                            ask.heard.extend(asker.agent.map(String::from));
                        }
                        format!(
                            "{}, another agent working on this computer (not the user), holds it for a performance measurement ({}) and asks you to hand over what you hold: {}\nUntil you hand over, your commands and MCP tool calls still run while that measurement waits for you. Finish what you need from what you already run, without starting new heavy work. Then hand over with pc_release (Claude: mcp__agent_studio__pc_release): Agent Studio stops the commands you run in the background, closes the programs you left running, and your commands and MCP tool calls wait until the measurement ends. If that takes long, say so with chat_message.",
                            capitalized(&from),
                            first.purpose,
                            message.text
                        )
                    }
                    None if message.from.is_some() => {
                        asked::letter(&from, &message)
                    }
                    None => format!("Agent Studio: {}", message.text),
                });
                // What came for a sub-agent's own work is no message of the reply's, and what one of its
                // sub-agents read shows there already.
                let its_own = message.agent.is_some() && asker.agent.is_some();
                if !its_own && !std::mem::replace(&mut message.shown, true) {
                    let says = message.says.as_ref().unwrap_or(&message.text);
                    shown.push((
                        format!("studio-message:{conversation}:{}", state.next),
                        from,
                        says.clone(),
                        message.hand_over,
                    ));
                }
                let restart = |own: &notices::Urgent| *own != notices::Urgent::PowerShell;
                let restart = message.urgent.filter(restart);
                heard.extend(restart.filter(|_| asker.agent.is_none()));
                // One that is another agent's of its chat stays for that one.
                match (&message.agent, asker.agent) {
                    (None, Some(agent)) => message.read_by.push(agent.into()),
                    (Some(_), None) => message.own_heard = true,
                    (None, None) if message.urgent.is_some() => message.own_heard = true,
                    _ => continue,
                }
                state.messages.push(message);
            }
            let sink = state
                .readers
                .values()
                .find(|r| r.conversation == conversation)
                .and_then(|r| r.sink.clone());
            // A chat's message read leaves the reader's row in the sidebar.
            let snapshot = sent.then(|| self.view(&state));
            let taken = Taken {
                text: texts.join("\n\n"),
                messages: taken,
                heard,
                restart: state.restarts,
                at: now,
            };
            (taken, branch, sink, shown, snapshot)
        };
        if let Some(sink) = sink {
            for (id, from, text, hand_over) in shown {
                sink(ToolActivity::received_message(&id, &from, &text, hand_over));
            }
        }
        // A sender may wait on its reader.
        match snapshot {
            Some(snapshot) => self.publish(snapshot),
            None => self.version.send_modify(|version| *version += 1),
        }
        Some((taken, branch))
    }

    /// `conversation`'s CLI runs the Claude session `peer` names, which takes other sessions'
    /// messages on its pipe (`peers`). What went to its CLI before and was never read cannot
    /// arrive now.
    pub fn peer(&self, conversation: &str, peer: peers::Peer) {
        let snapshot = {
            let mut state = self.lock();
            if state.peers.get(conversation) == Some(&peer) {
                return;
            }
            let before = state.natives.len();
            if let Some(old) = state
                .peers
                .insert(conversation.into(), peer.clone())
                .map(|p| p.socket)
                .filter(|old| *old != peer.socket)
            {
                state
                    .natives
                    .retain(|n| !(n.to == conversation && n.read.is_none() && n.socket == old));
            }
            (state.natives.len() != before).then(|| self.view(&state))
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
    }

    /// The CLI of `conversation` that took messages on `socket` has gone: what went to it and was
    /// never read leaves the window.
    pub fn peer_ended(&self, conversation: &str, socket: Option<&str>) {
        let snapshot = {
            let mut state = self.lock();
            if state
                .peers
                .get(conversation)
                .is_some_and(|p| p.socket.as_deref() == socket)
            {
                state.peers.remove(conversation);
            }
            let before = state.natives.len();
            state.natives.retain(|n| {
                !(n.to == conversation && n.read.is_none() && n.socket.as_deref() == socket)
            });
            (state.natives.len() != before).then(|| self.view(&state))
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
    }

    /// The chat whose CLI takes messages on `socket`.
    pub fn chat_of_socket(&self, socket: &str) -> Option<String> {
        chat_of_socket(&self.lock(), socket)
    }

    /// The chat that a message of `from`'s went to, by the sessions its call can mean, as tools name
    /// it: the one of them that is a chat's here, and none where several are. Reads that chat for its
    /// title, so call it from a blocking task.
    pub fn addressee(&self, from: &str, targets: &[peers::Target]) -> Option<String> {
        let is_one = |peer: &peers::Peer| {
            targets.iter().any(|target| match target {
                peers::Target::Socket(socket) => peer.socket.as_ref() == Some(socket),
                peers::Target::Session(session) => peer.session == *session,
            })
        };
        let chats: Vec<String> = {
            let state = self.lock();
            let peers = state.peers.iter().filter(|(_, peer)| is_one(peer));
            peers.map(|(chat, _)| chat.clone()).collect()
        };
        match chats.as_slice() {
            [chat] if chat != from => Some(self.named(chat)),
            _ => None,
        }
    }

    /// `from`'s Claude session sent the message `id` to the session `targets` name, with Claude
    /// Code's own SendMessage. When that session is a chat's here, the window shows the message
    /// travel to it, and the reader's row holds it until its CLI takes it.
    pub fn native_sent(&self, from: &str, id: &str, targets: &[peers::Target]) {
        let (idle, snapshot) = {
            let mut state = self.lock();
            if state.taken.contains_key(id) || state.natives.iter().any(|n| n.id == id) {
                return;
            }
            let Some((to, socket)) = targets
                .iter()
                .find_map(|target| peer_chat(&state, target))
                .filter(|(to, _)| to != from)
            else {
                return;
            };
            state.next += 1;
            let sent = Sent {
                id: state.next,
                at: epoch_ms(),
            };
            let idle = (!state.runs.values().any(|r| r.conversation == to)).then(Instant::now);
            state.natives.push(Native {
                id: id.into(),
                from: from.into(),
                to,
                socket,
                sent,
                read: None,
                idle,
            });
            (idle.is_some(), self.view(&state))
        };
        self.publish(snapshot);
        if idle {
            self.sweep_after(UNREAD_KEPT);
        }
    }

    /// The app itself brought the chat `to` a message from the chat `from`, with which its next reply
    /// began, or that its reply waited for: the window shows it travel there, as one its reader took at
    /// once.
    pub fn carried(&self, from: &str, to: &str) {
        let snapshot = {
            let mut state = self.lock();
            state.next += 1;
            let sent = Sent {
                id: state.next,
                at: epoch_ms(),
            };
            let id = format!("carried:{}", state.next);
            state.natives.push(Native {
                id,
                from: from.into(),
                to: to.into(),
                socket: None,
                sent,
                read: Some(Instant::now()),
                idle: None,
            });
            self.view(&state)
        };
        self.publish(snapshot);
        self.sweep_after(READ_SHOWN);
    }

    /// The chat `from` answered what the agent of `to` had asked it, for which a reply there waited: that
    /// reply shows the answer as any message of another chat's.
    pub fn answered(&self, from: &str, to: &str, text: &str) {
        let (id, sink) = {
            let mut state = self.lock();
            state.next += 1;
            let mut readers = state.readers.values();
            let reader = readers.find(|reader| reader.conversation == to);
            let sink = reader.and_then(|reader| reader.sink.clone());
            (format!("studio-message:{to}:{}", state.next), sink)
        };
        if let Some(sink) = sink {
            let named = self.named(from);
            sink(ToolActivity::received_message(&id, &named, text, false));
        }
        self.carried(from, to);
    }

    /// One of the messages `ids`, which a chat's session sent another in that order, was turned
    /// away: the first of them still unread leaves the window. One its session held and then lets
    /// through after all travels once it is read (`native_read`).
    pub fn native_turned_away(&self, ids: &[&str]) {
        let snapshot = {
            let mut state = self.lock();
            let Some(index) = state
                .natives
                .iter()
                .position(|n| n.read.is_none() && ids.contains(&n.id.as_str()))
            else {
                return;
            };
            state.natives.remove(index);
            self.view(&state)
        };
        self.publish(snapshot);
    }

    /// `reader`'s Claude session took `received` from another session. It shows in the reply
    /// running there, as a chat's message does, and leaves the window once the sidebar has shown
    /// it arrive; one whose sending this computer did not see travels then, from a sender here.
    /// With it go those the same session sent `reader` before it: a CLI takes a session's messages
    /// in the order they came, so one it has not taken by now was turned away. Several read
    /// together are all that session sent so far, of which their line names the first alone.
    pub fn native_read(&self, reader: &str, received: &peers::Received) {
        let now = Instant::now();
        let (sender, sink, texts, snapshot) = {
            let mut state = self.lock();
            let state = &mut *state;
            state
                .taken
                .retain(|_, at| now.saturating_duration_since(*at) < TAKEN_KEPT);
            let together = received.texts.len() > 1;
            // Of several, each but the last came on a line of its own first.
            let apart = state.taken.insert(received.id.clone(), now).is_some() && together;
            let sender = received
                .from
                .as_deref()
                .and_then(|socket| chat_of_socket(state, socket))
                .filter(|from| from != reader);
            let mut changed = false;
            let last = state.natives.iter().rposition(|n| {
                n.id == received.id
                    || (together && n.to == reader && Some(&n.from) == sender.as_ref())
            });
            match last {
                Some(last) => {
                    let from = state.natives[last].from.clone();
                    for native in &mut state.natives[..=last] {
                        if native.read.is_none() && native.to == reader && native.from == from {
                            native.read = Some(now);
                            changed = true;
                        }
                    }
                }
                None => {
                    if let Some(from) = sender.clone().filter(|_| !apart) {
                        state.next += 1;
                        let sent = Sent {
                            id: state.next,
                            at: epoch_ms(),
                        };
                        let socket = state.peers.get(reader).and_then(|p| p.socket.clone());
                        state.natives.push(Native {
                            id: received.id.clone(),
                            from,
                            to: reader.into(),
                            socket,
                            sent,
                            read: Some(now),
                            idle: None,
                        });
                        changed = true;
                    }
                }
            }
            let sink = state
                .readers
                .values()
                .find(|r| r.conversation == reader)
                .and_then(|r| r.sink.clone());
            let texts = received.texts.iter().enumerate();
            let texts = texts.skip(if apart { received.texts.len() - 1 } else { 0 });
            (sender, sink, texts, changed.then(|| self.view(state)))
        };
        if let Some(sink) = sink {
            let from = match &sender {
                Some(chat) => self.named(chat),
                None => peers::called(received.name.as_deref()),
            };
            for (index, text) in texts {
                let id = match index {
                    0 => format!("peer-message:{}", received.id),
                    _ => format!("peer-message:{}:{index}", received.uuid),
                };
                sink(ToolActivity::received_message(&id, &from, text, false));
            }
        }
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
            self.sweep_after(READ_SHOWN);
        }
    }

    /// Once `wait` has passed, takes out of the window the messages read `READ_SHOWN` ago, and
    /// those nobody is left to read (`UNREAD_KEPT`).
    fn sweep_after(&self, wait: Duration) {
        let Some(broker) = self.me.upgrade() else {
            return;
        };
        crate::runtime::spawn(async move {
            tokio::time::sleep(wait).await;
            let snapshot = {
                let mut state = broker.lock();
                let before = state.natives.len();
                state.natives.retain(|n| match n.read {
                    Some(at) => at.elapsed() < READ_SHOWN,
                    None => n.idle.is_none_or(|since| since.elapsed() < UNREAD_KEPT),
                });
                (state.natives.len() != before).then(|| broker.view(&state))
            };
            if let Some(snapshot) = snapshot {
                broker.publish(snapshot);
            }
        });
    }

    /// The chat `name` names: its title, its id or the start of its id, among the chats that
    /// work on this computer now or left something running here.
    fn resolve(&self, name: &str) -> Result<String, String> {
        let mut wanted = name.trim();
        // As pc_status names chats: the chat "Title" (id 1a2b3c4d).
        if let Some(start) = wanted.find("(id ") {
            let id = &wanted[start + 4..];
            wanted = id[..id.find(')').unwrap_or(id.len())].trim();
        }
        let wanted = wanted
            .trim_start_matches("the chat ")
            .trim_matches(|c| matches!(c, '"' | '\'' | '\u{201C}' | '\u{201D}'))
            .trim();
        let mut known: Vec<String> = {
            let state = self.lock();
            state
                .runs
                .values()
                .map(|r| r.conversation.clone())
                .chain(state.readers.values().map(|r| r.conversation.clone()))
                .chain(state.queue.iter().map(|r| r.conversation.clone()))
                .collect()
        };
        let members = self.jobs.members();
        known.extend(members.chats.into_values());
        known.extend(members.roots.into_values());
        known.extend((self.background)().into_iter().map(|w| w.conversation));
        known.sort();
        known.dedup();
        if known.iter().any(|c| c == wanted) {
            return Ok(wanted.into());
        }
        let by_id: Vec<&String> = known
            .iter()
            .filter(|c| wanted.len() >= 4 && c.starts_with(wanted))
            .collect();
        if let [one] = by_id.as_slice() {
            return Ok((*one).clone());
        }
        let by_title: Vec<&String> = known
            .iter()
            .filter(|c| (self.titles)(c).is_some_and(|t| t.trim().eq_ignore_ascii_case(wanted)))
            .collect();
        match by_title.as_slice() {
            [one] => Ok((*one).clone()),
            [] => Err(format!(
                "No chat named \"{wanted}\" works on this computer now: pc_status lists them."
            )),
            several => Err(format!(
                "Several chats are named \"{wanted}\": {}. Name one by its id.",
                several
                    .iter()
                    .map(|c| self.named(c))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// Stops programs the chat `name` names left running (`programs`, as pc_status lists them),
    /// and with `background` the background work its CLI keeps, by releasing that CLI. Only a
    /// chat that is not replying, or the asking chat's own programs.
    pub async fn stop(
        &self,
        caller: &str,
        name: &str,
        pids: &[u32],
        background: bool,
    ) -> Result<String, String> {
        let conversation = self.resolve(name)?;
        let own = conversation == caller;
        let replying = self
            .lock()
            .runs
            .values()
            .any(|r| r.conversation == conversation);
        if replying && is_job(&conversation) {
            return Err(format!(
                "{} still runs: it ends by itself, or when the user stops its workflow's run.",
                capitalized(&self.named(&conversation))
            ));
        }
        if replying && !own {
            return Err(format!(
                "{} is replying now: ask it to hand over what it holds with chat_message and hand_over: true.",
                capitalized(&self.named(&conversation))
            ));
        }
        if background && own {
            return Err("Stop this chat's own background work with its own tools.".into());
        }
        if pids.is_empty() && !background {
            return Err(
                "Name the programs to stop as pc_status lists them, background: true, or both."
                    .into(),
            );
        }
        let left = if pids.is_empty() {
            vec![]
        } else {
            self.left_running()
                .await
                .remove(&conversation)
                .unwrap_or_default()
        };
        let mut chosen = vec![];
        for pid in pids {
            match left.iter().find(|p| p.pid == *pid) {
                Some(program) => chosen.push(program.clone()),
                None => {
                    return Err(format!(
                        "{} left no program {pid} running. {}",
                        capitalized(&self.named(&conversation)),
                        if left.is_empty() {
                            "It left none.".to_string()
                        } else {
                            format!(
                                "Its programs: {}.",
                                left.iter()
                                    .map(|p| format!("{} (program {})", p.name, p.pid))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        }
                    ))
                }
            }
        }
        // A program closes, or ends, with its processes running.
        self.thaw(
            &chosen
                .iter()
                .flat_map(|p| p.processes.clone())
                .collect::<Vec<_>>(),
        );
        let outcomes = programs::stop(chosen).await;
        let has_background = background
            && (self.background)()
                .iter()
                .any(|w| w.conversation == conversation);
        let released = match self.release.get() {
            Some(release) if has_background => release(conversation.clone()).await,
            _ => false,
        };
        // The caller's reservation reports it: the one it holds, or the one it makes next, since
        // a chat clears the computer before it reserves as often as after.
        let stopping = Stopping {
            by: caller.into(),
            conversation: conversation.clone(),
            outcomes: outcomes.clone(),
            background: released,
        };
        let snapshot = {
            let mut state = self.lock();
            match state.queue.iter_mut().find(|r| r.conversation == caller) {
                Some(reservation) => {
                    reservation.stopped.push(stopping);
                    self.settled(&mut state, Instant::now());
                    Some(self.view(&state))
                }
                None => {
                    state.prepared.push(stopping);
                    None
                }
            }
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
        let mut lines = vec![];
        if !outcomes.is_empty() {
            lines.push(format!(
                "{}.",
                outcomes
                    .iter()
                    .map(programs::Stopped::text)
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        if background {
            lines.push(if released {
                "Its background work stopped with its CLI, which starts again with its next reply."
                    .into()
            } else {
                "It runs no background work.".into()
            });
        }
        Ok(lines.join(" "))
    }

    /// Settles the first reservation against what runs now, and returns the window's view when
    /// anything changed.
    fn settled(&self, state: &mut State, now: Instant) -> Option<Snapshot> {
        soon::forget_unreported(state, now);
        if state.queue.is_empty() {
            return None;
        }
        let items = items(state, &(self.background)(), now);
        settle(state, &items, now, self.settings().lull()).then(|| self.view(state))
    }

    /// Starts looking at the computer every `TICK` while a reservation or a build slot needs it.
    fn look(&self) {
        let Some(broker) = self.me.upgrade() else {
            return;
        };
        if std::mem::replace(&mut self.lock().ticking, true) {
            return;
        }
        crate::runtime::spawn(async move {
            loop {
                tokio::time::sleep(TICK).await;
                if !broker.tick().await {
                    break;
                }
            }
        });
    }

    /// Reserves the computer for `conversation`'s reply `run_id`, or brings up to date the
    /// reservation it has. The answer says where it stands.
    #[cfg(test)]
    pub fn reserve<'a>(
        self: &Arc<Self>,
        run_id: &str,
        asker: impl Into<Asker<'a>>,
        purpose: &str,
        minutes: Option<f64>,
    ) -> String {
        self.reserve_scoped(run_id, asker, purpose, minutes, Scope::Computer)
    }

    /// Reserves as `reserve` does, what `scope` names: the computer, or its GPU work alone.
    pub fn reserve_scoped<'a>(
        self: &Arc<Self>,
        run_id: &str,
        asker: impl Into<Asker<'a>>,
        purpose: &str,
        minutes: Option<f64>,
        scope: Scope,
    ) -> String {
        let asker = asker.into();
        let (conversation, agent) = (asker.chat, asker.agent.map(String::from));
        let (text, snapshot) = {
            let mut state = self.lock();
            let now = Instant::now();
            // The same reply reserving again soon after it released: one series, two waits.
            let again = state
                .released
                .get(conversation)
                .filter(|(run, at)| {
                    run == run_id && now.saturating_duration_since(*at) < Duration::from_secs(600)
                })
                .map(|(_, at)| now.saturating_duration_since(*at));
            if let Some(existing) = state
                .queue
                .iter_mut()
                .find(|r| r.conversation == conversation)
            {
                if !purpose.trim().is_empty() {
                    existing.purpose = purpose.trim().into();
                }
                existing.minutes = minutes.or(existing.minutes);
                existing.agent = agent;
                existing.run_id = run_id.into();
                existing.scope = scope;
            } else {
                state.next += 1;
                let id = format!("pc-{}", state.next);
                // What it stopped while it prepared belongs to this reservation.
                let (prepared, rest): (Vec<Stopping>, Vec<Stopping>) =
                    std::mem::take(&mut state.prepared)
                        .into_iter()
                        .partition(|s| s.by == conversation);
                state.prepared = rest;
                state.queue.push(Reservation {
                    id,
                    conversation: conversation.into(),
                    agent,
                    run_id: run_id.into(),
                    purpose: purpose.trim().into(),
                    scope,
                    minutes,
                    asked: now,
                    asked_at: epoch_ms(),
                    first: None,
                    holding: None,
                    lets: Lets::default(),
                    rounds: HashMap::new(),
                    round: 1,
                    age: None,
                    seen: HashMap::new(),
                    ended: HashMap::new(),
                    looked: HashMap::new(),
                    had_opened: false,
                    opened: None,
                    opened_at: None,
                    told: None,
                    own_heard: None,
                    blockers: vec![],
                    others: vec![],
                    refused: 0,
                    refused_calls: HashSet::new(),
                    wanted: HashMap::new(),
                    asks: vec![],
                    stopped: prepared,
                    frozen: vec![],
                    measure: machine::Window::default(),
                    stuck: Stuck::default(),
                });
            }
            soon::forget_unreported(&mut state, now);
            let items = items(&state, &(self.background)(), now);
            settle(&mut state, &items, now, self.settings().lull());
            let mut text = self.standing(&state, conversation, &items);
            // Its answer says whether its window is open, which no message says again.
            if let Some(mine) = state
                .queue
                .first_mut()
                .filter(|r| r.conversation == conversation)
            {
                mine.told = mine.opened;
            }
            if let Some(since) = again {
                text.push_str(&format!(
                    "\nThis reply released the computer {} ago: keep one reservation for a whole series of measured runs, and release it after the last, so the wait for other chats' work is paid once.",
                    duration(since)
                ));
            }
            (text, self.view(&state))
        };
        self.publish(snapshot);
        self.look();
        text
    }

    /// Looks at the computer: tells which of other chats' work is idle while a window waits,
    /// settles the first reservation and measures an open window. Returns whether any
    /// reservation is left to look after.
    async fn tick(self: &Arc<Self>) -> bool {
        let done = |state: &State| {
            state.queue.is_empty()
                && state.slots.is_empty()
                && !state.ceiling.at_work()
                && !ceiling::unknown_runs(state)
                && state.grants.is_empty()
                && state.turns.is_empty()
                && state
                    .lines
                    .values()
                    .all(|line| line.waiting.is_empty() && line.running.is_none())
        };
        // Nothing to read for: what readings found goes with them.
        let stop = |state: &mut State| {
            state.ticking = false;
            state.last = None;
            state.stall_read_at = None;
            state.wsl_machine = None;
            state.silent.clear();
            state.ceiling.unread();
            // Nobody sees any more which window is in front.
            self.jobs.in_front(None, &jobs::Members::default());
        };
        // The window hears that nothing runs any more, which only time may have changed.
        let ends = |mut state: std::sync::MutexGuard<State>| {
            stop(&mut state);
            let old = self.shows_old(&state, Instant::now());
            let snapshot = old.then(|| self.view(&state));
            drop(state);
            if let Some(snapshot) = snapshot {
                self.publish(snapshot);
            }
            false
        };
        let (measuring, waiting, slots, stalls) = {
            let mut state = self.lock();
            if done(&state) {
                return ends(state);
            }
            let now = Instant::now();
            // A turn's holder, whose work `watch_turns` reads every `STALL_READ`.
            let stalls = state
                .turns
                .iter()
                .any(|t| t.granted.is_some() && t.orphaned.is_none())
                && state
                    .stall_read_at
                    .is_none_or(|at| now.saturating_duration_since(at) >= STALL_READ);
            if stalls {
                state.stall_read_at = Some(now);
            }
            let first = state.queue.first();
            (
                first.is_some_and(|r| r.opened.is_some()),
                first.is_some_and(|r| r.opened.is_none()),
                // Builds waiting for a slot, granted work whose end the computer tells, or work of which
                // it tells whether it is heavy.
                !state.slots.is_empty()
                    || !state.grants.is_empty()
                    || state.ceiling.at_work()
                    || ceiling::unknown_runs(&state),
                stalls,
            )
        };
        let reading = if measuring || waiting || slots || stalls {
            let read = *self.read.lock().unwrap_or_else(|e| e.into_inner());
            crate::panics::spawn_blocking(read).await.ok().flatten()
        } else {
            None
        };
        let members = reading.as_ref().map(|_| self.jobs.members());
        let launches = reading.as_ref().map(|_| self.jobs.wsl());
        if let Some(members) = &members {
            let front = jobs::in_front();
            let front = front.and_then(|pid| Some((members.chats.get(&pid)?.as_str(), pid)));
            self.jobs.in_front(front, members);
        }
        let (update, inside, reports, rides, went) = {
            let mut state = self.lock();
            if done(&state) {
                return ends(state);
            }
            let now = Instant::now();
            let replying: HashSet<String> = state
                .runs
                .values()
                .map(|r| r.conversation.clone())
                .collect();
            state
                .idle
                .retain(|conversation, _| replying.contains(conversation));
            if let Some(launches) = &launches {
                state.in_wsl = launches.iter().map(|j| j.conversation.clone()).collect();
            }
            // How busy each chat's work was since the last reading, unless that is too long ago
            // to tell of now.
            let (mut work, mut earlier) = (None, None);
            if let (Some(reading), Some(members)) = (&reading, &members) {
                if let Some((before, then)) = state
                    .last
                    .take()
                    .filter(|(before, _)| reading.at.saturating_duration_since(before.at) <= STALE)
                {
                    let found = machine::work((&before, &then), (reading, members));
                    let time = reading.at.saturating_duration_since(before.at);
                    let wanted = machine::wanted(reading, members);
                    Self::note_threads(&mut state, wanted.as_ref().unwrap_or(&found), time);
                    heard_work(&mut state, false, replying, &found, before.at, reading.at);
                    if let Some(cores) = machine::wsl_cores(&before, reading) {
                        heard_machine(&mut state, cores, before.at, reading.at);
                    }
                    (work, earlier) = (Some(found), Some(before));
                }
                state.last = Some((reading.clone(), members.clone()));
            }
            if let Some((reading, members)) = reading.as_ref().zip(members.as_ref()) {
                state.ceiling.read(reading, members);
                if let Some((work, before)) = work.as_ref().zip(earlier.as_ref()) {
                    let known = ceiling::known(&state, now);
                    let beside = machine::work_beside(before, (reading, members), &known);
                    let runs = state.runs.values().filter(|run| {
                        let mut calls = run.calls.values();
                        calls.any(|call| !call.light && !call.monitor)
                    });
                    let runs = runs.map(|run| run.conversation.clone()).collect();
                    state.ceiling.hears(reading.at, work, &beside, &runs);
                }
            }
            let went = self.let_in(&mut state, now);
            let owners = reading
                .as_ref()
                .zip(members.as_ref())
                .map(|(r, m)| machine::Owners::new(r, m, std::process::id()));
            // Builds waiting for a slot, beside what builds now, and the trains whose turn came.
            let (mut changed, rides) =
                self.grant(&mut state, reading.as_ref(), owners.as_ref(), now);
            // What came first at the gate may wait for something else than a place.
            let more = self.let_in(&mut state, now);
            changed |= went.changed || more.changed || self.shows_old(&state, now);
            if !more.unknown.is_empty() {
                self.told_of_line(more.unknown);
            }
            let went: Vec<String> = went.chats.into_iter().chain(more.chats).collect();
            // The turns: one its reply left, and one whose holder's work stalled.
            let background = if work.is_some() && state.turns.iter().any(|t| t.granted.is_some()) {
                (self.background)()
            } else {
                vec![]
            };
            let (reports, turns_changed) =
                self.watch_turns(&mut state, work.as_ref(), &background, now);
            changed |= turns_changed;
            changed |= wake_holders(&mut state, now);
            if let (Some(reading), Some(owners), Some(launches)) = (reading, owners, &launches) {
                if let Some(first) = state.queue.first_mut().filter(|r| r.opened.is_some()) {
                    let holder = first.conversation.clone();
                    let inside_wsl = launches.iter().any(|j| j.conversation == holder);
                    first.measure.add(reading, &owners, &holder, inside_wsl);
                }
            }
            // Inside WSL, one reading at a time, of the chats there it has to tell of.
            let inside: Vec<jobs::WslJob> = match &launches {
                Some(launches) => {
                    let items = if waiting {
                        items(&state, &(self.background)(), now)
                    } else {
                        vec![]
                    };
                    let wanted = wanted_inside(&state, &items, now);
                    launches
                        .iter()
                        .filter(|j| wanted.contains(&j.conversation))
                        .cloned()
                        .collect()
                }
                None => vec![],
            };
            if !inside.is_empty() {
                state.reading_wsl = true;
                state.read_wsl_at = Some(now);
            }
            let settled = self.settled(&mut state, now);
            // A message wakes a chat that waits, as any change does.
            changed |= self.tell_stuck(&mut state, now);
            let update = match settled {
                Some(snapshot) => Some(snapshot),
                None if changed => Some(self.view(&state)),
                None => None,
            };
            (update, inside, reports, rides, went)
        };
        for report in &reports {
            self.keep(report);
        }
        for chat in &went {
            self.holds_reply(chat);
        }
        self.flush();
        if let Some(snapshot) = update {
            self.publish(snapshot);
        }
        if !inside.is_empty() {
            self.read_wsl(inside);
        }
        self.ride(rides);
        true
    }

    /// Reads inside WSL how busy the work of `launches`' chats is (`programs::wsl_work`), then
    /// settles the first reservation with it.
    fn read_wsl(self: &Arc<Self>, launches: Vec<jobs::WslJob>) {
        let broker = Arc::clone(self);
        crate::runtime::spawn(async move {
            let from = Instant::now();
            let read: HashSet<String> = launches.iter().map(|j| j.conversation.clone()).collect();
            let places: HashSet<String> = launches.iter().map(|j| j.distribution.clone()).collect();
            let (work, silent) = programs::wsl_work(launches).await;
            let update = {
                let mut state = broker.lock();
                state.reading_wsl = false;
                let now = Instant::now();
                heard_inside(&mut state, read, &work, &places, &silent, from, now);
                broker.settled(&mut state, now)
            };
            if let Some(snapshot) = update {
                broker.publish(snapshot);
            }
        });
    }

    /// Ends the reservation of `asker`'s chat and reports on it. A sub-agent ends one another agent of
    /// its chat made only once its window is open, when the others wait for it: until then that one is
    /// in line for it.
    pub fn release<'a>(&self, asker: impl Into<Asker<'a>>) -> Option<Report> {
        let asker = asker.into();
        self.release_where(asker, |_, r| {
            asker.agent.is_none() || r.agent.as_deref() == asker.agent || r.opened.is_some()
        })
    }

    /// What `asker` gives back that names nothing (`pc_release`): what it holds, and only then its
    /// place in line for the computer, which has no name to give it up by. The computer goes before the
    /// names, unless a sub-agent holds a name it asked for itself and the window is another agent's of
    /// its chat, which it may measure in.
    pub fn release_unnamed(&self, asker: Asker) -> Result<String, String> {
        let its = |r: &Reservation| asker.agent.is_none() || r.agent.as_deref() == asker.agent;
        let released = |which: &dyn Fn(usize, &Reservation) -> bool| {
            self.release_where(asker, which).map(|report| report.text)
        };
        released(&|at, r| at == 0 && its(r))
            .or_else(|| self.release_turns(asker, None))
            .or_else(|| released(&|_, r| its(r) || r.opened.is_some()))
            .ok_or_else(|| self.nothing_released(asker))
    }

    /// Ends the reservation of `asker`'s chat, where `which` picks it by its place in line.
    fn release_where(
        &self,
        asker: Asker,
        which: impl Fn(usize, &Reservation) -> bool,
    ) -> Option<Report> {
        let conversation = asker.chat;
        let (report, snapshot) = {
            let mut state = self.lock();
            let mut line = state.queue.iter().enumerate();
            let its = line.position(|(at, r)| r.conversation == conversation && which(at, r));
            let index = its?;
            let run_id = state.queue[index].run_id.clone();
            let report = self.end(&mut state, index, Instant::now(), "release");
            state
                .released
                .insert(conversation.into(), (run_id, Instant::now()));
            self.settled(&mut state, Instant::now());
            (report, self.view(&state))
        };
        self.keep(&report);
        self.publish(snapshot);
        Some(report)
    }

    /// Takes a turn at the named reservation `key` (`named`) for `conversation`'s reply
    /// `run_id`, or brings up to date the turn it has. The answer says where it stands.
    pub fn take_turn<'a>(
        &self,
        run_id: &str,
        asker: impl Into<Asker<'a>>,
        key: &str,
        name: &str,
        landing: bool,
        purpose: &str,
    ) -> String {
        let asker = asker.into();
        let (conversation, agent) = (asker.chat, asker.agent.map(String::from));
        let (text, snapshot) = {
            let mut state = self.lock();
            let now = Instant::now();
            match state
                .turns
                .iter_mut()
                .find(|t| t.conversation == conversation && t.key == key)
            {
                Some(turn) => {
                    turn.purpose = purpose.trim().into();
                    turn.agent = agent;
                    turn.run_id = run_id.into();
                    turn.orphaned = None;
                }
                None => {
                    state.next += 1;
                    let id = format!("turn-{}", state.next);
                    state.turns.push(Turn {
                        id,
                        key: key.into(),
                        name: name.trim().into(),
                        landing,
                        conversation: conversation.into(),
                        agent,
                        run_id: run_id.into(),
                        purpose: purpose.trim().into(),
                        asked: now,
                        asked_at: epoch_ms(),
                        granted: None,
                        granted_at: None,
                        orphaned: None,
                        quiet_since: None,
                        warned: false,
                        told: false,
                        own_heard: false,
                    });
                }
            }
            grant_turns(&mut state.turns, now);
            let text = self.turn_standing(&state, conversation, key);
            // Its answer says whether it holds the turn, which no message says again.
            for turn in &mut state.turns {
                turn.told |=
                    turn.conversation == conversation && turn.key == key && turn.granted.is_some();
            }
            (text, self.view(&state))
        };
        self.publish(snapshot);
        // Its holder is watched, and a turn its reply left ends after a while.
        self.look();
        text
    }

    /// Where `conversation`'s turn at `key` stands.
    fn turn_standing(&self, state: &State, conversation: &str, key: &str) -> String {
        let Some(mine) = state
            .turns
            .iter()
            .find(|t| t.conversation == conversation && t.key == key)
        else {
            return "This chat has no turn at that name.".into();
        };
        let release = release_hint(mine);
        if mine.granted.is_some() {
            return format!(
                "This chat holds {} now: another chat that asks for it waits until you release it with pc_release ({release}), or until a few minutes after this chat's reply ends with no reply of it taking it on. Release it as soon as you are done with it.",
                mine.name
            );
        }
        let same: Vec<&Turn> = state.turns.iter().filter(|t| t.key == key).collect();
        let holder = same[0];
        let before = same
            .iter()
            .position(|t| t.conversation == conversation)
            .unwrap_or_default()
            .saturating_sub(1);
        format!(
            "Asked for {}: {} holds it ({}) since {} ago{}. Call pc_wait: it returns once your turn comes. Meanwhile keep working on what does not need it.",
            mine.name,
            self.named(&holder.conversation),
            holder.purpose,
            duration(holder.granted.map_or(Duration::ZERO, |at| at.elapsed())),
            if before > 0 {
                format!(", and {} before you", plural(before, "chat waits", "chats wait"))
            } else {
                String::new()
            }
        )
    }

    /// Ends the turn of `asker`'s chat at `key`, held or waited for, or with none named every turn
    /// it holds, and reports on each: the text for its agent, or None when there was none. Only its name
    /// gives up a place in line, and a sub-agent that names none gives back only what it asked for itself
    /// (requested 2026-12-26: one released its chat's place in a line of over an hour, told that a turn
    /// it never asked for had come).
    pub fn release_turns<'a>(
        &self,
        asker: impl Into<Asker<'a>>,
        key: Option<&str>,
    ) -> Option<String> {
        let asker = asker.into();
        let (reports, snapshot) = {
            let mut state = self.lock();
            let its = |t: &Turn| asker.agent.is_none() || t.agent.as_deref() == asker.agent;
            let reports = self.end_turns(
                &mut state,
                |t| {
                    t.conversation == asker.chat
                        && match key {
                            Some(key) => t.key == key,
                            None => t.granted.is_some() && its(t),
                        }
                },
                Instant::now(),
                "release",
            );
            if reports.is_empty() {
                return None;
            }
            (reports, self.view(&state))
        };
        for report in &reports {
            self.keep(report);
        }
        self.publish(snapshot);
        Some(
            reports
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// What the agent of `asker` hears that named nothing to release and holds nothing to give back:
    /// what its chat keeps, which only its name gives up.
    fn nothing_released(&self, asker: Asker) -> String {
        let state = self.lock();
        let its = |t: &&Turn| t.conversation == asker.chat;
        let turns = state.turns.iter().filter(its).map(|turn| {
            let stands = match turn.granted {
                Some(_) => "holds",
                None => "is in line for",
            };
            format!("{stands} {} ({})", turn.name, release_hint(turn))
        });
        let turns: Vec<String> = turns.collect();
        let mut kept = vec![];
        if !turns.is_empty() {
            kept.push(format!(
                "this chat {}. Name it to give it up.",
                turns.join(" and ")
            ));
        }
        let of_chat = |r: &&Reservation| r.conversation == asker.chat;
        if let Some(reserved) = state.queue.iter().find(of_chat) {
            kept.push(format!(
                "another agent of this chat reserved the computer ({}), and gives that up itself.",
                reserved.purpose
            ));
        }
        match &kept[..] {
            [] => "This chat holds no reservation.".into(),
            [one] => format!("Released nothing: {one}"),
            [one, rest @ ..] => {
                let rest: Vec<String> = rest.iter().map(|one| capitalized(one)).collect();
                format!("Released nothing: {one} {}", rest.join(" "))
            }
        }
    }

    /// Watches the turns (requested 2026-11-26). One its reply left goes once `TURN_KEEP` passed
    /// with no reply of its chat taking it on. One whose holder runs work that uses no CPU (less
    /// than `machine::IDLE_CORE` by `work`, each chat's work since the last reading) tells the
    /// holder after `STALL_WARN` that its work may have stalled, and after `STALL_RELEASE` goes to
    /// the next chat in line, when one waits. The work watched is a call that builds or runs
    /// (`builds::weight`), else the background work its CLI keeps; a holder waiting in `pc_wait`
    /// runs none. Returns the reports of the turns that ended, and whether anything changed.
    fn watch_turns(
        &self,
        state: &mut State,
        work: Option<&HashMap<String, f64>>,
        background: &[BackgroundWork],
        now: Instant,
    ) -> (Vec<Report>, bool) {
        let mut reports = self.end_turns(
            state,
            |t| {
                t.orphaned
                    .is_some_and(|at| now.saturating_duration_since(at) >= TURN_KEEP)
            },
            now,
            "reply",
        );
        let mut changed = !reports.is_empty();
        let Some(work) = work else {
            return (reports, changed);
        };
        // What each holder runs now that uses no CPU, and how many chats wait for its name. A turn
        // its reply left ends by itself; a chat inside WSL, or a command that goes there, works where
        // this computer's readings do not see.
        let watched: Vec<(usize, Option<String>, usize)> = state
            .turns
            .iter()
            .enumerate()
            .filter(|(_, turn)| {
                turn.granted.is_some()
                    && turn.orphaned.is_none()
                    && !state.in_wsl.contains(&turn.conversation)
                    // A train's script is stopped once it runs `train::LONGEST`.
                    && !turn.conversation.starts_with(train::PREFIX)
            })
            .map(|(index, turn)| {
                let holder = turn.conversation.as_str();
                let mut grants = state.grants.iter().filter(|grant| !grant.ended);
                let inside = grants.any(|grant| grant.in_wsl && grant.conversation == holder);
                let waits_here = state
                    .waits
                    .iter()
                    .any(|w| w.conversation == holder && w.until.is_none())
                    || state
                        .slots
                        .iter()
                        .any(|w| w.conversation == holder && w.granted.is_none())
                    || state.ceiling.keeps_back(holder);
                let quiet = !waits_here
                    && !inside
                    && work
                        .get(holder)
                        .is_some_and(|cores| *cores < machine::IDLE_CORE);
                let running = quiet
                    .then(|| {
                        state
                            .runs
                            .values()
                            .filter(|r| r.conversation == holder)
                            .flat_map(|r| r.calls.values())
                            .find(|c| c.weight.is_some())
                            .map(|c| c.label.clone())
                            .or_else(|| {
                                background
                                    .iter()
                                    .find(|b| b.conversation == holder)
                                    .map(|b| b.label.clone())
                            })
                    })
                    .flatten();
                let others = state
                    .turns
                    .iter()
                    .filter(|t| t.key == turn.key && t.granted.is_none())
                    .count();
                (index, running, others)
            })
            .collect();
        let mut stalled = vec![];
        for (index, running, others) in watched {
            let turn = &mut state.turns[index];
            let Some(label) = running else {
                changed |= turn.warned;
                turn.quiet_since = None;
                turn.warned = false;
                continue;
            };
            let quiet = now.saturating_duration_since(*turn.quiet_since.get_or_insert(now));
            if quiet >= STALL_RELEASE && others > 0 {
                stalled.push((
                    turn.id.clone(),
                    turn.conversation.clone(),
                    turn.name.clone(),
                    label,
                    quiet,
                    others,
                ));
            } else if quiet >= STALL_WARN && !turn.warned {
                turn.warned = true;
                changed = true;
                let text = format!(
                    "this chat holds {} ({}), and the work it runs ({label}) has used no CPU for {}: it may have stalled. Check it and end it if it hung, or release the turn with pc_release ({}) if you cannot go on soon{}. Once that work has used no CPU for {}, the turn goes to the next chat in line, if one waits.",
                    turn.name,
                    turn.purpose,
                    duration(quiet),
                    release_hint(turn),
                    if others > 0 {
                        format!(": {} for it", plural(others, "chat waits", "chats wait"))
                    } else {
                        String::new()
                    },
                    duration(STALL_RELEASE)
                );
                let told = Message::notice(&turn.conversation, text);
                state.messages.push(told);
            }
        }
        if !stalled.is_empty() {
            changed = true;
            let ids: HashSet<String> = stalled.iter().map(|s| s.0.clone()).collect();
            reports.extend(self.end_turns(state, |t| ids.contains(&t.id), now, "stalled"));
            for (_, holder, name, label, quiet, others) in stalled {
                let text = format!(
                    "{name} went to the next chat in line: this chat held it while the work it ran ({label}) used no CPU for {}, and {} for it. End that work if it hung, and ask for the turn again with pc_reserve when you need it.",
                    duration(quiet),
                    plural(others, "chat waited", "chats waited")
                );
                state.messages.push(Message::notice(&holder, text));
            }
        }
        (reports, changed)
    }

    /// Takes the turns `ended` picks out of line, gives their names to the next in line, and
    /// reports on each.
    fn end_turns(
        &self,
        state: &mut State,
        ended: impl Fn(&Turn) -> bool,
        now: Instant,
        by: &str,
    ) -> Vec<Report> {
        let (gone, kept): (Vec<Turn>, Vec<Turn>) = std::mem::take(&mut state.turns)
            .into_iter()
            .partition(ended);
        state.turns = kept;
        grant_turns(&mut state.turns, now);
        gone.iter()
            .map(|turn| {
                let next = state
                    .turns
                    .iter()
                    .find(|t| t.key == turn.key && t.granted.is_some());
                let waiting = state
                    .turns
                    .iter()
                    .filter(|t| t.key == turn.key && t.granted.is_none())
                    .count();
                let waited = turn
                    .granted
                    .unwrap_or(now)
                    .saturating_duration_since(turn.asked);
                let held = turn.granted.map(|at| now.saturating_duration_since(at));
                let text = match held {
                    Some(held) => format!(
                        "Released {} ({}){}: this chat held it {}{}. {}",
                        turn.name,
                        turn.purpose,
                        match by {
                            "reply" => format!(
                                " {} after the reply that took it ended, when no reply of this chat took it on",
                                duration(TURN_KEEP)
                            ),
                            "stalled" => " while the work this chat ran used no CPU".into(),
                            "closed" => " when this chat was closed".into(),
                            _ => String::new(),
                        },
                        duration(held),
                        if waited >= Duration::from_secs(1) {
                            format!(", after waiting {} for its turn", duration(waited))
                        } else {
                            String::new()
                        },
                        match (next, waiting) {
                            (None, _) => "Nobody waits for it.".to_string(),
                            (Some(next), 0) => format!(
                                "{} has it now.",
                                capitalized(&self.named(&next.conversation))
                            ),
                            (Some(next), _) => format!(
                                "{} has it now, and {} after it.",
                                capitalized(&self.named(&next.conversation)),
                                plural(waiting, "chat waits", "chats wait")
                            ),
                        }
                    ),
                    None => format!(
                        "Left the line for {} ({}) after {}, before its turn came.",
                        turn.name,
                        turn.purpose,
                        duration(waited)
                    ),
                };
                Report {
                    text,
                    record: json!({
                        "kind": "turn",
                        "id": turn.id,
                        "conversationId": turn.conversation,
                        "name": turn.name,
                        "landing": turn.landing,
                        "purpose": turn.purpose,
                        "askedAt": turn.asked_at,
                        "grantedAt": turn.granted_at,
                        "endedAt": epoch_ms(),
                        "endedBy": by,
                        "waitedMs": ms(waited),
                        "heldMs": held.map(ms),
                        "waiting": waiting + usize::from(next.is_some()),
                    }),
                }
            })
            .collect()
    }

    /// Takes reservation `index` out of line and reports on it.
    fn end(&self, state: &mut State, index: usize, now: Instant, by: &str) -> Report {
        let mut reservation = state.queue.remove(index);
        for span in reservation
            .blockers
            .iter_mut()
            .chain(reservation.others.iter_mut())
            .filter(|s| s.until.is_none())
        {
            span.until = Some(now);
        }
        let report = self.report(&reservation, &state.waits, now, by);
        // What waited for its window runs again, heavy work once there is a place for it.
        let mut chats = self.window_closed(state, std::mem::take(&mut reservation.frozen));
        chats.extend(self.let_in(state, now).chats);
        self.save_frozen(state);
        if !chats.is_empty() {
            self.told_of_line(chats);
        }
        // What it asked others to hand over ends with it.
        let holder = reservation.conversation.as_str();
        state
            .messages
            .retain(|m| !(m.hand_over && m.from.as_deref() == Some(holder)));
        for ask in reservation
            .asks
            .iter()
            .filter(|a| a.ended.is_none() && a.read.is_some() && !a.closing)
        {
            let text = format!(
                "{} no longer needs you to hand over: its measurement ended.",
                capitalized(&self.named(holder))
            );
            state
                .messages
                .push(Message::notice(&ask.conversation, text));
        }
        // Waits that ended before every reservation still in line began report nothing more.
        let oldest = state.queue.iter().map(|r| r.asked).min();
        state
            .waits
            .retain(|w| w.until.is_none() || oldest.is_some_and(|o| w.until > Some(o)));
        report
    }

    /// `gate_in` for a command that names no folder.
    #[cfg(test)]
    pub fn gate(
        &self,
        conversation: &str,
        command: &str,
        call: Option<&str>,
        wait: &str,
    ) -> Option<String> {
        self.gate_in(conversation, command, &[], call, wait)
    }

    /// Whether a command `conversation`'s own agent wants to start must wait: the reason to give, or
    /// None. It runs in the first of `folders` this computer reads. `call` is the tool activity identity
    /// of the call asking, which then never ran, and `wait` the name the asking agent calls `pc_wait` by.
    pub fn gate_in(
        &self,
        conversation: &str,
        command: &str,
        folders: &[&Path],
        call: Option<&str>,
        wait: &str,
    ) -> Option<String> {
        let start = Start {
            asker: conversation.into(),
            command,
            folders,
            call,
            wait,
            awaited: false,
        };
        self.start(&start).map(|refusal| refusal.reason)
    }

    /// Whether the command `start` names must wait, and why; None once it may start, which then
    /// holds what it was granted.
    pub fn start(&self, start: &Start) -> Option<Refusal> {
        let conversation = start.asker.chat;
        let own = light::own(start.command);
        let landing = landing_in(&self.lock().turns, conversation);
        let steps = !light::is_light(&own) && light::is_landing_light(&own);
        let light = light::is_light(&own) || (landing && steps);
        let renders = !light && builds::renders(&own);
        let weight = (!light).then(|| builds::weight(&own)).flatten();
        // What a project's own script does its name alone tells where nothing tells of its programs.
        let in_wsl = builds::into_wsl(&own);
        let blind = || in_wsl || self.unseen(conversation);
        let heavy = || ceiling::says(&own, false) || (ceiling::says(&own, true) && blind());
        let heavy = !light && weight.is_none() && heavy();
        let weight = weight.or(heavy.then_some(builds::Weight::Heavy));
        if weight.is_some() {
            self.knows_whose(conversation);
        }
        let timed = weight.and_then(|_| Timed::of(&own, start.folders));
        let load = match light {
            true => Load::Light,
            false => self.load(&own, timed.as_ref(), start.awaited),
        };
        let work = weight.map(|weight| Weighed {
            weight,
            names: ceiling::starts(&own),
            in_wsl: in_wsl && !self.unseen(conversation),
            renders,
            load,
            kind: (weight == builds::Weight::Build)
                .then(|| build_kind(&own, start.folders))
                .flatten(),
            pace: timed.as_ref().and_then(Timed::kind),
        });
        loop {
            let asked = || command_label(&own);
            // A build or a run counts as it begins (`begins`), once it has its slot.
            let begins = weight.is_none().then_some(|| Call::of(&own, None));
            if let Some(mut reason) = self.hold(
                start.asker,
                load,
                renders,
                Asked::Command,
                start.call,
                start.wait,
                asked,
                begins,
            ) {
                if steps {
                    reason.push_str(LANDING_STEPS);
                }
                self.turned_away(start.asker, load, weight, renders);
                return Some(Refusal {
                    reason,
                    place: None,
                });
            }
            let answer = match &work {
                Some(work) => self.slot(start, &own, work),
                None => Ok(None),
            };
            match answer {
                Ok(refused) => {
                    match &refused {
                        Some(_) => self.turned_away(start.asker, load, weight, renders),
                        None if !light => self.went_ahead(start.asker, load, weight, renders),
                        // Git's landing step, which was turned back before its chat held the turn.
                        None if steps => {
                            let load = self.load(&own, None, start.awaited);
                            self.went_ahead(start.asker, load, None, false);
                        }
                        None => {}
                    }
                    return refused;
                }
                // It opened its window meanwhile, beside which this build would have begun.
                Err(HeldNow) => continue,
            }
        }
    }

    /// Waits until a slot or room is kept for the place `place` in line, or until `most` has passed:
    /// the gate holds the place's call meanwhile. A measurement that begins to hold it ends the wait
    /// as well, for its agent to hear of that. Returns whether that place is still there, which goes
    /// with its chat's reply.
    pub async fn room(&self, place: u64, most: Duration) -> bool {
        let mut changes = self.version.subscribe();
        let until = tokio::time::Instant::now() + most;
        loop {
            {
                let state = self.lock();
                let Some(wait) = state.slots.iter().find(|w| w.id == place) else {
                    return false;
                };
                let first = state.queue.first();
                if wait.granted.is_some() || first.is_some_and(|r| r.holds_place(wait)) {
                    return true;
                }
            }
            tokio::select! {
                changed = changes.changed() => if changed.is_err() { return true },
                _ = tokio::time::sleep_until(until) => return true,
            }
        }
    }

    /// The gate `holds` the call that waits at `place` in line, or turned it back, whose agent comes again with
    /// another.
    pub fn at_gate(&self, place: u64, holds: bool) {
        let mut state = self.lock();
        if let Some(wait) = state.slots.iter_mut().find(|w| w.id == place) {
            wait.at_gate = holds;
        }
    }

    /// The gate's question about the call held at `place` in line was given up: its place goes to the
    /// next. One that `runs` all the same, as Codex runs the command of a hook that took too long,
    /// counts as running from now on, or from when its CLI reports it.
    pub fn give_up(&self, place: u64, runs: bool) {
        let snapshot = {
            let mut state = self.lock();
            let at = state.slots.iter().position(|w| w.id == place);
            at.map(|at| {
                let wait = state.slots.remove(at);
                slot_wait_ended(&mut state, &wait, "stopped");
                let who = (wait.conversation.clone(), wait.agent.clone());
                awaits::no_longer(&mut state, who, |one| one.weight == Some(wait.weight));
                if let Some(held) = wait.held.filter(|_| runs) {
                    state.refused.remove(&held.id);
                    report_begun(&mut state, &wait.conversation, &held.id, held.reported);
                }
                self.view(&state)
            })
        };
        self.flush();
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
            self.regrant();
        }
    }

    /// What a run of kind `signature` needs free to start (`builds::run_need`), from what runs of
    /// its kind took at their most.
    fn need(state: &State, signature: Option<&str>) -> u64 {
        builds::run_need(
            signature
                .and_then(|kind| state.peaks.get(kind))
                .map_or(&[][..], Vec::as_slice),
        )
    }

    /// Whether the build or run `start` names, whose agent wrote it as `command`, waits
    /// (`builds`): the reason to give, or None. A slot kept for its agent is its work's; otherwise
    /// builds take their turns first come first served, and one starts once what builds of its kind
    /// usually take is free beside what the work under way may still take (`fit`). A build of a few files
    /// or a run needs room of its own only. All of it takes a place among the heavy work here besides
    /// (`ceiling`), and tests and checks nothing else. What starts is granted its memory, held until it ends.
    fn slot(
        &self,
        start: &Start,
        command: &str,
        work: &Weighed,
    ) -> Result<Option<Refusal>, HeldNow> {
        let (asker, call, wait) = (start.asker, start.call, start.wait);
        let (weight, renders) = (work.weight, work.renders);
        // Only a build or a run goes by what is free.
        let sized = weight != builds::Weight::Heavy;
        let reading = sized.then(|| self.read()).flatten();
        let members = reading.as_ref().map(|_| self.jobs.members());
        let owners = reading
            .as_ref()
            .zip(members.as_ref())
            .map(|(r, m)| machine::Owners::new(r, m, std::process::id()));
        // What the chat's processes use as its work begins, from which what the work takes counts.
        let base = reading
            .as_ref()
            .zip(owners.as_ref())
            .map(|(r, o)| chat_memory(r, o, |c| c == asker.chat))
            .map(|used| used.get(asker.chat).copied().unwrap_or(0));
        let held_now = |state: &State| {
            let first = state.queue.first();
            first.is_some_and(|r| r.holds(asker.chat, renders, work.load))
        };
        let (refusal, snapshot) = {
            let mut state = self.lock();
            if held_now(&state) {
                return Err(HeldNow);
            }
            let now = Instant::now();
            let mine = place_of(&state, asker, weight, call, command);
            let own_place = mine.map(|at| state.slots[at].id);
            // A slot kept for its agent is its work's, sized for what it runs now: it may be another
            // build than the one it waited with, whose kind would learn what this one takes.
            let keeps = mine.is_some_and(|at| state.slots[at].granted.is_some());
            let by_user = keeps && mine.is_some_and(|at| state.slots[at].by_user);
            // What this agent's last work held is free for its next, however lately that began. A
            // build it left in the background may compile on.
            let left = left_running(&state);
            self.end_grants(&mut state, |g| g.of(asker) && g.ended && !g.is_of(&left));
            let build = weight == builds::Weight::Build;
            let running = running_builds(&state, reading.as_ref().zip(owners.as_ref()), call);
            let mut room = Self::finds(&state, reading.as_ref(), owners.as_ref(), running.len());
            let others = |w: &&SlotWait| w.keeps_memory() && Some(w.id) != own_place;
            let kept: Vec<&SlotWait> = state.slots.iter().filter(others).collect();
            for kept in &kept {
                room.takes(&kept.takes(), kept.weight == builds::Weight::Build);
            }
            // A build waits behind the builds in line, but those a measurement holds until it ends,
            // as one of its own chat's beside its open window; other work only for room.
            let first = state.queue.first();
            let held = |w: &&SlotWait| first.is_some_and(|r| r.holds_place(w));
            // The chat whose window waits for theirs goes before them.
            let goes_first = first.is_some_and(|r| r.goes_first(asker.chat));
            let turn = ceiling::turn(&state, asker.chat, own_place, now);
            let ahead = if build && !goes_first && !keeps {
                let line = ceiling::all_in_line(&state, now).into_iter();
                line.take_while(|(other, _)| *other < turn)
                    .filter_map(|(_, one)| match one {
                        ceiling::InLine::Slot(at) => Some(&state.slots[at]),
                        ceiling::InLine::Held(_) => None,
                    })
                    .filter(|w| w.weight == builds::Weight::Build && !held(w))
                    .count()
            } else {
                0
            };
            let free = reading.as_ref().map(machine::Reading::free);
            let available = room.free(0);
            // Other agents' work holding memory that may soon free, which a build short of room
            // for two compilers waits a while for.
            let others_hold = state.grants.iter().any(|g| g.sized() && !g.of(asker))
                || kept.iter().any(|w| !w.of(asker));
            let since = state.last_build.map(|at| now.saturating_duration_since(at));
            // A run's kind, or a build's in its repository, whose last ones tell what it takes.
            let signature = match weight {
                builds::Weight::Run => builds::signature(command),
                builds::Weight::Build => work.kind.clone(),
                builds::Weight::Light | builds::Weight::Heavy => None,
            };
            let usual = Self::usual(&state, signature.as_deref()).filter(|_| build);
            let need = match (weight, &usual) {
                (_, Some(usual)) => usual.need(),
                (builds::Weight::Build, None) => builds::BESIDE_FREE,
                (builds::Weight::Light, None) => builds::LIGHT_FREE,
                (builds::Weight::Run, None) => Self::need(&state, signature.as_deref()),
                (builds::Weight::Heavy, None) => 0,
            };
            let bytes = usual.map_or_else(
                || builds::grant(weight, available, need),
                |usual| usual.bytes,
            );
            let waited = mine.map_or(Duration::ZERO, |at| state.slots[at].waited(now));
            let stood = mine.map(|at| now.saturating_duration_since(state.slots[at].since));
            let stood = stood.unwrap_or_default();
            let short = usual.and_then(|usual| room.short_of(&usual));
            // Of one a slot is kept for, only what was free may be gone since.
            let fits = match &usual {
                Some(_) if keeps => !matches!(short, Some(Short::Memory | Short::Kept)),
                Some(_) => short.is_none(),
                None if keeps => build || room.admits(weight, since, need),
                None => room.admits(weight, since, need),
            };
            // Whether there is a place for it among the heavy work here.
            let crowded = match keeps {
                true if !ceiling::leaves_enough(&state, own_place, now) => Some(ceiling::FREE),
                // Its user may have let fewer run since.
                true => ceiling::too_many(&state, now).then_some(ceiling::BUSY),
                false => ceiling::waits(&state, turn, now),
            };
            let admitted = by_user || (ahead == 0 && fits && crowded.is_none());
            let few = admitted
                && !keeps
                && build
                && usual.is_none()
                && builds::waits_for_more(bytes, others_hold, waited);
            if admitted && !few {
                let held = mine.and_then(|at| {
                    let wait = state.slots.remove(at);
                    slot_wait_ended(&mut state, &wait, "started");
                    wait.held
                });
                // What a build of a measured kind takes is known: none waits for it to grow.
                if build && usual.is_none() {
                    state.last_build = Some(now);
                }
                let granting = Granting {
                    weight,
                    names: work.names.clone(),
                    in_wsl: work.in_wsl,
                    bytes,
                    usual: Usual::granted(weight, bytes, usual),
                    waited,
                    stood,
                    signature,
                    pace: work.pace.clone(),
                    base,
                };
                self.begins(&mut state, start, command, held, granting, now);
                soon::note_takes(&mut state, start.call, work.load);
                let snapshot = self.view(&state);
                drop(state);
                self.flush();
                self.publish(snapshot);
                self.look();
                return Ok(None);
            }
            // It never ran, though Claude Code reported it as started, its description with it. One
            // the gate held so far keeps what it was reported as.
            let reported = refused_call(&mut state, call);
            let label = reported
                .as_ref()
                .map(|(_, refused)| refused.label.clone())
                .filter(|reported| reported.contains('`'))
                .or_else(|| {
                    let wait = &state.slots[mine?];
                    let same = wait
                        .held
                        .as_ref()
                        .is_some_and(|h| Some(h.id.as_str()) == call);
                    same.then(|| wait.label.clone())
                })
                .unwrap_or_else(|| command_label(command));
            // What the work started before it may still take, which is not free.
            let held = free
                .zip(available)
                .map_or(0, |(free, available)| free.saturating_sub(available));
            let beside = if held > 0 {
                format!(
                    " beside the {} the work under way may still take",
                    machine::bytes(held)
                )
            } else {
                String::new()
            };
            let free_now = machine::bytes(available.unwrap_or_default());
            let waits_for = room.why(short);
            let (code, why) = if let Some(why) = crowded.filter(|_| ahead == 0 && fits) {
                (
                    why,
                    match why {
                        ceiling::FREE => format!(
                            "{} of RAM is free, and {} stays free for the user",
                            machine::bytes(ceiling::memory_free(&state).unwrap_or_default()),
                            machine::bytes(state.bounds.keep)
                        ),
                        ceiling::BUSY => format!(
                            "as many heavy commands of chats run as may at once ({})",
                            state.bounds.most
                        ),
                        _ => "other heavy work goes before it".into(),
                    },
                )
            } else if ahead > 0 {
                (
                    "line",
                    format!(
                        "{} {} before it",
                        plural(ahead, "build waits", "builds wait"),
                        if ahead == 1 {
                            "its turn"
                        } else {
                            "their turns"
                        }
                    ),
                )
            } else if few {
                let compilers = (bytes / builds::COMPILER).max(1) as usize;
                (
                    "compilers",
                    format!(
                        "it would start with memory for {} ({free_now} free{beside}), so it waits up to {} since it first asked for room for two, then starts with what there is",
                        plural(compilers, "compiler", "compilers"),
                        duration(builds::FEW_WAIT)
                    ),
                )
            } else if build && waits_for == "slots" {
                (
                    waits_for,
                    format!(
                        "this computer, whose memory cannot be read, runs {} at once (one for each eight cores)",
                        plural(builds::slots(room.cores), "build", "builds")
                    ),
                )
            } else if let (Some(Short::Processor { threads }), Some(usual)) = (short, &usual) {
                let whole = |thousandths: u64| (thousandths as f64 / 1000.0).round().max(1.0);
                (
                    waits_for,
                    format!(
                        "the builds under way usually want {} processor threads, of which this computer has {}, and one like it {}",
                        whole(threads),
                        room.cores,
                        whole(usual.threads)
                    ),
                )
            } else if build && room.out_of_ram() {
                (
                    waits_for,
                    format!(
                        "the work under way leaves {} of RAM",
                        machine::bytes(room.ram.unwrap_or_default())
                    ),
                )
            } else if let (Some(Short::Kept), Some(usual)) = (short, &usual) {
                (
                    waits_for,
                    format!(
                        "builds like it usually hold {}, the work under way leaves {} of RAM, and {} stays free for the user",
                        machine::bytes(usual.bytes),
                        machine::bytes(room.ram.unwrap_or_default()),
                        machine::bytes(room.keep)
                    ),
                )
            } else if let (Some(usual), Some(kind)) = (&usual, &signature) {
                (
                    waits_for,
                    format!(
                        "builds like it (`{kind}`) usually hold {} and may need {} of free memory, and {free_now} is free{beside}",
                        machine::bytes(usual.bytes),
                        machine::bytes(need)
                    ),
                )
            } else if build && waits_for == "memory" {
                (
                    waits_for,
                    format!(
                        "a build beside them needs {} of free memory (commit) and {free_now} is free{beside}",
                        machine::bytes(builds::BESIDE_FREE)
                    ),
                )
            } else if build {
                (
                    waits_for,
                    format!(
                        "the last build started {} ago and is still taking its memory",
                        duration(since.unwrap_or_default())
                    ),
                )
            } else {
                (
                    "room",
                    format!(
                        "a {} needs {} of free memory (commit){} and {free_now} is free{beside}",
                        weight.what(),
                        machine::bytes(need),
                        match (&signature, weight) {
                            (Some(kind), builds::Weight::Run)
                                if state.peaks.contains_key(kind.as_str()) =>
                                format!(
                                    ", from what runs of its kind (`{kind}`) took at their most"
                                ),
                            _ => String::new(),
                        }
                    ),
                )
            };
            let call = call.map(|id| HeldCall {
                id: id.into(),
                reported,
            });
            let place = match mine {
                Some(at) => {
                    let waiting = &mut state.slots[at];
                    // What was kept for it is not free any more: it waits on in its place.
                    if waiting.granted.take().is_some() {
                        (waiting.bytes, waiting.told) = (0, false);
                    }
                    waiting.at_gate = false;
                    waiting.command = command.into();
                    waiting.why = code;
                    waiting.renders = renders;
                    waiting.load = work.load;
                    waiting.need = need;
                    waiting.usual = usual;
                    waiting.signature = signature.clone();
                    waiting.label = label;
                    // The call it held before, asked again, was reported then.
                    let same = matches!((&waiting.held, &call), (Some(a), Some(b)) if a.id == b.id);
                    if !same {
                        waiting.held = call;
                    }
                    waiting.id
                }
                None => {
                    state.next += 1;
                    let id = state.next;
                    state.slots.push(SlotWait {
                        id,
                        conversation: asker.chat.into(),
                        agent: asker.agent.map(String::from),
                        held: call,
                        command: command.into(),
                        at_gate: false,
                        label,
                        weight,
                        renders,
                        load: work.load,
                        since: now,
                        since_at: epoch_ms(),
                        granted: None,
                        bytes: 0,
                        by_user: false,
                        need,
                        signature: signature.clone(),
                        usual,
                        why: code,
                        told: false,
                    });
                    id
                }
            };
            if sized {
                note_builds(&mut state, &running, room.shown());
            }
            let list = running
                .iter()
                .map(|build| match &build.conversation {
                    Some(chat) => format!("{}: {}", self.chat(chat), build.label),
                    None => build.label.clone(),
                })
                .collect::<Vec<_>>();
            let builds_now = format!(
                "{} on this computer now{}",
                match room.builds {
                    0 => "no build runs".to_string(),
                    builds => plural(builds, "build runs", "builds run"),
                },
                if list.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", list.join("; "))
                }
            );
            let reason = if weight == builds::Weight::Heavy {
                format!(
                    "This command did not start: {why}. Call {wait}, which returns once there is a place for it, then run the same command again. Meanwhile keep working on what does not need it."
                )
            } else if weight == builds::Weight::Run {
                format!(
                    "This run did not start: {builds_now}, and {why}. Call {wait}, which returns once there is room for it, then run the same command again. Meanwhile keep working on what does not need it."
                )
            } else {
                format!(
                    "This build did not run: {builds_now}, and {why}. Call {wait}, which returns once a build slot is free for it, then run the same command again. Meanwhile keep working on what does not need the build."
                )
            };
            (
                Refusal {
                    reason,
                    place: Some(place),
                },
                self.view(&state),
            )
        };
        self.publish(snapshot);
        self.look();
        Ok(Some(refusal))
    }

    /// The work of `start`, whose agent wrote it as `command`, begins now with what `granting` says.
    /// A call the gate held until there was room for it, `held`, counts as running from here on.
    fn begins(
        &self,
        state: &mut State,
        start: &Start,
        command: &str,
        held: Option<HeldCall>,
        granting: Granting,
        now: Instant,
    ) {
        if let Some(call) = start.call {
            state.refused.remove(call);
            let reported = held.filter(|h| h.id == call).and_then(|h| h.reported);
            report_begun(state, start.asker.chat, call, reported);
        }
        let weight = granting.weight;
        self.hold_grant(state, start.asker, granting, now);
        name_grant(state, start.call, command);
        let begins = || Call::of(command, Some(weight));
        soon::count(state, start.asker, start.call, begins);
    }

    /// Holds memory for `asker`'s work that starts now, and tells its build script (the chat's
    /// `AGENT_STUDIO_PC_GRANT` file, `grant_file`).
    fn hold_grant(&self, state: &mut State, asker: Asker, granting: Granting, now: Instant) {
        // What this agent's earlier work held ends here, its peak kept, unless that work goes on in
        // the background; another agent of the chat holds its own.
        let on: HashSet<String> = state
            .runs
            .values()
            .flat_map(|run| run.calls.keys())
            .chain(state.left.iter().map(|left| &left.id))
            .cloned()
            .collect();
        self.end_grants(state, |g| {
            let over = match (&g.call, &g.asked) {
                (Some(call), _) => !on.contains(call),
                // Its CLI reports it a moment after the gate let it start, as Codex does: two of one
                // agent's may start together.
                (None, asked) => g.ended || asked.is_none(),
            };
            g.of(asker) && over
        });
        state.next += 1;
        let id = state.next;
        let Granting {
            weight,
            names,
            in_wsl,
            bytes,
            usual,
            waited,
            stood,
            signature,
            pace,
            mut base,
        } = granting;
        let mut alone = true;
        for grant in state.grants.iter_mut() {
            if grant.conversation == asker.chat {
                grant.alone = false;
                alone = false;
                // What its other agents' work uses is theirs, and gone from its chat once it ends:
                // counted as this one's base, it would hide what this one takes.
                base = base
                    .zip(grant.base)
                    .map(|(now, then)| now.min(then))
                    .or(base);
            }
        }
        state.grants.push(Grant {
            id,
            conversation: asker.chat.into(),
            agent: asker.agent.map(String::from),
            alone,
            top: None,
            names,
            command: String::new(),
            sure: false,
            in_wsl,
            weight,
            bytes,
            usual,
            used: Use::default(),
            at: now,
            at_ms: epoch_ms(),
            waited,
            stood,
            asked: None,
            call: None,
            ended: false,
            train: asker.chat.starts_with(train::PREFIX),
            compiled: false,
            signature,
            base,
            peak: 0,
            pace,
            label: None,
        });
        if weight != builds::Weight::Heavy {
            self.write_grant(state, asker.chat);
        }
    }

    /// Writes what memory `chat`'s newest work was granted where its build scripts read it
    /// (`grant_file`), and takes that file away once the chat's work holds nothing.
    fn write_grant(&self, state: &State, chat: &str) {
        let Some(folder) = self.grants_folder() else {
            return;
        };
        let file = folder.join(format!("{}.json", file_safe(chat)));
        let own = |g: &&Grant| g.conversation == chat && g.sized();
        let Some(grant) = state.grants.iter().rfind(own) else {
            let _ = std::fs::remove_file(file);
            return;
        };
        let record = json!({
            "bytes": grant.bytes,
            "weight": grant.weight.name(),
            "grantedAt": grant.at_ms,
        });
        // Whole at any moment, since a build's script may be reading it: but for one that lets nobody replace it
        // meanwhile.
        let (record, whole) = (record.to_string(), file.with_extension("json.partial"));
        let _ = std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&whole, &record))
            .and_then(|()| std::fs::rename(&whole, &file))
            .or_else(|_| std::fs::write(&file, &record));
    }

    /// Lets go of the grants whose work ended: its call ended, or went with the reply that reported
    /// it and was not left running (`Left`), or never started within `GRANT`, and the chat's
    /// compilers stopped (a build a command left in the background runs on after it) unless they may
    /// be those of other work of the chat. One whose compilers were never seen had `builds::RAMP`
    /// to start them: a build that compiled and ended held its memory that long too until
    /// 2026-12-24, though half of them take less. Returns whether any ended.
    fn settle_grants(
        &self,
        state: &mut State,
        reading: Option<&machine::Reading>,
        owners: Option<&machine::Owners>,
        now: Instant,
    ) -> bool {
        if state.grants.is_empty() {
            return false;
        }
        let compiling: HashSet<String> = reading
            .zip(owners)
            .map(|(reading, owners)| {
                builds::compiling(reading, owners)
                    .into_iter()
                    .filter_map(|build| match build.owner {
                        machine::Owner::Chat(chat) => Some(chat),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        // What the chats of runs and builds of a kind use now, from which each one's peak counts.
        let used = reading.zip(owners).map(|(reading, owners)| {
            chat_memory(reading, owners, |chat| {
                state
                    .grants
                    .iter()
                    .any(|grant| grant.conversation == chat && grant.signature.is_some())
            })
        });
        for grant in state.grants.iter_mut() {
            grant.compiled |= compiling.contains(&grant.conversation);
            if let (Some(used), Some(_)) = (&used, &grant.signature) {
                let now_used = used.get(&grant.conversation).copied().unwrap_or(0);
                let base = *grant.base.get_or_insert(now_used);
                let taken = now_used.saturating_sub(base);
                grant.peak = grant.peak.max(taken);
                grant.used.reads(taken, now);
            }
        }
        let calls: HashSet<&str> = state
            .runs
            .values()
            .flat_map(|run| run.calls.keys())
            .chain(state.left.iter().map(|left| &left.id))
            .map(String::as_str)
            .collect();
        let age = |grant: &Grant| now.saturating_duration_since(grant.at);
        // A train's grant is its build's, however long the train takes to start it.
        let done = |grant: &Grant| {
            if grant.train {
                grant.ended || grant.compiled
            } else {
                grant.ended
                    || match &grant.call {
                        Some(call) => !calls.contains(call.as_str()),
                        None => age(grant) >= GRANT,
                    }
            }
        };
        let goes_on: HashSet<&str> = state
            .grants
            .iter()
            .filter(|grant| !done(grant))
            .map(|grant| grant.conversation.as_str())
            .collect();
        let left = left_running(state);
        let ended: HashSet<u64> = state
            .grants
            .iter()
            .filter(|grant| {
                let chat = grant.conversation.as_str();
                // Its chat's compilers may be those of other work of it, unless it was left running.
                let others = goes_on.contains(chat) && !grant.is_of(&left);
                let heavy = grant.weight == builds::Weight::Heavy;
                done(grant)
                    && (heavy || grant.compiled || age(grant) >= builds::RAMP)
                    && (!compiling.contains(chat) || others)
            })
            .map(|grant| grant.id)
            .collect();
        self.end_grants(state, |grant| ended.contains(&grant.id))
    }

    /// Lets go of the grants `over` picks, and returns whether there were any.
    fn end_grants(&self, state: &mut State, over: impl Fn(&Grant) -> bool) -> bool {
        let (gone, kept): (Vec<Grant>, Vec<Grant>) = std::mem::take(&mut state.grants)
            .into_iter()
            .partition(|grant| over(grant));
        state.grants = kept;
        let (now, ended) = (Instant::now(), !gone.is_empty());
        let sized = gone.iter().filter(|grant| grant.sized());
        let chats: HashSet<String> = sized.map(|g| g.conversation.clone()).collect();
        for grant in gone {
            self.keep_peak(state, grant, now);
        }
        for chat in chats {
            self.write_grant(state, &chat);
        }
        ended
    }

    /// Keeps what a run or a build that held `grant` took at its most among its kind's peaks, once
    /// it ran long enough to be read (`PEAK_AFTER`), and saves them beside the history. A build's
    /// counts only once its chat's compilers were seen: one that compiled nothing, or one inside
    /// WSL, whose compilers this computer does not see, would teach its kind to ask too little. One
    /// beside other work of its chat counts for nothing: nobody can tell what was whose.
    fn keep_peak(&self, state: &mut State, grant: Grant, now: Instant) {
        let Some(kind) = grant.signature else { return };
        if grant.peak == 0
            || !grant.alone
            || now.saturating_duration_since(grant.at) < PEAK_AFTER
            || (grant.weight == builds::Weight::Build && !grant.compiled)
        {
            return;
        }
        let build = grant.weight == builds::Weight::Build;
        let (mean, threads) = (grant.used.mean(), grant.used.threads());
        let (mean, threads) = (mean.filter(|_| build), threads.filter(|_| build));
        let keep = |file: &str, kinds: &mut HashMap<String, Vec<u64>>, one: Option<u64>| {
            let Some(one) = one else { return };
            let last = kinds.entry(kind.clone()).or_default();
            last.push(one);
            let over = last.len().saturating_sub(builds::PEAKS_KEPT);
            last.drain(..over);
            self.save_kinds(file, kinds);
        };
        keep(PEAKS, &mut state.peaks, Some(grant.peak));
        keep(fit::MEANS, &mut state.means, mean);
        keep(fit::WANTED, &mut state.threads, threads);
    }

    /// Saves what is known of each kind of work as `file`, beside the history.
    fn save_kinds(&self, file: &str, kinds: &HashMap<String, Vec<u64>>) {
        let Some(history) = &self.history else {
            return;
        };
        let path = history.with_file_name(file);
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(path, serde_json::to_vec(kinds).unwrap_or_default());
    }

    /// Where the grants' files go: `reservations/grants` in app data.
    fn grants_folder(&self) -> Option<PathBuf> {
        self.history
            .as_ref()
            .map(|history| history.with_file_name(GRANTS))
    }

    /// Keeps a slot, or room, for the work in line at `id` (`SlotView`) at once, as its user asks: it
    /// starts beside whatever runs now, however little memory that leaves. What a measurement holds
    /// waits on, as it would spoil that.
    pub fn run_now(&self, id: &str) -> Result<(), String> {
        if let Some(id) = id.strip_prefix(HEAVY) {
            return self.goes_now(id);
        }
        let reading = self.read();
        let members = reading.as_ref().map(|_| self.jobs.members());
        let owners = reading
            .as_ref()
            .zip(members.as_ref())
            .map(|(r, m)| machine::Owners::new(r, m, std::process::id()));
        let snapshot = {
            let mut state = self.lock();
            let state = &mut *state;
            let at = state
                .slots
                .iter()
                .position(|w| format!("slot-{}", w.id) == id)
                .ok_or("It no longer waits.")?;
            let first = state.queue.first();
            let wait = &mut state.slots[at];
            if first.is_some_and(|r| r.holds_place(wait)) {
                return Err("The computer is reserved for a measurement now.".into());
            }
            wait.by_user = true;
            if wait.granted.is_some() {
                return Ok(());
            }
            let now = Instant::now();
            let mut room = Self::finds(state, reading.as_ref(), owners.as_ref(), 0);
            for kept in state.slots.iter().filter(|w| w.granted.is_some()) {
                room.takes(&kept.takes(), kept.weight == builds::Weight::Build);
            }
            let available = room.free(0);
            let wait = &mut state.slots[at];
            wait.bytes = wait.usual.map_or_else(
                || builds::grant(wait.weight, available, wait.need),
                |usual| usual.bytes,
            );
            wait.granted = Some(now);
            if wait.weight == builds::Weight::Build && wait.usual.is_none() {
                state.last_build = Some(now);
            }
            self.view(state)
        };
        self.flush();
        self.publish(snapshot);
        Ok(())
    }

    /// Keeps a slot for the first builds in line that fit beside what runs now, and room for the runs
    /// and builds of a few files waiting that fit, in the `room` the slots kept leave, which it takes
    /// from. A slot its work did not take in time goes to the next. Returns whether anything changed.
    fn grant_slots(state: &mut State, room: &mut Room, now: Instant) -> bool {
        let waiting = state.slots.len();
        end_slot_waits(
            state,
            |w| {
                w.granted
                    .is_some_and(|at| now.saturating_duration_since(at) >= GRANT)
            },
            "unused",
        );
        let mut changed = state.slots.len() != waiting;
        // What a measurement holds waits until it ends, in its place: a slot kept for it is free for
        // the measuring chat, which builds meanwhile with no other but those let in beside older work.
        // One of GPU work alone lets every chat build.
        let held: Vec<bool> = {
            let first = state.queue.first();
            let holds = |w: &SlotWait| first.is_some_and(|r| r.holds_place(w));
            state.slots.iter().map(holds).collect()
        };
        for (wait, _) in state.slots.iter_mut().zip(&held).filter(|(_, held)| **held) {
            changed |= wait.granted.is_some() || wait.why != ceiling::COMPUTER;
            wait.granted = None;
            wait.bytes = 0;
            wait.told = false;
            wait.why = ceiling::COMPUTER;
        }
        for kept in state.slots.iter().filter(|w| w.keeps_memory()) {
            room.takes(&kept.takes(), kept.weight == builds::Weight::Build);
        }
        // Builds take their turns; a run or a build of a few files behind one that waits starts
        // when there is room for it.
        let mut builds_wait = false;
        // In the one line all heavy work stands in.
        let line = ceiling::all_in_line(state, now).into_iter();
        let order = line.filter_map(|(_, one)| match one {
            ceiling::InLine::Slot(at) => Some(at),
            ceiling::InLine::Held(_) => None,
        });
        for index in order.collect::<Vec<_>>() {
            if held[index] || state.slots[index].granted.is_some() {
                continue;
            }
            let SlotWait {
                weight,
                need,
                usual,
                ..
            } = state.slots[index];
            let build = weight == builds::Weight::Build;
            let mut waits = |why: &'static str| {
                changed |= state.slots[index].why != why;
                state.slots[index].why = why;
            };
            if build && builds_wait {
                waits("line");
                continue;
            }
            let since = state.last_build.map(|at| now.saturating_duration_since(at));
            let short = usual.and_then(|usual| room.short_of(&usual));
            let admitted = match usual {
                Some(_) => short.is_none(),
                None => room.admits(weight, since, need),
            };
            if !admitted {
                builds_wait |= build;
                waits(if build { room.why(short) } else { "room" });
                continue;
            }
            // Then a place, before whatever stands behind it in line.
            let wait = &state.slots[index];
            let turn = ceiling::turn(state, &wait.conversation, Some(wait.id), now);
            if let Some(why) = ceiling::waits(state, turn, now) {
                builds_wait |= build;
                changed |= state.slots[index].why != why;
                state.slots[index].why = why;
                continue;
            }
            let bytes = usual.map_or_else(
                || builds::grant(weight, room.free(0), need),
                |usual| usual.bytes,
            );
            // Short of room for two compilers while other work holds memory, a build waits a
            // while for it, and the builds behind it with it.
            let asking = &state.slots[index];
            let asker = Asker {
                chat: &asking.conversation,
                agent: asking.agent.as_deref(),
            };
            let others_hold = state.grants.iter().any(|g| g.sized() && !g.of(asker))
                || state.slots.iter().any(|w| w.keeps_memory() && !w.of(asker));
            let waited = now.saturating_duration_since(state.slots[index].since);
            if build && usual.is_none() && builds::waits_for_more(bytes, others_hold, waited) {
                state.slots[index].why = "compilers";
                builds_wait = true;
                continue;
            }
            state.slots[index].granted = Some(now);
            state.slots[index].by_user = false;
            state.slots[index].bytes = bytes;
            // What a build of a measured kind takes is known: none waits for it to grow.
            if build && usual.is_none() {
                state.last_build = Some(now);
            }
            if state.slots[index].keeps_memory() {
                room.takes(&state.slots[index].takes(), build);
            }
            changed = true;
        }
        changed
    }

    /// Whether a call of the MCP server `server`'s tool that `asker` wants to make must
    /// wait, as `gate` tells for a command: a server may drive a program here, as unreal-mcp
    /// drives an editor. Agent Studio's own tools and servers whose tools run elsewhere go ahead.
    pub fn gate_call<'a>(
        &self,
        asker: impl Into<Asker<'a>>,
        server: &str,
        tool: &str,
        call: Option<&str>,
        wait: &str,
    ) -> Option<String> {
        let light = server == "agent_studio" || light::remote_server(server);
        let load = if light { Load::Light } else { Load::UNKNOWN };
        let asked = || format!("{} of {}", shortened(tool, 80), shortened(server, 80));
        // A server here may drive a program that renders, as unreal-mcp drives an editor's.
        let begins = Some(|| Call {
            label: asked(),
            renders: true,
            ..Call::of("", None)
        });
        let what = Asked::Tool;
        let asker = asker.into();
        let refused = self.hold(asker, load, !light, what, call, wait, asked, begins);
        match &refused {
            Some(_) => self.turned_away(asker, load, None, true),
            None if !light => self.went_ahead(asker, load, None, true),
            None => {}
        }
        refused
    }

    /// A job Agent Studio runs for a workflow (`WORKFLOW`, `SCREEN`) at the gate, as `id`.
    pub fn ticket(self: &Arc<Self>, id: &str) -> Ticket {
        Ticket {
            broker: Arc::clone(self),
            id: id.into(),
        }
    }

    /// What a job the gate refused waits for: a build slot, room for a run, or else the computer.
    fn waits_for(&self, id: &str) -> &'static str {
        match self.lock().slots.iter().find(|w| w.conversation == id) {
            Some(wait) if wait.weight == builds::Weight::Build => "build",
            Some(_) => "room",
            None => "computer",
        }
    }

    /// A job the gate let start runs `command`: until it ends it is work in progress as a chat's
    /// command is, which a window waits for unless it stays idle, and it holds its grant.
    fn job_started(&self, id: &str, command: &str) {
        let own = light::own(command);
        let light = light::is_light(&own);
        // What the gate let it start as.
        let granted = {
            let state = self.lock();
            let mut grants = state.grants.iter();
            grants
                .find(|g| g.conversation == id && !g.ended)
                .map(|g| g.weight)
        };
        let weight = (!light).then(|| builds::weight(&own)).flatten().or(granted);
        let renders = !light && builds::renders(&own);
        let label = command_label(&own);
        let snapshot = {
            let mut state = self.lock();
            state.refused.remove(id);
            let mut call = Call {
                label: label.clone(),
                light,
                renders,
                read: (own.len(), 0),
                ..Call::of(&own, weight)
            };
            let mut run = Run::of(id);
            // The gate counts it from its answer on, as it read it (`soon::count`).
            let counted = state.runs.remove(id);
            match counted.and_then(|mut run| run.calls.remove(id)) {
                Some(counted) => (call.begun, call.takes) = (counted.begun, counted.takes),
                None => began(&mut state, id),
            }
            run.calls.insert(id.into(), call);
            state.runs.insert(id.into(), run);
            if weight.is_some() {
                if let Some(grant) = state
                    .grants
                    .iter_mut()
                    .find(|g| g.conversation == id && g.call.is_none() && !g.ended)
                {
                    grant.call = Some(id.into());
                    grant.label = Some(label);
                }
            }
            match self.settled(&mut state, Instant::now()) {
                None if weight.is_some() => Some(self.view(&state)),
                settled => settled,
            }
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
    }

    /// The job `id` ended by itself, and `failed` or not: how long it took is kept among its kind's times, as
    /// of a chat's build.
    fn job_took(&self, id: &str, failed: bool) {
        let mut state = self.lock();
        let its = |grant: &&Grant| grant.call.as_deref() == Some(id);
        let took = |grant: &Grant| Some((grant.pace.clone()?, grant.at.elapsed()));
        if let Some((pace, took)) = state.grants.iter().find(its).and_then(took) {
            self.keep_time(&mut state, pace, took, failed);
        }
    }

    /// A job at the gate went: it ended, or it was stopped before it started. Its wait for a slot
    /// ends with it, and its grant once its compilers stop (`settle_grants`).
    fn job_ended(&self, id: &str) {
        let (snapshot, regrant) = {
            let mut state = self.lock();
            state.refused.remove(id);
            state.turned_away.retain(|(job, _), _| job != id);
            state.jobs_in_wsl.remove(id);
            state.ceiling.stood.remove(id);
            let ran = state.runs.remove(id);
            let waiting = state.slots.len();
            end_slot_waits(&mut state, |w| w.conversation == id, "stopped");
            let stopped = state.slots.len() != waiting;
            for grant in state.grants.iter_mut() {
                grant.ended |= grant.conversation == id;
            }
            let weighed = ran
                .as_ref()
                .is_some_and(|run| run.calls.values().any(|call| call.weight.is_some()));
            let snapshot = match self.settled(&mut state, Instant::now()) {
                Some(snapshot) => Some(snapshot),
                None if ran.is_some() || stopped => Some(self.view(&state)),
                None => None,
            };
            let regrant =
                (weighed || stopped) && (!state.slots.is_empty() || !state.grants.is_empty());
            (snapshot, regrant)
        };
        self.flush();
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
        if regrant {
            self.regrant();
        }
    }

    /// Whether `asker`'s command or tool call waits for the reservation holding the
    /// computer: the reason to give, or None. `label` names what it asked to run, where its call
    /// was not reported before the gate, and `begins` makes the call that counts from then on where it
    /// may start (`soon::count`).
    #[allow(clippy::too_many_arguments)]
    fn hold(
        &self,
        asker: Asker,
        load: Load,
        renders: bool,
        asked: Asked,
        call: Option<&str>,
        wait: &str,
        label: impl FnOnce() -> String,
        begins: Option<impl FnOnce() -> Call>,
    ) -> Option<String> {
        let conversation = asker.chat;
        let (reason, snapshot) = {
            let mut state = self.lock();
            // While it waits for a lull, other chats work on.
            let holds = |first: &Reservation| first.holds(conversation, renders, load);
            if !state.queue.first().is_some_and(holds) {
                if let Some(begins) = begins.filter(|_| load != Load::Light) {
                    soon::count(&mut state, asker, call, begins);
                }
                soon::note_takes(&mut state, call, load);
                // A workflow's job asks again as the same call, and runs now.
                if let (Some(first), Some(call)) = (state.queue.first_mut(), call) {
                    first.refused_calls.remove(call);
                }
                return None;
            }
            let first = state.queue.first_mut()?;
            // A command waited once however often its call asks.
            if call.is_none_or(|call| first.refused_calls.insert(call.into())) {
                first.refused += 1;
            }
            // As Claude Code reported it before it asked: a first report may lack its command.
            let refused = refused_call(&mut state, call).map(|(_, call)| call);
            let weighed = refused.as_ref().is_some_and(|call| call.weight.is_some());
            let label = refused
                .map(|call| call.label)
                .filter(|reported| matches!(asked, Asked::Tool) || reported.contains('`'))
                .unwrap_or_else(label);
            state.queue[0].wanted.insert(conversation.into(), label);
            let reason = self.refusal(&state.queue[0], conversation, asked, wait);
            let snapshot = match self.settled(&mut state, Instant::now()) {
                None if weighed => Some(self.view(&state)),
                settled => settled,
            };
            (reason, snapshot)
        };
        if let Some(snapshot) = snapshot {
            self.publish(snapshot);
        }
        Some(reason)
    }

    fn refusal(&self, first: &Reservation, conversation: &str, asked: Asked, wait: &str) -> String {
        let (what, again) = match asked {
            Asked::Command => ("This command", "run the same command again"),
            Asked::Tool => ("This tool call", "make the same call again"),
        };
        // What of theirs runs while other work keeps its window closed: nothing once they handed over.
        let over = first.handed_over(conversation);
        let lets = if over { Lets::Nothing } else { first.lets };
        let others = waiting_work(first.scope, lets);
        let (reserved, also) = match (first.scope, lets) {
            (Scope::Computer, Lets::Long) => (
                "this computer for a performance measurement",
                ", this among them",
            ),
            (Scope::Computer, Lets::Short) => (
                "this computer for a performance measurement",
                ", this among it",
            ),
            (Scope::Computer, Lets::Nothing) => ("this computer for a performance measurement", ""),
            (Scope::Gpu, _) => (
                "this computer's GPU for a measurement of GPU work",
                ", while builds and headless tests run on",
            ),
        };
        let ends = match over {
            true => "until it ends".into(),
            false => held_until(first, lets, "it"),
        };
        let others = format!("{others} {ends}{also}");
        let meanwhile = match (first.scope, lets) {
            (Scope::Computer, Lets::Long) => {
                "Meanwhile work on: commands, builds and tests still run for now, however long they take."
            }
            (Scope::Computer, Lets::Short) => {
                "Meanwhile work on: commands, builds and tests that usually end sooner still run for now."
            }
            _ => "Meanwhile keep reading and editing files; light commands such as git status, ls and rg still run.",
        };
        format!(
            "{what} did not run: {} reserved {reserved} ({}), and {others}, {}. Call {wait}, which returns once it may run, then {again}. {meanwhile}",
            self.chat(&first.conversation),
            first.purpose,
            match first.opened {
                Some(opened) => format!(
                    "and it has been measuring for {}{}",
                    duration(opened.elapsed()),
                    first
                        .minutes
                        .map(|m| format!(" of about {}", duration(Duration::from_secs_f64(m.max(0.0) * 60.0))))
                        .unwrap_or_default()
                ),
                None => "and it waits for other chats' commands and tool calls to finish first".into(),
            }
        )
    }

    /// What the holder of the first reservation hears from `pc_wait` while it holds other chats'
    /// new work with its window still closed (`HOLD_REPORT`): for how long, what the window waits
    /// for, and that releasing lets the others go on.
    fn holding_text(&self, state: &State, conversation: &str) -> String {
        let now = Instant::now();
        let Some(first) = state.queue.first() else {
            return "This chat holds no reservation.".into();
        };
        let held = now.saturating_duration_since(first.holding.unwrap_or(now));
        let waiting: HashSet<&str> = state
            .waits
            .iter()
            .filter(|w| w.until.is_none() && w.conversation != conversation)
            .map(|w| w.conversation.as_str())
            .collect();
        let mut text = format!(
            "Your window has not opened yet: for {} this reservation has held other chats' new work ({} refused, {} waiting now).{} Call pc_wait again to keep waiting for it, or pc_release if the measurement can wait: the other chats go on, and you can reserve again later.",
            duration(held),
            plural(first.refused as usize, "command", "commands"),
            plural(waiting.len(), "chat", "chats"),
            outlook(first, "your")
        );
        let items = items(state, &(self.background)(), now);
        text.push_str(&self.others_text(conversation, first.scope, &items));
        text.push_str(&self.silent_text(state, now));
        text
    }

    /// The WSL distributions that no reading inside them has answered lately, as text for agents.
    /// Empty when every one read answered.
    fn silent_text(&self, state: &State, now: Instant) -> String {
        let mut silent: Vec<(&String, &Instant)> = state.silent.iter().collect();
        silent.sort();
        silent
            .into_iter()
            .map(|(distribution, since)| {
                format!(
                    "\nWSL's {distribution} has not answered Agent Studio's readings of chats' work there for {}: that work counts as idle while WSL's virtual machine, read on this computer, stays idle. Restarting WSL (`wsl --shutdown`) ends everything it runs, other chats' work included: ask the user first.",
                    duration(now.saturating_duration_since(*since))
                )
            })
            .collect()
    }

    /// What an agent hears of a window that another of its chat reserved, open `after` a while.
    fn another_s_window(&self, reservation: &Reservation, after: &str) -> String {
        format!(
            "The window that another agent of this chat reserved ({}) is open{after}: other chats' new commands and MCP tool calls wait until it is released. Release it with pc_release unless that agent measures now.{}",
            reservation.purpose,
            self.beside_text(reservation)
        )
    }

    fn opened_text(&self, reservation: &Reservation, waited: Duration) -> String {
        let mut text = format!(
            "The window is open: no other chat runs busy work now, and their new commands and MCP tool calls wait until you call pc_release. Run every measured run of the series now, then release at once, before reading logs or writing up: other chats wait until you do. You waited {}.",
            duration(waited)
        );
        let end = reservation.opened.unwrap_or_else(Instant::now);
        let blockers = summed(&reservation.kept_closed(end), end);
        if !blockers.is_empty() {
            text.push_str(" Before it opened: ");
            text.push_str(&self.spans_text(&blockers));
            text.push('.');
        }
        let idle: Vec<String> = reservation
            .others
            .iter()
            .filter(|s| s.idle && !s.woke && s.until.is_none())
            .map(|s| format!("{} {}", self.chat(&s.conversation), s.label))
            .collect();
        if !idle.is_empty() {
            text.push_str(&format!(
                " Idle work of other chats goes on beside it: {}; the report says whether it woke while you measured.",
                idle.join("; ")
            ));
        }
        text.push_str(&self.beside_text(reservation));
        text
    }

    /// What the window shows now.
    pub fn snapshot(&self) -> Snapshot {
        self.view(&self.lock())
    }

    /// How `state`, which its caller has locked, shows in the window: the number it takes here
    /// tells it from the states before and after it.
    fn view(&self, state: &State) -> Snapshot {
        let waiting: HashSet<&str> = state
            .waits
            .iter()
            .filter(|w| w.until.is_none())
            .map(|w| w.conversation.as_str())
            .collect();
        let lull = self.settings().lull();
        let now = Instant::now();
        let now_ms = epoch_ms();
        // When something that began at `at` began, on the window's clock.
        let at_ms = |at: Instant| now_ms.saturating_sub(ms(now.saturating_duration_since(at)));
        Snapshot {
            revision: self.revisions.fetch_add(1, Ordering::Relaxed) + 1,
            messages: state
                .messages
                .iter()
                .filter_map(|m| {
                    let sent = m.sent.filter(|_| m.read_by.is_empty())?;
                    Some(MailView {
                        id: sent.id,
                        from: m.from.clone()?,
                        to: m.to.clone(),
                        sent_at: sent.at,
                        hand_over: m.hand_over,
                    })
                })
                // Those chats' sessions sent each other with Claude Code's own SendMessage.
                .chain(state.natives.iter().map(|n| MailView {
                    id: n.sent.id,
                    from: n.from.clone(),
                    to: n.to.clone(),
                    sent_at: n.sent.at,
                    hand_over: false,
                }))
                .collect(),
            waits: {
                // Each chat's earliest wait, with what the reservation refused it last.
                let mut waits: Vec<WaitView> = vec![];
                for wait in state.waits.iter().filter(|w| w.until.is_none()) {
                    let since = at_ms(wait.from);
                    match waits
                        .iter_mut()
                        .find(|w| w.conversation_id == wait.conversation)
                    {
                        Some(known) => known.since = known.since.min(since),
                        None => waits.push(WaitView {
                            conversation_id: wait.conversation.clone(),
                            since,
                            label: state
                                .queue
                                .first()
                                .and_then(|first| first.wanted.get(&wait.conversation))
                                .cloned(),
                        }),
                    }
                }
                waits.sort_by_key(|w| w.since);
                waits
            },
            builds: state.building.clone().filter(|_| !state.slots.is_empty()),
            turns: state
                .turns
                .iter()
                .map(|t| TurnView {
                    id: t.id.clone(),
                    name: t.name.clone(),
                    landing: t.landing,
                    conversation_id: t.conversation.clone(),
                    purpose: t.purpose.clone(),
                    asked_at: t.asked_at,
                    granted_at: t.granted_at,
                    stalled_at: t
                        .quiet_since
                        .filter(|_| t.warned)
                        .map(|since| epoch_ms().saturating_sub(ms(since.elapsed()))),
                    kept_until: t
                        .orphaned
                        .map(|at| epoch_ms() + ms(TURN_KEEP.saturating_sub(at.elapsed()))),
                })
                .collect(),
            heavy: {
                let running = ceiling::with_places(state, now);
                let any = !running.is_empty() || ceiling::waits_for_a_place(state);
                any.then(|| HeavyView {
                    most: state.bounds.most,
                    running: running.into_iter().map(RunningView::from).collect(),
                })
            },
            slots: {
                let slot = |w: &SlotWait| SlotView {
                    id: format!("slot-{}", w.id),
                    conversation_id: w.conversation.clone(),
                    label: w.label.clone(),
                    weight: w.weight.name(),
                    since: w.since_at,
                    granted: w.granted.is_some(),
                    why: w.why,
                    need: match (w.why, w.weight) {
                        (ceiling::FREE | "kept", _) => Some(state.bounds.keep),
                        (ceiling::BUSY | ceiling::TURN | ceiling::COMPUTER, _)
                        | (_, builds::Weight::Heavy) => None,
                        ("memory", _) => Some(w.need),
                        (_, weight) => (weight != builds::Weight::Build).then_some(w.need),
                    },
                };
                let held = |w: &ceiling::Waiting| SlotView {
                    id: format!("{HEAVY}{}", w.id),
                    conversation_id: w.program.conversation.clone(),
                    label: w.says.as_ref().unwrap_or(&w.program.label).clone(),
                    weight: ceiling::WEIGHT,
                    since: w.program.at_ms,
                    granted: false,
                    why: w.why,
                    need: (w.why == ceiling::FREE).then_some(state.bounds.keep),
                };
                // Those a slot is kept for, then the rest in the order they go.
                let line = ceiling::all_in_line(state, now).into_iter();
                let mut slots: Vec<SlotView> = line
                    .map(|(_, one)| match one {
                        ceiling::InLine::Slot(at) => slot(&state.slots[at]),
                        ceiling::InLine::Held(at) => held(&state.ceiling.held[at]),
                    })
                    .collect();
                slots.sort_by_key(|slot| !slot.granted);
                slots
            },
            reservations: state
                .queue
                .iter()
                .enumerate()
                .map(|(index, r)| View {
                    id: r.id.clone(),
                    conversation_id: r.conversation.clone(),
                    purpose: r.purpose.clone(),
                    scope: r.scope.name(),
                    phase: match (index, r.opened, r.holding) {
                        (0, Some(_), _) => "open",
                        (0, None, Some(_)) => "draining",
                        (0, None, None) => "lull",
                        _ => "queued",
                    },
                    asked_at: r.asked_at,
                    holds_at: (index == 0 && r.opened.is_none() && r.holding.is_none()).then(
                        || {
                            let first = r.first.unwrap_or(r.asked);
                            r.asked_at + ms(first.saturating_duration_since(r.asked) + lull)
                        },
                    ),
                    opened_at: r.opened_at,
                    minutes: r.minutes,
                    waiting_for: if index == 0 && r.opened.is_none() {
                        r.blockers
                            .iter()
                            .filter(|s| s.until.is_none())
                            .map(|s| Blocker {
                                conversation_id: s.conversation.clone(),
                                label: s.label.clone(),
                                hand_over: s.key.starts_with(ASK),
                                since: at_ms(r.since(s)),
                            })
                            .collect()
                    } else {
                        vec![]
                    },
                    held: if index == 0 { waiting.len() } else { 0 },
                })
                .collect(),
            waiting: {
                let mut waiting: Vec<String> = waiting.iter().map(|c| c.to_string()).collect();
                waiting.sort();
                waiting
            },
            grants: {
                let mut grants: Vec<GrantView> = state
                    .grants
                    .iter()
                    .filter(|grant| grant.sized())
                    .map(|grant| GrantView {
                        conversation_id: grant.conversation.clone(),
                        weight: grant.weight.name(),
                        bytes: grant.bytes,
                        since: grant.at_ms,
                        label: grant.label.clone(),
                    })
                    .collect();
                grants.sort_by_key(|g| g.since);
                grants
            },
            works: works(state),
            trains: {
                let mut trains: Vec<TrainView> = state
                    .lines
                    .iter()
                    .filter(|(_, line)| line.running.is_some() || !line.waiting.is_empty())
                    .map(|(id, line)| {
                        let car = |car: &train::Car, riding: bool| CarView {
                            id: car.id.clone(),
                            conversation_id: car.conversation.clone(),
                            purpose: car.purpose.clone(),
                            branch: car.branch.clone(),
                            sha: car.sha.clone(),
                            queued_at: car.queued_at,
                            riding,
                        };
                        TrainView {
                            id: id.clone(),
                            repository: line.repository.clone(),
                            started_at: line.running.as_ref().map(|r| r.started_at),
                            cars: line
                                .running
                                .iter()
                                .flat_map(|r| r.cars.iter().map(|c| car(c, true)))
                                .chain(line.waiting.iter().map(|c| car(c, false)))
                                .collect(),
                        }
                    })
                    .collect();
                trains.sort_by(|a, b| a.repository.cmp(&b.repository));
                trains
            },
        }
    }

    /// The name a chat goes by in text for agents: a repository's merge train goes by that.
    fn chat(&self, conversation: &str) -> String {
        if let Some(repository) = conversation.strip_prefix(train::PREFIX) {
            return format!("the merge train of {repository}");
        }
        if conversation.starts_with(WORKFLOW) {
            return "a workflow's command".into();
        }
        if conversation.starts_with(SCREEN) {
            return "a workflow's screen action".into();
        }
        match (self.titles)(conversation).filter(|t| !t.trim().is_empty()) {
            Some(title) => format!("the chat \"{}\"", title.trim()),
            None => "another chat".into(),
        }
    }

    /// Where `conversation` stands, with what other chats run now.
    fn standing(&self, state: &State, conversation: &str, items: &[Item]) -> String {
        let Some(index) = state
            .queue
            .iter()
            .position(|r| r.conversation == conversation)
        else {
            return "This chat holds no reservation.".into();
        };
        let mine = &state.queue[index];
        let mut text = if index > 0 {
            let first = &state.queue[0];
            format!(
                "Reserved, after {} ({}), whose turn comes first{}. {} Call pc_wait: it returns once your window opens.{}",
                self.chat(&first.conversation),
                first.purpose,
                if index > 1 { format!(", and {} more before you", index - 1) } else { String::new() },
                if first.holding.is_none() {
                    "It waits for a moment when no other chat runs heavy work, and your commands run on until then.".into()
                } else {
                    let waits = waiting_work(first.scope, first.lets);
                    let ends = held_until(first, first.lets, "it");
                    format!("{} {ends}, yours included.", capitalized(waits))
                },
                outlook(first, "its")
            )
        } else if mine.opened.is_some() {
            "Reserved, and the window is open: no other chat runs busy work now. Measure, then call pc_release.".into()
        } else {
            // What the others start while older work keeps the window closed, and after that.
            let (older, then, now) = match mine.scope {
                Scope::Computer => (
                    "other chats start only what usually ends within five minutes",
                    "nothing but light commands such as git status",
                    "other chats start nothing but light commands such as git status",
                ),
                Scope::Gpu => (
                    "other chats start no game, no editor, no MCP tool call of a program here and only short browser tests",
                    "no browser tests either",
                    waiting_work(Scope::Gpu, Lets::Nothing),
                ),
            };
            let older = match mine.lets {
                Lets::Long => "other chats start no game and no editor",
                _ => older,
            };
            let text = if mine.holding.is_none() {
                format!(
                    "Reserved: your window opens at the first moment no other chat runs busy work: a command, an MCP tool call or background work its reply waits on, unless it has stayed idle, as a watcher between its checks does. If no such moment comes within {}, {older} from then on, and {then} once what ran then has ended. Call pc_wait: it returns once the window opens.",
                    duration(self.settings().lull())
                )
            } else if mine.lets > Lets::Nothing {
                format!("Reserved: from now on {older}, and {then} once the work below has ended. Call pc_wait: it returns once that work has finished or gone idle and the window opens.")
            } else {
                format!("Reserved: {now} now. Call pc_wait: it returns once the work below has finished or gone idle and the window opens.")
            };
            text + &outlook(mine, "your")
        };
        if mine.scope == Scope::Gpu {
            text.push_str(" This reservation is of GPU work alone: only other chats' games, editors, browser tests and MCP tool calls of programs here keep its window closed or wait, and their builds and headless tests run on beside it.");
        }
        text.push_str(&self.others_text(conversation, mine.scope, items));
        text
    }

    /// Other chats' work that a window of `conversation`'s reservation of `scope` would wait for,
    /// what of it is idle, and what they left running, as lines for its agent.
    fn others_text(&self, conversation: &str, scope: Scope, items: &[Item]) -> String {
        let mut text = String::new();
        let others: Vec<&Item> = items
            .iter()
            .filter(|i| {
                i.conversation != conversation
                    && !i.light
                    && (scope == Scope::Computer || i.renders)
            })
            .collect();
        let (let_go, others): (Vec<&Item>, Vec<&Item>) = others.into_iter().partition(|i| i.let_go);
        let (progress, left): (Vec<&&Item>, Vec<&&Item>) =
            others.iter().partition(|i| i.in_progress);
        let (idle, progress): (Vec<&&Item>, Vec<&&Item>) =
            progress.into_iter().partition(|i| i.idle);
        if !progress.is_empty() {
            text.push_str("\nStill running in other chats (the window waits for these):");
            for item in progress {
                text.push_str(&format!(
                    "\n- {}: {}{}{}",
                    self.chat(&item.conversation),
                    item.label,
                    item.behind(),
                    item.so_far()
                ));
            }
        }
        if !idle.is_empty() {
            text.push_str(
                "\nIdle in other chats (the window does not wait for these while they stay idle):",
            );
            for item in idle {
                text.push_str(&format!(
                    "\n- {}: {}",
                    self.chat(&item.conversation),
                    item.label
                ));
            }
        }
        for item in let_go {
            text.push_str(&format!(
                "\nDid not stop as {} handed it over (the window does not wait for it): {}",
                self.chat(&item.conversation),
                item.label
            ));
        }
        if !left.is_empty() {
            text.push_str("\nLeft running by other chats whose replies ended (the window does not wait for these; pc_stop stops them when they would disturb the measurement):");
            for item in left {
                text.push_str(&format!(
                    "\n- {}: {}",
                    self.chat(&item.conversation),
                    item.label
                ));
            }
        }
        text
    }

    /// Where the computer stands for `conversation`, with what runs on it now.
    pub fn status(&self, conversation: &str, now: Option<&machine::Now>) -> String {
        // As every look at the computer does: a window that nothing keeps closed any more opens.
        let settled = self.settled(&mut self.lock(), Instant::now());
        if let Some(snapshot) = settled {
            self.publish(snapshot);
        }
        let mut text = {
            let state = self.lock();
            let items = items(&state, &(self.background)(), Instant::now());
            let lull_left = |first: &Reservation| {
                let first_at = first.first.unwrap_or(first.asked);
                duration(self.settings().lull().saturating_sub(first_at.elapsed()))
            };
            let mut text = match state.queue.first() {
                None => "The computer is not reserved.".to_string(),
                Some(first) if first.conversation == conversation => {
                    if first.opened.is_some() {
                        "This chat holds the computer and its window is open.".into()
                    } else if first.holding.is_none() {
                        format!(
                            "This chat holds the computer and waits for a lull: its window opens at the first moment no other chat runs the work listed below, and other chats' new work waits in {} if none comes. Call pc_wait.",
                            lull_left(first)
                        )
                    } else {
                        "This chat holds the computer; its window opens once the work listed below finishes. Call pc_wait.".into()
                    }
                }
                Some(first) if first.holding.is_none() => format!(
                    "{} reserved the computer ({}) and waits for a moment when no other chat runs heavy work. Other chats' commands and MCP tool calls still run; in {} without such a moment, {} from then on.",
                    capitalized(&self.named(&first.conversation)),
                    first.purpose,
                    lull_left(first),
                    waiting_work(first.scope, first.lets.max(Lets::Short))
                ),
                Some(first) => format!(
                    "{} holds the computer ({}); {}. {} {}: call pc_wait before running that.",
                    capitalized(&self.named(&first.conversation)),
                    first.purpose,
                    if first.opened.is_some() { "its window is open" } else { "it waits for other chats' busy commands and tool calls to finish or go idle" },
                    capitalized(waiting_work(first.scope, first.lets)),
                    held_until(first, first.lets, "it")
                ),
            };
            if state.queue.first().is_some_and(|r| r.scope == Scope::Gpu) {
                text.push_str(
                    " It reserved GPU work alone: builds and headless tests run on beside it.",
                );
            }
            if state
                .queue
                .first()
                .is_some_and(|r| r.handed_over(conversation))
            {
                text.push_str(" This chat handed over to it: its commands and MCP tool calls wait until it ends, except light commands.");
            }
            if let Some(index) = state
                .queue
                .iter()
                .position(|r| r.conversation == conversation)
                .filter(|i| *i > 0)
            {
                text.push_str(&format!(
                    " This chat's reservation is number {} in line.",
                    index + 1
                ));
            }
            if let Some(first) = state.queue.first() {
                if first
                    .asks
                    .iter()
                    .any(|a| a.conversation == conversation && a.ended.is_none())
                {
                    text.push_str(" It asked this chat to hand over what it holds: your commands and tool calls run until you do, so finish what you need, then call pc_release.");
                }
                if first.conversation == conversation {
                    let frozen = frozen_groups(&first.frozen);
                    if !frozen.is_empty() {
                        text.push_str(&format!(
                            "\nProcesses other chats' programs started while your window is open wait for it to end: {}.",
                            self.frozen_text(&frozen)
                        ));
                    }
                    for ask in first.asks.iter().filter(|a| a.ended.is_none()) {
                        text.push_str(&format!(
                            "\nAsked {} to hand over: {}.",
                            self.named(&ask.conversation),
                            match (ask.closing, ask.read) {
                                (true, _) => "it handed over, and Agent Studio is closing what it left running",
                                (false, Some(_)) => "it read the request and has not handed over yet",
                                (false, None) => "it has not read the request yet",
                            }
                        ));
                    }
                }
            }
            let line = ceiling::in_line(&state, Instant::now());
            text.push_str(&self.heavy_text(&state, &line));
            let unread = state
                .messages
                .iter()
                .filter(|m| m.from.as_deref() == Some(conversation) && m.read_by.is_empty())
                .map(|m| &m.to)
                .chain(
                    state
                        .natives
                        .iter()
                        .filter(|n| n.from == conversation && n.read.is_none())
                        .map(|n| &n.to),
                );
            for to in unread {
                text.push_str(&format!(
                    "\nYour message to {} is not read yet.",
                    self.named(to)
                ));
            }
            // Those chat_message reaches: a chat reads messages while it replies.
            let mut replying: Vec<String> = state
                .runs
                .values()
                .map(|r| r.conversation.as_str())
                .filter(|c| *c != conversation && !is_job(c) && !c.starts_with(train::PREFIX))
                .collect::<HashSet<&str>>()
                .into_iter()
                .map(|c| self.named(c))
                .collect();
            if !replying.is_empty() {
                replying.sort();
                text.push_str(&format!(
                    "\nOther chats replying now, which read a chat_message as they work: {}.",
                    replying.join(", ")
                ));
            }
            text.push_str(&self.turns_text(&state, conversation));
            text.push_str(&self.trains_text(&state, conversation));
            let builds = running_builds(&state, None, None);
            // What waits for a place alone is told among the heavy work.
            let slots = line.into_iter();
            let slots = slots.map(|(at, place)| (&state.slots[at], place));
            let slots: Vec<(&SlotWait, usize)> = slots
                .filter(|(wait, _)| wait.weight != builds::Weight::Heavy)
                .collect();
            if !builds.is_empty() || !slots.is_empty() {
                text.push_str(
                    "\nBuilds of chats now (one starts beside others once what builds of its kind usually take is free):",
                );
                for build in &builds {
                    text.push_str(&format!(
                        "\n- {}: {}",
                        build
                            .conversation
                            .as_deref()
                            .map(|c| self.named(c))
                            .unwrap_or_default(),
                        build.label
                    ));
                }
                for (wait, place) in slots {
                    let who = if wait.conversation == conversation {
                        "this chat".to_string()
                    } else {
                        self.named(&wait.conversation)
                    };
                    text.push_str(&if wait.granted.is_some() {
                        format!("\n- A slot is kept for {who}'s build {}", wait.label)
                    } else {
                        format!(
                            "\n- {} {}: {}",
                            capitalized(&who),
                            ceiling::waits_for(wait, place),
                            wait.label
                        )
                    });
                }
            }
            let others: Vec<&Item> = items
                .iter()
                .filter(|i| i.conversation != conversation)
                .collect();
            if others.is_empty() {
                text.push_str(
                    "\nNo other chat runs a command, an MCP tool call or background work now.",
                );
            } else {
                text.push_str("\nOther chats' work now:");
                for item in others {
                    text.push_str(&format!(
                        "\n- {}: {}{}{}",
                        self.named(&item.conversation),
                        item.label,
                        item.behind(),
                        match (item.in_progress, item.light, item.idle) {
                            (_, true, _) => " (light)".into(),
                            _ if item.let_go => " (did not stop as its chat handed over)".into(),
                            (true, false, false) => item.so_far(),
                            (true, false, true) =>
                                " (idle, so a reservation's window does not wait for it)".into(),
                            (false, false, _) => " (left running after its reply ended)".into(),
                        }
                    ));
                }
            }
            text.push_str(&self.silent_text(&state, Instant::now()));
            text
        };
        if let Some(now) = now {
            text.push_str(&self.left_text(conversation, &now.left));
            text.push('\n');
            text.push_str(&now.text(|conversation| self.chat(conversation)));
        }
        text
    }

    /// The named reservations, each with its holder and the chats waiting for it, as text for
    /// `conversation`'s agent. Empty when there are none.
    fn turns_text(&self, state: &State, conversation: &str) -> String {
        let mut keys: Vec<&str> = vec![];
        for turn in &state.turns {
            if !keys.contains(&turn.key.as_str()) {
                keys.push(&turn.key);
            }
        }
        let mut text = String::new();
        for key in keys {
            let same: Vec<&Turn> = state.turns.iter().filter(|t| t.key == key).collect();
            let who = |turn: &Turn| {
                if turn.conversation == conversation {
                    "this chat".to_string()
                } else {
                    self.named(&turn.conversation)
                }
            };
            let holder = same[0];
            text.push_str(&format!(
                "\nNamed reservation, {}: held by {} ({}) for {}",
                holder.name,
                who(holder),
                holder.purpose,
                duration(holder.granted.map_or(Duration::ZERO, |at| at.elapsed()))
            ));
            if let Some(at) = holder.orphaned {
                text.push_str(&format!(
                    ", whose reply ended {} ago: it goes in {} unless a reply of that chat takes it on",
                    duration(at.elapsed()),
                    duration(TURN_KEEP.saturating_sub(at.elapsed()))
                ));
            } else if let Some(since) = holder.quiet_since.filter(|_| holder.warned) {
                text.push_str(&format!(
                    ", whose work has used no CPU for {}: it may have stalled",
                    duration(since.elapsed())
                ));
            }
            if same.len() > 1 {
                text.push_str(&format!(
                    "; waiting: {}",
                    same[1..]
                        .iter()
                        .map(|t| format!("{} ({})", who(t), duration(t.asked.elapsed())))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            text.push('.');
        }
        text
    }

    /// The programs chats left running now, by conversation: on Windows from one reading of the
    /// computer, and inside each WSL distribution a chat's CLI runs in from one reading there.
    async fn left_running(&self) -> HashMap<String, Vec<programs::Program>> {
        let (mut left, inside) = tokio::join!(
            programs::now(self.jobs.members()),
            programs::wsl_left(self.jobs.wsl())
        );
        add_left(&mut left, inside);
        left
    }

    /// The computer over the last second, with what chats left running inside WSL too.
    pub async fn now(&self) -> Option<machine::Now> {
        let (now, inside) = tokio::join!(
            machine::now(self.jobs.members()),
            programs::wsl_left(self.jobs.wsl())
        );
        let mut now = now?;
        add_left(&mut now.left, inside);
        Some(now)
    }

    /// A chat as tools name it: its title and the start of its id. A repository's merge train goes
    /// by that. The records of the messages an agent read keep it, and 2.0's window reads the chat
    /// back out of it (`told_from` in `native/src/chat/story/people.rs`): change the two together.
    fn named(&self, conversation: &str) -> String {
        if conversation.starts_with(train::PREFIX) {
            return self.chat(conversation);
        }
        // Whole, since only its id names it to pc_stop.
        if is_job(conversation) {
            return format!("{} (id {conversation})", self.chat(conversation));
        }
        let id: String = conversation.chars().take(8).collect();
        match (self.titles)(conversation).filter(|t| !t.trim().is_empty()) {
            Some(title) => format!("the chat \"{}\" (id {id})", title.trim()),
            None => format!("another chat (id {id})"),
        }
    }

    /// The programs chats left running, as text for `conversation`'s agent: what it may stop
    /// itself, and what it asks another chat to hand over. Empty when there are none.
    fn left_text(
        &self,
        conversation: &str,
        left: &HashMap<String, Vec<programs::Program>>,
    ) -> String {
        if left.values().all(Vec::is_empty) {
            return String::new();
        }
        let replying: HashSet<String> = self
            .lock()
            .runs
            .values()
            .map(|r| r.conversation.clone())
            .collect();
        let mut chats: Vec<(&String, &Vec<programs::Program>)> =
            left.iter().filter(|(_, list)| !list.is_empty()).collect();
        // This chat's first, then the largest.
        chats.sort_by_key(|(chat, list)| {
            (
                *chat != conversation,
                std::cmp::Reverse(list.iter().map(|p| p.memory).sum::<u64>()),
            )
        });
        let mut text = String::from(
            "\nPrograms chats left running, outside their CLIs (pc_stop takes each by its program number):",
        );
        for (chat, list) in chats {
            let whose = if chat == conversation {
                "this chat (stop what you no longer need before measuring)".to_string()
            } else if replying.contains(chat) {
                format!(
                    "{}, replying (to have them closed, ask it to hand over with chat_message and hand_over: true)",
                    self.named(chat)
                )
            } else {
                format!("{}, not replying (pc_stop stops them)", self.named(chat))
            };
            text.push_str(&format!(
                "\n- {whose}: {}",
                list.iter()
                    .map(|p| {
                        format!(
                            "{}{} (program {}{}{}), {}{}",
                            p.name,
                            if p.processes.len() > 1 {
                                format!(" ×{}", p.processes.len())
                            } else {
                                String::new()
                            },
                            p.pid,
                            if p.window { ", a window" } else { "" },
                            p.place
                                .as_ref()
                                .map(|place| format!(", in WSL {place}"))
                                .unwrap_or_default(),
                            machine::bytes(p.memory),
                            p.cpu
                                .map(|cpu| format!(", {} CPU", machine::percent(cpu)))
                                .unwrap_or_default()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        text
    }

    /// Spans summed by what they were, longest first, as text.
    fn spans_text(&self, spans: &[(String, String, Duration)]) -> String {
        spans
            .iter()
            .map(|(conversation, label, time)| {
                format!(
                    "{} {} for {}",
                    self.chat(conversation),
                    label,
                    duration(*time)
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn report(&self, r: &Reservation, waits: &[Wait], now: Instant, by: &str) -> Report {
        let opened_after = r.opened.map(|o| o.saturating_duration_since(r.asked));
        let window = r.opened.map(|o| now.saturating_duration_since(o));
        let mut lines = vec![format!(
            "Released the computer (reserved for: {}){}.",
            r.purpose,
            if by == "reply" {
                " when the reply that reserved it ended"
            } else {
                ""
            }
        )];
        let first = r.first.unwrap_or(r.asked);
        match (opened_after, window) {
            (Some(after), Some(window)) => lines.push(format!(
                "The window opened {} after the reservation{} and stayed open {}.",
                duration(after),
                match (r.holding, r.opened) {
                    (Some(holding), Some(opened)) if holding < opened => format!(
                        " ({} waiting for a lull, then {} holding other chats' new work while theirs finished)",
                        duration(holding.saturating_duration_since(first)),
                        duration(opened.saturating_duration_since(holding))
                    ),
                    _ => ", at a moment no other chat ran heavy work".into(),
                },
                duration(window)
            )),
            _ => lines.push(format!(
                "It ended before its window opened, {} after the reservation.",
                duration(now.saturating_duration_since(r.asked))
            )),
        }
        let blockers = summed(&r.kept_closed(now), r.opened.unwrap_or(now));
        if blockers.is_empty() {
            lines.push("Nothing of other chats' kept the window closed.".into());
        } else {
            lines.push(format!("Before it opened: {}.", self.spans_text(&blockers)));
        }
        let (idle, busy) = beside_spans(r, now);
        if r.opened.is_some() {
            if !busy.is_empty() {
                lines.push(format!(
                    "Other chats' work that ran during it anyway: {}.",
                    self.spans_text(&busy)
                ));
            }
            if !idle.is_empty() {
                lines.push(format!(
                    "It opened beside other chats' work that stayed idle: {}.",
                    self.spans_text(&idle)
                ));
            }
            if busy.is_empty() && idle.is_empty() {
                lines.push("During it, no other chat ran a command or an MCP tool call.".into());
            }
            if let Some(text) = r.measure.text(|conversation| self.chat(conversation)) {
                lines.push(text);
            }
        }
        // Whether the measurement ran beside other heavy work, whoever ran it.
        let beside = r.opened.map(|_| self.beside(r, now));
        if let Some(beside) = &beside {
            lines.push(if beside.is_empty() {
                "Measurement: clean, no other heavy work ran while the window was open.".into()
            } else {
                format!(
                    "Measurement: ran beside other heavy work, so its numbers may be off: {}. Tell the user, and offer to measure again.",
                    beside
                        .iter()
                        .map(|(text, _)| text.as_str())
                        .collect::<Vec<_>>()
                        .join("; ")
                )
            });
        }
        for ask in &r.asks {
            let after = |at: Instant| duration(at.saturating_duration_since(ask.asked));
            let closed = behind::ended(&ask.halted, &ask.closed);
            lines.push(format!(
                "Asked {} to hand over: {}.",
                self.chat(&ask.conversation),
                match (ask.read, ask.ended) {
                    (_, Some((at, HANDED_OVER))) => format!(
                        "it handed over {} after the request{}",
                        after(at),
                        if closed.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", closed.join("; "))
                        }
                    ),
                    (Some(read), Some((at, _))) => format!(
                        "it read the request after {}, and its reply ended {} after it, before it handed over",
                        after(read),
                        after(at)
                    ),
                    (None, Some((at, _))) => format!(
                        "its reply ended {} after the request, before it read it",
                        after(at)
                    ),
                    (Some(read), None) => format!(
                        "it read the request after {} and had not handed over when the reservation ended",
                        after(read)
                    ),
                    (None, None) => "it had not read the request when the reservation ended".into(),
                }
            ));
        }
        lines.extend(self.stops_text(r));
        for stop in &r.stopped {
            let mut done: Vec<String> = stop.outcomes.iter().map(programs::Stopped::text).collect();
            if stop.background {
                done.push("its background work stopped with its CLI".into());
            }
            lines.push(format!(
                "{} stopped what {} left running: {}.",
                if stop.by == r.conversation {
                    "This chat".to_string()
                } else {
                    capitalized(&self.chat(&stop.by))
                },
                if stop.conversation == stop.by {
                    "it".to_string()
                } else {
                    self.chat(&stop.conversation)
                },
                if done.is_empty() {
                    "nothing".to_string()
                } else {
                    done.join("; ")
                }
            ));
        }
        let frozen = frozen_groups(&r.frozen);
        if !frozen.is_empty() {
            lines.push(format!(
                "Processes other chats' programs started while the window was open waited for it to end: {}.",
                self.frozen_text(&frozen)
            ));
        }
        let held = held(r, waits, now);
        if held.chats > 0 || r.refused > 0 {
            let mut line = format!(
                "Other chats meanwhile: {} waited {} in all",
                plural(held.chats, "chat", "chats"),
                duration(held.total)
            );
            let causes: Vec<String> = held
                .causes
                .iter()
                .filter(|(_, _, time)| !time.is_zero())
                .map(|(conversation, label, time)| {
                    if label == HANDING_OVER {
                        format!(
                            "{} while {} finished before handing over",
                            duration(*time),
                            self.chat(conversation)
                        )
                    } else {
                        format!(
                            "{} while {} ran {}",
                            duration(*time),
                            self.chat(conversation),
                            label
                        )
                    }
                })
                .collect();
            if !causes.is_empty() {
                line.push_str(&format!(" ({})", causes.join("; ")));
            }
            line.push_str(&format!(
                ", and {} waited.",
                plural(
                    r.refused as usize,
                    "command or tool call",
                    "commands and tool calls"
                )
            ));
            lines.push(line);
        }
        let record = json!({
            "id": r.id,
            "conversationId": r.conversation,
            "purpose": r.purpose,
            "scope": r.scope.name(),
            "minutes": r.minutes,
            "askedAt": r.asked_at,
            "openedAt": r.opened_at,
            "endedAt": epoch_ms(),
            "endedBy": by,
            "waitedMs": opened_after.map(ms),
            "windowMs": window.map(ms),
            // How long it waited for a lull before it held other chats' new work, or before its
            // window opened at one.
            "lullMs": ms(r.holding.or(r.opened).unwrap_or(now).saturating_duration_since(first)),
            "contaminated": beside.as_ref().map(|beside| !beside.is_empty()),
            "ranBeside": beside.iter().flatten().map(|(_, record)| record.clone()).collect::<Vec<_>>(),
            "blockers": blockers.iter().map(|(conversation, label, time)| json!({"conversationId": conversation, "label": label, "ms": ms(*time)})).collect::<Vec<_>>(),
            "others": busy.iter().map(|(conversation, label, time)| json!({"conversationId": conversation, "label": label, "ms": ms(*time)})).collect::<Vec<_>>(),
            // Other chats' work in progress the window opened beside, which stayed idle.
            "idle": idle.iter().map(|(conversation, label, time)| json!({"conversationId": conversation, "label": label, "ms": ms(*time)})).collect::<Vec<_>>(),
            // What other chats started while work begun before it held them kept its window closed.
            "meanwhile": r.meanwhile(now).map(|meanwhile| meanwhile.record()),
            "held": {
                "chats": held.chats,
                "ms": ms(held.total),
                "refused": r.refused,
                "causes": held.causes.iter().map(|(conversation, label, time)| json!({"conversationId": conversation, "label": label, "ms": ms(*time)})).collect::<Vec<_>>(),
            },
            "asks": r.asks.iter().map(|a| json!({
                "conversationId": a.conversation,
                "readMs": a.read.map(|t| ms(t.saturating_duration_since(a.asked))),
                "endedMs": a.ended.map(|(t, _)| ms(t.saturating_duration_since(a.asked))),
                "ended": a.ended.map(|(_, how)| how),
                "programs": behind::programs_record(&a.halted, &a.closed),
            })).chain(behind::stops_record(r)).collect::<Vec<_>>(),
            // The chats told that what they ran in the background kept the window closed.
            "told": r.stuck.heard(r.asked),
            "stopped": r.stopped.iter().map(|s| json!({
                "by": s.by,
                "conversationId": s.conversation,
                "background": s.background,
                "programs": s.outcomes.iter().map(|o| json!({"name": o.program.name, "outcome": o.key()})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "frozen": frozen.iter().map(|(conversation, name, count)| json!({"conversationId": conversation, "name": name, "processes": count})).collect::<Vec<_>>(),
            "machine": r.measure.record(),
        });
        Report {
            text: lines.join("\n"),
            record,
        }
    }

    /// Heavy work that ran beside a reservation's measurement, each as text and as a record:
    /// other chats' commands and MCP tool calls that ran while its window was open, unless they
    /// stayed idle, then what the computer's readings show used it heavily
    /// (`machine::Window::beside`), whoever's it was: a chat's programs, a Claude or Codex
    /// session outside Agent Studio, Agent Studio, the system or the user's own.
    fn beside(&self, r: &Reservation, now: Instant) -> Vec<(String, Value)> {
        let calls: Vec<Span> = r
            .others
            .iter()
            .filter(|s| !s.background && !s.key.starts_with(ASK))
            .filter(|s| !s.idle || s.woke)
            .filter(|s| !r.refused_calls.contains(&s.key))
            .cloned()
            .collect();
        let mut chats = HashSet::new();
        let mut list = vec![];
        for (conversation, label, time) in summed(&calls, now) {
            if time.is_zero() {
                continue;
            }
            chats.insert(conversation.clone());
            list.push((
                format!(
                    "{} ran {} for {}",
                    self.chat(&conversation),
                    label,
                    duration(time)
                ),
                json!({"conversationId": conversation, "label": label, "ms": ms(time)}),
            ));
        }
        for work in r.measure.beside() {
            let whose = match &work.owner {
                machine::Owner::Chat(chat) if chats.contains(chat) => continue,
                machine::Owner::Chat(chat) => format!("processes of {}", self.chat(chat)),
                machine::Owner::Yours => "programs of yours".into(),
                owner => machine::owner_text(owner, &|c: &str| self.chat(c)),
            };
            list.push((
                format!(
                    "{whose} ({}) at {} of the CPU, {} at most, for {}",
                    work.name,
                    machine::percent(work.cpu_average),
                    machine::percent(work.cpu_peak),
                    duration(Duration::from_millis(work.ms))
                ),
                json!({
                    "owner": machine::owner_key(&work.owner),
                    "name": work.name,
                    "ms": work.ms,
                    "cpuAverage": work.cpu_average,
                    "cpuPeak": work.cpu_peak,
                }),
            ));
        }
        list
    }

    /// Processes held, by chat and program, as text.
    fn frozen_text(&self, frozen: &[(String, String, usize)]) -> String {
        frozen
            .iter()
            .map(|(conversation, name, count)| {
                format!(
                    "{name}{} ({})",
                    if *count > 1 {
                        format!(" ×{count}")
                    } else {
                        String::new()
                    },
                    self.chat(conversation)
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Queues the branch the checkout `folder` is in has checked out on its repository's merge train
    /// (`pc_land`): the worktree the chat works in, as `tools` chooses it, else its folder. The
    /// answer says where it stands. The car needs no reply of its chat: it rides whether or not one
    /// still runs, and what became of it waits for the chat's next tool call.
    pub fn land<'a>(
        &self,
        asker: impl Into<Asker<'a>>,
        folder: &Path,
        purpose: &str,
    ) -> Result<String, String> {
        let asker = asker.into();
        let conversation = asker.chat;
        let repository = named::repository(folder)
            .ok_or("This chat's folder is not in a Git repository, so it has no branch to land.")?;
        let main = named::main_checkout(folder).ok_or(
            "This repository has no main checkout (a bare repository): land with pc_reserve and landing: true.",
        )?;
        let config = train::config(&main)?;
        let head = named::head(folder).ok_or("Cannot read this chat's checkout.")?;
        let branch = head.branch.ok_or(
            "This chat's checkout has no branch checked out (its head is detached): check out the branch to land.",
        )?;
        if branch == config.branch {
            return Err(format!(
                "This chat's checkout ({}) is on {branch} itself: a train lands a branch onto {branch}, so commit your work on a branch of its own. If it is on a worktree's branch, call pc_land with path set to that worktree.",
                head.top.display()
            ));
        }
        let sha = head
            .sha
            .ok_or(format!("Branch {branch} has no commit to land yet."))?;
        let id = format!("{}{}", train::PREFIX, named::key(&repository));
        let (text, snapshot, reports) = {
            let mut state = self.lock();
            let now = Instant::now();
            // The same commit on the train running now needs no second car.
            if let Some(running) = state.lines.get(&id).and_then(|line| line.running.as_ref()) {
                if running
                    .cars
                    .iter()
                    .any(|car| car.conversation == conversation && car.sha == sha)
                {
                    return Ok(format!(
                        "{branch} ({}) is on the merge train of {repository} running now, for {}: call pc_wait, which returns once it landed or came back.",
                        train::short(&sha),
                        duration(running.started.elapsed())
                    ));
                }
            }
            // A landing turn this chat holds or waits for would hold up its own train.
            let landing = format!("landing:{}", named::key(&repository));
            let reports = self.end_turns(
                &mut state,
                |t| t.conversation == conversation && t.key == landing,
                now,
                "train",
            );
            state.next += 1;
            let car_id = format!("car-{}", state.next);
            let title = (self.titles)(conversation).unwrap_or_default();
            let line = state
                .lines
                .entry(id.clone())
                .or_insert_with(|| train::Line {
                    repository: repository.clone(),
                    main: main.clone(),
                    config: config.clone(),
                    waiting: vec![],
                    turn: None,
                    running: None,
                    failures: 0,
                });
            line.main = main;
            line.config = config.clone();
            let car = train::Car {
                id: car_id,
                conversation: conversation.into(),
                agent: asker.agent.map(String::from),
                title: title.trim().into(),
                purpose: purpose.trim().into(),
                worktree: head.top,
                branch: branch.clone(),
                sha: sha.clone(),
                queued: now,
                queued_at: epoch_ms(),
            };
            // A new commit of the branch takes its car's place; another branch of the chat rides beside.
            let same = |c: &train::Car| c.conversation == conversation && c.branch == branch;
            let updated = match line.waiting.iter_mut().find(|c| same(c)) {
                Some(waiting) => {
                    let place = waiting.queued;
                    let at = waiting.queued_at;
                    *waiting = train::Car {
                        id: waiting.id.clone(),
                        queued: place,
                        queued_at: at,
                        ..car
                    };
                    true
                }
                None => {
                    line.waiting.push(car);
                    false
                }
            };
            let ahead = line.waiting.iter().position(same).unwrap_or_default();
            let riding = line.running.as_ref().map(|r| (r.cars.len(), r.started));
            let mine_riding = line
                .running
                .as_ref()
                .is_some_and(|r| r.cars.iter().any(|c| c.conversation == conversation));
            self.board(&mut state, now);
            let mut text = format!(
                "{} {branch} ({}) on the merge train of {repository}, to land on {}: {}. ",
                if updated {
                    "Brought up to date:"
                } else {
                    "Queued"
                },
                train::short(&sha),
                config.branch,
                match (riding, ahead) {
                    (Some((cars, started)), _) => format!(
                        "a train landing {} has run {}, and {} before yours",
                        plural(cars, "branch", "branches"),
                        duration(started.elapsed()),
                        if ahead == 0 {
                            "no car waits".to_string()
                        } else {
                            plural(ahead, "car waits", "cars wait")
                        }
                    ),
                    (None, 0) =>
                        "the next train takes it, once the landing turn and a build slot are free"
                            .into(),
                    (None, _) => format!(
                        "{} before it, and the next train takes up to {}",
                        plural(ahead, "car waits", "cars wait"),
                        config.max_cars
                    ),
                }
            );
            if mine_riding {
                text.push_str("This chat's earlier car is on the train running now; this one waits for the next. ");
            }
            text.push_str("The train merges the cars onto a fresh main branch, runs the repository's pipeline once and pushes, or leaves out a car that conflicts or breaks it, saying why. The car carries this commit: commit work you want landed before calling pc_land, and call it again after a new commit to bring the car up to date. Call pc_wait: it returns once the train landed your branch or gave it back. Meanwhile keep working on what does not change this branch.");
            if !reports.is_empty() {
                text.push_str(" The landing turn this chat held or waited for was released: the train takes it.");
            }
            (text, self.view(&state), reports)
        };
        for report in &reports {
            self.keep(report);
        }
        self.publish(snapshot);
        self.look();
        Ok(text)
    }

    /// Takes the branches of `asker`'s chat that wait for a merge train out of line, for a sub-agent
    /// those it queued itself: the text for its agent, or None when none waited. One on its way stays.
    pub fn withdraw<'a>(&self, asker: impl Into<Asker<'a>>) -> Option<String> {
        let asker = asker.into();
        let its = |car: &train::Car| {
            let own = asker.agent.is_none() || car.agent.as_deref() == asker.agent;
            own && car.conversation == asker.chat
        };
        let (text, snapshot) = {
            let mut state = self.lock();
            let mut taken = vec![];
            for line in state.lines.values_mut() {
                let (gone, kept): (Vec<train::Car>, Vec<train::Car>) =
                    std::mem::take(&mut line.waiting).into_iter().partition(its);
                line.waiting = kept;
                taken.extend(gone.into_iter().map(|car| (car, line.repository.clone())));
            }
            if taken.is_empty() {
                return None;
            }
            self.board(&mut state, Instant::now());
            let text = taken
                .iter()
                .map(|(car, repository)| {
                    format!(
                        "Took {} ({}) off the merge train of {repository} before it left.",
                        car.branch,
                        train::short(&car.sha)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (text, self.view(&state))
        };
        self.publish(snapshot);
        Some(text)
    }

    /// Asks the landing turn for each repository whose cars wait and whose train does not run, and
    /// a build slot once that turn came, which a measurement holds as it does any build's; gives back
    /// the turn of a line whose cars all left. Returns whether anything changed.
    fn board(&self, state: &mut State, now: Instant) -> bool {
        let mut changed = false;
        let ids: Vec<String> = state.lines.keys().cloned().collect();
        for id in ids {
            let line = &state.lines[&id];
            if line.running.is_some() {
                continue;
            }
            if line.waiting.is_empty() {
                // Its cars all left: its turn and its slot go.
                if let Some(turn) = state.lines.get_mut(&id).and_then(|l| l.turn.take()) {
                    let reports = self.end_turns(state, |t| t.id == turn, now, "train");
                    state.pending.extend(reports.into_iter().map(|r| r.record));
                    changed = true;
                }
                let waiting = state.slots.len();
                end_slot_waits(state, |w| w.conversation == id, "reply");
                changed |= waiting != state.slots.len();
                continue;
            }
            let turn = match &line.turn {
                Some(turn) => turn.clone(),
                None => {
                    state.next += 1;
                    let turn = format!("turn-{}", state.next);
                    let repository = line.repository.clone();
                    let cars = line.waiting.len().min(line.config.max_cars);
                    state.turns.push(Turn {
                        id: turn.clone(),
                        key: format!("landing:{}", named::key(&repository)),
                        name: format!("the landing of {repository}"),
                        landing: true,
                        conversation: id.clone(),
                        agent: None,
                        run_id: format!("{id}:{turn}"),
                        purpose: format!("merge train of {}", plural(cars, "branch", "branches")),
                        asked: now,
                        asked_at: epoch_ms(),
                        granted: None,
                        granted_at: None,
                        orphaned: None,
                        quiet_since: None,
                        warned: false,
                        told: false,
                        own_heard: false,
                    });
                    grant_turns(&mut state.turns, now);
                    if let Some(line) = state.lines.get_mut(&id) {
                        line.turn = Some(turn.clone());
                    }
                    changed = true;
                    turn
                }
            };
            let came = state
                .turns
                .iter()
                .any(|t| t.id == turn && t.granted.is_some());
            if came
                && !state.slots.iter().any(|w| w.conversation == id)
                && !state.grants.iter().any(|g| g.conversation == id)
            {
                let label = format!("the merge train of {}", state.lines[&id].repository);
                let load = soon::train_load(state, &state.lines[&id].repository);
                state.next += 1;
                let place = state.next;
                state.slots.push(SlotWait {
                    id: place,
                    conversation: id.clone(),
                    agent: None,
                    held: None,
                    command: String::new(),
                    at_gate: false,
                    label,
                    weight: builds::Weight::Build,
                    renders: false,
                    load,
                    since: now,
                    since_at: epoch_ms(),
                    granted: None,
                    bytes: 0,
                    by_user: false,
                    need: builds::BESIDE_FREE,
                    signature: None,
                    usual: None,
                    why: "memory",
                    told: false,
                });
                changed = true;
            }
        }
        changed
    }

    /// Starts each train whose turn came and whose build slot was kept: its cars, up to its most,
    /// are taken off the line and its memory granted. Returns the trains to run.
    fn depart(&self, state: &mut State, now: Instant) -> Vec<train::Ride> {
        let mut rides = vec![];
        let ready: Vec<String> = state
            .lines
            .iter()
            .filter(|(id, line)| {
                line.running.is_none()
                    && !line.waiting.is_empty()
                    && state
                        .slots
                        .iter()
                        .any(|w| w.conversation == **id && w.granted.is_some())
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in ready {
            let Some(index) = state.slots.iter().position(|w| w.conversation == id) else {
                continue;
            };
            let kept = state.slots.remove(index);
            state.last_build = Some(now);
            slot_wait_ended(state, &kept, "started");
            let granting = Granting {
                weight: kept.weight,
                names: None,
                in_wsl: false,
                bytes: kept.bytes,
                usual: kept.takes(),
                waited: kept.waited(now),
                stood: now.saturating_duration_since(kept.since),
                signature: None,
                pace: None,
                base: None,
            };
            self.hold_grant(state, id.as_str().into(), granting, now);
            if let Some(grant) = state.grants.last_mut() {
                grant.label = Some(kept.label.clone());
            }
            state.next += 1;
            let ride_id = format!("train-{}", state.next);
            let dir = self
                .history
                .as_ref()
                .map(|history| history.with_file_name(TRAINS))
                .unwrap_or_else(std::env::temp_dir)
                .join(file_safe(&id))
                .join(&ride_id);
            let grant = self
                .grants_folder()
                .map(|folder| folder.join(format!("{}.json", file_safe(&id))));
            let Some(line) = state.lines.get_mut(&id) else {
                continue;
            };
            let take = line.waiting.len().min(line.config.max_cars);
            let cars: Vec<train::Car> = line.waiting.drain(..take).collect();
            line.running = Some(train::Running {
                id: ride_id.clone(),
                cars: cars.clone(),
                started: now,
                started_at: epoch_ms(),
                takes: kept.load.takes(),
                dir: dir.clone(),
            });
            let purpose = format!(
                "merge train of {}",
                plural(cars.len(), "branch", "branches")
            );
            let turn = line.turn.clone();
            let line = &state.lines[&id];
            if let Some(turn) = state
                .turns
                .iter_mut()
                .find(|t| Some(&t.id) == turn.as_ref())
            {
                turn.purpose = purpose;
            }
            let mut env = vec![(CHAT_ENV.to_string(), id.clone())];
            if let Some(grant) = grant {
                env.push((GRANT_ENV.to_string(), grant.to_string_lossy().into_owned()));
            }
            rides.push(train::Ride {
                id: ride_id,
                conversation: id.clone(),
                repository: line.repository.clone(),
                main: line.main.clone(),
                config: line.config.clone(),
                cars,
                dir,
                env,
            });
        }
        rides
    }

    /// Runs `rides`, each on its own, and takes in what becomes of their cars.
    fn ride(&self, rides: Vec<train::Ride>) {
        if rides.is_empty() {
            return;
        }
        let Some(broker) = self.me.upgrade() else {
            return;
        };
        let runner = self
            .runner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        for ride in rides {
            let broker = broker.clone();
            let runner = runner.clone();
            crate::runtime::spawn(async move {
                let (id, conversation) = (ride.id.clone(), ride.conversation.clone());
                let outcome = match runner {
                    Some(runner) => runner(ride).await,
                    None => {
                        let jobs = broker.clone();
                        train::run(ride, move |child| {
                            jobs.jobs.adopt(&conversation, child, None)
                        })
                        .await
                    }
                };
                broker.arrive(&id, outcome);
            });
        }
    }

    /// Takes in what became of train `id`'s cars: tells each car's chat, puts back those to wait
    /// for the next train, ends the train's turn and grant and records it.
    fn arrive(&self, id: &str, outcome: Result<train::Outcome, String>) {
        let (snapshot, reports) = {
            let mut state = self.lock();
            let now = Instant::now();
            let Some(line_id) = state
                .lines
                .iter()
                .find(|(_, line)| line.running.as_ref().is_some_and(|r| r.id == id))
                .map(|(line_id, _)| line_id.clone())
            else {
                return;
            };
            let (running, repository, branch, turn) = {
                let line = state.lines.get_mut(&line_id).expect("the train's line");
                let running = line.running.take().expect("the train on its way");
                (
                    running,
                    line.repository.clone(),
                    line.config.branch.clone(),
                    line.turn.take(),
                )
            };
            let took = now.saturating_duration_since(running.started);
            let mut landed = vec![];
            let mut ejected = vec![];
            let mut requeued = vec![];
            let (sha, note, error) = match &outcome {
                Ok(outcome) => {
                    for car in &running.cars {
                        if outcome.landed.contains(&car.id) {
                            landed.push(car.clone());
                        } else if let Some(out) = outcome.ejected.iter().find(|e| e.id == car.id) {
                            ejected.push((car.clone(), out.reason.clone(), out.log.clone(), false));
                        } else {
                            requeued.push(car.clone());
                        }
                    }
                    (outcome.sha.clone(), outcome.note.clone(), None)
                }
                Err(error) => {
                    let failures = {
                        let line = state.lines.get_mut(&line_id).expect("the train's line");
                        line.failures += 1;
                        line.failures
                    };
                    if failures >= train::FAILURES {
                        for car in &running.cars {
                            ejected.push((
                                car.clone(),
                                format!(
                                    "the merge train failed {} in a row, the last time with: {}",
                                    plural(failures as usize, "time", "times"),
                                    error.trim().trim_end_matches('.')
                                ),
                                None,
                                true,
                            ));
                        }
                    } else {
                        requeued.extend(running.cars.iter().cloned());
                    }
                    (None, None, Some(error.clone()))
                }
            };
            if outcome.is_ok() {
                if let Some(line) = state.lines.get_mut(&line_id) {
                    line.failures = 0;
                }
            }
            if let Some(line) = state.lines.get_mut(&line_id) {
                if error.is_some() && line.failures >= train::FAILURES {
                    line.failures = 0;
                }
                // Back to the front, in the order they came.
                let mut back = requeued.clone();
                back.append(&mut line.waiting);
                line.waiting = back;
            }
            // The agent that queued it hears, or its chat's own where that one ended.
            let tell = |state: &mut State, car: &train::Car, text: String| {
                state.messages.push(Message {
                    agent: car.agent.clone(),
                    branch: true,
                    ..Message::notice(&car.conversation, text)
                });
            };
            for car in &landed {
                tell(
                    &mut state,
                    car,
                    format!(
                        "your branch {} ({}) landed on {branch} of {repository}{}, on a merge train of {} that ran {}{}.",
                        car.branch,
                        train::short(&car.sha),
                        sha.as_deref()
                            .map(|sha| format!(" at {}", train::short(sha)))
                            .unwrap_or_default(),
                        plural(running.cars.len(), "branch", "branches"),
                        duration(took),
                        note.as_deref()
                            .filter(|n| !n.trim().is_empty())
                            .map(|n| format!(" ({})", n.trim()))
                            .unwrap_or_default()
                    ),
                );
            }
            for (car, reason, log, failed) in &ejected {
                tell(
                    &mut state,
                    car,
                    format!(
                        "your branch {} ({}) left the merge train of {repository} without landing: {}{}. {}",
                        car.branch,
                        train::short(&car.sha),
                        reason.trim().trim_end_matches('.'),
                        log.as_deref()
                            .map(|log| format!(" (log: {log})"))
                            .unwrap_or_default(),
                        if *failed {
                            "Land by hand with pc_reserve and landing: true, or call pc_land again once the train works."
                        } else {
                            "Fix it on your branch, run your pipeline again and call pc_land again."
                        }
                    ),
                );
            }
            for car in &requeued {
                tell(
                    &mut state,
                    car,
                    format!(
                        "your branch {} ({}) waits for the next merge train of {repository}: {}. It goes first.",
                        car.branch,
                        train::short(&car.sha),
                        match (&error, &note) {
                            (Some(error), _) => format!("the train failed: {}", error.trim().trim_end_matches('.')),
                            (None, Some(note)) if !note.trim().is_empty() => format!("the train left it for the next ({})", note.trim()),
                            _ => "the train left it for the next".to_string(),
                        }
                    ),
                );
            }
            // Chats landing by hand hear that the main branch moved under them.
            if !landed.is_empty() {
                let landing_key = format!("landing:{}", named::key(&repository));
                let text = format!(
                    "{branch} of {repository} moved{}: a merge train landed {}. Fetch it and merge it into your branch before you push.",
                    sha.as_deref()
                        .map(|sha| format!(" to {}", train::short(sha)))
                        .unwrap_or_default(),
                    plural(landed.len(), "branch", "branches")
                );
                let by_hand = |t: &&Turn| t.key == landing_key && t.conversation != line_id;
                let turns = state.turns.iter().filter(by_hand);
                let told: Vec<Message> = turns
                    .map(|t| Message {
                        agent: t.agent.clone(),
                        ..Message::notice(&t.conversation, text.clone())
                    })
                    .collect();
                state.messages.extend(told);
                state.landings.push(train::Landing {
                    repository: repository.clone(),
                    sha: sha.clone(),
                    at: now,
                    cars: landed
                        .iter()
                        .map(|car| (car.conversation.clone(), car.purpose.clone()))
                        .collect(),
                });
                let over = state.landings.len().saturating_sub(10);
                state.landings.drain(..over);
            }
            let reports = match turn {
                Some(turn) => self.end_turns(&mut state, |t| t.id == turn, now, "train"),
                None => vec![],
            };
            // Its command ended, and what it ran with it.
            self.end_grants(&mut state, |g| g.conversation == line_id);
            let kind = soon::train_kind(&repository);
            self.keep_time(&mut state, kind, took, error.is_some());
            let car_record = |car: &train::Car, outcome: &str, reason: Option<&String>| {
                json!({
                    "id": car.id,
                    "conversationId": car.conversation,
                    "branch": car.branch,
                    "sha": car.sha,
                    "purpose": car.purpose,
                    "queuedAt": car.queued_at,
                    "outcome": outcome,
                    "reason": reason,
                })
            };
            state.pending.push(json!({
                "kind": "train",
                "id": running.id,
                "repository": repository,
                "startedAt": running.started_at,
                "endedAt": epoch_ms(),
                "heldMs": ms(took),
                "sha": sha,
                "note": note,
                "error": error,
                "dir": running.dir.to_string_lossy(),
                "cars": landed.iter().map(|c| car_record(c, "landed", None))
                    .chain(ejected.iter().map(|(c, reason, _, _)| car_record(c, "ejected", Some(reason))))
                    .chain(requeued.iter().map(|c| car_record(c, "requeued", None)))
                    .collect::<Vec<_>>(),
            }));
            self.board(&mut state, now);
            // A window that waited for it opens now, or holds what it let start beside it.
            let settled = self.settled(&mut state, now);
            (settled.unwrap_or_else(|| self.view(&state)), reports)
        };
        for report in &reports {
            self.keep(report);
        }
        self.flush();
        self.publish(snapshot);
        self.look();
    }

    /// The merge trains and what they landed lately, as text for `conversation`'s agent. Empty when
    /// there are none.
    fn trains_text(&self, state: &State, conversation: &str) -> String {
        let who = |chat: &str| {
            if chat == conversation {
                "this chat".to_string()
            } else {
                self.named(chat)
            }
        };
        let mut text = String::new();
        let mut lines: Vec<&train::Line> = state
            .lines
            .values()
            .filter(|line| line.running.is_some() || !line.waiting.is_empty())
            .collect();
        lines.sort_by(|a, b| a.repository.cmp(&b.repository));
        for line in lines {
            text.push_str(&format!("\nMerge train of {}:", line.repository));
            if let Some(running) = &line.running {
                text.push_str(&format!(
                    " on its way for {}, landing {}",
                    duration(running.started.elapsed()),
                    running
                        .cars
                        .iter()
                        .map(|car| format!(
                            "{} ({}: {})",
                            car.branch,
                            who(&car.conversation),
                            car.purpose
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if !line.waiting.is_empty() {
                text.push_str(&format!(
                    "{} waiting: {}",
                    if line.running.is_some() { ";" } else { "" },
                    line.waiting
                        .iter()
                        .map(|car| format!(
                            "{} ({}, for {})",
                            car.branch,
                            who(&car.conversation),
                            duration(car.queued.elapsed())
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            text.push('.');
        }
        for landing in state.landings.iter().rev().take(3) {
            text.push_str(&format!(
                "\nLanded on {} {} ago{}: {}.",
                landing.repository,
                duration(landing.at.elapsed()),
                landing
                    .sha
                    .as_deref()
                    .map(|sha| format!(" at {}", train::short(sha)))
                    .unwrap_or_default(),
                landing
                    .cars
                    .iter()
                    .map(|(chat, purpose)| format!("{purpose} ({})", who(chat)))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        text
    }

    /// Writes the records waiting for the history (`State::pending`).
    fn flush(&self) {
        let pending = std::mem::take(&mut self.lock().pending);
        for record in pending {
            self.keep(&Report {
                text: String::new(),
                record,
            });
        }
    }

    /// The reservations this computer kept, oldest first, as its history records them.
    pub fn history(&self) -> Vec<Value> {
        self.history
            .as_deref()
            .map(read_history)
            .unwrap_or_default()
    }

    /// Appends a report to this computer's history of reservations.
    fn keep(&self, report: &Report) {
        let Some(path) = &self.history else { return };
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            use std::io::Write;
            // In one piece: written bit by bit, two of the same moment mixed, and neither could be read.
            let _ = file.write_all(format!("{}\n", report.record).as_bytes());
        }
    }
}

/// The reservations a history file holds, one JSON object a line; a line that is not one, such
/// as the end of a write the app did not finish, is left out.
fn read_history(path: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .filter(Value::is_object)
                .collect()
        })
        .unwrap_or_default()
}

/// A job Agent Studio runs for a workflow at the gate (`Broker::ticket`): it waits as a chat's
/// commands wait, for a measurement holding the computer, a build slot or room for a run, and once
/// it may start it counts among the work a window waits for and holds its grant, until it goes.
pub struct Ticket {
    broker: Arc<Broker>,
    id: String,
}
impl Ticket {
    /// The job will run inside a WSL distribution, where nothing tells of its programs.
    pub fn inside_wsl(&self) {
        let mut state = self.broker.lock();
        state.jobs_in_wsl.insert(self.id.clone());
    }

    /// Asks the gate for `command`, which runs in `folder`, as its shell reaches that: Ok once it may
    /// start, else what it waits for: `computer` while a measurement holds it, `build` for a build slot,
    /// `room` for memory to run in.
    pub fn admit(&self, command: &str, folder: &str) -> Result<(), &'static str> {
        let (id, folders) = (self.id.as_str(), [Path::new(folder)]);
        let refused = self
            .broker
            .gate_in(id, command, &folders, Some(id), "pc_wait");
        if refused.is_some() {
            return Err(self.broker.waits_for(id));
        }
        self.broker.job_started(&self.id, command);
        Ok(())
    }

    /// Its command ended by itself, and `failed` or not: the next of its kind is judged by how long it took.
    pub fn took(&self, failed: bool) {
        self.broker.job_took(&self.id, failed);
    }

    /// Waits as `pc_wait` does until what held the job back may have gone, telling `waiting` what
    /// it waits for meanwhile, or until `stop` is cancelled.
    pub async fn wait(
        &self,
        stop: &CancellationToken,
        waiting: &(dyn Fn(&'static str) + Send + Sync),
    ) -> Result<String, String> {
        let (broker, id) = (&self.broker, &self.id);
        self.broker
            .wait(&self.id, stop, &|what| match what {
                Some("held") => waiting("computer"),
                Some(_) => waiting(broker.waits_for(id)),
                None => {}
            })
            .await
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.broker.job_ended(&self.id);
    }
}

/// A `pc_wait` of an agent under way, which tells it what comes, so that no message does
/// (`grant_news`). It counts until the wait ends, whatever ends it.
struct Listening<'a> {
    broker: &'a Broker,
    who: (String, Option<String>),
}
impl<'a> Listening<'a> {
    fn new(broker: &'a Broker, asker: Asker) -> Self {
        let who = asker.who();
        broker.lock().listening.push(who.clone());
        Self { broker, who }
    }
}
impl Drop for Listening<'_> {
    fn drop(&mut self) {
        let mut state = self.broker.lock();
        if let Some(at) = state.listening.iter().position(|who| *who == self.who) {
            state.listening.swap_remove(at);
        }
    }
}

/// Ends a chat's wait when `pc_wait` returns, is stopped or its reply goes.
struct WaitGuard<'a> {
    broker: &'a Broker,
    id: u64,
}
impl Drop for WaitGuard<'_> {
    fn drop(&mut self) {
        let snapshot = {
            let mut state = self.broker.lock();
            if let Some(wait) = state.waits.iter_mut().find(|w| w.id == self.id) {
                wait.until = Some(Instant::now());
            }
            if state.queue.is_empty() {
                state.waits.clear();
            }
            self.broker.view(&state)
        };
        self.broker.tell(&snapshot);
    }
}

/// Gives each name to the first chat in line for it. Returns whether any turn came.
fn grant_turns(turns: &mut [Turn], now: Instant) -> bool {
    let mut seen = HashSet::new();
    let mut changed = false;
    for turn in turns.iter_mut() {
        if seen.insert(turn.key.clone()) && turn.granted.is_none() {
            turn.granted = Some(now);
            turn.granted_at = Some(epoch_ms());
            changed = true;
        }
    }
    changed
}

/// Tells each chat whose agent has rested for `REST_HOLDS` while it holds what other chats wait for,
/// once for each thing it holds: a turn others are in line for, or the computer, whose open window
/// holds all their heavy work. A message ends the rest (`tools::Mail`), where nothing else would
/// before its time. Returns whether any was told.
fn wake_holders(state: &mut State, now: Instant) -> bool {
    let State {
        queue,
        turns,
        messages,
        resting,
        woken,
        ..
    } = state;
    woken.retain(|id| queue.iter().any(|r| r.id == *id) || turns.iter().any(|t| t.id == *id));
    let rests = |run_id: &str| {
        resting
            .get(run_id)
            .is_some_and(|since| now.saturating_duration_since(*since) >= REST_HOLDS)
    };
    let mut told = vec![];
    if let Some(first) = queue
        .first()
        .filter(|r| r.opened.is_some() && rests(&r.run_id))
    {
        told.push((
            &first.id,
            &first.conversation,
            format!(
                "you sleep while this chat holds this computer for its measurement ({}), and other chats' heavy work waits until that ends. Release it with pc_release, unless the measurement still runs.",
                first.purpose
            ),
        ));
    }
    for turn in turns
        .iter()
        .filter(|t| t.granted.is_some() && t.orphaned.is_none() && rests(&t.run_id))
    {
        let others = turns
            .iter()
            .filter(|t| t.key == turn.key && t.granted.is_none())
            .count();
        if others > 0 {
            told.push((
                &turn.id,
                &turn.conversation,
                format!(
                    "you sleep while this chat holds {} ({}), and {} for it. Release it with pc_release ({}), unless work you left running still needs it.",
                    turn.name,
                    turn.purpose,
                    plural(others, "chat waits", "chats wait"),
                    release_hint(turn)
                ),
            ));
        }
    }
    told.retain(|(id, ..)| woken.insert((*id).clone()));
    let woken = !told.is_empty();
    messages.extend(
        told.into_iter()
            .map(|(_, to, text)| Message::notice(to, text)),
    );
    woken
}

/// What of other chats' work a measurement of `scope` holds now, for agents, beside what it `lets` them
/// start.
fn waiting_work(scope: Scope, lets: Lets) -> &'static str {
    match (scope, lets) {
        (_, Lets::Long) => "other chats' games and editors wait",
        (Scope::Computer, Lets::Short) => "what may take other chats more than five minutes waits",
        (Scope::Computer, Lets::Nothing) => "other chats' commands and MCP tool calls wait",
        (Scope::Gpu, Lets::Short) => {
            "other chats' games, editors, longer browser tests and MCP tool calls of programs here wait"
        }
        (Scope::Gpu, Lets::Nothing) => {
            "other chats' games, editors, browser tests and MCP tool calls of programs here wait"
        }
    }
}

/// For how long what `first` holds waits, beside what it `lets` others start, for agents. Until its window opens
/// only a game or an editor is sure to wait for the end of `it`: what keeps the window closed lets more
/// start as it goes on.
fn held_until(first: &Reservation, lets: Lets, it: &str) -> String {
    match first.opened.is_some() || lets == Lets::Long {
        true => format!("until {it} ends"),
        false => "for now".into(),
    }
}

/// How far off the window of `first` may be, for the agents in line for it, and for their users, one of whom
/// asked whether it was stuck (2026-12-30: it sat an hour in `pc_wait` behind a merge train of 103
/// minutes, for a measurement of two, and knew what it waited for, but not that this takes long). How much
/// longer tells no rule that holds for all of it, but what `LONG` says does. Empty while the window may open
/// soon, and where nothing tells. `whose` window it is to who reads it.
fn outlook(first: &Reservation, whose: &str) -> String {
    let far = first.age.filter(|age| *age >= LONG);
    let text = |age: Duration| {
        format!(
            " That may take a while: what {whose} window waits for has run for up to {}, and about half of what has run for half an hour goes on for another quarter of an hour or longer.",
            duration(age)
        )
    };
    far.map(text).unwrap_or_default()
}

/// What an agent hears of a turn that another of its chat asked for and that came `after` a while.
fn another_s_turn(turn: &Turn, after: &str) -> String {
    format!(
        "This chat's turn came{after}, which another agent of it asked for: it holds {} now ({}). Release it with pc_release ({}) unless that agent still needs it.",
        turn.name,
        turn.purpose,
        release_hint(turn)
    )
}

/// How an agent names its turn to release it.
fn release_hint(turn: &Turn) -> String {
    if turn.landing {
        "landing: true".into()
    } else {
        format!("name: \"{}\"", turn.name)
    }
}

/// The builds running on the computer now, besides the call `except`: chats' calls that build,
/// then from `machine`'s compilers the builds no such call stands for, such as a chat's build
/// left in the background, a Claude app session's or one started by hand.
fn running_builds(
    state: &State,
    machine: Option<(&machine::Reading, &machine::Owners)>,
    except: Option<&str>,
) -> Vec<Running> {
    let mut running = vec![];
    let mut tracked = HashSet::new();
    for run in state.runs.values() {
        for (id, call) in &run.calls {
            if Some(id.as_str()) == except || call.unreported {
                continue;
            }
            match call.weight {
                Some(builds::Weight::Build) => {
                    tracked.insert(run.conversation.clone());
                    running.push(Running {
                        conversation: Some(run.conversation.clone()),
                        label: call.label.clone(),
                        known: false,
                    });
                }
                // A build of a few files compiles beside the builds, in no slot of theirs.
                Some(builds::Weight::Light) => {
                    tracked.insert(run.conversation.clone());
                }
                _ => {}
            }
        }
    }
    // So does one left running in the background, which its grant tells.
    for grant in &state.grants {
        if grant.weight == builds::Weight::Light {
            tracked.insert(grant.conversation.clone());
        }
    }
    if let Some((reading, owners)) = machine {
        let known = ceiling::known(state, Instant::now());
        for build in builds::compiling(reading, owners) {
            let what = format!(
                "{} with {}",
                build.name,
                plural(build.compilers, "compiler", "compilers")
            );
            match build.owner {
                machine::Owner::Chat(chat) if tracked.contains(&chat) => {}
                machine::Owner::Chat(chat) => running.push(Running {
                    conversation: Some(chat),
                    label: what,
                    known: owners.line(build.process).any(|one| known.contains(&one)),
                }),
                owner => {
                    let whose = match &owner {
                        machine::Owner::Yours => "a build of yours".to_string(),
                        other => machine::owner_text(other, &|c: &str| c.to_string()),
                    };
                    running.push(Running {
                        conversation: None,
                        label: format!("{}: {what}", capitalized(&whose)),
                        known: false,
                    })
                }
            }
        }
    }
    running
}

/// The kind of build `command` is where it runs, the first of `folders` that is a folder on this
/// computer (requested 2026-12-06): the compilers it drives (`builds::build_signature`), such as
/// `cargo build`, in that folder's repository, every checkout and worktree of one sharing it, or
/// in the folder itself outside one, under which the broker keeps what builds of that kind took
/// at their most (`builds::build_need`). None for a build whose script or tools size it by its
/// grant or by the memory free, and where no folder here is known, as for a chat inside WSL.
fn build_kind(command: &str, folders: &[&Path]) -> Option<String> {
    let kind = builds::build_signature(command)?;
    let folder = folders.iter().find(|folder| folder.is_dir())?;
    let place = named::repository(folder).unwrap_or_else(|| folder.to_string_lossy().into_owned());
    Some(format!("{kind} in {}", named::key(&place)))
}

/// The computer's cores, where no reading tells them.
fn cores() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

/// A call the gate refused, which Claude Code reported as started before it asked the gate: it
/// never ran, so it counts for nothing until it ends. Returns it as it was reported, with its reply.
fn refused_call(state: &mut State, call: Option<&str>) -> Option<(String, Call)> {
    let call = call?;
    state.refused.insert(call.into());
    let mut refused = None;
    for (run_id, run) in state.runs.iter_mut() {
        if let Some(removed) = run.calls.remove(call) {
            refused = Some((run_id.clone(), removed));
        }
    }
    refused
}

/// Gives the grant just taken to the call that asked, whose end then ends it, when Claude Code
/// reported that call before asking the gate, as it does; a call reported only later takes it then
/// (`Broker::tool`). Until 2026-12-16 only the latter happened, so a Claude chat's grant outlived a
/// short build and left a game or a test run, after `GRANT`. Names it for the window too: by that
/// call, with its description, else by `command`.
fn name_grant(state: &mut State, call: Option<&str>, command: &str) {
    let reported = call.and_then(|id| {
        let call = state.runs.values().find_map(|run| run.calls.get(id))?;
        Some((id.to_string(), call.label.clone()))
    });
    if let Some(grant) = state.grants.last_mut() {
        let (reported, label) = reported.unzip();
        grant.command = light::own(command);
        grant.asked = call.map(String::from);
        grant.call = reported;
        grant.label = Some(
            label
                .filter(|label| label.contains('`'))
                .unwrap_or_else(|| command_label(command)),
        );
    }
}

/// The lengths of the command, as its agent wrote it, and of the description a call was reported
/// with (`Call::read`): a CLI hook may put a line of its own before the command.
fn lengths(tool: &ToolActivity) -> (usize, usize) {
    let command = light::own(tool.command().unwrap_or_default());
    (command.len(), tool.detail().map_or(0, str::len))
}

/// The call `tool` reports as running, in the chat `conversation` holding what `turns` say.
fn reported_call(tool: &ToolActivity, turns: &[Turn], conversation: &str) -> Call {
    let command = light::own(tool.command().unwrap_or_default());
    let light = match tool.connected() {
        Some((server, _)) => light::remote_server(server),
        None => {
            !command.is_empty()
                && (light::is_light(&command)
                    || (landing_in(turns, conversation) && light::is_landing_light(&command)))
        }
    };
    let weight = (!light).then(|| builds::weight(&command)).flatten();
    Call {
        label: label_of(tool),
        light,
        // A server's tool may drive a program that renders, as unreal-mcp drives an editor's.
        renders: !light && (tool.connected().is_some() || builds::renders(&command)),
        weight,
        run: weight.and_then(|_| builds::run_kind(&command)),
        background: tool.background,
        stepped: false,
        monitor: tool.is_monitor(),
        lasts: builds::lasts(&command),
        since: epoch_ms(),
        begun: Instant::now(),
        takes: SOON,
        unreported: false,
        agent: tool.claude_agent().map(String::from),
        read: lengths(tool),
        command,
        silent: tool.shell() == Some("powershell"),
    }
}

/// The builds and runs under way (`WorkView`), earliest first: the calls of running replies and of
/// workflows' jobs, what replies left running in the background, and the merge trains' builds,
/// which their grants tell.
fn works(state: &State) -> Vec<WorkView> {
    let called = |conversation: &String, id: &String, call: &Call| {
        // The grant this call took.
        let grant = state
            .grants
            .iter()
            .find(|grant| grant.call.as_ref() == Some(id));
        // What asked for a place alone is no build and no run.
        let weight = call.weight.filter(|w| *w != builds::Weight::Heavy)?;
        Some(WorkView {
            conversation_id: conversation.clone(),
            weight: weight.name(),
            run: call.run,
            label: call.label.clone(),
            since: grant.map_or(call.since, |grant| grant.at_ms),
            bytes: grant.map(|grant| grant.bytes),
            waited_ms: grant.and_then(Grant::waited_ms),
        })
    };
    let mut works: Vec<WorkView> = state
        .runs
        .values()
        .flat_map(|run| {
            run.calls
                .iter()
                .map(|(id, call)| (&run.conversation, id, call))
        })
        .chain(
            state
                .left
                .iter()
                // Unless the reply that goes on reports it now.
                .filter(|left| !state.runs.values().any(|r| r.calls.contains_key(&left.id)))
                .map(|left| (&left.conversation, &left.id, &left.call)),
        )
        .filter(|(_, _, call)| !call.unreported)
        .filter_map(|(conversation, id, call)| called(conversation, id, call))
        .chain(
            state
                .grants
                .iter()
                .filter(|grant| grant.train)
                .map(|grant| WorkView {
                    conversation_id: grant.conversation.clone(),
                    weight: grant.weight.name(),
                    run: None,
                    label: grant.label.clone().unwrap_or_default(),
                    since: grant.at_ms,
                    bytes: Some(grant.bytes),
                    waited_ms: grant.waited_ms(),
                }),
        )
        .collect();
    works.sort_by(|a, b| {
        (a.since, &a.conversation_id, &a.label).cmp(&(b.since, &b.conversation_id, &b.label))
    });
    works
}

/// Notes the builds running now and the memory new work may start on (`available`), which the window
/// shows while builds or runs wait for room. Returns whether that changed enough to show again: memory
/// moves all the time, so only by half a gigabyte.
fn note_builds(state: &mut State, running: &[Running], available: Option<u64>) -> bool {
    let view = BuildsView {
        running: running
            .iter()
            .map(|build| RunningView {
                conversation_id: build.conversation.clone(),
                label: build.label.clone(),
                since: None,
                in_heavy: build.known,
                waited: false,
            })
            .collect(),
        available,
    };
    let step = |view: &BuildsView| view.available.map(|bytes| bytes / (512 << 20));
    let changed = state
        .building
        .as_ref()
        .is_none_or(|was| was.running != view.running || step(was) != step(&view));
    state.building = Some(view);
    changed
}

/// A command as a label: its first line of its own, in backticks.
fn command_label(command: &str) -> String {
    command
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !light::hook_line(l))
        .map(|line| format!("`{}`", shortened(line, 160)))
        .unwrap_or_else(|| "a build".into())
}

/// The branches on merge trains, waiting or on their way.
fn cars_mut(lines: &mut HashMap<String, train::Line>) -> impl Iterator<Item = &mut train::Car> {
    lines.values_mut().flat_map(|line| {
        let riding = line.running.iter_mut().flat_map(|train| &mut train.cars);
        line.waiting.iter_mut().chain(riding)
    })
}

/// The call `id` of `chat`, which the gate held as `reported`, begins now, in the reply that reported
/// it, or in the one that took it over meanwhile (`Broker::leave`).
fn report_begun(state: &mut State, chat: &str, id: &str, reported: Option<(String, Call)>) {
    let Some((run_id, reported)) = reported else {
        return;
    };
    let mut runs: Vec<(&String, &mut Run)> = state.runs.iter_mut().collect();
    runs.retain(|(id, run)| **id == run_id || run.conversation == chat);
    let run = runs.into_iter().max_by_key(|(id, _)| **id == run_id);
    if let Some((_, run)) = run {
        let begun = Call {
            since: epoch_ms(),
            begun: Instant::now(),
            ..reported
        };
        run.calls.insert(id.into(), begun);
        began(state, id);
    }
}

/// The call `id` begins now (`State::began`).
fn began(state: &mut State, id: &str) {
    let now = Instant::now();
    state
        .began
        .retain(|_, at| now.saturating_duration_since(*at) < IDLE_FOR);
    state.began.insert(id.into(), now);
}

/// Whether `conversation`'s work has stayed idle by every reading that can tell (`Idle`): on this
/// computer, and inside WSL for a chat whose CLI runs there.
fn idle_now(state: &State, conversation: &str, now: Instant) -> bool {
    let Some(idle) = state.idle.get(conversation) else {
        return false;
    };
    idle.here.is_some_and(|s| s.idle(now))
        && (!state.in_wsl.contains(conversation) || wsl_idle(state, idle, now))
}

/// What the last reading of `conversation`'s work found, on this computer and inside WSL for a chat
/// whose CLI runs there. None where none is recent enough to tell.
fn last_read(state: &State, conversation: &str, now: Instant) -> Option<LastRead> {
    let told = |streak: Streak| {
        streak.fresh(now).then_some(LastRead {
            from: streak.from,
            until: streak.read,
            busy: streak.since.is_none(),
        })
    };
    let idle = state.idle.get(conversation)?;
    let here = told(idle.here?)?;
    if !state.in_wsl.contains(conversation) {
        return Some(here);
    }
    let inside = idle.wsl.and_then(told);
    let inside = inside.or_else(|| state.wsl_machine.and_then(told))?;
    Some(LastRead {
        from: here.from.min(inside.from),
        until: here.until.min(inside.until),
        busy: here.busy || inside.busy,
    })
}

/// Whether the last reading of `conversation`'s work found it idle, for however short a time.
fn quiet_now(state: &State, conversation: &str, now: Instant) -> bool {
    last_read(state, conversation, now).is_some_and(|read| !read.busy)
}

/// Whether a WSL chat's work inside WSL has stayed idle: by fresh readings there, or, when none
/// could read it lately (a WSL that stopped answering reads nothing), by WSL's virtual machine,
/// whose idle leaves nothing inside it busy.
fn wsl_idle(state: &State, idle: &Idle, now: Instant) -> bool {
    match idle.wsl.filter(|s| s.fresh(now)) {
        Some(inside) => inside.idle(now),
        None => state.wsl_machine.is_some_and(|s| s.idle(now)),
    }
}

/// Takes what this computer found WSL's virtual machine kept busy between `from` and `now`, in
/// cores (`machine::wsl_cores`).
fn heard_machine(state: &mut State, cores: f64, from: Instant, now: Instant) {
    state.wsl_machine = Some(Streak::heard(
        state.wsl_machine,
        cores >= machine::IDLE_CORE,
        from,
        now,
    ));
}

/// Takes what a reading inside the WSL distributions `places` found between `from` and `now`: the
/// work of each chat of `read` it could read (`heard_work`), and which of them gave no answer
/// (`silent`).
fn heard_inside(
    state: &mut State,
    read: impl IntoIterator<Item = String>,
    work: &HashMap<String, f64>,
    places: &HashSet<String>,
    silent: &HashSet<String>,
    from: Instant,
    now: Instant,
) {
    heard_work(state, true, read, work, from, now);
    for distribution in places {
        if silent.contains(distribution) {
            state.silent.entry(distribution.clone()).or_insert(from);
        } else {
            state.silent.remove(distribution);
        }
    }
}

/// The chats a reading inside WSL should tell of now, of those whose CLIs run there (the caller
/// keeps those): while the first reservation's window waits, every other chat with work in progress
/// (`items`), at once; while it is open, every `WSL_DURING`, the chats whose idle work it opened
/// beside, so that such work is named when it wakes, as a chat's on this computer is. One reading
/// at a time.
fn wanted_inside(state: &State, items: &[Item], now: Instant) -> HashSet<String> {
    let Some(first) = state.queue.first().filter(|_| !state.reading_wsl) else {
        return HashSet::new();
    };
    if first.opened.is_none() {
        return items
            .iter()
            .filter(|i| i.in_progress && !i.light && i.conversation != first.conversation)
            .map(|i| i.conversation.clone())
            .collect();
    }
    if state
        .read_wsl_at
        .is_some_and(|at| now.saturating_duration_since(at) < WSL_DURING)
    {
        return HashSet::new();
    }
    first
        .others
        .iter()
        .filter(|s| s.idle && !s.woke && s.until.is_none())
        .map(|s| s.conversation.clone())
        .collect()
}

/// Takes what readings found of chats' work between `from` and `now`, in cores, on this computer
/// or inside WSL. Each chat of `read` that `work` lacks could not be read: on this computer it
/// counts as busy; inside WSL it tells nothing, since a WSL that stopped answering reads none, and
/// WSL's virtual machine judges its work then (`wsl_idle`).
fn heard_work(
    state: &mut State,
    wsl: bool,
    read: impl IntoIterator<Item = String>,
    work: &HashMap<String, f64>,
    from: Instant,
    now: Instant,
) {
    for conversation in read {
        let cores = work.get(&conversation);
        if wsl && cores.is_none() {
            continue;
        }
        let busy = cores.is_none_or(|cores| *cores >= machine::IDLE_CORE);
        let idle = state.idle.entry(conversation).or_default();
        let streak = if wsl { &mut idle.wsl } else { &mut idle.here };
        *streak = Some(Streak::heard(*streak, busy, from, now));
    }
}

/// The work other chats run now: their commands, and the background work their CLIs keep.
fn items(state: &State, background: &[BackgroundWork], now: Instant) -> Vec<Item> {
    // What a chat did before its call began says nothing of that call: a window opened beside a test
    // run of a second, whose chat had been thinking until then.
    let lasted = |key: &str| {
        let at = state.began.get(key);
        at.is_none_or(|at| now.saturating_duration_since(*at) >= IDLE_FOR)
    };
    let listed: HashSet<&str> = background.iter().map(|work| work.id.as_str()).collect();
    let listed = &listed;
    let first = state.queue.first();
    let let_go = move |id: &str| first.is_some_and(|first| first.lets_go(id));
    let mut items: Vec<Item> = state
        .runs
        .values()
        .flat_map(|run| {
            let idle = idle_now(state, &run.conversation, now);
            let quiet = quiet_now(state, &run.conversation, now);
            run.calls.iter().map(move |(id, call)| Item {
                key: id.clone(),
                conversation: run.conversation.clone(),
                label: call.label.clone(),
                light: call.light,
                renders: call.renders,
                in_progress: !let_go(id),
                background: call.background || listed.contains(id.as_str()),
                kept: false,
                let_go: let_go(id),
                lasts: call.lasts,
                idle: idle && lasted(id) && !call.may_go_on(now),
                quiet,
                ran: now.saturating_duration_since(call.begun),
                takes: call.takes,
            })
        })
        .collect();
    // A merge train on its way works like a chat's command, rendering nothing.
    for (id, line) in &state.lines {
        if let Some(running) = &line.running {
            items.push(Item {
                key: running.id.clone(),
                conversation: id.clone(),
                label: format!(
                    "landing {} on {}",
                    plural(running.cars.len(), "branch", "branches"),
                    line.config.branch
                ),
                light: false,
                renders: false,
                in_progress: true,
                background: false,
                kept: false,
                let_go: false,
                lasts: None,
                idle: false,
                quiet: false,
                ran: now.saturating_duration_since(running.started),
                takes: running.takes,
            });
        }
    }
    let running: HashSet<&str> = state
        .runs
        .values()
        .map(|r| r.conversation.as_str())
        .collect();
    for work in background {
        if items.iter().any(|item| item.key == work.id) {
            continue;
        }
        items.push(Item {
            key: work.id.clone(),
            conversation: work.conversation.clone(),
            label: format!("background {}", work.label),
            light: false,
            renders: builds::renders(&work.label),
            in_progress: running.contains(work.conversation.as_str()) && !let_go(&work.id),
            background: true,
            kept: true,
            let_go: let_go(&work.id),
            lasts: work.lasts,
            idle: idle_now(state, &work.conversation, now) && lasted(&work.id),
            quiet: quiet_now(state, &work.conversation, now),
            ran: work.ran,
            takes: SOON,
        });
    }
    items.sort_by(|a, b| a.conversation.cmp(&b.conversation).then(a.key.cmp(&b.key)));
    items
}

/// Brings the first reservation up to date with `items`: what keeps its window closed, whether
/// it opens, and what else runs once it is open. Work in progress that has stayed idle never keeps
/// it closed. Returns whether anything changed.
fn settle(state: &mut State, items: &[Item], now: Instant, lull: Duration) -> bool {
    // When a reading last found each chat's work busy.
    let busy: HashMap<String, Instant> = state
        .idle
        .iter()
        .filter_map(|(conversation, idle)| {
            let at = idle
                .here
                .and_then(|s| s.busy)
                .max(idle.wsl.and_then(|s| s.busy))?;
            Some((conversation.clone(), at))
        })
        .collect();
    let reads: Vec<(String, LastRead)> = state
        .idle
        .keys()
        .filter_map(|chat| Some((chat.clone(), last_read(state, chat, now)?)))
        .collect();
    let waiting = behind::waiting(state);
    let Some(first) = state.queue.first_mut() else {
        return false;
    };
    let mut changed = false;
    if first.first.is_none() {
        first.first = Some(now);
        changed = true;
    }
    // A measurement of GPU work alone waits for, and reports beside it, only what renders.
    let scope = first.scope;
    let mut work: Vec<Item> = items
        .iter()
        .filter(|i| {
            i.conversation != first.conversation
                && !i.light
                && (scope == Scope::Computer || i.renders)
        })
        .cloned()
        .collect();
    // A chat asked to hand over keeps the window closed until it does, or its reply ends.
    work.extend(
        first
            .asks
            .iter()
            .filter(|a| a.ended.is_none())
            .map(|a| &a.conversation)
            // One whose background work is being stopped is at it as well.
            .chain(first.stuck.stopping())
            .map(|chat| Item {
                key: format!("{ASK}{chat}"),
                conversation: chat.clone(),
                label: HANDING_OVER.into(),
                light: false,
                renders: true,
                in_progress: true,
                background: false,
                kept: false,
                let_go: false,
                lasts: None,
                idle: false,
                quiet: false,
                ran: Duration::ZERO,
                takes: SOON,
            }),
    );
    let others: Vec<&Item> = work.iter().collect();
    if first.opened.is_none() {
        first.note_work(items, reads, now);
        let blocking: Vec<&Item> = others
            .iter()
            .copied()
            .filter(|i| i.in_progress && !i.idle)
            .collect();
        let mut blockers = std::mem::take(&mut first.blockers);
        let older = |item: &Item| first.is_older(item, now);
        changed |= track(&mut blockers, &blocking, now, older, |i| first.let_in(i));
        first.blockers = blockers;
        changed |= first.note_lets(&blocking, now);
        first.note_stuck(&blocking, &waiting, now);
        if blocking.is_empty() {
            first.opened = Some(now);
            first.opened_at = Some(epoch_ms());
            first.had_opened = true;
            // From its window on, other chats' new work waits.
            first.holding.get_or_insert(now);
            changed = true;
        } else if first.holding.is_none()
            && now.saturating_duration_since(first.first.unwrap_or(now)) >= lull
        {
            // No lull came in time: other chats' new work waits from now on, so the work
            // running now, and what it lets start beside it (`Lets`), is the last to finish before
            // the window.
            first.holding = Some(now);
            changed = true;
        }
    }
    if first.opened.is_some() {
        changed |= track(&mut first.others, &others, now, |_| false, |_| false);
        // Idle work the window opened beside that a reading then found busy ran beside it.
        for span in first.others.iter_mut().filter(|s| s.idle && !s.woke) {
            let until = span.until.unwrap_or(now);
            if busy
                .get(&span.conversation)
                .is_some_and(|at| *at > span.from && *at <= until)
            {
                span.woke = true;
                changed = true;
            }
        }
    }
    changed
}

/// Starts a span for each item not yet followed, ends those whose work ended, and names the
/// others as their work is now known: a call's first report may lack its command. `older` tells
/// which is older work (`Span::older`): one that becomes so, or ceases to be, goes on as another
/// span in its place (`Reservation::since`). `let_in` tells which was let in as it began.
fn track(
    spans: &mut Vec<Span>,
    items: &[&Item],
    now: Instant,
    older: impl Fn(&Item) -> bool,
    let_in: impl Fn(&Item) -> bool,
) -> bool {
    let mut changed = false;
    let live: HashMap<&str, &Item> = items.iter().map(|i| (i.key.as_str(), *i)).collect();
    for at in (0..spans.len()).rev() {
        let span = &mut spans[at];
        if span.until.is_some() {
            continue;
        }
        let Some(item) = live.get(span.key.as_str()) else {
            span.until = Some(now);
            changed = true;
            continue;
        };
        if item.label != span.label {
            span.label = item.label.clone();
            changed = true;
        }
        if older(item) != span.older {
            let goes_on = Span {
                from: now,
                older: !span.older,
                ..span.clone()
            };
            span.until = Some(now);
            spans.insert(at + 1, goes_on);
            changed = true;
        }
    }
    for item in items {
        if !spans.iter().any(|s| s.until.is_none() && s.key == item.key) {
            spans.push(Span {
                key: item.key.clone(),
                conversation: item.conversation.clone(),
                label: item.label.clone(),
                background: item.kept || item.let_go,
                idle: item.idle,
                woke: false,
                from: now,
                until: None,
                older: older(item),
                let_in: let_in(item),
            });
            changed = true;
        }
    }
    changed
}

/// Other chats' work during `r`'s window, by chat and label: what stayed idle, then what ran,
/// busy from the start or once a reading found it so. Calls the gate refused never ran.
type Summed = Vec<(String, String, Duration)>;
fn beside_spans(r: &Reservation, now: Instant) -> (Summed, Summed) {
    let (idle, busy): (Vec<Span>, Vec<Span>) = r
        .others
        .iter()
        .filter(|s| !r.refused_calls.contains(&s.key))
        .cloned()
        .partition(|s| s.idle && !s.woke);
    (summed(&idle, now), summed(&busy, now))
}

/// Spans by chat and label, each with the time they ran up to `end`, longest first.
fn summed(spans: &[Span], end: Instant) -> Vec<(String, String, Duration)> {
    let mut sums: Vec<(String, String, Duration)> = vec![];
    for span in spans {
        let until = span.until.unwrap_or(end).min(end);
        let time = until.saturating_duration_since(span.from);
        match sums
            .iter_mut()
            .find(|(c, l, _)| *c == span.conversation && *l == span.label)
        {
            Some(sum) => sum.2 += time,
            None => sums.push((span.conversation.clone(), span.label.clone(), time)),
        }
    }
    sums.sort_by_key(|sum| std::cmp::Reverse(sum.2));
    sums
}

/// How long other chats waited for a reservation, and what kept them waiting.
struct Held {
    chats: usize,
    total: Duration,
    /// Time attributed to what kept the window closed, by chat and work, longest first. Time
    /// several things shared is split between them; the rest is the window itself.
    causes: Vec<(String, String, Duration)>,
}
fn held(r: &Reservation, waits: &[Wait], now: Instant) -> Held {
    let start = r.first.unwrap_or(r.asked);
    let blockers = r.kept_closed(now);
    let mut chats = HashSet::new();
    let mut total = Duration::ZERO;
    let mut causes: Vec<(String, String, Duration)> = vec![];
    for wait in waits.iter().filter(|w| w.conversation != r.conversation) {
        let from = wait.from.max(start);
        let until = wait.until.unwrap_or(now).min(now);
        if until <= from {
            continue;
        }
        chats.insert(wait.conversation.as_str());
        total += until - from;
        // While the window was closed, the wait went to what kept it closed.
        let closed_until = r.opened.unwrap_or(now).min(until);
        if closed_until <= from {
            continue;
        }
        let mut points: Vec<Instant> = vec![from, closed_until];
        for span in &blockers {
            for point in [Some(span.from), span.until].into_iter().flatten() {
                if point > from && point < closed_until {
                    points.push(point);
                }
            }
        }
        points.sort();
        points.dedup();
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let active: Vec<&Span> = blockers
                .iter()
                .filter(|s| s.from <= a && s.until.unwrap_or(now) >= b)
                .collect();
            if active.is_empty() {
                continue;
            }
            let share = (b - a) / active.len() as u32;
            for span in active {
                match causes
                    .iter_mut()
                    .find(|(c, l, _)| *c == span.conversation && *l == span.label)
                {
                    Some(cause) => cause.2 += share,
                    None => causes.push((span.conversation.clone(), span.label.clone(), share)),
                }
            }
        }
    }
    causes.sort_by_key(|cause| std::cmp::Reverse(cause.2));
    Held {
        chats: chats.len(),
        total,
        causes,
    }
}

/// A call's label for text: its description, else the first line of its command.
fn label_of(tool: &ToolActivity) -> String {
    if let Some((server, called)) = tool.connected() {
        return format!("{} of {}", shortened(called, 80), shortened(server, 80));
    }
    let command = tool
        .command()
        .and_then(|c| {
            c.lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !light::hook_line(l))
        })
        .map(|line| format!("`{}`", shortened(line, 160)));
    match (tool.detail(), command) {
        (Some(detail), Some(command)) if !detail.trim().is_empty() => {
            format!("{} {command}", shortened(detail.trim(), 120))
        }
        (_, Some(command)) => command,
        (Some(detail), None) => shortened(detail.trim(), 160),
        (None, None) => tool.name.clone(),
    }
}

/// Text cut at a character boundary, for labels only.
fn shortened(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.into(),
    }
}

/// The file beside the history that keeps which processes wait (`hold::save`).
const FROZEN: &str = "frozen.json";
/// What the window knows a heavy program's place in line by (`SlotView::id`), before its number.
const HEAVY: &str = "heavy-";
/// The file beside the history that keeps the memory kinds of runs took at their most.
const PEAKS: &str = "peaks.json";
/// How long a run must have held its grant for its peak to count: one shorter was never read.
const PEAK_AFTER: Duration = Duration::from_secs(10);
/// The folder beside the history where each merge train keeps its cars, result and log.
const TRAINS: &str = "trains";
/// The folder beside the history where each chat's grant is written, for its build scripts.
const GRANTS: &str = "grants";
/// What a chat's commands find in their environment: the chat, the file its grant is written to,
/// and a folder of its own that lasts while the chat stays open (`crate::leases`).
pub const CHAT_ENV: &str = "AGENT_STUDIO_PC_CHAT";
pub const GRANT_ENV: &str = "AGENT_STUDIO_PC_GRANT";

/// The file `conversation`'s builds read the memory they were granted from (`GRANT_ENV`):
/// `{"bytes": …, "weight": "build" | "light" | "run", "grantedAt": …}` while its work holds a
/// grant, and no file otherwise.
pub fn grant_file(data: &Path, conversation: &str) -> PathBuf {
    data.join("reservations")
        .join(GRANTS)
        .join(format!("{}.json", file_safe(conversation)))
}

/// What a chat's CLI is started with for its commands (requested 2026-11-26): which chat it is,
/// where its grant is written, and its lease folder, which goes when the chat is closed.
pub fn chat_env(data: &Path, conversation: &str) -> Vec<(&'static str, String)> {
    vec![
        (CHAT_ENV, conversation.to_string()),
        (
            GRANT_ENV,
            grant_file(data, conversation)
                .to_string_lossy()
                .into_owned(),
        ),
        (
            crate::leases::ENV,
            crate::leases::folder(data, conversation)
                .to_string_lossy()
                .into_owned(),
        ),
    ]
}

/// A chat's id as part of a file name.
fn file_safe(conversation: &str) -> String {
    conversation
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The memory work may still take now, commit on Windows and RAM: what is free less what the work
/// started before still takes, each grant's (`Grant::usual`) less what its chat's processes use now
/// beyond what they used as that began (its `base`, such as the chat's CLI). Of RAM that is what builds
/// of a measured kind usually take: what a script may take in all, granted by the commit there is, left
/// none of it for any other build until it ended. None when the computer cannot be read.
fn available(
    state: &State,
    reading: Option<&machine::Reading>,
    owners: Option<&machine::Owners>,
) -> Option<(u64, u64)> {
    let reading = reading?;
    let (free, ram) = (reading.free(), reading.memory_available);
    if state.grants.is_empty() {
        return Some((free, ram));
    }
    let used = owners
        .map(|owners| {
            chat_memory(reading, owners, |chat| {
                state.grants.iter().any(|g| g.conversation == chat)
            })
        })
        .unwrap_or_default();
    // What each chat's work was granted together, what of it that work usually takes, and what its
    // processes used before the first of it began: which of its agents took what, nothing tells.
    let mut chats: HashMap<&str, (u64, u64, u64)> = HashMap::new();
    for grant in state.grants.iter().filter(|grant| grant.sized()) {
        let its = chats.entry(&grant.conversation).or_insert((0, 0, u64::MAX));
        its.0 += grant.usual.bytes;
        its.1 += if grant.usual.measured {
            grant.usual.bytes
        } else {
            0
        };
        its.2 = its.2.min(grant.base.unwrap_or(0));
    }
    let (mut untaken, mut of_ram) = (0, 0);
    for (chat, (bytes, usually, base)) in chats {
        let taken = used.get(chat).copied().unwrap_or(0).saturating_sub(base);
        untaken += bytes.saturating_sub(taken);
        of_ram += usually.saturating_sub(taken);
    }
    Some((free.saturating_sub(untaken), ram.saturating_sub(of_ram)))
}

/// The memory the processes of each chat `wanted` picks out use in `reading`.
fn chat_memory(
    reading: &machine::Reading,
    owners: &machine::Owners,
    wanted: impl Fn(&str) -> bool,
) -> HashMap<String, u64> {
    let mut used: HashMap<String, u64> = HashMap::new();
    for process in &reading.processes {
        if let machine::Owner::Chat(chat) = owners.of(process.pid) {
            if wanted(&chat) {
                *used.entry(chat).or_default() += process.memory;
            }
        }
    }
    used
}

/// Where `asker`'s work of `weight` stands in line that `call` asks for: in the place that call has, or in one
/// whose call the gate turned back, that of the same `command` first, then of one that starts the same programs
/// (`names`). One whose call the gate still holds is that call's: of two at once one took the place of the
/// other, and its user's word with it. What its user let start is no other command's either.
fn place_of(
    state: &State,
    asker: Asker,
    weight: builds::Weight,
    call: Option<&str>,
    command: &str,
) -> Option<usize> {
    let slots = state.slots.iter().enumerate();
    let own = slots.filter(|(_, wait)| wait.is_for(asker, weight));
    let order = |(at, wait): &(usize, &SlotWait)| {
        let asks = wait.held.as_ref().map(|held| held.id.as_str());
        let again = call.is_some() && asks == call;
        let same = wait.command == command;
        let like = same || ceiling::alike(&wait.command, command);
        let free = again || (!wait.at_gate && (like || !wait.by_user));
        free.then_some((!again, !same, !like, wait.granted.is_none(), *at))
    };
    let (_, _, _, _, at) = own.filter_map(|one| order(&one)).min()?;
    Some(at)
}

/// Records for the history that the wait `wait` for a slot or for room ended (requested
/// 2026-11-27, after a chat's waits for room for its runs left no trace once its reply ended):
/// `started` once its work ran, `unused` when the slot kept for it went to the next, `reply` or
/// `closed` when its chat no longer waited.
fn slot_wait_ended(state: &mut State, wait: &SlotWait, by: &str) {
    let now = Instant::now();
    state.pending.push(json!({
        "kind": "wait",
        "conversationId": wait.conversation,
        "weight": wait.weight.name(),
        "label": wait.label,
        "signature": wait.signature,
        "why": wait.why,
        "needBytes": (wait.weight == builds::Weight::Run || wait.usual.is_some()).then_some(wait.need),
        "askedAt": wait.since_at,
        "grantedAt": wait.granted.map(|at| epoch_ms().saturating_sub(ms(now.saturating_duration_since(at)))),
        "endedAt": epoch_ms(),
        "endedBy": by,
        "waitedMs": ms(wait.waited(now)),
    }));
}

/// Takes the waits `ended` picks out of line, each recorded as ended `by`.
fn end_slot_waits(state: &mut State, ended: impl Fn(&SlotWait) -> bool, by: &str) {
    let (gone, kept): (Vec<SlotWait>, Vec<SlotWait>) = std::mem::take(&mut state.slots)
        .into_iter()
        .partition(ended);
    state.slots = kept;
    for wait in &gone {
        slot_wait_ended(state, wait, by);
    }
}

/// Processes held, by chat and program name, in the order they began.
fn frozen_groups(frozen: &[Frozen]) -> Vec<(String, String, usize)> {
    let mut groups: Vec<(String, String, usize)> = vec![];
    for f in frozen {
        match groups
            .iter_mut()
            .find(|(conversation, name, _)| *conversation == f.conversation && *name == f.name)
        {
            Some(group) => group.2 += 1,
            None => groups.push((f.conversation.clone(), f.name.clone(), 1)),
        }
    }
    groups
}

/// Adds the programs chats left running inside WSL to those found on Windows, largest first.
fn add_left(
    left: &mut HashMap<String, Vec<programs::Program>>,
    inside: HashMap<String, Vec<programs::Program>>,
) {
    for (conversation, programs) in inside {
        let list = left.entry(conversation).or_default();
        list.extend(programs);
        list.sort_by(|a, b| b.memory.cmp(&a.memory).then(a.pid.cmp(&b.pid)));
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn ms(time: Duration) -> u64 {
    time.as_millis().min(u64::MAX as u128) as u64
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(ms)
        .unwrap_or_default()
}

/// A duration as the app writes one: tenths of a second under a minute, then whole seconds with
/// minutes and hours (4.6s, 28m 31s, 1h 7m 32s).
pub fn duration(time: Duration) -> String {
    let tenths = time.as_millis() / 100;
    if tenths < 600 {
        return format!("{}.{}s", tenths / 10, tenths % 10);
    }
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}h {minutes}m {seconds}s")
    } else {
        format!("{minutes}m {seconds}s")
    }
}

#[cfg(test)]
pub(crate) mod busy;
#[cfg(test)]
pub(crate) mod forgotten;
#[cfg(test)]
pub(crate) mod tests;
