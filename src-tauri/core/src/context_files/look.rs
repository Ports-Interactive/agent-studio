//! What is known of the environments of this computer, kept while the app runs: a look goes through the
//! folders again and answers with what is known by then, while the chats saved since the last one, the
//! sessions' beginnings and what Claude Code lists are read behind it.
use super::{
    change::Left,
    found::{self, Found, Of, Root, Worked},
    ground::Ground,
    keys::Keys,
    kinds::{Agent, Kind},
    ledger::{Began, Ledger, Progress},
    lists::{self, Listed},
    overview::{self, Item, Made, Overview},
    starts,
    switches::{Names, Switches},
    tally::{self, Environments, Tallies},
    told::Told,
};
use crate::{memories::files, panics::spawn_blocking, profiles, App};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    future::Future,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long what a look found stands for the next ones.
const STANDS: Duration = Duration::from_secs(3);
/// How long the chats rest before they are looked through again.
const RESTS: Duration = Duration::from_secs(15);
/// How long what Claude Code said it lists stands, unless its settings or its skills change.
const LISTS: Duration = Duration::from_secs(60 * 60);
/// How long what a repository has beside what it tracks stands: git looks through all of its folder for that.
const BESIDE: Duration = Duration::from_secs(10 * 60);
/// How long a program or a distribution may be silent before it counts as stuck, which would hold whoever
/// asks after it.
const SILENT: Duration = Duration::from_secs(5 * 60);
/// How many of a project's newest sessions tell what one begins with.
const SESSIONS: usize = 5;
/// How many of Codex's newest threads are looked through for those of a project.
const THREADS: usize = 400;

pub fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What `work` comes to, unless it is stuck.
async fn in_time<T>(work: impl Future<Output = T>) -> Result<T, String> {
    let came = tokio::time::timeout(SILENT, work).await;
    came.map_err(|_| "This computer does not answer.".into())
}

pub fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

/// The files of an environment as they were at a look.
pub struct Files {
    pub ground: Ground,
    pub roots: Vec<Root>,
    /// The folder of the profiles this app keeps for Claude's accounts there.
    pub accounts: String,
    pub found: Found,
    pub told: HashMap<String, Told>,
    pub keys: Keys,
    pub switches: Switches,
    /// What each account that keeps its files to itself begins without.
    pub accounts_switches: HashMap<String, Switches>,
    pub tracked: HashMap<usize, Vec<String>>,
    /// When that began.
    at: Instant,
}

impl Files {
    /// The projects with a rule that is for none of the files their git tracks.
    fn lacking(&self) -> Vec<usize> {
        let rules = self
            .found
            .files
            .iter()
            .filter(|file| file.kind == Kind::Rule);
        let mut own: Vec<usize> = rules
            .filter_map(|file| {
                let at = file.project?;
                let tracked = self.tracked.get(&at)?;
                let told = self.told.get(&file.path)?;
                overview::is_for_none(told, tracked).then_some(at)
            })
            .collect();
        own.sort_unstable();
        own.dedup();
        own
    }

    /// The names of the memories beside the one at `path`, as its links tell them.
    pub fn ways(&self, path: &str) -> Option<HashSet<String>> {
        let folder = overview::list_folder(path)?;
        let files = self.found.files.iter().map(|file| &file.path);
        let empty = self.found.empty.iter().map(|file| &file.path);
        let own = files.chain(empty).filter_map(|path| {
            let rest = path.strip_prefix(folder)?.strip_prefix('/')?;
            Some(rest.to_lowercase())
        });
        Some(own.collect())
    }

    /// The folder Claude keeps the memories of the project at `path` in, for the account that keeps its
    /// files to itself, or for the others.
    pub fn memory_folder(&self, project: &str, account: Option<&String>) -> Option<String> {
        let mut roots = self.roots.iter();
        let own =
            roots.find(|root| root.agent == Agent::Claude && root.account.as_ref() == account)?;
        let path = match self.ground.is_windows() {
            true => project.replace('/', "\\"),
            false => project.to_owned(),
        };
        let key = super::kinds::project_key(&path);
        let folder = format!("{}/projects/{key}", own.path);
        // One Claude Code made may have its drive in another case.
        let mut known = self
            .ground
            .folders(&format!("{}/projects", own.path))
            .into_iter()
            .filter(|_| self.ground.is_windows())
            .filter(|folder| super::kinds::file_name(folder).eq_ignore_ascii_case(&key));
        Some(format!("{}/memory", known.next().unwrap_or(folder)))
    }

    /// Whether Codex uses the skill at `path`, by the settings of its account. None where those cannot be read.
    pub fn has_codex(&self, path: &str, account: Option<&String>) -> Option<bool> {
        let own = account.and_then(|own| self.accounts_switches.get(own));
        let mut files = self.found.files.iter();
        let file = files.find(|file| file.path == path)?;
        let name = overview::name(file, self.told.get(path)?);
        let own = own.unwrap_or(&self.switches);
        own.has_codex(path, &name, &self.keys)
    }

    /// Where else the file lies by which a chat loads it: in each checkout of its project, or in the folder
    /// of each account.
    pub fn names(&self, file: &found::File) -> Names {
        let root = self
            .roots
            .iter()
            .find(|root| root.agent == Agent::Claude && root.account == file.account);
        let Some(project) = file.project.map(|at| self.found.projects[at].path.as_str()) else {
            let within = root.and_then(|root| super::uses::within(&file.path, &root.path));
            let linked = within.filter(|_| file.account.is_none());
            return Names {
                within: linked.unwrap_or_default().to_owned(),
                around: vec![self.accounts.clone()],
                ..Names::default()
            };
        };
        let Some(within) = super::uses::within(&file.path, project) else {
            return Names::default();
        };
        let tops = self.found.tops.iter();
        let own = tops.filter(|(top, main)| main == project && top != project);
        let mut folders: Vec<String> = own.map(|(top, _)| top.clone()).collect();
        folders.sort();
        folders.dedup();
        let mut beside: HashMap<&str, usize> = HashMap::new();
        for folder in &folders {
            if let Some((up, _)) = folder.rsplit_once('/') {
                *beside.entry(up).or_default() += 1;
            }
        }
        // Two may stand beside one another by chance, and more seldom do. Where another project's checkout
        // has a file of that name beside them, each is named by itself.
        let alone = |own: &(&str, usize)| self.is_alone(own.0, within, project);
        let mut own: Vec<(&str, usize)> = beside.into_iter().filter(alone).collect();
        own.sort_unstable();
        let up = |own: &(&str, usize)| own.0.to_owned();
        let around = own.iter().filter(|(_, count)| *count > 2).map(up);
        Names {
            within: within.to_owned(),
            around: around.collect(),
            alone: own.iter().map(up).collect(),
            folders,
        }
    }
}

