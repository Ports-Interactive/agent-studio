//! What an agent proposes to change of all this (the user, 2026-12-27: "the agents do all the
//! investigation and gives a proposal of what to change before making any actual changes").
//!
//! The agent works on copies: a folder of this app's data gets one of every file it is to look at, by
//! its project, with what is known of each (`facts.json`) and how to go about it. It changes the copies
//! as it would the files, and says in `proposal.json` which changes belong together and why. What
//! differs from the files then is the proposal. Nothing of it reaches them before their user has said
//! yes to it, change by change, and all of that can be taken back. A copy nobody can read is no change:
//! it would be taken for one that is gone. And a change that lacks a part its agent names is none either:
//! what goes with it would go alone.
use super::{
    change::{listed, relisted, At, Changing, Done, Left},
    found::Of,
    ground::Ground,
    kinds::{agent_of, file_name, kind_of, slashed, Agent, Kind, Loads},
    ledger::Ledger,
    look::Files,
    overview::{begins, begins_named, Flag, Item, Overview},
    switches::{self, Off},
    tokens::tokens,
    told::Told,
};
use crate::memories::{diff, files::version};
use crate::protocol::file_changes::Hunk;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

const FOLDER: &str = "context-proposals";
/// The folder all of their agents' chats work in, by whose name the sidebar has these together: each has
/// a folder of its own there.
const CHATS: &str = "Context";
const VERSION: u32 = 2;
const COPIES: &str = "files";
const FACTS: &str = "facts.json";
const GUIDE: &str = "HOW-TO.md";
const ANSWER: &str = "proposal.json";
const GONE: &str = "This proposal is not there any more.";
const MORE: &str = "There are other changes by now.";
const WORKS: &str = "Its agent still looks into it.";

/// The agents that can be kept to their copies on this computer (`keeper`): Codex asks its gate on a
/// pipe of Windows, those in its distributions too.
pub const AGENTS: &[Agent] = match cfg!(windows) {
    true => &[Agent::Claude, Agent::Codex],
    false => &[Agent::Claude],
};

/// The folder all agents of proposals work in, by an app's data.
pub fn chats(data: &Path) -> PathBuf {
    data.join(FOLDER).join(CHATS)
}

/// What an agent is to look at.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Ask {
    /// The folders of the projects, every one of them and what is for all of them where that is none.
    pub projects: Vec<String>,
    /// These files alone.
    pub files: Vec<String>,
    /// What its user wants of it, in their own words.
    pub words: String,
}

/// A file of the proposal as it was when that began.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Copied {
    /// Where the copy lies, and the file.
    copy: String,
    path: String,
    kind: Kind,
    text: String,
}

/// What the agent of a proposal got, which nothing changes after.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Copies {
    files: Vec<Copied>,
    /// Where new files of a folder of copies go: beside those there are, and where each kind of them lies that a
    /// project, or all of them, may yet have none of.
    folders: BTreeMap<String, String>,
    places: BTreeMap<String, String>,
}

/// What is told of a proposal without going through its copies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Head {
    version: u32,
    environment: String,
    at: i64,
    about: String,
    /// The changes their user said yes to, by what they were, with what takes each back.
    #[serde(default)]
    done: BTreeMap<String, Option<String>>,
    /// The chat of its agent.
    #[serde(default)]
    chat: Option<String>,
}

/// A proposal as a window lists it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Begun {
    pub id: String,
    /// The folder of its copies, as this computer names it.
    pub folder: String,
    pub at: i64,
    pub about: String,
    /// The chat of its agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// How many of its changes were made and stand: one whose files said so already leaves nothing else that tells it.
    pub done: usize,
}

/// What an agent is started with.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Asked {
    pub id: String,
    /// The folder its chat works in, as its environment names it.
    pub folder: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedFile {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// `added`, `deleted` or `updated`, as an edit has it.
    pub kind: &'static str,
    pub added: usize,
    pub removed: usize,
    pub hunks: Vec<Hunk>,
    /// The tokens of it before and after.
    pub was: u64,
    pub now: u64,
    /// Somebody changed the file since.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub changed: bool,
    /// How many other files go with a skill that is deleted: all its folder holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub others: Option<usize>,
    /// It is a list whose lines come and go with the memories of the change, which no agent wrote.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub itself: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProposedSkill {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Off>,
}

fn is_none(count: &i64) -> bool {
    *count == 0
}

/// One change of the proposal.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Proposed {
    /// What tells it from the others, and from itself once its agent made it another.
    pub id: String,
    pub title: String,
    pub why: String,
    pub files: Vec<ProposedFile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<ProposedSkill>,
    /// How many tokens less a chat begins with that has all it is about, below nothing for more. None where no
    /// chat has: what it takes off the starts of two projects is no number of either.
    #[serde(skip_serializing_if = "is_none")]
    pub less: i64,
    /// Why it cannot be made as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
    /// Its user said yes to it, and what takes it back.
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Proposal {
    pub id: String,
    pub folder: String,
    pub at: i64,
    pub about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Its agent has said what belongs together.
    pub ready: bool,
    pub summary: String,
    pub changes: Vec<Proposed>,
    /// The same as of each change of all that can be made yet.
    #[serde(skip_serializing_if = "is_none")]
    pub less: i64,
    /// The files its agent changed themselves, against what it was told, and whether all that its chat did by now
    /// is known: it is read a moment after it was saved.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub strays: Vec<String>,
    pub counted: bool,
    /// Its agent works on it now, as this computer knows, which runs it: nothing of it can be made before that ends.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub works: bool,
    /// Why nobody can tell what belongs together.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
}

/// What the agent writes.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    summary: String,
    changes: Vec<AnswerChange>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AnswerChange {
    title: String,
    why: String,
    files: Vec<String>,
    skills: BTreeMap<String, String>,
}

/// `name` as a folder may be called.
fn plain(name: &str) -> String {
    let own: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let own = own.trim_matches(['.', ' ']).to_owned();
    if own.is_empty() {
        "-".into()
    } else {
        own
    }
}

const EVERY: &str = "every project";
/// The folder of the copies of what is told further down in a project.
const BELOW: &str = "folders";

/// The folder of the copies of each project, no two alike.
fn bases(projects: &[String]) -> Vec<String> {
    let mut taken: HashSet<String> = HashSet::from([EVERY.to_owned()]);
    let own = projects.iter().map(|name| {
        let base = plain(name);
        let mut own = base.clone();
        for more in 2.. {
            if taken.insert(own.to_lowercase()) {
                break;
            }
            own = format!("{base} {more}");
        }
        own
    });
    own.collect()
}

/// Which file a copy is of, for its agent to know: told so that no script writes there by it.
fn original(files: &Files, item: &Item, projects: &[super::overview::Place]) -> String {
    let project = item.project.and_then(|at| projects.get(at));
    let within = |folder: &str| super::uses::within(&item.path, folder).map(str::to_owned);
    if let Some((project, rest)) = project.and_then(|own| Some((own, within(&own.path)?))) {
        return format!("{}: {rest}", project.name);
    }
    match within(&files.ground.home) {
        Some(rest) => format!("home folder: {rest}"),
        None => format!("disk: {}", item.path),
    }
}

/// Where the copy of a file lies: by its project, whose folder is one of `bases`, and by what it is.
fn copy_of(item: &Item, bases: &[String]) -> String {
    let base = item.project.and_then(|at| bases.get(at));
    let base = base.map_or(EVERY, |base| base.as_str());
    let parts: Vec<&str> = item.path.split('/').collect();
    let last = parts.last().copied().unwrap_or_default();
    match item.kind {
        Kind::Rule => format!("{base}/rules/{}.md", item.name),
        Kind::Memory | Kind::List => {
            let folder = crate::memories::folder_of(&item.path);
            let within = folder.map_or(last, |folder| &item.path[folder.len() + 1..]);
            format!("{base}/memory/{within}")
        }
        Kind::Skill => {
            let folder = parts.iter().rev().nth(1).copied().unwrap_or(&item.name);
            let agent = if item.agent == Agent::Codex {
                "codex skills"
            } else {
                "skills"
            };
            format!("{base}/{agent}/{folder}/SKILL.md")
        }
        Kind::Instructions => match (&item.within, item.project) {
            (Some(within), Some(_)) => format!("{base}/{BELOW}/{within}/{last}"),
            (Some(around), None) => format!("{base}/around {}/{last}", plain(around)),
            _ => format!("{base}/{last}"),
        },
    }
}

