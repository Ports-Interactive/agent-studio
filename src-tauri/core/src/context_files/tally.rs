//! How each file was used, told together from what every chat did (`ledger`): by how many chats and
//! replies, when, and who wrote it.
use super::{
    globs::Globs,
    keys::{self, Keys},
    ledger::Ledger,
    uses::{self, Part, Wrote},
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// How many weeks a use is told by, the last seven days the last of them.
pub const WEEKS: usize = 14;
const WEEK: i64 = 7 * 24 * 60 * 60;

/// How a chat used a file: which chat, in how many replies, and when it did last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct By {
    pub chat: usize,
    pub times: u32,
    pub last: i64,
}

/// What a chat made of a file in one of its replies.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub chat: usize,
    pub part: usize,
    pub own: Wrote,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub by: Vec<By>,
    pub wrote: Vec<Change>,
    weeks: [u32; WEEKS],
}

/// How a file was used, as a list of all shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Used {
    /// How many chats did, and in how many replies.
    pub chats: usize,
    pub times: u32,
    /// When the last did, in seconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<i64>,
    /// How often it was in each of the last weeks, the latest last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub weeks: Vec<u32>,
}

impl Tally {
    /// Counts a use of the chat that is gone through now.
    pub fn add(&mut self, chat: usize, at: i64, now: i64) {
        match self.by.last_mut().filter(|own| own.chat == chat) {
            Some(own) => {
                own.times += 1;
                own.last = own.last.max(at);
            }
            None => self.by.push(By {
                chat,
                times: 1,
                last: at,
            }),
        }
        let ago = (now - at).max(0) / WEEK;
        if let Some(week) = (WEEKS - 1).checked_sub(ago as usize) {
            self.weeks[week] += 1;
        }
    }

    pub fn used(&self) -> Used {
        let any = self.weeks.iter().any(|count| *count > 0);
        Used {
            chats: self.by.len(),
            times: self.by.iter().map(|own| own.times).sum(),
            last: self.by.iter().map(|own| own.last).max(),
            weeks: if any { self.weeks.to_vec() } else { vec![] },
        }
    }

    /// The same of those since `from`, for a file that is newer than the chats that count for it.
    pub fn since(&self, from: i64) -> Vec<By> {
        self.by
            .iter()
            .filter(|own| own.last >= from)
            .copied()
            .collect()
    }
}

/// The rules of a project that load with files, each by what it is told from others by.
pub type Rules = Vec<(String, Globs)>;

/// An environment of this computer, by its id: its distribution, none for the computer itself.
pub type Environments = HashMap<String, Option<String>>;

/// A use of a skill: the project of the chat, which chat, and when.
type Use = (Option<usize>, usize, i64);

#[derive(Debug, Default)]
pub struct Tallies {
    pub files: HashMap<String, Tally>,
    /// The skills by their agent (whether that is Claude) and their name.
    pub skills: HashMap<(bool, String), Vec<Use>>,
    /// The replies of each project by their agent: none for the chats that have no folder.
    pub projects: HashMap<(Option<usize>, bool), Tally>,
    /// When the first reply of all began.
    pub since: i64,
}

/// Tells the uses of the files `keys` tells apart. `project_of` has the project of a chat's folder and
/// `rules` those of each project that load with files.
pub fn tell(
    ledger: &Ledger,
    keys: &Keys,
    environments: &Environments,
    project_of: &dyn Fn(&str) -> Option<usize>,
    rules: &HashMap<usize, Rules>,
    now: i64,
) -> Tallies {
    let mut own = Tallies {
        since: i64::MAX,
        ..Tallies::default()
    };
    // A chat made of another has its replies too, which count once, and for the one that made them.
    let mut seen: HashSet<(String, i64, u32)> = HashSet::new();
    let mut chats: Vec<_> = ledger.chats.values().enumerate().collect();
    chats.sort_by_key(|(_, kept)| kept.chat.at);
    for (at, kept) in chats {
        let project = project_of(&kept.chat.folder);
        for (part_at, part) in kept.chat.parts.iter().enumerate() {
            let Some(by) = environments.get(&part.environment) else {
                continue;
            };
            let runs = part.runs_at();
            let run_at = |at: i64| runs.get(&at).copied().unwrap_or(0);
            let here = *by == keys.wsl;
            if here {
                let first = part.replies.first().copied().filter(|at| *at > 0);
                own.since = own.since.min(first.unwrap_or(i64::MAX));
                let folder = project.filter(|_| !kept.chat.folder.is_empty());
                let tally = own.projects.entry((folder, part.claude)).or_default();
                for reply in &part.replies {
                    if seen.insert(("reply".into(), *reply, run_at(*reply))) {
                        tally.add(at, *reply, now);
                    }
                }
                for (name, when) in &part.skills {
                    if seen.insert((format!("skill:{name}"), *when, run_at(*when))) {
                        let name = (part.claude, keys::skill(name));
                        own.skills
                            .entry(name)
                            .or_default()
                            .push((folder, at, *when));
                    }
                }
                if let Some(rules) = folder.and_then(|folder| rules.get(&folder)) {
                    comes(&mut own.files, (part, &run_at), rules, (at, now), &mut seen);
                }
            }
            let named: Vec<Option<String>> = part
                .paths
                .iter()
                .map(|path| Some(keys.of(&keys.own(path, by.as_deref())?)))
                .collect();
            let name = |at: u32| named.get(at as usize)?.clone();
            for (path, when) in part.reads.iter().chain(&part.came) {
                let Some(name) = name(*path) else { continue };
                if seen.insert((name.clone(), *when, run_at(*when))) {
                    own.files.entry(name).or_default().add(at, *when, now);
                }
            }
            for wrote in &part.wrote {
                let Some(name) = name(wrote.path) else {
                    continue;
                };
                if seen.insert((format!("wrote:{name}"), wrote.at, run_at(wrote.at))) {
                    let change = Change {
                        chat: at,
                        part: part_at,
                        own: wrote.clone(),
                    };
                    own.files.entry(name).or_default().wrote.push(change);
                }
            }
        }
    }
    for tally in own.files.values_mut() {
        tally.by.sort_by_key(|own| std::cmp::Reverse(own.last));
        tally.wrote.sort_by_key(|change| change.own.at);
    }
    if own.since == i64::MAX {
        own.since = now;
    }
    own
}

