//! The chats and the workspace's settings as the window holds them (docs/decisions/one-core.md):
//! the app keeps and saves them, and the window reads them, shows them and asks for each change. It
//! opens them a few megabytes at a time without the work of their replies (the core's light.rs),
//! holds whole only the chats that are shown or that reply, and takes what the sync, the app or
//! another interface saves as it is told of it (`studio-sync`).
//!
//! A change shows at once and goes to the app in one line of saves, one after another. What the
//! window builds a change on is the copy it last took, which it names (`adopted`), so the app
//! merges it with what was saved meanwhile by the sync's rules (relay_sync/window.rs).
mod rows;

use super::{
    chat::{Chat, Reading, Row, Saved, Whole},
    settings::{Index, Installation},
};
use crate::client::{Client, Host};
use crate::start_times::mark;
use crate::usage::records::Records;
use agent_studio_core::sends::queue;
use futures::{StreamExt, channel::mpsc, channel::oneshot, future::BoxFuture, stream};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, SharedString, WeakEntity,
};
use rows::Rows;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value, json, value::RawValue};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    fmt::Write as _,
    time::Duration,
};

/// The most one read asks for, in bytes of chats as they are saved, and how many go at once: the app
/// answers each from the files of its own.
const READ: usize = 32 << 20;
const AT_ONCE: usize = 6;
/// How long after it took copies of chats the window tells the app so, where it has nothing else to
/// send: until then the app holds the text of each, in case the sync changes it before.
const TELLS_TAKEN: Duration = Duration::from_secs(5);
/// How often a save may move the chats between two reads before opening them fails.
const ATTEMPTS: usize = 5;
/// What a read answers once the chats were saved since they were opened.
const MOVED: &str = agent_studio_core::parts::MOVED;
/// What a change answers when it builds on a chat the app does not hold.
const SEND_WHOLE: &str = agent_studio_core::chats::SEND_WHOLE;
/// How many chats stay whole after they were last shown, so that going back to one shows it at
/// once.
const RECENT: usize = 4;
/// How long a save may take before the window says that it does (`saveWarning`).
const UNANSWERED: Duration = Duration::from_secs(30);
/// How long after a save failed what waits to be saved is tried again.
const TRIES_AGAIN: Duration = Duration::from_secs(5);
/// How long a message waits for the changes made before it to be saved (`replySaveWait`).
const MESSAGE_WAITS: Duration = Duration::from_secs(10);

/// How the chats stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Opening,
    Ready,
    Failed(SharedString),
}

/// What became of the chats, for what follows them.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// They can be read.
    Opened,
    /// The app saved these chats otherwise than the window held them, or added them.
    Taken(Vec<SharedString>),
    /// This one is held whole now, as the lists had it already.
    Read(SharedString),
    /// These are gone.
    Removed(Vec<SharedString>),
    /// The settings changed, here or elsewhere.
    Settings,
}

impl EventEmitter<Told> for Workspace {}

/// How a chat the window changed has to be sent.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Unsaved {
    /// Its fields beside its messages.
    Head,
    /// All of it: the window made it.
    New,
}

/// A copy of a chat the window took, by the file it was read from.
type File = Option<String>;

/// What the app saved that the window has yet to take.
#[derive(Default)]
struct Waiting {
    chats: BTreeSet<SharedString>,
    gone: BTreeSet<SharedString>,
    settings: bool,
}

impl Waiting {
    fn is_empty(&self) -> bool {
        self.chats.is_empty() && self.gone.is_empty() && !self.settings
    }
}

/// Changes the window has not sent yet.
#[derive(Default)]
struct Changes {
    chats: BTreeMap<SharedString, Unsaved>,
    /// The settings, or which chats there are and in which order.
    index: bool,
}

impl Changes {
    fn is_empty(&self) -> bool {
        self.chats.is_empty() && !self.index
    }
}

/// Changes a saved chat's JSON, all of it, or says why it cannot.
type Edit = Box<dyn FnOnce(&mut Value) -> Result<(), String> + Send>;
/// Changes the settings as they are saved, the same way each time.
type Change = Box<dyn Fn(&mut Map<String, Value>)>;
type Answer = oneshot::Sender<Result<(), String>>;

