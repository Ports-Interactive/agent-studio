//! Every file of an environment that tells its agents something: the instructions, rules, skills and
//! memories of its user, and those of each project its chats worked in.
//!
//! A project is a repository, whichever of its checkouts a chat works in, or the folder itself where
//! that lies in none. Claude Code keeps memories by the folder of a project alone, so the memories of
//! one that is gone stay behind, where nothing reads them: they are told apart.
use super::{
    ground::{Ground, Stamp},
    keys::Keys,
    kinds::{agent_of, file_name, project_key, slashed, Agent, Kind},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A folder a CLI keeps its files in: the computer's own, or that of an account that keeps to itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    pub agent: Agent,
    pub path: String,
    pub account: Option<String>,
    /// All but its memories and its sessions are the computer's own, by links: Codex keeps these two with
    /// databases of the account.
    pub linked: bool,
}

/// Whose a file is, which says whether its user may change it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Of {
    /// The user's, or of a project of theirs.
    Yours,
    /// It comes with a plugin, by its name.
    Plugin(String),
    /// It is kept by claude.ai, which brings it back.
    Synced,
    /// It comes with the agent.
    Agent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub kind: Kind,
    /// Who alone reads it.
    pub agent: Agent,
    pub of: Of,
    /// Which of the projects it is for, none for one of all of them.
    pub project: Option<usize>,
    pub account: Option<String>,
    /// The folder it is about, where that is not the project's own: one within it, which has it load as an
    /// agent works there, or one around several.
    pub within: Option<String>,
    pub stamp: Stamp,
}

/// Where chats of the app worked, with how often.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worked {
    pub folder: String,
    /// The project's folder, where a chat or an earlier look says it.
    pub main: Option<String>,
    pub chats: usize,
    pub last: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Project {
    pub path: String,
    pub name: String,
    /// The folders its chats worked in, the last used first.
    pub folders: Vec<String>,
    pub chats: usize,
    pub last: i64,
    /// Whether its folder is still there.
    pub there: bool,
    pub git: bool,
}

/// The memories of a project whose folder is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    /// Their folder.
    pub path: String,
    /// What is known of the project's: its path where a chat worked there, else its key.
    pub of: String,
    pub files: Vec<(String, Stamp)>,
    /// How many other files lie there, and what tells all of it from anything else it might hold
    /// (`Ground::holds`). None where nobody can tell.
    pub holds: Option<(usize, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub files: Vec<File>,
    /// Those that are there and say nothing: what leads to one does not lead nowhere.
    pub empty: Vec<File>,
    pub projects: Vec<Project>,
    pub left: Vec<Left>,
    /// The folder of each checkout, with that of its project, as they are told apart.
    pub checkouts: HashMap<String, String>,
    /// The same as they are called.
    pub tops: Vec<(String, String)>,
    /// Claude Code's settings, and those of each account that keeps its files to itself.
    pub settings: Value,
    pub accounts: HashMap<String, Value>,
}

impl Found {
    /// The settings the files of an account go by.
    pub fn settings_of(&self, account: Option<&String>) -> &Value {
        let own = account.and_then(|account| self.accounts.get(account));
        own.unwrap_or(match account {
            None => &self.settings,
            Some(_) => &Value::Null,
        })
    }
}

