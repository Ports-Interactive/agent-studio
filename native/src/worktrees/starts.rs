//! Where new chats start: the repositories of their folders as their computers last
//! read them (src/lib/repositories.svelte.ts), the branch and the worktree chosen for the new chat
//! being written, and what is prepared before its first message goes (`prepareStart` in
//! src/routes/+page.svelte). A chat in a worktree of its own goes at once: it works where that will be,
//! which its computer makes as the chat's first reply begins.
use super::{
    kept,
    removal::Leaving,
    repository::{self, Changes, Held, Repository, Switched, worktree_name},
    switch::SwitchBranch,
};
use crate::{
    client::Host,
    comparisons,
    latest::{Latest, Question, Reads},
    model::{
        HasModel, Location, Place, Scratch, Told, new_id,
        next::ScratchesChanged,
        settings::{LastBranch, Worktree, list_of, object_of},
    },
};
use agent_studio_core::worktrees::chats::{BRANCHES, named};
use futures::{FutureExt, channel::oneshot, future::Shared};
use gpui_kit::{
    App, AppContext as _, AsyncApp, Context, Entity, Global, SharedString, Task, WeakEntity,
};
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Where a chat starts once it is prepared: what its first message is then sent with.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    /// The id the chat has to have, which its worktree is known by: none where any will do.
    pub id: Option<SharedString>,
    /// The folder the chat works in: its worktree's own copy of the one chosen.
    pub location: Location,
    pub worktree: Option<Worktree>,
}

impl Prepared {
    /// In the folder chosen, as it is.
    fn in_place(location: Location) -> Self {
        Self {
            id: None,
            location,
            worktree: None,
        }
    }
}

type Outcome = Result<Option<Prepared>, String>;

type Reading = Shared<Task<Option<Arc<Repository>>>>;

/// A new chat whose start is being prepared.
struct Starting {
    /// The id its chat will have, which tells this start from a later one of the same new chat.
    id: SharedString,
    status: SharedString,
    /// It makes a worktree, which the user can call off.
    apart: bool,
    done: oneshot::Sender<Outcome>,
}

/// What is being prepared, as the composer shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Preparing {
    pub status: SharedString,
    /// The user can turn back (`give_up`).
    pub can_stop: bool,
}

/// What `prepare` set off.
struct Begun {
    /// The new chat being written.
    scratch: SharedString,
    id: SharedString,
    folder: Location,
    apart: bool,
    /// The branch chosen for it, and the one last chosen in its folder when it began there.
    chosen: Option<SharedString>,
    last: Option<LastBranch>,
    name: String,
}

impl Begun {
    /// Its start in a worktree of its own, where what is known of its repository says where that goes.
    fn in_its_own(&self, known: &Repository) -> Option<Prepared> {
        let goes = known.apart.as_ref()?;
        let called = named(&self.name, &self.id).ok()?;
        let (chosen, last) = (self.chosen.as_ref(), self.last.as_ref());
        let asked = repository::asked(Some(known), true, chosen, last);
        let path = format!("{}{called}{}", goes.before, goes.after);
        Some(Prepared {
            id: Some(self.id.clone()),
            location: Location {
                path: path.into(),
                ..self.folder.clone()
            },
            worktree: Some(Worktree {
                id: Some(self.id.clone()),
                folder: self.folder.path.clone(),
                branch: format!("{BRANCHES}{called}").into(),
                base: known.starting(asked.as_deref()).cloned(),
            }),
        })
    }
}

/// A free worktree its user begins a new chat in, which waits for that (the core's worktrees/slots.rs).
struct Within {
    slot: SharedString,
    /// The id the chat will have, by which the worktree is known to be its.
    chat: SharedString,
    /// The folder it is a worktree of, by its key.
    folder: String,
}

pub(super) struct Starts {
    /// By folder: what one sees of it, and what it is on now, by which alone a chat starts there.
    known: HashMap<String, Latest<Arc<Repository>>>,
    /// Those under way, for whoever waits for one.
    readings: HashMap<String, Reading>,
    /// The folder of the new chat shown, whose repository was read as it came to show.
    shown: Option<String>,
    starting: HashMap<SharedString, Starting>,
    /// By the new chat that is being written.
    within: HashMap<SharedString, Within>,
    pub leaving: Leaving,
}

