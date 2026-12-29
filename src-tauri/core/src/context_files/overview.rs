//! All an environment tells its agents, put together: each file with its size, when it loads, how it was
//! used, who wrote it and what is the matter with it, and what a chat of each project begins with.
use super::{
    found::{File, Found, Of},
    globs::Globs,
    keys::{self, Keys},
    kinds::{file_name, Agent, Kind, Loads},
    ledger::{Began, Kept},
    lists::Listed,
    starts::middle,
    switches::{Off, Skill, Switches},
    tally::{in_project, Rules, Tallies, Tally, Used},
    told::Told,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

const DAY: i64 = 24 * 60 * 60;
/// How old a file is before it is told of that nobody read it.
const YOUNG: i64 = 14 * DAY;
/// Claude Code reads so many lines, or bytes, of the list of a project's memories.
pub const LIST_LINES: u64 = 200;
pub const LIST_BYTES: u64 = 25_000;
/// How full such a list is when that is told.
const NEAR: f64 = 0.8;
/// From how many characters on Claude Code warns of instructions.
const LARGE: u64 = 40_000;
/// The tokens of a file an agent reads at once.
const AT_ONCE: u64 = 25_000;
/// The bytes Codex reads of the instructions of a project, unless its settings say otherwise.
const CODEX_BYTES: u64 = 32 * 1024;

/// What is the matter with a file.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Flag {
    /// Nobody has read it, and it had the time.
    Never,
    /// A skill nobody has used.
    Unused,
    /// A memory its list leads to by no way.
    Lost,
    /// It names files that are not there.
    Dead,
    /// More than an agent reads at once.
    Long,
    /// Instructions so large that Claude Code warns of them.
    Large,
    /// A list its agent soon reads no longer whole, and one it already does not.
    Near,
    Cut,
    /// A rule for files the project has not.
    Nowhere,
    /// Another file says the very same.
    Same,
}

/// The chat that wrote a file last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Writer {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// As the environment names it. A skill that comes with its agent has none.
    pub path: String,
    pub kind: Kind,
    pub agent: Agent,
    pub of: Of,
    pub name: String,
    /// Which of the projects it is for, none for one of all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<usize>,
    /// The folder it is about, where that is one within its project, or one around several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
    /// The account that keeps it to itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub loads: Loads,
    /// How many tokens all of it takes.
    pub tokens: u64,
    /// What it takes of every start: a skill's name and what it is for, while that is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listed: Option<u64>,
    /// The same of one that is listed by its name alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<u64>,
    pub bytes: u64,
    pub lines: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// Its agents begin without it, or with its name alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<Off>,
    pub used: Used,
    /// When it was written last, in seconds since 1970.
    pub changed: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub writer: Option<Writer>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<Flag>,
    /// The files a rule is for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// The memories of its folder a memory leads to, by their places among all files.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub leads: Vec<usize>,
    /// Which version of it this is.
    pub version: String,
}

/// What a chat of a project begins with, in tokens.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    /// The agent itself, its tools and what this app adds, as measured in one of its last sessions, or
    /// in those of the other projects. None where no session tells.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<u64>,
    pub skills: u64,
    pub instructions: u64,
    pub lists: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub name: String,
    pub path: String,
    /// The folders its chats worked in, among them its worktrees.
    pub folders: Vec<String>,
    pub there: bool,
    pub git: bool,
    pub claude: Used,
    pub codex: Used,
    /// What a chat of each agent begins with, where any was held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_start: Option<Start>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_start: Option<Start>,
}

/// The memories of a project that is gone.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gone {
    pub path: String,
    /// What tells all its folder holds from anything else it might.
    pub version: String,
    /// The project's folder, or the key Claude Code gave it where nothing else is known of it.
    pub of: String,
    pub files: usize,
    /// How many files lie with them that are none, which go too.
    pub others: usize,
    pub tokens: u64,
    /// How many of them say the same as one of a project that is there.
    pub same: usize,
    /// When any of them was written last.
    pub changed: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub items: Vec<Item>,
    pub projects: Vec<Place>,
    /// Chats without a folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nowhere: Option<Box<Place>>,
    pub gone: Vec<Gone>,
    /// Since when chats are known, in seconds since 1970.
    pub since: i64,
    /// All chats there were have been read once: until then nobody can tell what is not used.
    pub counted: bool,
}

/// Everything an overview is made of.
pub struct Made<'a> {
    pub found: &'a Found,
    pub told: &'a HashMap<String, Told>,
    pub keys: &'a Keys,
    pub tallies: &'a Tallies,
    /// The chats, in the order the tallies count them by.
    pub chats: Vec<(&'a String, &'a Kept)>,
    pub switches: &'a Switches,
    /// Those of the accounts that keep their files to themselves.
    pub accounts: &'a HashMap<String, Switches>,
    /// Whether every chat there was has been read.
    pub counted: bool,
    /// The skills Claude Code itself says it lists, none before it was asked.
    pub listed: Option<&'a [Listed]>,
    /// Those that come with it, with what it last said each takes: it says nothing of one that is off.
    pub built_in: Option<&'a BTreeMap<String, u64>>,
    /// The files of each project, by its place among them, where its repository names them.
    pub tracked: &'a HashMap<usize, Vec<String>>,
    /// What the newest sessions of each project and agent began with, none for chats without a folder.
    pub began: HashMap<(Option<usize>, bool), Vec<Began>>,
    pub now: i64,
}