/// The folder a text of a `.git` file leads to, for one that lies in `at`.
fn leads(at: &str, text: &str) -> Option<String> {
    let own = slashed(
        text.lines()
            .find_map(|line| line.strip_prefix("gitdir:"))?
            .trim(),
    );
    let whole = own.starts_with('/') || own.get(1..2) == Some(":");
    let path = if whole { own } else { format!("{at}/{own}") };
    // One that is written from where it lies goes up first.
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The folder of the project `folder` belongs to, whether that is a repository, and the top of the
/// checkout it lies in.
pub fn main_of(ground: &Ground, folder: &str) -> (String, bool, String) {
    let mut at = folder;
    loop {
        let git = format!("{at}/.git");
        if ground.is_folder(&git) {
            return (at.to_owned(), true, at.to_owned());
        }
        if ground.stamp(&git).is_some() {
            let to = ground.text(&git).and_then(|text| leads(at, &text));
            let to = to
                .as_deref()
                .and_then(|to| to.split_once("/.git/worktrees/"));
            let main = to
                .map(|(main, _)| main)
                .filter(|main| ground.is_folder(main));
            return (main.unwrap_or(at).to_owned(), true, at.to_owned());
        }
        match at.rsplit_once('/') {
            Some((up, _)) if !up.is_empty() && !up.ends_with(':') => at = up,
            _ => return (folder.to_owned(), false, folder.to_owned()),
        }
    }
}

const NAMES: [&str; 4] = [
    "CLAUDE.md",
    "CLAUDE.local.md",
    "AGENTS.md",
    "AGENTS.override.md",
];

struct Gathering<'a> {
    ground: &'a Ground,
    found: Found,
    /// What is there already, by what it is told from others by.
    seen: HashSet<String>,
}

