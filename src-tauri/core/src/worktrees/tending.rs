//! What becomes of the worktrees of finished chats (docs/promises/worktrees.md). A chat is finished once it
//! is in History, with every other one that works where it does, and nothing of its work is only in its worktree:
//! all is committed, and its commits are pushed or on another branch. Then a worktree chats have by turns is
//! free (slots.rs), and one of the chat's own goes a day later, once the user agreed to the first clean-up. Free
//! ones go after the days the user chose, or as their disk fills up, the one unused longest first.
//!
//! Nobody's work is ever at stake: what is in doubt stays, a file git does not know included, and what git
//! ignores and nothing built stays with its chat (own_files.rs). A chat whose worktree went has another with its
//! next message, on its own branch.
use super::{
    base,
    chats::{self, Record, Removal, Work},
    guests::{self, Guest, Guests},
    is_gone,
    making::Makings,
    room,
    slots::{self, Asked, Asks, Choice, Open, Pool, Project, Slot, Went, Works},
    Place,
};
use crate::App;
use futures_util::FutureExt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

/// Told as something of what `Overview` tells changed.
pub const EVENT: &str = "studio-worktrees";

/// How long the worktree of a chat's own stays after that was used last.
const RESTS: u64 = 24 * 60 * 60 * 1000;
const DAY: u64 = 24 * 60 * 60 * 1000;
/// How often they are looked at without anything that asks for it, and how long after the app began for the first
/// time.
const EVERY: Duration = Duration::from_secs(10 * 60);
const FIRST: Duration = Duration::from_secs(40);
/// How long what a look found of a worktree is told before it is looked at anew, in milliseconds: of one that
/// holds work of somebody's, which they may be putting in order, or that the next chat takes, and of any other.
const FRESH_SOON: u64 = 30 * 1000;
const FRESH: u64 = 10 * 60 * 1000;
const GB: u64 = 1 << 30;

/// What goes on with the worktrees by itself, and what is known of them.
#[derive(Default)]
pub struct Tending {
    woken: Notify,
    /// Held by whoever takes worktrees away, one at a time.
    at_work: tokio::sync::Mutex<()>,
    /// Held by the look that reads what they hold, which others leave to it.
    looks: Arc<tokio::sync::Mutex<()>>,
    known: Mutex<HashMap<PathBuf, Known>>,
    /// Whether chats are closed, as they were saved last.
    closed: Mutex<HashMap<String, bool>>,
    /// All of them were read since the app began, so that it is known what a clean-up takes.
    has_read: AtomicBool,
    /// A clean-up its user asked for goes on.
    cleans: AtomicBool,
}

/// What a look found of a worktree, by the file that records it.
#[derive(Clone, Default)]
struct Known {
    /// When it was looked at, in milliseconds since 1970.
    at: u64,
    /// What of its work is nowhere else, once its chats are closed.
    work: Option<Result<Option<Work>, String>>,
    /// What it takes on its disk, and what of that is its chat's own and stays.
    bytes: Option<(u64, u64)>,
    /// Somebody deleted its folder.
    is_gone: bool,
}

impl Tending {
    fn known(&self) -> MutexGuard<'_, HashMap<PathBuf, Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A saved chat, as far as its worktree is concerned.
struct Person {
    id: String,
    environment_id: String,
    path: String,
    /// Where it works in worktrees of others, by the names the app has for them (guests.rs).
    lies: Vec<String>,
    archived: bool,
    running: bool,
    /// When it was used last, in milliseconds since 1970.
    updated: u64,
    /// The chat whose agent started it.
    starter: Option<String>,
    /// The worktree its computer made for it, by its id.
    worktree: Option<String>,
    /// Its file is not there now, and nobody knows more of it.
    is_missing: bool,
    /// It is not known where its folder leads, so it may work in any worktree of its environment, and where its file is
    /// missing in any there is.
    is_unknown: bool,
    /// Its folder is on this computer's own system, which cannot tell that just now.
    is_unread: bool,
}

impl Person {
    /// The folders it works in: its own, and where links lead from there.
    fn folders(&self) -> impl Iterator<Item = &String> {
        let own = Some(&self.path).filter(|path| !path.is_empty());
        own.into_iter().chain(&self.lies)
    }