/// The rules of each project that load with files.
pub fn rules(found: &Found, told: &HashMap<String, Told>, keys: &Keys) -> HashMap<usize, Rules> {
    let mut rules: HashMap<usize, Rules> = HashMap::new();
    let general: Vec<&File> = found
        .files
        .iter()
        .filter(|file| file.kind == Kind::Rule)
        .collect();
    for (at, _) in found.projects.iter().enumerate() {
        // Those of its user are for every project.
        for file in general
            .iter()
            .filter(|file| file.project.is_none_or(|own| own == at))
        {
            let globs = told
                .get(&file.path)
                .and_then(|told| Globs::new(&told.paths));
            if let Some(globs) = globs {
                rules
                    .entry(at)
                    .or_default()
                    .push((keys.of(&file.path), globs));
            }
        }
    }
    // The instructions of a folder within come with what lies there.
    for file in found
        .files
        .iter()
        .filter(|file| file.kind == Kind::Instructions && file.agent == Agent::Claude)
    {
        let (Some(project), Some(within)) = (file.project, &file.within) else {
            continue;
        };
        if let Some(globs) = Globs::new(&[format!("{}/**", escaped(within))]) {
            rules
                .entry(project)
                .or_default()
                .push((keys.of(&file.path), globs));
        }
    }
    rules
}

/// Whether a rule is for certain files, and for none of these.
pub fn is_for_none(told: &Told, files: &[String]) -> bool {
    let globs = Globs::new(&told.paths);
    globs.is_some_and(|globs| !files.iter().any(|path| globs.has(path)))
}

/// A folder's name in a pattern that means that name alone.
fn escaped(folder: &str) -> String {
    folder
        .chars()
        .map(|c| if "*?[]{}".contains(c) { '?' } else { c })
        .collect()
}

/// When a file reaches a model.
fn loads(file: &File, told: &Told) -> Loads {
    match file.kind {
        Kind::Instructions if file.within.is_some() && file.project.is_some() => match file.agent {
            Agent::Claude => Loads::Touch,
            Agent::Codex => Loads::Look,
        },
        Kind::Rule if !told.paths.is_empty() => Loads::Touch,
        // The list of a sub-agent is read as that begins, and by no chat.
        Kind::List if is_sub_agents(&file.path) => Loads::Look,
        Kind::Instructions | Kind::Rule | Kind::List => Loads::Start,
        Kind::Memory => Loads::Look,
        Kind::Skill => Loads::Use,
    }
}

/// What it is called: a rule by its place among the rules, instructions by their place in the project.
pub fn name(file: &File, told: &Told) -> String {
    let own = file_name(&file.path);
    let stem = own.rsplit_once('.').map_or(own, |(stem, _)| stem);
    match file.kind {
        Kind::Instructions => match (&file.within, file.project) {
            (Some(within), Some(_)) => format!("{within}/{own}"),
            // A project may have one beside its folder's own.
            (_, project)
                if file.path.ends_with(&format!("/.claude/{own}")) && project.is_some() =>
            {
                format!(".claude/{own}")
            }
            _ => own.to_owned(),
        },
        Kind::List => own.to_owned(),
        Kind::Rule => {
            let after = file
                .path
                .rsplit_once("/rules/")
                .map_or(own, |(_, rest)| rest);
            after
                .rsplit_once('.')
                .map_or(after, |(stem, _)| stem)
                .to_owned()
        }
        Kind::Memory => stem.to_owned(),
        Kind::Skill => {
            let folder = file.path.rsplit('/').nth(1).unwrap_or(stem);
            told.name.clone().unwrap_or_else(|| folder.to_owned())
        }
    }
}

/// Where the memories of a folder lead: which of them its list names, by itself or through another.
struct Ways {
    reached: HashSet<String>,
    there: HashSet<String>,
}

/// Whether a memory, or a list of them, is one a sub-agent of Claude's keeps.
fn is_sub_agents(path: &str) -> bool {
    let folder = crate::memories::folder_of(path);
    folder.is_some_and(|own| file_name(own).starts_with("agent-memory"))
}

/// The folder of the list that names the memory at `path`: each sub-agent has one of its own.
pub fn list_folder(path: &str) -> Option<&str> {
    let folder = crate::memories::folder_of(path)?;
    let rest = &path[folder.len() + 1..];
    let agents = file_name(folder)
        .to_ascii_lowercase()
        .starts_with("agent-memory");
    let own = rest.split_once('/').filter(|_| agents);
    Some(match own {
        Some((agent, _)) => &path[..folder.len() + 1 + agent.len()],
        None => folder,
    })
}

/// The folder of its list a memory lies in, and what it is called within that.
fn memory_of(path: &str) -> Option<(&str, &str)> {
    let folder = list_folder(path)?;
    Some((folder, &path[folder.len() + 1..]))
}

/// The memory a link of the one called `from` means, as `there` calls those of its folder: one beside it, one
/// from the folder down, or by its name alone wherever it lies.
pub fn leads_to(link: &str, from: &str, there: &HashSet<String>) -> Option<String> {
    let link = link.to_lowercase();
    let beside = from.rsplit_once('/').map_or("", |(folder, _)| folder);
    let whole = |folder: &str| {
        let mut parts: Vec<&str> = Vec::new();
        for part in folder.split('/').chain(link.split('/')) {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()),
                part => parts.push(part),
            }
        }
        parts.join("/")
    };
    let mut named = [whole(beside), whole("")]
        .into_iter()
        .flat_map(|own| [format!("{own}.md"), own]);
    if let Some(own) = named.find(|own| there.contains(own)) {
        return Some(own);
    }
    let name = format!("{}.md", link.trim_end_matches(".md"));
    let mut alone = there
        .iter()
        .filter(|own| !link.contains('/') && file_name(own) == name);
    alone.next().filter(|_| alone.next().is_none()).cloned()
}

/// Those of the memories `there` that the text of the one called `from` leads to.
pub(crate) fn led_to(text: &str, from: &str, there: &HashSet<String>) -> HashSet<String> {
    let links = super::told::links(super::told::parted(text).1);
    let own = links.iter().filter_map(|link| leads_to(link, from, there));
    own.collect()
}

