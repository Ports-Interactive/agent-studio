//! The folders of an environment, this computer or one of its WSL distributions, as its CLIs name them
//! and as this computer reads them.
//!
//! Windows reads a distribution through its share, where it can follow no link. What is a link there is
//! asked of the distribution once for all (`followed` in `memories/files.rs`), and the folders are gone
//! through again with the answers.
use super::kinds::{project_key, slashed};
use std::{
    collections::{HashMap, HashSet},
    fs::Metadata,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::UNIX_EPOCH,
};

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a folder holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub is_folder: bool,
}

/// A file as it is now, without what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Stamp {
    /// Where this computer reads it.
    pub here: PathBuf,
    pub bytes: u64,
    /// When it was written last, in seconds since 1970.
    pub modified: i64,
    /// The same to the last bit, by which one version is told from the next.
    pub exact: u128,
}

impl Stamp {
    fn of(here: PathBuf, info: &Metadata) -> Option<Self> {
        let since = info.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            here,
            bytes: info.len(),
            modified: since.as_secs() as i64,
            exact: since.as_nanos(),
        })
    }
}

#[derive(Default)]
pub struct Ground {
    pub wsl: Option<String>,
    /// The home folder of whoever runs the CLIs there.
    pub home: String,
    /// Where the links of a distribution lead, by their paths there: nowhere for a broken one.
    links: HashMap<String, Option<PathBuf>>,
    /// The links nobody has followed yet.
    unknown: Mutex<Vec<String>>,
    folders: Mutex<HashMap<String, Vec<Entry>>>,
    /// The files of a distribution's folders, which its share tells with the folder: asked for one by one
    /// each takes some milliseconds.
    stamps: Mutex<HashMap<String, Stamp>>,
    /// The folders that are there and could not be read, and those some of which has no name that can be told.
    failed: Mutex<HashSet<String>>,
    partly: Mutex<HashSet<String>>,
}

impl Ground {
    pub fn new(wsl: Option<String>, home: &str) -> Self {
        Self {
            wsl,
            home: slashed(home).trim_end_matches('/').to_owned(),
            ..Self::default()
        }
    }

    /// Whether names are told apart by their letters alone, whatever their case.
    pub fn is_windows(&self) -> bool {
        cfg!(windows) && self.wsl.is_none()
    }

    /// `path` as it is told from others.
    pub fn plain(&self, path: &str) -> String {
        match self.is_windows() {
            true => path.to_lowercase(),
            false => path.to_owned(),
        }
    }

    /// Where this computer reads what the environment calls `path`. None for a link that leads nowhere,
    /// or that has yet to be followed.
    pub fn here(&self, path: &str) -> Option<PathBuf> {
        let Some(distribution) = &self.wsl else {
            return Some(PathBuf::from(path));
        };
        // The nearest link on the way leads to where the rest lies.
        let mut own = path;
        loop {
            if let Some(leads) = self.links.get(own) {
                let rest = path[own.len()..].trim_start_matches('/');
                let leads = leads.as_ref()?;
                return Some(match rest {
                    "" => leads.clone(),
                    rest => leads.join(rest.replace('/', "\\")),
                });
            }
            match own.rsplit_once('/') {
                Some((up, _)) if !up.is_empty() => own = up,
                _ => break,
            }
        }
        crate::memories::files::shared(distribution, path)
    }

    /// Notes a link of a distribution that is yet to be followed.
    fn is_unknown(&self, path: &str, here: &Path) -> bool {
        if self.wsl.is_none() || self.links.contains_key(path) {
            return false;
        }
        let info = std::fs::symlink_metadata(here);
        let link = info.is_ok_and(|info| info.file_type().is_symlink());
        if link {
            lock(&self.unknown).push(path.to_owned());
        }
        link
    }

    /// Whether `path` itself is a link, whatever that leads to.
    pub fn is_link(&self, path: &str) -> bool {
        // One of a distribution was followed as it was met.
        if self.wsl.is_some() {
            return self.links.contains_key(path);
        }
        let info = std::fs::symlink_metadata(path);
        info.is_ok_and(|info| info.file_type().is_symlink())
    }