impl Files {
    /// Whether no other project has a file called `within` in any of the folders in `up`.
    pub fn is_alone(&self, up: &str, within: &str, project: &str) -> bool {
        let all = self.ground.folders(up).into_iter();
        // Nobody knows what else lies in one that cannot be read, or has part of it that cannot.
        if self.ground.is_unread(up) {
            return false;
        }
        let own = self.found.tops.iter();
        let own = own.filter(|(_, main)| main == project).map(|(top, _)| top);
        let own: Vec<&String> = own.collect();
        let mut others = all.filter(|folder| {
            !own.contains(&folder)
                && !self.ground.is_absent(&format!("{folder}/{within}"))
                && self.ground.plain(&found::main_of(&self.ground, folder).0)
                    != self.ground.plain(project)
        });
        others.next().is_none()
    }

    /// Every path by which a chat loads a file, as far as its project's checkouts are known.
    fn loaded_from(&self, file: &found::File) -> Vec<String> {
        let mut own = vec![file.path.clone()];
        let project = file.project.map(|at| self.found.projects[at].path.as_str());
        let within = project.and_then(|own| super::uses::within(&file.path, own));
        if let Some((project, within)) = project.zip(within) {
            let tops = self.found.tops.iter();
            let tops = tops.filter(|(top, main)| main == project && top != project);
            own.extend(tops.map(|(top, _)| format!("{top}/{within}")));
        }
        own
    }

    /// Another file that one of `patterns` would have Claude Code leave out beside the one at `path`.
    pub fn takes_along(&self, path: &str, patterns: &[String]) -> Option<String> {
        if patterns.is_empty() {
            return None;
        }
        let read = self.found.files.iter().filter(|file| {
            let read = matches!(file.kind, Kind::Rule | Kind::Instructions);
            read && file.agent == Agent::Claude
        });
        let (own, others): (Vec<_>, Vec<_>) = read.partition(|file| file.path == path);
        let own: Vec<String> = own.iter().flat_map(|file| self.loaded_from(file)).collect();
        let mut others = others.iter().flat_map(|file| self.loaded_from(file));
        others.find(|other| {
            let is_own = other == path || own.contains(other);
            !is_own && super::switches::leaves_out(patterns, other).is_some()
        })
    }

    /// The skills of Claude Code among `items`, by the names they have now: a look may be some seconds old, and by its
    /// name one is switched. With them go those of `more`, by their files, that are there by now.
    pub fn called_now(&self, items: &[Item], more: &[String]) -> Vec<Item> {
        let files = self.found.files.iter();
        let files = files.filter(|file| (file.kind, file.agent) == (Kind::Skill, Agent::Claude));
        let files: HashMap<&str, &found::File> =
            files.map(|file| (file.path.as_str(), file)).collect();
        let own = items
            .iter()
            .filter(|item| (item.kind, item.agent) == (Kind::Skill, Agent::Claude));
        let own = own.map(|item| {
            let file = files.get(item.path.as_str());
            let text = file.and_then(|file| Some((file, self.ground.text(&file.path)?)));
            let name = text
                .map(|(file, text)| overview::name(file, &Told::of(&text, file.kind, file.agent)));
            Item {
                name: name.unwrap_or(item.name.clone()),
                ..item.clone()
            }
        });
        let own: Vec<Item> = own.collect();
        // Any of them says what a new one is: where it lies and what it is called is all that is asked of it.
        let more = more.iter().filter_map(|path| {
            let like = own
                .first()
                .filter(|_| own.iter().all(|own| own.path != *path))?;
            let told = Told::of(&self.ground.text(path)?, Kind::Skill, Agent::Claude);
            let folder = path.rsplit('/').nth(1).unwrap_or_default().to_owned();
            Some(Item {
                path: path.clone(),
                of: Of::Yours,
                account: None,
                name: told.name.unwrap_or(folder),
                ..like.clone()
            })
        });
        let more: Vec<Item> = more.collect();
        own.into_iter().chain(more).collect()
    }
}

/// The home folder an app goes by in place of its user's, as a check's does.
pub struct Home(pub String);

/// What Claude Code said it lists, when, and what its settings and skills were by then.
struct Said {
    at: Instant,
    of: u64,
    skills: Arc<Vec<Listed>>,
}

/// An environment.
#[derive(Default)]
pub struct Place {
    /// One look goes through its folders at a time.
    turn: tokio::sync::Mutex<()>,
    files: Mutex<Option<Arc<Files>>>,
    /// The links of a distribution there were at the last look.
    links: Mutex<Vec<String>>,
    /// What each file said, while it is the same one.
    texts: Mutex<HashMap<String, (u64, u128, Told)>>,
    said: Mutex<Option<Said>>,
    /// What a repository has beside what it tracks, by its folder, and when that was asked.
    beside: Mutex<HashMap<String, (Instant, Vec<String>)>>,
    /// What was made of its files last.
    last: Mutex<Option<Last>>,
    /// One change of its files at a time.
    changes: Arc<tokio::sync::Mutex<()>>,
    /// How many there were: a look that began before one tells of files as they are no more.
    changed: AtomicU64,
}

impl Place {
    /// Has the next look go through the files again, and one that is under way.
    fn is_changed(&self) {
        self.changed.fetch_add(1, Ordering::AcqRel);
        *lock(&self.files) = None;
    }
}

#[derive(Default)]
pub struct Places {
    places: Mutex<HashMap<String, Arc<Place>>>,
    ledger: Mutex<Option<Arc<Ledger>>>,
    /// One change of the ledger at a time: each is made of all there was before it.
    writes: Mutex<()>,
    /// The chats are read, or were at that moment.
    reads: Mutex<Reads>,
    progress: Progress,
    /// What was kept for changes of long ago was let go of.
    swept: AtomicBool,
}

#[derive(Default)]
struct Reads {
    now: bool,
    /// When each environment was read for.
    last: HashMap<String, Instant>,
}