impl Gathering<'_> {
    fn add(&mut self, path: String, kind: Kind, agent: Agent, more: impl FnOnce(&mut File)) {
        let Some(stamp) = self.ground.stamp(&path) else {
            return;
        };
        if !self.seen.insert(self.ground.plain(&path)) {
            return;
        }
        let mut file = File {
            path,
            kind,
            agent,
            of: Of::Yours,
            project: None,
            account: None,
            within: None,
            stamp,
        };
        more(&mut file);
        match file.stamp.bytes {
            0 => self.found.empty.push(file),
            _ => self.found.files.push(file),
        }
    }

    /// The skills of a folder that has each in one of its own.
    fn skills(&mut self, folder: &str, agent: Agent, more: &dyn Fn(&mut File)) {
        let own = self.ground.folders(folder).into_iter();
        for own in own.filter(|own| !super::change::is_aside(file_name(own))) {
            self.add(format!("{own}/SKILL.md"), Kind::Skill, agent, more);
        }
    }

    fn rules(&mut self, folder: &str, more: &dyn Fn(&mut File)) {
        for path in self.ground.texts(folder) {
            self.add(path, Kind::Rule, Agent::Claude, more);
        }
    }

    /// What a CLI's own folder holds for every project.
    fn root(&mut self, root: &Root) {
        let (path, account) = (&root.path, root.account.clone());
        let own = move |file: &mut File| file.account = account.clone();
        match root.agent {
            Agent::Claude => {
                let instructions = format!("{path}/CLAUDE.md");
                self.add(instructions, Kind::Instructions, Agent::Claude, &own);
                self.rules(&format!("{path}/rules"), &own);
                self.skills(&format!("{path}/skills"), Agent::Claude, &own);
                self.synced(&format!("{path}/skills/synced"), &own);
                self.plugins(path, root.account.as_ref(), &own);
                for memory in self.ground.texts(&format!("{path}/agent-memory")) {
                    self.remembers(memory, &own);
                }
            }
            Agent::Codex if root.linked => self.codex_memories(path, &own),
            Agent::Codex => {
                // It reads the one in place of the other.
                let other = format!("{path}/AGENTS.override.md");
                let other = self.ground.stamp(&other).filter(|own| own.bytes > 0);
                let name = match other {
                    Some(_) => "AGENTS.override.md",
                    None => "AGENTS.md",
                };
                let instructions = format!("{path}/{name}");
                self.add(instructions, Kind::Instructions, Agent::Codex, &own);
                self.skills(&format!("{path}/skills"), Agent::Codex, &own);
                self.skills(&format!("{path}/skills/.system"), Agent::Codex, &|file| {
                    own(file);
                    file.of = Of::Agent;
                });
                self.codex_memories(path, &own);
            }
        }
    }

    fn codex_memories(&mut self, path: &str, own: &dyn Fn(&mut File)) {
        for memory in self.ground.texts(&format!("{path}/memories")) {
            // What it reads of them at every start is a list of the others.
            let list = file_name(&memory).eq_ignore_ascii_case("memory_summary.md");
            let kind = if list { Kind::List } else { Kind::Memory };
            self.add(memory, kind, Agent::Codex, own);
        }
    }

    /// A memory of a sub-agent of Claude's, each of which keeps a list of its own.
    fn remembers(&mut self, path: String, own: &dyn Fn(&mut File)) {
        let list = file_name(&path).eq_ignore_ascii_case("memory.md");
        let kind = if list { Kind::List } else { Kind::Memory };
        self.add(path, kind, Agent::Claude, own);
    }

    /// The skills claude.ai keeps, which every account has a copy of: the newest of each.
    fn synced(&mut self, folder: &str, own: &dyn Fn(&mut File)) {
        let mut newest: HashMap<String, (i64, String)> = HashMap::new();
        for account in self.ground.folders(folder) {
            for skill in self.ground.folders(&account) {
                let text = format!("{skill}/SKILL.md");
                let Some(stamp) = self.ground.stamp(&text) else {
                    continue;
                };
                let known = newest.entry(file_name(&skill).to_owned()).or_default();
                if known.1.is_empty() || stamp.modified > known.0 {
                    *known = (stamp.modified, text);
                }
            }
        }
        let mut newest: Vec<String> = newest.into_values().map(|(_, text)| text).collect();
        newest.sort();
        for text in newest {
            self.add(text, Kind::Skill, Agent::Claude, |file| {
                own(file);
                file.of = Of::Synced;
            });
        }
    }

    /// The skills of the plugins that are on.
    fn plugins(&mut self, root: &str, account: Option<&String>, own: &dyn Fn(&mut File)) {
        let on = &self.found.settings_of(account)["enabledPlugins"];
        let on: Vec<String> = on.as_object().map_or(vec![], |all| {
            let all = all.iter().filter(|(_, on)| **on == true);
            all.map(|(name, _)| name.clone()).collect()
        });
        let kept = self
            .ground
            .text(&format!("{root}/plugins/installed_plugins.json"));
        let kept: Value = kept
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        for name in on {
            let places = kept["plugins"][&name]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let place = places
                .iter()
                .find_map(|place| place["installPath"].as_str());
            let Some(place) = place.map(slashed) else {
                continue;
            };
            let plugin = name.split('@').next().unwrap_or(&name).to_owned();
            self.skills(&format!("{place}/skills"), Agent::Claude, &|file| {
                own(file);
                file.of = Of::Plugin(plugin.clone());
            });
        }
    }

    /// What a folder holds that is told to whoever works in it or beneath it.
    fn instructions(&mut self, folder: &str, more: &dyn Fn(&mut File)) {
        let names = NAMES.iter().map(|name| format!("{folder}/{name}"));
        let other = format!("{folder}/AGENTS.override.md");
        let other = self.ground.stamp(&other).is_some_and(|own| own.bytes > 0);
        for path in names.chain([format!("{folder}/.claude/CLAUDE.md")]) {
            // Codex reads the one in place of the other.
            if other && file_name(&path) == "AGENTS.md" {
                continue;
            }
            let agent = agent_of(file_name(&path));
            self.add(path, Kind::Instructions, agent, more);
        }
    }

    fn project(&mut self, at: usize) {
        let main = self.found.projects[at].path.clone();
        let own = move |file: &mut File| file.project = Some(at);
        self.instructions(&main, &own);
        self.rules(&format!("{main}/.claude/rules"), &own);
        self.skills(&format!("{main}/.claude/skills"), Agent::Claude, &own);
        for folder in [".agents/skills", ".codex/skills"] {
            self.skills(&format!("{main}/{folder}"), Agent::Codex, &own);
        }
        for folder in ["agent-memory", "agent-memory-local"] {
            for memory in self.ground.texts(&format!("{main}/.claude/{folder}")) {
                self.remembers(memory, &own);
            }
        }
        // Claude Code reads those of every folder above it too.
        let mut above = main.as_str();
        while let Some((up, _)) = above.rsplit_once('/') {
            if up.is_empty() || up.ends_with(':') {
                break;
            }
            let around = up.to_owned();
            self.instructions(up, &|file| file.within = Some(around.clone()));
            above = up;
        }
    }

    /// The memories Claude Code keeps by project in one of its folders.
    fn memories(&mut self, root: &Root, by_key: &mut HashMap<String, usize>) {
        for folder in self.ground.folders(&format!("{}/projects", root.path)) {
            let memory = format!("{folder}/memory");
            let texts = self.ground.texts(&memory);
            if texts.is_empty() {
                continue;
            }
            let key = file_name(&folder).to_owned();
            let plain = self.ground.plain(&key);
            let known = by_key.get(&plain).copied();
            let known = known.filter(|at| self.found.projects[*at].there);
            let project = known.or_else(|| {
                // One no chat of the app worked in, or whose folder is gone.
                let path = self.ground.folder_of_key(&key)?;
                self.found.projects.push(Project {
                    name: file_name(&path).to_owned(),
                    folders: vec![path.clone()],
                    there: true,
                    git: self.ground.is_folder(&format!("{path}/.git")),
                    path,
                    ..Project::default()
                });
                let at = self.found.projects.len() - 1;
                by_key.insert(plain.clone(), at);
                Some(at)
            });
            // The sessions of another computer have keys of another kind, which say nothing of a folder.
            let is_folder = key.starts_with('-') || key.get(1..3) == Some("--");
            let Some(project) = project.filter(|_| is_folder) else {
                let worked = by_key
                    .get(&plain)
                    .map(|at| self.found.projects[*at].path.clone());
                let files = texts.into_iter().filter_map(|path| {
                    let stamp = self.ground.stamp(&path)?;
                    Some((path, stamp))
                });
                let files = files.collect();
                // Those of a project on a disk that is away are its own once that is back, and what a link leads
                // to is another's.
                let is_link = self.ground.is_link(&folder);
                if is_folder && !is_link && !self.ground.is_away(file_name(&folder)) {
                    self.found.left.push(Left {
                        holds: self.ground.holds(&memory),
                        path: memory,
                        of: worked.unwrap_or(key),
                        files,
                    });
                }
                continue;
            };
            for path in texts {
                let list = file_name(&path).eq_ignore_ascii_case("memory.md");
                let kind = if list { Kind::List } else { Kind::Memory };
                let account = root.account.clone();
                self.add(path, kind, Agent::Claude, |file| {
                    file.project = Some(project);
                    file.account = account;
                });
            }
        }
    }
}

