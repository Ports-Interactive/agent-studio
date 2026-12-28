//! One file opened: all it says, how it came to be, who read it since and what it leads to.
//!
//! What a chat wrote is told with the words of its user it was for. A file of a repository was often
//! written before any chat is known, or by hand: its commits tell of those times.
use super::{
    found::File,
    kinds::{file_name, Agent, Kind},
    ledger::Ledger,
    look::Files,
    overview::{leads_to, Writer},
    tally::{Tallies, Tally},
    told::Told,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// How long after a chat wrote a file a commit still is of what it wrote, in seconds.
const COMMITTED: i64 = 2 * 24 * 60 * 60;

/// Something that was made of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub at: i64,
    pub added: u32,
    pub removed: u32,
    /// There was none before, or none after.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// The chat that did, none where that is not known, and the reply it did it in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<Writer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    /// What its user had asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// What the commit says it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// A chat that read the file or had it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reader {
    pub id: String,
    pub title: String,
    pub last: i64,
    /// In how many of its replies.
    pub times: u32,
}

/// A file another one names.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Lead {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What was made of it, the last first.
    pub story: Vec<Event>,
    /// The chats that read it, the last first.
    pub readers: Vec<Reader>,
    pub leads: Vec<Lead>,
    /// What it names that is not there.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dead: Vec<String>,
    /// How many other files a skill's folder holds, which go with it, and what tells all of them from
    /// anything else it might hold.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub others: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
}

/// A commit that changed the file.
#[derive(Clone, Debug, Default, PartialEq)]
struct Commit {
    at: i64,
    says: String,
    added: u32,
    removed: u32,
    fresh: bool,
}

const LOG: [&str; 5] = [
    "log",
    "--no-merges",
    "--format=%x1e%ct%x1f%s",
    "--numstat",
    "--summary",
];

/// The commits of an answer of `git log` to `LOG`.
fn commits(answer: &str) -> Vec<Commit> {
    let each = answer.split('\u{1e}').filter_map(|own| {
        let mut lines = own.lines();
        let (at, says) = lines.next()?.split_once('\u{1f}')?;
        let mut commit = Commit {
            at: at.parse().ok()?,
            says: says.trim().to_owned(),
            ..Commit::default()
        };
        for line in lines {
            let mut counts = line.split('\t');
            let added = counts
                .next()
                .and_then(|count| count.trim().parse::<u32>().ok());
            if let (Some(added), Some(removed)) =
                (added, counts.next().and_then(|own| own.parse::<u32>().ok()))
            {
                commit.added += added;
                commit.removed += removed;
            }
            commit.fresh |= line.trim_start().starts_with("create mode");
        }
        Some(commit)
    });
    each.collect()
}

/// What chats wrote and what commits brought, as one story, the last first.
fn together(mut wrote: Vec<Event>, commits: Vec<Commit>) -> Vec<Event> {
    for commit in commits {
        // The last chat that wrote it before the commit is whose that is, unless that was long before.
        let own = wrote
            .iter_mut()
            .filter(|event| event.chat.is_some() || event.commit.is_none());
        let own =
            own.filter(|event| event.at <= commit.at + 60 && commit.at - event.at < COMMITTED);
        match own.max_by_key(|event| event.at) {
            Some(event) => {
                event.commit.get_or_insert(commit.says);
            }
            None => wrote.push(Event {
                at: commit.at,
                added: commit.added,
                removed: commit.removed,
                fresh: commit.fresh,
                commit: Some(commit.says),
                ..Event::default()
            }),
        }
    }
    wrote.sort_by_key(|event| std::cmp::Reverse(event.at));
    wrote
}

