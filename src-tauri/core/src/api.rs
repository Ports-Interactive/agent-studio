//! The app's one interface API (docs/decisions/one-core.md): everything an interface does
//! goes through it. An interface connects (`connect`) and from then on hears what changes, the
//! stream of the app's events (app.rs), and makes calls (`Connection::call`): a name and its
//! arguments in, an answer out, with what a call reports as it goes, as a reply it follows, told to
//! a sink of its own. Chats are read by id, a list at a time, each read alone from its own file
//! (workspace_file.rs), and no call answers the whole workspace. The desktop window's page makes
//! each of its calls through it, by the same names (src-tauri/src/forward.rs), as a native window,
//! a test or any other interface does in Rust, and it serves any number of them at once: each
//! listens under an id of its own, follows the replies it asks for by that id (reply_feed.rs), and
//! hears what another one changed as what the sync saves (relay_sync/window.rs).
//!
//! What only a window has, its tray, taskbar, health, claude.ai panes, looks and updates, stays the
//! window's own (src-tauri/src/lib.rs), and so do the two calls with which its native smoke
//! scripts read and set up a whole workspace.
mod accounts;
mod computer;
mod context;
mod once;
mod places;
mod relay;
mod replies;
mod results;
mod workspace;

pub use accounts::share_files;
pub use once::Calls;

use crate::{
    app::{Listener, Listening},
    App,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{value::RawValue, Value};
use std::{future::Future, pin::Pin, sync::Arc};

/// What a call carries in.
pub enum Input {
    /// Its arguments, an object of JSON.
    Json(Value),
    /// What the interface sent as bytes: the JSON of its arguments, which may hold megabytes of
    /// chats and is read off the thread that took the call (sent.rs), or an image.
    Bytes(Vec<u8>),
}

/// What a call answers: JSON, or bytes as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Json(String),
    Bytes(Vec<u8>),
}

impl Answer {
    /// `value` as JSON.
    pub fn json<T: Serialize + ?Sized>(value: &T) -> Result<Self, String> {
        serde_json::to_string(value)
            .map(Self::Json)
            .map_err(|error| format!("The answer could not be written: {error}"))
    }

    /// The answer as a value, for an interface written in Rust.
    pub fn value(&self) -> Result<Value, String> {
        match self {
            Self::Json(text) => serde_json::from_str(text),
            Self::Bytes(bytes) => serde_json::from_slice(bytes),
        }
        .map_err(|error| format!("The answer is no JSON: {error}"))
    }
}

/// A call's work, answered as JSON.
fn json<T: Serialize>(answer: Result<T, String>) -> Result<Answer, String> {
    Answer::json(&answer?)
}

/// A call's work, answered as bytes.
fn bytes(answer: Result<Vec<u8>, String>) -> Result<Answer, String> {
    answer.map(Answer::Bytes)
}

/// Where a call tells what it reports as it goes, a message at a time as JSON, as the events of a
/// reply it follows. A message that can no longer reach the interface answers an error, and the
/// call stops telling it.
pub type Sink = Arc<dyn Fn(Box<RawValue>) -> Result<(), String> + Send + Sync>;

/// A call an interface makes: its name, its arguments, where what it reports goes, and the
/// interface's own name for it.
pub struct Call {
    name: String,
    input: Input,
    sink: Option<Sink>,
    id: Option<String>,
    interface: u64,
}

impl Call {
    pub fn new(name: impl Into<String>, input: Input) -> Self {
        Self {
            name: name.into(),
            input,
            sink: None,
            id: None,
            interface: 0,
        }
    }

    /// A call with `arguments` as JSON.
    pub fn json(name: impl Into<String>, arguments: Value) -> Self {
        Self::new(name, Input::Json(arguments))
    }

    /// Tells what the call reports as it goes to `sink`.
    pub fn with_sink(mut self, sink: Sink) -> Self {
        self.sink = Some(sink);
        self
    }