    /// Whether it works in the folder `root` of an environment.
    fn is_in(&self, environment_id: &str, place: &Place, root: &str) -> bool {
        self.environment_id == environment_id && self.folders().any(|path| place.inside(path, root))
    }
}

/// Every saved chat, by its id. None unless all could be read: what was not must never pass for closed, nor for deleted.
fn people(app: &App) -> Option<HashMap<String, Person>> {
    use crate::relay_sync::json::{text, time};
    use crate::workflows::host::Host;
    let data = app.path().app_local_data_dir().ok()?;
    let named = crate::saved::named(&data)?;
    let heads = crate::workflows::supervisor::host(app).chats();
    let people = heads.iter().map(|head| {
        let place = head.location.clone().unwrap_or_default();
        let starter = head.started_by.as_ref().and_then(|by| text(by, "chatId"));
        let person = Person {
            id: head.id.clone(),
            environment_id: place.environment_id,
            path: place.path,
            lies: Vec::new(),
            archived: head.archived,
            running: head.last.as_ref().is_some_and(|reply| reply.running),
            updated: time(Some(&head.updated_at)).max(0.0) as u64,
            starter: starter.map(String::from),
            worktree: head.worktree.clone(),
            is_missing: false,
            is_unknown: false,
            is_unread: false,
        };
        (person.id.clone(), person)
    });
    let mut people: HashMap<String, Person> = people.collect();
    for (id, is_missing) in named {
        match (people.contains_key(&id), is_missing) {
            (true, _) => {}
            (false, false) => return None,
            (false, true) => {
                let person = Person {
                    id: id.clone(),
                    environment_id: String::new(),
                    path: String::new(),
                    lies: Vec::new(),
                    archived: false,
                    running: false,
                    updated: 0,
                    starter: None,
                    worktree: None,
                    is_missing,
                    is_unknown: false,
                    is_unread: false,
                };
                people.insert(id, person);
            }
        }
    }
    Some(people)
}

/// Whether it is not known of all chats that are open whether they work in one of the worktrees of an environment.
fn is_in_doubt(people: &HashMap<String, Person>, environment_id: &str) -> bool {
    people.values().any(|own| {
        let may = own.is_missing || own.environment_id == environment_id;
        own.is_unknown && may && !is_closed(own, people)
    })
}

/// Whether a chat is closed: in History, or started by the agent of one that is.
fn is_closed(person: &Person, people: &HashMap<String, Person>) -> bool {
    let mut own = person;
    // Chats that start each other in a circle are none.
    for _ in 0..=people.len() {
        if own.running {
            return false;
        }
        if own.archived {
            return true;
        }
        match own.starter.as_ref().and_then(|starter| people.get(starter)) {
            Some(starter) => own = starter,
            None => return false,
        }
    }
    false
}

/// The folders open chats of an environment work in as they are saved now, for whoever takes a worktree there that nobody
/// seems to have.
async fn open(app: &App, environment_id: &str) -> Open {
    let Some(people) = read_people(app, Anew::In(environment_id)).await else {
        // Whoever was noted there may be open.
        let data = app.path().app_local_data_dir();
        let noted = data.map(|data| guests::read(&data)).unwrap_or_default();
        let its = noted.into_values().flatten();
        let its = its.filter(|own| own.environment_id == environment_id);
        let works = its.map(|own| Works {
            folder: String::new(),
            lies: own.paths,
            worktree: None,
        });
        return Open {
            works: works.collect(),
            is_whole: false,
        };
    };
    let open = people.values().filter(|own| !is_closed(own, &people));
    let open = open.filter(|own| own.environment_id == environment_id);
    let works = open.map(|own| Works {
        folder: own.path.clone(),
        lies: own.lies.clone(),
        worktree: own.worktree.clone(),
    });
    Open {
        works: works.collect(),
        is_whole: !is_in_doubt(&people, environment_id),
    }
}

/// Tells the same whenever it is asked.
pub(super) fn asks(app: &App, environment_id: &str) -> Asks {
    let (app, of) = (app.clone(), environment_id.to_owned());
    Arc::new(move || {
        let (app, of) = (app.clone(), of.clone());
        async move { open(&app, &of).await }.boxed()
    })
}

/// The chats that work in the worktree `record` tells of: the one it was made for, its forks, and those their
/// agents started there.
fn there<'a>(record: &Record, people: &'a HashMap<String, Person>) -> Vec<&'a Person> {
    let place = record.place();
    let there = people.values().filter(|own| {
        [&*record.root, record.at()]
            .iter()
            .any(|root| own.is_in(&record.environment_id, &place, root))
    });
    there.collect()
}

/// How a worktree stands by its chats.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Standing {
    /// One of them is in use.
    Used,
    /// All are closed, and when one was used last.
    Closed(u64),
    /// No chat works there any more.
    Nobodys,
}

/// Of the worktree `file` records.
fn standing(file: &Path, record: &Record, people: &HashMap<String, Person>) -> Standing {
    let own = id_of(file).and_then(|id| people.get(&id));
    if own.is_some_and(|own| own.is_missing) {
        return Standing::Used;
    }
    let there = there(record, people);
    if there.iter().any(|own| !is_closed(own, people)) {
        return Standing::Used;
    }
    match there.iter().map(|own| own.updated).max() {
        Some(last) => Standing::Closed(last),
        None => Standing::Nobodys,
    }
}

/// The worktree a record tells of is there, or on its way out.
fn is_there(record: &Record) -> bool {
    !record.removed || record.at.is_some() || record.leaving
}

/// Looks at the worktrees by itself, for the app's life.
pub fn keep_tending(app: &App) {
    let app = app.clone();
    crate::runtime::spawn(async move {
        // What was being written then has another id once it goes, if it ever does.
        if let Ok(records) = chats::records(&app) {
            slots::nobody_begins(&Makings::of(&app), records.parent().unwrap_or(&records));
        }
        tokio::time::sleep(FIRST).await;
        loop {
            let of = app.clone();
            // A panic ends this look alone, with its report (panics.rs).
            let looked = crate::panics::caught(async move {
                tend(&of).await;
                Ok::<(), String>(())
            });
            let _ = looked.await;
            let tending = app.state::<Tending>();
            tokio::select! {
                _ = tokio::time::sleep(EVERY) => {}
                _ = tending.woken.notified() => {}
            }
        }
    });
}

/// Has them looked at, as where the CLI of a chat that was closed let go of its worktree.
pub fn soon(app: &App) {
    if let Some(tending) = app.try_state::<Tending>() {
        tending.woken.notify_one();
    }
}

/// These chats were saved just now, closed or not: where that changed, the worktree of one may go to another chat
/// or go, or is in use again.
pub fn saved(app: &App, chats: impl IntoIterator<Item = (String, bool)>) {
    let Some(tending) = app.try_state::<Tending>() else {
        return;
    };
    let (mut has_changed, mut has_closed) = (false, false);
    {
        let closed = tending.closed.lock();
        let mut closed = closed.unwrap_or_else(PoisonError::into_inner);
        for (chat, is_closed) in chats {
            // How one was that is saved for the first time since the app began is not known.
            if closed.insert(chat, is_closed) != Some(is_closed) {
                (has_changed, has_closed) = (true, has_closed || is_closed);
            }
        }
    }
    if has_changed {
        tell(app);
    }
    if has_closed {
        soon(app);
    }
}

/// The same of chats another device changed.
pub fn synced(app: &App, chats: &[String]) {
    if chats.is_empty() {
        return;
    }
    use crate::workflows::host::Host;
    let heads = crate::workflows::supervisor::host(app).chats();
    let heads = heads.iter().filter(|head| chats.contains(&head.id));
    saved(app, heads.map(|head| (head.id.clone(), head.archived)));
}

