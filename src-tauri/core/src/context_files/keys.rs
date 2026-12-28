//! What a file is told from every other by, however a chat names it.
//!
//! A chat in a worktree reads and writes the rules of its own checkout, which are the project's: they
//! go by where the file lies in the project itself. The accounts of a computer share one folder of
//! memories, each by a path of its own. And a chat of a distribution reaches the files of Windows under
//! `/mnt`, as one of Windows reaches those of a distribution through its share: whoever used a file,
//! it is the environment's that has it.
use super::kinds::slashed;
use crate::memories::{self, files::after_home};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default)]
pub struct Keys {
    /// Names are told apart whatever their case.
    pub windows: bool,
    pub home: String,
    /// The distribution, for the files of one.
    pub wsl: Option<String>,
    /// The accounts that keep their files to themselves, and those that keep their memories alone.
    pub separate: HashSet<String>,
    pub apart: HashSet<String>,
    /// The folder of a project by that of each checkout of it, both as `plain` has them.
    pub checkouts: HashMap<String, String>,
}

/// The parts of a path that lies in the profile Agent Studio keeps for an account: which agent's, the
/// account's connection, and what follows.
pub fn in_profile(path: &str) -> Option<(&str, &str, &str)> {
    let at = path.find("/profiles/")? + "/profiles/".len();
    let mut parts = path[at..].splitn(3, '/');
    let (agent, id, rest) = (parts.next()?, parts.next()?, parts.next()?);
    let own = matches!(agent, "claude" | "codex") && uuid::Uuid::parse_str(id).is_ok();
    own.then_some((agent, id, rest))
}

impl Keys {
    pub fn plain(&self, path: &str) -> String {
        match self.windows {
            true => path.to_lowercase(),
            false => path.to_owned(),
        }
    }

    /// `path` as this environment names it, for one a chat of this environment named, or one of
    /// another of the same computer (`by`, its distribution, none for the computer itself). None for a
    /// file of another environment.
    pub fn own(&self, path: &str, by: Option<&str>) -> Option<String> {
        let path = slashed(path);
        let shares = ["//wsl.localhost/", "//wsl$/"];
        let shared = shares.iter().find_map(|share| {
            let head = path.get(..share.len())?;
            let own = head
                .eq_ignore_ascii_case(share)
                .then(|| &path[share.len()..]);
            own?.split_once('/')
        });
        let mounted = by.and_then(|_| {
            let rest = path.strip_prefix("/mnt/")?;
            let (drive, rest) = rest.split_once('/')?;
            (drive.len() == 1).then(|| format!("{}:/{rest}", drive.to_uppercase()))
        });
        match (&self.wsl, shared, mounted) {
            (Some(own), Some((of, rest)), _) => {
                own.eq_ignore_ascii_case(of).then(|| format!("/{rest}"))
            }
            (None, Some(_), _) => None,
            (None, None, Some(path)) => Some(path),
            (Some(_), None, Some(_)) => None,
            (own, None, None) => {
                let same = match (own, by) {
                    (Some(own), Some(by)) => own.eq_ignore_ascii_case(by),
                    (own, by) => own.is_none() && by.is_none(),
                };
                same.then_some(path)
            }
        }
    }

    /// What tells the file `path` of this environment from the others.
    pub fn of(&self, path: &str) -> String {
        let path = match after_home(path) {
            Some(rest) => format!("{}{}", self.home, slashed(rest)),
            None => slashed(path),
        };
        let is_memory = memories::folder_of(&path).is_some();
        let account = in_profile(&path).filter(|(_, id, _)| {
            self.separate.contains(*id) || is_memory && self.apart.contains(*id)
        });
        let of = |own: String| match account {
            Some((_, id, _)) => format!("{id}/{own}"),
            None => own,
        };
        if is_memory {
            return of(self.plain(&memories::key_of(&path)));
        }
        if let Some((agent, _, rest)) = in_profile(&path) {
            // One that is linked has the computer's own.
            let folder = format!("{}/.{agent}/{rest}", self.home);
            return of(self.plain(&folder));
        }
        let path = self.plain(&path);
        let mut folder = path.as_str();
        while let Some((up, _)) = folder.rsplit_once('/') {
            if let Some(main) = self.checkouts.get(up) {
                return format!("{main}{}", &path[up.len()..]);
            }
            folder = up;
        }
        path
    }
}