struct Own(Entity<Starts>);

impl Global for Own {}

/// Has the free worktree `slot` wait for the chat `chat` to begin in it, or no longer.
pub(super) fn waits(
    slot: &SharedString,
    chat: &SharedString,
    begins: bool,
    cx: &App,
) -> impl Future<Output = Result<Value, String>> + use<> {
    let request = json!({ "op": "next", "slot": slot, "chat": chat, "begins": begins });
    let client = &cx.model().client;
    client.call("manage_worktrees", json!({ "request": request }))
}

impl Within {
    /// Its new chat is written no more: it was sent, and takes the worktree with its first reply, or it was discarded
    /// or went without one or to another folder, and nobody waits for that any longer.
    fn is_left(&self, cx: &App) {
        let workspace = cx.model().workspace.read(cx);
        let row = workspace.row(&self.chat);
        let takes = row.and_then(|row| row.worktree.as_ref()?.id.as_ref());
        if takes != Some(&self.chat) {
            let told = waits(&self.slot, &self.chat, false, cx);
            cx.background_spawn(async move { drop(told.await) })
                .detach();
        }
    }
}

impl Starts {
    /// The window's own.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(own) = cx.try_global::<Own>() {
            return own.0.clone();
        }
        let own = cx.new(Self::new);
        cx.set_global(Own(own.clone()));
        // A folder is read as a new chat shows it, the first one included.
        own.update(cx, |starts, cx| starts.follow(cx));
        own
    }

    fn known(cx: &App) -> Option<&Self> {
        Some(cx.try_global::<Own>()?.0.read(cx))
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let model = cx.model().clone();
        cx.observe(&model.next, |starts, _, cx| starts.follow(cx))
            .detach();
        cx.observe(&model.nav, |starts, _, cx| starts.follow(cx))
            .detach();
        // Another computer says that it answers about its repositories.
        cx.observe(&model.accounts, |starts, _, cx| starts.follow(cx))
            .detach();
        cx.observe(&model.workspace, |starts, _, cx| {
            starts.leaving.follow(cx);
            starts.follow(cx);
        })
        .detach();
        cx.subscribe(&model.workspace, |starts, _, told, cx| {
            if let Told::Removed(chats) = told {
                starts.leaving.removed(chats, cx);
            }
        })
        .detach();
        // One discarded while it was prepared starts nothing.
        cx.subscribe(&model.next, |starts, next, _: &ScratchesChanged, cx| {
            let scratches = next.read(cx).scratches();
            let there: HashSet<_> = scratches.iter().map(|scratch| scratch.id.clone()).collect();
            starts.starting.retain(|scratch, _| there.contains(scratch));
            starts.lets_go(cx);
        })
        .detach();
        let mut leaving = Leaving::default();
        leaving.follow(cx);
        Self {
            known: HashMap::new(),
            readings: HashMap::new(),
            shown: None,
            starting: HashMap::new(),
            within: HashMap::new(),
            leaving,
        }
    }

    /// The new chat the window shows is to have the free worktree `slot` of the folder `folder`, which waits for the chat
    /// `chat`.
    pub fn begins_in((slot, folder): (SharedString, String), chat: SharedString, cx: &mut App) {
        let scratch = cx.model().next.read(cx).scratch();
        let Some(scratch) = scratch.map(|scratch| scratch.id.clone()) else {
            return;
        };
        let starts = Self::of(cx);
        let within = Within { slot, chat, folder };
        starts.update(cx, |starts, _| {
            starts.within.insert(scratch, within);
        });
        Self::choose_worktree(true, cx);
    }

    /// Lets go of the free worktrees whose new chats are written no more, or are to begin in another folder by now.
    fn lets_go(&mut self, cx: &mut Context<Self>) {
        if self.within.is_empty() {
            return;
        }
        let scratches = cx.model().next.read(cx).scratches();
        let is_there = |id: &SharedString, own: &Within| {
            let mut all = scratches.iter().filter(|scratch| scratch.id == *id);
            all.any(|scratch| {
                let folder = scratch.location.as_ref();
                folder.is_some_and(|folder| folder.key() == own.folder)
            })
        };
        let left = self.within.extract_if(|id, own| !is_there(id, own));
        for own in left.map(|(_, own)| own).collect::<Vec<_>>() {
            own.is_left(cx);
        }
    }

    /// The new chat the window shows, unless a workflow or a comparison starts from it.
    fn scratch(cx: &App) -> Option<&Scratch> {
        let model = cx.model();
        if *model.nav.read(cx).place() != Place::NewChat || comparisons::comparing(cx) {
            return None;
        }
        let scratch = model.next.read(cx).scratch()?;
        scratch.flow.is_none().then_some(scratch)
    }

    /// The folder it is to start in, where a computer that answers about its repository has it
    /// (`startFolder`).
    pub fn folder(cx: &App) -> Option<Location> {
        let location = Self::scratch(cx)?.location.clone()?;
        let answers = location.has_folder() && answers_about(&location.environment_id, cx);
        answers.then_some(location)
    }

    /// Reads the repository of the folder shown as another one comes to show.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let folder = Self::folder(cx);
        let key = folder.as_ref().map(Location::key);
        if key == self.shown {
            return;
        }
        self.shown = key;
        if let Some(folder) = folder {
            // As it was read last, before this start of the app too.
            let known = self.known.entry(folder.key());
            known.or_insert_with_key(|key| Latest::known(kept::last(key, cx)));
            drop(self.read(&folder, cx));
        }
        cx.notify();
    }

    /// Whether the folder of the new chat is read for the first time.
    pub fn awaits(&self, cx: &App) -> bool {
        let known = Self::folder(cx).and_then(|folder| self.known.get(&folder.key()));
        known.is_some_and(Latest::is_awaited)
    }

    /// Reads the repository of the folder shown again: its branches are being listed, or the user
    /// came back to the window.
    pub fn read_shown(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = Self::folder(cx) {
            drop(self.read(&folder, cx));
        }
    }

    /// Forgets where worktrees go, which was read with each repository, or is being read just now. All else
    /// that was read stays until it is read again.
    pub fn forget_places(&mut self, cx: &mut Context<Self>) {
        for known in self.known.values_mut() {
            known.is_old();
            if let Some(repository) = known.shown_mut() {
                Arc::make_mut(repository).apart = None;
            }
        }
        self.readings.clear();
        self.shown = None;
        self.follow(cx);
    }

    /// The folder was put on another branch: what is being read of it may be how it was before.
    pub fn changed(&mut self, folder: &Location) {
        let key = folder.key();
        self.readings.remove(&key);
        if let Some(known) = self.known.get_mut(&key) {
            known.is_old();
        }
    }

    /// Reads a folder's repository, unless that is under way: none where it cannot be read, or something changed it
    /// meanwhile, for which whoever waits asks again.
    fn read(&mut self, folder: &Location, cx: &mut Context<Self>) -> Reading {
        let key = folder.key();
        if let Some(reading) = self.readings.get(&key) {
            return reading.clone();
        }
        let asked = repository::read(&folder.environment_id, &folder.path, cx);
        let known = self.known.entry(key.clone()).or_default();
        let before = known.seen();
        let question = known.asks(());
        if known.seen() != before {
            cx.notify();
        }
        let of = folder.clone();
        let reading = cx.spawn(async move |starts, cx| {
            let read = asked.await.ok();
            let taken = starts.update(cx, |starts, cx| starts.take(&of, question, read, cx));
            taken.ok().flatten()
        });
        let reading = reading.shared();
        self.readings.insert(key, reading.clone());
        reading
    }

    /// Takes what was `read` of `folder`, and answers what that is now.
    fn take(
        &mut self,
        folder: &Location,
        question: Question,
        read: Option<Repository>,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Repository>> {
        let key = folder.key();
        let known = self.known.get_mut(&key)?;
        let (before, read) = (known.seen(), read.map(Arc::new));
        if !known.answers(question, read.clone()) {
            return None;
        }
        if known.seen() != before {
            cx.notify();
        }
        self.readings.remove(&key);
        if let Some(read) = &read {
            kept::keep(folder, read, cx);
        }
        read
    }

    /// The repository the new chat shown starts in as it was read last, once it is known to be one.
    pub fn repository(&self, cx: &App) -> Option<(Location, Arc<Repository>)> {
        let folder = Self::folder(cx)?;
        let known = self.known.get(&folder.key())?.shown()?;
        known.repository.then(|| (folder, known.clone()))
    }

    /// How far the last reading of it is.
    fn reads(&self, folder: &Location) -> Reads {
        let known = self.known.get(&folder.key());
        known.map_or(Reads::Failed, Latest::reads)
    }

    /// Whether its branches are all there are.
    pub fn lists(&self, folder: &Location) -> Reads {
        let known = self.known.get(&folder.key());
        known.map_or(Reads::Failed, Latest::lists)
    }

    /// Whether the new chat shown gets a worktree: as chosen for it, else as last chosen in its
    /// folder (`startApart`).
    pub fn apart(folder: &Location, cx: &App) -> bool {
        let chosen = Self::scratch(cx).and_then(|scratch| scratch.worktree);
        chosen.unwrap_or_else(|| {
            let preferences = &cx.model().workspace.read(cx).settings().preferences;
            let folders = preferences.worktree_folders.iter().flatten();
            let key = folder.key();
            folders.into_iter().any(|known| *known == *key)
        })
    }

    /// The branch the new chat shown asks for in `folder`, which it is to start in: the one chosen for
    /// it, else the one last chosen there (`startBranch`).
    pub fn branch(&self, folder: &Location, cx: &App) -> Option<SharedString> {
        let scratch = Self::scratch(cx)?;
        let known = self.known.get(&folder.key()).and_then(Latest::shown);
        repository::asked(
            known.map(|known| &**known),
            Self::apart(folder, cx),
            scratch.branch.as_ref(),
            scratch.last_branch.as_ref(),
        )
    }

    fn change(change: impl FnOnce(&mut Scratch), cx: &mut App) {
        let Some(id) = Self::scratch(cx).map(|scratch| scratch.id.clone()) else {
            return;
        };
        let next = cx.model().next.clone();
        next.update(cx, |next, cx| next.change_scratch(&id, change, cx));
    }

    /// Chooses the branch the new chat starts from, which the next ones in its folder then start from.
    pub fn choose_branch(branch: SharedString, cx: &mut App) {
        let starts = Self::of(cx);
        if let Some((folder, _)) = starts.read(cx).repository(cx) {
            starts.update(cx, |starts, cx| {
                starts.keep_last(folder, branch.clone(), cx)
            });
        }
        Self::change(|scratch| scratch.branch = Some(branch), cx);
    }

    /// The same of one that was made in `folder`, which is on it already.
    pub fn choose_made(folder: &Location, branch: SharedString, cx: &mut App) {
        let last = LastBranch {
            branch: branch.clone(),
            on: None,
        };
        keep_last(folder, last, cx);
        Self::change(|scratch| scratch.branch = Some(branch), cx);
    }

    /// Keeps `branch` as the one last chosen in `folder`, with what that is on now.
    fn keep_last(&mut self, folder: Location, branch: SharedString, cx: &mut Context<Self>) {
        let keeps = move |folder: &Location, now: Option<&Repository>, cx: &mut App| {
            let last = LastBranch {
                branch: branch.clone(),
                on: None,
            };
            keep_last(folder, now.map_or(last, |now| now.as_last(branch)), cx);
            if let Some(now) = now {
                // The next start shows it before the folder is read again.
                kept::keep(folder, now, cx);
            }
        };
        let now = self.known.get(&folder.key()).and_then(Latest::now);
        if let Some(now) = now.cloned() {
            return keeps(&folder, Some(&now), cx);
        }
        let reading = self.read(&folder, cx);
        cx.spawn(async move |_, cx| {
            let now = reading.await;
            cx.update(|cx| keeps(&folder, now.as_deref(), cx));
        })
        .detach();
    }

    /// Chooses whether the new chat gets a worktree, which the next one in its folder then follows.
    pub fn choose_worktree(apart: bool, cx: &mut App) {
        let Some(folder) = Self::folder(cx) else {
            return;
        };
        Self::change(|scratch| scratch.worktree = Some(apart), cx);
        let workspace = cx.model().workspace.clone();
        let key = folder.key();
        workspace.update(cx, |workspace, cx| {
            workspace.change_settings(
                |raw| {
                    let folders = list_of(object_of(raw, "preferences"), "worktreeFolders");
                    folders.retain(|known| *known != *key);
                    if apart {
                        folders.push(Value::from(key));
                    }
                },
                cx,
            )
        });
    }

    /// What is being prepared for the new chat the window shows.
    pub fn preparing(cx: &App) -> Option<Preparing> {
        let starts = Self::known(cx)?;
        let model = cx.model();
        if model.nav.read(cx).of_chat().is_some() {
            return None;
        }
        let scratch = model.next.read(cx).scratch()?;
        let starting = starts.starting.get(&scratch.id)?;
        Some(Preparing {
            status: starting.status.clone(),
            can_stop: starting.apart,
        })
    }

    /// Turns back from the start of the new chat shown.
    pub fn give_up(&mut self, cx: &mut Context<Self>) {
        let scratch = cx.model().next.read(cx).scratch();
        let scratch = scratch.map(|scratch| scratch.id.clone());
        let starting = scratch.and_then(|scratch| self.starting.remove(&scratch));
        if let Some(starting) = starting {
            let _ = starting.done.send(Ok(None));
            cx.notify();
        }
    }

    /// Whether the start `begun` still stands: neither given up nor its new chat discarded.
    fn wants(&self, begun: &Begun) -> bool {
        let starting = self.starting.get(&begun.scratch);
        starting.is_some_and(|starting| starting.id == begun.id)
    }

    pub fn prepare(&mut self, text: &str, cx: &mut Context<Self>) -> Task<Outcome> {
        let model = cx.model().clone();
        let next = model.next.read(cx);
        let location = match (next.location(cx), next.chat(cx)) {
            (Some(location), _) => location,
            // One saved before chats had places.
            (None, Some(_)) => Location::default(),
            (None, None) => {
                return Task::ready(Err("This computer has nowhere to run a chat.".into()));
            }
        };
        let folder = Self::folder(cx);
        let Some((folder, scratch)) = folder.zip(Self::scratch(cx).cloned()) else {
            return Task::ready(Ok(Some(Prepared::in_place(location))));
        };
        let apart = Self::apart(&folder, cx);
        let asked = self.branch(&folder, cx);
        let is_now = self.reads(&folder) == Reads::Done;
        // Whether the branch last chosen still holds here, only what the folder is on now says.
        let holds_none = is_now || scratch.last_branch.is_none();
        if !apart && asked.is_none() && holds_none {
            return Task::ready(Ok(Some(Prepared::in_place(location))));
        }
        let begun = Begun {
            scratch: scratch.id.clone(),
            id: match self.within.get(&scratch.id) {
                Some(own) => own.chat.clone(),
                None => new_id(),
            },
            folder,
            apart,
            chosen: scratch.branch,
            last: scratch.last_branch,
            name: worktree_name(text),
        };
        // A worktree is made from the branch that shows, wherever the folder is put meanwhile.
        let known = self.known.get(&begun.folder.key()).and_then(Latest::read);
        let known = known.filter(|_| apart);
        if let Some(prepared) = known.and_then(|known| begun.in_its_own(known)) {
            return Task::ready(Ok(Some(prepared)));
        }
        let status: SharedString = match (&asked, apart) {
            (_, true) => "Making the worktree…".into(),
            (Some(branch), false) => format!("Switching to {branch}…").into(),
            (None, false) => "Reading the folder…".into(),
        };
        let (done, outcome) = oneshot::channel();
        let starting = Starting {
            id: begun.id.clone(),
            status,
            apart,
            done,
        };
        self.starting.insert(scratch.id, starting);
        cx.notify();
        cx.spawn(async move |starts, cx| {
            let outcome = start(&starts, &begun, cx).await;
            let _ = starts.update(cx, |starts, cx| {
                if starts.wants(&begun)
                    && let Some(starting) = starts.starting.remove(&begun.scratch)
                {
                    let _ = starting.done.send(outcome);
                    cx.notify();
                }
            });
        })
        .detach();
        // One given up answers at once, whatever is still under way for it.
        cx.background_spawn(async move { outcome.await.unwrap_or(Ok(None)) })
    }
}