/// Something of them changed, by which another may be free or go now.
pub(super) fn changed(app: &App) {
    tell(app);
    soon(app);
}

fn tell(app: &App) {
    let _ = app.emit(EVENT, ());
}

/// Whether nothing is to be moved or removed now: while a chat measures this computer, and as the app ends.
fn is_quiet(app: &App) -> bool {
    let broker = app.try_state::<Arc<crate::reservations::Broker>>();
    broker.is_some_and(|broker| broker.measures()) || crate::sends::paused(app)
}

/// Whether `place` can be asked without starting a distribution for it.
async fn answers(place: &Place) -> bool {
    match place {
        Place::Here => true,
        Place::Wsl(distribution) => crate::wsl::is_running(distribution).await,
    }
}

/// Everybody there is, for whoever removes what is nobody's any more.
pub(super) struct Everybody(HashMap<String, Person>);

impl Everybody {
    /// None where they cannot be read.
    pub async fn of(app: &App) -> Option<Self> {
        read_people(app, Anew::All).await.map(Self)
    }

    /// Whether the worktree `record` tells of is somebody's, or may be: that of the chat `id`, or one another chat works
    /// in, though that is closed.
    pub fn have(&self, id: &str, record: &Record) -> bool {
        let is_its = |own: &Person| own.environment_id == record.environment_id;
        self.0.contains_key(id)
            || !there(record, &self.0).is_empty()
            || self.0.values().any(|own| own.is_unknown && is_its(own))
    }
}

/// Of which environments it is looked anew where the links lead by which chats may work in a worktree. This computer's own
/// system tells that at once, while a distribution takes a moment. Where something waits for it only those are looked at that
/// are open or that nobody looked at yet: most of a user's chats are closed.
#[derive(Clone, Copy, PartialEq)]
enum Anew<'a> {
    /// All there are, but for distributions that do not run, and closed chats too.
    All,
    In(&'a str),
    /// What is known of distributions will do.
    Here,
}

/// Everybody there is, with where each works as far as that is known.
async fn read_people(app: &App, anew: Anew<'_>) -> Option<HashMap<String, Person>> {
    let data = app.path().app_local_data_dir().ok()?;
    let (of, own) = (app.clone(), data.clone());
    let read = crate::panics::spawn_blocking(move || {
        let records = chats::all(&chats::records_in(&own)).into_iter();
        let slots = slots::all(&own).into_iter();
        let with: BTreeSet<String> = records
            .map(|(_, own)| own.environment_id)
            .chain(slots.map(|(_, own)| own.environment_id))
            .collect();
        people(&of).map(|people| (people, with))
    });
    let (mut people, with) = read.await.ok()??;
    if with.is_empty() {
        return Some(people);
    }
    // Whoever works in an environment that has none is a guest in none.
    let elsewhere = people.values();
    let elsewhere = elsewhere.filter(|own| !own.is_missing && !with.contains(&own.environment_id));
    let mut looked: Guests = elsewhere.map(|own| (own.id.clone(), None)).collect();
    let noted = guests::read(&data);
    let is_due = |own: &&Person| {
        anew == Anew::All || !noted.contains_key(&own.id) || !is_closed(own, &people)
    };
    // Those of whom that cannot be told now, and whether this computer's own system cannot.
    let mut untold: HashMap<String, bool> = HashMap::new();
    for environment in &with {
        let place = crate::folders::environment_distribution(app, environment);
        let is_its = |own: &&Person| own.environment_id == *environment;
        let its = people.values().filter(is_its).filter(is_due);
        // One the app knows no more is as unknown as one that does not answer.
        let Ok(place) = place.map(|own| own.map_or(Place::Here, Place::Wsl)) else {
            untold.extend(its.map(|own| (own.id.clone(), false)));
            continue;
        };
        let is_asked = match anew {
            Anew::All => true,
            Anew::In(own) => own == environment || place == Place::Here,
            Anew::Here => place == Place::Here,
        };
        if !is_asked {
            continue;
        }
        let asked = its.map(|own| (own.id.clone(), own.path.clone()));
        let asked: Vec<(String, String)> = asked.collect();
        let at = (&place, &**environment);
        let found = match anew == Anew::All && !answers(&place).await {
            true => None,
            false => guests::finds(&data, at, asked.clone()).await,
        };
        let mut found = found.unwrap_or_default();
        for (chat, _) in asked {
            let Some(found) = found.remove(&chat).flatten() else {
                untold.insert(chat, place == Place::Here);
                continue;
            };
            let guest = (!found.is_empty()).then(|| Guest {
                environment_id: environment.clone(),
                paths: found.into_iter().map(|own| own.path).collect(),
            });
            looked.insert(chat, guest);
        }
    }
    let is_there = |chat: &String| people.contains_key(chat);
    let noted = guests::keeps(&Makings::of(app), &data, looked, is_there);
    for own in people.values_mut() {
        let guest = noted.get(&own.id);
        // What was found of one before says nothing of where its folder leads by now.
        own.is_unknown = guest.is_none() || untold.contains_key(&own.id);
        own.is_unread = untold.get(&own.id) == Some(&true);
        let Some(Some(guest)) = guest else {
            continue;
        };
        if own.is_missing {
            own.environment_id = guest.environment_id.clone();
        }
        if own.environment_id == guest.environment_id {
            own.lies = guest.paths.clone();
        }
    }
    Some(people)
}