/// What is done one after another, so that each save builds on the one before.
enum Job {
    /// Sends what changed.
    Save,
    /// Takes what the app saved.
    Take,
    /// Changes a chat as it is saved, its messages included.
    Edit {
        chat: SharedString,
        edit: Edit,
        done: Answer,
    },
    /// Adds chats with everything in them, and changes the settings, in one save.
    Add {
        chats: Vec<Value>,
        change: Change,
        done: Answer,
    },
    /// Changes the settings once they are saved so.
    Keep { change: Change, done: Answer },
    /// Deletes chats, and changes the settings with that, once it is saved.
    Delete {
        chats: Vec<SharedString>,
        change: Change,
        done: Answer,
    },
    /// Waits for everything asked for before it, and holds what comes after until it is over.
    Then(Box<dyn FnOnce() -> BoxFuture<'static, ()> + Send>),
}

pub struct Workspace {
    client: Client,
    phase: Phase,
    rows: Rows,
    index: Index,
    installation: Option<Installation>,
    /// The chats held whole: those something shows or follows, by weak reference.
    whole: HashMap<SharedString, WeakEntity<Chat>>,
    /// The last few that were shown.
    recent: VecDeque<(SharedString, Entity<Chat>)>,
    /// The one that is about to be, read before it is asked for.
    expected: Option<Entity<Chat>>,
    /// The replies this window follows, by their run: it keeps its own copy of each.
    followed: HashSet<SharedString>,
    changes: Changes,
    waiting: Waiting,
    adopted: BTreeMap<SharedString, File>,
    /// The settings it took, by the number of their reading.
    adopted_settings: Option<u64>,
    /// The app is to hear of those though nothing changed, and will in a while.
    tells_taken: bool,
    telling: bool,
    line: mpsc::UnboundedSender<Job>,
    /// A save or a take already waits in the line.
    saves: bool,
    takes: bool,
    /// What a save could not save will be tried again in a while.
    tries: bool,
    /// The chats deleted in this window.
    deleted: HashSet<SharedString>,
    /// Why the last save failed, or that one under way takes long.
    pub trouble: Option<SharedString>,
    /// How many chats could not be read as the workspace was opened.
    pub lost: usize,
}

/// A chat read without the work of its replies, made a row where the answer is read, off the
/// window's thread.
struct Light(Row);

impl<'de> Deserialize<'de> for Light {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Read {
            chat: Saved,
        }
        let read = Read::deserialize(from)?;
        Ok(Self(Row::read(read.chat)))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Opened {
    /// A file of an earlier version, whole.
    Whole(Option<Value>),
    #[allow(dead_code)]
    Fresh(serde::de::IgnoredAny),
    Parts {
        rest: Map<String, Value>,
        chats: Vec<(String, usize)>,
        read: u64,
        #[serde(default)]
        lost: usize,
    },
}

/// What a save by the sync, the app or another interface changed (the core's `studio-sync`).
#[derive(Deserialize)]
struct Changed {
    #[serde(default)]
    chats: Vec<SharedString>,
    #[serde(default)]
    removed: Vec<SharedString>,
    #[serde(default)]
    meta: bool,
}

/// Copies the window takes.
#[derive(Deserialize)]
struct Adopted {
    chats: Vec<AdoptedChat>,
    #[serde(default)]
    index: Option<Map<String, Value>>,
    /// Which reading of the settings that is.
    #[serde(default)]
    read: Option<u64>,
}

#[derive(Deserialize)]
struct AdoptedChat {
    id: SharedString,
    file: File,
    chat: Option<Saved>,
}

/// A copy the window takes, read as far as it is to be held.
enum Copy {
    /// With its row, and whether the lists had that already.
    Whole(Whole, Row, bool),
    Listed(Row),
}

/// `Adopted` as it is read off the window's thread.
struct Taken {
    chats: Vec<(SharedString, File, Option<Copy>)>,
    /// The rows the window had as it asked: one it has no longer was deleted since.
    had: HashMap<SharedString, Row>,
    index: Option<Map<String, Value>>,
    read: Option<u64>,
}

impl Taken {
    /// Reads the chats `whole` names whole, and the others as the lists hold them.
    fn read(adopted: Adopted, whole: &[SharedString], had: HashMap<SharedString, Row>) -> Self {
        let chats = adopted.chats.into_iter();
        let chats = chats.map(|AdoptedChat { id, file, chat }| {
            let copy = chat.map(|saved| match whole.contains(&id) {
                true => {
                    let (whole, mut row) = Whole::from(saved).row();
                    let had = had.get(&id);
                    had.into_iter().for_each(|had| row.keep_records(had));
                    let listed = had.is_some_and(|had| had.is_like(&row));
                    Copy::Whole(whole, row, listed)
                }
                false => Copy::Listed(Row::read(saved)),
            });
            (id, file, copy)
        });
        Self {
            chats: chats.collect(),
            had,
            index: adopted.index,
            read: adopted.read,
        }
    }
}

/// The ids to read together, in order: as many as `READ` holds, and at least one.
fn reads(chats: Vec<(String, usize)>) -> Vec<Vec<String>> {
    let mut reads: Vec<Vec<String>> = Vec::new();
    let mut size = 0;
    for (id, bytes) in chats {
        match reads.last_mut() {
            Some(read) if size + bytes <= READ => {
                read.push(id);
                size += bytes;
            }
            _ => {
                reads.push(vec![id]);
                size = bytes;
            }
        }
    }
    reads
}

/// Everything the window opens with.
struct Read {
    index: Map<String, Value>,
    rows: Vec<Row>,
    lost: usize,
}

/// The settings of a workspace nothing was saved of (`initialWorkspace`).
fn first() -> Map<String, Value> {
    let first = json!({
        "version": 3,
        "fleet": { "computers": [], "environments": [], "accounts": [], "connections": [] },
        "preferences": {
            "lastProvider": "codex", "modelByProvider": {}, "reasoningByProvider": {},
        },
    });
    first.as_object().cloned().unwrap_or_default()
}

async fn read_all(client: &Client) -> Result<Read, String> {
    let mut attempt = 0;
    'opening: loop {
        attempt += 1;
        let opened: Opened = client.call("open_workspace", json!({})).await?;
        let (index, chats, read, lost) = match opened {
            Opened::Parts {
                rest,
                chats,
                read,
                lost,
            } => (rest, chats, read, lost),
            Opened::Fresh(_) | Opened::Whole(None) => {
                return Ok(Read {
                    index: first(),
                    rows: Vec::new(),
                    lost: 0,
                });
            }
            Opened::Whole(Some(_)) => {
                return Err("Open these chats once with Agent Studio 1.5.10 first.".into());
            }
        };
        mark("the list of the chats");
        let mut rows = Vec::with_capacity(chats.len());
        let asked = reads(chats).into_iter().map(|ids| {
            let arguments = json!({ "read": read, "ids": ids, "listed": true });
            client.call::<Vec<Light>>("read_workspace_chats", arguments)
        });
        let mut answers = stream::iter(asked).buffered(AT_ONCE);
        while let Some(answer) = answers.next().await {
            match answer {
                Ok(chats) => rows.extend(chats.into_iter().map(|Light(row)| row)),
                // A save changed what is kept between two reads.
                Err(error) if error.contains(MOVED) && attempt < ATTEMPTS => continue 'opening,
                Err(error) => return Err(error),
            }
        }
        mark("every chat read");
        return Ok(Read { index, rows, lost });
    }
}

/// An id for something the window makes.
pub fn new_id() -> SharedString {
    uuid::Uuid::new_v4().to_string().into()
}

impl Workspace {
    /// The chats of the app behind `client`, not read yet (`open`).
    pub fn new(client: &Client, cx: &mut App) -> Entity<Self> {
        let (line, mut jobs) = mpsc::unbounded();
        let workspace = cx.new(|cx: &mut Context<Self>| {
            cx.subscribe(client.events(), |workspace, _, told, cx| {
                if &*told.event == "studio-sync"
                    && let Some(changed) = told.read::<Changed>()
                {
                    workspace.hear(changed, cx);
                }
            })
            .detach();
            Self {
                client: client.clone(),
                phase: Phase::default(),
                rows: Rows::default(),
                index: Index::default(),
                installation: None,
                whole: HashMap::new(),
                recent: VecDeque::new(),
                expected: None,
                followed: HashSet::new(),
                changes: Changes::default(),
                waiting: Waiting::default(),
                adopted: BTreeMap::new(),
                tells_taken: false,
                telling: false,
                adopted_settings: None,
                line,
                saves: false,
                takes: false,
                tries: false,
                deleted: HashSet::new(),
                trouble: None,
                lost: 0,
            }
        });
        let works = workspace.downgrade();
        cx.spawn(async move |cx| {
            while let Some(job) = jobs.next().await {
                let done = match job {
                    Job::Save => save(&works, cx).await,
                    Job::Take => take(&works, cx).await,
                    Job::Edit { chat, edit, done } => {
                        let edited = edit_saved(&works, chat, edit, cx).await;
                        let _ = done.send(edited);
                        Some(())
                    }
                    Job::Add {
                        chats,
                        change,
                        done,
                    } => {
                        let added = add_saved(&works, chats, change, cx).await;
                        let _ = done.send(added);
                        Some(())
                    }
                    Job::Keep { change, done } => {
                        let kept = keep(&works, change, cx).await;
                        let _ = done.send(kept);
                        Some(())
                    }
                    Job::Delete {
                        chats,
                        change,
                        done,
                    } => {
                        let deleted = delete_saved(&works, chats, change, cx).await;
                        let _ = done.send(deleted);
                        Some(())
                    }
                    Job::Then(work) => {
                        work().await;
                        Some(())
                    }
                };
                if done.is_none() {
                    break;
                }
            }
        })
        .detach();
        workspace
    }

