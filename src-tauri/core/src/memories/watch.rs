//! The memories a reply's commands change. An agent often changes one with a script rather than with
//! its editing tool, and no CLI tells of that. So the memories a command names are read as it
//! begins and again as it ends, and what differs is what it wrote. Only files of a memory folder
//! are looked at, and only those a command of this reply named: another chat may write a memory of
//! the same project meanwhile.
use super::{diff, folder_of, slashed, Wrote};
use crate::protocol::file_changes::FilePatch;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ffi::{OsStr, OsString},
    path::PathBuf,
};

/// A folder of memories as the CLI names it, and as this computer reads it.
struct Folder {
    named: String,
    here: PathBuf,
}

/// The texts of the memories a command named as it began, by their names.
struct Began {
    at: Option<u64>,
    before: HashMap<(usize, String), Text>,
}

#[derive(Clone, PartialEq)]
enum Text {
    None,
    Whole(String),
    /// No text: its size and when it was written stand for it.
    Other(u64, Option<std::time::SystemTime>),
}

#[derive(Default)]
pub struct Watch {
    folders: Vec<Folder>,
    /// The files its commands named so far that may write: a script is often written by one
    /// command and run by the next.
    names: BTreeSet<String>,
    running: HashMap<String, Began>,
}

/// The parts of a command that may be a path or a name.
fn words(command: &str) -> impl Iterator<Item = &str> {
    let ends = |c: char| c.is_whitespace() || "'\"`;|&<>(){}[],=".contains(c);
    command.split(ends).filter(|word| !word.is_empty())
}

/// The memory folders a command names by a whole path, as it names them.
pub fn folders_in(command: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in words(command) {
        // A folder alone counts as well as a file in it.
        let path = format!("{}/x", slashed(word).trim_end_matches('/'));
        let whole = path.starts_with('/') || path.get(1..3) == Some(":/");
        let folder = folder_of(&path).filter(|_| whole).map(from_git_bash);
        if let Some(folder) = folder.filter(|folder| !found.contains(folder)) {
            found.push(folder);
        }
    }
    found
}

/// A path of Git Bash, which writes a drive as a folder, as Windows names it.
pub fn from_git_bash(path: &str) -> String {
    let drive = path.strip_prefix('/').and_then(|rest| rest.split_once('/'));
    match drive {
        Some((drive, rest))
            if cfg!(windows) && drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic() =>
        {
            format!("{}:/{rest}", drive.to_uppercase())
        }
        _ => path.to_owned(),
    }
}

/// The names of Markdown files a command holds: a memory is one.
fn names_in(command: &str) -> impl Iterator<Item = &str> {
    words(command).filter_map(|word| {
        let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
        let name = name.trim_end_matches(['.', ':', ')']);
        let stem = name
            .len()
            .checked_sub(3)
            .filter(|at| name.is_char_boundary(*at))?;
        let is = stem > 0
            && name[stem..].eq_ignore_ascii_case(".md")
            && name[..stem]
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c));
        is.then_some(name)
    })
}

fn read(path: &std::path::Path) -> Text {
    let Ok(info) = std::fs::metadata(path) else {
        return Text::None;
    };
    let other = || Text::Other(info.len(), info.modified().ok());
    if !info.is_file() {
        return other();
    }
    match std::fs::read(path).map(String::from_utf8) {
        Ok(Ok(text)) => Text::Whole(text),
        Ok(Err(_)) => other(),
        Err(_) => Text::None,
    }
}

impl Watch {
    /// Whether a folder is known by this name, or by another that is the same.
    pub fn knows(&self, folder: &str) -> bool {
        let key = super::key_of(&format!("{}/x", slashed(folder).trim_end_matches('/')));
        self.folders
            .iter()
            .any(|own| super::key_of(&format!("{}/x", own.named)) == key)
    }

    /// Takes a folder of memories, which this computer reads at `here`.
    pub fn folder(&mut self, named: &str, here: Option<PathBuf>) {
        let named = slashed(named).trim_end_matches('/').to_owned();
        // One a user chose has any name, and is the session's own.
        if let Some(here) = here {
            self.folders.push(Folder { named, here });
        }
    }

    /// A command that may write begins.
    pub fn begins(&mut self, id: &str, at: Option<u64>, command: &str) {
        if self.folders.is_empty() {
            return;
        }
        self.names.extend(names_in(command).map(String::from));
        if self.names.is_empty() {
            return;
        }
        let before = self.texts();
        self.running.insert(id.into(), Began { at, before });
    }

    fn texts(&self) -> HashMap<(usize, String), Text> {
        let mut texts = HashMap::new();
        for (at, folder) in self.folders.iter().enumerate() {
            // One look at the folder tells which of them are there: most names are other files'.
            let there: HashSet<OsString> = match std::fs::read_dir(&folder.here) {
                Ok(files) => files.flatten().map(|file| file.file_name()).collect(),
                Err(_) => HashSet::new(),
            };
            for name in &self.names {
                let text = match there.contains(OsStr::new(name)) {
                    true => read(&folder.here.join(name)),
                    false => Text::None,
                };
                texts.insert((at, name.clone()), text);
            }
        }
        texts
    }