/// `empty` are the files that say nothing: they are there, and nothing of them leads on.
fn ways(files: &[File], empty: &[File], told: &HashMap<String, Told>) -> HashMap<String, Ways> {
    let mut folders: HashMap<String, Vec<(String, &Told, bool)>> = HashMap::new();
    for file in files.iter().filter(|file| file.agent == Agent::Claude) {
        let own = told.get(&file.path).zip(memory_of(&file.path));
        if let Some((told, (folder, name))) = own {
            let list = file.kind == Kind::List;
            let entry = folders.entry(folder.to_owned()).or_default();
            entry.push((name.to_lowercase(), told, list));
        }
    }
    let ways = folders.into_iter().map(|(folder, files)| {
        let mut there: HashSet<String> = files.iter().map(|(name, ..)| name.clone()).collect();
        let empty = empty.iter().filter_map(|file| memory_of(&file.path));
        there.extend(
            empty
                .filter(|own| own.0 == folder)
                .map(|own| own.1.to_lowercase()),
        );
        let links: HashMap<&str, &Vec<String>> = files
            .iter()
            .map(|(name, told, _)| (name.as_str(), &told.links))
            .collect();
        let mut reached: HashSet<String> = HashSet::new();
        let mut next: Vec<String> = files
            .iter()
            .filter(|(.., list)| *list)
            .map(|own| own.0.clone())
            .collect();
        while let Some(name) = next.pop() {
            for link in links.get(name.as_str()).into_iter().copied().flatten() {
                if let Some(own) = leads_to(link, &name, &there) {
                    if reached.insert(own.clone()) {
                        next.push(own);
                    }
                }
            }
        }
        (folder, Ways { reached, there })
    });
    ways.collect()
}

/// Notes which memories lead to which others of their folder. A list of them leads to all, which says nothing.
fn joined(items: &mut [Item], told: &HashMap<String, Told>) {
    let mut folders: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for (at, item) in items.iter().enumerate() {
        if let Some((folder, name)) = memory_of(&item.path).filter(|_| item.kind == Kind::Memory) {
            let folder = folders.entry(folder.to_owned()).or_default();
            folder.insert(name.to_lowercase(), at);
        }
    }
    for places in folders.into_values() {
        let there: HashSet<String> = places.keys().cloned().collect();
        for (name, at) in &places {
            let links = told.get(&items[*at].path).map(|told| &told.links);
            let links = links.into_iter().flatten();
            let links = links.filter_map(|link| leads_to(link, name, &there));
            let mut leads: Vec<usize> = links.filter_map(|to| places.get(&to).copied()).collect();
            leads.retain(|to| to != at);
            leads.sort_unstable();
            leads.dedup();
            items[*at].leads = leads;
        }
    }
}

/// The links of the memory at `path`, or of a list of them, that lead to none of those `there`. A name that is
/// no memory's may be that of a file elsewhere, which only a path tells.
pub fn dead<'a>(told: &'a Told, path: &str, there: &HashSet<String>) -> Vec<&'a String> {
    let from = memory_of(path).map_or(String::new(), |(_, name)| name.to_lowercase());
    let own = told
        .links
        .iter()
        .filter(|link| !link.contains('/') || link.starts_with("./"));
    own.filter(|link| leads_to(link, &from, there).is_none())
        .collect()
}