    /// The same ground with nothing known of its folders.
    pub fn afresh(&self) -> Self {
        Self {
            wsl: self.wsl.clone(),
            home: self.home.clone(),
            links: self.links.clone(),
            ..Self::default()
        }
    }

    /// What lies in a folder, by its names' order. Nothing for one that is not there.
    pub fn list(&self, path: &str) -> Vec<Entry> {
        if let Some(known) = lock(&self.folders).get(path) {
            return known.clone();
        }
        let mut entries = Vec::new();
        let here = self.here(path).filter(|here| !self.is_unknown(path, here));
        let read = here.map(std::fs::read_dir);
        if let Some(Err(error)) = &read {
            if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
                lock(&self.failed).insert(path.to_owned());
            }
        }
        for entry in read.into_iter().flatten().flatten() {
            let told = entry.ok().and_then(|entry| {
                let (name, kind) = (entry.file_name(), entry.file_type());
                Some((name.into_string().ok()?, kind.ok()?, entry))
            });
            let Some((name, kind, entry)) = told else {
                lock(&self.partly).insert(path.to_owned());
                continue;
            };
            let mut is_folder = kind.is_dir();
            if kind.is_symlink() {
                let own = format!("{path}/{name}");
                let leads = self.here(&own).filter(|here| !self.is_unknown(&own, here));
                let info = leads.and_then(|leads| std::fs::metadata(leads).ok());
                is_folder = info.is_some_and(|info| info.is_dir());
            } else if self.wsl.is_some() && !is_folder {
                let info = entry.metadata().ok();
                let stamp = info.and_then(|info| Stamp::of(entry.path(), &info));
                if let Some(stamp) = stamp {
                    lock(&self.stamps).insert(format!("{path}/{name}"), stamp);
                }
            }
            entries.push(Entry { name, is_folder });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        lock(&self.folders).insert(path.to_owned(), entries.clone());
        entries
    }

    /// Whether nobody can tell all that lies in a folder, which was listed before.
    pub fn is_unread(&self, path: &str) -> bool {
        lock(&self.failed).contains(path) || lock(&self.partly).contains(path)
    }

    /// Where a link leads, as it says itself.
    fn leads(&self, path: &str) -> Option<String> {
        let to = match self.wsl {
            Some(_) => self.links.get(path)?.clone().unwrap_or_default(),
            None => std::fs::read_link(path).ok()?,
        };
        Some(to.to_string_lossy().into_owned())
    }

    /// How many files a folder holds in all, and what tells that from anything else it might: a change of it
    /// that goes over what its reader saw goes by that. Of a link in it that is where it leads, and not what
    /// lies there. None where any of it cannot be told: nobody knows what would go with it.
    pub fn holds(&self, path: &str) -> Option<(usize, String)> {
        let (mut count, mut all) = (0, String::new());
        let mut folders = vec![path.to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in self.list(&folder) {
                let own = format!("{folder}/{}", entry.name);
                let is_link = self.is_link(&own);
                if entry.is_folder && !is_link {
                    folders.push(own);
                    continue;
                }
                count += 1;
                let told = match is_link {
                    true => self.leads(&own),
                    false => {
                        let stamp = self.stamp(&own);
                        stamp.map(|own| format!("{} {}", own.bytes, own.exact))
                    }
                };
                all.push_str(&format!("{}\0{}\0", &own[path.len()..], told?));
            }
            if self.is_unread(&folder) {
                return None;
            }
        }
        Some((count, crate::memories::files::version(&all)))
    }

    /// Whether nothing is at `path`. Nobody can say so of what does not answer, or of what none is let look at.
    pub fn is_absent(&self, path: &str) -> bool {
        let info = self.here(path).map(std::fs::metadata);
        info.is_some_and(|info| match info {
            Ok(_) => false,
            Err(error) => matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
        })
    }