/// Whether the memories of `left` are still those of a project that is gone, and as they were when that was
/// found: `ground` knows nothing of its folders yet.
pub fn is_left(ground: &Ground, left: &Left) -> bool {
    let key = left.path.rsplit('/').nth(1).unwrap_or_default();
    let same = |(path, stamp): &(String, Stamp)| {
        let own = ground.stamp(path);
        own.is_some_and(|own| (own.bytes, own.exact) == (stamp.bytes, stamp.exact))
    };
    ground.texts(&left.path).len() == left.files.len()
        && left.files.iter().all(same)
        && !ground.is_away(key)
        && ground.folder_of_key(key).is_none()
}

/// Goes through the folders of an environment. `worked` are those its chats worked in.
pub fn gather(ground: &Ground, roots: &[Root], worked: &[Worked]) -> Found {
    let mut found = Found::default();
    for root in roots.iter().filter(|root| root.agent == Agent::Claude) {
        let settings = ground.text(&format!("{}/settings.json", root.path));
        let settings = settings.and_then(|text| serde_json::from_str(&text).ok());
        let settings = settings.unwrap_or_default();
        match &root.account {
            None => found.settings = settings,
            Some(account) => drop(found.accounts.insert(account.clone(), settings)),
        }
    }
    let mut gathering = Gathering {
        ground,
        found,
        seen: HashSet::new(),
    };
    let mut by_path: HashMap<String, usize> = HashMap::new();
    let mut worked: Vec<&Worked> = worked.iter().filter(|own| !own.folder.is_empty()).collect();
    worked.sort_by_key(|own| std::cmp::Reverse(own.last));
    for own in worked {
        let there = ground.is_folder(&own.folder);
        let (main, git, top) = match (there, &own.main) {
            (true, _) => main_of(ground, &own.folder),
            (false, Some(main)) if ground.is_folder(main) => {
                let (main, git, _) = main_of(ground, main);
                (main, git, own.folder.clone())
            }
            (false, main) => {
                let main = main.clone().unwrap_or(own.folder.clone());
                (main, false, own.folder.clone())
            }
        };
        let found = &mut gathering.found;
        let at = *by_path.entry(ground.plain(&main)).or_insert_with(|| {
            found.projects.push(Project {
                name: file_name(&main).to_owned(),
                there: ground.is_folder(&main),
                path: main.clone(),
                git,
                ..Project::default()
            });
            found.projects.len() - 1
        });
        found
            .checkouts
            .insert(ground.plain(&top), ground.plain(&main));
        let main = found.projects[at].path.clone();
        found.tops.push((top, main));
        let project = &mut found.projects[at];
        project.chats += own.chats;
        project.last = project.last.max(own.last);
        project.folders.push(own.folder.clone());
    }
    for root in roots {
        gathering.root(root);
    }
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for (at, project) in gathering.found.projects.iter().enumerate() {
        by_key.insert(ground.plain(&project_key(&project.path)), at);
    }
    for root in roots.iter().filter(|root| root.agent == Agent::Claude) {
        gathering.memories(root, &mut by_key);
    }
    name(&mut gathering.found.projects);
    for at in 0..gathering.found.projects.len() {
        if gathering.found.projects[at].there {
            gathering.project(at);
        }
    }
    gathering.found
}

