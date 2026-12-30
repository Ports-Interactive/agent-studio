//! Background work a Claude chat's CLI keeps running after the reply that started it.
//! A reply follows its own tasks through the tool decoder. When it ends, whatever it left
//! running stays with the parked process, whose output Agent Studio still observes, until
//! the CLI reports each outcome or the process tree is terminated. The running list is
//! transient state for this computer's window; only final outcomes update the saved reply.
//! A reply that hands its process to the conversation's next reply while its sub-agents or
//! native workflows still run leaves their records here: the replies after it route the lines
//! about that work here, and its saved reply receives their calls, messages and outcomes.
//! A parked CLI also begins turns by itself, for a Monitor's event or expiry or a background
//! command's end. Where no reply takes one over (`peer_replies`), the Monitors and background
//! commands it starts are listed from the CLI's own lines, under the last reply, until they end.
//! A chat whose Monitor runs has not finished (requested 2026-12-08), so each list also says
//! whether the chat is monitored: while a Monitor runs, and through the turns the CLI begins for
//! what one reported, in which its agent often arms it again.
//! Each list also tells of those turns themselves (`OwnTurns`): whether one runs, and when the
//! latest of their requests began, which read and refreshed the prompt cache the last reply left.
//! Idle compaction counts from it (src/lib/idle-compact.ts), since it compacted a chat 7 minutes
//! after such a request, 47 minutes before the cache was due to lapse, in the middle of its
//! agent's watch of a pull request (2026-12-14).
mod notes;
mod stops;
pub(crate) mod tells;

pub use stops::stop;
pub use tells::{HAS_READ, TAKEN_BACK};

use crate::live_output;
use crate::pool::OutputObserver;
use crate::protocol::activity::{status, CapturedOutput, ToolActivity, ToolDecoder};
use crate::protocol::prompt_cache;
use crate::protocol::workflow::{Snapshot as Workflows, WorkflowDecoder};
use crate::tool_output::{whole::Whole, Recorder};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

pub const EVENT: &str = "studio-background-work";
const MAX_ELAPSED_MS: u64 = 31_536_000_000;
/// How long the turn the CLI begins for a Monitor that ended, by itself or at its time limit, may
/// take to start: Claude Code 2.1.339 took 6 to 83 ms (probed 2026-12-08).
const REPORT_GRACE: Duration = Duration::from_secs(15);
/// How long another turn may take to follow one, for a report that waited for its end.
const NEXT_TURN_GRACE: Duration = Duration::from_secs(3);
/// An app still here this long after it let go of every chat's CLI to end did not end: an update
/// could not be installed, or something kept the computer on.
const STAYED: Duration = Duration::from_secs(120);
/// How often the window hears of the requests of a turn the CLI began by itself: idle compaction
/// counts in minutes, and a time a minute old only makes it compact a minute sooner.
const REQUESTS_TOLD: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// The tool activity identity of the launching call.
    pub id: String,
    pub run_id: String,
    pub kind: &'static str,
    pub label: String,
    pub elapsed_ms: u64,
    /// Whether it goes on until it is stopped, where its command says (`builds::lasts`), and the CLI's
    /// own id of it, by which it stops it: for this computer's reservations
    /// (`reservations::BackgroundWork`), never shown.
    #[serde(skip)]
    pub lasts: Option<bool>,
    #[serde(skip)]
    pub task: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub conversation_id: String,
    pub runs: Vec<Run>,
    /// Whether the chat goes on by itself once its reply ended: a Monitor runs, or the CLI is in a
    /// turn it began for what one reported, or about to begin it.
    pub monitored: bool,
    /// The turns the CLI began by itself since the last reply, once one began.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<OwnTurns>,
}

/// What the turns the CLI began by itself since the last reply did to the conversation, which no
/// reply records: each of their requests read and refreshed the prompt cache, as a reply's does.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnTurns {
    /// One runs now.
    pub running: bool,
    /// When the latest of their requests began, on this computer's clock (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
    /// The lifetime the latest of them that wrote to the cache gave it, in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl: Option<u64>,
    /// One compacted the conversation, which replaced what the reply left cached.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub compacted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub conversation_id: String,
    pub run_id: String,
    pub tool: ToolActivity,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowOutcome {
    pub conversation_id: String,
    pub run_id: String,
    pub native_workflows: Workflows,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    /// The conversation's running background work, replacing its previous list.
    Snapshot(Snapshot),
    /// The outcome of work that finished after its reply ended, for that saved reply.
    /// Sub-agents of a reply that handed over its process also report their progress so.
    Tool(Box<Outcome>),
    /// The native workflows of a reply that handed over its process, for that saved reply.
    Workflow(Box<WorkflowOutcome>),
    /// What this computer alone keeps of a command a reply left running, which no window is told.
    #[serde(skip)]
    Kept { run_id: String, what: Box<Kept> },
}

/// What a command a reply left running printed.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    /// More of it, as Codex sends it.
    More { tool_id: String, text: String },
    /// All of it, once it ended.
    Output(CapturedOutput),
}

/// A reply that handed its process to the conversation's next reply while its sub-agents or
/// native workflows still ran, with the records the rest of their work updates.
struct Handed {
    run_id: String,
    tools: ToolDecoder,
    workflows: WorkflowDecoder,
    /// Keeps the results of the sub-agents' later calls with that reply's other results.
    outputs: Option<Recorder>,
    /// Knows where the commands of those calls print.
    printing: Option<live_output::Reply>,
}

impl Handed {
    fn running(&self) -> bool {
        self.tools.agents_running() || self.workflows.running()
    }
}

struct Tracked {
    run_id: String,
    /// The latest state its reply reported.
    tool: ToolActivity,
    /// When the call started by this watch's clock. Reported times arrive in whole seconds,
    /// so a report only ever moves it earlier.
    started: Instant,
    /// The reply ended, so this watch reports the outcome instead of its decoder.
    detached: bool,
    /// A turn the CLI began by itself started it, which no reply records: its end only takes
    /// it off the list.
    unseen: bool,
    /// Whether it goes on until it is stopped, where its command says.
    lasts: Option<bool>,
}
/// Whether `command` goes on until it is stopped, where that says so.
fn lasts(command: Option<&str>) -> Option<bool> {
    crate::reservations::builds::lasts(command?)
}

impl Tracked {
    fn start(tool: &ToolActivity) -> Instant {
        let now = Instant::now();
        now.checked_sub(Duration::from_millis(tool.elapsed_ms.unwrap_or(0)))
            .unwrap_or(now)
    }
    fn elapsed(&self) -> u64 {
        (self.started.elapsed().as_millis() as u64)
            .max(self.tool.elapsed_ms.unwrap_or(0))
            .min(MAX_ELAPSED_MS)
    }
    fn run(&self) -> Run {
        let monitor = self.tool.is_monitor();
        Run {
            id: self.tool.id.clone(),
            run_id: self.run_id.clone(),
            kind: if monitor { "monitor" } else { "command" },
            label: self.tool.detail().map(str::to_owned).unwrap_or_else(|| {
                if monitor {
                    "Monitor"
                } else {
                    "Background command"
                }
                .into()
            }),
            elapsed_ms: self.elapsed(),
            lasts: self.lasts,
            task: None,
        }
    }
}

/// What a turn the CLI began by itself for its background work reported, which the reply that
/// takes the turn over shows above its own (`peer_replies::ReportTurn`).
#[derive(Clone, Debug, PartialEq)]
pub struct Reported {
    /// `monitor`, `command`, or `work` when it names neither alone.
    pub kind: &'static str,
    /// What it reported, a line each, in Claude Code's words where it has them.
    pub text: String,
}

/// What a `task_notification` said ended: a Monitor's or a background command's end, which begins
/// a turn of the CLI's own when it comes after the CLI's last request (`Watch::report`).
#[derive(Clone, Debug, PartialEq)]
struct Finished {
    monitor: bool,
    /// The description of the call that started it, when the watch listed that call.
    label: Option<String>,
    /// Claude Code's own line about it, where it says more than the description.
    summary: Option<String>,
    status: String,
}

impl Finished {
    fn new(tracked: Option<&Tracked>, notice: &Value) -> Self {
        let plain = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).collect() };
        let summary = notice["summary"]
            .as_str()
            .map(plain)
            .filter(|s| !s.is_empty());
        let status = notice["status"].as_str().map(plain).unwrap_or_default();
        let Some(tracked) = tracked else {
            return Self {
                monitor: summary.as_deref().is_some_and(|s| s.starts_with("Monitor")),
                label: None,
                summary,
                status,
            };
        };
        let label = tracked.run().label;
        Self {
            monitor: tracked.tool.is_monitor(),
            summary: summary.filter(|s| *s != label),
            label: Some(label),
            status,
        }
    }
    fn text(&self) -> String {
        if let Some(summary) = &self.summary {
            return summary.clone();
        }
        let how = match self.status.as_str() {
            "stopped" | "killed" => "stopped",
            "" | "completed" => "ended",
            other => other,
        };
        match &self.label {
            Some(label) if self.monitor => format!("Monitor \"{label}\" {how}"),
            Some(label) => format!("Background command \"{label}\" {how}"),
            None => format!("Background work {how}"),
        }
    }
}

/// What the turns the CLI began by itself since the last reply did that a reply would have
/// recorded in its reading (`OwnTurns`).
#[derive(Default)]
struct Own {
    /// The prompt cache their requests left.
    cache: prompt_cache::Follow,
    compacted: bool,
    /// When the window last heard of a request of theirs (`REQUESTS_TOLD`).
    told: Option<Instant>,
}

/// What the CLI does about what a Monitor reported while no reply follows.
#[derive(Clone, Copy, Default, PartialEq)]
enum Report {
    #[default]
    None,
    /// A turn may begin for it until this wait, by its number, is over.
    Expected(u64),
    /// A turn the CLI began by itself runs.
    Turn,
}

#[derive(Default)]
struct State {
    tracked: Vec<Tracked>,
    /// Whether the CLI is in a turn, a reply's or one of its own.
    turn: bool,
    report: Report,
    /// The waits for a turn so far, which number them.
    waits: u64,
    /// A Monitor ended while a reply followed: the CLI begins a turn of its own right after that
    /// reply when the report came too late for it.
    report_left: bool,
    /// The app let go of this process to end, while the chat was monitored (`leave`).
    leaving: bool,
    /// CLI task identities and the tool call that launched each one.
    tasks: HashMap<String, String>,
    handed: Vec<Handed>,
    /// The reply that reads the process's output now, if one does.
    following: Option<String>,
    /// The last reply that read it, under which a turn the CLI began by itself lists its work.
    last: Option<String>,
    /// The calls of such a turn that may go on in the background, by call: whether each is a
    /// Monitor, its description, and whether it goes on until it is stopped.
    launches: HashMap<String, (bool, Option<String>, Option<bool>)>,
    /// Outcomes the CLI reported for calls of the reply that follows, by record: one that
    /// ended after the last line its reply read is settled when the reply ends.
    ended: HashMap<String, &'static str>,
    /// The turns the CLI began by itself since the last reply, once one began.
    own: Option<Own>,
    /// What ended since the CLI's last request, which the next turn it begins by itself reports.
    since_request: Vec<Finished>,
    /// What the turn of its own under way, or the last one, began for.
    began_for: Vec<Finished>,
}

