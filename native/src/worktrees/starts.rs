//! Where new chats start: the repositories of their folders as their computers last
//! read them (src/lib/repositories.svelte.ts), the branch and the worktree chosen for the new chat
//! being written, and what is prepared before its first message goes (`prepareStart` in
//! src/routes/+page.svelte). A chat in a worktree of its own goes at once: it works where that will be,
//! which its computer makes as the chat's first reply begins.
use super::{
    kept,
    removal::Leaving,
    repository::{self, Branch, Changes, Held, Repository, Switched, worktree_name},
    switch::SwitchBranch,
};
use crate::{
    client::Host,
    comparisons,
    latest::{Latest, Now, Question, Reads},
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

/// A repository as its computer told just now: none where something changed it while it did, for which one asks again, and
/// otherwise why it could not.
type Answer = Result<Option<Now<Arc<Repository>>>, String>;

const CLOSED: &str = "The window has closed.";

/// A branch that is being made for a new chat, which starts from it once it is there.
#[derive(Clone)]
struct Making {
    branch: SharedString,
    made: Shared<Task<Result<(), SharedString>>>,
}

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
    /// The one it was said to start from, and whether its folder was said to be a repository.
    said: Option<SharedString>,
    was_repository: bool,
    /// Its branch is still being made.
    making: Option<Making>,
    name: String,
}