/// All that is told of the files of an environment, and what it was made of.
struct Last {
    files: Arc<Files>,
    /// Which ledger that was: it is large, and another takes its place with each chat that is saved.
    ledger: u64,
    said: Option<(u64, Instant)>,
    all: Arc<(Tallies, Overview)>,
}

/// An overview, and how far along the chats are that it is yet to count.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    #[serde(flatten)]
    pub overview: Overview,
    /// When this was, in seconds since 1970.
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reading: Option<Reading>,
    /// The changes that can be taken back, the last first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub undo: Vec<super::change::Undoable>,
    /// What agents were asked to look into, the last first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub proposals: Vec<super::propose::Begun>,
    /// The agents that can be asked: those that are kept to their copies there.
    pub asks: &'static [Agent],
}

#[derive(Debug, Serialize)]
pub struct Reading {
    pub done: usize,
    pub of: usize,
}

/// Where an environment is: its id, its distribution, and this app's data.
#[derive(Clone)]
pub struct Where {
    pub app: App,
    pub id: String,
    pub wsl: Option<String>,
    pub data: PathBuf,
}

impl Where {
    pub fn new(app: App, id: String) -> Result<Self, String> {
        let wsl = crate::folders::environment_distribution(&app, &id)?;
        let data = app
            .path()
            .app_local_data_dir()
            .map_err(|_| "Cannot locate app data")?;
        Ok(Self { app, id, wsl, data })
    }

    pub fn fleet(&self) -> Value {
        crate::saved::fleet(&self.data, "", "").unwrap_or_default()
    }

    /// The same as git is asked in.
    pub(crate) fn place(&self) -> crate::worktrees::Place {
        match &self.wsl {
            Some(distribution) => crate::worktrees::Place::Wsl(distribution.clone()),
            None => crate::worktrees::Place::Here,
        }
    }

    /// The connections of this environment, each with its agent.
    pub fn connections(&self) -> Vec<(Agent, String)> {
        let fleet = self.fleet();
        let accounts = fleet["accounts"].as_array().cloned().unwrap_or_default();
        let own = fleet["connections"].as_array().into_iter().flatten();
        let own = own.filter(|own| own["environmentId"] == self.id.as_str());
        let own = own.filter_map(|own| {
            let account = accounts
                .iter()
                .find(|account| account["id"] == own["accountId"])?;
            Some((
                Agent::named(account["provider"].as_str()?)?,
                own["id"].as_str()?.to_owned(),
            ))
        });
        own.collect()
    }

    /// The environments of this computer.
    fn environments(&self) -> Environments {
        let fleet = self.fleet();
        let mut own: Environments = HashMap::new();
        let local = profiles::installation(&self.app)
            .map(|own| own.id)
            .unwrap_or_default();
        for one in fleet["environments"].as_array().into_iter().flatten() {
            let id = one["id"].as_str().unwrap_or_default().to_owned();
            if id == local {
                own.insert(id, None);
            } else if one["discoveredOn"] == local.as_str() {
                own.insert(id, one["distribution"].as_str().map(str::to_owned));
            }
        }
        own.entry(self.id.clone())
            .or_insert_with(|| self.wsl.clone());
        own
    }
}

impl Places {
    pub fn of(&self, id: &str) -> Arc<Place> {
        lock(&self.places).entry(id.to_owned()).or_default().clone()
    }

    pub fn ledger(&self, data: &Path) -> Arc<Ledger> {
        let mut own = lock(&self.ledger);
        own.get_or_insert_with(|| Arc::new(Ledger::load(data)))
            .clone()
    }

    /// The same for whoever must not wait for a disk.
    async fn ledger_of(&self, of: &Where) -> Result<Arc<Ledger>, String> {
        // It is held while it is read the first time.
        let known = self.ledger.try_lock().ok().and_then(|own| own.clone());
        if let Some(own) = known {
            return Ok(own);
        }
        let own = of.clone();
        let read = spawn_blocking(move || own.app.state::<Places>().ledger(&own.data));
        read.await.map_err(|error| error.to_string())
    }

    fn reading(&self) -> Option<Reading> {
        let (done, of) = (&self.progress.done, &self.progress.of);
        lock(&self.reads).now.then(|| Reading {
            done: done.load(Ordering::Relaxed),
            of: of.load(Ordering::Relaxed),
        })
    }
}

/// The home folder of the environment, those each CLI keeps its files in there, and the one of the
/// profiles of Claude's accounts.
async fn roots(of: &Where) -> Result<(String, Vec<Root>, String), String> {
    let own = of.app.try_state::<Home>().map(|own| own.0.clone());
    let elsewhere = own.is_some();
    let home = match own {
        Some(home) => home,
        None => in_time(files::home(of.wsl.as_deref())).await??,
    };
    let home = super::kinds::slashed(&home)
        .trim_end_matches('/')
        .to_owned();
    let profiles = match of.wsl {
        Some(_) => format!(
            "{home}/.local/share/{}/profiles",
            of.app.config().identifier
        ),
        None => super::kinds::slashed(&of.data.join("profiles").to_string_lossy()),
    };
    let mut roots = Vec::new();
    for (agent, name) in [(Agent::Claude, "claude"), (Agent::Codex, "codex")] {
        let own = match of.wsl {
            None if !elsewhere => crate::context::native_default_root(name),
            _ => None,
        };
        let path = own.map(|own| super::kinds::slashed(&own.to_string_lossy()));
        let path = path.unwrap_or_else(|| format!("{home}/.{name}"));
        roots.push(Root {
            agent,
            path,
            account: None,
            linked: false,
        });
    }
    for (agent, id) in of.connections() {
        let name = if agent == Agent::Claude {
            "claude"
        } else {
            "codex"
        };
        let Ok(profile) = profiles::resolve(&of.app, name, Some(&id)) else {
            continue;
        };
        let linked = profile.folders_linked();
        // The files of one that is linked are the computer's own: all of Claude's, and most of Codex's.
        if !profile.isolated || linked && agent == Agent::Claude {
            continue;
        }
        let path = match (&of.wsl, &profile.root) {
            (None, Some(root)) => super::kinds::slashed(&root.to_string_lossy()),
            (Some(_), _) => format!("{profiles}/{name}/{id}"),
            _ => continue,
        };
        roots.push(Root {
            agent,
            path,
            account: Some(id),
            linked,
        });
    }
    Ok((home, roots, format!("{profiles}/claude")))
}