    /// The interface's name for the call: a copy of a call that acts, sent again under the same
    /// name as a window sends one whose first try failed on the way, runs nothing twice and gets
    /// the same answer (once.rs).
    pub fn named(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The interface that made the call: the id it listens to the app under.
    fn interface(&self) -> u64 {
        self.interface
    }

    /// Its arguments as `T`, named as an interface's JavaScript names them (camelCase). None at
    /// all, as a call with no arguments may carry, are an empty object.
    fn arguments<T: DeserializeOwned>(&self) -> Result<T, String> {
        let read = match &self.input {
            Input::Json(Value::Null) => T::deserialize(&Value::Object(Default::default())),
            Input::Json(value) => T::deserialize(value),
            Input::Bytes(bytes) => serde_json::from_slice(bytes),
        };
        read.map_err(|error| format!("Invalid arguments for {}: {error}", self.name))
    }

    /// Its arguments as they came, to read where megabytes may be parsed (sent.rs). Bytes sent as
    /// the array of numbers JSON makes of them, as a window's page sends them once Tauri moved its
    /// calls to `postMessage` (once.rs), are the bytes they were.
    fn sent(self) -> crate::sent::Sent {
        match self.input {
            Input::Bytes(bytes) => crate::sent::Sent::Bytes(bytes),
            Input::Json(Value::Array(numbers)) => match numbers_as_bytes(&numbers) {
                Some(bytes) => crate::sent::Sent::Bytes(bytes),
                None => crate::sent::Sent::Plain(Value::Array(numbers)),
            },
            Input::Json(value) => crate::sent::Sent::Plain(value),
        }
    }

    /// The bytes it sent, as an image is: raw, or as the array of numbers JSON makes of them. The
    /// image bytes failed to arrive on 2026-10-11 because only the raw body counted.
    fn bytes(self) -> Result<Vec<u8>, String> {
        const NONE: &str = "Send the image bytes";
        match self.input {
            Input::Bytes(bytes) => Ok(bytes),
            Input::Json(Value::Array(numbers)) => {
                numbers_as_bytes(&numbers).ok_or_else(|| NONE.into())
            }
            Input::Json(_) => Err(NONE.into()),
        }
    }

    /// Where what it reports goes.
    fn sink(&self) -> Result<Sink, String> {
        self.sink
            .clone()
            .ok_or_else(|| format!("{} needs somewhere to tell what it reports.", self.name))
    }

    /// Runs `work` once for this call's name, however often a copy of the call arrives, and
    /// answers what it answered (once.rs): for a call that acts only on some arguments.
    async fn once<F>(&self, app: &App, work: F) -> Result<Answer, String>
    where
        F: Future<Output = Result<Answer, String>> + Send,
    {
        match &self.id {
            Some(id) => once::run(app, id, work).await,
            None => crate::panics::caught(work).await,
        }
    }
}

/// An array of numbers that are each a byte, as those bytes.
fn numbers_as_bytes(numbers: &[Value]) -> Option<Vec<u8>> {
    numbers
        .iter()
        .map(|number| number.as_u64().and_then(|n| u8::try_from(n).ok()))
        .collect()
}

/// A call's answer, once its work ran.
type Work = Pin<Box<dyn Future<Output = Result<Answer, String>> + Send>>;

/// Whether a call acts, so that a copy of it arriving again runs nothing twice, or only reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Reads,
    Acts,
}

/// One call the API takes.
struct Entry {
    name: &'static str,
    kind: Kind,
    run: fn(App, Call) -> Work,
}

/// The entries of a module's calls, each run by the async function of its name.
macro_rules! entries {
    ($($kind:ident $name:ident),* $(,)?) => {
        &[$(super::Entry {
            name: stringify!($name),
            kind: super::Kind::$kind,
            run: |app, call| Box::pin($name(app, call)),
        }),*]
    };
}
use entries;