impl Made<'_> {
    pub fn overview(&self) -> Overview {
        let ways = ways(&self.found.files, &self.found.empty, self.told);
        let mut same: HashMap<[u8; 12], usize> = HashMap::new();
        for file in &self.found.files {
            if let Some(told) = self.told.get(&file.path).filter(|told| told.bytes > 0) {
                *same.entry(told.hash).or_default() += 1;
            }
        }
        let mut items: Vec<Item> = Vec::with_capacity(self.found.files.len());
        for file in &self.found.files {
            if let Some(told) = self.told.get(&file.path) {
                items.push(self.item(file, told, &ways, &same));
            }
        }
        self.lists(&mut items);
        joined(&mut items, self.told);
        let projects = self.found.projects.iter().enumerate();
        let mut projects: Vec<Place> = projects
            .map(|(at, own)| Place {
                name: own.name.clone(),
                path: own.path.clone(),
                folders: own.folders.clone(),
                there: own.there,
                git: own.git,
                claude: self.used(Some(at), true),
                codex: self.used(Some(at), false),
                claude_start: None,
                codex_start: None,
            })
            .collect();
        let mut nowhere = Place {
            name: String::new(),
            path: String::new(),
            folders: vec![],
            there: true,
            git: false,
            claude: self.used(None, true),
            codex: self.used(None, false),
            claude_start: None,
            codex_start: None,
        };
        for claude in [true, false] {
            let agents: HashMap<Option<usize>, u64> = self.agents(claude);
            // A project without a session of its own begins with about what the others do.
            let usual = middle_of(agents.values().copied().collect());
            let start = |at: Option<usize>, used: &Used| {
                let agent = agents.get(&at).copied().or(usual);
                let start = self.start(&items, at, claude, agent);
                let held = used.chats > 0 || agents.contains_key(&at);
                held.then_some(start)
            };
            for (at, place) in projects.iter_mut().enumerate().filter(|(_, own)| own.there) {
                match claude {
                    true => place.claude_start = start(Some(at), &place.claude),
                    false => place.codex_start = start(Some(at), &place.codex),
                }
            }
            match claude {
                true => nowhere.claude_start = start(None, &nowhere.claude),
                false => nowhere.codex_start = start(None, &nowhere.codex),
            }
        }
        let any = nowhere.claude.chats + nowhere.codex.chats > 0;
        Overview {
            gone: self.gone(&same),
            nowhere: any.then(|| Box::new(nowhere)),
            since: self.tallies.since,
            counted: self.counted,
            items,
            projects,
        }
    }

    fn used(&self, at: Option<usize>, claude: bool) -> Used {
        self.tallies
            .projects
            .get(&(at, claude))
            .map(Tally::used)
            .unwrap_or_default()
    }

    /// The chats that began with a file since it was there, for one every chat of its place has.
    fn began_with(&self, file: &File, from: i64) -> Tally {
        let claude = file.agent == Agent::Claude;
        let mut own = Tally::default();
        // Which account a chat ran by is not counted: nobody says of one that keeps to itself how many had it.
        if file.account.is_some() {
            return own;
        }
        for ((project, agent), tally) in &self.tallies.projects {
            let is_for = match (file.project, &file.within) {
                (Some(at), _) => *project == Some(at),
                (None, Some(around)) => project
                    .is_some_and(|at| in_project(&self.found.projects[at].path, around).is_some()),
                (None, None) => true,
            };
            if *agent == claude && is_for {
                for by in tally.since(from) {
                    own.add(by.chat, by.last, self.now);
                }
            }
        }
        own
    }

    /// The same since the file was made, as far as that is known.
    pub fn tally_of(&self, file: &File, loads: Loads) -> Tally {
        let own = self.tallies.files.get(&self.keys.of(&file.path));
        let mut wrote = own.into_iter().flat_map(|own| &own.wrote);
        let fresh = wrote
            .find(|change| change.own.fresh)
            .map(|change| change.own.at);
        self.tally(file, loads, fresh.unwrap_or(0))
    }

    /// What tells the uses of a file: of a skill by its name, of the others by where they lie.
    pub fn tally(&self, file: &File, loads: Loads, from: i64) -> Tally {
        let own = self.tallies.files.get(&self.keys.of(&file.path));
        let wrote = own.map(|own| own.wrote.clone()).unwrap_or_default();
        let mut tally = match (loads, file.kind) {
            (_, Kind::Skill) => {
                let told = self.told.get(&file.path);
                let folder = file.path.rsplit('/').nth(1).unwrap_or_default();
                let named = told.and_then(|told| told.name.as_deref());
                let named = Skill::named(&file.of, named.unwrap_or(folder));
                let folder = Skill::named(&file.of, folder);
                let is_other =
                    self.is_other(&file.path, file.agent, file.account.as_ref(), &folder);
                let mut names = vec![named.as_str()];
                names.extend((!is_other).then_some(folder.as_str()));
                self.skill(&names, file)
            }
            (Loads::Start, _) => self.began_with(file, from),
            _ => own.cloned().unwrap_or_default(),
        };
        tally.wrote = wrote;
        tally
    }

    /// The uses of the skill of these names. One of a project is used by its own chats, and one of its
    /// user by those of no project that has one of that name.
    pub fn skill(&self, names: &[&str], file: &File) -> Tally {
        let claude = file.agent == Agent::Claude;
        let mut names: Vec<String> = names.iter().map(|name| keys::skill(name)).collect();
        names.dedup();
        let others = self
            .found
            .files
            .iter()
            .filter(|own| own.kind == Kind::Skill && own.agent == file.agent);
        let others = others.filter_map(|own| {
            let folder = own.path.rsplit('/').nth(1)?;
            let named = self.told.get(&own.path)?.name.as_deref().unwrap_or(folder);
            names.contains(&keys::skill(named)).then_some(own.project?)
        });
        let others: HashSet<usize> = others.collect();
        let mut tally = Tally::default();
        for name in names {
            let uses = self
                .tallies
                .skills
                .get(&(claude, name))
                .into_iter()
                .flatten();
            for (project, chat, at) in uses {
                let own = match file.project {
                    Some(own) => *project == Some(own),
                    None => project.is_none_or(|project| !others.contains(&project)),
                };
                if own {
                    tally.add(*chat, *at, self.now);
                }
            }
        }
        tally.by.sort_by_key(|own| std::cmp::Reverse(own.last));
        tally
    }

    fn item(
        &self,
        file: &File,
        told: &Told,
        ways: &HashMap<String, Ways>,
        same: &HashMap<[u8; 12], usize>,
    ) -> Item {
        let loads = loads(file, told);
        let own = self.tallies.files.get(&self.keys.of(&file.path));
        let wrote = own.map(|own| own.wrote.as_slice()).unwrap_or_default();
        let fresh = wrote
            .iter()
            .find(|change| change.own.fresh)
            .map(|change| change.own.at);
        let tally = self.tally(file, loads, fresh.unwrap_or(0));
        let used = tally.used();
        let last = wrote.last();
        let writer = last.and_then(|change| {
            let (id, kept) = self.chats.get(change.chat)?;
            let title = kept.chat.title.clone();
            kept.file.is_some().then(|| Writer {
                id: (*id).clone(),
                title,
            })
        });
        let changed = last.map_or(file.stamp.modified, |change| {
            change.own.at.max(match file.project {
                // The files of a repository are as old as their checkout.
                Some(at) if self.found.projects[at].git && file.kind != Kind::Memory => 0,
                _ => file.stamp.modified,
            })
        });
        let mut item = Item {
            path: file.path.clone(),
            kind: file.kind,
            agent: file.agent,
            of: file.of.clone(),
            name: name(file, told),
            project: file.project,
            within: file.within.clone(),
            account: file.account.clone(),
            loads,
            tokens: told.tokens,
            listed: (file.kind == Kind::Skill).then(|| listed(&file.path, told, file.agent)),
            named: None,
            bytes: told.bytes,
            lines: told.lines,
            about: told.about.clone(),
            off: None,
            used,
            changed,
            writer,
            flags: vec![],
            paths: told.paths.clone(),
            leads: vec![],
            version: told.version(),
        };
        self.switched(&mut item);
        item.flags = self.flags(file, told, &item, fresh, ways, same);
        item
    }

    /// Notes whether its agents begin without it, and what they do with its name alone.
    fn switched(&self, item: &mut Item) {
        item.off = self.off(item);
        let by_name = item.kind == Kind::Skill && item.off == Some(Off::Name);
        item.named = by_name.then(|| begins_named(&item.name));
    }

    /// Whether its agents begin without it, by the settings of the account it is of.
    fn off(&self, item: &Item) -> Option<Off> {
        let own = item.account.as_ref().and_then(|own| self.accounts.get(own));
        let account = item.account.as_ref();
        let is_other = |name: &str| self.is_other(&item.path, Agent::Claude, account, name);
        own.unwrap_or(self.switches).of(item, self.keys, &is_other)
    }

    /// Whether another skill than the one at `path` is called `name` itself: what a skill is called by its folder may
    /// be that, and means that one then.
    fn is_other(&self, path: &str, agent: Agent, account: Option<&String>, name: &str) -> bool {
        let name = keys::skill(name);
        let mut files = self.found.files.iter();
        files.any(|file| {
            (file.kind, file.agent) == (Kind::Skill, agent)
                && file.account.as_ref() == account
                && file.path != path
                && self.told.get(&file.path).is_some_and(|told| {
                    let own = Skill::named(&file.of, &self::name(file, told));
                    keys::skill(&own) == name
                })
        })
    }

    fn flags(
        &self,
        file: &File,
        told: &Told,
        item: &Item,
        fresh: Option<i64>,
        ways: &HashMap<String, Ways>,
        same: &HashMap<[u8; 12], usize>,
    ) -> Vec<Flag> {
        let mut flags = Vec::new();
        let mut is = |flag: Flag, own: bool| {
            if own {
                flags.push(flag);
            }
        };
        // Codex keeps its memories by itself: what of them is of use is its own to say.
        let codex = file.agent == Agent::Codex && file.kind == Kind::Memory;
        // One nobody is known to have written is as old as its file, and its uses are known for as long as chats are.
        let since = fresh.unwrap_or(file.stamp.modified);
        let old = self.now - since > YOUNG && self.now - self.tallies.since > YOUNG;
        let unread = self.counted && item.used.chats == 0 && !codex && item.off.is_none();
        let tracked = file.project.and_then(|at| self.tracked.get(&at));
        let nowhere = tracked.is_some_and(|tracked| is_for_none(told, tracked));
        let nowhere = nowhere && file.kind == Kind::Rule;
        is(Flag::Nowhere, nowhere);
        // A rule for no file has come to nobody for that.
        let looked = matches!(item.loads, Loads::Look | Loads::Touch) && !nowhere;
        is(
            Flag::Never,
            unread && old && looked && file.kind != Kind::Skill,
        );
        is(Flag::Unused, unread && file.kind == Kind::Skill);
        let memory = memory_of(&file.path).filter(|_| file.agent == Agent::Claude);
        if let Some((ways, name)) =
            memory.and_then(|(folder, name)| Some((ways.get(folder)?, name)))
        {
            let lost = file.kind == Kind::Memory && !ways.reached.contains(&name.to_lowercase());
            is(Flag::Lost, lost && item.project.is_some());
            let dead = dead(told, &file.path, &ways.there);
            is(Flag::Dead, !dead.is_empty());
        }
        is(
            Flag::Long,
            file.kind == Kind::Memory && told.tokens > AT_ONCE && !codex,
        );
        let instructions = matches!(file.kind, Kind::Instructions | Kind::Rule);
        let cut = file.kind == Kind::Instructions
            && file.agent == Agent::Codex
            && told.bytes > CODEX_BYTES
            && file.project.is_some();
        is(Flag::Large, instructions && told.chars >= LARGE && !cut);
        if file.kind == Kind::List && file.agent == Agent::Claude {
            let full =
                (told.lines as f64 / LIST_LINES as f64).max(told.bytes as f64 / LIST_BYTES as f64);
            is(Flag::Near, (NEAR..=1.).contains(&full));
            is(Flag::Cut, full > 1.);
        }
        is(Flag::Cut, cut);
        let twice =
            file.kind == Kind::Memory && same.get(&told.hash).is_some_and(|count| *count > 1);
        is(Flag::Same, twice && !codex);
        flags
    }

    /// Takes what Claude Code says it lists of its skills: what each takes, and those that come with it.
    fn lists(&self, items: &mut Vec<Item>) {
        for own in self.listed.into_iter().flatten() {
            let name = keys::skill(&own.name);
            let is_its = |item: &&mut Item| {
                (item.kind, item.agent) == (Kind::Skill, Agent::Claude)
                    && item.project.is_none()
                    && item.account.is_none()
            };
            let is_called = |item: &&mut Item| keys::skill(&Skill::of(item).name) == name;
            // It may know one by what its folder is called, where no other is called so itself.
            let by_folder = |item: &&mut Item| {
                let folder = item.path.rsplit('/').nth(1);
                let plugin = matches!(item.of, Of::Plugin(_));
                folder.is_some_and(|folder| !plugin && keys::skill(folder) == name)
            };
            let is_there = items.iter_mut().filter(is_its).any(|item| is_called(&item));
            let mut its = items.iter_mut().filter(is_its);
            let known = match is_there {
                true => its.find(is_called),
                false => its.find(by_folder),
            };
            if let Some(known) = known {
                // Of one it lists by its name alone it says what that takes.
                if known.off.is_none() {
                    known.listed = Some(own.tokens);
                }
                continue;
            }
            // Those of the folder it was asked in are none of the user's.
            if own.source == "built-in" {
                items.push(self.built_in(&own.name, Some(own.tokens)));
            }
        }
        // It says nothing of one that is off, which has no file to be found by either: it is there all the same,
        // to be switched on again.
        for name in self.switches.skills() {
            let is_there = |item: &Item| {
                let own = (item.kind, item.agent) == (Kind::Skill, Agent::Claude);
                own && item.account.is_none() && Switches::is_called(item, name)
            };
            if !items.iter().any(is_there) {
                items.push(self.built_in(name, None));
            }
        }
    }

    /// A skill that comes with Claude Code, which has no file, by its name and what it says that takes now.
    fn built_in(&self, name: &str, says: Option<u64>) -> Item {
        let file = File {
            path: String::new(),
            kind: Kind::Skill,
            agent: Agent::Claude,
            of: Of::Agent,
            project: None,
            account: None,
            within: None,
            stamp: super::ground::Stamp {
                here: Default::default(),
                bytes: 0,
                modified: 0,
                exact: 0,
            },
        };
        let used = self.skill(&[name], &file).used();
        let mut item = Item {
            path: format!("skill:{name}"),
            kind: Kind::Skill,
            agent: Agent::Claude,
            of: Of::Agent,
            name: name.to_owned(),
            project: None,
            within: None,
            account: None,
            loads: Loads::Use,
            tokens: 0,
            listed: None,
            named: None,
            bytes: 0,
            lines: 0,
            about: None,
            off: None,
            flags: vec![],
            used,
            changed: 0,
            writer: None,
            paths: vec![],
            leads: vec![],
            version: String::new(),
        };
        self.switched(&mut item);
        // One that was switched is dealt with, as those that have a file are.
        if item.used.chats == 0 && self.counted && item.off.is_none() {
            item.flags.push(Flag::Unused);
        }
        let before = self.built_in.and_then(|known| known.get(name)).copied();
        item.listed = match item.off {
            None => says.or(before),
            Some(_) => before,
        };
        item
    }

    /// What the agent itself takes of a start, by the sessions of each project.
    fn agents(&self, claude: bool) -> HashMap<Option<usize>, u64> {
        let own = self.began.iter().filter(|((_, agent), _)| *agent == claude);
        let own = own.filter_map(|((project, _), began)| {
            let own = began.iter().map(|own| {
                let theirs = own.skills + own.instructions + own.lists + own.asked;
                Began {
                    total: own.total.saturating_sub(theirs),
                    ..own.clone()
                }
            });
            Some((*project, middle(own.collect())?.total))
        });
        own.collect()
    }

    /// How much of its list of memories Codex reads at every start: it cuts that by a size of its own.
    fn codex_list(&self) -> Option<u64> {
        let own = self.began.iter().filter(|((_, claude), _)| !claude);
        let own = own.flat_map(|(_, began)| began.iter().map(|own| own.lists));
        middle_of(own.filter(|lists| *lists > 0).collect())
    }

    fn start(&self, items: &[Item], at: Option<usize>, claude: bool, agent: Option<u64>) -> Start {
        let mut start = Start {
            agent,
            ..Start::default()
        };
        let project = at.map(|at| &self.found.projects[at]);
        // What Codex is told of a project it reads up to a size of its own, all of it together.
        let mut theirs = (0, 0);
        for item in items
            .iter()
            .filter(|item| (item.agent == Agent::Claude) == claude)
        {
            let is_for = match (item.project, &item.within) {
                (Some(own), _) => Some(own) == at,
                (None, Some(around)) => {
                    project.is_some_and(|own| in_project(&own.path, around).is_some())
                }
                (None, None) => true,
            };
            let off = item.off == Some(Off::Off);
            if !is_for || off || item.account.is_some() {
                continue;
            }
            match (item.kind, item.loads) {
                (Kind::Skill, _) => start.skills += item.named.or(item.listed).unwrap_or(0),
                (Kind::List, Loads::Start) => start.lists += self.list(item),
                (Kind::Instructions, Loads::Start) if !claude && item.project.is_some() => {
                    theirs = (theirs.0 + item.tokens, theirs.1 + item.bytes);
                }
                (Kind::Instructions | Kind::Rule, Loads::Start) => {
                    start.instructions += item.tokens
                }
                _ => {}
            }
        }
        let over = (theirs.1 as f64 / CODEX_BYTES as f64).max(1.);
        start.instructions += (theirs.0 as f64 / over).round() as u64;
        start
    }

    /// What of a list its agent reads.
    fn list(&self, item: &Item) -> u64 {
        match item.agent {
            Agent::Claude => list_reads(item.tokens, item.lines, item.bytes),
            Agent::Codex => self
                .codex_list()
                .map_or(item.tokens, |read| read.min(item.tokens)),
        }
    }

    fn gone(&self, same: &HashMap<[u8; 12], usize>) -> Vec<Gone> {
        let mut gone: Vec<Gone> = self
            .found
            .left
            .iter()
            .map(|left| {
                let told: Vec<&Told> = left
                    .files
                    .iter()
                    .filter_map(|(path, _)| self.told.get(path))
                    .collect();
                Gone {
                    path: left.path.clone(),
                    // One nobody can tell all of is let go of by no version.
                    version: left
                        .holds
                        .as_ref()
                        .map_or("unread", |own| own.1.as_str())
                        .to_owned(),
                    of: left.of.clone(),
                    files: left.files.len(),
                    others: left
                        .holds
                        .as_ref()
                        .map_or(0, |own| own.0.saturating_sub(left.files.len())),
                    tokens: told.iter().map(|told| told.tokens).sum(),
                    same: told
                        .iter()
                        .filter(|told| same.contains_key(&told.hash))
                        .count(),
                    changed: left
                        .files
                        .iter()
                        .map(|(_, stamp)| stamp.modified)
                        .max()
                        .unwrap_or(0),
                }
            })
            .collect();
        gone.sort_by_key(|own| std::cmp::Reverse(own.tokens));
        gone
    }
}