/// Whether the computer that has `environment` answers about the repositories there: this one does,
/// and others say so.
pub(super) fn answers_about(environment: &str, cx: &App) -> bool {
    let model = cx.model();
    match model.workspace.read(cx).host_of_environment(environment) {
        Host::Here => true,
        Host::Other(host) => {
            let mut others = model.accounts.read(cx).presence().iter();
            others.any(|other| other.environment_id == host && other.repositories)
        }
    }
}

/// Keeps `last` as the branch last chosen for a new chat in `folder`.
fn keep_last(folder: &Location, last: LastBranch, cx: &mut App) {
    let workspace = cx.model().workspace.clone();
    let key = folder.key();
    let keep = |raw: &mut Map<String, Value>| {
        let folders = object_of(object_of(raw, "preferences"), "branchByFolder");
        folders.insert(key, json!(last));
    };
    workspace.update(cx, |workspace, cx| workspace.change_settings(keep, cx));
}

/// A chat put `folder` on the branch chosen for it. From here on the folder's own branch says where the
/// chats without a worktree start, wherever it goes next (`leaveLastBranch`).
pub(super) fn leave_last(folder: &Location, cx: &mut App) {
    let preferences = &cx.model().workspace.read(cx).settings().preferences;
    let last = preferences.last_branch(folder);
    if let Some(last) = last.filter(|last| last.on.is_some()) {
        keep_last(folder, LastBranch { on: None, ..last }, cx);
    }
}