/// The folder of the copies of a proposal.
fn place(data: &Path, id: &str) -> Result<PathBuf, String> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| GONE)?;
    Ok(chats(data).join(id.to_string()))
}

/// Where the app keeps what it knows of one, out of its agent's way: what is told of it, and the texts its
/// copies were made of.
fn kept(data: &Path, id: &str) -> Result<(PathBuf, PathBuf), String> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| GONE)?;
    let own = data.join(FOLDER);
    Ok((
        own.join(format!("{id}.json")),
        own.join(format!("{id}-files.json")),
    ))
}

/// The proposal `id`, which is one of this environment's.
fn head_of(data: &Path, environment: &str, id: &str) -> Result<Head, String> {
    let text = std::fs::read(kept(data, id)?.0).map_err(|_| GONE)?;
    let own: Head = serde_json::from_slice(&text).map_err(|_| GONE)?;
    let is = own.version == VERSION && own.environment == environment;
    is.then_some(own).ok_or(GONE.into())
}

fn copies_of(data: &Path, id: &str) -> Result<Copies, String> {
    let text = std::fs::read(kept(data, id)?.1).map_err(|_| GONE)?;
    serde_json::from_slice(&text).map_err(|_| GONE.into())
}

fn keep(place: &Path, own: &impl Serialize) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("The proposal could not be kept: {error}");
    let folder = place.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    serde_json::to_writer(&mut file, own).map_err(|error| error.to_string())?;
    file.persist(place).map_err(|error| failed(error.error))?;
    Ok(())
}

/// Notes which chat the agent of a proposal is of.
pub fn has_begun(data: &Path, environment: &str, id: &str, chat: &str) -> Result<(), String> {
    let mut head = head_of(data, environment, id)?;
    head.chat = Some(chat.to_owned());
    keep(&kept(data, id)?.0, &head)
}

/// The chat of a proposal's agent, where that is known.
pub fn chat_of(data: &Path, environment: &str, id: &str) -> Result<Option<String>, String> {
    head_of(data, environment, id).map(|head| head.chat)
}

fn when(at: Option<i64>) -> Value {
    at.filter(|at| *at > 0).map_or(Value::Null, |at| {
        json!(&crate::workflows::js::iso(at * 1000)[..10])
    })
}

fn said(flag: Flag) -> &'static str {
    match flag {
        Flag::Never => "nobody read it since it was written, two weeks ago or more",
        Flag::Unused => "nobody used it",
        Flag::Lost => "its MEMORY.md leads to it by no way",
        Flag::Dead => "it names files that are not there",
        Flag::Long => "longer than an agent reads at once (25,000 tokens)",
        Flag::Large => "Claude Code warns of instructions this large (40,000 characters)",
        Flag::Near => "nearly as long as Claude Code reads (200 lines, 25 KB)",
        Flag::Cut => "longer than its agent reads: the rest is lost",
        Flag::Nowhere => "a rule for files the project does not have",
        Flag::Same => "another file says the very same",
    }
}

fn loads(own: Loads) -> &'static str {
    match own {
        Loads::Start => "at every start",
        Loads::Touch => "with certain files",
        Loads::Look => "when looked up",
        Loads::Use => "when used; its description at every start",
    }
}

const HOW: &str = r#"# How to go about it

This folder holds copies of files that tell coding agents what to do and what they know: CLAUDE.md and
AGENTS.md, rules, skills and memories. Look into them, and propose what to change. The user reads your
proposal change by change and says yes or no to each: only then does the app change the files themselves.

## What is here

- `files/`: a copy of each file, by project. `every project` holds what all of them have.
- `facts.json`: for each copy the file it is of (`original`), when it loads, its size in tokens, how many chats
  used it and when last, who wrote it, and what the app finds wrong with it. Also the skills you cannot
  change, only switch: those of claude.ai, of plugins and of the agent itself. `switchedAs` is what a skill
  is switched by; one without it cannot be. `otherFiles` go with a skill whose SKILL.md you delete.

## What to do

1. Read `facts.json` first, then the files that matter most: what loads at every start costs in every chat.
2. Find out before you propose. Whether a rule or a memory still holds, the project itself tells: its folder is
   in `facts.json`. Read there whatever you need.
3. Change the copies in `files/` as you would the files: edit them, delete them, add new ones beside them.
4. Write `proposal.json`:

```json
{
  "summary": "One or two plain sentences: what gets better.",
  "changes": [
    { "title": "Join three notes about builds", "why": "They say the same.", "files": ["app/memory/builds.md", "app/memory/build-traps.md"] },
    { "title": "List one skill by name alone, turn one off", "why": "Nobody has used them.", "skills": { "pptx": "name-only", "docx": "off" } }
  ]
}
```

## What holds

- Change nothing outside this folder, and never the files themselves: not with a tool, a command or a script.
  Copies are UTF-8 text; a file you delete is one you propose to delete.
- Paths in `files` begin below `files/`, with the folder of the project. Name every file a change is made of,
  those you delete too: one that names a file that is not there, or one of another change, cannot be made. Name
  as well what you left as it is and a change rests on, as a note that says all that another did which you
  delete: should it change meanwhile, that one is not made. Each change stands by itself: the user may take one
  and leave another.
- A new file goes beside the copies of its kind: `rules/`, `memory/`, `skills/<name>/SKILL.md`,
  `folders/<folder>/CLAUDE.md` of a project, or of `every project`.
- A memory's line in MEMORY.md comes and goes with the memory by itself. Edit MEMORY.md only where the list
  itself is what a change is about.
- Lose nothing that still holds. What you join or shorten must keep every fact somebody could need, the words
  of the user, and the reasons. When you are not sure that something is outdated, say so and leave it.
- Titles and reasons are short and plain. Say in your answer what you found; the app shows the changes themselves.
- When the user writes to you afterwards, change the copies and `proposal.json` again.
"#;

/// Makes the copies for an agent and says what it is told.
pub fn begin(
    files: &Files,
    overview: &Overview,
    ask: &Ask,
    environment: &str,
    data: &Path,
) -> Result<Asked, String> {
    let projects: Vec<String> = overview
        .projects
        .iter()
        .map(|own| own.name.clone())
        .collect();
    let chosen: HashSet<usize> = overview
        .projects
        .iter()
        .enumerate()
        .filter(|(_, own)| ask.projects.contains(&own.path))
        .map(|(at, _)| at)
        .collect();
    let is_in = |item: &&Item| {
        let named = ask.files.is_empty() || ask.files.contains(&item.path);
        let of = ask.projects.is_empty() || item.project.is_some_and(|at| chosen.contains(&at));
        // Codex keeps its memories by itself, and what comes back by itself is not changed here.
        let codex = item.agent == Agent::Codex && matches!(item.kind, Kind::Memory | Kind::List);
        named && of && !codex && item.account.is_none()
    };
    let items: Vec<&Item> = overview.items.iter().filter(is_in).collect();
    let yours = |item: &&&Item| item.of == Of::Yours && !item.version.is_empty();
    if !items.iter().any(|item| yours(&item)) {
        return Err("There is nothing of yours to look at.".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let made = copies(
        files,
        overview,
        ask,
        environment,
        data,
        (&id, &items, &projects, &chosen),
    );
    if made.is_err() {
        // Nobody asks for what is there of it.
        let (head, texts) = kept(data, &id)?;
        let _ = (std::fs::remove_file(head), std::fs::remove_file(texts));
        let _ = std::fs::remove_dir_all(place(data, &id)?);
    }
    made
}

/// The id of a proposal, the files it is about, what the projects are called, and which are chosen.
type Chosen<'a> = (&'a str, &'a [&'a Item], &'a [String], &'a HashSet<usize>);