/// Counts the rules that came with the files a chat's older replies opened.
fn comes(
    files: &mut HashMap<String, Tally>,
    (part, run_at): (&Part, &dyn Fn(i64) -> u32),
    rules: &Rules,
    (chat, now): (usize, i64),
    seen: &mut HashSet<(String, i64, u32)>,
) {
    if part.touched.is_empty() {
        return;
    }
    for (name, globs) in rules {
        let own = part.touched.iter().filter(|(path, _)| globs.has(path));
        let last = own.map(|(_, at)| *at).max();
        let own = last.filter(|last| seen.insert((name.clone(), *last, run_at(*last))));
        if let Some(last) = own {
            files.entry(name.clone()).or_default().add(chat, last, now);
        }
    }
}

/// The path of a file within the folder of its project, as a rule names it.
pub fn in_project<'a>(path: &'a str, project: &str) -> Option<&'a str> {
    uses::within(path, project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_files::{ledger::Kept, uses::Chat};

    const NOW: i64 = 1_800_000_000;
    const DAY: i64 = 24 * 60 * 60;

    fn chat(folder: &str, parts: Vec<Part>) -> Kept {
        let (title, folder) = ("A chat".to_owned(), folder.to_owned());
        Kept {
            file: Some("f".into()),
            chat: Chat {
                title,
                folder,
                parts,
                ..Chat::default()
            },
        }
    }

    fn part(environment: &str) -> Part {
        Part {
            environment: environment.into(),
            claude: true,
            replies: vec![NOW - DAY],
            ..Part::default()
        }
    }

    fn told(ledger: &Ledger, wsl: Option<&str>, rules: &HashMap<usize, Rules>) -> Tallies {
        let keys = Keys {
            windows: wsl.is_none(),
            home: if wsl.is_none() {
                "C:/Users/me"
            } else {
                "/home/me"
            }
            .into(),
            wsl: wsl.map(str::to_owned),
            checkouts: HashMap::from([("e:/trees/one".into(), "c:/work/app".into())]),
            ..Keys::default()
        };
        let environments = HashMap::from([
            ("win".into(), None),
            ("linux".into(), Some("Ubuntu".into())),
        ]);
        let project =
            |folder: &str| (folder == "E:/trees/one" || folder == "C:/work/app").then_some(0);
        tell(ledger, &keys, &environments, &project, rules, NOW)
    }

    #[test]
    fn a_file_is_used_by_every_chat_whatever_it_calls_it() {
        let memory = "projects/C--work-app/memory/a.md";
        let mut ledger = Ledger::default();
        let one = Part {
            paths: vec![
                format!("C:/Users/me/.claude/{memory}"),
                "E:/trees/one/.claude/rules/web.md".into(),
            ],
            reads: vec![(0, NOW - 20 * DAY), (0, NOW - DAY), (1, NOW - DAY)],
            wrote: vec![Wrote {
                path: 0,
                at: NOW - DAY,
                added: 2,
                removed: 0,
                fresh: true,
                deleted: false,
                asked: None,
                reply: 0,
            }],
            skills: vec![("shop:draw".into(), NOW - DAY)],
            ..part("win")
        };
        let two = Part {
            paths: vec![format!("~/.claude/{memory}")],
            reads: vec![(0, NOW - 200 * DAY)],
            replies: vec![NOW - 200 * DAY],
            ..part("win")
        };
        let linux = Part {
            paths: vec![
                "/mnt/c/Users/me/.codex/memories/note.md".into(),
                "~/app/CLAUDE.md".into(),
            ],
            reads: vec![(0, NOW - DAY), (1, NOW - DAY)],
            ..part("linux")
        };
        ledger
            .chats
            .insert("1".into(), chat("E:/trees/one", vec![one.clone()]));
        ledger.chats.insert("2".into(), chat("", vec![two]));
        ledger
            .chats
            .insert("3".into(), chat("/home/me/app", vec![linux]));
        // One made of the first, with a reply of its own.
        let fork = Part {
            replies: vec![NOW - DAY, NOW],
            reads: vec![(0, NOW - 20 * DAY), (0, NOW - DAY), (0, NOW)],
            wrote: one.wrote.clone(),
            ..one
        };
        ledger
            .chats
            .insert("4".into(), chat("C:/work/app", vec![fork]));
        let own = told(&ledger, None, &HashMap::new());
        let used = own.files["c--work-app/a.md"].used();
        assert_eq!((used.chats, used.times, used.last), (3, 4, Some(NOW)));
        assert_eq!(
            (
                used.weeks.len(),
                used.weeks[WEEKS - 1],
                used.weeks[WEEKS - 3]
            ),
            (WEEKS, 2, 1)
        );
        assert_eq!(own.files["c--work-app/a.md"].wrote.len(), 1);
        assert_eq!(
            own.files["c:/work/app/.claude/rules/web.md"].used().chats,
            1
        );
        // A file of Windows a chat of the distribution read.
        assert_eq!(
            own.files["c:/users/me/.codex/memories/note.md"]
                .used()
                .chats,
            1
        );
        assert_eq!(own.skills[&(true, "shop:draw".into())].len(), 1);
        assert_eq!(own.projects[&(Some(0), true)].used().chats, 2);
        assert_eq!(own.projects[&(None, true)].used().chats, 1);
        assert_eq!(own.since, NOW - 200 * DAY);
        let linux = told(&ledger, Some("Ubuntu"), &HashMap::new());
        let keys: Vec<&String> = linux.files.keys().collect();
        assert_eq!(keys, ["/home/me/app/CLAUDE.md"]);
        assert!(linux.skills.is_empty());
    }

    /// Two replies may begin in one second, and those a fork took over are of the chat that made them.
    #[test]
    fn a_reply_is_told_from_others_by_its_run() {
        let reads = |at: i64, runs: Vec<u32>| {
            let part = Part {
                paths: vec!["C:/Users/me/.claude/projects/C--work-app/memory/a.md".into()],
                reads: vec![(0, NOW - DAY)],
                skills: vec![("draw".into(), NOW - DAY)],
                runs,
                ..part("win")
            };
            let mut own = chat("C:/work/app", vec![part]);
            own.chat.at = at;
            own
        };
        let mut ledger = Ledger::default();
        // The fork's id comes first, though it was made last.
        ledger.chats.insert("1".into(), reads(NOW, vec![7]));
        ledger
            .chats
            .insert("2".into(), reads(NOW - 2 * DAY, vec![7]));
        ledger
            .chats
            .insert("3".into(), reads(NOW - 2 * DAY, vec![8]));
        let own = told(&ledger, None, &HashMap::new());
        let by = |tally: &Tally| {
            let mut own: Vec<usize> = tally.by.iter().map(|own| own.chat).collect();
            own.sort_unstable();
            own
        };
        assert_eq!(by(&own.files["c--work-app/a.md"]), [1, 2]);
        assert_eq!(by(&own.projects[&(Some(0), true)]), [1, 2]);
        assert_eq!(own.skills[&(true, "draw".into())].len(), 2);
    }

    #[test]
    fn a_rule_came_with_the_files_that_were_opened() {
        let mut ledger = Ledger::default();
        let touched = vec![
            ("docs/a.md".into(), NOW - 9 * DAY),
            ("src/a.ts".into(), NOW - 2 * DAY),
            ("src/b.ts".into(), NOW - DAY),
        ];
        ledger.chats.insert(
            "1".into(),
            chat(
                "C:/work/app",
                vec![Part {
                    touched,
                    ..part("win")
                }],
            ),
        );
        let globs = |own: &str| Globs::new(&[own.to_owned()]).unwrap();
        let rules = vec![
            ("web".to_owned(), globs("src/**/*.ts")),
            ("rust".to_owned(), globs("**/*.rs")),
        ];
        let own = told(&ledger, None, &HashMap::from([(0, rules)]));
        let used = own.files["web"].used();
        assert_eq!((used.chats, used.times, used.last), (1, 1, Some(NOW - DAY)));
        assert!(!own.files.contains_key("rust"));
    }
}
