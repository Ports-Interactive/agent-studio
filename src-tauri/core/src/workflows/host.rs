//! What a run does to chats, accounts, screens and computers, and what it reads of them: the app's
//! side of the workflow engine (`studio.rs`), which the engine's tests stand in for. Each call
//! returns once what it asks for is done, so a run is advanced on a thread that may wait.
use super::{
    chat::Chat,
    model::{Definition, EventInput, Run, Shell},
};
use crate::{
    relay_sync::json::text,
    sends::{limits::Reading, places::Place},
};
use serde_json::{Map, Value};
use std::sync::Arc;

/// Whether a chat can take its next message now.
#[derive(Clone, Debug, PartialEq)]
pub enum Readiness {
    Ready,
    Waits {
        reason: String,
        /// An account that cannot answer until someone acts on it (it needs sign-in, or is no
        /// longer connected there), which another of its agent's accounts gets round for a step
        /// that names none.
        account: bool,
    },
}

impl Readiness {
    pub fn waits(reason: impl Into<String>) -> Self {
        Self::Waits {
            reason: reason.into(),
            account: false,
        }
    }
    pub fn ready(&self) -> bool {
        *self == Self::Ready
    }
    /// What it waits for, if it waits.
    pub fn reason(self) -> Option<String> {
        match self {
            Self::Ready => None,
            Self::Waits { reason, .. } => Some(reason),
        }
    }
}

/// A chat a run starts.
#[derive(Clone, Debug)]
pub struct NewChat {
    /// The chat's id, chosen first so a computer that stops before saving it uses it again.
    pub id: String,
    pub title: String,
    pub location: Option<Place>,
    /// `ChatSettings` as the window has them.
    pub settings: Value,
    pub text: String,
    /// The dynamic workflow whose orchestrator the chat is.
    pub mission: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ScreenOutcome {
    pub exit_code: Option<i64>,
    pub stdout: String,
    pub stderr: String,
}

/// A command a Command step or a Watch trigger runs, as a job on its computer.
#[derive(Clone, Debug)]
pub struct Command {
    /// The run or workflow the job belongs to; its output goes once read.
    pub owner: String,
    pub environment: String,
    /// The folder as that environment reaches it; empty for its home folder.
    pub folder: String,
    pub shell: Shell,
    pub script: String,
    pub params: Map<String, Value>,
    /// Seconds it may run; none lets it run until it ends.
    pub timeout: Option<u64>,
}

/// How a command ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandOutcome {
    pub exit_code: Option<i64>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub stopped: bool,
    /// It was running when its computer's app ended without stopping it.
    pub interrupted: bool,
}

/// Where a command is.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Running,
    /// It waits at its computer's reservations gate before it starts
    /// (docs/promises/reservations.md): `computer` while a measurement holds it, `build` for a
    /// build slot, `room` for memory to run in.
    Waiting(String),
    Ended(CommandOutcome),
}

/// This computer.
#[derive(Clone, Debug, Default)]
pub struct Here {
    pub environment: String,
    pub computer: String,
    pub name: String,
}

/// A computer a chat can run on (each environment of it), as orchestrators choose between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Computer {
    pub environment: String,
    pub computer: String,
    pub name: String,
    pub platform: String,
    /// Whether it is online, or none when that is not known.
    pub online: Option<bool>,
    pub server: bool,
    pub providers: Vec<String>,
    pub folders: Vec<String>,
}

/// An account connection, with whether it can answer now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub connection: String,
    pub name: String,
    pub provider: String,
    pub environment: String,
    pub ready: bool,
    pub detail: String,
}

/// What lists say of a saved chat.
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub id: String,
    pub title: String,
    pub settings: Value,
    pub location: Option<Place>,
    /// The folder of the project it belongs to: the one it works in, or for a chat in a git
    /// worktree the one it was started in (`projectLocation`).
    pub project: Option<String>,
    pub updated_at: String,
    /// In History.
    pub archived: bool,
    /// Its last reply's status, or `idle` where its last message is yours or it has none.
    pub status: String,
    /// How it stands, as triggers read it, and the reply that tells.
    pub state: super::chat::State,
    /// Its latest reply, as the accounts' activity counts it.
    pub last: Option<LastReply>,
    /// The chat whose agent started it, as it names it.
    pub started_by: Option<Value>,
    /// The worktree its computer made for it, or for the chat it was copied from or started by, by its id.
    pub worktree: Option<String>,
    /// How it stands, as the lists agents read say it (`started_chats::stands`).
    pub stands: &'static str,
    /// The chat whose agent hears what comes of what it was asked last, where that is not for its user
    /// (`started_chats::works_for`).
    pub works_for: Option<String>,
    /// The runs of all its replies, also of those its user took back, where some of them may answer other chats'
    /// agents: one started it, or asked it something.
    pub runs: Vec<String>,
    /// A workflow wrote its first message.
    pub by_workflow: bool,
}