/// The folders the chats of an environment worked in.
fn worked(ledger: &Ledger, id: &str) -> Vec<Worked> {
    let mut folders: HashMap<&str, Worked> = HashMap::new();
    let mains = ledger.mains.get(id);
    for kept in ledger.chats.values() {
        let chat = &kept.chat;
        let last = chat.parts.iter().filter(|part| part.environment == id);
        let last = last.filter_map(|part| part.replies.last()).max();
        let Some(last) = last.filter(|_| !chat.folder.is_empty()) else {
            continue;
        };
        let own = folders
            .entry(chat.folder.as_str())
            .or_insert_with(|| Worked {
                folder: chat.folder.clone(),
                main: mains.and_then(|mains| mains.get(&chat.folder)).cloned(),
                ..Worked::default()
            });
        own.main = own.main.take().or(chat.from.clone());
        own.chats += 1;
        own.last = own.last.max(*last);
    }
    folders.into_values().collect()
}

/// Goes through the folders of an environment, and reads the files that changed since.
async fn gather(of: &Where, place: &Arc<Place>, ledger: &Arc<Ledger>) -> Result<Files, String> {
    let at = Instant::now();
    let (home, roots, accounts) = roots(of).await?;
    let folders = worked(ledger, &of.id);
    let mut ground = Ground::new(of.wsl.clone(), &home);
    let mut asked: HashSet<String> = HashSet::new();
    let failed = |error: tokio::task::JoinError| error.to_string();
    let known = lock(&place.links).clone();
    if let Some(distribution) = of.wsl.as_deref().filter(|_| !known.is_empty()) {
        // Asked about at once, where they may lead elsewhere by now: found on the way, each time all of it
        // would be gone through twice. What is a link no more is a file or a folder as any.
        let leads = in_time(files::links(distribution, &known)).await?;
        let links = known.into_iter().zip(leads);
        let links: Vec<_> = links
            .filter_map(|(link, leads)| Some((link, leads?)))
            .collect();
        asked.extend(links.iter().map(|(link, _)| link.clone()));
        ground = ground.follows(links);
    }
    let (mut ground, mut found) = loop {
        let (own, all) = (roots.clone(), folders.clone());
        let gathered = spawn_blocking(move || {
            let found = found::gather(&ground, &own, &all);
            (ground, found)
        });
        let (own, found) = in_time(gathered).await?.map_err(failed)?;
        // The links of a distribution are followed by itself, those they lead to on the next round.
        let mut links = own.unfollowed();
        links.retain(|link| asked.insert(link.clone()));
        let Some(distribution) = of.wsl.as_deref().filter(|_| !links.is_empty()) else {
            break (own, found);
        };
        let leads = in_time(files::followed(distribution, &links)).await?;
        ground = own.follows(links.into_iter().zip(leads).collect());
    };
    *lock(&place.links) = ground.links();
    let tracked = tracked(of, &found).await;
    let codex = roots
        .iter()
        .find(|root| root.agent == Agent::Codex)
        .map(|root| root.path.clone());
    let (place, beside_of) = (place.clone(), place.clone());
    let read = spawn_blocking(move || {
        for (at, files) in &tracked {
            found::nested(&ground, &mut found, *at, files);
        }
        let told = tell(&ground, &found, &place);
        let keys = found::keys(&ground, &roots, &found);
        // One that cannot be read, whatever that is, says nothing, which is no settings either.
        let config = |root: &str| {
            let path = format!("{root}/config.toml");
            let is_there = || !ground.is_absent(&path);
            ground
                .text(&path)
                .or_else(|| is_there().then(|| "?".to_owned()))
        };
        let config_ = codex.and_then(|codex| config(&codex));
        let switches = Switches::new(&found.settings, config_.as_deref(), &keys);
        let own = roots.iter().filter(|root| !root.linked);
        let own = own.filter_map(|root| {
            let account = root.account.clone()?;
            let config = (root.agent == Agent::Codex)
                .then(|| config(&root.path))
                .flatten();
            let settings = found.settings_of(Some(&account));
            let switches = Switches::new(settings, config.as_deref(), &keys);
            Some((account, switches))
        });
        let accounts_switches = own.collect();
        ground = ground.follows(vec![]);
        let files = Files {
            ground,
            roots,
            accounts,
            found,
            told,
            keys,
            switches,
            accounts_switches,
            tracked,
            at,
        };
        let lacking = files.lacking();
        (files, lacking)
    });
    let (mut files, lacking) = in_time(read).await?.map_err(failed)?;
    if !lacking.is_empty() {
        for (at, more) in beside(of, &beside_of, &files.found, lacking).await {
            match more {
                Some(more) => files.tracked.entry(at).or_default().extend(more),
                // Nobody knows what it has beside them, so that no rule of its is for nothing.
                None => drop(files.tracked.remove(&at)),
            }
        }
    }
    Ok(files)
}

/// What the projects `at` have beside the files their git tracks, those it ignores aside: a rule may be for
/// what nobody has committed yet. None where git does not say.
async fn beside(
    of: &Where,
    place: &Place,
    found: &Found,
    at: Vec<usize>,
) -> Vec<(usize, Option<Vec<String>>)> {
    let mut all = Vec::new();
    for at in at {
        let path = &found.projects[at].path;
        let known = lock(&place.beside).get(path).cloned();
        if let Some((_, known)) = known.filter(|(asked, _)| asked.elapsed() < BESIDE) {
            all.push((at, Some(known)));
            continue;
        }
        let args = ["ls-files", "--others", "--exclude-standard", "-z"];
        let answer = in_time(crate::worktrees::git(&of.place(), path, &args, &[], None)).await;
        let names = answer.ok().and_then(Result::ok).map(|own| names(&own));
        if let Some(names) = names.clone() {
            lock(&place.beside).insert(path.clone(), (Instant::now(), names));
        }
        all.push((at, names));
    }
    all
}

/// The names of an answer of git's that ends each with nothing.
fn names(answer: &[u8]) -> Vec<String> {
    let names = answer
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty());
    names
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect()
}