fn copies(
    files: &Files,
    overview: &Overview,
    ask: &Ask,
    environment: &str,
    data: &Path,
    (id, items, projects, chosen): Chosen,
) -> Result<Asked, String> {
    let folder = place(data, id)?;
    let failed = |error: std::io::Error| format!("The copies could not be made: {error}");
    std::fs::create_dir_all(folder.join(COPIES)).map_err(failed)?;
    let head = Head {
        version: VERSION,
        environment: environment.to_owned(),
        at: super::look::now(),
        about: about(ask, overview, items.len()),
        done: BTreeMap::new(),
        chat: None,
    };
    let bases = bases(projects);
    let mut record = Copies {
        places: places(files, overview, &bases),
        ..Copies::default()
    };
    let mut taken: HashSet<String> = HashSet::new();
    let mut facts: Vec<Value> = Vec::new();
    for item in items {
        let project = item.project.map(|at| projects[at].as_str());
        let mut fact = json!({
            "project": project.unwrap_or(EVERY), "kind": item.kind, "agent": item.agent,
            "loads": loads(item.loads), "tokens": item.tokens, "usedByChats": item.used.chats,
            "lastUsed": when(item.used.last), "changed": when(Some(item.changed)),
            "writtenByChat": item.writer.as_ref().map(|own| &own.title),
            "findings": item.flags.iter().map(|flag| said(*flag)).collect::<Vec<_>>(),
        });
        if let Some(listed) = item.listed {
            fact["tokensAtEveryStart"] = json!(listed);
        }
        if let Some(off) = item.off {
            fact["switched"] = json!(if off == Off::Off { "off" } else { "name-only" });
        }
        if !item.paths.is_empty() {
            fact["forFiles"] = json!(item.paths);
        }
        let is_yours = item.of == Of::Yours && !item.version.is_empty();
        let text = match is_yours {
            true => files.ground.text(&item.path),
            false => None,
        };
        if is_yours && text.is_none() {
            // It went meanwhile, or is no text.
            continue;
        }
        if item.kind == Kind::Skill {
            let skill = match item.agent {
                Agent::Claude => switches::skill(item, &overview.items, &[]).ok(),
                Agent::Codex => None,
            };
            if let Some(skill) = skill {
                fact["switchedAs"] = json!(skill.name);
            }
            if let Some((others, _)) = others(&files.ground, &item.path).filter(|_| is_yours) {
                fact["otherFiles"] = json!(others);
            }
        }
        match text {
            Some(text) => {
                let mut copy = copy_of(item, &bases);
                // Two of one name, as projects of one name have: each gets a place of its own.
                let mut more = 2;
                while !taken.insert(copy.to_lowercase()) {
                    copy = format!("{more} {}", copy_of(item, &bases));
                    more += 1;
                }
                let own = folder.join(COPIES).join(&copy);
                if let Some(up) = own.parent() {
                    std::fs::create_dir_all(up).map_err(failed)?;
                }
                std::fs::write(&own, &text).map_err(failed)?;
                if let (Some((copies, _)), Some((real, _))) =
                    (copy.rsplit_once('/'), item.path.rsplit_once('/'))
                {
                    record
                        .folders
                        .entry(copies.to_owned())
                        .or_insert_with(|| real.to_owned());
                }
                fact["file"] = json!(copy);
                fact["original"] = json!(original(files, item, &overview.projects));
                record.files.push(Copied {
                    copy,
                    path: item.path.clone(),
                    kind: item.kind,
                    text,
                });
            }
            None => {
                fact["skill"] = json!(item.name);
                fact["about"] = json!(item.about);
                fact["keptBy"] = match &item.of {
                    Of::Plugin(name) => json!(format!("the plugin {name}")),
                    Of::Synced => json!("claude.ai"),
                    _ => json!("the agent"),
                };
            }
        }
        facts.push(fact);
    }
    let is_of = |at: usize| {
        let named = chosen.is_empty() || chosen.contains(&at);
        named && items.iter().any(|item| item.project == Some(at))
    };
    let of = overview.projects.iter().enumerate();
    let of = of.filter(|(at, own)| own.there && is_of(*at));
    let of = of.map(|(_, own)| {
        json!({
            "project": own.name, "folder": own.path, "chats": own.claude.chats + own.codex.chats,
            "claudeStart": own.claude_start, "codexStart": own.codex_start,
        })
    });
    let facts = json!({"projects": of.collect::<Vec<_>>(), "files": facts});
    let write = |name: &str, text: String| std::fs::write(folder.join(name), text).map_err(failed);
    write(
        FACTS,
        serde_json::to_string_pretty(&facts).unwrap_or_default(),
    )?;
    let words = ask.words.trim();
    let wish = match words {
        "" => String::new(),
        words => format!("\n## What the user wants of it\n\n{words}\n"),
    };
    write(GUIDE, format!("{HOW}{wish}"))?;
    let (place_of_head, place_of_texts) = kept(data, id)?;
    keep(&place_of_texts, &record)?;
    keep(&place_of_head, &head)?;
    let wants = match words {
        "" => String::new(),
        words => format!("\n\n{words}"),
    };
    let about = &head.about;
    // Told whole: an agent that is only told a name looks for it elsewhere first.
    let copies = slashed(&named(files, &folder));
    Ok(Asked {
        title: format!("Tidy up {about}"),
        message: format!(
            "Look into {about} and propose what to change. Work on the copies in {copies}, and read \
             {GUIDE} there first. Change none of the files themselves: I say yes or no to each of \
             your changes.{wants}"
        ),
        folder: named(files, &chats(data)),
        id: id.to_owned(),
    })
}

/// Where new files go of which there may be none yet, by the folders of copies: what a project keeps, and what
/// is for all of them.
fn places(files: &Files, overview: &Overview, bases: &[String]) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    let mut put = |copy: String, real: String| drop(all.insert(copy, real));
    let root = |agent: Agent| {
        let mut roots = files.roots.iter();
        let own = roots.find(|root| root.agent == agent && root.account.is_none());
        own.map(|root| root.path.clone())
    };
    if let Some(own) = root(Agent::Claude) {
        for name in ["rules", "skills", "CLAUDE.md"] {
            put(format!("{EVERY}/{name}"), format!("{own}/{name}"));
        }
    }
    if let Some(own) = root(Agent::Codex) {
        put(format!("{EVERY}/codex skills"), format!("{own}/skills"));
        put(format!("{EVERY}/AGENTS.md"), format!("{own}/AGENTS.md"));
    }
    let projects = overview.projects.iter().zip(bases);
    for (project, base) in projects.filter(|(own, _)| own.there) {
        let own = &project.path;
        put(format!("{base}/{BELOW}"), own.clone());
        for name in ["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md"] {
            put(format!("{base}/{name}"), format!("{own}/{name}"));
        }
        for name in ["rules", "skills"] {
            put(format!("{base}/{name}"), format!("{own}/.claude/{name}"));
        }
        put(
            format!("{base}/codex skills"),
            format!("{own}/.agents/skills"),
        );
        if let Some(memory) = files.memory_folder(own, None) {
            put(format!("{base}/memory"), memory);
        }
    }
    all
}

/// How many files lie beside the text of the skill at `path`, in its folder and those within it, and what
/// tells all of them from anything else that might lie there. None where nobody can tell.
pub fn others(ground: &Ground, path: &str) -> Option<(usize, String)> {
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let (count, holds) = ground.holds(folder)?;
    // Its text itself is none of them.
    Some((count.max(1) - 1, holds))
}

/// What a proposal is about that has `count` files, in a few words.
fn about(ask: &Ask, overview: &Overview, count: usize) -> String {
    let named: Vec<&str> = overview
        .projects
        .iter()
        .filter(|own| ask.projects.contains(&own.path))
        .map(|own| own.name.as_str())
        .collect();
    match (ask.files.len(), named.as_slice()) {
        (1, _) => {
            let own = overview.items.iter().find(|item| item.path == ask.files[0]);
            own.map_or("one file of my context".into(), |item| item.name.clone())
        }
        (0, []) => "all my context".into(),
        (0, [one]) => format!("the context of {one}"),
        (0, more) => format!("the context of {}", more.join(", ")),
        (_, _) => super::many(count, "file of my context", "files of my context"),
    }
}

/// A folder of this computer as the environment names it: one of Windows lies under `/mnt` in WSL.
fn named(files: &Files, folder: &Path) -> String {
    let own = slashed(&folder.to_string_lossy());
    let own = own.strip_prefix("//?/").unwrap_or(&own).to_owned();
    match (&files.ground.wsl, own.split_once(":/")) {
        (Some(_), Some((drive, rest))) => format!("/mnt/{}/{rest}", drive.to_lowercase()),
        (None, _) if cfg!(windows) => own.replace('/', "\\"),
        _ => own,
    }
}