/// What tells a skill from the others of its agent, by the name it is called by: one of a plugin by both
/// names. Those claude.ai keeps go by their own name as well.
pub fn skill(name: &str) -> String {
    let name = name.to_lowercase();
    let own = name.strip_prefix("anthropic-skills:");
    own.unwrap_or(&name).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "1a6b0e42-0000-4000-8000-000000000001";
    const TWO: &str = "1a6b0e42-0000-4000-8000-000000000002";

    fn windows() -> Keys {
        Keys {
            windows: true,
            home: "C:/Users/me".into(),
            separate: HashSet::from([TWO.to_owned()]),
            checkouts: HashMap::from([("e:/trees/app/one".into(), "c:/work/app".into())]),
            ..Keys::default()
        }
    }

    #[test]
    fn a_file_is_one_whoever_names_it() {
        let keys = windows();
        let rule = keys.of("C:\\work\\app\\.claude\\rules\\web.md");
        assert_eq!(rule, "c:/work/app/.claude/rules/web.md");
        assert_eq!(keys.of("E:/trees/App/one/.claude/rules/Web.md"), rule);
        let memory = keys.of("C:/Users/me/.claude/projects/C--work-app/memory/a.md");
        assert_eq!(memory, "c--work-app/a.md");
        assert_eq!(
            keys.of("~/.claude/projects/C--work-app/memory/a.md"),
            memory
        );
        let profile = |id: &str, rest: &str| format!("D:/data/profiles/claude/{id}/{rest}");
        let project = "projects/C--work-app/memory/a.md";
        assert_eq!(keys.of(&profile(ONE, project)), memory);
        // An account that keeps to itself has one of its own.
        assert_eq!(keys.of(&profile(TWO, project)), format!("{TWO}/{memory}"));
        assert_eq!(
            keys.of(&profile(ONE, "CLAUDE.md")),
            keys.of("~/.claude/CLAUDE.md")
        );
        assert_ne!(
            keys.of(&profile(TWO, "CLAUDE.md")),
            keys.of("~/.claude/CLAUDE.md")
        );
        // One of Codex that is linked has the computer's instructions, and memories of its own.
        let keys = Keys {
            apart: HashSet::from([ONE.to_owned()]),
            ..keys
        };
        let codex = |rest: &str| keys.of(&format!("D:/data/profiles/codex/{ONE}/{rest}"));
        assert_eq!(codex("AGENTS.md"), keys.of("~/.codex/AGENTS.md"));
        assert_ne!(codex("memories/a.md"), keys.of("~/.codex/memories/a.md"));
    }

    #[test]
    fn a_file_belongs_to_the_environment_that_has_it() {
        let windows = windows();
        let linux = Keys {
            home: "/home/me".into(),
            wsl: Some("Ubuntu".into()),
            ..Keys::default()
        };
        let note = "/mnt/c/Users/me/.codex/memories/note.md";
        assert_eq!(
            windows.own(note, Some("Ubuntu")).as_deref(),
            Some("C:/Users/me/.codex/memories/note.md")
        );
        assert_eq!(linux.own(note, Some("Ubuntu")), None);
        let shared = "\\\\wsl.localhost\\ubuntu\\home\\me\\app\\CLAUDE.md";
        assert_eq!(
            linux.own(shared, None).as_deref(),
            Some("/home/me/app/CLAUDE.md")
        );
        assert_eq!(windows.own(shared, None), None);
        assert_eq!(
            linux.own("/home/me/x.md", Some("Ubuntu")).as_deref(),
            Some("/home/me/x.md")
        );
        assert_eq!(linux.own("/home/me/x.md", Some("Debian")), None);
        assert_eq!(windows.own("/home/me/x.md", Some("Ubuntu")), None);
        assert_eq!(windows.own("C:/a.md", None).as_deref(), Some("C:/a.md"));
        // On a computer without distributions a folder of that name is one of its own.
        let mac = Keys {
            home: "/Users/me".into(),
            ..Keys::default()
        };
        assert_eq!(mac.own("/mnt/c/a.md", None).as_deref(), Some("/mnt/c/a.md"));
    }

    #[test]
    fn a_skill_is_one_with_its_plugins_name_or_without() {
        assert_eq!(skill("anthropic-skills:Docx"), "docx");
        assert_eq!(skill("docx"), "docx");
    }
}