    /// Reads the workspace, or reads it again after that failed.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Opening;
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |workspace, cx| {
            let installation = client.call::<Option<Installation>>("get_installation", json!({}));
            let (installation, read) = futures::join!(installation, read_all(&client));
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.installation = installation.ok().flatten();
                match read {
                    Ok(read) => {
                        workspace.rows = Rows::of(read.rows);
                        workspace.index = Index::new(read.index);
                        workspace.lost = read.lost;
                        workspace.phase = Phase::Ready;
                        cx.emit(Told::Opened);
                    }
                    Err(error) => workspace.phase = Phase::Failed(error.into()),
                }
                // What was told of while they were read.
                workspace.take_soon();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn is_ready(&self) -> bool {
        self.phase == Phase::Ready
    }

    /// The app on this computer.
    pub fn installation(&self) -> Option<&Installation> {
        self.installation.as_ref()
    }

    /// Whether this computer runs the replies of the account `connection` (`runsHere`).
    pub fn runs_here(&self, connection: Option<&str>) -> bool {
        let Some(connection) = connection else {
            return true;
        };
        let Some(here) = &self.installation else {
            return false;
        };
        let fleet = &self.index.fleet;
        let connection = fleet.connection(connection);
        connection.is_some_and(|connection| {
            fleet.execution_host(&connection.environment_id) == here.id.as_ref()
        })
    }

    /// The computer that runs the CLIs of the environment `id`.
    pub fn host_of_environment(&self, id: &str) -> Host {
        let host = self.index.fleet.execution_host(id);
        match &self.installation {
            Some(here) if here.id != host => Host::Other(host.to_owned().into()),
            _ => Host::Here,
        }
    }

    /// The computer that runs the replies of the account `connection`.
    pub fn host_of(&self, connection: Option<&str>) -> Host {
        let connection = connection.and_then(|id| self.index.fleet.connection(id));
        connection.map_or(Host::Here, |connection| {
            self.host_of_environment(&connection.environment_id)
        })
    }

    /// The settings of the chat `id` as they are saved.
    pub fn raw_settings(&self, id: &str) -> Value {
        let settings = self.rows.get(id).and_then(|row| row.raw.get("settings"));
        settings.cloned().unwrap_or_default()
    }

    /// The workspace's settings.
    pub fn settings(&self) -> &Index {
        &self.index
    }

    /// Every chat, in the workspace's order.
    pub fn rows(&self) -> impl DoubleEndedIterator<Item = &Row> + Clone {
        self.rows.iter()
    }

    /// What each reply of the chat of `row` used and took, with what its running one told since the lists last heard of it.
    pub fn spent(&self, row: &Row, cx: &App) -> Records {
        let runs = row.running().and_then(|_| self.held(&row.id));
        runs.map_or_else(|| row.spent.clone(), |chat| chat.read(cx).spent())
    }

    /// The same as a list, which tells some of them apart from the others without a look at each.
    pub fn all(&self) -> &Rows {
        &self.rows
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.get(id)
    }

    /// The chat `id` held whole, read if it is not: it says itself how its reading stands. Whoever
    /// holds the entity keeps it so.
    pub fn hold(&mut self, id: &str, cx: &mut Context<Self>) -> Option<Entity<Chat>> {
        if let Some(chat) = self.held(id) {
            return Some(chat);
        }
        let row = self.rows.get(id)?;
        let chat = cx.new(|_| Chat::of_row(row));
        let id = row.id.clone();
        self.whole.retain(|_, chat| chat.is_upgradable());
        self.whole.insert(id.clone(), chat.downgrade());
        self.read_whole(id, cx);
        Some(chat)
    }

    /// The chat `id` while something holds it whole.
    pub fn held(&self, id: &str) -> Option<Entity<Chat>> {
        self.whole.get(id)?.upgrade()
    }

    /// How many chats something holds whole.
    #[cfg(any(test, feature = "checks"))]
    pub fn held_count(&self) -> usize {
        let held = self.whole.values();
        held.filter(|chat| chat.is_upgradable()).count()
    }

    /// Reads the chat `id`, which a press just began to open: by the time that ends, most are there.
    pub fn expects(&mut self, id: &str, cx: &mut Context<Self>) {
        self.expected = self.hold(id, cx);
    }

    /// The chat a press is to open.
    #[cfg(test)]
    pub fn expected<'a>(&'a self, cx: &'a App) -> Option<&'a SharedString> {
        self.expected.as_ref().map(|chat| &chat.read(cx).id)
    }

    /// Lets go of a chat a press was to open, but for `id`: what the window goes to after the press.
    pub fn expects_only(&mut self, id: Option<&str>, cx: &App) {
        let is = |chat: &Entity<Chat>| Some(chat.read(cx).id.as_ref()) == id;
        self.expected.take_if(|chat| !is(chat));
    }

    /// Keeps `chat` whole for a while after it was shown.
    pub fn shown(&mut self, chat: &Entity<Chat>, cx: &App) {
        self.expected = None;
        let id = chat.read(cx).id.clone();
        self.recent.retain(|(known, _)| *known != id);
        self.recent.push_front((id, chat.clone()));
        self.recent.truncate(RECENT);
    }

    /// Reads a chat whole for the first time. One the window made is whole already.
    fn read_whole(&mut self, id: SharedString, cx: &mut Context<Self>) {
        if self.changes.chats.get(&id) == Some(&Unsaved::New) {
            if let Some(chat) = self.held(&id) {
                chat.update(cx, |chat, _| chat.reading = Reading::Whole);
            }
            return;
        }
        // As one the app saved: the copy taken is what a change of it builds on.
        self.waiting.chats.insert(id);
        self.take_soon();
    }

    /// Keeps this window's own copy of the reply of `run`, which it follows from now on, or no
    /// longer.
    pub fn follows(&mut self, run: &SharedString, follows: bool) {
        if follows {
            self.followed.insert(run.clone());
        } else {
            self.followed.remove(run);
        }
    }

    /// The lists show the chat `id`, held whole, as it is now. What tells them nothing new, as what its sub-agents
    /// say with every word they write, has nothing drawn again.
    pub fn refresh(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.held(id) {
            let row = chat.read(cx).row();
            let before = self.rows.get(&row.id);
            let is_news = before.is_none_or(|before| !row.is_no_news_to(before));
            self.rows.insert(row);
            if is_news {
                cx.notify();
            }
        }
    }

    /// Changes the fields of the chat `id` beside its messages, as they are saved: at once here, and
    /// in the app with the next save.
    pub fn change_chat(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Map<String, Value>),
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.rows.get(id) else {
            return;
        };
        let mut raw = (*row.raw).clone();
        change(&mut raw);
        if raw == *row.raw {
            return;
        }
        let (id, row) = (row.id.clone(), row.with_head(raw.clone()));
        self.rows.insert(row);
        if let Some(chat) = self.held(&id) {
            chat.update(cx, |chat, cx| {
                chat.set_raw(raw);
                cx.notify();
            });
        }
        self.changes.chats.entry(id).or_insert(Unsaved::Head);
        self.save_soon();
        cx.notify();
    }

    /// Gives the chat `id` other settings for its next message, which it says when: after all this
    /// window knows of what was chosen for it (`queue::choose`).
    pub fn choose(&mut self, id: &str, settings: impl FnOnce(&mut Value), cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(id) else {
            return;
        };
        let mut chat = Value::Object((*row.raw).clone());
        let mut chosen = chat["settings"].take();
        settings(&mut chosen);
        queue::choose(&mut chat, chosen, self.index.raw());
        let change = |raw: &mut Map<String, Value>| {
            for name in ["settings", "chosenAt"] {
                raw.insert(name.into(), chat[name].take());
            }
        };
        self.change_chat(id, change, cx);
    }

    /// Changes the workspace's settings, as they are saved.
    pub fn change_settings(
        &mut self,
        change: impl FnOnce(&mut Map<String, Value>),
        cx: &mut Context<Self>,
    ) {
        if self.index.change(change) {
            self.changes.index = true;
            self.save_soon();
            cx.emit(Told::Settings);
            cx.notify();
        }
    }

    /// As `change_settings`, for a form that says why the app could not save it: the change shows
    /// once it is saved, and where that fails nothing changes. `change` may be asked for twice.
    pub fn keep_settings(
        &self,
        change: impl Fn(&mut Map<String, Value>) + 'static,
    ) -> BoxFuture<'static, Result<(), String>> {
        let (done, heard) = oneshot::channel();
        let change = Box::new(change);
        let _ = self.line.unbounded_send(Job::Keep { change, done });
        heard_of(heard)
    }