impl State {
    /// `tracked` as the list has it, with the task its call became.
    fn run(&self, tracked: &Tracked) -> Run {
        let call = tracked.tool.id.strip_prefix("claude:");
        let mut tasks = self.tasks.iter();
        let task = tasks.find(|(_, by)| Some(by.as_str()) == call);
        Run {
            task: task.map(|(task, _)| task.clone()),
            ..tracked.run()
        }
    }
    /// A turn of the CLI's own begins: what ended since its last request began it.
    fn own_turn_began(&mut self) {
        self.own.get_or_insert_with(Own::default);
        self.began_for = std::mem::take(&mut self.since_request);
    }
    fn monitored(&self) -> bool {
        self.leaving
            || self.report != Report::None
            || self.tracked.iter().any(|t| t.tool.is_monitor())
    }
    fn own_turns(&self) -> Option<OwnTurns> {
        let own = self.own.as_ref()?;
        Some(OwnTurns {
            running: self.turn && self.following.is_none(),
            requested: own.cache.at().map(str::to_owned),
            ttl: own.cache.ttl(),
            compacted: own.compacted,
        })
    }
    /// A request of a turn no reply follows, as its first line or a later one reports its
    /// `message`. Returns whether the window hears of it now: of the first, and then once a
    /// minute at most.
    fn requested(&mut self, message: &Value) -> bool {
        // Claude Code's own messages, such as its usage limit's line, ran no request.
        if message["model"] == crate::protocol::usage_limit::SYNTHETIC_MODEL {
            return false;
        }
        let own = self.own.get_or_insert_with(Own::default);
        let before = own.cache.at().map(str::to_owned);
        own.cache.request(message, prompt_cache::now);
        if own.cache.at() == before.as_deref() {
            return false;
        }
        let due = own.told.is_none_or(|told| told.elapsed() >= REQUESTS_TOLD);
        if due {
            own.told = Some(Instant::now());
        }
        due
    }
    /// The calls of a turn no reply follows that may go on in the background: a Monitor, or a
    /// shell run in the background. Its task's start says whether it did.
    fn note_launches(&mut self, value: &Value) {
        if value["type"] != "assistant" || !value["parent_tool_use_id"].is_null() {
            return;
        }
        for block in value["message"]["content"].as_array().into_iter().flatten() {
            let (Some(call), Some(name)) = (block["id"].as_str(), block["name"].as_str()) else {
                continue;
            };
            let monitor = name == "Monitor";
            let shell = matches!(name, "Bash" | "PowerShell")
                && block["input"]["run_in_background"] == true;
            if block["type"] == "tool_use" && (monitor || shell) {
                let description = block["input"]["description"].as_str().map(str::to_owned);
                let lasts = lasts(block["input"]["command"].as_str());
                self.launches
                    .insert(call.into(), (monitor, description, lasts));
            }
        }
    }
}

pub type Emit = Box<dyn Fn(Event) + Send + Sync>;

pub struct Watch {
    conversation: String,
    state: Mutex<State>,
    emit: Emit,
    stops: stops::Stops,
    tells: tells::Tells,
    /// Itself, for the end of a wait (`expect_turn`).
    me: Weak<Watch>,
}