    /// The folders in one, by their paths.
    pub fn folders(&self, path: &str) -> Vec<String> {
        let own = self.list(path).into_iter().filter(|entry| entry.is_folder);
        own.map(|entry| format!("{path}/{}", entry.name)).collect()
    }

    pub fn is_folder(&self, path: &str) -> bool {
        let here = self.here(path).filter(|here| !self.is_unknown(path, here));
        here.is_some_and(|here| here.is_dir())
    }

    /// The file at `path`, if there is one.
    pub fn stamp(&self, path: &str) -> Option<Stamp> {
        if let Some(known) = lock(&self.stamps).get(path) {
            return Some(known.clone());
        }
        let here = self.here(path)?;
        if self.is_unknown(path, &here) {
            return None;
        }
        let info = std::fs::metadata(&here).ok();
        Stamp::of(here, &info.filter(|info| info.is_file())?)
    }

    /// The Markdown files under a folder, however deep, by their paths.
    pub fn texts(&self, path: &str) -> Vec<String> {
        let (mut texts, mut folders) = (Vec::new(), vec![path.to_owned()]);
        // Where the links on the way led: one may lead back to where it lies.
        let mut led: HashSet<PathBuf> = HashSet::new();
        while let Some(folder) = folders.pop() {
            for entry in self.list(&folder) {
                let own = format!("{folder}/{}", entry.name);
                // What a program keeps for itself, as the repository Codex has of its memories.
                if entry.is_folder && !entry.name.starts_with('.') {
                    if self.is_link(&own) {
                        let leads = self.here(&own).and_then(|own| own.canonicalize().ok());
                        if !leads.is_some_and(|leads| led.insert(leads)) {
                            continue;
                        }
                    }
                    folders.push(own);
                } else if !entry.is_folder && is_text(&entry.name) {
                    texts.push(own);
                }
            }
        }
        texts.sort();
        texts
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let here = self.here(path)?;
        if self.is_unknown(path, &here) {
            return None;
        }
        let bytes = std::fs::read(here).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// The links of a distribution it was asked about and nobody has followed.
    pub fn unfollowed(&self) -> Vec<String> {
        let mut own = std::mem::take(&mut *lock(&self.unknown));
        own.sort();
        own.dedup();
        own
    }

    /// The links that are known.
    pub fn links(&self) -> Vec<String> {
        self.links.keys().cloned().collect()
    }

    /// The same ground once these links are followed.
    pub fn follows(mut self, links: Vec<(String, Option<PathBuf>)>) -> Self {
        self.links.extend(links);
        lock(&self.folders).clear();
        lock(&self.stamps).clear();
        self
    }

    /// The folder Claude Code keeps under `key`, which says no more of a path than its letters and
    /// digits: found by going down from the root wherever a name fits. None where none does, which is
    /// how a project that is gone is known.
    pub fn folder_of_key(&self, key: &str) -> Option<String> {
        let (root, rest) = self.parted(key)?;
        if rest.is_empty() {
            return Some(format!("{root}/"));
        }
        self.goes_down(&root, &rest, key.len() >= LONGEST_KEY)
    }

    /// Where the way of a key begins, and what is left of it.
    fn parted(&self, key: &str) -> Option<(String, String)> {
        let key = self.plain(key);
        Some(match self.is_windows() {
            true => {
                let drive = key.get(..1)?;
                let rest = key.get(1..)?.strip_prefix("--")?;
                (format!("{}:", drive.to_uppercase()), rest.to_owned())
            }
            false => (String::new(), key.strip_prefix('-')?.to_owned()),
        })
    }

    /// Whether nobody can tell now what lies under `key`: the disk it was on is away, or what is on the way
    /// there does not answer.
    pub fn is_away(&self, key: &str) -> bool {
        // One of another system, as a chat that worked there left it.
        let Some((root, rest)) = self.parted(key) else {
            return true;
        };
        if self.is_windows() {
            return !Path::new(&format!("{root}/")).is_dir() || self.fails_below(&root, &rest);
        }
        // Where disks are brought in, each under a name of its own.
        let mounts = ["/mnt", "/media", "/run/media", "/Volumes"];
        let mount = mounts.iter().find(|mount| {
            let own = self.plain(&project_key(mount));
            let below = rest.strip_prefix(own.trim_start_matches('-'));
            below.is_some_and(|below| below.starts_with('-'))
        });
        let Some(mount) = mount else {
            return self.fails_below(&root, &rest);
        };
        let below = &rest[mount.len()..];
        let disks = self.list(mount).into_iter().filter(|entry| entry.is_folder);
        // One that is taken out leaves its folder empty behind, or none.
        let mut disks = disks.filter(|disk| {
            let own = self.plain(&project_key(&disk.name));
            let within = below == own || below.starts_with(&format!("{own}-"));
            within && !self.list(&format!("{mount}/{}", disk.name)).is_empty()
        });
        disks.next().is_none() || self.fails_below(&root, &rest)
    }

    /// Whether a folder on the way there is not to be read.
    fn fails_below(&self, folder: &str, rest: &str) -> bool {
        let within = match folder.is_empty() || folder.ends_with(':') {
            true => format!("{folder}/"),
            false => folder.to_owned(),
        };
        let entries = self.list(&within);
        if lock(&self.failed).contains(&within) {
            return true;
        }
        let mut below = entries.into_iter().filter(|entry| entry.is_folder);
        below.any(|entry| {
            let name = self.plain(&project_key(&entry.name));
            let after = rest.strip_prefix(name.as_str());
            let after = after.and_then(|after| after.strip_prefix('-'));
            after.is_some_and(|after| self.fails_below(&format!("{folder}/{}", entry.name), after))
        })
    }

    fn goes_down(&self, folder: &str, rest: &str, cut: bool) -> Option<String> {
        let within = match folder.is_empty() || folder.ends_with(':') {
            true => format!("{folder}/"),
            false => folder.to_owned(),
        };
        for entry in self
            .list(&within)
            .into_iter()
            .filter(|entry| entry.is_folder)
        {
            let name = self.plain(&project_key(&entry.name));
            let own = format!("{folder}/{}", entry.name);
            // One that was cut short ends with a number of its own.
            if rest == name
                || cut && name.starts_with(rest.rsplit_once('-').map_or(rest, |own| own.0))
            {
                return Some(own);
            }
            let below = rest.strip_prefix(name.as_str());
            if let Some(below) = below.and_then(|below| below.strip_prefix('-')) {
                if let Some(found) = self.goes_down(&own, below, cut) {
                    return Some(found);
                }
            }
        }
        None
    }
}

/// How long a key Claude Code gives a folder gets before it is cut short.
const LONGEST_KEY: usize = 200;

fn is_text(name: &str) -> bool {
    let ends = name.rsplit_once('.').map_or("", |(_, ends)| ends);
    ends.eq_ignore_ascii_case("md") || ends.eq_ignore_ascii_case("mdc")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &Path) -> String {
        slashed(&path.to_string_lossy())
    }