/// One look: gives back the worktrees of finished chats, and has those go whose time has come.
async fn tend(app: &App) {
    let Ok(records) = chats::records(app) else {
        return;
    };
    let data = records.parent().unwrap_or(&records).to_path_buf();
    let tending = app.state::<Tending>();
    let _one = tending.at_work.lock().await;
    if is_quiet(app) {
        return;
    }
    let (all, choice) = (chats::all(&records), Choice::read(&data));
    let is_reused = all.iter().any(|(_, own)| own.at.is_some()) || !slots::all(&data).is_empty();
    if !is_reused && (all.is_empty() || !choice.agreed) {
        return;
    }
    let Some(people) = read_people(app, Anew::All).await else {
        return;
    };
    let mut went = false;
    for (file, record) in all.iter().filter(|(_, own)| is_there(own) && !own.ending) {
        let is_due = match standing(file, record, &people) {
            _ if is_in_doubt(&people, &record.environment_id) => false,
            Standing::Used => false,
            Standing::Closed(_) if record.at.is_some() => true,
            Standing::Closed(last) => choice.agreed && slots::now().saturating_sub(last) >= RESTS,
            // Its chat was deleted while the app did not run. One of a chat's own goes with the next start
            // (`chats::prune`).
            Standing::Nobodys => record.at.is_some() && !chats::is_new(file),
        };
        if record.kept || !is_due {
            continue;
        }
        if is_quiet(app) || !answers(&record.place()).await {
            continue;
        }
        went |= finish(app, file, false).await.is_ok_and(|went| went);
    }
    went |= trims(app, &records).await;
    if went {
        tell(app);
    }
}

/// Has the worktree `file` records go from its chats, all of which are closed, or back to the free ones: only
/// where nothing of their work is there alone. `asked`: the user cleans up. Tells whether it went.
async fn finish(app: &App, file: &Path, asked: bool) -> Result<bool, String> {
    let (of, own, makings) = (app.clone(), file.to_owned(), Makings::of(app));
    let all = makings.clone();
    let work = async move {
        // A chat may have come back since it was looked at, and its message is on its way then.
        let Some(record) = chats::read(&own)?.filter(|own| is_there(own) && !own.kept) else {
            return Ok(false);
        };
        let Some(people) = read_people(&of, Anew::In(&record.environment_id)).await else {
            return Ok(false);
        };
        let is_closed = match standing(&own, &record, &people) {
            _ if is_in_doubt(&people, &record.environment_id) => false,
            Standing::Used => false,
            Standing::Closed(_) => true,
            // Its chat may be about to be saved.
            Standing::Nobodys => !chats::is_new(&own),
        };
        let roots = [&*record.root, record.at()];
        let is_held = |root: &&str| all.is_held(&record.environment_id, root);
        if !is_closed || roots.iter().any(is_held) {
            return Ok(false);
        }
        let place = record.place();
        if !is_done(&place, &record).await? {
            return Ok(false);
        }
        for chat in there(&record, &people) {
            of.state::<crate::pool::Pool>().release(&chat.id).await;
        }
        let base = base(&of, &place).await?;
        let records = own.parent().unwrap_or(&own).to_path_buf();
        let pool = Pool {
            makings: &all,
            records: &records,
            place: &place,
            base: &base,
            open: &self::asks(&of, &record.environment_id),
        };
        // What is its chat's own stays also where no chat is there: nobody was asked about that.
        let removal = Removal {
            discard: false,
            told: None,
            forget: false,
            is_patient: asked,
            by_itself: true,
        };
        chats::removed(&pool, &own, record, removal).await?;
        Ok(true)
    };
    let went = makings.turn(file, work).await;
    if went == Ok(true) {
        app.state::<Tending>().known().remove(file);
    }
    went
}

/// Whether nothing of the work in the worktree of `record` is there alone. One that was on its way in or out as
/// the app ended has its chat's files to be put in order first, which giving it back does.
async fn is_done(place: &Place, record: &Record) -> Result<bool, String> {
    if record.making || record.leaving || is_gone(place, record.at()).await {
        return Ok(true);
    }
    let work = chats::work(place, record.at(), Some(record)).await?;
    Ok(work.is_none())
}

/// Has free worktrees go whose time has come: those nobody used for the days the user chose, and as long as a
/// disk has less room than is to stay free, the one unused longest there. In a project whose chats have them by turns
/// no longer that waits for a first clean-up, as any other does. Tells whether one went.
async fn trims(app: &App, records: &Path) -> bool {
    let data = records.parent().unwrap_or(records);
    let choice = Choice::read(data);
    let mut slots = slots::all(data);
    slots.sort_by_key(|(_, slot)| slot.since);
    let mut went = false;
    for (file, slot) in &slots {
        let (place, has) = (slot.place(), chats::all(records));
        let may_go = slot.unfinished || choice.lets_go(slot);
        if !may_go || slots::holder(&has, slot).is_some() || is_quiet(app) {
            continue;
        }
        if !answers(&place).await {
            continue;
        }
        let rested = slots::now().saturating_sub(slot.since);
        let has_rested = rested >= choice.days.saturating_mul(DAY);
        let is_due = slot.unfinished || has_rested || {
            let free = room::free(&place, &slot.root).await;
            free.is_some_and(|free| free < choice.keep_free.saturating_mul(GB))
        };
        if !is_due {
            continue;
        }
        let Ok(base) = base(app, &place).await else {
            continue;
        };
        let pool = Pool {
            makings: &Makings::of(app),
            records,
            place: &place,
            base: &base,
            open: &asks(app, &slot.environment_id),
        };
        if pool.removes(file, Asked::No).await == Ok(Went::Yes) {
            app.state::<Tending>().known().remove(file);
            went = true;
        }
    }
    went
}

// ---- What Settings shows, and asks for ------------------------------------------------------------

/// What a window asks of the worktrees of this computer (Settings → This computer → Worktrees).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    /// Everything it shows of them. What they hold and take is looked at meanwhile (`EVENT`).
    Look {},
    /// How much stays free on their disks, in GB, and how many days free ones stay.
    Limits { keep_free: u64, days: u64 },
    /// Has the chats of a project have worktrees by turns, or each its own.
    Reuse {
        environment_id: String,
        repository: String,
        on: bool,
    },
    /// Removes these, as its user was told of them: those of finished chats, by their ids, and free ones nobody
    /// takes any more, by their slots. From then on this goes on by itself.
    Clean { worktrees: Vec<String> },
    /// Keeps a free one, or no longer.
    Keep { slot: String, kept: bool },
    /// Has the new chat `chat` begin in this one, and nobody else take it before that, or lets go of it for that chat.
    Next {
        slot: String,
        chat: String,
        begins: bool,
    },
    /// Removes a free one. Where it holds something this tells what, unless `told` is the mark of just that
    /// (`slots::Held`), which its user agreed to lose.
    Remove {
        slot: String,
        #[serde(default)]
        told: Option<String>,
    },
}