    /// Changes the chat `id` as it is saved, its messages included, and shows it once it is saved.
    pub fn edit_chat(
        &mut self,
        id: &str,
        edit: impl FnOnce(&mut Value) -> Result<(), String> + Send + 'static,
    ) -> BoxFuture<'static, Result<(), String>> {
        let (done, heard) = oneshot::channel();
        let _ = self.line.unbounded_send(Job::Edit {
            chat: id.to_owned().into(),
            edit: Box::new(edit),
            done,
        });
        heard_of(heard)
    }

    /// Adds `chat` first in the lists with everything in it, as a copy of another or an imported one
    /// has it, and shows it once it is saved.
    pub fn add_whole(&mut self, chat: Value) -> BoxFuture<'static, Result<(), String>> {
        self.add_all(vec![chat], |_| {})
    }

    /// Adds `chats` first in the lists, in this order, with everything in them, and makes `change` of
    /// the settings, all in one save: it shows once that is made, and where it fails nothing of it is.
    /// `change` may be asked for twice.
    pub fn add_all(
        &mut self,
        chats: Vec<Value>,
        change: impl Fn(&mut Map<String, Value>) + 'static,
    ) -> BoxFuture<'static, Result<(), String>> {
        let (done, heard) = oneshot::channel();
        let _ = self.line.unbounded_send(Job::Add {
            chats,
            change: Box::new(change),
            done,
        });
        heard_of(heard)
    }

    /// Adds a chat the window made, first in the lists: its fields, with no messages yet.
    pub fn add_chat(&mut self, head: Map<String, Value>, cx: &mut Context<Self>) -> SharedString {
        let row = Row::of_head(head);
        let id = row.id.clone();
        self.rows.insert(row);
        self.changes.chats.insert(id.clone(), Unsaved::New);
        self.save_soon();
        cx.notify();
        id
    }

    /// Deletes these chats, and makes `change` of the settings with that, as of what those keep of
    /// them. They go from the lists once it is saved, so that what follows them, such as their
    /// worktrees, never goes for chats that stay: where it fails, nothing changes. `change` may be
    /// asked for twice.
    pub fn delete_chats(
        &self,
        ids: &[SharedString],
        change: impl Fn(&mut Map<String, Value>) + 'static,
    ) -> BoxFuture<'static, Result<(), String>> {
        let (done, heard) = oneshot::channel();
        let _ = self.line.unbounded_send(Job::Delete {
            chats: ids.to_vec(),
            change: Box::new(change),
            done,
        });
        heard_of(heard)
    }

    /// As `delete_chats`, for a test of what follows.
    #[cfg(test)]
    pub fn remove_chats(&mut self, ids: &[SharedString], _: &mut Context<Self>) {
        drop(self.delete_chats(ids, |_| ()));
    }

    /// Lets go of the chat `id`, which the window made a moment ago and nothing could keep: what was
    /// saved of it goes with the next save.
    pub fn unmake(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.let_go(std::slice::from_ref(id), cx);
        self.changes.index = true;
        self.save_soon();
    }

    /// These chats are gone: the app deleted them, as this window asked, or never had them.
    fn let_go(&mut self, ids: &[SharedString], cx: &mut Context<Self>) {
        let gone = self.rows.remove(ids);
        if gone.is_empty() {
            return;
        }
        self.recent.retain(|(id, _)| !gone.contains(id));
        self.deleted.extend(gone.iter().cloned());
        for id in &gone {
            self.lose(id, cx);
            self.changes.chats.remove(id);
        }
        cx.emit(Told::Removed(gone));
        cx.notify();
    }

    /// The chat `id` is gone, which whoever waits until it is read has to hear.
    fn lose(&mut self, id: &str, cx: &mut Context<Self>) {
        let chat = self.whole.remove(id).and_then(|chat| chat.upgrade());
        let Some(chat) = chat.filter(|chat| chat.read(cx).reading == Reading::Reading) else {
            return;
        };
        chat.update(cx, |chat, cx| {
            chat.reading = Reading::Failed("This chat is gone.".into());
            cx.notify();
        });
    }

    /// Whether the chat `id` was deleted in this window, rather than on another device.
    pub fn deleted_here(&self, id: &str) -> bool {
        self.deleted.contains(id)
    }

    /// Does `work` once everything the window changed until now was sent, and sends nothing more
    /// until it is over: a call of the app's that builds on those changes, or changes the same.
    pub fn after_saves(&self, work: impl FnOnce() -> BoxFuture<'static, ()> + Send + 'static) {
        let _ = self.line.unbounded_send(Job::Then(Box::new(work)));
    }

    /// Whether settings changed here wait to be saved, or again after a save that failed. Once
    /// `saved` ended, none do that changed before it.
    pub fn has_unsaved_settings(&self) -> bool {
        self.changes.index
    }

    /// As `after_saves`, for a message: one whose turn did not come within ten seconds goes all the
    /// same, since a save the app never answers would hold every reply with it. Once, either way, and
    /// what comes after it waits for it.
    pub fn sends_after_saves(
        &self,
        send: impl FnOnce() -> BoxFuture<'static, ()> + Send + 'static,
        cx: &App,
    ) {
        let (comes, turn) = oneshot::channel::<()>();
        let (ends, ended) = oneshot::channel::<()>();
        let late = cx.background_executor().timer(MESSAGE_WAITS);
        cx.background_spawn(async move {
            futures::future::select(turn, Box::pin(late)).await;
            send().await;
            let _ = ends.send(());
        })
        .detach();
        self.after_saves(move || {
            let _ = comes.send(());
            Box::pin(async move {
                let _ = ended.await;
            })
        });
    }

    /// Ends once everything the window changed until now was sent, what a save before could not save
    /// included, which is tried now.
    pub fn saved(&self) -> BoxFuture<'static, ()> {
        if self.is_ready() && !self.changes.is_empty() && !self.saves {
            let _ = self.line.unbounded_send(Job::Save);
        }
        let (done, heard) = oneshot::channel::<()>();
        self.after_saves(move || {
            let _ = done.send(());
            Box::pin(std::future::ready(()))
        });
        Box::pin(async move {
            let _ = heard.await;
        })
    }

    fn save_soon(&mut self) {
        if self.is_ready() && !std::mem::replace(&mut self.saves, true) {
            let _ = self.line.unbounded_send(Job::Save);
        }
    }

    fn take_soon(&mut self) {
        let waits = self.is_ready() && !self.waiting.is_empty();
        if waits && !std::mem::replace(&mut self.takes, true) {
            let _ = self.line.unbounded_send(Job::Take);
        }
    }

    fn hear(&mut self, changed: Changed, _: &mut Context<Self>) {
        for id in changed.chats {
            self.waiting.gone.remove(&id);
            self.waiting.chats.insert(id);
        }
        for id in changed.removed {
            self.waiting.chats.remove(&id);
            self.waiting.gone.insert(id);
        }
        self.waiting.settings |= changed.meta;
        self.take_soon();
    }

    /// Reads the chat `id` again as the app saved it, as after a reply of it ended.
    pub fn read_again(&mut self, id: &SharedString) {
        self.waiting.chats.insert(id.clone());
        self.take_soon();
    }

    /// Shows the chats and settings `taken` from the app.
    fn take(&mut self, taken: Taken, cx: &mut Context<Self>) {
        let (mut chats, mut removed) = (Vec::new(), Vec::new());
        for (id, file, copy) in taken.chats {
            let now = self.rows.get(&id);
            let had = taken.had.get(&id);
            if had.is_some() && now.is_none() {
                continue;
            }
            let stayed = had.zip(now).is_some_and(|(had, now)| now.is(had));
            // One changed here while it was read waits for that change, which the app merges.
            if self.changes.chats.contains_key(&id) {
                if copy.is_some() {
                    self.waiting.chats.insert(id);
                } else {
                    self.waiting.gone.insert(id);
                }
                continue;
            }
            self.adopted.insert(id.clone(), file);
            let Some(copy) = copy else {
                if self.rows.holds(&id) {
                    self.recent.retain(|(known, _)| *known != id);
                    self.lose(&id, cx);
                    removed.push(id);
                }
                continue;
            };
            let (row, same) = match (self.held(&id), copy) {
                (Some(chat), Copy::Whole(saved, row, listed)) => {
                    let followed = &self.followed;
                    chat.update(cx, |chat, cx| {
                        let mut own = chat.has_unsent();
                        chat.take(saved, |message| {
                            let run = message.run_id.as_ref();
                            let live = message.is_running()
                                && run.is_some_and(|run| followed.contains(run));
                            own |= live;
                            live
                        });
                        cx.notify();
                        // One that opens is read whole and is what the lists hold already: they
                        // hear nothing of it, which would have all of the window drawn anew in the
                        // frame that shows its messages.
                        match own {
                            true => (Some(chat.row()), None),
                            false if listed && stayed => (None, Some(row)),
                            false => (Some(row), None),
                        }
                    })
                }
                // Let go of meanwhile.
                (None, Copy::Whole(_, row, _)) => (Some(row), None),
                // One held meanwhile is read whole after this.
                (_, Copy::Listed(row)) => (Some(row), None),
            };
            let Some(row) = row else {
                if let Some((known, same)) = self.rows.get(&id).zip(same) {
                    let mut known = known.clone();
                    known.complete(same);
                    self.rows.insert(known);
                }
                cx.emit(Told::Read(id));
                continue;
            };
            self.rows.insert(row);
            chats.push(id);
        }
        self.rows.remove(&removed);
        if let Some(index) = taken.index {
            if self.changes.index {
                self.waiting.settings = true;
            } else {
                self.adopted_settings = taken.read;
                // What this device keeps to itself is not the sync's to change.
                let mut index = index;
                if let Some(own) = self.index.raw().get("preferences") {
                    index.insert("preferences".into(), own.clone());
                }
                self.index = Index::new(index);
                cx.emit(Told::Settings);
                cx.notify();
            }
        }
        self.tell_taken_soon(cx);
        if !removed.is_empty() {
            cx.emit(Told::Removed(removed));
            cx.notify();
        }
        if !chats.is_empty() {
            cx.emit(Told::Taken(chats));
            cx.notify();
        }
    }

    /// Tells the app which copies the window took, unless a change it sends meanwhile does.
    fn tell_taken_soon(&mut self, cx: &mut Context<Self>) {
        if self.adopted.is_empty() || std::mem::replace(&mut self.telling, true) {
            return;
        }
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(TELLS_TAKEN).await;
            let _ = workspace.update(cx, |workspace, _| {
                workspace.telling = false;
                if !workspace.adopted.is_empty() {
                    workspace.tells_taken = true;
                    workspace.save_soon();
                }
            });
        })
        .detach();
    }

    /// A workspace a test or a picture made: `value` as one is exported.
    #[cfg(any(test, feature = "pictures", feature = "checks"))]
    pub fn stage(&mut self, value: Value, cx: &mut Context<Self>) {
        let mut index = value.as_object().cloned().unwrap_or_default();
        let chats = index.remove("conversations").unwrap_or_default();
        let installation = index.remove("installation");
        self.installation = installation.and_then(|here| serde_json::from_value(here).ok());
        let chats: Vec<Saved> = super::read::json(&chats.to_string()).unwrap_or_default();
        let mut rows: Vec<Row> = self.rows.iter().cloned().collect();
        for saved in chats {
            let chat = cx.new(|_| Chat::default());
            chat.update(cx, |chat, _| chat.take(saved.into(), |_| false));
            let row = chat.read(cx).row();
            self.whole.insert(row.id.clone(), chat.downgrade());
            self.recent.push_back((row.id.clone(), chat));
            rows.retain(|known| known.id != row.id);
            rows.push(row);
        }
        self.rows = Rows::of(rows);
        self.index = Index::new(index);
        self.phase = Phase::Ready;
        cx.emit(Told::Opened);
        cx.notify();
    }
}