/// What the chats made of a file, each of its replies.
fn wrote(tally: &Tally, ledger: &Ledger) -> Vec<Event> {
    let chats: Vec<_> = ledger.chats.iter().collect();
    let own = tally.wrote.iter().filter_map(|change| {
        let (id, kept) = chats.get(change.chat)?;
        let part = kept.chat.parts.get(change.part)?;
        let there = kept.file.is_some();
        Some(Event {
            at: change.own.at,
            added: change.own.added,
            removed: change.own.removed,
            fresh: change.own.fresh,
            deleted: change.own.deleted,
            chat: there.then(|| Writer {
                id: (*id).clone(),
                title: kept.chat.title.clone(),
            }),
            reply: part.ids.get(change.own.reply as usize).cloned(),
            asked: change
                .own
                .asked
                .and_then(|at| part.asked.get(at as usize))
                .cloned(),
            commit: None,
        })
    });
    own.collect()
}

/// The files `told` names, and those that are not there. A memory leads to those of its folder; a rule or
/// instructions to whatever of its project, or of every project, is called so.
fn leads(
    file: &File,
    told: &Told,
    (files, empty): (&[File], &[File]),
    names: &dyn Fn(&File) -> String,
) -> (Vec<Lead>, Vec<String>) {
    let folder = super::overview::list_folder(&file.path);
    let mut own: Vec<Lead> = Vec::new();
    let mut add = |to: &File| {
        if to.path != file.path && !own.iter().any(|known| known.path == to.path) {
            own.push(Lead {
                path: to.path.clone(),
                name: names(to),
            });
        }
    };
    if let Some(folder) = folder {
        let named = |path: &str| {
            let rest = path.strip_prefix(folder)?.strip_prefix('/')?;
            Some(rest.to_lowercase())
        };
        let within = |own: &File| named(&own.path);
        let there: HashMap<String, &File> = files
            .iter()
            .filter_map(|own| Some((within(own)?, own)))
            .collect();
        let mut known: HashSet<String> = there.keys().cloned().collect();
        known.extend(empty.iter().filter_map(|file| named(&file.path)));
        let from = within(file).unwrap_or_default();
        for link in &told.links {
            let to = leads_to(link, &from, &known);
            if let Some(to) = to.and_then(|name| there.get(&name)) {
                add(to);
            }
        }
        let dead = super::overview::dead(told, &file.path, &known);
        let dead = dead.into_iter().cloned().collect();
        return (own, dead);
    }
    for link in &told.links {
        let link = link
            .trim_start_matches("./")
            .trim_start_matches("~/")
            .to_lowercase();
        let mut named = files.iter().filter(|own| {
            let near = own.project == file.project || own.project.is_none();
            let path = own.path.to_lowercase();
            near && (path.ends_with(&format!("/{link}")) || path.ends_with(&format!("/{link}.md")))
        });
        if let Some(to) = named.next() {
            add(to);
        }
    }
    (own, vec![])
}

/// A repository, and what a file is called in it.
type InGit = (String, String);