impl Request {
    /// Whether it changes anything, and so is done once however often its call comes (once.rs).
    pub fn acts(&self) -> bool {
        !matches!(self, Self::Look {})
    }
}

/// The worktrees of this computer's chats.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    keep_free: u64,
    days: u64,
    /// The user agreed to a first clean-up.
    agreed: bool,
    /// What they hold and take was read, all of it, since the app began.
    has_read: bool,
    /// A clean-up goes on.
    cleans: bool,
    /// Why none of them is taken or removed by itself now.
    #[serde(skip_serializing_if = "Option::is_none")]
    stuck: Option<String>,
    projects: Vec<Held>,
}

/// Those of one project.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Held {
    #[serde(flatten)]
    project: Project,
    /// What the folder its repository is in is called.
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    distribution: Option<String>,
    /// The folder its chats were started in, of the one used last.
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    /// Its chats have them by turns.
    reuses: bool,
    worktrees: Vec<Tree>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    /// A chat that is in use has it.
    Used,
    /// Its chats are closed, and what it holds is not known yet.
    Closed,
    /// Its chats are closed, and something of their work is there alone.
    Holds,
    /// Nothing is there that is not elsewhere.
    Finished,
    /// No chat has it. The next one takes it.
    Free,
    /// Its user begins a chat in it, which has yet to be sent.
    Next,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Tree {
    /// The worktree's id, which names it in `Request` and to `manage_repository`, by whether chats have it by
    /// turns.
    #[serde(skip_serializing_if = "Option::is_none")]
    slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    number: Option<u32>,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    state: State,
    kept: bool,
    /// A clean-up takes it: its chats are finished and nobody has it by turns, or it is free and nobody will.
    goes: bool,
    /// The chats that work in it, the one it was made for first.
    chats: Vec<String>,
    /// Since when it is free, in milliseconds since 1970, and the chat that had it last.
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<String>,
    /// What of its work is there alone, whether something is begun there beside that, or that git cannot tell.
    files: usize,
    commits: u64,
    begun: bool,
    /// A submodule was brought there, which may hold anything: such a one stays until its user says otherwise.
    submodules: bool,
    broken: bool,
    /// What it takes, and what of that stays with its chat, once that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    own: Option<u64>,
}

fn id_of(file: &Path) -> Option<String> {
    Some(file.file_stem()?.to_str()?.to_owned())
}

impl Tree {
    fn known(&mut self, known: Option<&Known>, is_closed: bool) {
        let Some(known) = known else { return };
        (self.bytes, self.own) = match known.bytes {
            Some((bytes, own)) => (Some(bytes), Some(own)),
            None => (None, None),
        };
        if !is_closed {
            return;
        }
        match &known.work {
            Some(Ok(None)) if !self.kept => self.state = State::Finished,
            Some(Ok(work)) => {
                let work = work.unwrap_or_default();
                (self.state, self.begun) = (State::Holds, work.is_begun);
                (self.files, self.commits) = (work.files, work.commits);
                self.submodules = work.has_submodules;
            }
            Some(Err(_)) => (self.state, self.broken) = (State::Holds, true),
            None => {}
        }
    }

    /// The same of one no chat has, in which somebody put something since: the next one passes it by, and it goes only
    /// as its user says so.
    fn known_of_free(&mut self, known: Option<&Known>) {
        self.known(known, false);
        let work = known.and_then(|known| known.work.as_ref());
        let holds = !matches!(work, None | Some(Ok(None)));
        if self.state == State::Free && holds {
            self.known(known, true);
        }
    }
}

/// The checkout a repository's own git folder is in, for a project none of whose chats is left to tell where new ones
/// begin.
fn checkout_of(repository: &str) -> Option<String> {
    let folder = repository.trim_end_matches(['/', '\\']);
    let folder = folder.strip_suffix(".git")?;
    let checkout = folder.strip_suffix(['/', '\\'])?;
    (!checkout.is_empty() && !checkout.ends_with(':')).then(|| checkout.to_owned())
}