/// What came of a job of the line.
fn heard_of(
    heard: oneshot::Receiver<Result<(), String>>,
) -> BoxFuture<'static, Result<(), String>> {
    Box::pin(async move {
        heard
            .await
            .unwrap_or_else(|_| Err("The window has closed.".into()))
    })
}

/// What one save sends.
struct Sending {
    client: Client,
    index: Map<String, Value>,
    order: Vec<SharedString>,
    /// The settings or the order changed since the last one.
    changed: bool,
    changes: Vec<(SharedString, Unsaved, Map<String, Value>)>,
    adopted: BTreeMap<SharedString, File>,
    adopted_settings: Option<u64>,
}

impl Sending {
    /// The bytes of a `change_workspace` call: `more` are changes made beside these.
    fn bytes(&self, more: &[String]) -> Vec<u8> {
        let json = |value: &dyn erased::Json| value.json();
        let mut out = String::from("{\"index\":");
        out.push_str(&json(&self.index));
        out.push_str(",\"order\":");
        out.push_str(&json(&self.order));
        if !self.adopted.is_empty() {
            let adopted = self.adopted.iter();
            let adopted: Vec<Value> = adopted
                .map(|(id, file)| json!({ "id": id, "file": file }))
                .collect();
            let _ = write!(out, ",\"adopted\":{}", Value::from(adopted));
        }
        if let Some(read) = self.adopted_settings {
            let _ = write!(out, ",\"adoptedMeta\":{read}");
        }
        out.push_str(",\"changes\":[");
        let own = self.changes.iter().map(|(id, unsaved, head)| {
            let mut head = head.clone();
            head.insert("messages".into(), Value::Array(Vec::new()));
            let part = match unsaved {
                Unsaved::Head => "head",
                Unsaved::New => "whole",
            };
            json!({ "id": id, part: head }).to_string()
        });
        for (at, change) in own.chain(more.iter().cloned()).enumerate() {
            if at > 0 {
                out.push(',');
            }
            out.push_str(&change);
        }
        out.push_str("]}");
        out.into_bytes()
    }
}

/// `serde_json::to_string` of what cannot fail to be written.
mod erased {
    pub trait Json {
        fn json(&self) -> String;
    }

    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> String {
            serde_json::to_string(self).unwrap_or_else(|_| "null".into())
        }
    }
}

impl Workspace {
    /// Takes what the next save sends, which counts as sent unless it fails (`unsent`).
    fn sending(&mut self) -> Sending {
        let changes = std::mem::take(&mut self.changes);
        let chats = changes.chats.into_iter().filter_map(|(id, unsaved)| {
            let head = (*self.rows.get(&id)?.raw).clone();
            Some((id, unsaved, head))
        });
        Sending {
            client: self.client.clone(),
            index: self.index.raw().clone(),
            order: self.rows.ids(),
            changed: changes.index,
            changes: chats.collect(),
            adopted: std::mem::take(&mut self.adopted),
            adopted_settings: std::mem::take(&mut self.adopted_settings),
        }
    }