/// Makes the worktree of a new chat, or puts its folder on the branch chosen. None once it was given
/// up, here or in what it asked.
async fn start(starts: &WeakEntity<Starts>, begun: &Begun, cx: &mut AsyncApp) -> Outcome {
    let gone = |_| "The window has closed.".to_owned();
    let (folder, key) = (&begun.folder, begun.folder.key());
    let of = |cx: &mut AsyncApp, of: fn(&Latest<_>) -> Option<&Arc<Repository>>| {
        starts
            .update(cx, |starts, _| {
                let known = starts.known.get(&key).and_then(of);
                known.filter(|_| begun.apart).cloned()
            })
            .map_err(gone)
    };
    let known = of(cx, Latest::read)?;
    // The folder may have been put on another branch since it was read.
    let repository = match known {
        Some(known) => Some(known),
        None => {
            let reading = starts.update(cx, |starts, cx| starts.read(folder, cx));
            reading.map_err(gone)?.await
        }
    };
    let wanted = |cx: &mut AsyncApp| {
        let wanted = starts.update(cx, |starts, _| starts.wants(begun));
        wanted.unwrap_or(false)
    };
    let in_place = || Ok(Some(Prepared::in_place(folder.clone())));
    let repository = match repository {
        Some(repository) => repository,
        // A worktree is made by its computer, which says why where it cannot. A branch that was chosen, here or for the
        // last chat, is not passed over where the folder could not be read: it is asked for again, and that says why.
        None => match of(cx, Latest::shown)? {
            Some(known) => known,
            None => {
                let again =
                    cx.update(|cx| repository::read(&folder.environment_id, &folder.path, cx));
                Arc::new(again.await?)
            }
        },
    };
    if !wanted(cx) {
        return Ok(None);
    }
    if !repository.repository {
        return in_place();
    }
    if let Some(prepared) = begun.in_its_own(&repository).filter(|_| begun.apart) {
        return Ok(Some(prepared));
    }
    // So the one last chosen may hold no longer.
    let (chosen, last) = (begun.chosen.as_ref(), begun.last.as_ref());
    let asked = repository::asked(Some(&repository), begun.apart, chosen, last);
    let branch = asked.and_then(|name| repository.find(&name).cloned());
    if begun.apart {
        return apart(starts, begun, branch.map(|branch| branch.name), cx).await;
    }
    let branch = branch.filter(|branch| repository.current.as_ref() != Some(&branch.name));
    let Some(branch) = branch else {
        return in_place();
    };
    // Chats replying in the folder would find it on another branch.
    let working = starts.update(cx, |_, cx| {
        let rows = cx.model().workspace.read(cx).rows();
        let here = rows.filter(|row| {
            let location = row.location.as_ref();
            row.running().is_some() && location.is_some_and(|location| location.key() == key)
        });
        here.count()
    });
    let working = match &branch.worktree {
        Some(_) => 0,
        None => working.map_err(gone)?,
    };
    // The folder is there from then on, whatever became of the chat meanwhile.
    let arrives = |switched: Option<&Switched>, cx: &mut AsyncApp| {
        if switched == Some(&Switched::Done) {
            cx.update(|cx| leave_last(folder, cx));
        }
    };
    let mut switched = None;
    if working == 0 {
        let asked = starts.update(cx, |_, cx| {
            repository::switch(&folder.environment_id, &folder.path, &branch.name, None, cx)
        });
        let answer = asked.map_err(gone)?.await;
        arrives(answer.as_ref().ok(), cx);
        if !wanted(cx) {
            return Ok(None);
        }
        switched = Some(answer?);
    }
    let changes: Option<Changes> = match &switched {
        Some(Switched::Changes(changes)) => Some(*changes),
        _ => None,
    };
    if switched.is_none() || changes.is_some() {
        let current = repository.stands_on().cloned().unwrap_or_default();
        let (close, closed) = oneshot::channel();
        cx.update(|cx| {
            SwitchBranch::new(folder, &branch.name, current, working, changes, close, cx).open(cx);
        });
        switched = closed.await.ok().flatten();
        arrives(switched.as_ref(), cx);
    }
    let Some(switched) = switched.filter(|_| wanted(cx)) else {
        return Ok(None);
    };
    let _ = starts.update(cx, |starts, cx| {
        starts.changed(folder);
        drop(starts.read(folder, cx));
    });
    let Switched::Elsewhere { path, id, base } = switched else {
        return in_place();
    };
    Ok(Some(Prepared {
        id: Some(begun.id.clone()),
        location: Location {
            path,
            ..folder.clone()
        },
        worktree: Some(Worktree {
            id,
            folder: folder.path.clone(),
            branch: branch.name,
            base,
        }),
    }))
}