/// What is told of the worktrees `records` and `slots` tell of.
fn projects(
    choice: &Choice,
    records: &[(PathBuf, Record)],
    slots: &[(PathBuf, Slot)],
    people: &HashMap<String, Person>,
    known: &HashMap<PathBuf, Known>,
) -> Vec<Held> {
    let mut projects: BTreeMap<(String, String), (Held, Option<u64>)> = BTreeMap::new();
    let mut of = |environment_id: &str, place: &Place, repository: &str| {
        // Windows tells no folders apart by their case.
        let key = match place {
            Place::Here if cfg!(windows) => repository.replace('\\', "/").to_lowercase(),
            _ => repository.to_owned(),
        };
        let held = || Held {
            project: Project {
                environment_id: environment_id.into(),
                repository: repository.into(),
            },
            name: chats::repository_name(repository),
            distribution: match place {
                Place::Here => None,
                Place::Wsl(distribution) => Some(distribution.clone()),
            },
            folder: checkout_of(&place.native(repository)),
            reuses: choice.reuses(environment_id, place, repository),
            worktrees: Vec::new(),
        };
        let key = (environment_id.to_owned(), key);
        projects
            .entry(key.clone())
            .or_insert_with(|| (held(), None));
        key
    };
    let mut trees = Vec::new();
    let mut used = Vec::new();
    for (file, record) in records.iter().filter(|(_, own)| !own.ending) {
        let place = record.place();
        let key = of(&record.environment_id, &place, &record.repository);
        let mut there = there(record, people);
        let id = id_of(file);
        // Who works there first: it may be a fork of a chat that is closed.
        there.sort_by_key(|own| {
            (
                !own.running,
                is_closed(own, people),
                Some(&own.id) != id.as_ref(),
                std::cmp::Reverse(own.updated),
            )
        });
        let last = there
            .iter()
            .map(|own| own.updated)
            .max()
            .unwrap_or_default();
        used.push((key.clone(), record.folder.clone(), last));
        if !is_there(record) || known.get(file).is_some_and(|known| known.is_gone) {
            continue;
        }
        let standing = standing(file, record, people);
        let slot = slots.iter().find(|(_, slot)| {
            let at = record.at.as_ref();
            slot.environment_id == record.environment_id
                && at.is_some_and(|at| place.is_same(at, &slot.root))
        });
        let mut tree = Tree {
            slot: slot.and_then(|(file, _)| id_of(file)),
            id,
            number: slot.and_then(|(_, slot)| slot.number()),
            path: record.at().into(),
            branch: Some(record.branch.clone()),
            state: match standing {
                Standing::Used => State::Used,
                _ => State::Closed,
            },
            kept: record.kept,
            goes: false,
            chats: there.iter().map(|own| own.id.clone()).collect(),
            since: None,
            after: None,
            files: 0,
            commits: 0,
            begun: false,
            submodules: false,
            broken: false,
            bytes: None,
            own: None,
        };
        tree.known(known.get(file), standing != Standing::Used);
        trees.push((key, tree));
    }
    for (file, slot) in slots.iter().filter(|(_, slot)| !slot.unfinished) {
        let is_gone = known.get(file).is_some_and(|known| known.is_gone);
        if is_gone || slots::holder(records, slot).is_some() {
            continue;
        }
        let key = of(&slot.environment_id, &slot.place(), &slot.repository);
        let place = slot.place();
        // Its folder was chosen by hand for these.
        let mut there: Vec<&Person> = people
            .values()
            .filter(|own| own.is_in(&slot.environment_id, &place, &slot.root))
            .filter(|own| !is_closed(own, people))
            .collect();
        there.sort_by_key(|own| (!own.running, std::cmp::Reverse(own.updated)));
        let mut tree = Tree {
            slot: id_of(file),
            id: None,
            number: slot.number(),
            path: slot.root.clone(),
            branch: None,
            state: match there.is_empty() {
                true if slot.next.is_some() => State::Next,
                true => State::Free,
                false => State::Used,
            },
            kept: slot.kept,
            goes: false,
            chats: there.iter().map(|own| own.id.clone()).collect(),
            since: Some(slot.since),
            after: slot.after.clone(),
            files: 0,
            commits: 0,
            begun: false,
            submodules: false,
            broken: false,
            bytes: None,
            own: None,
        };
        tree.known_of_free(known.get(file));
        trees.push((key, tree));
    }
    for (key, folder, last) in used {
        if let Some((held, before)) = projects.get_mut(&key) {
            if before.is_none_or(|before| last > before) {
                (held.folder, *before) = (Some(folder), Some(last));
            }
        }
    }
    for (key, mut tree) in trees {
        if let Some((held, _)) = projects.get_mut(&key) {
            tree.goes = match tree.state {
                State::Finished => tree.slot.is_none(),
                State::Free => !(held.reuses || tree.kept),
                _ => false,
            };
            held.worktrees.push(tree);
        }
    }
    let mut projects: Vec<Held> = projects.into_values().map(|(held, _)| held).collect();
    for held in &mut projects {
        held.worktrees
            .sort_by_key(|tree| (tree.number.is_none(), tree.number, tree.path.clone()));
    }
    projects.sort_by_key(|held| (held.name.to_lowercase(), held.distribution.clone()));
    projects
}

const UNREAD: &str = "The chats cannot be read now.";

/// Why none is taken nor removed by itself: one of the `records` cannot be read, or it cannot be told of a chat where it
/// works, and so that one may have any of them. Nothing of a distribution that does not run, in which nothing goes on.
fn stuck(records: &Path, people: &HashMap<String, Person>) -> Option<String> {
    let until =
        |here: &str| format!("Until that is mended, no free one{here} is reused or removed.");
    if let Some(first) = chats::unread(records).first() {
        let first = first.display();
        return Some(format!(
            "Cannot read which worktree a chat has ({first}). {}",
            until("")
        ));
    }
    let unknown = people.values().filter(|own| {
        let is_told = own.is_missing && own.is_unknown || own.is_unread;
        is_told && !is_closed(own, people)
    });
    let first = unknown.min_by_key(|own| (!own.is_missing, &own.id))?;
    Some(match first.is_missing {
        true => format!(
            "The file of a chat is gone ({}), which may work in any of these. {}",
            first.id,
            until("")
        ),
        false => format!(
            "Cannot read where a chat works ({}), which may be in any of these. {}",
            first.path,
            // Those in its distributions are apart.
            until(if cfg!(windows) { " on Windows" } else { "" })
        ),
    })
}

async fn overview(app: &App) -> Result<Overview, String> {
    let records = chats::records(app)?;
    let data = records.parent().unwrap_or(&records).to_path_buf();
    let people = read_people(app, Anew::Here).await.ok_or(UNREAD)?;
    look(app, &records, &people);
    let (choice, all, slots) = (Choice::read(&data), chats::all(&records), slots::all(&data));
    let tending = app.state::<Tending>();
    let known = tending.known();
    Ok(Overview {
        keep_free: choice.keep_free,
        days: choice.days,
        agreed: choice.agreed,
        has_read: tending.has_read.load(Ordering::Relaxed),
        cleans: tending.cleans.load(Ordering::Relaxed),
        stuck: stuck(&records, &people),
        projects: projects(&choice, &all, &slots, &people, &known),
    })
}