/// Tells projects of one name apart by the folders they lie in, as many of them as that takes.
fn name(projects: &mut [Project]) {
    for deep in 2.. {
        let mut alike: HashMap<String, usize> = HashMap::new();
        for own in projects.iter() {
            *alike.entry(own.name.to_lowercase()).or_default() += 1;
        }
        let mut any = false;
        for own in projects.iter_mut() {
            if alike[&own.name.to_lowercase()] < 2 {
                continue;
            }
            let parts: Vec<&str> = own.path.split('/').filter(|own| !own.is_empty()).collect();
            let name = parts[parts.len().saturating_sub(deep)..].join("/");
            any |= name != own.name;
            own.name = name;
        }
        if !any {
            return;
        }
    }
}

/// Adds the instructions that lie further down in a project, which `tracked`, the files of its
/// repository, names: they are told to whoever works there.
pub fn nested(ground: &Ground, found: &mut Found, at: usize, tracked: &[String]) {
    let main = found.projects[at].path.clone();
    let mut gathering = Gathering {
        ground,
        seen: (found.files.iter().map(|file| ground.plain(&file.path))).collect(),
        found: std::mem::take(found),
    };
    let named = |path: &&String| {
        let name = file_name(path);
        path.contains('/') && NAMES.iter().any(|own| own.eq_ignore_ascii_case(name))
    };
    for path in tracked.iter().filter(named) {
        let folder = path
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder)
            .to_owned();
        let agent = agent_of(file_name(path));
        let own = format!("{main}/{path}");
        gathering.add(own, Kind::Instructions, agent, |file| {
            file.project = Some(at);
            file.within = Some(folder);
        });
    }
    *found = gathering.found;
}