    /// What `sending` carried waits for the next save, but for what a later change of it replaces.
    /// One is made in a while where nothing else asks for one before.
    fn unsent(&mut self, sending: Sending, cx: &mut Context<Self>) {
        for (id, unsaved, _) in sending.changes {
            if self.rows.holds(&id) {
                let waits = self.changes.chats.entry(id).or_insert(unsaved);
                if unsaved == Unsaved::New {
                    *waits = Unsaved::New;
                }
            }
        }
        self.changes.index |= sending.changed;
        for (id, file) in sending.adopted {
            self.adopted.entry(id).or_insert(file);
        }
        self.adopted_settings = self.adopted_settings.or(sending.adopted_settings);
        if std::mem::replace(&mut self.tries, true) {
            return;
        }
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(TRIES_AGAIN).await;
            let _ = workspace.update(cx, |workspace, _| {
                workspace.tries = false;
                if !workspace.changes.is_empty() {
                    workspace.save_soon();
                }
            });
        })
        .detach();
    }
}

/// Sends what changed since the last save. None once the window has gone.
async fn save(workspace: &WeakEntity<Workspace>, cx: &mut AsyncApp) -> Option<()> {
    let sending = workspace
        .update(cx, |workspace, _| {
            workspace.saves = false;
            let tells = std::mem::take(&mut workspace.tells_taken);
            let sends = !workspace.changes.is_empty() || tells;
            sends.then(|| workspace.sending())
        })
        .ok()?;
    let Some(sending) = sending else {
        return Some(());
    };
    let waited = workspace.clone();
    let unanswered = cx.spawn(async move |cx| {
        cx.background_executor().timer(UNANSWERED).await;
        let _ = waited.update(cx, |workspace, cx| {
            let says = || "Changes are not being saved.".into();
            workspace.trouble.get_or_insert_with(says);
            cx.notify();
        });
    });
    let (sending, sent) = ask(sending, Vec::new(), cx).await;
    drop(unanswered);
    workspace
        .update(cx, |workspace, cx| {
            let before = workspace.trouble.clone();
            match sent {
                Ok(()) => workspace.trouble = None,
                Err(error) if error.starts_with(SEND_WHOLE) => {
                    // A chat it changed was deleted elsewhere: that stands, and the rest goes again.
                    let gone: Vec<SharedString> = error[SEND_WHOLE.len()..]
                        .split_whitespace()
                        .map(|id| id.to_owned().into())
                        .collect();
                    workspace.unsent(sending, cx);
                    for id in gone {
                        workspace.changes.chats.remove(&id);
                        workspace.waiting.chats.insert(id);
                    }
                    workspace.save_soon();
                }
                Err(error) => {
                    workspace.unsent(sending, cx);
                    workspace.trouble = Some(format!("Changes could not be saved: {error}").into());
                }
            }
            workspace.take_soon();
            // The lists show what changed since it was asked for.
            if workspace.trouble != before {
                cx.notify();
            }
        })
        .ok()
}

/// Asks the app for these changes, written off the window's thread.
async fn ask(
    sending: Sending,
    more: Vec<String>,
    cx: &mut AsyncApp,
) -> (Sending, Result<(), String>) {
    let (sending, bytes) = cx
        .background_spawn(async move {
            let bytes = sending.bytes(&more);
            (sending, bytes)
        })
        .await;
    let answer = sending
        .client
        .send::<serde::de::IgnoredAny>("change_workspace", bytes);
    let answer = answer.await.map(|_| ());
    (sending, answer)
}

/// Takes what the app saved. None once the window has gone.
async fn take(workspace: &WeakEntity<Workspace>, cx: &mut AsyncApp) -> Option<()> {
    let asked = workspace
        .update(cx, |workspace, _| {
            workspace.takes = false;
            let waiting = std::mem::take(&mut workspace.waiting);
            // One changed here waits for its change to be sent, which the app merges.
            let (later, now): (BTreeSet<_>, BTreeSet<_>) = waiting
                .chats
                .into_iter()
                .partition(|id| workspace.changes.chats.contains_key(id));
            workspace.waiting.chats = later;
            let settings = waiting.settings && !workspace.changes.index;
            workspace.waiting.settings = waiting.settings && !settings;
            let (whole, light): (Vec<_>, Vec<_>) =
                now.into_iter().partition(|id| workspace.held(id).is_some());
            let light: Vec<_> = light.into_iter().chain(waiting.gone).collect();
            let client = workspace.client.clone();
            let any = !whole.is_empty() || !light.is_empty() || settings;
            let had = whole.iter().chain(&light);
            let had = had.filter_map(|id| Some((id.clone(), workspace.rows.get(id)?.clone())));
            let had: HashMap<_, _> = had.collect();
            any.then_some((client, whole, light, settings, had))
        })
        .ok()?;
    let Some((client, whole, light, settings, had)) = asked else {
        return Some(());
    };
    let arguments = json!({ "whole": whole, "light": light, "meta": settings });
    let taken = client.call::<Adopted>("adopt_chats", arguments).await;
    let read = whole.clone();
    let taken = cx
        .background_spawn(async move { taken.map(|taken| Taken::read(taken, &read, had)) })
        .await;
    workspace
        .update(cx, |workspace, cx| match taken {
            Ok(taken) => workspace.take(taken, cx),
            Err(error) => {
                // One that was deleted since someone asked for it is taken as the lists have it, unlike one they
                // ask for since, which is read next.
                let waiting = &workspace.waiting.chats;
                let gone = light.iter().filter(|id| !waiting.contains(*id));
                let unread: Vec<SharedString> = whole.iter().chain(gone).cloned().collect();
                for id in &unread {
                    // Whoever shows it says why it cannot be read.
                    if let Some(chat) = workspace.held(id) {
                        chat.update(cx, |chat, cx| {
                            if chat.reading == Reading::Reading {
                                chat.reading = Reading::Failed(error.clone().into());
                                cx.notify();
                            }
                        });
                    }
                }
                // Taken with what is told next.
                workspace.waiting.chats.extend(whole);
                workspace.waiting.chats.extend(light);
                workspace.waiting.settings |= settings;
            }
        })
        .ok()
}

/// The change between a chat as it was saved and as it was edited, or none where nothing did.
fn difference(before: &Value, after: &Value) -> Option<String> {
    let messages = |chat: &Value| chat["messages"].as_array().cloned().unwrap_or_default();
    let head = |chat: &Value| {
        let mut head = chat.as_object().cloned().unwrap_or_default();
        head.insert("messages".into(), Value::Array(Vec::new()));
        head
    };
    let (was, is) = (messages(before), messages(after));
    let by_id: HashMap<&str, &Value> = was
        .iter()
        .filter_map(|message| Some((message["id"].as_str()?, message)))
        .collect();
    let id = |message: &Value| message["id"].as_str().unwrap_or("").to_owned();
    let put: Vec<&Value> = is
        .iter()
        .filter(|message| by_id.get(id(message).as_str()) != Some(message))
        .collect();
    let order: Vec<String> = is.iter().map(id).collect();
    let moved = order != was.iter().map(id).collect::<Vec<_>>();
    let mut change = Map::new();
    change.insert("id".into(), after["id"].clone());
    if head(before) != head(after) {
        change.insert("head".into(), Value::Object(head(after)));
    }
    if moved {
        change.insert("messages".into(), json!(order));
    }
    if !put.is_empty() {
        change.insert("put".into(), json!(put));
    }
    (change.len() > 1).then(|| Value::Object(change).to_string())
}