/// Reads what the worktrees hold and take that nothing is known of or was read a while ago, and tells of it as it
/// comes. What a window shows of them stands meanwhile.
fn look(app: &App, records: &Path, people: &HashMap<String, Person>) {
    let tending = app.state::<Tending>();
    let Ok(looks) = tending.looks.clone().try_lock_owned() else {
        return;
    };
    // Reading them again can wait for a chat that measures this computer.
    if tending.has_read.load(Ordering::Relaxed) && is_quiet(app) {
        return;
    }
    let (data, now) = (records.parent().unwrap_or(records), slots::now());
    let is_fresh = |file: &Path, standing: Standing, is_free: bool| {
        let known = tending.known().get(file).cloned();
        let Some(known) = known else { return false };
        let holds = !matches!(known.work, None | Some(Ok(None)));
        match standing {
            Standing::Used => now.saturating_sub(known.at) < FRESH,
            // Its chat went on since, or was in use then.
            Standing::Closed(last) if last > known.at => false,
            _ if known.work.is_none() && !known.is_gone => false,
            _ if holds || is_free => now.saturating_sub(known.at) < FRESH_SOON,
            _ => now.saturating_sub(known.at) < FRESH,
        }
    };
    let mut due: Vec<Due> = Vec::new();
    let has = chats::all(records);
    for (file, record) in &has {
        let standing = standing(file, record, people);
        if is_there(record) && !is_fresh(file, standing, false) {
            due.push(Due {
                place: record.place(),
                at: record.at().into(),
                record: Some(record.clone()),
                slot: None,
                is_used: standing == Standing::Used,
                file: file.clone(),
            });
        }
    }
    for (file, slot) in slots::all(data) {
        let is_free = !slot.unfinished && slots::holder(&has, &slot).is_none();
        if is_free && !is_fresh(&file, Standing::Closed(slot.since), true) {
            due.push(Due {
                place: slot.place(),
                at: slot.root.clone(),
                record: None,
                slot: Some(slot),
                is_used: false,
                file,
            });
        }
    }
    if due.is_empty() {
        return tending.has_read.store(true, Ordering::Relaxed);
    }
    let app = app.clone();
    crate::runtime::spawn(crate::panics::caught(async move {
        let has_read = reads(&app, due).await;
        let tending = app.state::<Tending>();
        let is_first = !tending.has_read.swap(true, Ordering::Relaxed);
        drop(looks);
        // Whoever hears of it asks again. One in a distribution that does not run is as unknown as before.
        if has_read || is_first {
            tell(&app);
        }
        Ok::<(), String>(())
    }));
}

/// A worktree to read.
struct Due {
    file: PathBuf,
    place: Place,
    at: String,
    /// The one of a chat it is, or the free one.
    record: Option<Record>,
    slot: Option<Slot>,
    /// A chat that is in use has it, of which only its size is asked.
    is_used: bool,
}

/// Tells whether any could be read: not one in a distribution that does not run, which is not started for it.
async fn reads(app: &App, due: Vec<Due>) -> bool {
    use futures_util::StreamExt;
    /// How many are read at a time: each asks git several things, and walks its folder.
    const TOGETHER: usize = 4;
    let running: HashMap<String, bool> = {
        let mut running = HashMap::new();
        for own in &due {
            if let Place::Wsl(distribution) = &own.place {
                if !running.contains_key(distribution) {
                    running.insert(distribution.clone(), answers(&own.place).await);
                }
            }
        }
        running
    };
    let due = due.into_iter().filter(|own| match &own.place {
        Place::Here => true,
        Place::Wsl(distribution) => running.get(distribution) == Some(&true),
    });
    let read = due.map(|own| async move {
        let mut known = Known {
            is_gone: is_gone(&own.place, &own.at).await,
            ..Known::default()
        };
        if known.is_gone {
            return (own.file, known);
        }
        if own.is_used {
            known.bytes = room::taken(&own.place, &own.at, Vec::new()).await;
            return (own.file, known);
        }
        let work = match &own.slot {
            Some(slot) => match slots::held(&own.place, slot).await {
                Some(held) if held.broken => Err(String::new()),
                held => Ok(held.map(|held| Work {
                    files: held.files,
                    commits: held.commits,
                    is_begun: held.begun,
                    has_submodules: held.submodules,
                })),
            },
            None => chats::work(&own.place, &own.at, own.record.as_ref()).await,
        };
        let files = match &own.record {
            Some(record) => chats::own_of(&own.place, record, &own.at).await,
            None => Err(String::new()),
        };
        let files = files.map(|own| own.files).unwrap_or_default();
        known.bytes = room::taken(&own.place, &own.at, files).await;
        known.work = Some(work);
        (own.file, known)
    });
    let mut read = futures_util::stream::iter(read).buffer_unordered(TOGETHER);
    let (mut told, mut has_read) = (Instant::now(), false);
    while let Some((file, known)) = read.next().await {
        has_read = true;
        let at = slots::now();
        let known = Known { at, ..known };
        app.state::<Tending>().known().insert(file, known);
        if told.elapsed() > Duration::from_millis(500) {
            told = Instant::now();
            tell(app);
        }
    }
    has_read
}

/// What a clean-up came to.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleaned {
    removed: usize,
    /// What that made free.
    bytes: u64,
    /// Those something still used, or that hold something by now.
    left: usize,
}

/// Says that a clean-up goes on for as long as it is there.
struct Cleaning(App);

impl Cleaning {
    fn begin(app: &App) -> Self {
        app.state::<Tending>().cleans.store(true, Ordering::Relaxed);
        tell(app);
        Self(app.clone())
    }
}

impl Drop for Cleaning {
    fn drop(&mut self) {
        let tending = self.0.state::<Tending>();
        tending.cleans.store(false, Ordering::Relaxed);
        tell(&self.0);
    }
}