/// The proposals of an environment, the last first.
pub fn begun(files: &Files, data: &Path, environment: &str) -> Vec<Begun> {
    let own = heads(data)
        .into_iter()
        .filter(|(_, head)| head.environment == environment);
    let own = own.filter_map(|(id, head)| {
        Some(Begun {
            folder: named(files, &place(data, &id).ok()?),
            id,
            at: head.at,
            about: head.about,
            chat: head.chat,
            done: head.done.len(),
        })
    });
    let mut own: Vec<Begun> = own.collect();
    own.sort_by_key(|own| std::cmp::Reverse(own.at));
    own
}

/// What is told of every proposal there is, by its id.
fn heads(data: &Path) -> Vec<(String, Head)> {
    let entries = std::fs::read_dir(data.join(FOLDER));
    let entries = entries.into_iter().flatten().flatten();
    let own = entries.filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let id = name.strip_suffix(".json")?;
        uuid::Uuid::parse_str(id).ok()?;
        let head: Head = serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok()?;
        (head.version == VERSION).then(|| (id.to_owned(), head))
    });
    own.collect()
}

/// By the name of each copy which of the files it is of, none for a new one, and what it says now, none for one
/// that is gone.
type Differing = BTreeMap<String, (Option<usize>, Option<String>)>;

/// What became of the copies: each that says something else, is gone, or was not there, and the names of what
/// else lies there, which tells no agent anything. Fails for any that cannot be read, which would pass for one
/// its agent deleted.
fn differing(folder: &Path, record: &Copies) -> Result<(Differing, Vec<String>), String> {
    let base = folder.join(COPIES);
    let called = |path: &Path| {
        let own = path.strip_prefix(&base).unwrap_or(path);
        slashed(&own.to_string_lossy())
    };
    let failed = |path: &Path, why: &str| {
        let name = called(path);
        let name = if name.is_empty() { COPIES } else { &name };
        format!("The copy {name} {why}")
    };
    let mut found: BTreeMap<String, String> = BTreeMap::new();
    let (mut folders, mut strange) = (vec![base.clone()], Vec::new());
    while let Some(own) = folders.pop() {
        let unread = |error: std::io::Error| failed(&own, &format!("could not be read: {error}"));
        for entry in std::fs::read_dir(&own).map_err(unread)? {
            let entry = entry.map_err(unread)?;
            let path = entry.path();
            // Elsewhere than on Windows a name may have the signs of a path: nobody means the file that would be.
            let own = entry.file_name();
            if own.to_str().is_none_or(|own| own.contains('\\')) {
                return Err(failed(&path, "has a name that is none of a file."));
            }
            let name = called(&path);
            let is_copy = record.files.iter().any(|file| file.copy == name);
            let kind = entry.file_type().map_err(unread)?;
            if kind.is_dir() {
                if is_copy {
                    return Err(failed(&path, "is a folder."));
                }
                folders.push(path);
                continue;
            }
            // A picture, a script, or what a system puts everywhere.
            let ends = [".md", ".mdc"];
            let is_text = ends.iter().any(|end| name.to_lowercase().ends_with(end));
            if !is_copy && !is_text {
                strange.push(name);
                continue;
            }
            if !kind.is_file() {
                return Err(failed(&path, "is a link to a file elsewhere."));
            }
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                // Its agent deleted it just now.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(failed(&path, &format!("could not be read: {error}"))),
            };
            let text = String::from_utf8(bytes).map_err(|_| failed(&path, "is no UTF-8 text."))?;
            found.insert(name, text);
        }
    }
    let mut own = BTreeMap::new();
    for (at, file) in record.files.iter().enumerate() {
        match found.remove(&file.copy) {
            Some(text) if text == file.text => {}
            text => drop(own.insert(file.copy.clone(), (Some(at), text))),
        }
    }
    let new = found.into_iter();
    own.extend(new.map(|(name, text)| (name, (None, Some(text)))));
    Ok((own, strange))
}

/// The file a new copy would be: the very one of its name where that is known, beside those its folder has copies of, or
/// where its kind lies.
fn new_path(record: &Copies, copy: &str) -> Option<String> {
    let (folder, name) = copy.rsplit_once('/')?;
    if let Some(real) = record.places.get(copy) {
        return Some(real.clone());
    }
    if let Some(real) = record.folders.get(folder) {
        return Some(format!("{real}/{name}"));
    }
    let mut own = copy;
    loop {
        if let Some(real) = record.places.get(own) {
            return Some(format!("{real}{}", &copy[own.len()..]));
        }
        own = own.rsplit_once('/')?.0;
    }
}

struct Found {
    copy: String,
    /// The file it is of. For a new one nobody knows the place of, what it is called.
    path: String,
    /// Whether that says something to an agent, so that it can be made there.
    is_known: bool,
    at: Option<usize>,
    text: Option<String>,
    /// What the file said as its copy was made, none for a new one, and what it is to say, none for one that goes. A
    /// list whose lines went or came by itself with what was made of the proposal is no other one for that: it is told
    /// as it is by now, and as it is to be with these.
    was: Option<String>,
    now: Option<String>,
    /// All the folder of a skill holds that would go: how many other files, and what tells them from others.
    holds: Option<(usize, String)>,
    /// Nobody can tell that.
    is_unread: bool,
    /// The file says so by now, as one of a change that was made before its agent put them together otherwise.
    is_made: bool,
}

/// What an agent made of its copies.
struct Made {
    /// It has said what belongs together, or why nobody can tell what it said.
    ready: bool,
    trouble: Option<String>,
    summary: String,
    files: Vec<Found>,
    groups: Vec<Group>,
}

/// The same of each copy, with what else would go with a skill where `ground` is there to look at that.
fn found(
    ground: Option<&Ground>,
    folder: &Path,
    record: &Copies,
) -> Result<(Vec<Found>, Vec<String>), String> {
    let (own, strange) = differing(folder, record)?;
    let own = own.into_iter().map(|(copy, (at, text))| {
        let file = at.map(|at| &record.files[at]);
        let path = match file {
            Some(file) => Some(file.path.clone()),
            None => new_path(record, &copy).filter(|path| kind_of(path).is_some()),
        };
        let goes = file.filter(|file| text.is_none() && file.kind == Kind::Skill);
        let holds = goes
            .zip(ground)
            .map(|(file, ground)| others(ground, &file.path));
        let is_made = path
            .as_ref()
            .zip(ground)
            .is_some_and(|(path, ground)| match &text {
                Some(text) => ground.text(path).as_ref() == Some(text),
                None => ground.is_absent(path),
            });
        // A file that says nothing yet is there all the same.
        let nothing = path
            .as_ref()
            .zip(ground)
            .and_then(|(path, ground)| ground.text(path))
            .filter(String::is_empty);
        Found {
            was: file.map(|file| file.text.clone()).or(nothing),
            now: text.clone(),
            is_made,
            is_unread: matches!(holds, Some(None)),
            holds: holds.flatten(),
            is_known: path.is_some(),
            path: path.unwrap_or_else(|| copy.clone()),
            copy,
            at,
            text,
        }
    });
    let mut own: Vec<Found> = own.collect();
    let lists = (0..own.len()).filter(|at| {
        let own = &own[*at];
        own.is_known && !own.is_made && kind_of(&own.path) == Some(Kind::List)
    });
    let lists: Vec<usize> = lists.collect();
    for (at, ground) in lists.into_iter().filter_map(|at| Some((at, ground?))) {
        let list = &own[at];
        let Some(text) = &list.text else {
            continue;
        };
        let moved = ByItself::of(&own, &list.path);
        let (now, after) = (ground.text(&list.path), moved.told(text));
        let says = |own: &str| moved.makes(own, now.as_deref().unwrap_or_default());
        // One that was not there is made for the first memory that comes.
        let is_same =
            says(list.was.as_deref().unwrap_or_default()) && (now.is_some() || list.was.is_none());
        let is_made = now.is_some() && says(text);
        if is_same {
            (own[at].was, own[at].now) = (now, Some(after));
        }
        own[at].is_made |= is_made;
    }
    Ok((own, strange))
}