/// The files of each project that is a repository, as its git names them.
async fn tracked(of: &Where, found: &Found) -> HashMap<usize, Vec<String>> {
    let place = of.place();
    let own = found
        .projects
        .iter()
        .enumerate()
        .filter(|(_, own)| own.there && own.git);
    // Only for those with something of their own to tell.
    let told: HashSet<usize> = found.files.iter().filter_map(|file| file.project).collect();
    let own = own.filter(|(at, own)| own.chats > 0 || told.contains(at));
    let asked = own.map(|(at, own)| {
        let (place, path) = (place.clone(), own.path.clone());
        async move {
            let answer = crate::worktrees::git(&place, &path, &["ls-files", "-z"], &[], None);
            Some((at, names(&in_time(answer).await.ok()?.ok()?)))
        }
    });
    let asked: Vec<_> = asked.collect();
    let mut files = HashMap::new();
    // A few at a time: each starts a program.
    let mut asked = asked.into_iter();
    loop {
        let some: Vec<_> = asked.by_ref().take(6).collect();
        if some.is_empty() {
            break files;
        }
        files.extend(
            futures_util::future::join_all(some)
                .await
                .into_iter()
                .flatten(),
        );
    }
}

/// What each file says, read only where it is another than at the last look.
fn tell(ground: &Ground, found: &Found, place: &Place) -> HashMap<String, Told> {
    let own = found
        .files
        .iter()
        .map(|file| (&file.path, &file.stamp, file.kind, file.agent));
    let left = found.left.iter().flat_map(|left| &left.files);
    let left = left.map(|(path, stamp)| (path, stamp, Kind::Memory, Agent::Claude));
    let all: Vec<_> = own.chain(left).collect();
    let known = std::mem::take(&mut *lock(&place.texts));
    let told = crate::light::each(&all, |(path, stamp, kind, agent)| {
        let known = known
            .get(*path)
            .filter(|own| (own.0, own.1) == (stamp.bytes, stamp.exact));
        if let Some(known) = known {
            return Some(known.2.clone());
        }
        let bytes = std::fs::read(&stamp.here).ok()?;
        Some(Told::of(&String::from_utf8_lossy(&bytes), *kind, *agent))
    });
    let _ = ground;
    let told = all
        .iter()
        .zip(told)
        .filter_map(|((path, stamp, ..), told)| {
            Some(((*path).clone(), (stamp.bytes, stamp.exact, told?)))
        });
    let told: HashMap<String, (u64, u128, Told)> = told.collect();
    let own = told
        .iter()
        .map(|(path, own)| (path.clone(), own.2.clone()))
        .collect();
    *lock(&place.texts) = told;
    own
}

/// The files of an environment, gone through again unless that was a moment ago.
pub async fn files(of: &Where, places: &Places, again: bool) -> Result<Arc<Files>, String> {
    let place = places.of(&of.id);
    let stands = |place: &Place| {
        let own = lock(&place.files);
        own.as_ref()
            .filter(|own| own.at.elapsed() < STANDS)
            .cloned()
    };
    if let Some(files) = stands(&place).filter(|_| !again) {
        return Ok(files);
    }
    let asked = Instant::now();
    let _turn = place.turn.lock().await;
    // Another look may have gone through them meanwhile.
    let since = lock(&place.files)
        .as_ref()
        .filter(|own| own.at > asked)
        .cloned();
    if let Some(files) = since.or_else(|| stands(&place).filter(|_| !again)) {
        return Ok(files);
    }
    loop {
        let changed = place.changed.load(Ordering::Acquire);
        let ledger = places.ledger_of(of).await?;
        let files = Arc::new(gather(of, &place, &ledger).await?);
        let mut known = lock(&place.files);
        if place.changed.load(Ordering::Acquire) == changed {
            *known = Some(files.clone());
            return Ok(files);
        }
    }
}

/// The uses of the files, by the chats that were read so far.
pub fn tallies(of: &Where, files: &Files, ledger: &Ledger) -> Tallies {
    let rules = overview::rules(&files.found, &files.told, &files.keys);
    let mut projects: HashMap<String, usize> = HashMap::new();
    for (at, project) in files.found.projects.iter().enumerate() {
        for folder in project.folders.iter().chain([&project.path]) {
            projects.insert(files.ground.plain(folder), at);
        }
    }
    let project_of = |folder: &str| projects.get(&files.ground.plain(folder)).copied();
    tally::tell(
        ledger,
        &files.keys,
        &of.environments(),
        &project_of,
        &rules,
        now(),
    )
}

/// What the newest sessions of each project began with, as far as that was read.
fn began(files: &Files, ledger: &Ledger, id: &str) -> HashMap<(Option<usize>, bool), Vec<Began>> {
    let mut all: HashMap<(Option<usize>, bool), Vec<Began>> = HashMap::new();
    let mut projects: HashMap<String, usize> = HashMap::new();
    for (at, project) in files.found.projects.iter().enumerate() {
        projects.insert(files.ground.plain(&project.path), at);
    }
    for (path, own) in ledger.began.get(id).into_iter().flatten() {
        let Some(own) = own else { continue };
        let codex = path.contains("/rollout-");
        let folder = files.ground.plain(&own.folder);
        let main = checkout(&files.keys, &folder);
        let project = main.and_then(|main| projects.get(main)).copied();
        // A chat without a folder works in one of its own, which this app made for it.
        let alone = folder.contains("/standalone/") || folder.ends_with("/chat-runtime");
        if project.is_some() || alone {
            all.entry((project.filter(|_| !alone), !codex))
                .or_default()
                .push(own.clone());
        }
    }
    for own in all.values_mut() {
        own.sort_by_key(|own| std::cmp::Reverse(own.at));
        own.truncate(SESSIONS);
    }
    all
}

/// The folder of the project a folder lies in a checkout of.
fn checkout<'a>(keys: &'a Keys, folder: &str) -> Option<&'a String> {
    let mut at = folder;
    loop {
        if let Some(main) = keys.checkouts.get(at) {
            return Some(main);
        }
        at = at.rsplit_once('/')?.0;
    }
}

/// All that is told of these files, made once of the same.
fn told_of(
    of: &Where,
    files: &Arc<Files>,
    ledger: &Arc<Ledger>,
    place: &Place,
) -> Arc<(Tallies, Overview)> {
    let said = lock(&place.said).as_ref().map(|said| (said.of, said.at));
    {
        let last = lock(&place.last);
        let last = last.as_ref().filter(|last| {
            Arc::ptr_eq(&last.files, files) && last.ledger == ledger.turn && last.said == said
        });
        if let Some(last) = last {
            return last.all.clone();
        }
    }
    let tallies = tallies(of, files, ledger);
    let overview = overview(files, &tallies, ledger, place, &of.id);
    let all = Arc::new((tallies, overview));
    *lock(&place.last) = Some(Last {
        files: files.clone(),
        ledger: ledger.turn,
        said,
        all: all.clone(),
    });
    all
}