impl Watch {
    pub fn new(conversation: &str, emit: Emit) -> Arc<Self> {
        Self::with(conversation, emit, tells::Tells::default())
    }
    fn with(conversation: &str, emit: Emit, tells: tells::Tells) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            conversation: conversation.into(),
            state: Mutex::new(State::default()),
            emit,
            stops: stops::Stops::default(),
            tells,
            me: me.clone(),
        })
    }
    fn listed(&self, state: &State) -> Snapshot {
        Snapshot {
            conversation_id: self.conversation.clone(),
            runs: state.tracked.iter().map(|t| state.run(t)).collect(),
            monitored: state.monitored(),
            own: state.own_turns(),
        }
    }
    fn list(&self, state: &State) -> Event {
        Event::Snapshot(self.listed(state))
    }
    fn outcome(&self, tracked: Tracked, status: &str) -> Event {
        let elapsed = tracked.elapsed();
        let mut tool = tracked.tool;
        tool.status = status.into();
        tool.elapsed_ms = Some(elapsed);
        tool.revision += 1;
        Event::Tool(Box::new(Outcome {
            conversation_id: self.conversation.clone(),
            run_id: tracked.run_id,
            tool,
        }))
    }
    /// What the command of `tracked` printed, kept before a window hears that it ended.
    fn keeps(&self, tracked: &Tracked, output: CapturedOutput) -> Event {
        Event::Kept {
            run_id: tracked.run_id.clone(),
            what: Box::new(Kept::Output(output)),
        }
    }
    fn send(&self, events: Vec<Event>) {
        for event in events {
            (self.emit)(event);
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        match self.state.lock() {
            Ok(state) => self.listed(&state),
            Err(_) => self.listed(&State::default()),
        }
    }
    /// What began the turn of the CLI's own under way: what the CLI said ended before it, or else
    /// a Monitor's event, which no line tells of, of the one Monitor running when one alone runs.
    pub fn report(&self) -> Reported {
        let Ok(state) = self.state.lock() else {
            return Reported {
                kind: "work",
                text: "Background work reported".into(),
            };
        };
        if !state.began_for.is_empty() {
            let monitors = state.began_for.iter().filter(|f| f.monitor).count();
            let kind = match monitors {
                0 => "command",
                all if all == state.began_for.len() => "monitor",
                _ => "work",
            };
            let lines: Vec<String> = state.began_for.iter().map(Finished::text).collect();
            return Reported {
                kind,
                text: lines.join("\n"),
            };
        }
        let monitors: Vec<String> = state
            .tracked
            .iter()
            .filter(|t| t.tool.is_monitor())
            .map(|t| t.run().label)
            .collect();
        let (kind, text) = match monitors.as_slice() {
            [one] => ("monitor", format!("Monitor event: \"{one}\"")),
            [] => ("work", "Background work reported".into()),
            _ => ("monitor", "Monitor event".into()),
        };
        Reported { kind, text }
    }
    /// The CLI may begin a turn by itself within `wait`: the chat stays monitored until that turn
    /// ended, or until the wait is over without one.
    fn expect_turn(&self, state: &mut State, wait: Duration) {
        state.waits += 1;
        let number = state.waits;
        state.report = Report::Expected(number);
        let watch = self.me.clone();
        // The CLI's lines are read, and its replies run, on the runtime; a test without one ends
        // the wait itself.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                tokio::time::sleep(wait).await;
                if let Some(watch) = watch.upgrade() {
                    watch.waited(number);
                }
            });
        }
    }
    /// The wait of this number is over: no turn began in it unless another state took its place.
    fn waited(&self, number: u64) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            if state.report == Report::Expected(number) {
                state.report = Report::None;
                if !state.monitored() {
                    events.push(self.list(&state));
                }
            }
        }
        self.send(events);
    }
    /// A Monitor ended, which the CLI reports to its agent: in the turn under way, or in one it
    /// begins at once.
    fn monitor_ended(&self, state: &mut State) {
        if state.following.is_some() {
            state.report_left = true;
        } else if state.report != Report::Turn {
            self.expect_turn(state, REPORT_GRACE);
        }
    }
    /// The start or the end of a turn. One no reply follows, begun while the chat is monitored,
    /// keeps it so until the turn's end, whatever the turn does with its Monitors. Returns whether
    /// the window hears of it: one no reply follows began or ended.
    fn turn_line(&self, state: &mut State, value: &Value) -> bool {
        let (before, was) = (state.own_turns(), state.turn);
        state.turn = value["type"] != "result";
        if state.turn && !was && state.following.is_none() {
            state.own_turn_began();
        }
        let changed = state.own_turns() != before;
        if state.following.is_some() || !state.monitored() {
            return changed;
        }
        if state.turn {
            state.report = Report::Turn;
        } else if state.report != Report::None {
            self.expect_turn(state, NEXT_TURN_GRACE);
        }
        changed
    }
    /// A running reply reported this call. Background launches are listed while they run;
    /// an outcome the reply reports ends the listing, since its history already has it.
    pub fn tool(&self, run_id: &str, tool: &ToolActivity) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            match state.tracked.iter().position(|t| t.tool.id == tool.id) {
                Some(index) if state.tracked[index].detached => {}
                Some(index) if tool.status == "running" => {
                    let tracked = &mut state.tracked[index];
                    tracked.started = tracked.started.min(Tracked::start(tool));
                    tracked.tool = tool.clone();
                }
                Some(index) => {
                    if state.tracked.remove(index).tool.is_monitor() {
                        self.monitor_ended(&mut state);
                    }
                    events.push(self.list(&state));
                }
                None if tool.background && tool.status == "running" => {
                    state.tracked.push(Tracked {
                        run_id: run_id.into(),
                        tool: tool.clone(),
                        started: Tracked::start(tool),
                        detached: false,
                        unseen: false,
                        lasts: lasts(tool.command()),
                    });
                    events.push(self.list(&state));
                }
                None => {}
            }
        }
        self.send(events);
    }
    /// A reply reads the process's output from now on: its decoder reports the calls it makes.
    pub fn follow(&self, run_id: &str) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            let monitored = state.monitored();
            state.following = Some(run_id.into());
            state.launches.clear();
            state.ended.clear();
            state.report = Report::None;
            state.report_left = false;
            state.began_for.clear();
            // Its reading tells of the cache from now on.
            let own = state.own.take().is_some();
            if own || state.monitored() != monitored {
                events.push(self.list(&state));
            }
        }
        self.send(events);
    }
    /// The reply ended. Later outcomes of the work it left running come from this watch, as
    /// does the outcome of work that ended after the last line the reply read, which no one
    /// reported: its notice is read as the CLI writes it, while the reply reads its lines in turn.
    pub fn detach(&self, run_id: &str) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            let own = state.own_turns();
            if state.following.as_deref() == Some(run_id) {
                state.following = None;
            }
            // A turn under way now is the CLI's own, begun after the reply's result.
            if state.turn && state.following.is_none() {
                state.own_turn_began();
            }
            state.last = Some(run_id.into());
            let ended = std::mem::take(&mut state.ended);
            let monitored = state.monitored();
            let mut settled = false;
            let mut index = 0;
            while index < state.tracked.len() {
                let tracked = &mut state.tracked[index];
                if tracked.run_id != run_id || tracked.detached {
                    index += 1;
                    continue;
                }
                match ended.get(&tracked.tool.id) {
                    Some(&outcome) => {
                        let tracked = state.tracked.remove(index);
                        state.report_left |= tracked.tool.is_monitor();
                        events.push(self.outcome(tracked, outcome));
                        settled = true;
                    }
                    None => {
                        tracked.detached = true;
                        index += 1;
                    }
                }
            }
            // A report the reply did not take begins a turn within milliseconds of its result:
            // before this, or any moment now.
            let left = std::mem::take(&mut state.report_left);
            if state.following.is_none() {
                if state.turn && (left || state.monitored()) {
                    state.report = Report::Turn;
                } else if left {
                    self.expect_turn(&mut state, NEXT_TURN_GRACE);
                }
            }
            if settled || state.monitored() != monitored || state.own_turns() != own {
                events.push(self.list(&state));
            }
            if state.following.is_none() {
                self.tells.let_go();
            }
        }
        self.send(events);
    }
    /// A Codex command a reply left running in the background ended: Codex reports it as the
    /// command's `item/completed`, of the turn that began it, once its process exits.
    fn codex_ended(&self, line: &str) {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let params = &value["params"];
        let (Some(thread), Some(item)) =
            (params["threadId"].as_str(), params["item"]["id"].as_str())
        else {
            return;
        };
        let id = format!("codex:{thread}:{item}");
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            // A reply that still follows its own calls reports their outcomes itself.
            let Some(index) = state
                .tracked
                .iter()
                .position(|t| t.detached && t.tool.id == id)
            else {
                return;
            };
            let mut tracked = state.tracked.remove(index);
            let ended = status(params["item"]["status"].as_str().unwrap_or("completed"));
            let outcome = if ended == "running" {
                "complete"
            } else {
                ended
            };
            if let Some(ms) = params["item"]["durationMs"].as_u64() {
                tracked.tool.elapsed_ms = Some(ms.min(MAX_ELAPSED_MS));
            }
            if let Some(text) = params["item"]["aggregatedOutput"].as_str() {
                let code = params["item"]["exitCode"].as_i64();
                let output = tracked.tool.returned(text.into(), code);
                events.push(self.keeps(&tracked, output));
            }
            events.push(self.outcome(tracked, outcome));
            events.push(self.list(&state));
        }
        self.send(events);
    }
    /// Codex sent more of what a command a reply left running prints.
    fn codex_sent(&self, line: &str) {
        let left = |t: &Tracked| t.detached && t.tool.id.starts_with("codex:");
        if !self
            .state
            .lock()
            .is_ok_and(|state| state.tracked.iter().any(left))
        {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let params = &value["params"];
        let (Some(thread), Some(item), Some(text)) = (
            params["threadId"].as_str(),
            params["itemId"].as_str(),
            params["delta"].as_str(),
        ) else {
            return;
        };
        let tool_id = format!("codex:{thread}:{item}");
        let run_id = self.state.lock().ok().and_then(|state| {
            let mut tracked = state.tracked.iter();
            let own = tracked.find(|t| t.detached && t.tool.id == tool_id)?;
            Some(own.run_id.clone())
        });
        if let Some(run_id) = run_id {
            let more = Kept::More {
                tool_id,
                text: text.into(),
            };
            self.send(vec![Event::Kept {
                run_id,
                what: Box::new(more),
            }]);
        }
    }
    /// Each stdout line of the CLI, including while its process is parked between replies. Answers whether it is for
    /// nobody else (`notes`).
    pub fn observe(&self, line: &str) -> bool {
        let is_a_notes = self.is_a_notes(line);
        if !is_a_notes {
            self.takes_note(line);
        }
        is_a_notes
    }
    fn takes_note(&self, line: &str) {
        if line.contains("\"item/completed\"") && line.contains("\"commandExecution\"") {
            return self.codex_ended(line);
        }
        if line.contains("\"item/commandExecution/outputDelta\"") {
            return self.codex_sent(line);
        }
        if line.contains(stops::PREFIX) {
            if let Ok(value) = serde_json::from_str::<Value>(line) {
                if value["type"] == "control_response" {
                    return self.stops.answered(&value);
                }
            }
        }
        let task = line.contains("\"task_") || line.contains("\"background_tasks_changed\"");
        // The start or the end of a turn.
        let turn = line.contains("\"init\"") || line.contains("\"result\"");
        // A Monitor, or a shell run in the background, that a turn no reply follows calls.
        let launch = line.contains("\"tool_use\"")
            && (line.contains("\"Monitor\"") || line.contains("\"run_in_background\""));
        // A request, which reads what ended before it, and of a turn no reply follows refreshes
        // the prompt cache, or such a turn's compaction.
        let request = line.contains("\"message_start\"");
        let own = request
            || line.contains("\"type\":\"assistant\"")
            || line.contains("\"compact_boundary\"");
        if !task && !turn && !launch && !own {
            return;
        }
        // A reply's decoder reads its own calls, requests and compactions.
        if !task && !turn && !request && self.state.lock().map_or(true, |s| s.following.is_some()) {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if value["type"] == "system" {
            self.tells.observe(&value);
        }
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            // The conversation's own lines, not a sub-agent's.
            let parent = value["parent_tool_use_id"].is_null();
            let tell = match (value["type"].as_str(), value["subtype"].as_str()) {
                (Some("assistant"), _) if state.following.is_none() => {
                    state.note_launches(&value);
                    parent && state.requested(&value["message"])
                }
                // A request's response starts with its input, before its first block, and the
                // request read what ended before it.
                (Some("stream_event"), _)
                    if parent && value["event"]["type"] == "message_start" =>
                {
                    state.since_request.clear();
                    state.following.is_none() && state.requested(&value["event"]["message"])
                }
                (Some("system"), Some("compact_boundary"))
                    if state.following.is_none() && parent =>
                {
                    let own = state.own.get_or_insert_with(Own::default);
                    own.cache.compacted();
                    own.compacted = true;
                    true
                }
                (Some("system"), Some("init")) | (Some("result"), _) => {
                    self.turn_line(&mut state, &value)
                }
                (Some("system"), _) => {
                    self.task_line(&mut state, &value, &mut events);
                    false
                }
                _ => false,
            };
            if tell {
                events.push(self.list(&state));
            }
        }
        self.send(events);
    }
    fn task_line(&self, state: &mut State, value: &Value, events: &mut Vec<Event>) {
        let task = value["task_id"].as_str().filter(|id| !id.is_empty());
        let call = value["tool_use_id"].as_str().filter(|id| !id.is_empty());
        match value["subtype"].as_str() {
            Some("task_started") => {
                let (Some(task), Some(call)) = (task, call) else {
                    return;
                };
                state.tasks.insert(task.into(), call.into());
                // A Monitor or background command a turn no reply follows started.
                if state.following.is_some() || value["is_backgrounded"] != true {
                    return;
                }
                let (Some((monitor, description, lasts)), Some(run_id)) =
                    (state.launches.remove(call), state.last.clone())
                else {
                    return;
                };
                let id = format!("claude:{call}");
                if state.tracked.iter().any(|t| t.tool.id == id) {
                    return;
                }
                // The turn that arms a Monitor goes on, whatever began it.
                if monitor {
                    state.report = Report::Turn;
                }
                let description = value["description"].as_str().or(description.as_deref());
                state.tracked.push(Tracked {
                    run_id,
                    tool: ToolActivity::background_launch(call, monitor, description),
                    started: Instant::now(),
                    detached: true,
                    unseen: true,
                    lasts,
                });
                events.push(self.list(state));
            }
            Some("task_notification") => {
                let call = call
                    .map(str::to_owned)
                    .or_else(|| task.and_then(|task| state.tasks.get(task).cloned()));
                let outcome = status(value["status"].as_str().unwrap_or_default());
                if outcome == "running" {
                    return;
                }
                let id = call.map(|call| format!("claude:{call}"));
                // What ended, for the turn of the CLI's own it may begin.
                let tracked = id
                    .as_ref()
                    .and_then(|id| state.tracked.iter().find(|t| &t.tool.id == id));
                let finished = Finished::new(tracked, value);
                state.since_request.push(finished);
                let Some(id) = id else {
                    return;
                };
                match state.tracked.iter().position(|t| t.tool.id == id) {
                    Some(index) if state.tracked[index].detached => {
                        let mut tracked = state.tracked.remove(index);
                        if tracked.tool.is_monitor() {
                            self.monitor_ended(state);
                        }
                        // No reply records a call of a turn the CLI began by itself.
                        if !tracked.unseen {
                            if let Some(whole) = Whole::of(value) {
                                let output = tracked.tool.printed(whole);
                                events.push(self.keeps(&tracked, output));
                            }
                            events.push(self.outcome(tracked, outcome));
                        }
                        events.push(self.list(state));
                    }
                    // A running reply's decoder reports the outcome of its own calls, unless
                    // it ends after the last line the reply reads (`detach`).
                    _ if state.following.is_some() => {
                        state.ended.insert(id, outcome);
                    }
                    _ => {}
                }
            }
            // Every live background task, as the CLI keeps them (it replaces the previous list):
            // work it no longer lists ended, even if no notice said how.
            Some("background_tasks_changed") => {
                let Some(live) = value["tasks"].as_array() else {
                    return;
                };
                let live: HashSet<&str> =
                    live.iter().filter_map(|t| t["task_id"].as_str()).collect();
                let calls = |alive: bool| -> HashSet<String> {
                    state
                        .tasks
                        .iter()
                        .filter(|(task, _)| !alive || live.contains(task.as_str()))
                        .map(|(_, call)| format!("claude:{call}"))
                        .collect()
                };
                let (known, alive) = (calls(false), calls(true));
                let gone: Vec<String> = state
                    .tracked
                    .iter()
                    .map(|t| &t.tool.id)
                    .filter(|id| known.contains(*id) && !alive.contains(*id))
                    .cloned()
                    .collect();
                let mut changed = false;
                for id in gone {
                    let Some(index) = state.tracked.iter().position(|t| t.tool.id == id) else {
                        continue;
                    };
                    if state.tracked[index].detached {
                        let tracked = state.tracked.remove(index);
                        if tracked.tool.is_monitor() {
                            self.monitor_ended(state);
                        }
                        if !tracked.unseen {
                            events.push(self.outcome(tracked, "unknown"));
                        }
                        changed = true;
                    } else {
                        state.ended.entry(id).or_insert("unknown");
                    }
                }
                if changed {
                    events.push(self.list(state));
                }
            }
            _ => {}
        }
    }
    /// The app lets go of every chat's CLI to end: it quits, restarts to update or turns the
    /// computer off. That cuts short what this one's Monitors watch and finishes no chat, so the
    /// chat stays monitored in all that is still told of it, or it would alert as the app leaves.
    pub fn leave(self: &Arc<Self>) {
        match self.state.lock() {
            Ok(mut state) if state.monitored() => state.leaving = true,
            _ => return,
        }
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let watch = self.clone();
            runtime.spawn(async move {
                tokio::time::sleep(STAYED).await;
                watch.stayed();
            });
        }
    }
    /// The app goes on after all, or the chat does in another process: what ended has ended.
    fn stayed(&self) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            if std::mem::take(&mut state.leaving) && !state.monitored() {
                events.push(self.list(&state));
            }
        }
        self.send(events);
    }
    /// The process tree was terminated, taking its background work with it. Calls of a
    /// running reply keep that reply's own stopped or unconfirmed outcome.
    pub fn ended(&self) {
        self.tells.let_go();
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            let tracked = std::mem::take(&mut state.tracked);
            // No turn begins any more for what a Monitor reported, and none of its own runs.
            let report = std::mem::take(&mut state.report);
            state.report_left = false;
            state.turn = false;
            state.since_request.clear();
            state.began_for.clear();
            let own = state.own.take().is_some();
            if !tracked.is_empty() || report != Report::None || own {
                for item in tracked.into_iter().filter(|t| t.detached && !t.unseen) {
                    events.push(self.outcome(item, "cancelled"));
                }
                events.push(self.list(&state));
            }
            for mut handed in std::mem::take(&mut state.handed) {
                let tools = handed.tools.stop_running();
                let workflows = handed.workflows.stop();
                events.extend(self.reports(&handed.run_id, tools, workflows));
            }
        }
        self.send(events);
    }
    fn reports(
        &self,
        run_id: &str,
        tools: Vec<ToolActivity>,
        workflows: Option<Workflows>,
    ) -> Vec<Event> {
        let mut events: Vec<_> = tools
            .into_iter()
            .map(|tool| {
                Event::Tool(Box::new(Outcome {
                    conversation_id: self.conversation.clone(),
                    run_id: run_id.into(),
                    tool,
                }))
            })
            .collect();
        events.extend(workflows.map(|native_workflows| {
            Event::Workflow(Box::new(WorkflowOutcome {
                conversation_id: self.conversation.clone(),
                run_id: run_id.into(),
                native_workflows,
            }))
        }));
        events
    }
    /// A reply handed its process to the next reply while its sub-agents or native workflows
    /// still ran: the rest of their work updates its saved record from here.
    pub fn adopt(
        &self,
        run_id: &str,
        (tools, workflows): (ToolDecoder, WorkflowDecoder),
        outputs: Option<Recorder>,
        printing: Option<live_output::Reply>,
    ) {
        let handed = Handed {
            run_id: run_id.into(),
            tools,
            workflows,
            outputs,
            printing,
        };
        if let Ok(mut state) = self.state.lock() {
            if handed.running() {
                state.handed.push(handed);
            }
        }
    }
    /// Reports a CLI line about the sub-agents or workflows of a reply that handed over the
    /// process to that reply. Returns whether the line was one, which the running reply then
    /// leaves out of its own calls.
    pub fn route(&self, value: &Value) -> bool {
        let mut events = vec![];
        {
            let Ok(mut state) = self.state.lock() else {
                return false;
            };
            let Some(index) = state
                .handed
                .iter()
                .position(|h| h.tools.owns_claude_line(value) || h.workflows.owns(value))
            else {
                return false;
            };
            let handed = &mut state.handed[index];
            let tools = handed.tools.decode("claude", value);
            let outputs = handed.tools.take_outputs();
            if let Some(recorder) = &handed.outputs {
                for output in outputs {
                    recorder.record(output);
                }
            }
            let printing = handed.tools.take_printing();
            if let Some(own) = &handed.printing {
                own.begin(printing);
            }
            let workflows = handed.workflows.decode(value);
            events.extend(self.reports(&handed.run_id, tools, workflows));
            if !handed.running() {
                state.handed.remove(index);
            }
        }
        self.send(events);
        true
    }
    /// A hook the running reply answers for a call of a sub-agent of a reply that handed it
    /// the process, which tells what that sub-agent runs at (`ToolDecoder::claude_hook_input`).
    pub fn hook(&self, value: &Value) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            for handed in state.handed.iter_mut() {
                let tools = handed.tools.claude_hook_input(value);
                if !tools.is_empty() {
                    events.extend(self.reports(&handed.run_id, tools, None));
                    break;
                }
            }
        }
        self.send(events);
    }
    /// Sends the streamed sub-agent text that handed-over records held back.
    pub fn tick(&self) {
        let mut events = vec![];
        if let Ok(mut state) = self.state.lock() {
            for handed in state.handed.iter_mut() {
                let tools = handed.tools.flush();
                events.extend(self.reports(&handed.run_id, tools, None));
            }
        }
        self.send(events);
    }
}

