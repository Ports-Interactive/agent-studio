//! What a reply records in its chat, written by the app as the reply goes
//! (docs/decisions/one-core.md). The window used to write it: it applied each event of a reply to
//! the reply's message and saved the chat, so a reply no window followed, as on a server without
//! one or while a window was being built again, was never saved, nor the outcome of the background
//! work a reply left.
//!
//! Now every event that goes to a window (reply_feed.rs) goes first into the reply's message as
//! the app holds it, by the window's own rules ported (`apply`), and the app saves that message
//! into the chat: at once what a reader must not lose or waits for, what streams at the pace the
//! window saved it, a running call's time without hurry, and the reply's end before its window
//! hears of it. Background work that reports after its reply ended goes into that reply the same
//! way (`outcome`). The message is found in the chat by its run, once the chat holds it: a window
//! adds a reply's message before the reply starts, and one that joins later, a message that takes
//! over a reply waiting for its background work, has what came before it applied once it is saved.
//!
//! The window still applies each event to its own copy to show it, and leaves a reply the app
//! records out of the changes it asks for (src/lib/chat-changes.ts). A copy of such a reply that a
//! change carries all the same, as a chat sent whole does, is merged with the app's by the rules two
//! devices' copies of one reply merge by (`relay_sync::chats::merge_reply`), so a window's copy,
//! which never holds more than the app's, takes nothing from the record (`settle`).
//!
//! What a reply comes to as it goes on is saved beside its chat, as what changed since the save before
//! (chat_additions.rs). The chat is written whole with how the reply ended, and with what work that it
//! left came to (`State::adds_to`).
pub mod apply;
pub(crate) mod refinements;

#[cfg(test)]
mod differential_tests;
#[cfg(test)]
mod tests;