impl Listed {
    /// Whether the agent of that chat started this one.
    pub fn is_started_by(&self, chat: &str) -> bool {
        let by = self.started_by.as_ref();
        by.and_then(|by| text(by, "chatId")) == Some(chat)
    }
}

/// A chat's latest reply, as the accounts' activity counts it.
#[derive(Clone, Debug, Default)]
pub struct LastReply {
    /// The run it was, or is: empty in a reply of an early version.
    pub run: String,
    pub connection: Option<String>,
    pub running: bool,
    pub created_at: String,
}

pub trait Host: Send + Sync {
    fn here(&self) -> Here;
    fn now(&self) -> i64;
    fn new_id(&self) -> String;
    /// The computer and account registry.
    fn fleet(&self) -> Arc<Value>;
    /// Whether an environment's computer is online, or none when unknown.
    fn online(&self, environment: &str) -> Option<bool>;
    fn chat(&self, id: &str) -> Option<Chat>;
    /// Every saved chat, in its place in the lists.
    fn chats(&self) -> Vec<Arc<Listed>>;
    /// Creates the chat and sends its first message, returning the reply's message id.
    fn start_chat(&self, chat: NewChat) -> Result<String, String>;
    /// Sends an idle chat its next message, returning the reply's message id. A Message step's names its
    /// `workflow`, which what comes of it never sets off again (`triggers::did_itself`).
    fn send(&self, chat: &str, text: &str, workflow: Option<&str>) -> Result<String, String>;
    fn steer(&self, chat: &str, text: &str) -> Result<(), String>;
    fn stop_chat(&self, chat: &str) -> Result<(), String>;
    /// Ends a chat's parked CLI process; its next message resumes its session. `closed`: its run is
    /// done with it, so what its work held on its computer goes too, which it keeps between its
    /// replies while the run goes on.
    fn release(&self, chat: &str, closed: bool);
    /// Moves a chat's next replies to another account of its agent.
    fn switch_account(&self, chat: &str, connection: &str);
    fn readiness(&self, settings: &Value, location: Option<&Place>) -> Readiness;
    fn usage(&self, connection: Option<&str>, provider: &str) -> Option<Reading>;
    fn refresh_usage(&self, connection: Option<&str>, provider: &str);
    /// The least used ready account of an agent at a location, leaving out `exclude`.
    fn least_used(
        &self,
        provider: &str,
        location: Option<&Place>,
        model: &str,
        exclude: Option<&str>,
    ) -> Option<String>;
    fn run_screen(
        &self,
        environment: &str,
        screen: &str,
        action: &str,
        params: Map<String, Value>,
    ) -> Result<ScreenOutcome, String>;
    fn load_screen(&self, environment: &str, screen: &str) -> Result<Map<String, Value>, String>;
    fn save_screen(
        &self,
        environment: &str,
        screen: &str,
        key: &str,
        value: &Value,
    ) -> Result<(), String>;
    /// Starts a command as a job on the computer of its environment, returning the job's id.
    fn start_command(&self, command: Command) -> Result<String, String>;
    /// Where a job is. Its output goes once its end is read.
    fn poll_command(&self, environment: &str, owner: &str, job: &str) -> Result<Progress, String>;
    fn stop_command(&self, environment: &str, owner: &str, job: &str) -> Result<(), String>;
    /// Creates another run, for Run workflow steps and dynamic workflows.
    fn create_run(&self, id: &str, run: &Run) -> Result<(), Unmade>;
    /// The latest known copy of a run, for those that follow the runs they started.
    fn known_run(&self, id: &str) -> Option<Arc<Run>>;
    fn definition(&self, id: &str) -> Result<Option<(Definition, u64)>, String>;
    fn computers(&self) -> Vec<Computer>;
    fn accounts(&self) -> Vec<Account>;
}

/// Why a run was not created.
#[derive(Clone, Debug, PartialEq)]
pub enum Unmade {
    /// A run of this id exists already: an earlier try made it.
    Exists,
    /// The store could not be reached now.
    Unreached(String),
}

/// What came of writing a run.
#[derive(Clone, Debug)]
pub enum Written {
    /// It is the document's current copy now, at this revision of the document.
    Kept(u64),
    /// Someone else wrote it first: their copy and its revision, or none when the run is gone.
    Newer(Option<(Value, u64)>),
}

/// Where a driver writes its run.
pub trait Writer: Send + Sync {
    fn put(
        &self,
        id: &str,
        expected: u64,
        body: &Value,
        events: &[EventInput],
    ) -> Result<Written, String>;
}