/// Live watches by conversation, so a window that loads later can ask for current lists.
#[derive(Default)]
pub struct Registry {
    watches: Mutex<HashMap<String, Weak<Watch>>>,
    /// What the agents of each conversation have yet to hear, which outlives its watches.
    to_hear: Mutex<HashMap<String, Arc<Mutex<tells::ToHear>>>>,
}

impl Registry {
    fn to_hear(&self, conversation: &str) -> Arc<Mutex<tells::ToHear>> {
        let mut all = tells::lock(&self.to_hear);
        all.retain(|_, own| Arc::strong_count(own) > 1 || !tells::lock(own).is_empty());
        all.entry(conversation.into()).or_default().clone()
    }
    pub fn register(&self, watch: &Arc<Watch>) {
        let earlier = self.watches.lock().ok().and_then(|mut watches| {
            watches.retain(|_, watch| watch.strong_count() > 0);
            watches.insert(watch.conversation.clone(), Arc::downgrade(watch))
        });
        if let Some(earlier) = earlier.and_then(|watch| watch.upgrade()) {
            earlier.stayed();
        }
    }
    /// The watch of a chat whose process lives.
    fn of(&self, conversation: &str) -> Option<Arc<Watch>> {
        self.watches.lock().ok()?.get(conversation)?.upgrade()
    }
    pub fn snapshots(&self) -> Vec<Snapshot> {
        let Ok(watches) = self.watches.lock() else {
            return vec![];
        };
        watches
            .values()
            .filter_map(Weak::upgrade)
            .map(|watch| watch.snapshot())
            .filter(|snapshot| {
                !snapshot.runs.is_empty() || snapshot.monitored || snapshot.own.is_some()
            })
            .collect()
    }
}

/// A watch for one conversation's process, which goes on with the native session `session`, that reports to this
/// computer's window.
pub fn watch(app: &crate::App, conversation: &str, session: &str) -> Arc<Watch> {
    let emitter = app.clone();
    // A reservation of this computer waits for some background work (reservations.rs).
    let reservations = app
        .try_state::<Arc<crate::reservations::Broker>>()
        .map(|broker| broker.inner().clone());
    let live = app
        .try_state::<Arc<live_output::Live>>()
        .map(|live| live.inner().clone());
    let registry = app.try_state::<Registry>();
    let to_hear = registry
        .as_ref()
        .map(|registry| registry.to_hear(conversation))
        .unwrap_or_default();
    tells::lock(&to_hear).begins(session);
    let chat = conversation.to_owned();
    let watch = Watch::with(
        conversation,
        Box::new(move |event| {
            if let Event::Kept { run_id, what } = event {
                return keep(&emitter, live.as_deref(), &chat, &run_id, *what);
            }
            if let (Some(live), Event::Tool(outcome)) = (&live, &event) {
                if outcome.tool.status != "running" {
                    live.ended(&outcome.run_id, &outcome.tool.id);
                }
            }
            let listing = matches!(event, Event::Snapshot(_));
            // What reports after its reply ended goes into that reply's record (reply_record.rs).
            let reported = match &event {
                Event::Snapshot(_) | Event::Kept { .. } => None,
                Event::Tool(outcome) => serde_json::to_value(&outcome.tool).ok().map(|tool| {
                    let event = serde_json::json!({"kind": "tool", "tool": tool});
                    (&outcome.conversation_id, &outcome.run_id, event)
                }),
                Event::Workflow(outcome) => serde_json::to_value(&outcome.native_workflows)
                    .ok()
                    .map(|workflows| {
                        let event =
                            serde_json::json!({"kind": "nativeworkflow", "nativeWorkflows": workflows});
                        (&outcome.conversation_id, &outcome.run_id, event)
                    }),
            };
            if let Some((chat, run, reported)) = reported {
                crate::reply_record::outcome(&emitter, chat, run, reported);
            }
            // A measurement waits for what a taken-over reply's sub-agents run.
            if let (Event::Tool(outcome), Some(broker)) = (&event, &reservations) {
                broker.routed(&outcome.conversation_id, &outcome.tool);
            }
            // The other devices hear which chats Monitors keep at work (devices/presence.rs).
            if let Event::Snapshot(snapshot) = &event {
                crate::devices::monitors(&emitter, snapshot);
            }
            let _ = emitter.emit(EVENT, event);
            if let (true, Some(broker)) = (listing, &reservations) {
                broker.changed();
            }
        }),
        tells::Tells::of(to_hear),
    );
    if let Some(registry) = registry {
        registry.register(&watch);
    }
    watch
}

/// Keeps what a command printed that `run` of the chat `chat` left running.
fn keep(app: &crate::App, live: Option<&live_output::Live>, chat: &str, run: &str, what: Kept) {
    match what {
        Kept::More { tool_id, text } => {
            if let Some(live) = live {
                live.sent(run, &tool_id, &text);
            }
        }
        Kept::Output(mut output) => {
            // Where Codex left its middle out, who watched it saw all of it.
            let all = live.and_then(|live| live.completes(run, &output.tool_id, &output.stdout));
            if let Some(all) = all {
                output.stdout = all;
            }
            if output.holds_something() {
                if let Some(recorder) = Recorder::new(app, chat, run) {
                    recorder.record(output);
                }
            }
        }
    }
}