/// Makes the worktree of `begun`, from `branch` or from the folder's own commit.
async fn apart(
    starts: &WeakEntity<Starts>,
    begun: &Begun,
    branch: Option<SharedString>,
    cx: &mut AsyncApp,
) -> Outcome {
    let (folder, id) = (&begun.folder, &begun.id);
    let made = cx.update(|cx| {
        let branch = branch.as_deref();
        repository::create(
            &folder.environment_id,
            &folder.path,
            id,
            &begun.name,
            branch,
            cx,
        )
    });
    let made = made.await;
    if !starts
        .update(cx, |starts, _| starts.wants(begun))
        .unwrap_or(false)
    {
        // What was made meanwhile goes, whatever is in it: nobody saw it yet.
        if made.is_ok() {
            let all = Some(&Held::default());
            let removed =
                cx.update(|cx| repository::remove(&folder.environment_id, id, all, true, cx));
            let _ = removed.await;
        }
        return Ok(None);
    }
    let made = made?;
    Ok(Some(Prepared {
        id: Some(id.clone()),
        location: Location {
            path: made.path,
            ..folder.clone()
        },
        worktree: Some(Worktree {
            id: Some(id.clone()),
            folder: folder.path.clone(),
            branch: made.branch,
            base: made.base,
        }),
    }))
}