use crate::{
    chat_additions::differ, chat_files::Added, light, protocol::RunEvent, relay_sync::json::truthy,
    workspace_file, App,
};
use apply::{Applied, Places};
use serde_json::{value::RawValue, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// How long a change that only moved a running call's time on may wait to be saved, as the window
/// published such changes every 15 seconds.
const QUIET: Duration = Duration::from_secs(15);
/// How long the record of a reply that ended before its chat held it waits for the chat.
const UNPLACED: Duration = Duration::from_secs(5 * 60);
/// The pace of streamed changes: at least this long between saves of a reply's chat.
const STREAMED_LEAST: u64 = 1_000;
/// And at most this long.
const STREAMED_MOST: u64 = 15_000;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The replies this app records, kept for its life.
#[derive(Default)]
pub struct Records {
    /// Those running, by run.
    running: Mutex<HashMap<String, Arc<Record>>>,
    /// Replies that ended whose background work reported since, by run, until their chat holds
    /// what it reported.
    late: Mutex<HashMap<String, Arc<Record>>>,
    /// Every reply this app recorded, by chat: a window's copy of one is merged with the app's.
    recorded: Mutex<HashMap<String, HashSet<String>>>,
}

/// One reply's record.
pub struct Record {
    app: App,
    chat: String,
    run: String,
    began: Instant,
    state: Mutex<State>,
    /// One save at a time.
    saving: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct State {
    /// The reply's message as the app holds it, once its chat held it.
    message: Option<Map<String, Value>>,
    places: Places,
    /// What the reply reported before its chat held its message, applied to the message once found.
    early: Vec<Value>,
    /// The reply's end, with how long it ran, applied once its message is found.
    end: Option<(Result<String, String>, u64)>,
    /// When the reply ended, which its chat's `updatedAt` takes.
    ended_at: Option<String>,
    /// The most what changed since the last save asks of a save.
    dirty: Applied,
    /// A save at once is on its way.
    queued: bool,
    /// When the save waiting for what streamed is due.
    timed: Option<Instant>,
    /// When the last save ended, how long it took, and how many bytes the chat had then: the sync
    /// reads all of it after each save.
    saved_at: Option<Instant>,
    save_ms: u64,
    save_bytes: u64,
    /// A save failed, which the app's diagnostics heard of once.
    failed: bool,
}

impl State {
    /// When a change that asks `applied` of a save is due: what streams at a multiple of the last
    /// save's time and at half a megabyte a second on average, between one and 15 seconds, as the
    /// window saved it (`streamSaveDue`), and a running call's time without hurry.
    fn due(&self, applied: Applied) -> Instant {
        let pace = (self.save_ms.saturating_mul(50))
            .max(STREAMED_LEAST)
            .max(self.save_bytes / 512)
            .min(STREAMED_MOST);
        let mut pace = Duration::from_millis(pace);
        if applied == Applied::Clock {
            pace = pace.max(QUIET);
        }
        match self.saved_at {
            Some(at) => at + pace,
            None => Instant::now(),
        }
    }

    /// The message, where what changed in it since `saved` is added beside its chat: what the reply comes
    /// to as it runs, and what work that it left tells as it goes on. None where the chat is written whole
    /// for it: with what such work came to, and always with how the reply stands, which others tell by the
    /// chat's own file (server/abandoned.rs).
    fn adds_to(&self, saved: &Map<String, Value>) -> Option<&Map<String, Value>> {
        let message = self.message.as_ref()?;
        let status = message.get("status");
        let runs = status.and_then(Value::as_str) == Some("running");
        let adds = status == saved.get("status") && (runs || self.dirty < Applied::AtOnce);
        adds.then_some(message)
    }

    /// Takes the reply's message as the chat holds it, with what was reported before applied.
    fn adopt(&mut self, mut message: Map<String, Value>) {
        let mut places = Places::default();
        for event in self.early.drain(..) {
            apply::apply(&mut message, &mut places, &event);
        }
        if let Some((end, elapsed)) = &self.end {
            apply::end(&mut message, end, *elapsed);
        }
        self.message = Some(message);
        self.places = places;
    }

    /// Takes in what a window's copy of the reply holds, merged with the app's.
    fn merge(&mut self, copy: &Value) {
        match &self.message {
            None => {
                if let Value::Object(message) = copy {
                    self.adopt(message.clone());
                }
            }
            Some(held) => {
                let held = Value::Object(held.clone());
                if crate::relay_sync::json::same(&held, copy) {
                    return;
                }
                if let Value::Object(merged) = crate::relay_sync::chats::merge_reply(&held, copy) {
                    self.message = Some(merged);
                    self.places.reset();
                }
            }
        }
    }
}

impl Records {
    /// Starts recording the reply `run` of the chat `chat`.
    pub fn open(&self, app: &App, chat: &str, run: &str) -> Arc<Record> {
        let record = Record::new(app, chat, run);
        lock(&self.running).insert(run.into(), record.clone());
        lock(&self.recorded)
            .entry(chat.into())
            .or_default()
            .insert(run.into());
        record
    }

    /// The reply ended and its end was saved: a copy of it a window sends from now on is merged
    /// with what the app saved.
    fn ended(&self, record: &Arc<Record>) {
        let mut running = lock(&self.running);
        if running
            .get(&record.run)
            .is_some_and(|held| Arc::ptr_eq(held, record))
        {
            running.remove(&record.run);
        }
    }

    /// Chats the sync just saved: a reply another device asked for may have begun, or even ended,
    /// before the chat that device published it in came here.
    pub(crate) fn arrived(&self, chats: &[String]) {
        for record in chats.iter().flat_map(|chat| self.live_in(chat)) {
            if lock(&record.state).message.is_none() {
                crate::runtime::spawn(async move {
                    record.save().await;
                    let ended = {
                        let state = lock(&record.state);
                        state.message.is_some() && state.ended_at.is_some()
                    };
                    // A window follows a reply that goes on, and took this one as the device left
                    // it.
                    if ended {
                        let told = crate::relay_sync::Told {
                            chats: vec![record.chat.clone()],
                            ..Default::default()
                        };
                        let _ = record.app.emit(crate::relay_sync::EVENT, told);
                    }
                });
            }
        }
    }

    /// Keeps the record of a reply that ended before its chat held it, for a while.
    fn unplaced(&self, record: &Arc<Record>) {
        lock(&self.late).insert(record.run.clone(), record.clone());
        let record = record.clone();
        crate::runtime::spawn(async move {
            tokio::time::sleep(UNPLACED).await;
            if let Some(records) = record.app.try_state::<Records>() {
                let mut late = lock(&records.late);
                let kept = late
                    .get(&record.run)
                    .is_some_and(|held| Arc::ptr_eq(held, &record));
                if kept && lock(&record.state).message.is_none() {
                    late.remove(&record.run);
                }
            }
        });
    }

    /// Saves what the running reply `run` recorded until now, for a message that takes it over and
    /// reads it as it stands (sends.rs).
    pub(crate) async fn flush(&self, run: &str) {
        let record = lock(&self.running).get(run).cloned();
        if let Some(record) = record {
            record.save().await;
        }
    }

    /// What the running reply `run` asks its reader now, as the app records it.
    pub fn asks(&self, run: &str) -> Option<Vec<crate::workflows::chat::Request>> {
        let record = lock(&self.running).get(run).cloned()?;
        let state = lock(&record.state);
        let message = state.message.as_ref()?;
        Some(crate::workflows::chat::open_requests(message))
    }

    /// The record of the running reply `run`.
    #[cfg(test)]
    pub(crate) fn record(&self, run: &str) -> Option<Arc<Record>> {
        lock(&self.running).get(run).cloned()
    }

    /// Whether the chat `chat` holds a reply this app records or recorded.
    pub fn holds(&self, chat: &str) -> bool {
        lock(&self.recorded).contains_key(chat)
    }

    /// The records of the chat `chat`'s replies that may change its reply messages now.
    fn live_in(&self, chat: &str) -> Vec<Arc<Record>> {
        let mut live: Vec<Arc<Record>> = lock(&self.running)
            .values()
            .filter(|record| record.chat == chat)
            .cloned()
            .collect();
        live.extend(
            lock(&self.late)
                .values()
                .filter(|record| record.chat == chat)
                .cloned(),
        );
        live
    }

    /// The chat as a window's change leaves it, `text`, with the copies of the replies this app
    /// records or recorded in it merged with the app's: a running reply's with what the app holds,
    /// which it then saves, and an ended one's with what it saved (`saved`, the chat as saved
    /// before the change). `None` when that leaves the chat as it is.
    pub fn settle(&self, chat: &str, text: &str, saved: Option<&str>) -> Option<String> {
        let live = self.live_in(chat);
        let recorded: Vec<String> = lock(&self.recorded)
            .get(chat)
            .map(|runs| {
                runs.iter()
                    .filter(|run| !live.iter().any(|record| &record.run == *run))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if live.is_empty() && recorded.is_empty() {
            return None;
        }
        let fields = light::fields(text)?;
        let messages = light::list(light::field(&fields, "messages")?.get())?;
        let mut replaced: HashMap<usize, String> = HashMap::new();
        for record in &live {
            let Some(index) = reply_at(&messages, &record.run) else {
                continue;
            };
            let Ok(copy) = serde_json::from_str::<Value>(messages[index].get()) else {
                continue;
            };
            let mut state = lock(&record.state);
            state.merge(&copy);
            if let Some(message) = &state.message {
                if let Ok(text) = serde_json::to_string(message) {
                    if text != messages[index].get() {
                        replaced.insert(index, text);
                    }
                }
            }
        }
        if !recorded.is_empty() {
            let saved_fields = saved.and_then(light::fields);
            let saved_messages = saved_fields
                .as_ref()
                .and_then(|fields| light::field(fields, "messages"))
                .and_then(|messages| light::list(messages.get()))
                .unwrap_or_default();
            for run in &recorded {
                let (Some(index), Some(at)) =
                    (reply_at(&messages, run), reply_at(&saved_messages, run))
                else {
                    continue;
                };
                let (copy, kept) = (messages[index].get(), saved_messages[at].get());
                if copy == kept {
                    continue;
                }
                let (Ok(copy), Ok(kept)) = (
                    serde_json::from_str::<Value>(copy),
                    serde_json::from_str::<Value>(kept),
                ) else {
                    continue;
                };
                if crate::relay_sync::json::same(&copy, &kept) {
                    continue;
                }
                let merged = crate::relay_sync::chats::merge_reply(&kept, &copy);
                if let Ok(text) = serde_json::to_string(&merged) {
                    replaced.insert(index, text);
                }
            }
        }
        if replaced.is_empty() {
            return None;
        }
        let mut list = String::with_capacity(text.len());
        light::array(
            &mut list,
            messages
                .iter()
                .enumerate()
                .map(|(index, message)| replaced.get(&index).map_or(message.get(), String::as_str)),
        );
        let mut out = String::with_capacity(text.len() + list.len() / 8);
        light::object(
            &mut out,
            fields.iter().map(|(name, value)| match name.as_str() {
                "messages" => (name.as_str(), list.as_str()),
                _ => (name.as_str(), value.get()),
            }),
        );
        Some(out)
    }

    /// The outcome of background work that reported after its reply ended, for that reply.
    fn late(&self, app: &App, chat: &str, run: &str) -> Arc<Record> {
        if let Some(record) = lock(&self.running).get(run) {
            return record.clone();
        }
        let mut late = lock(&self.late);
        if let Some(record) = late.get(run) {
            return record.clone();
        }
        let record = Record::new(app, chat, run);
        late.insert(run.into(), record.clone());
        lock(&self.recorded)
            .entry(chat.into())
            .or_default()
            .insert(run.into());
        record
    }

    /// A late record whose chat holds all it took in is let go.
    fn settled(&self, record: &Arc<Record>) {
        let mut late = lock(&self.late);
        if !late
            .get(&record.run)
            .is_some_and(|held| Arc::ptr_eq(held, record))
        {
            return;
        }
        let state = lock(&record.state);
        if state.dirty == Applied::Nothing && !state.queued && state.timed.is_none() {
            late.remove(&record.run);
        }
    }
}

impl Record {
    fn new(app: &App, chat: &str, run: &str) -> Arc<Self> {
        Arc::new(Self {
            app: app.clone(),
            chat: chat.into(),
            run: run.into(),
            began: Instant::now(),
            state: Mutex::default(),
            saving: tokio::sync::Mutex::new(()),
        })
    }

    /// An event of the reply, as its window receives it.
    pub fn event(self: &Arc<Self>, event: &RunEvent) {
        if let Ok(value) = serde_json::to_value(event) {
            self.take(value, false);
        }
        // A queued message may go to a reply that only waits for background work (sends.rs).
        if let RunEvent::BackgroundWait { wait } = event {
            crate::sends::waits(&self.app, &self.chat, &self.run, *wait);
        }
    }

    /// Applies an event to the message, and saves the change when it is due.
    fn take(self: &Arc<Self>, event: Value, outcome: bool) {
        let applied = {
            let mut guard = lock(&self.state);
            let state = &mut *guard;
            let mut applied = match &mut state.message {
                Some(message) => apply::apply(message, &mut state.places, &event),
                None => {
                    let asked = apply::asked(&event);
                    state.early.push(event.clone());
                    asked
                }
            };
            // An outcome is saved at once, a sub-agent's progress as what streams (the window's
            // `recordBackgroundWork`).
            if outcome
                && applied == Applied::Streamed
                && event.get("tool").is_some_and(|tool| {
                    !truthy(tool.get("parentId"))
                        && tool.get("status").and_then(Value::as_str) != Some("running")
                })
            {
                applied = Applied::AtOnce;
            }
            state.dirty = state.dirty.max(applied);
            applied
        };
        self.schedule(applied);
    }

    /// Saves what changed now, or when it is due.
    fn schedule(self: &Arc<Self>, applied: Applied) {
        let wait = {
            let mut state = lock(&self.state);
            match applied {
                Applied::Nothing => return,
                Applied::AtOnce | Applied::Told => {
                    if state.queued {
                        return;
                    }
                    state.queued = true;
                    None
                }
                Applied::Streamed | Applied::Clock => {
                    let due = state.due(applied);
                    if state.queued || state.timed.is_some_and(|timed| timed <= due) {
                        return;
                    }
                    state.timed = Some(due);
                    Some(due)
                }
            }
        };
        let record = self.clone();
        crate::runtime::spawn(async move {
            if let Some(due) = wait {
                tokio::time::sleep_until(due.into()).await;
                let mut state = lock(&record.state);
                if state.timed == Some(due) {
                    state.timed = None;
                }
            }
            record.save().await;
        });
    }

    /// Saves the message into its chat, if it changed and the chat holds it.
    pub(crate) async fn save(self: &Arc<Self>) {
        let _one = self.saving.lock().await;
        let record = self.clone();
        let started = Instant::now();
        let written = crate::panics::spawn_blocking(move || record.write())
            .await
            .unwrap_or_else(|_| Err("A reply's save stopped".into()));
        let ms = started.elapsed().as_millis() as u64;
        match written {
            Ok(Some(saved)) => {
                {
                    let mut state = lock(&self.state);
                    state.saved_at = Some(Instant::now());
                    state.save_ms = ms;
                    state.save_bytes = saved.bytes;
                }
                // The next poll publishes it, and one runs now for what a reader waits for.
                if let Some(sync) = self.app.try_state::<crate::relay_sync::Sync>() {
                    sync.mark(&self.chat);
                }
                if saved.told {
                    publish_now(&self.app);
                }
            }
            Ok(None) => {}
            Err(error) => {
                let first = !std::mem::replace(&mut lock(&self.state).failed, true);
                if first {
                    self.report(&error);
                }
            }
        }
        if let Some(records) = self.app.try_state::<Records>() {
            records.settled(self);
        }
    }

    /// Adds what changed beside the chat, unless that is to be written whole for it (`State::adds_to`).
    fn add(&self, root: &Path, held: &mut workspace_file::Held, taken: &mut Applied) -> Added {
        let added = workspace_file::add_to_reply(root, held, &self.chat, &self.run, |saved| {
            let mut guard = lock(&self.state);
            let state = &mut *guard;
            if state.message.is_none() {
                state.adopt(saved.clone());
            }
            let changes = match state.dirty {
                Applied::Nothing => Vec::new(),
                _ => differ(saved, state.adds_to(saved)?),
            };
            state.queued = false;
            *taken = std::mem::take(&mut state.dirty);
            Some(changes)
        });
        let mut state = lock(&self.state);
        match added {
            Added::To(_) => {}
            // The chat has it, as with a window's save that took it along.
            Added::Nothing => *taken = Applied::Nothing,
            Added::NoReply => state.queued = false,
            Added::Not => state.dirty = state.dirty.max(std::mem::take(taken)),
        }
        added
    }

    /// Writes the message into its chat under the storage lock: what it wrote, or `None` when
    /// nothing changed or the chat holds no such reply.
    fn write(&self) -> Result<Option<Saved>, String> {
        let mut taken = Applied::Nothing;
        let written = crate::with_workspace(&self.app, |root, held| {
            match self.add(root, held, &mut taken) {
                Added::To(chat) => return Ok(Some(chat.size())),
                Added::Nothing | Added::NoReply => return Ok(None),
                Added::Not => {}
            }
            workspace_file::change_text(root, held, &self.chat, |text| {
                let (message, updated) = {
                    let mut state = lock(&self.state);
                    if state.message.is_none() {
                        if let Some(found) = reply_in(text, &self.run) {
                            state.adopt(found);
                        }
                    }
                    state.queued = false;
                    let Some(message) = &state.message else {
                        return Ok(None);
                    };
                    if state.dirty == Applied::Nothing {
                        return Ok(None);
                    }
                    let idle = truthy(message.get("idleCompact"));
                    let message = serde_json::to_string(message)
                        .map_err(|_| "Cannot write a reply's record")?;
                    taken = std::mem::take(&mut state.dirty);
                    let updated = state.ended_at.clone().filter(|_| !idle);
                    (message, updated)
                };
                Ok(with_reply(text, &self.run, &message, updated.as_deref()))
            })
        });
        match written {
            Ok(Some(bytes)) => Ok(Some(Saved {
                bytes,
                told: taken == Applied::Told,
            })),
            other => {
                // What was taken was not saved, so it waits for the next save.
                if taken != Applied::Nothing {
                    let mut state = lock(&self.state);
                    state.dirty = state.dirty.max(taken);
                }
                other.map(|_| None)
            }
        }
    }

    /// A save that failed, kept in app data `diagnostics/` once for each reply
    /// (docs/standards/diagnostics.md). What it did not save waits for the next save.
    fn report(&self, error: &str) {
        let Ok(data) = self.app.path().app_local_data_dir() else {
            return;
        };
        let at = crate::diagnostics::now_ms();
        let report = serde_json::json!({
            "noticedAt": crate::diagnostics::rfc3339(at),
            "chat": self.chat,
            "run": self.run,
            "error": error,
        });
        let _ = crate::diagnostics::save(
            &data.join(crate::diagnostics::FOLDER),
            &crate::diagnostics::stamp(at),
            "replyRecord",
            &report,
        );
    }

    /// Records the reply's end and saves it, before its window hears of it.
    pub async fn end(self: &Arc<Self>, end: &Result<String, String>) {
        {
            let mut guard = lock(&self.state);
            let state = &mut *guard;
            let elapsed = self.began.elapsed().as_millis().min(u64::MAX as u128) as u64;
            match &mut state.message {
                Some(message) => apply::end(message, end, elapsed),
                None => state.end = Some((end.clone(), elapsed)),
            }
            state.ended_at = Some(now());
            // Other devices hear of a reply's end at once.
            state.dirty = Applied::Told;
        }
        self.save().await;
        if let Some(records) = self.app.try_state::<Records>() {
            if lock(&self.state).message.is_none() {
                records.unplaced(self);
            }
            records.ended(self);
        }
    }
}

/// What a save wrote: how many bytes the chat has now, and whether a reader waits for what it holds.
struct Saved {
    bytes: u64,
    told: bool,
}

/// The time as JavaScript's `toISOString` writes it.
fn now() -> String {
    crate::diagnostics::rfc3339(crate::diagnostics::now_ms())
}

/// Asks the sync to send what changed now, for a reply's question, a message to the reader or
/// its end, which the window asked the relay for at once.
pub(crate) fn publish_now(app: &App) {
    let linked = app
        .try_state::<crate::relay::Relay>()
        .is_some_and(|relay| relay.link().is_some());
    if !linked || app.try_state::<crate::relay_sync::Sync>().is_none() {
        return;
    }
    let app = app.clone();
    crate::runtime::spawn(async move {
        let _ = crate::relay_sync::poll(&app, true).await;
    });
}

/// Where the reply of `run` sits among a chat's messages.
pub(crate) fn reply_at(messages: &[&RawValue], run: &str) -> Option<usize> {
    messages.iter().rposition(|message| {
        light::fields(message.get()).is_some_and(|fields| {
            let read = |name: &str| {
                light::field(&fields, name)
                    .and_then(|value| serde_json::from_str::<String>(value.get()).ok())
            };
            read("role").as_deref() == Some("assistant") && read("runId").as_deref() == Some(run)
        })
    })
}

/// The reply of `run` in a chat's text.
fn reply_in(chat: &str, run: &str) -> Option<Map<String, Value>> {
    let fields = light::fields(chat)?;
    let messages = light::list(light::field(&fields, "messages")?.get())?;
    let index = reply_at(&messages, run)?;
    serde_json::from_str(messages[index].get()).ok()
}

/// A chat's text with the reply of `run` replaced by `message`, and its `updatedAt` by `updated`
/// where given. `None` when the chat holds no such reply.
fn with_reply(chat: &str, run: &str, message: &str, updated: Option<&str>) -> Option<String> {
    let fields = light::fields(chat)?;
    let messages = light::list(light::field(&fields, "messages")?.get())?;
    let index = reply_at(&messages, run)?;
    let mut list = String::with_capacity(chat.len() + message.len());
    light::array(
        &mut list,
        messages
            .iter()
            .enumerate()
            .map(|(at, kept)| if at == index { message } else { kept.get() }),
    );
    let updated = updated.and_then(|at| serde_json::to_string(at).ok());
    let dated = fields.iter().any(|(name, _)| name == "updatedAt");
    let mut out = String::with_capacity(list.len() + chat.len() / 8);
    light::object(
        &mut out,
        fields
            .iter()
            .map(|(name, value)| match (name.as_str(), &updated) {
                ("messages", _) => (name.as_str(), list.as_str()),
                ("updatedAt", Some(at)) => (name.as_str(), at.as_str()),
                _ => (name.as_str(), value.get()),
            })
            .chain(
                updated
                    .as_deref()
                    .filter(|_| !dated)
                    .map(|at| ("updatedAt", at)),
            ),
    );
    Some(out)
}

/// Starts recording a reply of a chat that `feed` reports to its window, when this app records
/// replies.
pub fn start(
    app: &App,
    request: &crate::providers::RunRequest,
    feed: &crate::reply_feed::Feed,
) -> Option<Arc<Record>> {
    let records = app.try_state::<Records>()?;
    let chat = request.conversation_id.as_deref()?;
    let record = records.open(app, chat, &request.run_id);
    feed.record(record.clone());
    Some(record)
}

/// Whether a text is a UUID as zod's `uuid()` reads one.
pub(crate) fn is_uuid(text: &str) -> bool {
    static UUID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    UUID.get_or_init(|| {
        regex::Regex::new(
            "^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$",
        )
        .expect("the pattern is valid")
    })
    .is_match(text)
}

/// The chat's text with the message that began a turn of its parked CLI and the reply that answers
/// it, running, as the window adds them (`peerReplyMessages` in src/lib/peer-replies.ts and
/// `takePeerReply` in src/routes/+page.svelte): like a message sent, they bring a chat in History
/// back, end its rewind and its last reply's plan to go on after a usage limit, and date the chat.
/// `None` for a chat that holds the reply already, as one a window added first, or where the
/// window's schemas would refuse them.
fn turn_added(text: &str, run: &str, begun: &crate::peer_replies::Begun) -> Option<String> {
    use crate::peer_replies::Begun;
    use crate::relay_sync::json::get;
    let Value::Object(mut chat) = serde_json::from_str::<Value>(text).ok()? else {
        return None;
    };
    let messages = chat.get("messages")?.as_array()?;
    if messages
        .iter()
        .any(|message| message.get("runId").and_then(Value::as_str) == Some(run))
    {
        return None;
    }
    let ids = begun.ids();
    let created = crate::diagnostics::rfc3339(begun.at());
    // The reply runs on the process the chat's last reply parked, with that reply's settings.
    let last = messages.iter().rev().find(|message| {
        message.get("role").and_then(Value::as_str) == Some("assistant")
            && truthy(message.get("settings"))
    });
    let mut reply = Map::new();
    reply.insert("id".into(), ids.reply_id.clone().into());
    reply.insert("role".into(), "assistant".into());
    reply.insert(
        "settings".into(),
        last.and_then(|message| message.get("settings"))
            .or(chat.get("settings"))?
            .clone(),
    );
    reply.insert(
        "modelName".into(),
        last.and_then(|message| get(message, "modelName"))
            .cloned()
            .unwrap_or_else(|| "".into()),
    );
    if let Some(label) = last
        .and_then(|message| message.get("executionLabel"))
        .filter(|label| truthy(Some(label)))
    {
        reply.insert("executionLabel".into(), label.clone());
    }
    reply.insert("runId".into(), run.into());
    reply.insert("blocks".into(), Value::Array(Vec::new()));
    reply.insert("status".into(), "running".into());
    reply.insert("createdAt".into(), created.clone().into());
    let mut message = Map::new();
    message.insert("id".into(), ids.message_id.clone().into());
    message.insert("role".into(), "user".into());
    match begun {
        Begun::Peer(peer) => {
            let mut from = Map::new();
            if let Some(chat) = peer.chat_id.as_deref().filter(|id| is_uuid(id)) {
                from.insert("chatId".into(), chat.into());
            }
            from.insert("name".into(), peer.name.clone().into());
            message.insert("fromChat".into(), Value::Object(from));
        }
        Begun::Report(report) => {
            let mut from = Map::new();
            from.insert("kind".into(), report.kind.into());
            message.insert("fromWork".into(), Value::Object(from));
        }
    }
    let mut block = Map::new();
    block.insert("type".into(), "markdown".into());
    block.insert("text".into(), begun.text().into());
    message.insert("blocks".into(), Value::Array(vec![Value::Object(block)]));
    message.insert("status".into(), "complete".into());
    message.insert("createdAt".into(), created.clone().into());
    let (message, reply) = (Value::Object(message), Value::Object(reply));
    if crate::relay_sync::schema::message_problem(&message).is_some()
        || crate::relay_sync::schema::message_problem(&reply).is_some()
    {
        return None;
    }
    // A chat in History comes back to Active, and a rewind it held ends.
    if truthy(chat.get("archived")) {
        chat.insert("archived".into(), false.into());
    }
    chat.remove("rewind");
    let Some(Value::Array(messages)) = chat.get_mut("messages") else {
        return None;
    };
    // A reply a usage limit stopped no longer goes on by itself (`endLimitPlan`).
    if let Some(Value::Object(limited)) = messages.last_mut() {
        let stopped = limited.get("role").and_then(Value::as_str) == Some("assistant")
            && limited.get("status").and_then(Value::as_str) == Some("error")
            && truthy(limited.get("usageLimit"));
        if let Some(Value::Object(plan)) = limited.get_mut("autoContinue").filter(|_| stopped) {
            if !truthy(plan.get("off")) {
                plan.insert("off".into(), true.into());
                plan.insert("changedAt".into(), created.clone().into());
            }
        }
    }
    messages.push(message);
    messages.push(reply);
    chat.insert("updatedAt".into(), created.into());
    serde_json::to_string(&Value::Object(chat)).ok()
}

/// Adds to its chat the message that began a turn the chat's parked CLI took by itself, for another
/// session's message or for its background work, and the reply that answers it, so the reply is
/// recorded with no window following it (peer_replies.rs). A window that hears of the turn adds the
/// same two, by the ids the turn names.
pub async fn add_turn(app: &App, chat: &str, run: &str, begun: &crate::peer_replies::Begun) {
    let ids = begun.ids();
    if app.try_state::<Records>().is_none() || ids.message_id.is_empty() || ids.reply_id.is_empty()
    {
        return;
    }
    let (app, chat, run, begun) = (app.clone(), chat.to_owned(), run.to_owned(), begun.clone());
    let added = crate::panics::spawn_blocking(move || {
        crate::with_workspace(&app, |root, held| {
            workspace_file::change_text(root, held, &chat, |text| {
                Ok(turn_added(text, &run, &begun))
            })
        })
        .map(|written| written.is_some().then_some((app, chat)))
    })
    .await;
    if let Ok(Ok(Some((app, chat)))) = added {
        if let Some(sync) = app.try_state::<crate::relay_sync::Sync>() {
            sync.mark(&chat);
        }
    }
}

/// Background work that reported after its reply ended: a call's outcome, or a sub-agent's or a
/// native workflow's progress, for that saved reply.
pub fn outcome(app: &App, chat: &str, run: &str, event: Value) {
    let Some(records) = app.try_state::<Records>() else {
        return;
    };
    records.late(app, chat, run).take(event, true);
}