/// What of a list of memories Claude Code reads at every start.
fn list_reads(tokens: u64, lines: u64, bytes: u64) -> u64 {
    let over = [
        lines as f64 / LIST_LINES as f64,
        bytes as f64 / LIST_BYTES as f64,
    ];
    let over = over.into_iter().fold(1., f64::max);
    (tokens as f64 / over).round() as u64
}

/// What every chat it is for begins with of a file that says this. `below` is one of a folder further down in
/// its project, which comes as somebody works there.
pub fn begins(path: &str, kind: Kind, agent: Agent, told: &Told, below: bool) -> u64 {
    match (kind, agent) {
        (Kind::Skill, _) => listed(path, told, agent),
        (Kind::List, _) if is_sub_agents(path) => 0,
        (Kind::List, Agent::Claude) => list_reads(told.tokens, told.lines, told.bytes),
        (Kind::Memory, _) => 0,
        (Kind::Instructions, _) if below => 0,
        (Kind::Rule, _) if !told.paths.is_empty() => 0,
        (Kind::Instructions, Agent::Codex) => {
            let over = (told.bytes as f64 / CODEX_BYTES as f64).max(1.);
            (told.tokens as f64 / over).round() as u64
        }
        (Kind::Instructions | Kind::Rule | Kind::List, _) => told.tokens,
    }
}