    /// The command `id` ended: what it made of the memories it knew of.
    pub fn ended(&mut self, id: &str) -> Vec<Wrote> {
        let Some(Began { at, before }) = self.running.remove(id) else {
            return vec![];
        };
        let now = self.texts();
        let mut wrote: Vec<Wrote> = Vec::new();
        let mut files: Vec<_> = before.iter().collect();
        files.sort_by(|a, b| a.0.cmp(b.0));
        for (file, before) in files {
            let Some(after) = now.get(file).filter(|after| *after != before) else {
                continue;
            };
            let kind = match (before, after) {
                (Text::None, _) => "added",
                (_, Text::None) => "deleted",
                _ => "modified",
            };
            let whole = |text: &Text| match text {
                Text::None => Some(String::new()),
                Text::Whole(text) => Some(text.clone()),
                Text::Other(..) => None,
            };
            let hunks = whole(before).zip(whole(after));
            let hunks = hunks.map(|(before, after)| diff::hunks(&before, &after));
            // Only how its lines end differs.
            if kind == "modified" && hunks.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            wrote.push(Wrote {
                id: id.into(),
                at,
                file: FilePatch {
                    path: format!("{}/{}", self.folders[file.0].named, file.1),
                    previous_path: None,
                    kind: kind.into(),
                    hunks,
                },
            });
            // Another command that runs beside this one did not write it too.
            for other in self.running.values_mut() {
                other.before.insert(file.clone(), after.clone());
            }
        }
        wrote
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_and_names_a_command_holds() {
        let key = "projects/C--Users-me-code/memory";
        let command = format!(
            "M=\"/c/Users/me/.claude/{key}/a-note.md\"; node -e \"const f='C:\\\\Users\\\\me\\\\.claude\\\\projects\\\\C--Users-me-code\\\\memory\\\\b.md'\" && cat README.md > x"
        );
        let folders = folders_in(&command);
        let drive = if cfg!(windows) { "C:" } else { "/c" };
        let first = format!("{drive}/Users/me/.claude/{key}");
        assert!(folders.contains(&first), "{folders:?}");
        assert!(folders.contains(&format!("C:/Users/me/.claude/{key}")));
        let names: Vec<_> = names_in(&command).collect();
        assert_eq!(names, ["a-note.md", "b.md", "README.md"]);
        // Neither a folder of that name anywhere nor one named within another folder.
        assert!(folders_in("ls src/memory docs/projects/x/memory").is_empty());
        assert!(names_in("rm *.md $NAME.md .md").next().is_none());
    }

    #[test]
    fn what_a_command_made_of_the_memories_it_named() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("projects/C--code/memory");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("kept.md"), "one\ntwo\n").unwrap();
        std::fs::write(folder.join("gone.md"), "bye\n").unwrap();
        std::fs::write(folder.join("other.md"), "a\n").unwrap();
        let mut watch = Watch::default();
        // Nothing is known of any folder yet.
        watch.begins("early", None, "node a.mjs kept.md");
        assert!(watch.ended("early").is_empty());
        let named = folder.to_string_lossy().into_owned();
        assert!(!watch.knows(&named));
        watch.folder(&named, Some(folder.clone()));
        assert!(watch.knows(&named));

        // One command writes the script, the next runs it.
        watch.begins(
            "a",
            Some(5),
            "cat > /tmp/s.mjs <<'E'\nedit('kept.md'); add('new.md'); del('gone.md')\nE",
        );
        assert!(watch.ended("a").is_empty());
        watch.begins("b", Some(9), "node /tmp/s.mjs");
        std::fs::write(folder.join("kept.md"), "one\n2\n").unwrap();
        std::fs::write(folder.join("new.md"), "hello\n").unwrap();
        std::fs::remove_file(folder.join("gone.md")).unwrap();
        // Another chat's, which no command here named.
        std::fs::write(folder.join("other.md"), "b\n").unwrap();
        let wrote = watch.ended("b");
        let told: Vec<_> = wrote
            .iter()
            .map(|own| {
                (
                    own.file.path.rsplit('/').next().unwrap(),
                    own.file.kind.as_str(),
                )
            })
            .collect();
        assert_eq!(
            told,
            [
                ("gone.md", "deleted"),
                ("kept.md", "modified"),
                ("new.md", "added")
            ]
        );
        assert_eq!(wrote[1].at, Some(9));
        let lines = &wrote[1].file.hunks.as_ref().unwrap()[0].lines;
        assert_eq!(lines, &[" one", "-two", "+2"]);
        // It is told once.
        assert!(watch.ended("b").is_empty());
        watch.begins("c", None, "node /tmp/s.mjs");
        assert!(watch.ended("c").is_empty());
    }

    #[test]
    fn of_two_commands_at_once_the_one_that_ends_first_wrote_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut watch = Watch::default();
        watch.folder("/h/.codex/memories", Some(dir.path().into()));
        watch.begins("a", None, "sh a.sh one.md");
        watch.begins("b", None, "sh b.sh one.md");
        std::fs::write(dir.path().join("one.md"), "x\n").unwrap();
        assert_eq!(watch.ended("b").len(), 1);
        assert!(watch.ended("a").is_empty());
    }
}