/// All an environment tells its agents, by what is known now. The chats saved since are read behind it.
pub async fn look(of: &Where, again: bool) -> Result<Look, String> {
    let places = of.app.state::<Places>();
    let files = files(of, &places, again).await?;
    follow(of, again);
    let place = places.of(&of.id);
    let ledger = places.ledger_of(of).await?;
    let (own, reading) = (of.clone(), places.reading());
    // One that is under way reads as one that was cut short.
    let is_under_way = place.changes.try_lock().is_err();
    let made = spawn_blocking(move || Look {
        overview: told_of(&own, &files, &ledger, &place).1.clone(),
        at: now(),
        reading,
        undo: super::change::undoable(&own.data, &own.id)
            .into_iter()
            .filter(|own| !(is_under_way && own.says == super::change::CUT_SHORT))
            .collect(),
        proposals: super::propose::begun(&files, &own.data, &own.id),
        asks: super::propose::AGENTS,
    });
    made.await.map_err(|error| error.to_string())
}

/// Has Codex use these skills or leave them out, each as it is given, as the plugins of Model context do:
/// its settings are its own to write. Answers those it switched, and those it would not and why. One that is
/// so already is neither.
pub async fn switch_codex(
    of: &Where,
    skills: &[(String, bool)],
) -> Result<(Vec<String>, Vec<Left>), String> {
    use crate::plugins::{manage, Action};
    if skills.is_empty() {
        return Ok((vec![], vec![]));
    }
    let places = of.app.state::<Places>();
    let files = files(of, &places, false).await?;
    // The accounts that keep to themselves have settings of their own, and all others the same.
    let apart = |root: &&Root| root.agent == Agent::Codex && !root.linked && root.account.is_some();
    let apart: Vec<&Root> = files.roots.iter().filter(apart).collect();
    let own = of.connections().into_iter();
    let own = own.filter(|(agent, _)| *agent == Agent::Codex);
    let mut own = own
        .map(|(_, id)| id)
        .filter(|id| !apart.iter().any(|root| root.account.as_ref() == Some(id)));
    let shared = own.next();
    let (mut switched, mut left) = (Vec::new(), Vec::new());
    let computer = of.fleet()["environments"].as_array().and_then(|all| {
        let own = all.iter().find(|own| own["id"] == of.id.as_str())?;
        Some(own["computerId"].clone())
    });
    for (path, on) in skills {
        let root = apart
            .iter()
            .find(|root| super::uses::within(path, &root.path).is_some());
        let account = root.map_or(shared.clone(), |root| root.account.clone());
        if files.has_codex(path, account.as_ref()) == Some(*on) {
            continue;
        }
        let Some(account) = account else {
            left.push(Left {
                path: path.clone(),
                why: "No Codex account is connected there.".into(),
            });
            continue;
        };
        let named = match of.wsl {
            None if cfg!(windows) => path.replace('/', "\\"),
            _ => path.clone(),
        };
        let action = Action::Skill {
            path: named,
            enabled: *on,
        };
        // Codex knows a project's skills from that project alone.
        let file = files.found.files.iter().find(|file| file.path == *path);
        let project = file.and_then(|file| Some(&files.found.projects[file.project?]));
        let location = project
            .zip(computer.as_ref())
            .and_then(|(project, computer)| {
                let place = serde_json::json!({
                    "computerId": computer, "environmentId": of.id, "path": project.path,
                });
                serde_json::from_value(place).ok()
            });
        let provider = "codex".to_owned();
        let done = manage(of.app.clone(), provider, account, None, location, action);
        match in_time(done).await.and_then(|done| done) {
            Ok(_) => switched.push(path.clone()),
            Err(why) => left.push(Left {
                path: path.clone(),
                why,
            }),
        }
    }
    places.of(&of.id).is_changed();
    Ok((switched, left))
}

/// What an overview of these files is made of, but for what Claude Code says and its sessions.
pub fn made<'a>(files: &'a Files, tallies: &'a Tallies, ledger: &'a Ledger) -> Made<'a> {
    Made {
        found: &files.found,
        told: &files.told,
        keys: &files.keys,
        tallies,
        chats: ledger.chats.iter().collect(),
        switches: &files.switches,
        accounts: &files.accounts_switches,
        listed: None,
        built_in: None,
        counted: ledger.counted,
        tracked: &files.tracked,
        began: HashMap::new(),
        now: now(),
    }
}

fn overview(
    files: &Files,
    tallies: &Tallies,
    ledger: &Ledger,
    place: &Place,
    id: &str,
) -> Overview {
    let said = lock(&place.said).as_ref().map(|said| said.skills.clone());
    let made = Made {
        listed: said.as_ref().map(|said| said.as_slice()),
        built_in: ledger.built_in.get(id),
        began: began(files, ledger, id),
        ..made(files, tallies, ledger)
    };
    made.overview()
}

/// One file with all that is known of it.
pub async fn open(of: &Where, path: &str) -> Result<super::opened::Opened, String> {
    let places = of.app.state::<Places>();
    let files = files(of, &places, false).await?;
    let ledger = places.ledger_of(of).await?;
    let (own, place) = (of.clone(), places.of(&of.id));
    let (all, known, path) = (files.clone(), ledger.clone(), path.to_owned());
    let opened = spawn_blocking(move || {
        let told = told_of(&own, &all, &known, &place);
        super::opened::open(&all, &told.0, &known, &told.1, &path)
    });
    let (opened, asks) = opened.await.map_err(|error| error.to_string())??;
    let Some((project, within)) = asks else {
        return Ok(opened);
    };
    let answer = in_time(super::opened::log(&of.place(), &project, &within)).await;
    Ok(super::opened::with_commits(
        opened,
        &answer.unwrap_or_default(),
    ))
}

/// What `work` makes of the files of an environment and of all that is told of them, which it changes nothing of.
pub async fn with<T: Send + 'static>(
    of: &Where,
    work: impl FnOnce(&Files, &Ledger, &Overview, &Where) -> T + Send + 'static,
) -> Result<T, String> {
    let places = of.app.state::<Places>();
    let files = files(of, &places, false).await?;
    let (own, ledger) = (of.clone(), places.ledger_of(of).await?);
    let place = places.of(&of.id);
    let done = spawn_blocking(move || {
        let told = told_of(&own, &files, &ledger, &place);
        work(&files, &ledger, &told.1, &own)
    });
    done.await.map_err(|error| error.to_string())
}