/// The same of a skill that is listed by its name alone.
pub fn begins_named(name: &str) -> u64 {
    super::tokens::tokens(&format!("- {name}\n"), Agent::Claude)
}

/// What a skill takes of every start by its own text, until its agent says it: its name, and what it is
/// for up to where Claude Code cuts that.
fn listed(path: &str, told: &Told, agent: Agent) -> u64 {
    const LONGEST: usize = 1536;
    let about: String = told
        .about
        .as_deref()
        .unwrap_or_default()
        .chars()
        .take(LONGEST)
        .collect();
    let folder = path.rsplit('/').nth(1).unwrap_or_default();
    let name = told.name.as_deref().unwrap_or(folder);
    super::tokens::tokens(&format!("- {name}: {about}\n"), agent)
}

fn middle_of(mut own: Vec<u64>) -> Option<u64> {
    own.sort_unstable();
    own.get(own.len().checked_sub(1)? / 2).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_link_leads_to_a_memory_beside_it_or_by_its_name() {
        let all = there(&["builds.md", "deep/two.md", "deep/tests.md", "old/tests.md"]);
        let leads = |link: &str, from: &str| leads_to(link, from, &all);
        assert_eq!(leads("builds", "memory.md").as_deref(), Some("builds.md"));
        assert_eq!(
            leads("Builds.md", "deep/two.md").as_deref(),
            Some("builds.md")
        );
        assert_eq!(
            leads("deep/two.md", "memory.md").as_deref(),
            Some("deep/two.md")
        );
        assert_eq!(
            leads("../builds.md", "deep/two.md").as_deref(),
            Some("builds.md")
        );
        // By its name alone, from anywhere, where one is called so.
        assert_eq!(leads("two", "memory.md").as_deref(), Some("deep/two.md"));
        assert_eq!(
            leads("tests", "deep/two.md").as_deref(),
            Some("deep/tests.md")
        );
        assert_eq!(leads("tests", "memory.md"), None);
        assert_eq!(leads("gone", "memory.md"), None);
        assert_eq!(leads("deep/gone.md", "memory.md"), None);
    }

    /// By its links to those of its own folder, whichever way they are written, and each once.
    #[test]
    fn a_memory_leads_to_the_others_its_text_names() {
        let [one, two] =
            ["C--one", "C--two"].map(|own| format!("C:/Users/me/.claude/projects/{own}/memory"));
        let texts = [
            (format!("{one}/MEMORY.md"), "[A](a.md) [B](b.md)"),
            (format!("{one}/a.md"), "[[b]], [C](c.md), [[b]] and [[a]]"),
            (format!("{one}/b.md"), "[[gone]]"),
            (format!("{one}/C.md"), "See [[A]]."),
            // One of that name in another folder is another.
            (format!("{two}/b.md"), "[[a]]"),
        ];
        let kind = |path: &str| match path.ends_with("MEMORY.md") {
            true => Kind::List,
            false => Kind::Memory,
        };
        let files = texts.iter().map(|(path, _)| File {
            path: path.clone(),
            kind: kind(path),
            agent: Agent::Claude,
            of: Of::Yours,
            project: None,
            account: None,
            within: None,
            stamp: super::super::ground::Stamp {
                here: Default::default(),
                bytes: 9,
                modified: 0,
                exact: 0,
            },
        });
        let found = Found {
            files: files.collect(),
            ..Found::default()
        };
        let told = texts.iter().map(|(path, text)| {
            let own = Told::of(text, kind(path), Agent::Claude);
            (path.clone(), own)
        });
        let keys = Keys::default();
        let made = Made {
            found: &found,
            told: &told.collect(),
            keys: &keys,
            tallies: &Tallies::default(),
            chats: vec![],
            switches: &Switches::new(&serde_json::Value::Null, None, &keys),
            accounts: &HashMap::new(),
            counted: true,
            listed: None,
            built_in: None,
            tracked: &HashMap::new(),
            began: HashMap::new(),
            now: 9,
        };
        let all = made.overview().items;
        let leads: Vec<&[usize]> = all.iter().map(|item| item.leads.as_slice()).collect();
        // The list of them says nothing by leading to all.
        assert_eq!(leads, [&[][..], &[2, 3], &[], &[1], &[]]);
    }

    /// What one skill's folder is called may be another's name, and what is told of that name is of that one.
    #[test]
    fn a_name_is_the_skill_s_that_calls_itself_so() {
        let folder = "C:/Users/me/.claude/skills";
        let paths = ["draw", "other"].map(|own| format!("{folder}/{own}/SKILL.md"));
        let texts = ["sketch", "draw"].map(|own| format!("---\nname: {own}\n---\n"));
        let files = paths.iter().map(|path| File {
            path: path.clone(),
            kind: Kind::Skill,
            agent: Agent::Claude,
            of: Of::Yours,
            project: None,
            account: None,
            within: None,
            stamp: super::super::ground::Stamp {
                here: Default::default(),
                bytes: 9,
                modified: 0,
                exact: 0,
            },
        });
        let found = Found {
            files: files.collect(),
            ..Found::default()
        };
        let told = paths.iter().zip(&texts);
        let told = told.map(|(path, text)| {
            let own = Told::of(text, Kind::Skill, Agent::Claude);
            (path.clone(), own)
        });
        let keys = Keys::default();
        let tallies = Tallies {
            skills: HashMap::from([((true, "draw".to_owned()), vec![(None, 0, 5)])]),
            ..Tallies::default()
        };
        let listed = [("draw", 33), ("sketch", 44)].map(|(name, tokens)| Listed {
            name: name.into(),
            source: "userSettings".into(),
            tokens,
        });
        let made = Made {
            found: &found,
            told: &told.collect(),
            keys: &keys,
            tallies: &tallies,
            chats: vec![],
            switches: &Switches::new(&serde_json::Value::Null, None, &keys),
            accounts: &HashMap::new(),
            counted: true,
            listed: Some(&listed),
            built_in: None,
            tracked: &HashMap::new(),
            began: HashMap::new(),
            now: 9,
        };
        let all = made.overview().items;
        let of = |at: usize| (all[at].name.as_str(), all[at].used.chats, all[at].listed);
        assert_eq!(of(0), ("sketch", 0, Some(44)));
        assert_eq!(of(1), ("draw", 1, Some(33)));
    }

    /// Claude Code says nothing of a skill of its own that is off (found on 2026-12-28 with 2.1.358), and of one it
    /// lists by its name what that takes. Neither may be gone from where it is switched on again.
    #[test]
    fn a_skill_that_is_off_is_there_to_be_switched_on() {
        let path = "C:/Users/me/.claude/skills/draw/SKILL.md";
        let text = "---\nname: draw\ndescription: Draws pictures of whatever is asked for.\n---\n";
        let file = File {
            path: path.into(),
            kind: Kind::Skill,
            agent: Agent::Claude,
            of: Of::Yours,
            project: None,
            account: None,
            within: None,
            stamp: super::super::ground::Stamp {
                here: Default::default(),
                bytes: text.len() as u64,
                modified: 0,
                exact: 0,
            },
        };
        let found = Found {
            files: vec![file],
            ..Found::default()
        };
        let told = HashMap::from([(path.to_owned(), Told::of(text, Kind::Skill, Agent::Claude))]);
        let settings = serde_json::json!({"skillOverrides": {"loop": "off", "draw": "name-only", "init": "name-only"}});
        let keys = Keys::default();
        let switches = Switches::new(&settings, None, &keys);
        let says = |name: &str, source: &str, tokens| Listed {
            name: name.into(),
            source: source.into(),
            tokens,
        };
        let listed = [
            says("draw", "userSettings", 5),
            says("init", "built-in", 4),
            says("run", "built-in", 123),
        ];
        let known = BTreeMap::from([("loop".to_owned(), 115), ("init".to_owned(), 22)]);
        let made = Made {
            found: &found,
            told: &told,
            keys: &keys,
            tallies: &Tallies::default(),
            chats: vec![],
            switches: &switches,
            accounts: &HashMap::new(),
            counted: true,
            listed: Some(&listed),
            built_in: Some(&known),
            tracked: &HashMap::new(),
            began: HashMap::new(),
            now: 0,
        };
        let all = made.overview().items;
        let draw = &all[0];
        assert_eq!(draw.off, Some(Off::Name));
        assert!(draw.named.unwrap() < 8 && draw.listed.unwrap() > 10);
        let own: Vec<_> = all[1..]
            .iter()
            .map(|item| {
                (
                    item.path.as_str(),
                    item.off,
                    item.listed,
                    item.named.is_some(),
                )
            })
            .collect();
        assert_eq!(
            own,
            [
                ("skill:init", Some(Off::Name), Some(22), true),
                ("skill:run", None, Some(123), false),
                ("skill:loop", Some(Off::Off), Some(115), false),
            ]
        );
    }

    #[test]
    fn each_sub_agent_has_a_list_of_its_own() {
        let project = "C:/Users/me/.claude/projects/C--work-app/memory";
        assert_eq!(
            list_folder(&format!("{project}/deep/two.md")),
            Some(project)
        );
        let agents = "C:/work/app/.claude/agent-memory";
        let own = format!("{agents}/helper");
        assert_eq!(
            list_folder(&format!("{own}/deep/two.md")).map(str::to_owned),
            Some(own)
        );
        assert_eq!(list_folder("C:/work/app/CLAUDE.md"), None);
    }

    #[test]
    fn only_what_names_a_memory_can_name_none() {
        let told = Told::of(
            "See [[gone]], [[builds]], [it](./gone.md), [docs](docs/GONE.md) and [web](https://x.y/a.md).",
            Kind::Memory,
            Agent::Claude,
        );
        let path = "C:/Users/me/.claude/projects/C--work-app/memory/one.md";
        let all = there(&["one.md", "builds.md"]);
        assert_eq!(dead(&told, path, &all), ["gone", "./gone.md"]);
    }
}