    #[test]
    fn a_folder_is_found_by_the_key_of_its_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let real = dunce(dir.path());
        for folder in [
            "Unreal Projects/blue.vox",
            "Unreal/Other",
            "Unreal-Projects",
        ] {
            std::fs::create_dir_all(real.join(folder)).unwrap();
        }
        let ground = Ground::new(None, "/home/me");
        let base = at(&real);
        for folder in ["Unreal Projects/blue.vox", "Unreal/Other"] {
            let path = format!("{base}/{folder}");
            let found = ground.folder_of_key(&project_key(&path.replace('/', "\\")));
            let found = found.unwrap_or_else(|| panic!("{path}"));
            assert!(found.eq_ignore_ascii_case(&path), "{found} for {path}");
        }
        // One of the two that share its key: which, nobody can tell.
        let either = ground.folder_of_key(&project_key(&format!("{base}/Unreal Projects")));
        assert!(either.is_some());
        assert_eq!(
            ground.folder_of_key(&project_key(&format!("{base}/Gone"))),
            None
        );
        assert_eq!(ground.folder_of_key("ssh-6480dd71"), None);
    }

    /// Where a folder really lies, without the sign Windows puts before such a path.
    fn dunce(path: &Path) -> PathBuf {
        let real = std::fs::canonicalize(path).unwrap();
        let text = real.to_string_lossy().into_owned();
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
    }

    /// A distribution's files are told with their folder, those behind its links too, and are the same as
    /// asked for by themselves.
    #[cfg(windows)]
    #[test]
    fn a_distribution_tells_its_files_with_their_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("memory/deep")).unwrap();
        for file in ["memory/one.md", "memory/deep/two.md"] {
            std::fs::write(dir.path().join(file), "text").unwrap();
        }
        let links = || vec![("/home/me/kept".to_owned(), Some(dir.path().to_owned()))];
        let new = || Ground::new(Some("Ubuntu".into()), "/home/me").follows(links());
        let base = "/home/me/kept/memory";
        let ground = new();
        assert_eq!(ground.texts(base).len(), 2);
        assert_eq!(lock(&ground.stamps).len(), 2);
        for file in ["one.md", "deep/two.md"] {
            let path = format!("{base}/{file}");
            let (told, asked) = (ground.stamp(&path).unwrap(), new().stamp(&path).unwrap());
            assert_eq!((told.bytes, told.modified), (4, asked.modified));
            assert_eq!(std::fs::read(told.here).unwrap(), b"text");
        }
        assert_eq!(ground.links(), ["/home/me/kept"]);
        // What is there once more is looked at once more.
        let again = ground.follows(vec![]);
        std::fs::write(dir.path().join("memory/one.md"), "longer").unwrap();
        assert_eq!(again.stamp(&format!("{base}/one.md")).unwrap().bytes, 6);
    }

    /// What is new in a folder, or another there, is told from what its reader saw.
    #[test]
    fn what_a_folder_holds_is_told_from_anything_else() {
        let dir = tempfile::tempdir().unwrap();
        let real = dunce(dir.path());
        std::fs::create_dir_all(real.join("skill").join("more")).unwrap();
        let write = |path: &str, text: &str| {
            std::fs::write(real.join("skill").join(path), text).unwrap();
        };
        write("SKILL.md", "One");
        let link = real.join("skill").join("again");
        crate::linking::make_link(&real.join("skill"), &link, true).unwrap();
        let folder = format!("{}/skill", at(&real));
        let holds = || Ground::new(None, "").holds(&folder).unwrap();
        // A link that leads back to where it lies is a file as any, and gone through once at most.
        let (count, before) = holds();
        assert_eq!(count, 2);
        assert_eq!(Ground::new(None, "").texts(&folder).len(), 2);
        write("run.mjs", "1");
        let (count, more) = holds();
        assert!(count == 3 && more != before);
        write("run.mjs", "2 ");
        assert_ne!(holds().1, more);
        assert_eq!(holds().1, holds().1);
        // The same link, that leads elsewhere by now.
        let before = holds().1;
        std::fs::create_dir(real.join("other")).unwrap();
        let gone = std::fs::remove_file(&link).or_else(|_| std::fs::remove_dir(&link));
        gone.unwrap();
        crate::linking::make_link(&real.join("other"), &link, true).unwrap();
        assert_ne!(holds().1, before);
    }

    #[test]
    fn texts_lie_however_deep_but_not_where_a_program_keeps_its_own() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["a/b", ".git"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        for file in ["one.md", "a/b/two.MD", "a/three.txt", ".git/four.md"] {
            std::fs::write(dir.path().join(file), "text").unwrap();
        }
        let ground = Ground::new(None, "");
        let base = at(dir.path());
        assert_eq!(
            ground.texts(&base),
            [format!("{base}/a/b/two.MD"), format!("{base}/one.md")]
        );
        assert_eq!(ground.texts(&format!("{base}/none")), Vec::<String>::new());
        let stamp = ground.stamp(&format!("{base}/one.md")).unwrap();
        assert_eq!(stamp.bytes, 4);
        assert!(ground.stamp(&base).is_none());
    }
}