/// Reads a call's arguments into local bindings of the same names: `arguments!(call, run_id: String)`
/// binds `run_id` from the argument `runId`.
macro_rules! arguments {
    ($call:expr, $($arg:ident : $ty:ty),+ $(,)?) => {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Arguments {
            $($arg: $ty),+
        }
        let Arguments { $($arg),+ } = $call.arguments::<Arguments>()?;
    };
}
use arguments;

/// Every call the API takes, by area.
fn modules() -> [&'static [Entry]; 8] {
    [
        workspace::CALLS,
        replies::CALLS,
        accounts::CALLS,
        relay::CALLS,
        places::CALLS,
        context::CALLS,
        results::CALLS,
        computer::CALLS,
    ]
}

fn entry(name: &str) -> Option<&'static Entry> {
    modules()
        .into_iter()
        .flatten()
        .find(|entry| entry.name == name)
}

/// The names of every call the API takes, as `surface.json` lists them.
pub fn calls() -> Vec<&'static str> {
    let mut names: Vec<_> = modules()
        .into_iter()
        .flatten()
        .map(|entry| entry.name)
        .collect();
    names.sort_unstable();
    names
}

/// Whether the API takes a call of this name.
pub fn knows(name: &str) -> bool {
    entry(name).is_some()
}

/// The events the app tells the interfaces that listen, by name, as `surface.json` lists them:
/// what changed, what began and what an interface is asked to do. A test fails on an event the app
/// tells that this list lacks.
pub const EVENTS: &[&str] = &[
    "studio-account-update",
    "studio-background-work",
    "studio-cli-update",
    "studio-computer",
    "studio-draw-model",
    "studio-peer-reply",
    "studio-pc",
    "studio-queued-waits",
    "studio-reply",
    "studio-sign-in",
    "studio-sources",
    "studio-sync",
    "studio-workflow-call",
    "studio-workflows",
    "studio-worktrees",
];

/// An interface connected to the app: it hears what the app tells and makes its calls through this,
/// until this goes.
pub struct Connection {
    listening: Listening,
}

/// Connects an interface, which hears what the app tells through `listener` from now on.
pub fn connect(app: &App, listener: Listener) -> Connection {
    Connection {
        listening: app.listen(listener),
    }
}

impl Connection {
    pub fn app(&self) -> &App {
        self.listening.app()
    }

    /// The id the interface listens under, which its calls carry.
    pub fn id(&self) -> u64 {
        self.listening.id()
    }

    /// Makes a call, and answers what its work answers. A panic in it is its error (panics.rs).
    pub async fn call(&self, mut call: Call) -> Result<Answer, String> {
        call.interface = self.id();
        run(self.app(), call).await
    }

    /// The interface's page loaded again: the replies its old page followed run on, waiting for
    /// the new page to follow them, and a request the old page left waiting to begin is refused,
    /// since nothing would follow it (runner.rs).
    pub fn reloaded(&self) {
        self.app()
            .state::<crate::runner::Runs>()
            .reloaded(self.id());
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let (app, id) = (self.app(), self.id());
        // What it followed and what it held of the chats go with it.
        if let Some(runs) = app.try_state::<crate::runner::Runs>() {
            runs.reloaded(id);
        }
        if let Some(sync) = app.try_state::<crate::relay_sync::Sync>() {
            if let Ok(mut views) = sync.views.lock() {
                views.forget(id);
            }
        }
    }
}

/// Runs a call: once for its name where it acts, its panic its error.
async fn run(app: &App, call: Call) -> Result<Answer, String> {
    let Some(entry) = entry(call.name()) else {
        return Err(format!("Agent Studio has no call named {}.", call.name()));
    };
    match (entry.kind, call.id.clone()) {
        (Kind::Acts, Some(id)) => once::run(app, &id, (entry.run)(app.clone(), call)).await,
        _ => crate::panics::caught((entry.run)(app.clone(), call)).await,
    }
}

#[cfg(test)]
mod tests;