/// Feed the CLI's output to the account usage observer and the background watch.
pub fn observer(
    usage: Option<OutputObserver>,
    watch: Option<Arc<Watch>>,
) -> Option<OutputObserver> {
    if usage.is_none() && watch.is_none() {
        return None;
    }
    Some(Arc::new(move |line: &str| {
        if let Some(usage) = &usage {
            usage(line);
        }
        watch.as_ref().is_some_and(|watch| watch.observe(line))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::activity::ToolDecoder;
    use serde_json::json;

    fn watch() -> (Arc<Watch>, Arc<Mutex<Vec<Event>>>) {
        let events = Arc::new(Mutex::new(vec![]));
        let sink = events.clone();
        let watch = Watch::new(
            "conversation",
            Box::new(move |event| sink.lock().unwrap().push(event)),
        );
        (watch, events)
    }
    fn taken(events: &Arc<Mutex<Vec<Event>>>) -> Vec<Event> {
        std::mem::take(&mut *events.lock().unwrap())
    }
    /// A hand-over to a measurement stops a chat's background commands by the task each became, and a
    /// window that waits for one alone tells its chat by what it runs (reservations/behind.rs). The
    /// window is told neither.
    #[test]
    fn a_list_names_each_task_and_whether_it_lasts_for_reservations_alone() {
        let (watch, _) = watch();
        let mut decoder = ToolDecoder::default();
        let mut follow = |line: Value| {
            watch.observe(&line.to_string());
            for tool in decoder.decode("claude", &line) {
                watch.tool("run", &tool);
            }
        };
        watch.follow("run");
        follow(
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"serve","name":"Bash","input":{"command":"npm run dev","description":"Serve the page","run_in_background":true}}]}}),
        );
        follow(
            json!({"type":"system","subtype":"task_started","task_id":"b7","tool_use_id":"serve","task_type":"local_bash"}),
        );
        follow(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"serve","content":"Command running in background"}]},"tool_use_result":{"backgroundTaskId":"b7"}}),
        );
        for _ in 0..2 {
            let run = watch.snapshot().runs.remove(0);
            assert_eq!(
                (run.kind, run.label.as_str()),
                ("command", "Serve the page")
            );
            assert_eq!(run.lasts, Some(true));
            assert_eq!(run.task.as_deref(), Some("b7"));
            let shown = serde_json::to_value(&run).unwrap();
            assert!(
                shown.get("lasts").is_none() && shown.get("task").is_none(),
                "{shown}"
            );
            // So it is once its reply ended.
            watch.detach("run");
        }
    }
    fn runs(event: &Event) -> Vec<(&str, &str, &str)> {
        match event {
            Event::Snapshot(snapshot) => snapshot
                .runs
                .iter()
                .map(|r| (r.id.as_str(), r.kind, r.label.as_str()))
                .collect(),
            other => panic!("expected a snapshot: {other:?}"),
        }
    }
    /// Launch a background call through the real decoder, as a reply reports it.
    fn launch(
        decoder: &mut ToolDecoder,
        call: &str,
        name: &str,
        input: Value,
        result: Value,
    ) -> ToolActivity {
        decoder.decode("claude", &json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":call,"name":name,"input":input}]}}));
        decoder.decode("claude", &json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":call,"content":"PRIVATE_OUTPUT"}]},"tool_use_result":result})).remove(0)
    }
    fn line(value: Value) -> String {
        value.to_string()
    }

    /// What this computer kept of the command of `event`, by its run.
    fn kept(event: &Event) -> (&str, &Kept) {
        match event {
            Event::Kept { run_id, what } => (run_id, what),
            other => panic!("nothing was kept: {other:?}"),
        }
    }

    #[test]
    fn what_a_command_left_running_prints_is_kept_on_this_computer() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        decoder.codex_server(&json!({"method":"item/started","params":{"threadId":"thread","turnId":"t","item":{"type":"commandExecution","id":"srv","command":"npm run dev","status":"inProgress"}}}), "thread");
        watch.tool("run-1", &decoder.left_running("codex:thread:srv").unwrap());
        let build = launch(
            &mut decoder,
            "build",
            "Bash",
            json!({"description":"Build","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        watch.tool("run-1", &build);
        let sends = |item: &str| {
            line(
                json!({"method":"item/commandExecution/outputDelta","params":{"threadId":"thread",
                "turnId":"t","itemId":item,"delta":"ready\n"}}),
            )
        };
        taken(&events);
        // While their reply runs its own decoder has them.
        watch.observe(&sends("srv"));
        assert!(taken(&events).is_empty());
        watch.detach("run-1");
        taken(&events);
        watch.observe(&sends("another"));
        assert!(taken(&events).is_empty());
        watch.observe(&sends("srv"));
        let more = Kept::More {
            tool_id: "codex:thread:srv".into(),
            text: "ready\n".into(),
        };
        assert_eq!(kept(&taken(&events)[0]), ("run-1", &more));
        // What they printed is kept before their end is told, which says how much that was.
        watch.observe(&line(
            json!({"method":"item/completed","params":{"threadId":"thread",
            "turnId":"t","item":{"type":"commandExecution","id":"srv","status":"failed",
            "exitCode":7,"aggregatedOutput":"ready\nbye\n"}}}),
        ));
        let ended = taken(&events);
        let (run, Kept::Output(output)) = kept(&ended[0]) else {
            panic!("its output is kept: {:?}", ended[0]);
        };
        assert_eq!((run, output.stdout.as_str()), ("run-1", "ready\nbye\n"));
        assert_eq!(
            outcome_of(&ended[1]),
            ("run-1", "codex:thread:srv", "error")
        );
        let Event::Tool(outcome) = &ended[1] else {
            unreachable!()
        };
        let told = serde_json::to_value(&outcome.tool).unwrap();
        assert_eq!(told["output"], json!({"lines":2,"bytes":10,"exitCode":7}));
        // Claude Code names the file it wrote it to, which its line was told of (`whole::noted`).
        let mut notice = json!({"type":"system","subtype":"task_notification","task_id":"b1",
            "tool_use_id":"build","status":"completed","output_file":"C:\\tasks\\b1.output"});
        notice["studio_output"] = json!({"path":"C:\\tasks\\b1.output","bytes":30,"lines":3,
            "exitCode":0});
        watch.observe(&line(notice));
        let ended = taken(&events);
        let (_, Kept::Output(output)) = kept(&ended[0]) else {
            panic!("its output is kept: {:?}", ended[0]);
        };
        assert_eq!(output.file.as_ref().map(|file| file.bytes), Some(30));
        let Event::Tool(outcome) = &ended[1] else {
            panic!("its end is told: {:?}", ended[1]);
        };
        let told = serde_json::to_value(&outcome.tool).unwrap();
        assert_eq!(told["output"], json!({"lines":3,"bytes":30,"exitCode":0}));
        assert!(!told.to_string().contains("b1.output"), "nor where it lay");
    }

    #[test]
    fn a_codex_command_left_running_is_listed_until_codex_reports_its_end() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        decoder.codex_server(&json!({"method":"item/started","params":{"threadId":"thread","turnId":"t","item":{"type":"commandExecution","id":"srv","command":"npm run dev","processId":"p1","status":"inProgress"}}}), "thread");
        let mut server = decoder.left_running("codex:thread:srv").unwrap();
        assert!(server.background);
        // Only a running call goes on in the background, once.
        assert!(decoder.left_running("codex:thread:srv").is_none());
        assert!(decoder.left_running("codex:thread:other").is_none());
        watch.tool("run-1", &server);
        let listed = taken(&events);
        assert_eq!(
            runs(&listed[0]),
            [("codex:thread:srv", "command", "Background command")]
        );
        watch.detach("run-1");
        taken(&events);
        // Another thread's item, and the reply's own call while it follows, are not this.
        watch.observe(&line(json!({"method":"item/completed","params":{"threadId":"other","turnId":"t","item":{"type":"commandExecution","id":"srv","status":"completed"}}})));
        assert!(taken(&events).is_empty());
        watch.observe(&line(json!({"method":"item/completed","params":{"threadId":"thread","turnId":"t","item":{"type":"commandExecution","id":"srv","status":"failed","exitCode":1,"durationMs":61000}}})));
        let ended = taken(&events);
        let Event::Tool(outcome) = &ended[0] else {
            panic!("expected the outcome");
        };
        assert_eq!(
            (outcome.run_id.as_str(), outcome.tool.status.as_str()),
            ("run-1", "error")
        );
        assert!(outcome.tool.elapsed_ms.unwrap() >= 61000);
        assert!(runs(&ended[1]).is_empty());
        server.status = "complete".into();
        assert!(watch.snapshot().runs.is_empty());
    }

    #[test]
    fn work_left_running_is_listed_until_the_cli_reports_its_outcome() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        let server = launch(
            &mut decoder,
            "server",
            "Bash",
            json!({"description":"Start the preview server","command":"npm run preview","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        let monitor = launch(
            &mut decoder,
            "watch",
            "Monitor",
            json!({"description":"Build failures","command":"tail -f build.log"}),
            json!({"taskId":"b2"}),
        );
        watch.tool("run-1", &server);
        watch.tool("run-1", &monitor);
        let listed = taken(&events);
        assert_eq!(
            runs(listed.last().unwrap()),
            [
                ("claude:server", "command", "Start the preview server"),
                ("claude:watch", "monitor", "Build failures")
            ]
        );
        // The list names work by its description; the call record keeps the command.
        assert!(!serde_json::to_string(&listed)
            .unwrap()
            .contains("npm run preview"));
        // Revisions from the running reply refresh the timer without another list.
        watch.tool("run-1", &server);
        assert!(taken(&events).is_empty());
        // While the reply runs, its decoder reports outcomes, never this watch.
        watch.observe(&line(
            json!({"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"server","task_type":"local_bash"}),
        ));
        watch.observe(&line(
            json!({"type":"system","subtype":"task_notification","task_id":"b2","tool_use_id":"watch","status":"stopped"}),
        ));
        assert!(taken(&events).is_empty());
        watch.detach("run-1");
        {
            let mut state = watch.state.lock().unwrap();
            state.tracked[0].started -= Duration::from_secs(90);
        }
        assert!(watch.snapshot().runs[0].elapsed_ms >= 90_000);
        // A notification without a tool identity resolves through task_started.
        watch.observe(&line(
            json!({"type":"system","subtype":"task_notification","task_id":"b1","status":"completed","summary":"PRIVATE_SUMMARY","output_file":"PRIVATE_PATH"}),
        ));
        let finished = taken(&events);
        let Event::Tool(outcome) = &finished[0] else {
            panic!("expected an outcome")
        };
        assert_eq!(outcome.run_id, "run-1");
        assert_eq!(outcome.tool.id, "claude:server");
        assert_eq!(outcome.tool.status, "complete");
        assert!(outcome.tool.background);
        assert_eq!(outcome.tool.revision, server.revision + 1);
        assert!(outcome.tool.elapsed_ms.unwrap() >= 90_000);
        assert_eq!(
            runs(&finished[1]),
            [("claude:watch", "monitor", "Build failures")]
        );
        let serialized = serde_json::to_string(&finished).unwrap();
        assert!(!serialized.contains("PRIVATE"));
        assert!(serialized.contains("\"kind\":\"tool\""));
        assert!(serialized.contains("\"conversationId\":\"conversation\""));
        // Duplicate, foreign and malformed lines change nothing.
        for text in [
            line(
                json!({"type":"system","subtype":"task_notification","task_id":"b1","status":"completed"}),
            ),
            line(
                json!({"type":"system","subtype":"task_notification","task_id":"other","tool_use_id":"other","status":"failed"}),
            ),
            line(
                json!({"type":"user","subtype":"task_notification","tool_use_id":"watch","status":"failed"}),
            ),
            "{\"type\":\"system\",\"subtype\":\"task_notification\"".into(),
        ] {
            watch.observe(&text);
        }
        assert!(taken(&events).is_empty());
        assert_eq!(watch.snapshot().runs.len(), 1);
    }

    #[test]
    fn a_reported_outcome_ends_the_listing_and_process_end_stops_detached_work() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        let tests = launch(
            &mut decoder,
            "tests",
            "Bash",
            json!({"description":"Run the tests","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        let server = launch(
            &mut decoder,
            "server",
            "PowerShell",
            json!({"description":"Start the server","run_in_background":true}),
            json!({"backgroundTaskId":"b2"}),
        );
        // Foreground calls are never listed.
        let plain = launch(
            &mut decoder,
            "plain",
            "Bash",
            json!({"description":"List files"}),
            json!({"stdout":"PRIVATE_OUTPUT"}),
        );
        for tool in [&tests, &server, &plain] {
            watch.tool("run-1", tool);
        }
        assert_eq!(watch.snapshot().runs.len(), 2);
        let finished = decoder.decode("claude", &json!({"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"tests","status":"completed"})).remove(0);
        watch.tool("run-1", &finished);
        assert_eq!(runs(&taken(&events).pop().unwrap()).len(), 1);
        // The next reply reuses the process; its own work is listed beside the earlier server.
        watch.detach("run-1");
        let mut next = ToolDecoder::default();
        let build = launch(
            &mut next,
            "build",
            "Bash",
            json!({"description":"Build the image","run_in_background":true}),
            json!({"backgroundTaskId":"b3"}),
        );
        watch.tool("run-2", &build);
        assert_eq!(watch.snapshot().runs.len(), 2);
        taken(&events);
        watch.ended();
        let ended = taken(&events);
        assert_eq!(
            ended.len(),
            2,
            "one outcome for the detached server, one empty list"
        );
        let Event::Tool(outcome) = &ended[0] else {
            panic!("expected an outcome")
        };
        assert_eq!(
            (outcome.tool.id.as_str(), outcome.tool.status.as_str()),
            ("claude:server", "cancelled")
        );
        assert!(runs(&ended[1]).is_empty());
        watch.ended();
        assert!(taken(&events).is_empty());
    }

    fn outcome_of(event: &Event) -> (&str, &str, &str) {
        match event {
            Event::Tool(outcome) => (
                outcome.run_id.as_str(),
                outcome.tool.id.as_str(),
                outcome.tool.status.as_str(),
            ),
            _ => panic!("expected an outcome"),
        }
    }
    fn started(task: &str, call: &str, description: &str) -> String {
        line(
            json!({"type":"system","subtype":"task_started","task_id":task,"tool_use_id":call,"description":description,"is_backgrounded":true,"task_type":"local_bash"}),
        )
    }

    #[test]
    fn work_a_turn_of_the_clis_own_starts_is_listed_until_it_ends() {
        // Claude Code 2.1.339, probed 2026-12-08: a Monitor that expires while its chat is
        // parked begins a turn of the CLI's own, whose agent arms it again, and no reply reads
        // that turn. Such a Monitor ran unlisted, so its chat showed no monitor.
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        let first = launch(
            &mut decoder,
            "watch-1",
            "Monitor",
            json!({"description":"PR 5612 activity","command":"./monitor.sh"}),
            json!({"taskId":"b1","timeoutMs":1800000,"persistent":false}),
        );
        watch.observe(&started("b1", "watch-1", "PR 5612 activity"));
        watch.tool("run-1", &first);
        watch.detach("run-1");
        taken(&events);
        // It expires: its reply records how it ended.
        for value in [
            json!({"type":"system","subtype":"task_updated","task_id":"b1","patch":{"status":"killed"}}),
            json!({"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"watch-1","status":"stopped","summary":"PR 5612 activity"}),
            json!({"type":"system","subtype":"background_tasks_changed","tasks":[]}),
        ] {
            watch.observe(&line(value));
        }
        let expired = taken(&events);
        assert_eq!(expired.len(), 2);
        assert_eq!(
            outcome_of(&expired[0]),
            ("run-1", "claude:watch-1", "cancelled")
        );
        assert!(runs(&expired[1]).is_empty());
        // The turn the CLI begins for the expiry arms it again, and starts a watcher command.
        for value in [
            json!({"type":"system","subtype":"init","session_id":"session"}),
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"Re-arming it."},{"type":"tool_use","id":"watch-2","name":"Monitor","input":{"description":"PR 5612 activity","command":"./monitor.sh","timeout_ms":1800000}}]}}),
            json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b2","task_type":"local_bash","description":"PR 5612 activity"}]}),
        ] {
            watch.observe(&line(value));
        }
        watch.observe(&started("b2", "watch-2", "PR 5612 activity"));
        for value in [
            json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"watch-2","content":"Monitor started (task b2)"}]},"tool_use_result":{"taskId":"b2","timeoutMs":1800000,"persistent":false}}),
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"poll","name":"Bash","input":{"command":"./watch-develop.sh","description":"Watch develop","run_in_background":true}},{"type":"tool_use","id":"look","name":"Bash","input":{"command":"gh pr view","description":"Read the PR"}}]}}),
        ] {
            watch.observe(&line(value));
        }
        watch.observe(&started("b3", "poll", "Watch develop"));
        watch.observe(&line(
            json!({"type":"system","subtype":"task_started","task_id":"b4","tool_use_id":"look","is_backgrounded":false,"task_type":"local_bash"}),
        ));
        let rearmed = taken(&events);
        // The turn's start and its first request, then each launch.
        assert_eq!(
            lists(rearmed.clone()),
            [(0, true), (0, true), (1, true), (2, true)]
        );
        assert_eq!(
            runs(rearmed.last().unwrap()),
            [
                ("claude:watch-2", "monitor", "PR 5612 activity"),
                ("claude:poll", "command", "Watch develop")
            ]
        );
        // Listed under the last reply.
        assert!(watch
            .snapshot()
            .runs
            .iter()
            .all(|run| run.run_id == "run-1"));
        // Its end takes it off the list. No reply records its call.
        watch.observe(&line(
            json!({"type":"system","subtype":"task_notification","task_id":"b2","tool_use_id":"watch-2","status":"completed"}),
        ));
        let ended = taken(&events);
        assert_eq!(ended.len(), 1);
        assert_eq!(
            runs(&ended[0]),
            [("claude:poll", "command", "Watch develop")]
        );
        // A reply's own calls are its decoder's, which reports those it leaves running. The turn
        // it finds under way keeps its chat monitored no longer.
        watch.follow("run-2");
        assert_eq!(lists(taken(&events)), [(1, false)]);
        watch.observe(&line(
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"watch-3","name":"Monitor","input":{"description":"Own"}}]}}),
        ));
        watch.observe(&started("b5", "watch-3", "Own"));
        assert!(taken(&events).is_empty());
        // Its process ends: only the list changes for work no reply records.
        watch.ended();
        let stopped = taken(&events);
        assert_eq!(stopped.len(), 1);
        assert!(runs(&stopped[0]).is_empty());
    }

    fn init() -> String {
        line(
            json!({"type":"system","subtype":"init","session_id":"session","tools":["Bash","Monitor"]}),
        )
    }
    /// A turn's last line, as Claude Code writes it: its type is not its first key.
    fn result(origin: &str) -> String {
        line(json!({"result":"Done.","subtype":"success","origin":{"kind":origin},"type":"result"}))
    }
    /// How many runs each list the watch sent holds, and whether it says its chat is monitored.
    fn lists(events: Vec<Event>) -> Vec<(usize, bool)> {
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::Snapshot(snapshot) => Some((snapshot.runs.len(), snapshot.monitored)),
                _ => None,
            })
            .collect()
    }
    fn ended(task: &str, call: &str, status: &str) -> [String; 2] {
        [
            line(
                json!({"type":"system","subtype":"task_notification","task_id":task,"tool_use_id":call,"status":status}),
            ),
            line(json!({"type":"system","subtype":"background_tasks_changed","tasks":[]})),
        ]
    }
    /// A reply that left one Monitor running, and its process parked.
    fn left_monitor(watch: &Watch) {
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        watch.observe(&init());
        let monitor = launch(
            &mut decoder,
            "watch-1",
            "Monitor",
            json!({"description":"CI","command":"./ci.sh"}),
            json!({"taskId":"b1","timeoutMs":1800000,"persistent":false}),
        );
        watch.observe(&started("b1", "watch-1", "CI"));
        watch.tool("run-1", &monitor);
        watch.observe(&result("human"));
        watch.detach("run-1");
    }
    async fn pass(seconds: f64) {
        tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_chat_stays_monitored_through_the_turns_its_monitors_begin() {
        // Claude Code 2.1.339, probed 2026-12-08: a Monitor's event, its exit and its expiry each
        // begin a turn of the CLI's own within a tenth of a second.
        let (watch, events) = watch();
        left_monitor(&watch);
        assert_eq!(lists(taken(&events)), [(1, true)]);
        // An event's turn, while it runs on: the window hears of its start and its end alone.
        watch.observe(&init());
        pass(90.0).await;
        watch.observe(&result("task-notification"));
        pass(60.0).await;
        assert_eq!(lists(taken(&events)), [(1, true), (1, true)]);
        assert!(watch.snapshot().monitored);
        // It expires, and the turn the CLI begins for that arms it again.
        for text in ended("b1", "watch-1", "stopped") {
            watch.observe(&text);
        }
        assert_eq!(lists(taken(&events)), [(0, true)]);
        pass(0.08).await;
        watch.observe(&init());
        // However long that turn takes.
        pass(240.0).await;
        watch.observe(&line(
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"watch-2","name":"Monitor","input":{"description":"CI","command":"./ci.sh"}}]}}),
        ));
        watch.observe(&started("b2", "watch-2", "CI"));
        watch.observe(&result("task-notification"));
        pass(60.0).await;
        // The turn's start, its request, the Monitor it armed and its end.
        assert_eq!(
            lists(taken(&events)),
            [(0, true), (0, true), (1, true), (1, true)]
        );
        // That one exits by itself. Its report's turn is the last: none follows it.
        for text in ended("b2", "watch-2", "completed") {
            watch.observe(&text);
        }
        pass(0.01).await;
        watch.observe(&init());
        pass(45.0).await;
        // A report that waited for a turn's end begins the next at once.
        watch.observe(&result("task-notification"));
        pass(0.01).await;
        watch.observe(&init());
        pass(45.0).await;
        assert_eq!(
            lists(taken(&events)),
            [(0, true), (0, true), (0, true), (0, true)]
        );
        watch.observe(&result("task-notification"));
        pass(2.9).await;
        assert!(watch.snapshot().monitored);
        assert_eq!(lists(taken(&events)), [(0, true)]);
        pass(0.2).await;
        assert_eq!(lists(taken(&events)), [(0, false)]);
        assert!(!watch.snapshot().monitored);
    }

    #[tokio::test(start_paused = true)]
    async fn a_monitor_whose_end_begins_no_turn_keeps_its_chat_monitored_for_a_moment() {
        let (watch, events) = watch();
        let registry = Registry::default();
        registry.register(&watch);
        left_monitor(&watch);
        for text in ended("b1", "watch-1", "stopped") {
            watch.observe(&text);
        }
        taken(&events);
        // A window that loads meanwhile hears of it, with nothing left to list.
        let heard = registry.snapshots();
        assert!(heard.len() == 1 && heard[0].runs.is_empty() && heard[0].monitored);
        pass(14.9).await;
        assert!(taken(&events).is_empty());
        pass(0.2).await;
        assert_eq!(lists(taken(&events)), [(0, false)]);
        assert!(registry.snapshots().is_empty());
        // What only a turn about its end kept ends at once with the process.
        let (released, events) = self::watch();
        left_monitor(&released);
        for text in ended("b1", "watch-1", "stopped") {
            released.observe(&text);
        }
        released.observe(&init());
        taken(&events);
        released.ended();
        assert_eq!(lists(taken(&events)), [(0, false)]);
        pass(60.0).await;
        released.ended();
        assert!(taken(&events).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_app_that_ends_finishes_no_chat_whose_monitor_runs() {
        let (watch, events) = watch();
        left_monitor(&watch);
        taken(&events);
        watch.leave();
        assert!(taken(&events).is_empty());
        // Its reply records that the Monitor was stopped, while the chat counts as monitored.
        watch.ended();
        let left = taken(&events);
        assert_eq!(
            outcome_of(&left[0]),
            ("run-1", "claude:watch-1", "cancelled")
        );
        assert_eq!(lists(left), [(0, true)]);
        // An app still here two minutes later did not end.
        pass(119.0).await;
        assert!(taken(&events).is_empty());
        pass(1.1).await;
        assert_eq!(lists(taken(&events)), [(0, false)]);

        // So did one whose chat goes on in another process.
        let registry = Registry::default();
        let (first, events) = self::watch();
        registry.register(&first);
        left_monitor(&first);
        first.leave();
        first.ended();
        taken(&events);
        let (second, _) = self::watch();
        registry.register(&second);
        assert_eq!(lists(taken(&events)), [(0, false)]);
        pass(130.0).await;
        assert!(taken(&events).is_empty());

        // A chat without one has nothing to keep.
        let (idle, events) = self::watch();
        idle.leave();
        idle.ended();
        pass(130.0).await;
        assert!(taken(&events).is_empty() && !idle.snapshot().monitored);
    }

    #[tokio::test(start_paused = true)]
    async fn a_monitor_that_ends_during_a_reply_may_begin_a_turn_right_after_it() {
        // Its report comes too late for the reply when the reply writes its last message: the
        // CLI begins a turn 6 ms after the reply's result (probed 2026-12-08), which the reply
        // leaves before the watch hears of its end, or just after.
        for began_first in [true, false] {
            let (watch, events) = watch();
            let mut decoder = ToolDecoder::default();
            watch.follow("run-1");
            watch.observe(&init());
            let monitor = launch(
                &mut decoder,
                "watch-1",
                "Monitor",
                json!({"description":"CI"}),
                json!({"taskId":"b1"}),
            );
            watch.observe(&started("b1", "watch-1", "CI"));
            watch.tool("run-1", &monitor);
            let end = ended("b1", "watch-1", "completed");
            watch.observe(&end[0]);
            let told = decoder
                .decode("claude", &serde_json::from_str(&end[0]).unwrap())
                .remove(0);
            watch.tool("run-1", &told);
            watch.observe(&result("human"));
            assert!(!watch.snapshot().monitored);
            taken(&events);
            if began_first {
                watch.observe(&init());
            }
            watch.detach("run-1");
            assert_eq!(lists(taken(&events)), [(0, true)]);
            assert_eq!(
                watch.snapshot().own.map(|own| own.running),
                began_first.then_some(true)
            );
            if !began_first {
                pass(0.01).await;
                watch.observe(&init());
            }
            pass(120.0).await;
            // The window hears of a turn that began after the reply left.
            let begun = if began_first { vec![] } else { vec![(0, true)] };
            assert_eq!(lists(taken(&events)), begun);
            watch.observe(&result("task-notification"));
            pass(3.1).await;
            assert_eq!(lists(taken(&events)), [(0, true), (0, false)]);
        }
        // A reply that took the report is followed by none.
        let (watch, events) = watch();
        left_monitor(&watch);
        watch.follow("run-2");
        for text in ended("b1", "watch-1", "completed") {
            watch.observe(&text);
        }
        watch.observe(&result("human"));
        watch.detach("run-2");
        taken(&events);
        assert!(watch.snapshot().monitored);
        pass(3.1).await;
        assert_eq!(lists(taken(&events)), [(0, false)]);
    }

    #[tokio::test(start_paused = true)]
    async fn background_commands_and_their_turns_never_keep_a_chat_monitored() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        let server = launch(
            &mut decoder,
            "server",
            "Bash",
            json!({"description":"Serve","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        watch.observe(&started("b1", "server", "Serve"));
        watch.tool("run-1", &server);
        watch.detach("run-1");
        for text in ended("b1", "server", "completed") {
            watch.observe(&text);
        }
        watch.observe(&init());
        // Its end, then the turn its report began.
        assert_eq!(lists(taken(&events)), [(1, false), (0, false), (0, false)]);
        // Its turn arms a Monitor, which keeps the chat monitored from then on, and through that
        // turn when the Monitor ends before it does.
        watch.observe(&line(
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"watch-1","name":"Monitor","input":{"description":"CI"}}]}}),
        ));
        watch.observe(&started("b2", "watch-1", "CI"));
        for text in ended("b2", "watch-1", "completed") {
            watch.observe(&text);
        }
        pass(60.0).await;
        assert_eq!(lists(taken(&events)), [(0, false), (1, true), (0, true)]);
        watch.observe(&result("task-notification"));
        pass(3.1).await;
        assert_eq!(lists(taken(&events)), [(0, true), (0, false)]);
    }

    /// What each list the watch sent says of the turns the CLI began by itself.
    fn own(events: &[Event]) -> Vec<Option<OwnTurns>> {
        events
            .iter()
            .filter_map(|event| match event {
                Event::Snapshot(snapshot) => Some(snapshot.own.clone()),
                _ => None,
            })
            .collect()
    }
    /// The first line of a request's response, of the conversation's own or of a sub-agent.
    fn request(id: &str, parent: Option<&str>, hour: u64) -> String {
        line(
            json!({"type":"stream_event","parent_tool_use_id":parent,"event":{"type":"message_start","message":{"id":id,"model":"claude-opus-5-5","usage":{"input_tokens":3,"cache_read_input_tokens":800000,"cache_creation":{"ephemeral_1h_input_tokens":hour,"ephemeral_5m_input_tokens":0}}}}}),
        )
    }

    #[test]
    fn turns_the_cli_begins_by_itself_tell_when_they_last_refreshed_the_prompt_cache() {
        // 2026-12-14: a reply's request at 12:30:24 left a chat's cache for the hour, its Monitor's
        // events began turns of the CLI's own until 13:17:53, and idle compaction, which knew of
        // the reply's request alone, compacted the chat at 13:24.
        let (watch, events) = watch();
        let registry = Registry::default();
        registry.register(&watch);
        watch.follow("run-1");
        watch.observe(&init());
        // A reply's requests are its decoder's.
        watch.observe(&request("reply", None, 900));
        watch.observe(&result("human"));
        watch.detach("run-1");
        assert!(taken(&events).is_empty());
        assert_eq!(watch.snapshot().own, None);
        // A turn of the CLI's own begins.
        watch.observe(&init());
        let begun = taken(&events);
        assert_eq!(
            own(&begun),
            [Some(OwnTurns {
                running: true,
                requested: None,
                ttl: None,
                compacted: false
            })]
        );
        // Its first request dates the cache.
        watch.observe(&request("m1", None, 120));
        let first = own(&taken(&events)).pop().flatten().unwrap();
        let at = first.requested.clone().unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(&at).is_ok());
        assert_eq!((first.running, first.ttl), (true, Some(prompt_cache::HOUR)));
        // The same request's later lines change nothing, and neither do a sub-agent's requests
        // or Claude Code's own messages, which ran none.
        watch.observe(&line(
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"m1","model":"claude-opus-5-5","content":[{"type":"text","text":"Re-arming it."}],"usage":{"input_tokens":3}}}),
        ));
        watch.observe(&request("child", Some("agent-call"), 50));
        watch.observe(&line(
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"id":"limit","model":"<synthetic>","content":[{"type":"text","text":"You've hit your session limit"}]}}),
        ));
        assert!(taken(&events).is_empty());
        assert_eq!(watch.snapshot().own.unwrap().requested, Some(at.clone()));
        // A later request within the minute moves the time without telling the window. Times
        // are written to the millisecond.
        std::thread::sleep(Duration::from_millis(5));
        watch.observe(&request("m2", None, 0));
        assert!(taken(&events).is_empty());
        let later = watch.snapshot().own.unwrap().requested.unwrap();
        assert!(later > at);
        // A minute on, it does.
        watch.state.lock().unwrap().own.as_mut().unwrap().told =
            Instant::now().checked_sub(REQUESTS_TOLD);
        std::thread::sleep(Duration::from_millis(5));
        watch.observe(&request("m3", None, 0));
        let told = own(&taken(&events)).pop().flatten().unwrap();
        assert!(told.requested.unwrap() >= later);
        assert_eq!(told.ttl, Some(prompt_cache::HOUR));
        // Its end: what its requests left stays, also for a window that loads now.
        watch.observe(&result("task-notification"));
        let ended = own(&taken(&events)).pop().flatten().unwrap();
        assert!(!ended.running && ended.requested.is_some());
        let heard = registry.snapshots();
        assert!(heard.len() == 1 && heard[0].runs.is_empty() && !heard[0].monitored);
        assert_eq!(heard[0].own, Some(ended.clone()));
        let sent = serde_json::to_value(&heard[0]).unwrap();
        assert_eq!(sent["own"]["running"], false);
        assert_eq!(sent["own"]["ttl"], prompt_cache::HOUR);
        assert!(sent["own"].get("compacted").is_none());
        // The next reply's reading tells of the cache from then on.
        watch.follow("run-2");
        assert_eq!(own(&taken(&events)), [None]);
        watch.observe(&init());
        watch.observe(&request("m4", None, 900));
        assert!(taken(&events).is_empty() && watch.snapshot().own.is_none());
        assert!(registry.snapshots().is_empty());
        // A process that ends leaves nothing of them.
        watch.observe(&result("human"));
        watch.detach("run-2");
        watch.observe(&init());
        taken(&events);
        watch.ended();
        assert_eq!(own(&taken(&events)), [None]);
        watch.ended();
        assert!(taken(&events).is_empty());
    }

    fn notice(task: &str, call: &str, status: &str, summary: &str) -> String {
        line(
            json!({"type":"system","subtype":"task_notification","task_id":task,"tool_use_id":call,"status":status,"summary":summary}),
        )
    }

    #[test]
    fn a_turn_of_the_clis_own_tells_what_began_it() {
        // Claude Code 2.1.348, probed 2026-12-16: a Monitor's event begins a turn with no line
        // about it; a Monitor's expiry and a background command's end tell of themselves first.
        let reported = |watch: &Watch| {
            let report = watch.report();
            (report.kind, report.text)
        };
        let (watch, _) = watch();
        left_monitor(&watch);
        watch.observe(&init());
        assert_eq!(
            reported(&watch),
            ("monitor", "Monitor event: \"CI\"".to_owned())
        );
        // Its expiry, which says no more than the Monitor's description.
        watch.observe(&result("task-notification"));
        watch.observe(&notice("b1", "watch-1", "stopped", "CI"));
        watch.observe(&init());
        assert_eq!(
            reported(&watch),
            ("monitor", "Monitor \"CI\" stopped".to_owned())
        );
        // A background command's end, in Claude Code's words, and nothing running beside it.
        let (watch, _) = self::watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        let build = launch(
            &mut decoder,
            "build",
            "Bash",
            json!({"description":"Build the image","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        watch.observe(&started("b1", "build", "Build the image"));
        watch.tool("run-1", &build);
        watch.observe(&result("human"));
        watch.detach("run-1");
        let done = "Background command \"Build the image\" completed (exit code 0)";
        watch.observe(&notice("b1", "build", "completed", done));
        watch.observe(&init());
        assert_eq!(reported(&watch), ("command", done.to_owned()));
        // What a request read before the turn reports nothing of it: Claude Code delivers it with
        // that request. Two ends together are told a line each.
        watch.observe(&result("task-notification"));
        watch.follow("run-2");
        watch.observe(&notice("b9", "seen", "completed", "Read with a request"));
        watch.observe(&line(
            json!({"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{"id":"m"}}}),
        ));
        watch.observe(&notice(
            "b2",
            "tests",
            "failed",
            "Background command \"Tests\" failed with exit code 1",
        ));
        watch.observe(&notice(
            "b3",
            "watch",
            "completed",
            "Monitor \"PR\" stream ended",
        ));
        watch.observe(&result("human"));
        watch.detach("run-2");
        watch.observe(&init());
        assert_eq!(
            reported(&watch),
            (
                "work",
                "Background command \"Tests\" failed with exit code 1\nMonitor \"PR\" stream ended"
                    .to_owned()
            )
        );
        // With nothing running and nothing told, it names nothing.
        let (idle, _) = self::watch();
        idle.observe(&init());
        assert_eq!(
            reported(&idle),
            ("work", "Background work reported".to_owned())
        );
    }

    #[test]
    fn a_compaction_in_a_turn_of_the_clis_own_replaces_what_the_reply_left_cached() {
        let (watch, events) = watch();
        watch.observe(&init());
        watch.observe(&request("m1", None, 900));
        taken(&events);
        // A sub-agent's compaction is its own.
        watch.observe(&line(
            json!({"type":"system","subtype":"compact_boundary","parent_tool_use_id":"agent-call","compact_metadata":{"trigger":"auto"}}),
        ));
        assert!(taken(&events).is_empty());
        for _ in 0..2 {
            watch.observe(&line(
                json!({"type":"system","subtype":"compact_boundary","parent_tool_use_id":null,"compact_metadata":{"trigger":"auto","pre_tokens":967000,"post_tokens":20000}}),
            ));
            let compacted = own(&taken(&events)).pop().flatten().unwrap();
            assert!(compacted.compacted && compacted.running);
            assert_eq!(compacted.requested, None);
        }
        // The request after it dates the cache of the summary.
        watch.state.lock().unwrap().own.as_mut().unwrap().told = None;
        watch.observe(&request("m2", None, 20000));
        let after = own(&taken(&events)).pop().flatten().unwrap();
        assert!(after.compacted && after.requested.is_some());
        let sent = serde_json::to_value(watch.snapshot()).unwrap();
        assert_eq!(sent["own"]["compacted"], true);
    }

    #[test]
    fn work_that_ends_after_the_last_line_its_reply_read_is_settled_as_the_reply_ends() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        let tests = launch(
            &mut decoder,
            "tests",
            "Bash",
            json!({"description":"Run the tests","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        watch.observe(&started("b1", "tests", "Run the tests"));
        watch.tool("run-1", &tests);
        taken(&events);
        // Its notice comes after the reply's last result, which ends the reply: the CLI's lines
        // are read as they come, while the reply reads them in turn and stops at its result.
        watch.observe(&line(
            json!({"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"tests","status":"completed"}),
        ));
        assert!(taken(&events).is_empty());
        assert_eq!(watch.snapshot().runs.len(), 1);
        // A notice read before the reply's decoder listed its call counts too.
        watch.observe(&line(
            json!({"type":"system","subtype":"task_notification","task_id":"b2","tool_use_id":"server","status":"failed"}),
        ));
        let server = launch(
            &mut decoder,
            "server",
            "Bash",
            json!({"description":"Serve","run_in_background":true}),
            json!({"backgroundTaskId":"b2"}),
        );
        watch.tool("run-1", &server);
        // One its decoder reported needs nothing more.
        let build = launch(
            &mut decoder,
            "build",
            "Bash",
            json!({"description":"Build","run_in_background":true}),
            json!({"backgroundTaskId":"b3"}),
        );
        watch.tool("run-1", &build);
        let line_done = json!({"type":"system","subtype":"task_notification","task_id":"b3","tool_use_id":"build","status":"completed"});
        watch.observe(&line(line_done.clone()));
        watch.tool("run-1", &decoder.decode("claude", &line_done).remove(0));
        taken(&events);
        watch.detach("run-1");
        let settled = taken(&events);
        assert_eq!(settled.len(), 3);
        assert_eq!(
            outcome_of(&settled[0]),
            ("run-1", "claude:tests", "complete")
        );
        assert_eq!(outcome_of(&settled[1]), ("run-1", "claude:server", "error"));
        assert!(runs(&settled[2]).is_empty());
        // Nothing waits to be settled for the next reply.
        watch.follow("run-2");
        watch.detach("run-2");
        assert!(taken(&events).is_empty());
    }

    #[test]
    fn work_the_cli_no_longer_lists_ends_without_a_notice() {
        let (watch, events) = watch();
        let mut decoder = ToolDecoder::default();
        watch.follow("run-1");
        let server = launch(
            &mut decoder,
            "server",
            "Bash",
            json!({"description":"Serve","run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        let tail = launch(
            &mut decoder,
            "tail",
            "Monitor",
            json!({"description":"Build failures"}),
            json!({"taskId":"b2"}),
        );
        // A call whose task the watch never heard of stays listed.
        let quiet = launch(
            &mut decoder,
            "quiet",
            "Bash",
            json!({"description":"Quiet","run_in_background":true}),
            json!({"backgroundTaskId":"b3"}),
        );
        watch.observe(&started("b1", "server", "Serve"));
        watch.observe(&started("b2", "tail", "Build failures"));
        for tool in [&server, &tail, &quiet] {
            watch.tool("run-1", tool);
        }
        watch.detach("run-1");
        taken(&events);
        // The CLI's list of live tasks replaces the last one: the server left it.
        watch.observe(&line(
            json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b2","task_type":"local_bash","description":"Build failures"}]}),
        ));
        let changed = taken(&events);
        assert_eq!(changed.len(), 2);
        assert_eq!(
            outcome_of(&changed[0]),
            ("run-1", "claude:server", "unknown")
        );
        assert_eq!(
            runs(&changed[1]),
            [
                ("claude:tail", "monitor", "Build failures"),
                ("claude:quiet", "command", "Quiet")
            ]
        );
        // A list naming what runs changes nothing.
        watch.observe(&line(
            json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b2"}]}),
        ));
        assert!(taken(&events).is_empty());
        // Work of the reply that follows ends with that reply, as the CLI's own notice would.
        watch.follow("run-2");
        let mut next = ToolDecoder::default();
        let own = launch(
            &mut next,
            "own",
            "Bash",
            json!({"description":"Own","run_in_background":true}),
            json!({"backgroundTaskId":"b4"}),
        );
        watch.observe(&started("b4", "own", "Own"));
        watch.tool("run-2", &own);
        taken(&events);
        watch.observe(&line(
            json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b2"}]}),
        ));
        assert!(taken(&events).is_empty());
        watch.detach("run-2");
        let detached = taken(&events);
        assert_eq!(outcome_of(&detached[0]), ("run-2", "claude:own", "unknown"));
    }

    /// A reply's sub-agent launched in the background, as its reply decoded it.
    fn background_agent() -> ToolDecoder {
        let mut decoder = ToolDecoder::default();
        for line in [
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"agent-call","name":"Agent","input":{"description":"Researcher","run_in_background":true}}]}}),
            json!({"type":"system","subtype":"task_started","task_id":"agent-task","tool_use_id":"agent-call","task_type":"local_agent"}),
            json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"agent-call","content":"Launched"}]},"tool_use_result":{"isAsync":true}}),
            json!({"type":"assistant","parent_tool_use_id":"agent-call","message":{"content":[{"type":"tool_use","id":"child","name":"Read","input":{"file_path":"notes.txt"}}]}}),
        ] {
            decoder.decode("claude", &line);
        }
        decoder
    }
    fn outcomes(events: Vec<Event>) -> Vec<Value> {
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::Tool(outcome) if outcome.run_id == "run-1" => {
                    Some(serde_json::to_value(&outcome.tool).unwrap())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_reply_that_handed_over_its_process_keeps_its_sub_agents_work() {
        let (watch, events) = watch();
        let child = json!({"type":"user","parent_tool_use_id":"agent-call","message":{"content":[{"type":"tool_result","tool_use_id":"child","content":"PRIVATE_NOTES"}]}});
        // Nothing is routed before a reply hands its process over.
        assert!(!watch.route(&child));
        watch.adopt(
            "run-1",
            (background_agent(), WorkflowDecoder::default()),
            None,
            None,
        );
        // The next reply's own lines and tasks stay with it.
        for own in [
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"Own answer"}]}}),
            json!({"type":"system","subtype":"task_started","task_id":"own","tool_use_id":"own-call","task_type":"local_agent"}),
            json!({"type":"assistant","parent_tool_use_id":"own-call","message":{"content":[]}}),
        ] {
            assert!(!watch.route(&own));
        }
        assert!(taken(&events).is_empty());
        // The agent's calls and outcome update the reply that started it.
        assert!(watch.route(&child));
        assert!(watch.route(&json!({"type":"system","subtype":"task_notification","task_id":"agent-task","status":"completed","summary":"Research done"})));
        let reported = outcomes(taken(&events));
        assert!(reported
            .iter()
            .any(|tool| tool["id"] == "claude:child" && tool["status"] == "complete"));
        let group = reported
            .iter()
            .rfind(|tool| tool["id"] == "claude:agents")
            .unwrap();
        assert_eq!(group["agents"][0]["status"], "complete");
        assert_eq!(group["agents"][0]["result"], "Research done");
        assert!(!serde_json::to_string(&reported)
            .unwrap()
            .contains("PRIVATE"));
        // Once its work finished, the reply is let go.
        assert!(!watch.route(&child));
    }

    #[test]
    fn handed_over_sub_agents_stop_with_their_process() {
        let (watch, events) = watch();
        watch.adopt(
            "run-1",
            (background_agent(), WorkflowDecoder::default()),
            None,
            None,
        );
        // A reply whose sub-agents had all finished is not kept.
        watch.adopt(
            "run-2",
            (ToolDecoder::default(), WorkflowDecoder::default()),
            None,
            None,
        );
        watch.ended();
        let reported = outcomes(taken(&events));
        let group = reported
            .iter()
            .find(|tool| tool["id"] == "claude:agents")
            .unwrap();
        assert_eq!(group["agents"][0]["status"], "cancelled");
        assert!(reported
            .iter()
            .any(|tool| tool["id"] == "claude:child" && tool["status"] == "cancelled"));
        watch.ended();
        assert!(taken(&events).is_empty());
    }

    #[test]
    fn registry_lists_live_watches_with_current_elapsed_time() {
        let registry = Registry::default();
        let (first, _) = watch();
        registry.register(&first);
        assert!(registry.snapshots().is_empty());
        let mut decoder = ToolDecoder::default();
        let server = launch(
            &mut decoder,
            "server",
            "Bash",
            json!({"run_in_background":true}),
            json!({"backgroundTaskId":"b1"}),
        );
        first.tool("run-1", &server);
        first.state.lock().unwrap().tracked[0].started -= Duration::from_secs(5);
        let snapshots = registry.snapshots();
        assert_eq!(snapshots[0].runs[0].label, "Background command");
        assert!(snapshots[0].runs[0].elapsed_ms >= 5000);
        drop(first);
        assert!(registry.snapshots().is_empty());
        // Every launch is listed, past the 32 earlier releases listed.
        let (all, _) = watch();
        for index in 0..36 {
            let call = format!("call{index}");
            let tool = launch(
                &mut decoder,
                &call,
                "Bash",
                json!({"run_in_background":true}),
                json!({"backgroundTaskId":call}),
            );
            all.tool("run", &tool);
        }
        assert_eq!(all.snapshot().runs.len(), 36);
    }
}