impl Begun {
    /// The branch it starts from in its folder as that is `now`: none for what the folder is on. One it was said to start
    /// from and that is there no more is why it starts nowhere.
    fn branch<'a>(&self, now: &'a Now<Arc<Repository>>) -> Result<Option<&'a Branch>, String> {
        if let Some(gone) = self.said.as_ref().filter(|said| now.find(said).is_none()) {
            return Err(format!(
                "There is no branch {gone} any more. Choose another."
            ));
        }
        let (chosen, last) = (self.chosen.as_ref(), self.last.as_ref());
        let asked = repository::asked(Some(now), self.apart, chosen, last);
        Ok(asked.and_then(|name| now.find(&name)))
    }

    /// Its start in a worktree of its own from `branch`, where its repository as it is `now` says where that goes.
    fn in_its_own(&self, now: &Now<Arc<Repository>>, branch: Option<&Branch>) -> Option<Prepared> {
        let goes = now.apart.as_ref()?;
        let called = named(&self.name, &self.id).ok()?;
        let branch = branch.map(|branch| branch.name.clone());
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
                base: branch.or_else(|| now.current.clone()),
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
    /// The branches chosen last in folders that were being read just then, whose readings say what those were on.
    unsure: HashMap<String, LastBranch>,
    /// The new chat shown and its folder, whose repository was asked for as it came to show.
    shown: Option<(SharedString, String)>,
    /// The branches that are being made, by the new chats they are for.
    making: HashMap<SharedString, Making>,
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
            starts.making.retain(|scratch, _| there.contains(scratch));
            starts.lets_go(cx);
        })
        .detach();
        let mut leaving = Leaving::default();
        leaving.follow(cx);
        Self {
            known: HashMap::new(),
            unsure: HashMap::new(),
            shown: None,
            making: HashMap::new(),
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

    /// Asks for the repository of each new chat as that comes to show, or another folder of it.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let folder = Self::folder(cx);
        let scratch = Self::scratch(cx).map(|scratch| scratch.id.clone());
        let shown = scratch.zip(folder.as_ref().map(Location::key));
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        if let Some(folder) = folder {
            // As it was read last, before this start of the app too.
            let known = self.known.entry(folder.key());
            known.or_insert_with_key(|key| Latest::known(kept::last(key, cx)));
            self.read(&folder, cx);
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
            self.read(&folder, cx);
        }
    }

    /// Worktrees go elsewhere from now on, which is told with each repository. What was read of those shows until they are
    /// read again.
    pub fn forget_places(&mut self, cx: &mut Context<Self>) {
        self.known.values_mut().for_each(Latest::is_old);
        self.shown = None;
        self.follow(cx);
    }

    /// The folder was put on another branch: what is being read of it may be how it was before.
    fn changed(&mut self, folder: &Location) {
        if let Some(known) = self.known.get_mut(&folder.key()) {
            known.is_old();
        }
    }

    /// Has `folder` read for what shows of it, unless it is being read.
    fn read(&mut self, folder: &Location, cx: &mut Context<Self>) {
        let known = self.known.get(&folder.key());
        if !known.is_some_and(Latest::is_asked) {
            self.asks(folder, cx).detach();
        }
    }

    /// Asks what the repository of `folder` is now, for whoever goes by the answer.
    fn asks(&mut self, folder: &Location, cx: &mut Context<Self>) -> Task<Answer> {
        let asked = repository::read(&folder.environment_id, &folder.path, cx);
        let known = self.known.entry(folder.key()).or_default();
        let before = known.seen();
        let question = known.asks();
        if known.seen() != before {
            cx.notify();
        }
        let of = folder.clone();
        cx.spawn(async move |starts, cx| {
            let read = asked.await;
            let taken = starts.update(cx, |starts, cx| starts.take(&of, question, read, cx));
            taken.unwrap_or_else(|_| Err(CLOSED.into()))
        })
    }

    /// Takes what was `read` of `folder` as `question` asked, and answers what is so by that.
    fn take(
        &mut self,
        folder: &Location,
        question: Question,
        read: Result<Repository, String>,
        cx: &mut Context<Self>,
    ) -> Answer {
        let key = folder.key();
        let known = self.known.entry(key.clone()).or_default();
        let (before, is_last) = (known.seen(), known.is_last(&question));
        let (read, why) = match read {
            Ok(read) => (Some(Arc::new(read)), None),
            Err(why) => (None, Some(why)),
        };
        let now = known.answers(question, read);
        if known.seen() != before {
            cx.notify();
        }
        if is_last {
            let unsure = self.unsure.remove(&key);
            if let Some(now) = &now {
                if let Some(was) = unsure {
                    corrects(folder, &was, now.as_last(was.branch.clone()), cx);
                }
                kept::keep(folder, now, cx);
            }
        }
        why.map_or(Ok(now), Err)
    }

    /// The repository the new chat shown starts in as it was read last, once it is known to be one.
    pub fn repository(&self, cx: &App) -> Option<(Location, Arc<Repository>)> {
        let folder = Self::folder(cx)?;
        let known = self.known.get(&folder.key())?.shown()?;
        known.repository.then(|| (folder, known.clone()))
    }

    /// How far what shows of it is read.
    pub fn reads(&self, folder: &Location) -> Reads {
        let known = self.known.get(&folder.key());
        known.map_or(Reads::Failed, Latest::reads)
    }

    /// The same as it is now, for whoever acts on it.
    pub fn now(&self, folder: &Location) -> Option<Now<Arc<Repository>>> {
        self.known.get(&folder.key())?.now()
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
        let scratch = Self::scratch(cx).map(|scratch| scratch.id.clone());
        starts.update(cx, |starts, cx| {
            // One that is being made for it is none it starts from any more.
            scratch.and_then(|scratch| starts.making.remove(&scratch));
            if let Some((folder, shown)) = starts.repository(cx) {
                starts.keep_last(&folder, &shown, branch.clone(), cx);
            }
        });
        Self::change(|scratch| scratch.branch = Some(branch), cx);
    }

    /// Keeps `branch` as the one last chosen in `folder`, and what that is on: as it shows, which the answer that is
    /// waited for puts right where it is another by now.
    fn keep_last(
        &mut self,
        folder: &Location,
        shown: &Repository,
        branch: SharedString,
        cx: &mut Context<Self>,
    ) {
        let last = shown.as_last(branch);
        keep_last(folder, last.clone(), cx);
        match self.now(folder) {
            // The next start shows it before the folder is read again.
            Some(now) => kept::keep(folder, &now, cx),
            None => {
                self.unsure.insert(folder.key(), last);
                self.read(folder, cx);
            }
        }
    }

    /// Makes `branch` in `folder` from where that is. The new chat that shows now starts from it, whichever its user goes on
    /// with meanwhile.
    pub fn makes(
        &mut self,
        folder: &Location,
        branch: SharedString,
        cx: &mut Context<Self>,
    ) -> Shared<Task<Result<(), SharedString>>> {
        let asked = repository::begin(&folder.environment_id, &folder.path, &branch, cx);
        let scratch = Self::scratch(cx).map(|scratch| scratch.id.clone());
        let (own, of, name) = (scratch.clone(), folder.clone(), branch.clone());
        let before = last_in(folder, cx);
        let made = cx.spawn(async move |starts, cx| {
            let made = asked.await.map_err(SharedString::from);
            let _ = starts.update(cx, |starts, cx| {
                let own = own.filter(|own| {
                    let making = starts.making.get(own);
                    making.is_some_and(|making| making.branch == name)
                });
                own.as_ref().and_then(|own| starts.making.remove(own));
                if made.is_ok() {
                    starts.is_made(&of, name, own, before, cx);
                }
            });
            made
        });
        let made = made.shared();
        if let Some(scratch) = scratch {
            let making = Making {
                branch,
                made: made.clone(),
            };
            self.making.insert(scratch, making);
        }
        made
    }

    /// `folder` is on `branch`, which was made for the new chat `own`, as long as that wants it. `before` was the one
    /// chosen last there.
    fn is_made(
        &mut self,
        folder: &Location,
        branch: SharedString,
        own: Option<SharedString>,
        before: Option<LastBranch>,
        cx: &mut Context<Self>,
    ) {
        self.changed(folder);
        // Unless its user chose another one there since.
        if last_in(folder, cx) == before {
            let last = LastBranch {
                branch: branch.clone(),
                on: None,
            };
            keep_last(folder, last, cx);
        }
        leave_last(folder, cx);
        if let Some(own) = own {
            let next = cx.model().next.clone();
            next.update(cx, |next, cx| {
                let chooses = |scratch: &mut Scratch| {
                    let is_there = |own: &Location| own.key() == folder.key();
                    if scratch.location.as_ref().is_some_and(is_there) {
                        scratch.branch = Some(branch);
                    }
                };
                next.change_scratch(&own, chooses, cx);
            });
        }
        self.read(folder, cx);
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
        let making = self.making.get(&scratch.id).cloned();
        let made = making.as_ref().map(|making| making.branch.clone());
        let chosen = made.or(scratch.branch);
        let last = scratch.last_branch;
        // Where nobody asked for a branch, it starts in the folder as that is, and nothing is to be known of it.
        if !apart && repository::asked(None, false, chosen.as_ref(), last.as_ref()).is_none() {
            return Task::ready(Ok(Some(Prepared::in_place(location))));
        }
        let was_repository = self.repository(cx).is_some();
        let said = chosen.clone().or_else(|| self.branch(&folder, cx));
        let begun = Begun {
            scratch: scratch.id.clone(),
            id: match self.within.get(&scratch.id) {
                Some(own) => own.chat.clone(),
                None => new_id(),
            },
            folder,
            apart,
            chosen,
            last,
            said,
            was_repository,
            making,
            name: worktree_name(text),
        };
        // By the answer to what it asked as it came to show, a worktree is named at once. Its computer makes it with the first
        // reply, from the branch named here, or says in that reply that there is none by that name.
        let now = self.now(&begun.folder);
        let now = now.filter(|_| apart && begun.making.is_none());
        if let Some(now) = &now
            && let Ok(branch) = begun.branch(now)
            && let Some(prepared) = begun.in_its_own(now, branch)
        {
            return Task::ready(Ok(Some(prepared)));
        }
        let status: SharedString = match (&begun.said, apart) {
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

/// The branch last chosen for a new chat in `folder`.
fn last_in(folder: &Location, cx: &App) -> Option<LastBranch> {
    let settings = cx.model().workspace.read(cx).settings();
    settings.preferences.last_branch(folder)
}

/// A branch was chosen in `folder` while nobody knew what that was on. It is known by now, and `last` is right: for the
/// next new chats there, and for those that began by what `was` thought.
fn corrects(folder: &Location, was: &LastBranch, last: LastBranch, cx: &mut App) {
    if last == *was {
        return;
    }
    if last_in(folder, cx).as_ref() == Some(was) {
        keep_last(folder, last.clone(), cx);
    }
    let next = cx.model().next.clone();
    let key = folder.key();
    let began = |scratch: &&Scratch| {
        let there = scratch
            .location
            .as_ref()
            .is_some_and(|own| own.key() == key);
        there && scratch.last_branch.as_ref() == Some(was)
    };
    let began: Vec<SharedString> = {
        let scratches = next.read(cx).scratches().iter().filter(began);
        scratches.map(|scratch| scratch.id.clone()).collect()
    };
    next.update(cx, |next, cx| {
        for id in began {
            let last = Some(last.clone());
            next.change_scratch(&id, |scratch| scratch.last_branch = last, cx);
        }
    });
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
    if let Some(last) = last_in(folder, cx).filter(|last| last.on.is_some()) {
        keep_last(folder, LastBranch { on: None, ..last }, cx);
    }
}

/// Makes the worktree of a new chat, or puts its folder on the branch chosen, by what its computer answers to this very
/// start. Where that cannot tell, or the branch is there no more, it starts nowhere and says why. None once it was given up,
/// here or in what it asked.
async fn start(starts: &WeakEntity<Starts>, begun: &Begun, cx: &mut AsyncApp) -> Outcome {
    let gone = |_| CLOSED.to_owned();
    let (folder, key) = (&begun.folder, begun.folder.key());
    let wanted = |cx: &mut AsyncApp| {
        let wanted = starts.update(cx, |starts, _| starts.wants(begun));
        wanted.unwrap_or(false)
    };
    if let Some(making) = &begun.making {
        making.made.clone().await?;
    }
    let repository = loop {
        if !wanted(cx) {
            return Ok(None);
        }
        let asked = starts.update(cx, |starts, cx| starts.asks(folder, cx));
        if let Some(now) = asked.map_err(gone)?.await? {
            break now;
        }
    };
    if !wanted(cx) {
        return Ok(None);
    }
    let in_place = || Ok(Some(Prepared::in_place(folder.clone())));
    if !repository.repository {
        // Of a folder that was none already, nobody was told of a branch or a worktree.
        return match begun.was_repository {
            true => Err(format!("{} is no Git repository any more.", folder.path)),
            false => in_place(),
        };
    }
    let branch = begun.branch(&repository)?;
    if begun.apart {
        let prepared = begun.in_its_own(&repository, branch);
        return match prepared {
            Some(prepared) => Ok(Some(prepared)),
            None => {
                let branch = branch.map(|branch| branch.name.clone());
                apart(starts, begun, branch, cx).await
            }
        };
    }
    let branch = branch.filter(|branch| repository.current.as_ref() != Some(&branch.name));
    let Some(branch) = branch.cloned() else {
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
        starts.read(folder, cx);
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