/// What went of the memories of a list and came to them with what was made of a proposal, whose lines went and came
/// with them.
struct ByItself {
    gone: Vec<String>,
    new: Vec<(String, Told)>,
}

impl ByItself {
    fn of(files: &[Found], list: &str) -> Self {
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        let memory = |own: &&Found| own.is_known && kind_of(&own.path) == Some(Kind::Memory);
        for file in files.iter().filter(|own| own.is_made).filter(memory) {
            let Some((_, name)) = listed(&file.path).filter(|(own, _)| own == list) else {
                continue;
            };
            match (file.at, &file.text) {
                (Some(_), None) => gone.push(name),
                (None, Some(text)) => new.push((name, Told::of(text, Kind::Memory, Agent::Claude))),
                _ => {}
            }
        }
        Self { gone, new }
    }

    /// A list with that done to it, up to the lines that went and with those that came at its end.
    fn both(&self, text: &str) -> (String, String) {
        let gone: Vec<&str> = self.gone.iter().map(String::as_str).collect();
        let new = self.new.iter();
        let new: Vec<(&str, &Told)> = new.map(|(name, told)| (name.as_str(), told)).collect();
        (relisted(text, &gone, &[]), relisted(text, &gone, &new))
    }

    fn told(&self, text: &str) -> String {
        self.both(text).1
    }

    /// Whether that is all that made `now` of a list that said `was`: its lines as they stood, and those that came
    /// behind them, whichever of these came first.
    fn makes(&self, was: &str, now: &str) -> bool {
        let (less, all) = self.both(was);
        let (less, all, now): (Vec<&str>, Vec<&str>, Vec<&str>) = (
            less.lines().collect(),
            all.lines().collect(),
            now.lines().collect(),
        );
        let came = |own: &[&str]| {
            let mut own: Vec<String> = own[less.len()..].iter().map(|own| (*own).into()).collect();
            own.sort();
            own
        };
        now.len() == all.len() && now.starts_with(&less) && came(&now) == came(&all)
    }
}

/// Whether a file a change rests on says what its agent read: a list also with what was done to it by itself.
fn still_says(now: Option<&str>, own: &Copied, files: &[Found]) -> bool {
    let is_list = || kind_of(&own.path) == Some(Kind::List);
    let makes = |now: &str| ByItself::of(files, &own.path).makes(&own.text, now);
    now.is_some_and(|now| now == own.text || is_list() && makes(now))
}

/// A change as its agent grouped it: which of the files that differ, and which skills.
#[derive(Default)]
struct Group {
    /// What its agent did not say what belongs to.
    is_rest: bool,
    title: String,
    why: String,
    files: Vec<usize>,
    /// The files it names and leaves as they are, by which of those that were copied they are: it rests on them.
    rests: Vec<usize>,
    skills: Vec<(String, Option<Off>)>,
    trouble: Option<String>,
}