/// How files are told apart once it is known where their projects are.
pub fn keys(ground: &Ground, roots: &[Root], found: &Found) -> Keys {
    let of = |linked: bool| {
        let own = roots.iter().filter(|root| root.linked == linked);
        own.filter_map(|root| root.account.clone()).collect()
    };
    Keys {
        windows: ground.is_windows(),
        home: ground.home.clone(),
        wsl: ground.wsl.clone(),
        separate: of(false),
        apart: of(true),
        checkouts: found.checkouts.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    struct Disk {
        dir: tempfile::TempDir,
        base: String,
    }

    impl Disk {
        fn new(files: &[(&str, &str)]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let real = std::fs::canonicalize(dir.path()).unwrap();
            let base = slashed(&real.to_string_lossy());
            let base = base.strip_prefix("//?/").unwrap_or(&base).to_owned();
            let own = Self { dir, base };
            for (path, text) in files {
                own.write(path, text);
            }
            own
        }
        /// Those of this disk alone: the home folder of whoever runs the tests lies above it.
        fn own<'a>(&self, found: &'a Found) -> impl Iterator<Item = &'a File> {
            let base = self.base.clone();
            found
                .files
                .iter()
                .filter(move |file| file.path.starts_with(&base))
        }
        fn write(&self, path: &str, text: &str) {
            let path = self.dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text.replace("BASE", &self.base)).unwrap();
        }
        fn at(&self, path: &str) -> String {
            format!("{}/{path}", self.base)
        }
        /// The folder Claude keeps the memories of the project at `path` in.
        fn memory(&self, path: &str) -> String {
            let key = project_key(&self.at(path).replace('/', std::path::MAIN_SEPARATOR_STR));
            format!("home/.claude/projects/{key}/memory")
        }
        fn gather(&self, worked: &[(&str, Option<&str>)]) -> Found {
            let ground = Ground::new(None, &self.at("home"));
            let root = |agent, path: &str, linked: bool| Root {
                agent,
                path: self.at(path),
                account: linked.then(|| "one".into()),
                linked,
            };
            let roots = [
                root(Agent::Claude, "home/.claude", false),
                root(Agent::Codex, "home/.codex", false),
                root(Agent::Codex, "profiles/codex/one", true),
            ];
            let worked = worked
                .iter()
                .enumerate()
                .map(|(at, (folder, main))| Worked {
                    folder: self.at(folder),
                    main: main.map(|main| self.at(main)),
                    chats: 1,
                    last: 100 - at as i64,
                });
            gather(&ground, &roots, &worked.collect::<Vec<_>>())
        }
        fn named(&self, found: &Found) -> Vec<String> {
            let mut all: Vec<String> = self
                .own(found)
                .map(|file| {
                    let path = file
                        .path
                        .strip_prefix(&self.base)
                        .unwrap()
                        .trim_start_matches('/');
                    let project = file
                        .project
                        .map(|at| found.projects[at].name.as_str())
                        .unwrap_or("-");
                    format!("{:?} {:?} {project} {path}", file.kind, file.agent)
                })
                .collect();
            all.sort();
            all
        }
    }

    #[test]
    fn everything_an_agent_is_told_is_found_once() {
        let disk = Disk::new(&[
            ("home/.claude/CLAUDE.md", "All"),
            ("home/.claude/rules/tone.md", "Rule"),
            ("home/.claude/skills/draw/SKILL.md", "Skill"),
            ("home/.claude/skills/synced/one/docx/SKILL.md", "Theirs"),
            ("home/.claude/skills/synced/two/docx/SKILL.md", "Theirs"),
            ("home/.claude/skills/README.md", "No skill"),
            (
                "home/.claude/plugins/installed_plugins.json",
                r#"{"plugins":{"p@shop":[{"installPath":"BASE/shop/p"}],"off@shop":[{"installPath":"BASE/shop/off"}]}}"#,
            ),
            (
                "home/.claude/settings.json",
                r#"{"enabledPlugins":{"p@shop":true,"off@shop":false}}"#,
            ),
            ("shop/p/skills/help/SKILL.md", "Plugin"),
            ("shop/off/skills/none/SKILL.md", "Plugin"),
            ("home/.codex/AGENTS.md", "Codex"),
            ("home/.codex/skills/.system/make/SKILL.md", "Its own"),
            ("home/.codex/memories/memory_summary.md", "List"),
            ("home/.codex/memories/notes/one.md", "Memory"),
            ("work/CLAUDE.md", "Around"),
            ("work/app/.git/HEAD", "ref"),
            ("work/app/CLAUDE.md", "App"),
            ("work/app/AGENTS.md", "App"),
            ("work/app/.claude/rules/web/forms.md", "Rule"),
            ("work/app/.claude/skills/ship/SKILL.md", "Skill"),
            ("work/app/src/CLAUDE.md", "Nested"),
            ("work/app/empty/CLAUDE.md", ""),
            (
                "trees/one/.git",
                "gitdir: BASE/work/app/.git/worktrees/one\n",
            ),
            ("trees/one/CLAUDE.md", "Another checkout"),
            ("work/plain/AGENTS.md", "No repository"),
        ]);
        let memory = disk.memory("work/app");
        disk.write(&format!("{memory}/MEMORY.md"), "List");
        disk.write(&format!("{memory}/a.md"), "Memory");
        let mut found = disk.gather(&[
            ("trees/one", None),
            ("work/app/src", None),
            ("work/plain", None),
            ("else/plain", None),
        ]);
        let ground = Ground::new(None, "");
        let tracked = [
            "CLAUDE.md",
            "src/CLAUDE.md",
            "empty/CLAUDE.md",
            "src/main.rs",
        ];
        nested(&ground, &mut found, 0, &tracked.map(str::to_owned));
        let memory = memory.as_str();
        let mut all = [
            "Instructions Claude - home/.claude/CLAUDE.md",
            "Instructions Claude - work/CLAUDE.md",
            "Instructions Claude app work/app/CLAUDE.md",
            "Instructions Claude app work/app/src/CLAUDE.md",
            "Instructions Codex - home/.codex/AGENTS.md",
            "Instructions Codex app work/app/AGENTS.md",
            "Instructions Codex work/plain work/plain/AGENTS.md",
            "List Codex - home/.codex/memories/memory_summary.md",
            "Memory Codex - home/.codex/memories/notes/one.md",
            "Rule Claude - home/.claude/rules/tone.md",
            "Rule Claude app work/app/.claude/rules/web/forms.md",
            "Skill Claude - home/.claude/skills/draw/SKILL.md",
            "Skill Claude - shop/p/skills/help/SKILL.md",
            "Skill Claude app work/app/.claude/skills/ship/SKILL.md",
            "Skill Codex - home/.codex/skills/.system/make/SKILL.md",
        ]
        .map(str::to_owned)
        .to_vec();
        all.push(format!("List Claude app {memory}/MEMORY.md"));
        all.push(format!("Memory Claude app {memory}/a.md"));
        // Of two copies of a skill of claude.ai the newest one, or any where both are as new.
        let own: Vec<String> = disk
            .named(&found)
            .into_iter()
            .filter(|own| !own.contains("synced"))
            .collect();
        assert_eq!(disk.named(&found).len(), own.len() + 1);
        all.sort();
        assert_eq!(own, all);
        let names: Vec<_> = found
            .projects
            .iter()
            .map(|own| (own.name.as_str(), own.chats, own.git))
            .collect();
        assert_eq!(
            names,
            [
                ("app", 2, true),
                ("work/plain", 1, false),
                ("else/plain", 1, false)
            ]
        );
        let around = found
            .files
            .iter()
            .find(|file| file.path.ends_with("work/CLAUDE.md"))
            .unwrap();
        assert_eq!(around.within.as_deref(), Some(disk.at("work").as_str()));
        let below = found
            .files
            .iter()
            .find(|file| file.path.ends_with("src/CLAUDE.md"))
            .unwrap();
        assert_eq!(below.within.as_deref(), Some("src"));
        let of = |name: &str| {
            found
                .files
                .iter()
                .find(|file| file.path.contains(name))
                .unwrap()
                .of
                .clone()
        };
        assert_eq!(
            [of("docx"), of("/help/"), of(".system"), of("/draw/")],
            [Of::Synced, Of::Plugin("p".into()), Of::Agent, Of::Yours]
        );
    }

    /// All a linked account of Codex keeps to itself are its memories, and Codex reads the instructions it
    /// is told instead of a project's own in their place.
    #[test]
    fn a_linked_codex_has_memories_of_its_own() {
        let disk = Disk::new(&[
            ("home/.codex/AGENTS.md", "Codex"),
            ("home/.codex/memories/a.md", "Memory"),
            ("profiles/codex/one/AGENTS.md", "The same by a link"),
            ("profiles/codex/one/memories/a.md", "Its own"),
            ("profiles/codex/one/memories/memory_summary.md", "Its list"),
            ("work/app/.git/HEAD", "ref"),
            ("work/app/AGENTS.md", "App"),
            ("work/app/AGENTS.override.md", "Mine"),
        ]);
        let found = disk.gather(&[("work/app", None)]);
        assert_eq!(
            disk.named(&found),
            [
                "Instructions Codex - home/.codex/AGENTS.md",
                "Instructions Codex app work/app/AGENTS.override.md",
                "List Codex - profiles/codex/one/memories/memory_summary.md",
                "Memory Codex - home/.codex/memories/a.md",
                "Memory Codex - profiles/codex/one/memories/a.md",
            ]
        );
        let accounts = found.files.iter().filter(|file| file.account.is_some());
        assert_eq!(accounts.count(), 2);
    }

    /// What lies on a disk that is away is not gone.
    #[cfg(windows)]
    #[test]
    fn the_memories_of_a_disk_that_is_away_are_left_alone() {
        let away = ('D'..='Z').find(|drive| !Path::new(&format!("{drive}:/")).exists());
        let Some(away) = away else { return };
        let disk = Disk::new(&[]);
        let memory = format!("home/.claude/projects/{away}--work-app/memory/a.md");
        disk.write(&memory, "Memory");
        disk.write(&format!("{}/b.md", disk.memory("work/gone")), "Memory");
        let found = disk.gather(&[]);
        let left: Vec<&str> = found.left.iter().map(|own| file_name(&own.path)).collect();
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(!found.left[0].path.contains(&format!("{away}--")));
    }

    #[test]
    fn the_memories_of_a_folder_that_is_gone_are_told_apart() {
        let disk = Disk::new(&[("work/other/x.txt", "x"), ("work/kept/.git/HEAD", "ref")]);
        for (of, name) in [
            ("work/gone", "a.md"),
            ("work/other", "b.md"),
            ("trees/old", "c.md"),
        ] {
            disk.write(&format!("{}/{name}", disk.memory(of)), "Memory");
        }
        disk.write(
            "home/.claude/projects/ssh-6480dd71/memory/d.md",
            "Another computer's",
        );
        let found = disk.gather(&[("work/gone", None), ("trees/lost", Some("work/kept"))]);
        // No chat worked in the other one, whose folder is there: a project as any.
        let projects: Vec<_> = found
            .projects
            .iter()
            .map(|own| (own.name.as_str(), own.there, own.chats))
            .collect();
        assert_eq!(
            projects,
            [("gone", false, 1), ("kept", true, 1), ("other", true, 0)]
        );
        assert_eq!(disk.own(&found).count(), 1);
        let mut left: Vec<_> = found
            .left
            .iter()
            .map(|own| (own.of.clone(), own.files.len()))
            .collect();
        left.sort();
        let old = project_key(
            &disk
                .at("trees/old")
                .replace('/', std::path::MAIN_SEPARATOR_STR),
        );
        let mut own = vec![(disk.at("work/gone"), 1), (old, 1)];
        own.sort();
        assert_eq!(left, own);
        // A worktree that is gone is still one of its project.
        let ground = Ground::new(None, "");
        let lost = ground.plain(&disk.at("trees/lost"));
        assert_eq!(found.checkouts[&lost], ground.plain(&disk.at("work/kept")));
    }

    #[test]
    fn a_worktree_leads_to_its_repository_however_it_names_it() {
        assert_eq!(
            leads(
                "C:/trees/one",
                "gitdir: C:\\work\\app\\.git\\worktrees\\one\n"
            )
            .as_deref(),
            Some("C:/work/app/.git/worktrees/one")
        );
        assert_eq!(
            leads("/trees/one", "gitdir: ../../work/app/.git/worktrees/one").as_deref(),
            Some("/work/app/.git/worktrees/one")
        );
        assert_eq!(leads("/a", "nothing"), None);
        let disk = Disk::new(&[
            ("work/app/.git/HEAD", "ref"),
            ("work/app/sub/.git", "gitdir: ../.git/modules/sub"),
        ]);
        let ground = Ground::new(None, "");
        let (main, git, top) = main_of(&ground, &disk.at("work/app/sub"));
        // A repository within another is a project of its own.
        assert_eq!(
            (main, git, top),
            (disk.at("work/app/sub"), true, disk.at("work/app/sub"))
        );
        assert!(Path::new(&main_of(&ground, &disk.at("work")).0).ends_with("work"));
    }
}
