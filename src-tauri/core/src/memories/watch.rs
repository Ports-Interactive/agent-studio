//! The memories a reply's commands change. An agent often changes one with a script rather than with
//! its editing tool, and no CLI tells of that. So the memories a command names, itself or in the
//! text of a script it runs, are read as it begins and again as it ends, and what differs is what
//! it wrote. Only files of a memory folder are looked at, and only those that very command names:
//! other chats write memories of the same project all the time, a build of ten minutes among them.
//!
//! What nobody can tell is not told: a disk that does not answer deletes nothing, and a command that
//! was quicker than the look at what it names has written it, without the lines it had before.
use super::{diff, files, folder_of, slashed, Wrote};
use crate::protocol::file_changes::{private_path, FilePatch};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Programs whose text tells which files they change, by how their names end.
const SCRIPTS: [&str; 12] = [
    ".mjs", ".cjs", ".js", ".ts", ".mts", ".py", ".sh", ".bash", ".ps1", ".psm1", ".rb", ".pl",
];

/// A folder of memories, or one within it, as this computer reads it.
#[derive(Clone)]
struct Folder {
    /// As the CLI names it, which is what the record says.
    named: String,
    here: PathBuf,
    /// What else it is called: the accounts of a computer may share one by links.
    also: Vec<String>,
}

/// A memory a command names, as the record says it and as this computer reads it.
#[derive(Clone)]
struct File {
    named: String,
    here: PathBuf,
}