/// Saves the settings with a change made, and shows them so once they are.
async fn keep(
    workspace: &WeakEntity<Workspace>,
    change: Change,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let gone = || "The window has closed.".to_owned();
    // What changed until now goes first, so that what fails is this change.
    save(workspace, cx).await.ok_or_else(gone)?;
    let sending = workspace
        .update(cx, |workspace, _| {
            let mut sending = workspace.sending();
            change(&mut sending.index);
            sending
        })
        .map_err(|_| gone())?;
    let (sending, sent) = ask(sending, Vec::new(), cx).await;
    let _ = workspace.update(cx, |workspace, cx| {
        if sent.is_err() {
            workspace.unsent(sending, cx);
        } else if workspace.index.change(change) {
            cx.emit(Told::Settings);
        }
        cx.notify();
    });
    sent
}

/// Deletes chats, and changes the settings with that, and lets go of them once it is saved.
async fn delete_saved(
    workspace: &WeakEntity<Workspace>,
    ids: Vec<SharedString>,
    change: Change,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let gone = || "The window has closed.".to_owned();
    // What changed until now goes first, so that what fails is this deletion.
    save(workspace, cx).await.ok_or_else(gone)?;
    let (sending, own) = workspace
        .update(cx, |workspace, _| {
            let mut sending = workspace.sending();
            sending.order.retain(|id| !ids.contains(id));
            change(&mut sending.index);
            // What still waits to be saved of the chats themselves goes with them.
            let changes = std::mem::take(&mut sending.changes).into_iter();
            let (own, others): (Vec<_>, _) = changes.partition(|(id, ..)| ids.contains(id));
            sending.changes = others;
            (sending, own)
        })
        .map_err(|_| gone())?;
    let (mut sending, sent) = ask(sending, Vec::new(), cx).await;
    let _ = workspace.update(cx, |workspace, cx| {
        if sent.is_err() {
            sending.changes.extend(own);
            workspace.unsent(sending, cx);
        } else {
            workspace.let_go(&ids, cx);
            if workspace.index.change(change) {
                cx.emit(Told::Settings);
            }
        }
        cx.notify();
    });
    sent
}

/// Changes a chat as it is saved, and takes it again.
async fn edit_saved(
    workspace: &WeakEntity<Workspace>,
    id: SharedString,
    edit: Edit,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let gone = || "The window has closed.".to_owned();
    // What changed until now goes first, so that the edit builds on it.
    save(workspace, cx).await.ok_or_else(gone)?;
    let client = workspace
        .update(cx, |workspace, _| workspace.client.clone())
        .map_err(|_| gone())?;
    let arguments = json!({ "ids": [&id] });
    let saved = client
        .call::<Vec<Option<Box<RawValue>>>>("read_saved_chats", arguments)
        .await?;
    let saved = saved.into_iter().next().flatten();
    let saved = saved.ok_or("This chat is not saved on this computer.")?;
    let change = cx
        .background_spawn(async move {
            let before: Value =
                serde_json::from_str(saved.get()).map_err(|_| "This chat could not be read.")?;
            let mut after = before.clone();
            edit(&mut after)?;
            Ok::<_, String>(difference(&before, &after))
        })
        .await?;
    let Some(change) = change else {
        return Ok(());
    };
    let sending = workspace
        .update(cx, |workspace, _| workspace.sending())
        .map_err(|_| gone())?;
    let (sending, sent) = ask(sending, vec![change], cx).await;
    let _ = workspace.update(cx, |workspace, cx| {
        if sent.is_err() {
            workspace.unsent(sending, cx);
        }
        workspace.waiting.chats.insert(id);
        cx.notify();
    });
    take(workspace, cx).await.ok_or_else(gone)?;
    sent
}

/// Adds chats with everything in them and changes the settings. The lists hold the chats as soon as they
/// are saved: the order of the next save would leave them out otherwise, and so delete them.
async fn add_saved(
    workspace: &WeakEntity<Workspace>,
    chats: Vec<Value>,
    change: Change,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let gone = || "The window has closed.".to_owned();
    // What changed until now goes first, so that what fails is this.
    save(workspace, cx).await.ok_or_else(gone)?;
    let added = cx.background_spawn(async move {
        let read = |chat: Value| {
            let whole = chat.to_string();
            let row = super::read::json::<Saved>(&whole).map(Row::read)?;
            Some((row, format!("{{\"id\":{},\"whole\":{whole}}}", chat["id"])))
        };
        let added = chats.into_iter().map(read);
        added.collect::<Option<(Vec<Row>, Vec<String>)>>()
    });
    let (rows, added) = added.await.ok_or("This chat could not be read.")?;
    let ids: Vec<SharedString> = rows.iter().map(|row| row.id.clone()).collect();
    let sending = workspace
        .update(cx, |workspace, _| {
            let mut sending = workspace.sending();
            sending.order.splice(0..0, ids.iter().cloned());
            change(&mut sending.index);
            sending
        })
        .map_err(|_| gone())?;
    let (sending, sent) = ask(sending, added, cx).await;
    let _ = workspace.update(cx, |workspace, cx| {
        if sent.is_err() {
            workspace.unsent(sending, cx);
        } else {
            workspace.rows.add(rows);
            if workspace.index.change(change) {
                cx.emit(Told::Settings);
            }
            cx.emit(Told::Taken(ids));
        }
        cx.notify();
    });
    sent
}

#[cfg(test)]
mod saves;

#[cfg(test)]
mod tests {
    use super::*;
    use agent_studio_core::{App as Core, manage_states};
    use gpui_kit::TestAppContext;
    use std::{path::Path, time::Duration};

    /// A window over a real app of its own, with no windows and no CLIs.
    fn core(folder: &Path) -> Core {
        let core = Core::headless(folder);
        manage_states(&core);
        core
    }

    fn opened(core: &Core, cx: &mut TestAppContext) -> Entity<Workspace> {
        let workspace = cx.update(|cx| {
            let client = Client::connect(core, cx);
            let workspace = Workspace::new(&client, cx);
            workspace.update(cx, |workspace, cx| workspace.open(cx));
            workspace
        });
        until(cx, |cx| {
            workspace.read_with(cx, |w, _| {
                assert!(!matches!(w.phase, Phase::Failed(_)), "{:?}", w.phase);
                w.is_ready()
            })
        });
        workspace
    }