/// Removes the worktrees `named` that are of finished chats or free ones of a project whose chats have them by
/// turns no longer. Those a chat gives back are free then, and need nobody to ask for it.
async fn clean(app: &App, named: HashSet<String>) -> Result<Cleaned, String> {
    let _going = Cleaning::begin(app);
    let is_named = |file: &Path| id_of(file).is_some_and(|id| named.contains(&id));
    let records = chats::records(app)?;
    let data = records.parent().unwrap_or(&records).to_path_buf();
    let mut choice = Choice::read(&data);
    if !choice.agreed {
        choice.agreed = true;
        choice.save(&data)?;
    }
    let tending = app.state::<Tending>();
    let _one = tending.at_work.lock().await;
    let people = read_people(app, Anew::All).await.ok_or(UNREAD)?;
    let mut cleaned = Cleaned::default();
    let frees = |file: &Path| {
        let bytes = tending.known().get(file).and_then(|known| known.bytes);
        bytes.map_or(0, |(bytes, own)| bytes.saturating_sub(own))
    };
    let count = |went: bool, bytes: u64, cleaned: &mut Cleaned| {
        match went {
            true => (cleaned.removed, cleaned.bytes) = (cleaned.removed + 1, cleaned.bytes + bytes),
            false => cleaned.left += 1,
        }
        tell(app);
    };
    let all = chats::all(&records).into_iter();
    for (file, record) in all.filter(|(file, own)| is_named(file) && is_there(own)) {
        let is_closed = match standing(&file, &record, &people) {
            Standing::Used => false,
            Standing::Closed(_) => true,
            Standing::Nobodys => !chats::is_new(&file),
        };
        let bytes = frees(&file);
        let went = is_closed
            && !record.ending
            && record.at.is_none()
            && answers(&record.place()).await
            && finish(app, &file, true).await == Ok(true);
        count(went, bytes, &mut cleaned);
    }
    for (file, slot) in slots::all(&data) {
        if !is_named(&file) {
            continue;
        }
        let (place, bytes) = (slot.place(), frees(&file));
        let is_wanted = slot.is_meant()
            || choice.reuses(&slot.environment_id, &place, &slot.repository)
            || slots::holder(&chats::all(&records), &slot).is_some();
        let went = !is_wanted && answers(&place).await && {
            let base = base(app, &place).await?;
            let pool = Pool {
                makings: &Makings::of(app),
                records: &records,
                place: &place,
                base: &base,
                open: &asks(app, &slot.environment_id),
            };
            pool.removes(&file, Asked::No).await == Ok(Went::Yes)
        };
        count(went, bytes, &mut cleaned);
    }
    Ok(cleaned)
}

/// Why nothing is done with a free one.
const USED: &str = "A chat works in it now.";

/// What became of one its user removes: it went, unless this tells what it holds.
#[derive(Debug, Default, Serialize)]
struct Removed {
    #[serde(skip_serializing_if = "Option::is_none")]
    holds: Option<slots::Held>,
}

/// Answers what a window asks of them.
pub async fn manage(app: App, request: Request) -> Result<serde_json::Value, String> {
    let records = chats::records(&app)?;
    let data = records.parent().unwrap_or(&records).to_path_buf();
    let (acts, makings) = (request.acts(), Makings::of(&app));
    let answer = match request {
        Request::Look {} => serde_json::to_value(overview(&app).await?),
        Request::Limits { keep_free, days } => {
            let mut choice = Choice::read(&data);
            (choice.keep_free, choice.days) = (keep_free, days.max(1));
            choice.save(&data)?;
            soon(&app);
            serde_json::to_value(())
        }
        Request::Reuse {
            environment_id,
            repository,
            on,
        } => {
            let place = crate::folders::environment_distribution(&app, &environment_id)?;
            let place = place.map_or(Place::Here, Place::Wsl);
            if on {
                let base = super::new_base(&app, &place).await?;
                if !slots::can_lead(&place, &base).await {
                    return Err(format!(
                        "Reuse needs folder links, which the disk of {base} does not have."
                    ));
                }
            }
            let mut choice = Choice::read(&data);
            choice.projects.retain(|own| {
                own.environment_id != environment_id || !place.is_same(&own.repository, &repository)
            });
            if on {
                choice.projects.push(Project {
                    environment_id,
                    repository,
                });
            }
            choice.save(&data)?;
            soon(&app);
            serde_json::to_value(())
        }
        Request::Clean { worktrees } => {
            let (of, named) = (app.clone(), worktrees.into_iter().collect());
            // It goes on though the window that asked is gone.
            let cleaned = async move { clean(&of, named).await };
            let cleaned = crate::runtime::spawn(crate::panics::caught(cleaned));
            let cleaned = cleaned.await.map_err(|_| "The clean-up ended.")??;
            serde_json::to_value(cleaned)
        }
        Request::Keep { slot, kept } => {
            slots::change(&makings, &data, &slot, |own| own.kept = kept)?;
            serde_json::to_value(())
        }
        Request::Next {
            slot,
            chat,
            begins: false,
        } => {
            slots::change(&makings, &data, &slot, |own| {
                own.next.take_if(|own| *own == chat);
            })?;
            serde_json::to_value(())
        }
        Request::Next { slot, chat, .. } => {
            uuid::Uuid::parse_str(&chat).map_err(|_| "Invalid chat id")?;
            let (file, own) = slots::read(&data, &slot)?;
            let place = own.place();
            let base = base(&app, &place).await?;
            let pool = Pool {
                makings: &makings,
                records: &records,
                place: &place,
                base: &base,
                open: &asks(&app, &own.environment_id),
            };
            if !pool.is_free(&file).await {
                return Err(USED.into());
            }
            slots::begins_in(&makings, &data, &slot, chat)?;
            serde_json::to_value(())
        }
        Request::Remove { slot, told } => {
            let (file, own) = slots::read(&data, &slot)?;
            let place = own.place();
            let base = base(&app, &place).await?;
            let pool = Pool {
                makings: &makings,
                records: &records,
                place: &place,
                base: &base,
                open: &asks(&app, &own.environment_id),
            };
            let went = pool.removes(&file, Asked::This(told.as_deref())).await;
            if went.is_err() {
                tell(&app);
            }
            match went? {
                Went::Used => return Err(USED.into()),
                Went::Yes => {
                    app.state::<Tending>().known().remove(&file);
                    serde_json::to_value(Removed::default())
                }
                Went::Holds(held) => serde_json::to_value(Removed { holds: Some(held) }),
            }
        }
    };
    if acts && answer.is_ok() {
        tell(&app);
    }
    answer.map_err(|_| "Cannot answer this request.".into())
}

#[cfg(test)]
#[path = "tending/tests.rs"]
mod tests;