/// Opens the file at `path`, or tells of a skill that has none by what stands for its path. Answers with it
/// where its commits are to be asked for.
pub fn open(
    files: &Files,
    tallies: &Tallies,
    ledger: &Ledger,
    own: &super::overview::Overview,
    path: &str,
) -> Result<(Opened, Option<InGit>), String> {
    let item = own
        .items
        .iter()
        .find(|item| item.path == path)
        .ok_or("This file is not there any more.")?;
    let names: HashMap<&str, &str> = own
        .items
        .iter()
        .map(|item| (item.path.as_str(), item.name.as_str()))
        .collect();
    let mut opened = Opened {
        path: path.to_owned(),
        ..Opened::default()
    };
    let file = files.found.files.iter().find(|file| file.path == path);
    let made = super::look::made(files, tallies, ledger);
    let nobody = File {
        path: path.to_owned(),
        kind: Kind::Skill,
        agent: Agent::Claude,
        of: super::found::Of::Agent,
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
    let tally = match file {
        Some(file) => made.tally_of(file, item.loads),
        // One that comes with its agent goes by its name.
        None => made.skill(&[&item.name], &nobody),
    };
    let chats: Vec<_> = ledger.chats.iter().collect();
    let mut readers: Vec<Reader> = tally
        .by
        .iter()
        .filter_map(|by| {
            let (id, kept) = chats.get(by.chat)?;
            kept.file.as_ref()?;
            Some(Reader {
                id: (*id).clone(),
                title: kept.chat.title.clone(),
                last: by.last,
                times: by.times,
            })
        })
        .collect();
    readers.sort_by_key(|own| std::cmp::Reverse(own.last));
    opened.readers = readers;
    opened.story = wrote(&tally, ledger);
    let Some(file) = file else {
        return Ok((opened, None));
    };
    let text = files
        .ground
        .text(path)
        .ok_or("This file is not there any more.")?;
    let told = Told::of(&text, file.kind, file.agent);
    let called = |file: &File| {
        names.get(file.path.as_str()).map_or_else(
            || file_name(&file.path).to_owned(),
            |name| (*name).to_owned(),
        )
    };
    let all = (files.found.files.as_slice(), files.found.empty.as_slice());
    (opened.leads, opened.dead) = leads(file, &told, all, &called);
    if file.kind == Kind::Skill {
        if let Some((count, holds)) = super::propose::others(&files.ground.afresh(), path) {
            opened.others = Some(count).filter(|count| *count > 0);
            opened.holds = Some(holds);
        }
    }
    opened.why = told.why.clone();
    opened.version = Some(told.version());
    opened.text = Some(text);
    let project = file.project.map(|at| &files.found.projects[at]);
    let kept =
        project.filter(|own| own.git && file.kind != Kind::Memory && file.kind != Kind::List);
    let kept = kept.map(|project| {
        let within = super::tally::in_project(path, &project.path).unwrap_or(path);
        (project.path.clone(), within.to_owned())
    });
    Ok((opened, kept))
}

/// What git says of the commits that changed a file.
pub async fn log(place: &crate::worktrees::Place, project: &str, within: &str) -> String {
    let args: Vec<&str> = LOG.iter().copied().chain(["--", within]).collect();
    let answer = crate::worktrees::git(place, project, &args, &[], None).await;
    answer.map_or(String::new(), |own| {
        String::from_utf8_lossy(&own).into_owned()
    })
}

/// The file with its commits in its story.
pub fn with_commits(mut opened: Opened, answer: &str) -> Opened {
    opened.story = together(opened.story, commits(answer));
    opened
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_is_of_the_chat_that_wrote_it() {
        let answer = "\u{1e}2000000\u{1f}feat: more\n\n3\t1\tCLAUDE.md\n\u{1e}1000000\u{1f}docs: first\n\n12\t0\tCLAUDE.md\n create mode 100644 CLAUDE.md\n\u{1e}500000\u{1f}odd\n\n-\t-\ta.png\n";
        let commits = commits(answer);
        assert_eq!(commits.len(), 3);
        assert_eq!(
            (commits[0].added, commits[0].removed, commits[0].fresh),
            (3, 1, false)
        );
        assert_eq!(
            (commits[1].added, commits[1].fresh, commits[1].says.as_str()),
            (12, true, "docs: first")
        );
        let wrote = |at, id: &str| Event {
            at,
            chat: Some(Writer {
                id: id.into(),
                title: id.into(),
            }),
            ..Event::default()
        };
        let story = together(
            vec![
                wrote(1_990_000, "one"),
                wrote(1_999_000, "two"),
                wrote(2_500_000, "three"),
            ],
            commits,
        );
        let told: Vec<_> = story
            .iter()
            .map(|own| {
                (
                    own.at,
                    own.chat.as_ref().map(|chat| chat.id.as_str()),
                    own.commit.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            told,
            [
                (2_500_000, Some("three"), None),
                (1_999_000, Some("two"), Some("feat: more")),
                (1_990_000, Some("one"), None),
                (1_000_000, None, Some("docs: first")),
                (500_000, None, Some("odd")),
            ]
        );
    }
}