    /// Lets the app's own threads answer, which the test's clock does not move, for as long as a full computer takes.
    #[track_caller]
    fn until(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
        for _ in 0..3000 {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("it never came to that");
    }

    fn settled(workspace: &Entity<Workspace>, cx: &mut TestAppContext) {
        until(cx, |cx| {
            workspace.read_with(cx, |w, _| {
                w.changes.is_empty() && !w.saves && !w.takes && w.waiting.is_empty()
            })
        });
    }

    fn head(id: &str, title: &str) -> Map<String, Value> {
        let head = json!({
            "id": id, "title": title,
            "createdAt": "2026-12-22T10:00:00.000Z", "updatedAt": "2026-12-22T10:00:00.000Z",
            "settings": { "provider": "claude", "model": "opus", "reasoning": "", "instructions": "" },
        });
        head.as_object().unwrap().clone()
    }

    fn uuid(number: u32) -> String {
        format!("00000000-0000-4000-8000-{number:012}")
    }

    fn title(workspace: &Entity<Workspace>, id: &str, cx: &mut TestAppContext) -> String {
        workspace
            .read_with(cx, |w, _| w.row(id).map(|row| row.title.to_string()))
            .unwrap_or_default()
    }

    /// Two windows over one app: each holds the chats by itself, sees what the other changes, and
    /// has its own changes merged with them.
    #[gpui_kit::test]
    fn changes_reach_the_app_and_the_other_window(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let core = core(folder.path());
        let (one, two) = (opened(&core, cx), opened(&core, cx));
        let (a, b) = (uuid(1), uuid(2));
        one.update(cx, |one, cx| {
            one.add_chat(head(&a, "First"), cx);
            one.add_chat(head(&b, "Second"), cx);
        });
        until(cx, |cx| title(&two, &a, cx) == "First");
        settled(&one, cx);
        let ids: Vec<String> = one.read_with(cx, |one, _| {
            one.rows().map(|row| row.id.to_string()).collect()
        });
        assert_eq!(ids, [b.clone(), a.clone()], "the newest comes first");

        // Both change one chat at once: another field each, and both changes stay.
        one.update(cx, |one, cx| {
            one.change_chat(
                &a,
                |chat| {
                    chat.insert("title".into(), "Renamed".into());
                },
                cx,
            );
        });
        two.update(cx, |two, cx| {
            two.change_settings(
                |raw| {
                    let pin = json!({ "conversationId": a, "at": "2026-12-22T10:00:00.000Z" });
                    super::super::settings::list_of(raw, "pins").push(pin);
                },
                cx,
            );
        });
        until(cx, |cx| {
            title(&two, &a, cx) == "Renamed"
                && one.read_with(cx, |one, _| one.settings().pins.len() == 1)
        });

        // A chat's messages are changed as they are saved.
        let whole = one.update(cx, |one, cx| one.hold(&a, cx).unwrap());
        until(cx, |cx| {
            whole.read_with(cx, |chat, _| chat.reading == Reading::Whole)
        });
        let edited = one.update(cx, |one, _| {
            one.edit_chat(&a, |chat| {
                chat["messages"] = json!([{
                    "id": uuid(9), "role": "user", "status": "complete",
                    "createdAt": "2026-12-22T10:01:00.000Z",
                    "blocks": [{ "type": "markdown", "text": "Hello" }],
                }]);
                Ok(())
            })
        });
        let edited = cx.foreground_executor().spawn(edited);
        until(cx, |cx| {
            whole.read_with(cx, |chat, _| chat.messages.len() == 1)
        });
        assert_eq!(cx.foreground_executor().block_test(edited), Ok(()));
        until(cx, |cx| {
            two.read_with(cx, |two, _| two.row(&a).unwrap().messages == 1)
        });
        let refused = one.update(cx, |one, _| one.edit_chat(&a, |_| Err("No".into())));
        let refused = cx.foreground_executor().spawn(refused);
        assert_eq!(
            cx.foreground_executor().block_test(refused),
            Err("No".into())
        );

        // A chat deleted in one goes in the other, whose change of it is let go.
        settled(&two, cx);
        one.update(cx, |one, cx| one.remove_chats(&[b.clone().into()], cx));
        until(cx, |cx| two.read_with(cx, |two, _| two.row(&b).is_none()));
        settled(&one, cx);
        settled(&two, cx);

        // Another start finds everything as it was left.
        drop((one, two, whole));
        let again = opened(&core, cx);
        assert_eq!(title(&again, &a, cx), "Renamed");
        again.read_with(cx, |again, _| {
            assert_eq!(again.rows().count(), 1);
            assert_eq!(again.row(&a).unwrap().last().unwrap().text(), "Hello");
            assert_eq!(again.settings().pins[0].conversation_id, a);
            assert_eq!(again.trouble, None);
        });
    }

    /// A start moves the chats of the last session to History as the lists hold them, a rewound one
    /// among them, whose rewind can still be taken back.
    #[gpui_kit::test]
    fn a_rewound_chat_changes_with_all_its_rewind_took_out(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let core = core(folder.path());
        let mut chat = Value::Object(head(&uuid(1), "Rewound"));
        chat["messages"] = json!([]);
        chat["rewind"] = json!({ "createdAt": "2026-12-22T10:05:00.000Z", "removed": [
            { "id": uuid(2), "role": "user", "status": "complete",
                "createdAt": "2026-12-22T10:01:00.000Z",
                "blocks": [{ "type": "markdown", "text": "Report it" }] },
            { "id": uuid(3), "role": "assistant", "status": "complete", "runId": uuid(4),
                "createdAt": "2026-12-22T10:01:00.000Z",
                "blocks": [
                    { "type": "reasoning", "id": "r", "text": "Hm", "revision": 1 },
                    { "type": "markdown", "text": "Here it is." },
                ],
                "fileChanges": { "revision": 1, "files": [] },
                "artifacts": [{ "id": "x", "revision": 1, "title": "Report", "language": "html",
                    "source": "<p>Page</p>" }] },
        ] });
        let window = opened(&core, cx);
        let added = window.update(cx, |window, _| window.add_whole(chat.clone()));
        cx.foreground_executor().spawn(added).detach();
        until(cx, |cx| title(&window, &uuid(1), cx) == "Rewound");
        settled(&window, cx);
        drop(window);

        let window = opened(&core, cx);
        window.update(cx, |window, cx| {
            let away =
                |raw: &mut Map<String, Value>| _ = raw.insert("archived".into(), true.into());
            window.change_chat(&uuid(1), away, cx);
        });
        let saved = || {
            let read = agent_studio_core::workspace_file::read_whole;
            let whole = agent_studio_core::with_workspace(&core, read);
            whole.unwrap().unwrap()["conversations"].clone()
        };
        until(cx, |_| saved()[0]["archived"] == true);
        chat["archived"] = true.into();
        assert_eq!(saved(), json!([chat]));
    }

    #[test]
    fn reads_hold_a_few_megabytes_each() {
        let chats = [
            ("a", 5),
            ("b", READ),
            ("c", READ - 1),
            ("d", 1),
            ("e", 2 * READ),
            ("f", 1),
        ];
        let chats = chats.map(|(id, bytes)| (id.to_string(), bytes)).to_vec();
        let reads = reads(chats);
        assert_eq!(
            reads,
            [vec!["a"], vec!["b"], vec!["c", "d"], vec!["e"], vec!["f"]]
        );
        assert!(super::reads(Vec::new()).is_empty());
    }

    #[test]
    fn an_edit_names_what_it_changed() {
        let message = |id: &str, text: &str| json!({ "id": id, "text": text });
        let chat = |title: &str, messages: Vec<Value>| json!({ "id": "c", "title": title, "messages": messages });
        let of = |before: &Value, after: &Value| {
            difference(before, after).map(|text| serde_json::from_str::<Value>(&text).unwrap())
        };
        let before = chat("One", vec![message("a", "1"), message("b", "2")]);
        assert_eq!(of(&before, &before), None);
        let renamed = chat("Two", vec![message("a", "1"), message("b", "2")]);
        assert_eq!(
            of(&before, &renamed),
            Some(json!({ "id": "c", "head": { "id": "c", "title": "Two", "messages": [] } }))
        );
        let shorter = chat("One", vec![message("a", "3")]);
        assert_eq!(
            of(&before, &shorter),
            Some(json!({ "id": "c", "messages": ["a"], "put": [message("a", "3")] }))
        );
    }
}
