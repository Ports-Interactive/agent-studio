//! What a computer says of the files that tell its agents something (`context_files` in the core), as the
//! window reads it.
use gpui_kit::SharedString;
use serde::Deserialize;
use std::{cmp::Reverse, collections::HashSet};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Instructions,
    List,
    Rule,
    #[default]
    Memory,
    Skill,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Loads {
    Start,
    Touch,
    #[default]
    Look,
    Use,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Agent {
    #[default]
    Claude,
    Codex,
}

/// Whose a file is.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Of {
    #[default]
    Yours,
    Plugin(SharedString),
    Synced,
    Agent,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Off {
    Off,
    Name,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Flag {
    Never,
    Unused,
    Lost,
    Dead,
    Long,
    Large,
    Near,
    Cut,
    Nowhere,
    Same,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Used {
    pub chats: usize,
    pub times: u32,
    pub last: Option<i64>,
    pub weeks: Vec<u32>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Writer {
    pub id: SharedString,
    pub title: SharedString,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    pub path: SharedString,
    pub kind: Kind,
    pub agent: Agent,
    pub of: Of,
    pub name: SharedString,
    /// Which of the projects it is for, none for one of all of them.
    pub project: Option<usize>,
    pub within: Option<SharedString>,
    /// The account that keeps it to itself.
    pub account: Option<SharedString>,
    pub loads: Loads,
    pub tokens: u64,
    /// What a skill takes of every start while it is on, and one that is listed by its name alone.
    pub listed: Option<u64>,
    pub named: Option<u64>,
    pub about: Option<SharedString>,
    pub off: Option<Off>,
    pub used: Used,
    pub changed: i64,
    pub writer: Option<Writer>,
    pub flags: Vec<Flag>,
    pub paths: Vec<SharedString>,
    /// The memories it leads to, by their places among all. An app of before says nothing of them.
    pub leads: Vec<usize>,
    pub version: SharedString,
}

impl Item {
    /// Whether its user may change it: what comes with an agent or a plugin comes back by itself.
    pub fn is_yours(&self) -> bool {
        self.of == Of::Yours
    }

    pub fn has(&self, flag: Flag) -> bool {
        self.flags.contains(&flag)
    }

    /// What it takes: of a skill, what every chat has of it.
    pub fn size(&self) -> u64 {
        match self.off {
            Some(Off::Off) if self.kind == Kind::Skill => 0,
            _ => self.named.or(self.listed).unwrap_or(self.tokens),
        }
    }

    /// Whether it can be left out: a memory and a list of them have no switch.
    pub fn can_switch(&self) -> bool {
        match self.kind {
            Kind::Skill => true,
            Kind::Rule | Kind::Instructions => self.agent == Agent::Claude,
            Kind::Memory | Kind::List => false,
        }
    }

    pub fn can_delete(&self) -> bool {
        self.is_yours() && self.kind != Kind::List
    }

    pub fn can_move(&self) -> bool {
        self.kind == Kind::Memory && self.agent == Agent::Claude && self.project.is_some()
    }

    /// Whether nobody can tell which chats had it: those of an account that keeps to itself are not told from
    /// the others.
    pub fn is_untold(&self) -> bool {
        self.account.is_some() && self.loads == Loads::Start && self.used.chats == 0
    }

    /// What every chat it is for has of it before a word was said.
    pub fn begins(&self) -> u64 {
        match (self.off, self.loads) {
            (Some(Off::Off), _) => 0,
            (_, Loads::Start) => self.tokens,
            _ => self.named.or(self.listed).unwrap_or(0),
        }
    }
}

/// What these take off a start of a chat that has all of them. Nothing where there is no such chat, as of the
/// skills of two projects, two agents or two accounts.
pub fn one_start(items: &[&Item]) -> u64 {
    let own = || items.iter().filter(|item| item.begins() > 0);
    let agents: HashSet<Agent> = own().map(|item| item.agent).collect();
    let places = own().filter(|item| item.project.is_some() || item.within.is_some());
    let places: HashSet<_> = places
        .map(|item| {
            (
                item.project,
                item.within.as_ref().filter(|_| item.project.is_none()),
            )
        })
        .collect();
    let shared = own().filter(|item| item.project.is_none());
    let accounts: HashSet<_> = shared.map(|item| &item.account).collect();
    match agents.len() < 2 && places.len() < 2 && accounts.len() < 2 {
        true => own().map(|item| item.begins()).sum(),
        false => 0,
    }
}

/// Files as a switch names them, each by what its reader saw it called.
pub fn shown(items: &[&Item]) -> serde_json::Value {
    let own = items.iter();
    own.map(|item| serde_json::json!({ "path": item.path, "name": item.name }))
        .collect()
}

/// What a chat of a project begins with, in tokens.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Start {
    pub agent: Option<u64>,
    pub skills: u64,
    pub instructions: u64,
    pub lists: u64,
}

impl Start {
    pub fn all(&self) -> u64 {
        self.agent.unwrap_or(0) + self.own()
    }

    /// Without what the agent itself takes.
    pub fn own(&self) -> u64 {
        self.skills + self.instructions + self.lists
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub name: SharedString,
    pub path: SharedString,
    pub folders: Vec<SharedString>,
    pub there: bool,
    pub git: bool,
    pub claude: Used,
    pub codex: Used,
    pub claude_start: Option<Start>,
    pub codex_start: Option<Start>,
}

impl Project {
    /// Whether the app made its folder for one Standalone chat.
    pub fn is_alone(&self) -> bool {
        let own = self.path.rsplit_once("/standalone/");
        own.is_some_and(|(_, id)| id.len() == 36 && !id.contains('/'))
    }

    /// What it is called: one of those as the sidebar calls them, and the root of a drive by its path.
    pub fn called(&self) -> SharedString {
        match () {
            () if self.is_alone() => "Standalone".into(),
            () if self.name.is_empty() => self.path.clone(),
            () => self.name.clone(),
        }
    }

    pub fn start(&self, agent: Agent) -> Option<&Start> {
        match agent {
            Agent::Claude => self.claude_start.as_ref(),
            Agent::Codex => self.codex_start.as_ref(),
        }
    }

    pub fn used(&self, agent: Agent) -> &Used {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Codex => &self.codex,
        }
    }
}

/// The memories of a project that is gone.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Gone {
    pub path: SharedString,
    /// What tells all its folder holds from anything else it might.
    pub version: SharedString,
    pub of: SharedString,
    pub files: usize,
    /// How many files lie with them that are none.
    pub others: usize,
    pub tokens: u64,
    pub same: usize,
    pub changed: i64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Reading {
    pub done: usize,
    pub of: usize,
}

/// A change that can be taken back.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Undoable {
    pub id: SharedString,
    pub at: i64,
    pub says: SharedString,
}

/// What an agent was asked to look into.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Begun {
    pub id: SharedString,
    pub at: i64,
    pub about: SharedString,
    /// The chat of its agent.
    pub chat: Option<SharedString>,
    /// How many of its changes were made and stand.
    pub done: usize,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Look {
    pub items: Vec<Item>,
    pub projects: Vec<Project>,
    /// Chats without a folder.
    pub nowhere: Option<Project>,
    pub gone: Vec<Gone>,
    pub since: i64,
    pub at: i64,
    /// Every chat has been read once: until then nobody can tell what was never used.
    pub counted: bool,
    /// The agents that can be asked to look into it there.
    pub asks: Vec<Agent>,
    /// How far along the chats are it is yet to count.
    pub reading: Option<Reading>,
    pub undo: Vec<Undoable>,
    pub proposals: Vec<Begun>,
}

impl Look {
    pub fn item(&self, path: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.path == path)
    }

    /// Whether this tells of other files than `before`, or of a change that was made or taken back: more than of who
    /// used them.
    pub fn is_news(&self, before: &Self) -> bool {
        let files = |look: &'_ Self| look.items.len();
        let is_same = |(own, other): (&Item, &Item)| {
            let of = |item: &'_ Item| (item.off, item.listed, item.named);
            own.path == other.path
                && own.version == other.version
                && own.name == other.name
                && of(own) == of(other)
        };
        files(self) != files(before)
            || self.undo != before.undo
            || self.proposals != before.proposals
            || !self.items.iter().zip(&before.items).all(is_same)
    }

    pub fn project_of(&self, item: &Item) -> Option<&Project> {
        self.projects.get(item.project?)
    }

    /// The projects that are there and have files of their own, by their places among all, those with the
    /// most chats first. With `others` also repositories that have none yet: agents make many a folder for
    /// a chat or two, which is no project of anybody's.
    pub fn named(&self, others: bool) -> Vec<(usize, &Project)> {
        let own: HashSet<usize> = self.items.iter().filter_map(|item| item.project).collect();
        let is = |at: &usize, project: &Project| own.contains(at) || others && project.git;
        let all = self.projects.iter().enumerate();
        let mut all: Vec<_> = all
            .filter(|(at, project)| project.there && is(at, project))
            .collect();
        all.sort_by_key(|(_, own)| Reverse(own.claude.chats + own.codex.chats));
        all
    }
}

/// Something that was made of a file.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Event {
    pub at: i64,
    pub added: usize,
    pub removed: usize,
    pub fresh: bool,
    pub deleted: bool,
    pub chat: Option<Writer>,
    pub reply: Option<SharedString>,
    pub asked: Option<SharedString>,
    pub commit: Option<SharedString>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Reader {
    pub id: SharedString,
    pub title: SharedString,
    pub last: i64,
    pub times: u32,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Lead {
    pub path: SharedString,
    pub name: SharedString,
}

/// One file with all that is known of it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Opened {
    pub path: SharedString,
    pub text: Option<SharedString>,
    pub version: Option<SharedString>,
    pub why: Option<SharedString>,
    pub story: Vec<Event>,
    pub readers: Vec<Reader>,
    pub leads: Vec<Lead>,
    pub dead: Vec<SharedString>,
    /// How many other files the folder of a skill holds, and what tells all of them from any others.
    pub others: Option<usize>,
    pub holds: Option<SharedString>,
}

/// What came of a change.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Done {
    pub done: usize,
    /// What takes it back: none for several changes at once.
    pub undo: Option<SharedString>,
    /// The version of the one file that was written.
    pub version: Option<SharedString>,
    pub left: Vec<Left>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Left {
    pub path: SharedString,
    pub why: SharedString,
}

/// What an agent is started with.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Asked {
    pub id: SharedString,
    pub folder: SharedString,
    pub title: SharedString,
    pub message: SharedString,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    pub lines: Vec<SharedString>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProposedFile {
    pub path: SharedString,
    pub name: SharedString,
    pub project: Option<SharedString>,
    pub kind: SharedString,
    pub added: usize,
    pub removed: usize,
    pub hunks: Vec<Hunk>,
    pub was: u64,
    pub now: u64,
    pub changed: bool,
    /// How many other files go with a skill that is deleted.
    pub others: Option<usize>,
    /// A list whose lines go or come with the memories of the change, by itself.
    pub itself: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProposedSkill {
    pub name: SharedString,
    pub to: Option<Off>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Proposed {
    pub id: SharedString,
    pub title: SharedString,
    pub why: SharedString,
    pub files: Vec<ProposedFile>,
    pub skills: Vec<ProposedSkill>,
    /// How many tokens less every chat it is for begins with, below nothing for more.
    pub less: i64,
    /// Why it cannot be made as it is.
    pub trouble: Option<SharedString>,
    pub done: bool,
    pub undo: Option<SharedString>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Proposal {
    pub id: SharedString,
    pub at: i64,
    pub about: SharedString,
    pub chat: Option<SharedString>,
    /// Its agent has said what belongs together, or tried to.
    pub ready: bool,
    pub trouble: Option<SharedString>,
    pub summary: SharedString,
    pub changes: Vec<Proposed>,
    /// What all that can be made yet takes off a start, where one chat has all of it.
    pub less: i64,
    pub strays: Vec<SharedString>,
    /// Whether all its chat did is known by now, which comes a moment after it was saved.
    pub counted: Option<bool>,
    /// Its chat replies, as the computer says that runs it.
    pub works: bool,
}