/// The turn of whoever changes the files of an environment, one after another: a change of several steps keeps it, so
/// that nobody takes half of it back.
pub struct Turn {
    of: Where,
    _own: tokio::sync::OwnedMutexGuard<()>,
}

impl Turn {
    pub async fn new(of: &Where) -> Self {
        let place = of.app.state::<Places>().of(&of.id);
        Self {
            of: of.clone(),
            _own: place.changes.clone().lock_owned().await,
        }
    }

    /// What `work` makes of what the app itself keeps of the environment, for which its files are not looked through.
    pub async fn apart<T: Send + 'static>(
        &self,
        work: impl FnOnce(&str, &Path) -> T + Send + 'static,
    ) -> Result<T, String> {
        let own = self.of.clone();
        let done = spawn_blocking(move || work(&own.id, &own.data));
        done.await.map_err(|error| error.to_string())
    }

    /// Makes a change of the files, and has the next look see it.
    pub async fn change<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Files, &str, &Path) -> T + Send + 'static,
    ) -> Result<T, String> {
        let places = self.of.app.state::<Places>();
        let files = files(&self.of, &places, false).await?;
        let own = self.of.clone();
        let done = spawn_blocking(move || {
            let _turn = crate::memories::files::turn();
            work(&files, &own.id, &own.data)
        });
        let done = done.await.map_err(|error| error.to_string());
        places.of(&self.of.id).is_changed();
        done
    }
}

/// The same in a turn of its own.
pub async fn apart<T: Send + 'static>(
    of: &Where,
    work: impl FnOnce(&str, &Path) -> T + Send + 'static,
) -> Result<T, String> {
    Turn::new(of).await.apart(work).await
}

pub async fn change<T: Send + 'static>(
    of: &Where,
    work: impl FnOnce(&Files, &str, &Path) -> T + Send + 'static,
) -> Result<T, String> {
    Turn::new(of).await.change(work).await
}

/// Reads what was saved since the last time, unless that is under way or was a moment ago.
pub fn follow(of: &Where, again: bool) {
    let places = of.app.state::<Places>();
    {
        let mut reads = lock(&places.reads);
        let rests = reads
            .last
            .get(&of.id)
            .is_some_and(|last| last.elapsed() < RESTS);
        if reads.now || rests && !again {
            return;
        }
        reads.now = true;
        places.progress.of.store(0, Ordering::Relaxed);
    }
    let of = of.clone();
    crate::runtime::spawn(async move {
        let places = of.app.state::<Places>();
        let files = reads(&of, &places).await;
        {
            let mut reads = lock(&places.reads);
            reads.now = false;
            reads.last.insert(of.id.clone(), Instant::now());
        }
        if let Some(files) = files {
            asks(&of, &files).await;
        }
    });
}

/// Changes the ledger away from whoever reads it, which gets it whole.
async fn changes(of: &Where, change: impl FnOnce(&mut Ledger) + Send + 'static) -> Option<()> {
    let own = of.clone();
    let changed = spawn_blocking(move || {
        let places = own.app.state::<Places>();
        let _turn = lock(&places.writes);
        let mut ledger = (*places.ledger(&own.data)).clone();
        change(&mut ledger);
        // One that cannot be kept is made again by the next start.
        let _ = ledger.save(&own.data);
        *lock(&places.ledger) = Some(Arc::new(ledger.anew()));
    });
    changed.await.ok()
}

/// Reads the chats that were saved since, then what the projects they worked in began with.
async fn reads(of: &Where, places: &Places) -> Option<Arc<Files>> {
    let own = of.clone();
    let folders = |ledger: &Ledger, id: &str| {
        let own = worked(ledger, id)
            .into_iter()
            .map(|own| (own.folder, own.main));
        own.collect::<HashSet<_>>()
    };
    let read = spawn_blocking(move || {
        let places = own.app.state::<Places>();
        if !places.swept.swap(true, Ordering::Relaxed) {
            super::change::forget_old(&own.data);
        }
        let ledger = places.ledger(&own.data);
        (ledger.is_behind(&own.data), folders(&ledger, &own.id))
    });
    let (behind, before) = read.await.ok()?;
    let mut elsewhere = false;
    if behind {
        let own = of.clone();
        changes(of, move |ledger| {
            let places = own.app.state::<Places>();
            ledger.follow(&own.data, &own.fleet(), &places.progress);
        })
        .await?;
        elsewhere = folders(&*places.ledger_of(of).await.ok()?, &of.id) != before;
    }
    // Chats that worked where none had before may bring another project.
    let known = lock(&places.of(&of.id).files).clone();
    let files = match known.filter(|_| !elsewhere) {
        Some(files) => files,
        None => files(of, places, elsewhere).await.ok()?,
    };
    let (id, known, ledger) = (
        of.id.clone(),
        files.clone(),
        places.ledger_of(of).await.ok()?,
    );
    let news = spawn_blocking(move || {
        let mains = ledger.mains.get(&id);
        let checkouts = known.found.checkouts.iter();
        let checkouts = checkouts
            .filter(|(folder, main)| mains.and_then(|mains| mains.get(*folder)) != Some(*main));
        let checkouts: Vec<_> = checkouts
            .map(|(folder, main)| (folder.clone(), main.clone()))
            .collect();
        (checkouts, sessions(&known, ledger.began.get(&id)))
    });
    let (checkouts, sessions) = news.await.ok()?;
    if !checkouts.is_empty() || !sessions.is_empty() {
        let id = of.id.clone();
        changes(of, move |ledger| {
            for (folder, main) in &checkouts {
                ledger.is_of(&id, folder, main);
            }
            ledger.began.entry(id).or_default().extend(sessions);
            ledger.changed = true;
        })
        .await?;
    }
    Some(files)
}