/// A command that runs, with what the memories it names said as it began.
struct Began {
    at: Option<u64>,
    since: SystemTime,
    files: Vec<(File, Text)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Text {
    /// It is not there.
    None,
    Whole(String),
    /// No text, or one that stays private: its size and when it was written stand for it.
    Other(u64, Option<SystemTime>),
    /// Nobody can tell.
    Unknown,
}

#[derive(Default)]
pub struct Watch {
    /// The distribution the CLI runs in, if in any.
    wsl: Option<String>,
    /// The reply's folder, which its commands begin in.
    cwd: Option<String>,
    /// The home folder of whoever runs them, once that is known.
    home: Option<String>,
    folders: Vec<Folder>,
    /// What each file said as it was looked at last.
    known: HashMap<PathBuf, Text>,
    running: HashMap<String, Began>,
}

/// The parts of a text that may be a path or a name: its words, and what stands in quotes, which may
/// hold spaces.
fn words(text: &str) -> Vec<&str> {
    let ends = |c: char| c.is_whitespace() || "'\"`;|&<>(){}[],=".contains(c);
    let mut found: Vec<&str> = Vec::new();
    let (mut from, mut before, mut named) = (0, ' ', false);
    for (at, c) in text.char_indices().chain([(text.len(), '\n')]) {
        // A variable whose name stands in braces is a part of its word, with both of these.
        let was = named;
        named = c != '\n' && (before == '$' && c == '{' || named && c != '}');
        if ends(c) && !named && !(was && c == '}') {
            found.extend(Some(&text[from..at]).filter(|word| !word.is_empty()));
            from = at + c.len_utf8();
        }
        before = c;
    }
    for line in text.lines() {
        for quote in ['"', '\'', '`'] {
            let within = line.split(quote).skip(1).step_by(2);
            found.extend(within.filter(|own| own.contains(' ')));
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

/// What tells one whole path from another: Windows names a file alike in any case.
fn key(path: &str) -> String {
    match path.get(1..2) == Some(":") || path.starts_with("//") {
        true => path.to_lowercase(),
        false => path.to_owned(),
    }
}

/// The memory folder a whole path lies in, or is, and the rest of it within that.
fn within(path: &str) -> Option<(String, String)> {
    let probe = format!("{path}/x");
    let root = folder_of(&probe)?;
    let rest = probe[root.len()..].trim_end_matches("/x");
    Some((root.to_owned(), rest.trim_start_matches('/').to_owned()))
}

/// The name a word gives a file that lies in a folder named elsewhere, as a variable before it is.
fn name_in(word: &str) -> String {
    let word = slashed(word.trim_end_matches(['.', ':', ')', ',']));
    let own = match word.rfind(['$', '%', '}']) {
        Some(at) => word[at..].split_once('/').map_or("", |(_, rest)| rest),
        None => word.trim_start_matches("./"),
    };
    own.to_owned()
}

/// The end of a path that names a Markdown file, as every memory is.
fn is_text(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let at = name.len().checked_sub(3).filter(|at| *at > 0);
    at.is_some_and(|at| name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".md"))
        && !name.contains(['*', '?', '$', '\\', '"', '|', '<', '>'])
        && !name.chars().any(char::is_control)
}

/// Whether a folder lies where its disk answers: one that was never made does, and a share that is
/// gone does not.
fn answers(here: &Path) -> bool {
    here.ancestors().skip(1).any(Path::is_dir)
}

impl File {
    /// What it says now, and when it was written and made.
    fn read(&self) -> (Text, [Option<SystemTime>; 2]) {
        let info = match std::fs::metadata(&self.here) {
            Ok(info) => info,
            Err(error) => {
                let gone = error.kind() == std::io::ErrorKind::NotFound && answers(&self.here);
                let text = if gone { Text::None } else { Text::Unknown };
                return (text, [None, None]);
            }
        };
        let times = [info.modified().ok(), info.created().ok()];
        let other = Text::Other(info.len(), times[0]);
        // What such a file says stays out of the chat, as it does when an edit changes one.
        if !info.is_file() || private_path(&self.named) {
            return (other, times);
        }
        let text = match std::fs::read(&self.here).map(String::from_utf8) {
            Ok(Ok(text)) => Text::Whole(text),
            Ok(Err(_)) => other,
            Err(_) => Text::Unknown,
        };
        (text, times)
    }
}

impl Folder {
    fn join(&self, rest: &str) -> File {
        let parts = rest.split('/').filter(|part| !part.is_empty());
        File {
            named: format!("{}/{rest}", self.named),
            here: parts.fold(self.here.clone(), |here, part| here.join(part)),
        }
    }
}

impl Watch {
    /// The watch of a reply whose CLI runs in the distribution `wsl`, if in any, and in the folder
    /// `cwd`.
    pub fn new(wsl: Option<String>, cwd: Option<String>) -> Self {
        Self {
            home: wsl.is_none().then(files::home_here).flatten(),
            wsl,
            cwd: cwd.filter(|cwd| !cwd.is_empty()),
            ..Self::default()
        }
    }

    /// Whether these texts may name a memory from a home folder that is yet to be found.
    pub fn wants_home(&self, texts: &[String]) -> bool {
        self.home.is_none() && texts.iter().any(|text| text.contains("memor"))
    }

    pub fn home(&mut self, home: String) {
        self.home = Some(home);
    }

    /// `path` with slashes, when it says where it lies by itself or from the home folder, in which
    /// the CLIs keep the memories of all projects.
    fn whole(&self, path: &str) -> Option<String> {
        let path = slashed(path.trim_end_matches(['.', ':', ')', ',']));
        if path.starts_with('/') || path.get(1..3) == Some(":/") {
            return Some(from_git_bash(&path).trim_end_matches('/').to_owned());
        }
        let own = [".codex/memories", ".claude/projects/"];
        let rest = match files::after_home(&path) {
            Some(rest) => rest.trim_start_matches('/'),
            None => own
                .iter()
                .any(|own| path.starts_with(own))
                .then_some(path.as_str())?,
        };
        let home = self.home.as_deref().filter(|home| !home.is_empty())?;
        let whole = format!("{}/{rest}", home.trim_end_matches('/'));
        Some(whole.trim_end_matches('/').to_owned())
    }

    /// The memory folders these texts name, as they name them.
    pub fn folders_in(&self, texts: &[String]) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        let words = texts.iter().flat_map(|text| words(text));
        for (root, _) in words.filter_map(|word| within(&self.whole(word)?)) {
            if !found.contains(&root) {
                found.push(root);
            }
        }
        found
    }

    fn find(&self, root: &str) -> Option<&Folder> {
        let own = key(root);
        self.folders
            .iter()
            .find(|folder| key(&folder.named) == own || folder.also.iter().any(|a| key(a) == own))
    }

    /// Whether a folder of memories is known by this name.
    pub fn knows(&self, folder: &str) -> bool {
        self.find(&from_git_bash(&slashed(folder))).is_some()
    }

    /// Takes a folder of memories, which this computer reads at `here`.
    pub fn folder(&mut self, named: &str, here: Option<PathBuf>) {
        let named = from_git_bash(&slashed(named));
        let named = named.trim_end_matches('/').to_owned();
        let Some(here) = here else { return };
        let real = |path: &Path| std::fs::canonicalize(path).ok();
        // A link to one that is known is that one.
        let own = real(&here);
        let same = |folder: &&mut Folder| {
            folder.here == here || own.is_some() && real(&folder.here) == own
        };
        match self.folders.iter_mut().find(same) {
            Some(folder) => folder.also.push(named),
            None => self.folders.push(Folder {
                named,
                here,
                also: vec![],
            }),
        }
    }

    /// Where this computer reads the file a command names so, for the text of a script.
    fn on_disk(&self, path: &str) -> Option<PathBuf> {
        let path = self.whole(path)?;
        match &self.wsl {
            None => Some(PathBuf::from(path)),
            Some(distribution) => path.starts_with('/').then(|| {
                PathBuf::from(format!(
                    "\\\\wsl.localhost\\{distribution}{}",
                    path.replace('/', "\\")
                ))
            }),
        }
    }

    /// The command with the texts of the scripts it runs.
    pub fn texts(&self, command: &str) -> Vec<String> {
        let words = words(command);
        let scripts = words.iter().filter(|word| {
            let name = word.to_ascii_lowercase();
            SCRIPTS.iter().any(|end| name.ends_with(end))
        });
        let mut places: Option<Vec<PathBuf>> = None;
        let mut read: Vec<PathBuf> = Vec::new();
        for script in scripts {
            // One named from a folder is looked for in the reply's and in those the command names.
            let places = places.get_or_insert_with(|| {
                let named = words.iter().copied().chain(self.cwd.as_deref());
                let named = named.filter_map(|word| self.on_disk(word));
                named.filter(|place| place.is_dir()).collect()
            });
            let own = match self.on_disk(script) {
                Some(own) => vec![own],
                None => places.iter().map(|place| place.join(script)).collect(),
            };
            read.extend(own.into_iter().find(|path| path.is_file()));
        }
        read.dedup();
        let texts = read.iter().filter_map(|path| std::fs::read(path).ok());
        let texts = texts.map(|text| String::from_utf8_lossy(&text).into_owned());
        std::iter::once(command.to_owned()).chain(texts).collect()
    }

    /// The memories these texts name: by a whole path, or by a name that is one in a folder known.
    fn files(&self, texts: &[String]) -> Vec<File> {
        let mut found: Vec<File> = Vec::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut add = |file: File| {
            if seen.insert(file.here.clone()) {
                found.push(file);
            }
        };
        let (mut names, mut all): (Vec<String>, bool) = (Vec::new(), false);
        let mut places: Vec<Folder> = Vec::new();
        for word in texts.iter().flat_map(|text| words(text)) {
            let Some(path) = self.whole(word) else {
                all |= word.ends_with("*.md");
                let name = name_in(word);
                if is_text(&name) && !name.split('/').any(|part| part == "..") {
                    names.push(name);
                }
                continue;
            };
            let Some((folder, rest)) =
                within(&path).and_then(|(root, rest)| Some((self.find(&root)?, rest)))
            else {
                continue;
            };
            if is_text(&rest) {
                add(folder.join(&rest));
                continue;
            }
            // A folder of it, or every memory of one.
            let place = rest.strip_suffix("*.md").unwrap_or(&rest);
            all |= place.len() < rest.len();
            let place = folder.join(place.trim_end_matches('/'));
            places.push(Folder {
                named: place.named.trim_end_matches('/').to_owned(),
                here: place.here,
                also: vec![],
            });
        }
        for name in &names {
            for folder in self.folders.iter().chain(&places) {
                add(folder.join(name));
            }
        }
        for folder in places.iter().filter(|_| all) {
            for own in std::fs::read_dir(&folder.here).into_iter().flatten() {
                let name = own.ok().and_then(|own| own.file_name().into_string().ok());
                if let Some(name) = name.filter(|name| is_text(name)) {
                    add(folder.join(&name));
                }
            }
        }
        found
    }

    /// A command that may write begins, at `since`: `texts` are its own and those of its scripts.
    pub fn begins(&mut self, id: &str, at: Option<u64>, since: SystemTime, texts: &[String]) {
        let files = self.files(texts).into_iter().map(|file| {
            let (now, [written, made]) = file.read();
            // The clock of a distribution is not this computer's.
            let since = |time: Option<SystemTime>| {
                self.wsl.is_none() && time.is_some_and(|time| time >= since)
            };
            let before = match since(written) {
                false => now,
                // It was quicker than this look: a look before may have seen what it said.
                true => match self.known.get(&file.here) {
                    Some(known) => known.clone(),
                    None if since(made) => Text::None,
                    None => Text::Unknown,
                },
            };
            (file, before)
        });
        let files: Vec<(File, Text)> = files.collect();
        for (file, text) in &files {
            self.known.insert(file.here.clone(), text.clone());
        }
        if !files.is_empty() {
            self.running.insert(id.into(), Began { at, since, files });
        }
    }

    /// The command `id` ended: what it made of the memories it names.
    pub fn ended(&mut self, id: &str) -> Vec<Wrote> {
        let Some(Began { at, since, files }) = self.running.remove(id) else {
            return vec![];
        };
        let mut wrote: Vec<Wrote> = Vec::new();
        for (file, before) in files {
            let (after, [written, _]) = file.read();
            let kind = match (&before, &after) {
                (_, Text::Unknown) | (Text::Unknown, Text::None) => continue,
                // Nobody saw what it said: that it was written since the command began tells of it.
                (Text::Unknown, _) if written.is_none_or(|written| written < since) => continue,
                (before, after) if before == after => continue,
                (Text::None, _) => "added",
                (_, Text::None) => "deleted",
                _ => "modified",
            };
            self.known.insert(file.here.clone(), after.clone());
            let whole = |text: &Text| match text {
                Text::None => Some(String::new()),
                Text::Whole(text) => Some(text.clone()),
                Text::Other(..) | Text::Unknown => None,
            };
            let hunks = whole(&before).zip(whole(&after));
            let hunks = hunks.map(|(before, after)| diff::hunks(&before, &after));
            // Only how its lines end differs.
            if kind == "modified" && hunks.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            // Another command that runs beside this one did not write it too.
            for other in self.running.values_mut() {
                let mut own = other.files.iter_mut();
                if let Some((_, text)) = own.find(|(own, _)| own.here == file.here) {
                    *text = after.clone();
                }
            }
            wrote.push(Wrote {
                id: id.into(),
                at,
                file: FilePatch {
                    path: file.named,
                    previous_path: None,
                    kind: kind.into(),
                    hunks,
                },
            });
        }
        wrote
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const KEY: &str = "projects/C--Users-me-code/memory";

    fn text(text: &str) -> Vec<String> {
        vec![text.to_owned()]
    }

    /// A beginning the clock has yet to reach, so that what a test wrote before its command is no work of
    /// that.
    fn ahead() -> SystemTime {
        SystemTime::now() + Duration::from_secs(3600)
    }

    /// The folder of a project's memories in a folder of the test's own, with the watch that knows it.
    fn stage(names: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, Watch) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(KEY);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, text) in names {
            std::fs::write(folder.join(name), text).unwrap();
        }
        let mut watch = Watch::new(None, Some(dir.path().to_string_lossy().into_owned()));
        watch.folder(&folder.to_string_lossy(), Some(folder.clone()));
        (dir, folder, watch)
    }

    fn told(wrote: &[Wrote]) -> Vec<(&str, &str)> {
        let own = wrote.iter().map(|own| {
            let name = own.file.path.rsplit('/').next().unwrap();
            (name, own.file.kind.as_str())
        });
        own.collect()
    }

    #[test]
    fn the_folders_a_command_names() {
        let command = format!(
            "M=\"/c/Users/me/.claude/{KEY}/a-note.md\"; node -e \"const f='C:\\\\Users\\\\Some One\\\\.claude\\\\projects\\\\C--Users-me-code\\\\memory\\\\b.md'\" && cat README.md > x"
        );
        let watch = Watch::new(None, None);
        let folders_in = |texts: &[String]| watch.folders_in(texts);
        let folders = folders_in(&text(&command));
        let drive = if cfg!(windows) { "C:" } else { "/c" };
        assert!(
            folders.contains(&format!("{drive}/Users/me/.claude/{KEY}")),
            "{folders:?}"
        );
        assert!(
            folders.contains(&format!("C:/Users/Some One/.claude/{KEY}")),
            "{folders:?}"
        );
        // Neither a folder of that name anywhere nor one named within another folder.
        assert!(folders_in(&text("ls src/memory docs/projects/x/memory")).is_empty());
        let deep = "cat > /home/me/.codex/memories/extensions/ad_hoc/notes/a.md";
        assert_eq!(folders_in(&text(deep)), ["/home/me/.codex/memories"]);
        // From the home folder, as a shell names it and as a script joins it.
        let mut watch = Watch::new(Some("Ubuntu".into()), None);
        let at_home = format!("cat a > ~/.codex/memories/a.md; join(homedir(), '.claude/{KEY}')");
        assert!(watch.wants_home(&text(&at_home)) && watch.folders_in(&text(&at_home)).is_empty());
        watch.home("/home/me".into());
        let both = [
            "/home/me/.codex/memories".to_owned(),
            format!("/home/me/.claude/{KEY}"),
        ];
        assert_eq!(watch.folders_in(&text(&at_home)), both);
        for home in ["$HOME", "${HOME}", "~"] {
            let command = format!("rm \"{home}/.codex/memories/a.md\"");
            assert_eq!(watch.folders_in(&text(&command)), both[..1], "{home}");
        }
        assert!(!watch.wants_home(&text(&at_home)));
    }

    #[test]
    fn a_memory_named_after_a_variable() {
        let (_dir, folder, mut watch) = stage(&[("a.md", "one\n"), ("b.md", "one\n")]);
        let named = folder.to_string_lossy().replace('\\', "/");
        for (at, own) in ["$M/a.md", "${M}/a.md", "$env:M\\a.md", "%M%\\a.md"]
            .iter()
            .enumerate()
        {
            for command in [
                format!("M=\"{named}\"; echo {at} > \"{own}\""),
                format!("writeFileSync(`{own}`, '{at}')"),
            ] {
                watch.begins("a", None, ahead(), &text(&command));
                std::fs::write(folder.join("a.md"), &command).unwrap();
                std::fs::write(folder.join("b.md"), &command).unwrap();
                assert_eq!(told(&watch.ended("a")), [("a.md", "modified")], "{command}");
            }
        }
        // What the variable is of the name nobody can tell, nor what follows a brace that never ends.
        watch.begins(
            "b",
            None,
            ahead(),
            &text("echo > \"$M/$name.md\"; x ${ y\ncat a.md"),
        );
        std::fs::write(folder.join("a.md"), "three\n").unwrap();
        std::fs::write(folder.join("b.md"), "three\n").unwrap();
        assert_eq!(told(&watch.ended("b")), [("a.md", "modified")]);
    }

    #[test]
    fn what_a_command_made_of_the_memories_it_names() {
        let (dir, folder, mut watch) = stage(&[
            ("kept.md", "one\ntwo\n"),
            ("gone.md", "bye\n"),
            ("other.md", "a\n"),
        ]);
        // One command writes the script, the next runs it: its text names them.
        let script = dir.path().join("s.mjs");
        std::fs::write(
            &script,
            "edit('kept.md'); add(\"new one.md\"); del('gone.md')",
        )
        .unwrap();
        let texts = watch.texts("node s.mjs");
        assert_eq!(texts.len(), 2);
        watch.begins("a", Some(9), ahead(), &texts);
        std::fs::write(folder.join("kept.md"), "one\n2\n").unwrap();
        std::fs::write(folder.join("new one.md"), "hello\n").unwrap();
        std::fs::remove_file(folder.join("gone.md")).unwrap();
        // Another chat's, which the command does not name.
        std::fs::write(folder.join("other.md"), "b\n").unwrap();
        let wrote = watch.ended("a");
        let mut all = told(&wrote);
        all.sort();
        assert_eq!(
            all,
            [
                ("gone.md", "deleted"),
                ("kept.md", "modified"),
                ("new one.md", "added")
            ]
        );
        let kept = wrote
            .iter()
            .find(|own| own.file.path.ends_with("kept.md"))
            .unwrap();
        assert_eq!((kept.id.as_str(), kept.at), ("a", Some(9)));
        assert_eq!(
            kept.file.hunks.as_ref().unwrap()[0].lines,
            [" one", "-two", "+2"]
        );
        assert!(kept.file.path.ends_with(&format!("{KEY}/kept.md")));
        assert!(watch.ended("a").is_empty());
    }

    #[test]
    fn a_command_that_names_none_wrote_none() {
        let (_dir, folder, mut watch) = stage(&[("kept.md", "one\n")]);
        watch.begins("a", None, ahead(), &text("echo hi >> kept.md"));
        std::fs::write(folder.join("kept.md"), "two\n").unwrap();
        assert_eq!(told(&watch.ended("a")), [("kept.md", "modified")]);
        // The build after it runs for long, while another chat writes the same memory.
        watch.begins("b", None, ahead(), &text("cargo build && cat README.md"));
        std::fs::write(folder.join("kept.md"), "three\n").unwrap();
        assert!(watch.ended("b").is_empty());
    }

    #[test]
    fn memories_within_folders_and_all_of_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".codex/memories");
        let notes = root.join("extensions/ad_hoc/notes");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("a.md"), "one\n").unwrap();
        std::fs::write(notes.join("b.md"), "one\n").unwrap();
        let mut watch = Watch::new(None, None);
        watch.folder(&root.to_string_lossy(), Some(root.clone()));
        let named = notes.to_string_lossy().replace('\\', "/");
        watch.begins(
            "a",
            None,
            ahead(),
            &text(&format!("printf hi > \"{named}/a.md\"")),
        );
        std::fs::write(notes.join("a.md"), "two\n").unwrap();
        let wrote = watch.ended("a");
        assert_eq!(wrote.len(), 1);
        assert!(wrote[0]
            .file
            .path
            .ends_with("memories/extensions/ad_hoc/notes/a.md"));
        // From within the folder, and all there are.
        for command in [
            format!("cd '{named}' && rm b.md"),
            format!("sed -i s/o/0/ {named}/*.md"),
        ] {
            watch.begins("b", None, ahead(), &text(&command));
            std::fs::write(notes.join("b.md"), &command).unwrap();
            assert_eq!(told(&watch.ended("b")), [("b.md", "modified")], "{command}");
        }
    }

    #[test]
    fn a_command_quicker_than_the_look_at_it() {
        let (_dir, folder, mut watch) = stage(&[("kept.md", "one\n")]);
        let since = SystemTime::now() - Duration::from_secs(5);
        // It wrote both before anybody looked: one is new, and what the other said nobody knows.
        std::fs::write(folder.join("new.md"), "hello\n").unwrap();
        let old = std::fs::File::options()
            .write(true)
            .open(folder.join("kept.md"))
            .unwrap();
        old.set_modified(SystemTime::now()).unwrap();
        drop(old);
        watch.begins("a", None, since, &text("node x kept.md new.md"));
        let wrote = watch.ended("a");
        // Both were made in this test, so that both read as new.
        assert_eq!(told(&wrote), [("kept.md", "added"), ("new.md", "added")]);

        // One whose text was seen before is told by its lines.
        watch.begins("b", None, ahead(), &text("echo two > kept.md"));
        std::fs::write(folder.join("kept.md"), "two\n").unwrap();
        assert_eq!(told(&watch.ended("b")), [("kept.md", "modified")]);
        // Nothing wrote it since.
        watch.begins(
            "c",
            None,
            SystemTime::now() + Duration::from_secs(5),
            &text("node x kept.md"),
        );
        assert!(watch.ended("c").is_empty());
    }

    #[test]
    fn a_disk_that_does_not_answer_deletes_nothing() {
        let (dir, folder, mut watch) = stage(&[("kept.md", "one\n")]);
        watch.begins("a", None, ahead(), &text("node x kept.md"));
        // As a share is that is gone meanwhile: what lies there is another computer's to say.
        let away = Folder {
            named: "/home/me/.codex/memories".into(),
            here: PathBuf::from("\\\\wsl.localhost\\No Such Distribution\\home"),
            also: vec![],
        };
        if cfg!(windows) {
            assert_eq!(away.join("kept.md").read().0, Text::Unknown);
        }
        let (_, files) = {
            let began = watch.running.get_mut("a").unwrap();
            began.files[0].0.here = PathBuf::from("\\\\wsl.localhost\\No Such Distribution\\a.md");
            (0, began.files.len())
        };
        assert_eq!(files, 1);
        if cfg!(windows) {
            assert!(watch.ended("a").is_empty());
        }
        // A folder that was never made does answer: what comes into it is new.
        let fresh = dir.path().join("projects/C--new/memory");
        watch.folder(&fresh.to_string_lossy(), Some(fresh.clone()));
        let named = fresh.to_string_lossy().replace('\\', "/");
        watch.begins(
            "b",
            None,
            ahead(),
            &text(&format!("mkdir -p x && echo a > \"{named}/n.md\"")),
        );
        std::fs::create_dir_all(&fresh).unwrap();
        std::fs::write(fresh.join("n.md"), "a\n").unwrap();
        assert_eq!(told(&watch.ended("b")), [("n.md", "added")]);
        assert!(folder.is_dir());
    }

    #[test]
    fn what_a_private_file_says_stays_out_of_the_chat() {
        let (_dir, folder, mut watch) = stage(&[(".env.local.md", "KEY=1\n")]);
        watch.begins("a", None, ahead(), &text("node x .env.local.md"));
        std::fs::write(folder.join(".env.local.md"), "KEY=22\n").unwrap();
        let wrote = watch.ended("a");
        assert_eq!(told(&wrote), [(".env.local.md", "modified")]);
        assert!(wrote[0].file.hunks.is_none());
    }

    #[test]
    fn a_folder_linked_under_another_name_is_one() {
        let (dir, folder, mut watch) = stage(&[("kept.md", "one\n")]);
        // Another account's name for it, which leads there.
        let linked = dir
            .path()
            .join("profiles/claude/one/projects/C--Users-me-code/memory");
        watch.folder(&linked.to_string_lossy(), Some(folder.clone()));
        assert_eq!(watch.folders.len(), 1);
        let named = linked.to_string_lossy().replace('\\', "/");
        assert!(watch.knows(&named));
        watch.begins(
            "a",
            None,
            ahead(),
            &text(&format!("echo 2 > \"{named}/kept.md\"; cat kept.md")),
        );
        std::fs::write(folder.join("kept.md"), "2\n").unwrap();
        let wrote = watch.ended("a");
        assert_eq!(wrote.len(), 1);
        assert!(!wrote[0].file.path.contains("profiles"));
    }
}