/// The copy of this name, or the only one whose name ends so: some agents leave out the folder of the project.
fn meant<'a>(name: &'a str, copies: &[&'a str]) -> &'a str {
    let is_one = copies.iter().any(|own| own.eq_ignore_ascii_case(name));
    let end = format!("/{name}").to_ascii_lowercase();
    let ends = |own: &&&str| own.to_ascii_lowercase().ends_with(&end);
    let mut ends = copies.iter().filter(ends);
    match (is_one, ends.next(), ends.next()) {
        (false, Some(own), None) => own,
        _ => name,
    }
}

/// What an agent made of the copies in `folder`, as it grouped that.
fn made(ground: Option<&Ground>, folder: &Path, record: &Copies) -> Result<Made, String> {
    let (files, strange) = found(ground, folder, record)?;
    let answer = match std::fs::read(folder.join(ANSWER)) {
        Ok(text) => {
            let text = String::from_utf8_lossy(&text).into_owned();
            let own = serde_json::from_str::<Answer>(text.trim_start_matches('\u{FEFF}'));
            Some(own.map_err(|error| error.to_string()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => Some(Err(error.to_string())),
    };
    let (ready, answer, trouble) = match answer {
        None => (false, Answer::default(), None),
        Some(Ok(answer)) => (true, answer, None),
        Some(Err(error)) => {
            let why = format!("Its {ANSWER} says nothing: {error}.");
            (true, Answer::default(), Some(why))
        }
    };
    let copies = record.files.iter().map(|own| own.copy.as_str());
    let new = files.iter().filter(|own| own.at.is_none());
    let copies = copies.chain(new.map(|own| own.copy.as_str()));
    let copies: Vec<&str> = copies.chain(strange.iter().map(String::as_str)).collect();
    let mut left: HashSet<usize> = (0..files.len()).collect();
    let mut groups: Vec<Group> = Vec::new();
    for change in answer.changes {
        let (mut own, mut rests, mut trouble) = (Vec::new(), Vec::new(), None);
        for name in &change.files {
            let name = slashed(name);
            let name = name
                .trim_start_matches("./")
                .trim_start_matches(&format!("{COPIES}/"));
            let name = meant(name, &copies);
            let is = |copy: &str| copy.eq_ignore_ascii_case(name);
            let copied = record.files.iter().position(|file| is(&file.copy));
            match (files.iter().position(|own| is(&own.copy)), copied) {
                (Some(at), _) if left.remove(&at) => own.push(at),
                (Some(at), _) if own.contains(&at) => {}
                (Some(_), _) => {
                    trouble.get_or_insert(format!("{name} is of another change."));
                }
                (None, Some(at)) => rests.push(at),
                (None, None) if strange.iter().any(|own| is(own)) => {
                    let why = format!("{name} is none of the files an agent is told by.");
                    trouble.get_or_insert(why);
                }
                (None, None) => drop(trouble.get_or_insert(format!("There is no copy {name}."))),
            }
        }
        let skills = change.skills.into_iter().filter_map(|(name, state)| {
            let to = match state.as_str() {
                "off" => Some(Off::Off),
                "name-only" => Some(Off::Name),
                "on" => None,
                _ => {
                    let why = format!("Nobody knows how to have {name} {state}.");
                    trouble.get_or_insert(why);
                    return None;
                }
            };
            Some((name, to))
        });
        let skills: Vec<_> = skills.collect();
        if !own.is_empty() || !skills.is_empty() || trouble.is_some() {
            groups.push(Group {
                is_rest: false,
                title: change.title,
                why: change.why,
                files: own,
                rests,
                skills,
                trouble,
            });
        }
    }
    // What it changed and did not say is told of too.
    let mut left: Vec<usize> = left.into_iter().collect();
    left.sort_unstable();
    if !left.is_empty() {
        groups.push(Group {
            is_rest: true,
            title: "Also changed".into(),
            files: left,
            ..Group::default()
        });
    }
    for group in &mut groups {
        // Where nobody can tell what belongs together, any part of it may be half of something.
        group.trouble = trouble.clone().or(group.trouble.take());
        let mut unread = group.files.iter().map(|at| &files[*at]);
        if let Some(own) = unread.find(|own| own.is_unread) {
            let why = format!("Not all that goes with {} could be read.", own.copy);
            group.trouble.get_or_insert(why);
        }
        let lost = group
            .files
            .iter()
            .map(|at| &files[*at])
            .find(|own| !own.is_known);
        if let Some(lost) = lost {
            let why = format!("Nobody knows where {} would go.", lost.copy);
            group.trouble.get_or_insert(why);
        }
    }
    Ok(Made {
        ready,
        trouble,
        summary: answer.summary,
        files,
        groups,
    })
}

/// What tells a change from others: all it does.
fn mark(group: &Group, files: &[Found]) -> String {
    let mut own = String::new();
    for at in &group.files {
        let file = &files[*at];
        own.push_str(&file.path);
        own.push('\0');
        own.push_str(file.text.as_deref().unwrap_or("\u{1}"));
        own.push('\0');
    }
    for (name, to) in &group.skills {
        own.push_str(&format!("{name}\0{to:?}\0"));
    }
    version(&own)
}

/// A list of memories as it is before a change and after, by what is done with it by itself.
struct Relisted {
    path: String,
    /// The copy of a memory beside it.
    copy: String,
    before: String,
    after: String,
}

impl Relisted {
    fn hunks(&self) -> Vec<Hunk> {
        diff::hunks(&self.before, &self.after)
    }
}

/// What becomes by itself of the lists of the memories a change deletes or adds: a line goes with each that goes,
/// whatever else it says by now, and one comes with each that comes.
fn relists(ground: &Ground, group: &Group, files: &[Found]) -> Vec<Relisted> {
    let own: Vec<&Found> = group.files.iter().map(|at| &files[*at]).collect();
    /// A memory of a list, the names of those that go, and those that come.
    type Moved<'a> = (&'a Found, Vec<String>, Vec<(String, Told)>);
    let mut lists: BTreeMap<String, Moved> = BTreeMap::new();
    for file in own.iter().filter(|own| !own.is_made) {
        let memory = file.is_known && kind_of(&file.path) == Some(Kind::Memory);
        let Some((list, name)) = listed(&file.path).filter(|_| memory) else {
            continue;
        };
        let (_, gone, new) = lists.entry(list).or_insert((file, vec![], vec![]));
        match (file.at, &file.text) {
            (Some(_), None) => gone.push(name),
            (None, Some(text)) => new.push((name, Told::of(text, Kind::Memory, Agent::Claude))),
            _ => {}
        }
    }
    let lists = lists.into_iter().map(|(path, (beside, gone, new))| {
        // What its agent made of the list itself is written first.
        let theirs = own.iter().find(|own| own.path == path && !own.is_made);
        let before = theirs.and_then(|own| own.now.clone());
        let before = before.or_else(|| ground.text(&path)).unwrap_or_default();
        let gone: Vec<&str> = gone.iter().map(String::as_str).collect();
        let new: Vec<(&str, &Told)> = new
            .iter()
            .map(|(name, told)| (name.as_str(), told))
            .collect();
        Relisted {
            after: relisted(&before, &gone, &new),
            copy: beside.copy.clone(),
            before,
            path,
        }
    });
    lists.filter(|own| own.before != own.after).collect()
}

/// The same with what else would go or come with it, as its reader saw all of that: what lies in the folder of a
/// skill, the lines of a list, which skill is called so that would be switched, and what it rests on. Files nobody said
/// belong together are not what their agent put together, though they be the same.
fn seen_as(
    group: &Group,
    (files, record): (&[Found], &Copies),
    ground: &Ground,
    items: &[Item],
) -> String {
    let mut all: Vec<String> = Vec::new();
    if group.is_rest {
        all.push("\u{1}".into());
    }
    let rests = group.rests.iter().map(|at| &record.files[*at]);
    all.extend(rests.map(|own| format!("\u{2}{}", own.copy)));
    let holds = group
        .files
        .iter()
        .filter_map(|at| files[*at].holds.as_ref());
    all.extend(holds.map(|(_, holds)| holds.clone()));
    let mut tells = |path: &str, hunks: Vec<Hunk>| {
        let lines = hunks.into_iter().flat_map(|own| own.lines);
        all.push(path.to_owned());
        all.extend(lines.filter(|line| line.starts_with(['+', '-'])));
    };
    // What its agent makes of a list is more or less by what became of that by itself.
    for own in group.files.iter().map(|at| &files[*at]) {
        let is_list = kind_of(&own.path) == Some(Kind::List) && !own.is_made;
        if let (true, Some(was), Some(now)) = (is_list, &own.was, &own.now) {
            tells(&own.path, diff::hunks(was, now));
        }
    }
    for own in relists(ground, group, files) {
        tells(&own.path, own.hunks());
    }
    for (name, _) in &group.skills {
        let item = switches::called(name, items);
        all.push(item.map_or(String::new(), |item| item.path.clone()));
    }
    match all.is_empty() {
        true => mark(group, files),
        false => format!("{}.{}", mark(group, files), version(&all.join("\0"))),
    }
}

/// Whose starts something is a part of: of which agent, and in which project, or in the projects of which folder.
/// None for every one.
type Scope = (Agent, Option<String>);

/// What all of this takes off a start of a chat that has all of it, nothing where there is no such chat.
fn off_one_start(all: &[(Scope, i64)]) -> i64 {
    let own = || all.iter().filter(|(_, less)| *less != 0);
    let agents: HashSet<Agent> = own().map(|((agent, _), _)| *agent).collect();
    let projects: HashSet<&String> = own().filter_map(|((_, of), _)| of.as_ref()).collect();
    match agents.len() < 2 && projects.len() < 2 {
        true => own().map(|(_, less)| less).sum(),
        false => 0,
    }
}

/// Which agent reads a file that no look has found yet.
fn reader(path: &str, kind: Option<Kind>) -> Agent {
    let mut parts = path.split('/');
    match kind {
        Some(Kind::Instructions) => agent_of(file_name(path)),
        _ if parts.any(|part| matches!(part, ".codex" | ".agents")) => Agent::Codex,
        _ => Agent::Claude,
    }
}

/// The files of the environment the chat of a proposal wrote themselves.
fn strays(files: &Files, ledger: &Ledger, chat: Option<&str>) -> Vec<String> {
    let own = chat.and_then(|chat| ledger.chats.get(chat));
    let parts = own.into_iter().flat_map(|kept| &kept.chat.parts);
    let wrote: HashSet<String> = parts
        .flat_map(|part| {
            part.wrote
                .iter()
                .filter_map(|own| Some(files.keys.of(part.paths.get(own.path as usize)?)))
        })
        .collect();
    let known = files.found.files.iter().map(|file| &file.path);
    let mut strays: Vec<String> = known
        .filter(|path| wrote.contains(&files.keys.of(path)))
        .cloned()
        .collect();
    strays.sort();
    strays
}

/// What the files and skills of a change take of the starts they are a part of.
struct Starts<'a> {
    overview: &'a Overview,
    record: &'a Copies,
    files: &'a [Found],
}

impl Starts<'_> {
    fn item(&self, path: &str) -> Option<&Item> {
        self.overview.items.iter().find(|item| item.path == path)
    }

    /// Whose starts a file is a part of: one there is by where it is for, and a new one by the project whose
    /// copies it lies among.
    fn scope(&self, agent: Agent, copy: &str, item: Option<&Item>) -> Scope {
        let base = copy.split('/').next().unwrap_or_default();
        let project = item.and_then(|item| self.overview.projects.get(item.project?));
        let of = match (project, item) {
            (Some(project), _) => Some(project.path.clone()),
            (None, Some(item)) => item.within.clone(),
            (None, None) => {
                let own = self.record.places.get(&format!("{base}/{BELOW}"));
                own.cloned()
            }
        };
        (agent, of)
    }

    /// How much less each of them takes after the change. One that is both written and switched by it counts
    /// once, as it was and as it will be.
    fn less(&self, group: &Group, lists: &[Relisted]) -> Vec<(Scope, i64)> {
        let items = self.overview.items.as_slice();
        let switched = group.skills.iter();
        let switched =
            switched.filter_map(|(name, to)| Some((switches::called(name, items)?, *to)));
        let mut switched: Vec<(&Item, Option<Off>)> = switched.collect();
        // What it is switched to last is what it is.
        let mut known: HashSet<(&str, &str)> = HashSet::new();
        switched.reverse();
        switched.retain(|(item, _)| known.insert((&item.path, &item.name)));
        let takes = |name: &str, kind: Kind, off: Option<Off>, whole: u64| -> i64 {
            match (off, kind) {
                (None, _) => whole as i64,
                (Some(Off::Name), Kind::Skill) => begins_named(name) as i64,
                _ => 0,
            }
        };
        let mut all = Vec::new();
        let mut written: HashSet<&str> = HashSet::new();
        for own in group.files.iter().map(|at| &self.files[*at]) {
            let item = self.item(&own.path);
            let kind = item.map(|item| item.kind).or_else(|| kind_of(&own.path));
            let Some(kind) = kind.filter(|_| own.is_known && !own.is_made) else {
                continue;
            };
            written.insert(&own.path);
            let agent = item.map(|item| item.agent);
            let agent = agent.unwrap_or_else(|| reader(&own.path, Some(kind)));
            // One of a folder further down in its project comes as somebody works there.
            let below = own.copy.split('/').nth(1) == Some(BELOW);
            let name = item.map_or("", |item| item.name.as_str());
            let was = item.and_then(|item| item.off);
            let to = switched.iter().find(|(own_, _)| own_.path == own.path);
            let to = to.map_or(was, |(_, to)| *to);
            let of = |text: Option<&str>, off: Option<Off>| {
                let told = text.map(|text| Told::of(text, kind, agent));
                let whole = told.map(|told| begins(&own.path, kind, agent, &told, below));
                whole.map_or(0, |whole| takes(name, kind, off, whole))
            };
            let less = of(own.was.as_deref(), was) - of(own.now.as_deref(), to);
            all.push((self.scope(agent, &own.copy, item), less));
        }
        for (item, to) in switched {
            if !written.contains(item.path.as_str()) {
                let whole = item.listed.unwrap_or(0);
                let of = |off: Option<Off>| takes(&item.name, item.kind, off, whole);
                all.push((
                    self.scope(item.agent, "", Some(item)),
                    of(item.off) - of(to),
                ));
            }
        }
        for own in lists {
            let (kind, agent) = (Kind::List, Agent::Claude);
            let of = |text: &str| {
                let told = Told::of(text, kind, agent);
                begins(&own.path, kind, agent, &told, false) as i64
            };
            let scope = self.scope(agent, &own.copy, self.item(&own.path));
            all.push((scope, of(&own.before) - of(&own.after)));
        }
        all
    }
}

/// How many lines of a change begin with a sign.
fn count(hunks: &[Hunk], sign: char) -> usize {
    let lines = hunks.iter().flat_map(|hunk| &hunk.lines);
    lines.filter(|line| line.starts_with(sign)).count()
}

/// The proposal as its agent has it by now.
pub fn read(
    files: &Files,
    ledger: &Ledger,
    overview: &Overview,
    (data, environment): (&Path, &str),
    id: &str,
) -> Result<Proposal, String> {
    let items = overview.items.as_slice();
    let head = head_of(data, environment, id)?;
    let record = copies_of(data, id)?;
    let folder = place(data, id)?;
    let ground = files.ground.afresh();
    let Made {
        ready,
        trouble,
        summary,
        files: differs,
        groups,
    } = made(Some(&ground), &folder, &record)?;
    let known: HashMap<&str, &super::found::File> = files
        .found
        .files
        .iter()
        .map(|file| (file.path.as_str(), file))
        .collect();
    let shown = |at: &usize, done: bool| {
        let own = &differs[*at];
        let (was, now) = match done {
            true => {
                let was = own.at.map(|at| record.files[at].text.as_str());
                (was, own.text.as_deref())
            }
            false => (own.was.as_deref(), own.now.as_deref()),
        };
        let hunks = diff::hunks(was.unwrap_or_default(), now.unwrap_or_default());
        let agent = known.get(own.path.as_str()).map(|file| file.agent);
        let agent = agent.unwrap_or_else(|| reader(&own.path, kind_of(&own.path)));
        let (project, name) = match own.copy.split_once('/') {
            Some((project, name)) => (Some(project.to_owned()), name.to_owned()),
            None => (None, own.copy.clone()),
        };
        let others = own.holds.as_ref().map(|(count, _)| *count);
        ProposedFile {
            name,
            project,
            kind: match (was, now) {
                (None, _) => "added",
                (_, None) => "deleted",
                _ => "updated",
            },
            added: count(&hunks, '+'),
            removed: count(&hunks, '-'),
            hunks,
            was: was.map_or(0, |text| tokens(text, agent)),
            now: now.map_or(0, |text| tokens(text, agent)),
            // As it is now, whenever the others were looked at.
            changed: !done && !own.is_made && files.ground.text(&own.path).as_deref() != was,
            others: others.filter(|count| *count > 0 && !done),
            path: own.path.clone(),
            itself: false,
        }
    };
    // What is done with a list by itself, which its reader says yes to as well.
    let shown_list = |own: &Relisted| {
        let hunks = own.hunks();
        let (project, name) = own.copy.split_once('/').unwrap_or_default();
        let name = name.rsplit_once('/').map_or("", |(folder, _)| folder);
        ProposedFile {
            project: Some(project.to_owned()),
            name: format!("{name}/{}", file_name(&own.path)),
            kind: "updated",
            added: count(&hunks, '+'),
            removed: count(&hunks, '-'),
            hunks,
            was: tokens(&own.before, Agent::Claude),
            now: tokens(&own.after, Agent::Claude),
            path: own.path.clone(),
            itself: true,
            ..ProposedFile::default()
        }
    };
    let starts = Starts {
        overview,
        record: &record,
        files: &differs,
    };
    // All that can be made yet, as one change: what two of them do of one skill is taken off once.
    let mut yet = Group::default();
    let changes = groups.iter().map(|group| {
        let id = seen_as(group, (&differs, &record), &ground, items);
        let undo = head.done.get(&mark(group, &differs));
        let done = undo.is_some();
        let lists = match done {
            true => vec![],
            false => relists(&ground, group, &differs),
        };
        // What it rests on is another by now.
        let mut rests = group.rests.iter().map(|at| &record.files[*at]);
        let moved = rests.find(|own| !still_says(ground.text(&own.path).as_deref(), own, &differs));
        let moved = moved.map(|own| format!("{} was changed since, on which it rests.", own.copy));
        // So is one of its own files, over which nothing is written.
        let mut own = group.files.iter().map(|at| &differs[*at]);
        let newer = own.find(|own| !own.is_made && ground.text(&own.path) != own.was);
        let newer = newer.map(|own| format!("{} was changed since its agent read it.", own.copy));
        let trouble = group.trouble.clone().or(newer).or(moved);
        let trouble = trouble.filter(|_| !done);
        let told = match done {
            true => vec![],
            false => starts.less(group, &lists),
        };
        if trouble.is_none() && !done {
            yet.files.extend(&group.files);
            yet.skills.extend(group.skills.iter().cloned());
        }
        let skills = group.skills.iter().map(|(name, to)| ProposedSkill {
            name: name.clone(),
            to: *to,
        });
        Proposed {
            title: group.title.clone(),
            why: group.why.clone(),
            files: (group.files.iter().map(|at| shown(at, done)))
                .chain(lists.iter().map(shown_list))
                .collect(),
            skills: skills.collect(),
            less: off_one_start(&told),
            trouble,
            undo: undo.cloned().flatten(),
            done,
            id,
        }
    });
    let changes = changes.collect();
    let less = starts.less(&yet, &relists(&ground, &yet, &differs));
    Ok(Proposal {
        changes,
        less: off_one_start(&less),
        strays: strays(files, ledger, head.chat.as_deref()),
        counted: (head.chat.as_deref()).is_none_or(|chat| ledger.knows(data, chat)),
        chat: head.chat.clone(),
        folder: named(files, &folder),
        at: head.at,
        about: head.about.clone(),
        id: id.to_owned(),
        works: false,
        ready,
        trouble,
        summary,
    })
}

/// Makes the changes `chosen` of the proposal, each whole or not at all and as one that can be taken back:
/// a memory joined with another would be lost where only its deletion came through.
pub fn accept(
    files: &Files,
    environment: &str,
    data: &Path,
    id: &str,
    chosen: &[String],
    overview: &Overview,
    works: &dyn Fn(&str) -> bool,
) -> Result<Done, String> {
    let mut head = head_of(data, environment, id)?;
    // What it has made of its copies by now may be half of what it is about to.
    if head.chat.as_deref().is_some_and(works) {
        return Err(WORKS.into());
    }
    let items = files.called_now(&overview.items, &[]);
    let record = copies_of(data, id)?;
    let folder = place(data, id)?;
    let ground = files.ground.afresh();
    let Made {
        files: mut differs,
        groups,
        ..
    } = made(Some(&ground), &folder, &record)?;
    let seen = groups.iter();
    let seen = seen.map(|group| seen_as(group, (&differs, &record), &ground, &items));
    let seen: Vec<String> = seen.collect();
    // What its user said yes to is what they saw: another by now is asked about again.
    if chosen.iter().any(|own| !seen.contains(own)) {
        return Err(MORE.into());
    }
    // The skills it brings: one of them may be called as one that is switched.
    let new = differs
        .iter()
        .filter(|own| own.at.is_none() && own.is_known);
    let new = new.filter(|own| kind_of(&own.path) == Some(Kind::Skill));
    let new = new.filter(|own| reader(&own.path, Some(Kind::Skill)) == Agent::Claude);
    let new: Vec<String> = new.map(|own| own.path.clone()).collect();
    let mut all = Done::default();
    for (group, seen) in groups.iter().zip(seen) {
        let mark = mark(group, &differs);
        if !chosen.contains(&seen) || head.done.contains_key(&mark) {
            continue;
        }
        // Somebody may have gone on with its chat since the one before it.
        if head.chat.as_deref().is_some_and(works) {
            let (path, why) = (group.title.clone(), WORKS.into());
            all.left.push(Left { path, why });
            continue;
        }
        // One made before it may have made it another, though each was shown by itself: two memories may share a line of
        // their list, and what a skill is called may be what another is called by now.
        let ground = files.ground.afresh();
        if all.done > 0 {
            // What is there by now of a list its agent wrote is told by what was made so far.
            let count = differs.len();
            differs = found(Some(&ground), &folder, &record)?.0;
            if differs.len() != count {
                return Err(MORE.into());
            }
        }
        let items = files.called_now(&items, &new);
        let is_same = seen_as(group, (&differs, &record), &ground, &items) == seen;
        let trouble = group.trouble.clone();
        if let Some(why) = trouble.or((!is_same).then(|| MORE.to_owned())) {
            all.left.push(Left {
                path: group.title.clone(),
                why,
            });
            continue;
        }
        let lists = relists(&ground, group, &differs);
        let mut changing = Changing::new(files, environment, data);
        let skills = || files.called_now(&items, &new);
        let came = changing.whole(|changing| {
            makes(changing, group, (&differs, &record), &skills, &lists);
        });
        let done = changing.ends(|_| group.title.clone());
        all.left.extend(done.left);
        if !came {
            continue;
        }
        all.done += 1;
        // What takes one back is known by that one, and there is none for several.
        all.undo = done.undo.clone().filter(|_| all.done == 1);
        head.done.insert(mark, done.undo);
        if let Err(why) = keep(&kept(data, id)?.0, &head) {
            all.left.push(Left {
                path: group.title.clone(),
                why,
            });
        }
    }
    Ok(all)
}

/// Makes one change, up to the first part of it that fails. `lists` is what becomes of lists by itself with it.
fn makes(
    changing: &mut Changing,
    group: &Group,
    (files, record): (&[Found], &Copies),
    skills: &dyn Fn() -> Vec<Item>,
    lists: &[Relisted],
) {
    let own = group.files.iter().map(|at| &files[*at]);
    let own: Vec<&Found> = own.filter(|own| !own.is_made).collect();
    let mut each = own.iter();
    let left = each.find_map(|own| {
        let is_same = |now: Option<&str>| now == own.was.as_deref();
        stands(changing, &own.path, is_same).err()
    });
    let mut rests = group.rests.iter().map(|at| &record.files[*at]);
    let left = left.or_else(|| {
        rests.find_map(|own| {
            let is_same = |now: Option<&str>| still_says(now, own, files);
            stands(changing, &own.path, is_same).err()
        })
    });
    if let Some(left) = left {
        return changing.left.push(left);
    }
    // A switch has a skill by its name: one that comes, or is called so from now on, would be off from its next chat on,
    // which nobody said.
    let skills_of = own.iter().filter(|own| {
        let is_skill = own.text.is_some() && kind_of(&own.path) == Some(Kind::Skill);
        is_skill && reader(&own.path, Some(Kind::Skill)) == Agent::Claude
    });
    for own in skills_of {
        let folder = own.path.rsplit('/').nth(1).unwrap_or_default();
        let name = |text: &Option<String>| {
            let told = Told::of(text.as_ref()?, Kind::Skill, Agent::Claude);
            Some(told.name.unwrap_or_else(|| folder.to_owned()))
        };
        let (was, now) = (name(&own.was), name(&own.text));
        let Some(name) = now.filter(|now| was.as_ref() != Some(now)) else {
            continue;
        };
        let why = match changing.is_switched(&name, folder) {
            Ok(false) => continue,
            Ok(true) => {
                format!("Another skill is called {name} and switched, and so would this one be.")
            }
            Err(why) => why,
        };
        let path = own.path.clone();
        return changing.left.push(Left { path, why });
    }
    // What stays is written before what comes, whose lines a list may have by then, and before what goes. The lines of
    // these leave it before those of new ones come: so it was shown.
    let old = own.iter().filter(|own| own.at.is_some());
    let new = || own.iter().filter(|own| own.at.is_none());
    for file in old.chain(new()) {
        if let Some(text) = &file.now {
            changing.takes_on(&file.path, file.was.as_deref(), text);
        }
        if changing.has_left() {
            return;
        }
    }
    for file in own.iter().filter(|own| own.text.is_none()) {
        changing.delete(&[At {
            holds: file.holds.as_ref().map(|(_, holds)| holds.clone()),
            ..At::new(&file.path, version(file.was.as_deref().unwrap_or_default()))
        }]);
        if changing.has_left() {
            return;
        }
    }
    for file in new() {
        let memory = kind_of(&file.path) == Some(Kind::Memory);
        if let Some(text) = file.text.as_ref().filter(|_| memory) {
            changing.is_new(&file.path, text);
        }
        if changing.has_left() {
            return;
        }
    }
    // Whoever else writes a list meanwhile, what becomes of it is what its reader said yes to.
    for own in lists {
        let why = match changing.text(&own.path) {
            Ok(now) if now.as_deref().unwrap_or_default() == own.after => continue,
            Ok(_) => MORE.to_owned(),
            Err(why) => why,
        };
        let path = own.path.clone();
        return changing.left.push(Left { path, why });
    }
    // By what they are called once its files are made.
    let items = match group.skills.is_empty() {
        true => vec![],
        false => skills(),
    };
    for (name, to) in &group.skills {
        match switches::named(name, &items) {
            Ok(skill) => changing.skills(&[skill], *to),
            Err(why) => changing.left.push(Left {
                path: name.clone(),
                why,
            }),
        }
        if changing.has_left() {
            return;
        }
    }
}

/// Whether a file is still as it was when the agent got its copy, as `is_same` tells of what it says.
fn stands(
    changing: &Changing,
    path: &str,
    is_same: impl Fn(Option<&str>) -> bool,
) -> Result<(), Left> {
    let why = match changing.text(path) {
        Ok(now) if is_same(now.as_deref()) => return Ok(()),
        Ok(_) => "Changed since the agent looked at it.".to_owned(),
        Err(why) => why,
    };
    Err(Left {
        path: path.to_owned(),
        why,
    })
}

/// Notes that a change was taken back, which may be made again.
pub fn is_undone(data: &Path, undo: &str) {
    for (id, mut head) in heads(data) {
        let before = head.done.len();
        head.done.retain(|_, own| own.as_deref() != Some(undo));
        if head.done.len() != before {
            let _ = kept(data, &id).and_then(|(place, _)| keep(&place, &head));
        }
    }
}

/// Lets go of a proposal and its copies, unless it has changes to make by now that its reader, who would let
/// go of those of `seen`, knows nothing of. One whose copies nobody can read is put away by whoever knows
/// that: `unread`. The chat that made it stays.
pub fn dismiss(
    data: &Path,
    environment: &str,
    id: &str,
    seen: &[String],
    unread: bool,
) -> Result<(), String> {
    let head = head_of(data, environment, id)?;
    let folder = place(data, id)?;
    let made = copies_of(data, id).and_then(|record| made(None, &folder, &record));
    let made = match made {
        Err(_) if unread => None,
        made => Some(made?),
    };
    if let Some(made) = made {
        // What else a skill's folder holds by now is nothing its agent did.
        let seen: Vec<&str> = seen
            .iter()
            .filter_map(|own| own.split('.').next())
            .collect();
        let mut marks = made.groups.iter().map(|group| mark(group, &made.files));
        if marks.any(|own| !seen.contains(&own.as_str()) && !head.done.contains_key(&own)) {
            return Err(MORE.into());
        }
    }
    let (place, texts) = kept(data, id)?;
    std::fs::remove_file(place).map_err(|error| format!("It could not be deleted: {error}"))?;
    let _ = std::fs::remove_file(texts);
    std::fs::remove_dir_all(&folder).or_else(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!("The copies could not be deleted: {error}")),
    })
}