/// What the newest sessions of each project began with, those that are not `known` yet.
fn sessions(
    files: &Files,
    known: Option<&BTreeMap<String, Option<Began>>>,
) -> Vec<(String, Option<Began>)> {
    let ground = &files.ground;
    let mut newest: Vec<(String, Agent)> = Vec::new();
    for root in &files.roots {
        match root.agent {
            Agent::Claude => {
                let folder = format!("{}/projects", root.path);
                let mut by_key: HashMap<String, usize> = HashMap::new();
                for (at, project) in files
                    .found
                    .projects
                    .iter()
                    .enumerate()
                    .filter(|(_, own)| own.chats > 0)
                {
                    for folder in project.folders.iter().chain([&project.path]) {
                        by_key.insert(ground.plain(&super::kinds::project_key(folder)), at);
                    }
                }
                let mut of: HashMap<Option<usize>, Vec<(i64, String)>> = HashMap::new();
                for own in ground.folders(&folder) {
                    let key = ground.plain(super::kinds::file_name(&own));
                    let alone = key.contains("-standalone-") || key.ends_with("-chat-runtime");
                    let project = by_key.get(&key).copied();
                    if project.is_none() && !alone {
                        continue;
                    }
                    for file in ground.list(&own) {
                        let path = format!("{own}/{}", file.name);
                        if !file.is_folder && file.name.ends_with(".jsonl") {
                            let written = ground.stamp(&path).map_or(0, |stamp| stamp.modified);
                            of.entry(project).or_default().push((written, path));
                        }
                    }
                }
                for mut own in of.into_values() {
                    own.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
                    // One nobody answered in tells nothing, so that a few more are looked at.
                    newest.extend(
                        own.into_iter()
                            .take(SESSIONS * 2)
                            .map(|(_, path)| (path, Agent::Claude)),
                    );
                }
            }
            Agent::Codex => {
                let mut threads: Vec<String> = Vec::new();
                let mut folders = vec![format!("{}/sessions", root.path)];
                // Its folders are called by the day, the year first.
                while let Some(folder) = folders.pop().filter(|_| threads.len() < THREADS) {
                    let own = ground.list(&folder);
                    let named = own
                        .iter()
                        .rev()
                        .filter(|own| !own.is_folder && own.name.ends_with(".jsonl"));
                    threads.extend(named.map(|own| format!("{folder}/{}", own.name)));
                    folders.extend(
                        own.iter()
                            .filter(|own| own.is_folder)
                            .map(|own| format!("{folder}/{}", own.name)),
                    );
                }
                newest.extend(
                    threads
                        .into_iter()
                        .take(THREADS)
                        .map(|path| (path, Agent::Codex)),
                );
            }
        }
    }
    let is_known = |path: &String| known.is_some_and(|known| known.contains_key(path));
    let unread: Vec<_> = newest
        .into_iter()
        .filter(|(path, _)| !is_known(path))
        .collect();
    let read = crate::light::each(&unread, |(path, agent)| {
        starts::read(&ground.here(path)?, *agent)
    });
    let read = unread.into_iter().zip(read).filter(|((path, _), own)| {
        // One that runs may be answered yet.
        let stamp = ground.stamp(path);
        own.is_some() || stamp.is_some_and(|stamp| now() - stamp.modified > 60 * 60)
    });
    read.map(|((path, _), own)| (path, own)).collect()
}

/// Asks Claude Code which skills it lists, where that may be another answer than the last.
async fn asks(of: &Where, files: &Files) {
    // A check with a computer of its own has none of its user's accounts asked.
    if cfg!(test) && of.app.try_state::<Home>().is_some() {
        return;
    }
    let places = of.app.state::<Places>();
    let place = places.of(&of.id);
    let skills = files
        .found
        .files
        .iter()
        .filter(|file| file.kind == Kind::Skill && file.agent == Agent::Claude);
    let mut now: Vec<String> = skills
        .filter_map(|file| {
            let told = files.told.get(&file.path)?;
            (file.of != Of::Agent && file.project.is_none())
                .then(|| format!("{}{}", file.path, told.version()))
        })
        .collect();
    now.sort();
    now.push(files.found.settings.to_string());
    let now = {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        now.hash(&mut hash);
        hash.finish()
    };
    let known = lock(&place.said)
        .as_ref()
        .is_some_and(|said| said.of == now && said.at.elapsed() < LISTS);
    if known {
        return;
    }
    for (agent, id) in of.connections() {
        let Ok(profile) =
            profiles::resolve(&of.app, "claude", Some(&id)).and_then(|own| match agent {
                Agent::Claude if own.shared_error.is_none() => Ok(own),
                _ => Err(String::new()),
            })
        else {
            continue;
        };
        let (app, wsl) = (of.app.clone(), of.wsl.clone());
        let answer = profiles::scope(profile, async move {
            let exe = crate::providers::resolve("claude").await?;
            let folder = match &wsl {
                Some(distribution) => {
                    let profile = profiles::current();
                    let (_, _, _, runtime) =
                        crate::context::wsl_paths(distribution, &profile, "claude").await?;
                    format!("{runtime}/usage")
                }
                None => {
                    let own = app
                        .path()
                        .app_local_data_dir()
                        .map_err(|_| "Cannot locate app data")?;
                    let own = own.join("usage-runtime");
                    std::fs::create_dir_all(&own).map_err(|_| "Cannot prepare the question")?;
                    own.to_string_lossy().into_owned()
                }
            };
            lists::ask(&exe, &folder).await
        })
        .await;
        if let Ok(skills) = answer {
            if !skills.is_empty() {
                keeps_built_in(of, files, &skills).await;
                *lock(&place.said) = Some(Said {
                    at: Instant::now(),
                    of: now,
                    skills: Arc::new(skills),
                });
                return;
            }
        }
    }
}

/// Keeps what Claude Code says those of its skills take that come with it, for when they are off.
async fn keeps_built_in(of: &Where, files: &Files, skills: &[Listed]) {
    let named = files.switches.skills();
    let own = skills.iter().filter(|own| {
        let is_switched = named
            .iter()
            .any(|name| super::keys::skill(name) == super::keys::skill(&own.name));
        own.source == "built-in" && !is_switched
    });
    let own: Vec<(String, u64)> = own.map(|own| (own.name.clone(), own.tokens)).collect();
    let places = of.app.state::<Places>();
    let Ok(ledger) = places.ledger_of(of).await else {
        return;
    };
    let known = ledger.built_in.get(&of.id);
    let is_known =
        |(name, tokens): &(String, u64)| known.and_then(|known| known.get(name)) == Some(tokens);
    if own.iter().all(is_known) {
        return;
    }
    let id = of.id.clone();
    let _ = changes(of, move |ledger| {
        ledger.built_in.entry(id).or_default().extend(own);
        ledger.changed = true;
    })
    .await;
}

#[cfg(test)]
impl Places {
    /// Whether the chats are read now.
    pub fn is_reading(&self) -> bool {
        lock(&self.reads).now
    }
}
