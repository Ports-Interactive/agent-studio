//! Saved conversations, one file each.
//!
//! `workspace.json` and the sync checkpoint used to hold their conversations, so saving one wrote
//! every one of them: on 2026-12-07, 914 MB for the 7 MB of the six chats that had changed, 340 to
//! 390 GB an hour while those six replied (docs/decisions/a-file-for-each-chat.md). Each of the two
//! files now lists its conversations beside everything else it holds, and a folder keeps each of
//! them as the JSON text it was saved as. A save writes the conversations that changed to new
//! files, and then the list, which takes the place of the list before in one step. Until that step
//! the list on disk names the files it named, all of them still there, so a save that fails or is
//! cut short changed nothing. After it, the files that only the list before named go.
//!
//! A reply that runs saves its conversation every few seconds. What is new in it goes to the end of
//! a file beside the conversation's, without the list, until the conversation is written again
//! (`Store::add_to`, chat_additions.rs). Whoever reads it gets both as one text, and tells one save of
//! it from the next by `Entry::name`.
//!
//! A file from before this holds its conversations itself (`Found::Whole`), and becomes a list
//! with the next save. Releases up to 1.5.0 refuse to open a list, whose version they do not know,
//! and write nothing over it.
use crate::{
    chat_additions::{self, Addition, Change},
    light_chats,
    parts::{self, Chats},
};
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Map, Value};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    fs::File,
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex, PoisonError, RwLock,
    },
    time::SystemTime,
};

/// The version of a file that lists its conversations. Workspaces that hold theirs go up to 3.
pub(crate) const VERSION: u64 = 4;

/// A file that lists conversations, and the folder beside it that holds them.
pub struct Store {
    list: &'static str,
    folder: &'static str,
    /// The version its list is written as. It reads those from `VERSION` on.
    version: u64,
    /// Whether a conversation that was left out because its file was gone is there again once the
    /// file is, as when a virus scanner gives back what it took.
    remembers: bool,
    /// Whether what is made of its conversations is kept beside them (light_chats.rs).
    light: bool,
    /// The folder of what replies that run add to its conversations, where they do.
    additions: Option<&'static str>,
}
/// The workspace of this computer.
pub const WORKSPACE: Store = Store {
    list: "workspace.json",
    folder: "chats",
    version: VERSION,
    remembers: true,
    light: true,
    additions: Some("chat-additions"),
};
/// The sync checkpoint, with each conversation as the relay last had it.
pub const CHECKPOINT: Store = Store {
    list: "sync-state.json",
    folder: "sync-chats",
    // Its conversations name their work and their pages (relay_sync/pieces.rs). Releases up to 2.0.5
    // know no names, and take this version for none: they compare everything with the relay once more.
    version: 5,
    // What came back would be older than the rest, and pass for what both sides last agreed on.
    remembers: false,
    light: false,
    additions: None,
};

/// How much may be added to a conversation before it is written whole again: a quarter of what its own
/// file has, since each save and whoever reads the conversation reads all of it, and this much in any
/// case. A whole write writes the list too, which for some thousands of conversations has half of this.
const ADDED: u64 = 1 << 20;

/// How often this app saved a list, and added to a conversation of it.
#[derive(Default)]
struct Saves {
    /// Held to write while one list gives way to the next: Windows shows no file at all for a moment
    /// then, which a reader took for a workspace without chats.
    lists: RwLock<u64>,
    added: AtomicU64,
}

/// What tells a store's list from the one that replaces it (`Store::stamp`): its size, when it was written,
/// and how often this app had saved it by then. Two saves within one tick of the system's clock can have the
/// same size, and whoever went by that alone read the chats as they were before, until the next save.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stamp {
    bytes: u64,
    written: SystemTime,
    saves: u64,
}

/// A conversation as a list names it, by its file and how many bytes that holds, with what was added
/// to it since.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Entry {
    pub id: String,
    file: String,
    bytes: u64,
    /// How many bytes its additions have. The list stays as it is as they come, and does not say.
    #[serde(skip)]
    added: u64,
}

/// What a list holds.
#[derive(Debug, Default)]
pub struct Listed {
    /// Everything but the conversations.
    pub rest: Map<String, Value>,
    pub chats: Vec<Entry>,
    /// Conversations left out because their files were gone.
    missing: Vec<Entry>,
    /// The number the last save gave its files.
    saves: u64,
}

impl Listed {
    /// The ids of the conversations that were left out because their files were gone, which may come back.
    pub fn missing(&self) -> impl Iterator<Item = &str> {
        self.missing.iter().map(|chat| &*chat.id)
    }

    /// A list of no conversations yet, holding `rest`.
    pub fn empty(rest: Map<String, Value>) -> Self {
        Self {
            rest,
            ..Self::default()
        }
    }
    /// The ids of the conversations whose files are gone.
    pub fn gone(&self) -> impl Iterator<Item = &String> {
        self.missing.iter().map(|chat| &chat.id)
    }
}

impl Entry {
    /// One that a test makes itself.
    #[cfg(test)]
    pub fn of(id: &str, file: String, bytes: u64) -> Self {
        Self {
            id: id.into(),
            file,
            bytes,
            added: 0,
        }
    }

    /// Its own file, which stays the same while replies add to it: `name` tells one save from the next.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// What this save of the conversation is called, and no other one: its file, with how much was
    /// added to it.
    pub fn name(&self) -> Cow<'_, str> {
        match self.added {
            0 => Cow::Borrowed(&self.file),
            added => Cow::Owned(format!("{}+{added}", self.file)),
        }
    }

    /// What tells this save of the conversation from every other: the number of its file, and how long
    /// that is, for a folder that somebody put back from before, with how much was added to it.
    pub fn mark(&self) -> Value {
        match self.added {
            0 => serde_json::json!([number(&self.file), self.bytes]),
            added => serde_json::json!([number(&self.file), self.bytes, added]),
        }
    }

    /// How many bytes were added to it since its file was written.
    pub fn added(&self) -> u64 {
        self.added
    }

    /// About how many bytes its text has.
    pub fn size(&self) -> u64 {
        self.bytes + self.added
    }

    /// How many bytes its text has, where that is known without reading it.
    pub fn length(&self) -> Option<u64> {
        (self.added == 0).then_some(self.bytes)
    }
}

/// What a store's file is.
#[derive(Debug)]
pub enum Found {
    Nothing,
    Listed(Listed),
    /// A file that holds its conversations itself.
    Whole,
}

/// What came of adding what a reply came to (`Store::add_to`).
#[derive(Debug, PartialEq)]
pub enum Added {
    /// This is the conversation now.
    To(Entry),
    /// The reply is saved as it is already.
    Nothing,
    /// The conversation holds no such reply.
    NoReply,
    /// The conversation is to be written whole.
    Not,
}

/// Which save of a conversation one is: the number of its file, and how much was added to it. A later
/// one is more.
pub type Saved = (u64, u64);

/// Why a save was not made. What was saved before is as it was.
#[derive(Debug)]
pub enum Unsaved {
    /// It names a conversation that it does not give and that is not saved.
    Unknown,
    Failed(io::Error),
}
impl From<io::Error> for Unsaved {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

impl Store {
    /// The saves of the list at this path. The app has one folder of each, and its tests many.
    fn saves(path: &Path) -> Arc<Saves> {
        static SAVES: Mutex<BTreeMap<PathBuf, Arc<Saves>>> = Mutex::new(BTreeMap::new());
        let mut saves = SAVES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(saves) = saves.get(path) {
            return saves.clone();
        }
        saves.entry(path.into()).or_default().clone()
    }

    /// What tells the list as it is saved now from any other, or none where there is no such file.
    pub fn stamp(&self, root: &Path) -> Option<Stamp> {
        let path = root.join(self.list);
        let saves = Self::saves(&path);
        let saves = saves.lists.read().unwrap_or_else(PoisonError::into_inner);
        let file = std::fs::metadata(&path).ok()?;
        Some(Stamp {
            bytes: file.len(),
            written: file.modified().ok()?,
            saves: *saves,
        })
    }

    /// The same of the conversations as they are saved now, to which a reply may have been added without
    /// another list.
    pub fn stamp_of_all(&self, root: &Path) -> Option<(Stamp, u64)> {
        let added = Self::saves(&root.join(self.list));
        let added = added.added.load(Ordering::SeqCst);
        Some((self.stamp(root)?, added))
    }

    /// Reads the list.
    pub fn read(&self, root: &Path) -> io::Result<Found> {
        #[derive(Deserialize)]
        struct List {
            saves: u64,
            chats: Vec<Entry>,
            #[serde(default)]
            missing: Vec<Entry>,
            rest: Map<String, Value>,
        }
        // Before the list: what was added to a file goes only once a later list names another one. So
        // whoever reads while a conversation is written whole finds it as it was or as it is, and never
        // its file alone.
        let additions = self.additions(root)?;
        let Some((mut file, mut bytes)) = self.start(root)? else {
            return Ok(Found::Nothing);
        };
        if !self.is_list(&bytes) {
            return Ok(Found::Whole);
        }
        file.read_to_end(&mut bytes)?;
        let List {
            saves,
            mut chats,
            mut missing,
            rest,
        } = serde_json::from_slice(&bytes).map_err(|_| io::Error::from(ErrorKind::InvalidData))?;
        // A list names files of its own folder alone.
        if chats
            .iter()
            .chain(&missing)
            .any(|chat| number(&chat.file).is_none())
        {
            return Err(ErrorKind::InvalidData.into());
        }
        if !additions.is_empty() {
            for chat in chats.iter_mut().chain(&mut missing) {
                chat.added = additions.get(&chat.file).copied().unwrap_or(0);
            }
        }
        Ok(Found::Listed(Listed {
            rest,
            chats,
            missing,
            saves,
        }))
    }

    /// How many bytes were added to each conversation that was added to, by its file.
    fn additions(&self, root: &Path) -> io::Result<HashMap<String, u64>> {
        let mut additions = HashMap::new();
        let Some(folder) = self.additions else {
            return Ok(additions);
        };
        let entries = match std::fs::read_dir(root.join(folder)) {
            Ok(entries) => entries,
            // Nor has a file in its place any.
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                return Ok(additions)
            }
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(file) = added_to_which(&name) else {
                continue;
            };
            // What a folder says of a file's size can be behind the file.
            match patiently(|| std::fs::metadata(entry.path())) {
                Ok(there) => drop(additions.insert(file.to_owned(), there.len())),
                // The conversation was written whole meanwhile.
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(additions)
    }

    /// The file of what was added to the conversation of this file: a line for each save.
    fn additions_of(&self, root: &Path, file: &str) -> Option<PathBuf> {
        Some(root.join(self.additions?).join(format!("{file}l")))
    }

    /// Removes a conversation's file, which nothing names any more, and with it what was added to it: that
    /// stays with one that another program holds, until the next start.
    fn forget(&self, root: &Path, file: &str) {
        match std::fs::remove_file(root.join(self.folder).join(file)) {
            Err(error) if error.kind() != ErrorKind::NotFound => {}
            _ => self.forget_additions(root, file),
        }
    }

    /// Removes what was added to the conversation of this file, which is gone. What was saved and cannot be
    /// read stays, under a name nothing else takes, as with a conversation (`open`).
    fn forget_additions(&self, root: &Path, file: &str) {
        let Some(path) = self.additions_of(root, file) else {
            return;
        };
        let Ok(lines) = std::fs::read(&path) else {
            return;
        };
        let (_, whole) = chat_additions::read(&lines);
        // All but a last line, which a crash cut short.
        let _ = if lines[whole as usize..].contains(&b'\n') {
            std::fs::rename(&path, path.with_extension("jsonl.damaged"))
        } else {
            std::fs::remove_file(&path)
        };
    }

    /// Whether replies added to conversations that were not written whole since, as far as the files'
    /// names tell. It waits for no file that another program holds.
    pub fn has_additions(&self, root: &Path) -> bool {
        let folder = self.additions.map(|folder| root.join(folder));
        let held = folder.and_then(|folder| std::fs::read_dir(folder).ok());
        let mut held = held.into_iter().flatten().flatten();
        held.any(|file| added_to_which(&file.file_name()).is_some())
    }

    /// Whether the file holds its conversations itself.
    pub fn is_whole(&self, root: &Path) -> bool {
        matches!(self.start(root), Ok(Some((_, start))) if !self.is_list(&start))
    }

    /// The file, read as far as tells what it is: one that holds its conversations itself runs to
    /// hundreds of megabytes.
    fn start(&self, root: &Path) -> io::Result<Option<(File, Vec<u8>)>> {
        let path = root.join(self.list);
        let saves = Self::saves(&path);
        let opened = patiently(|| {
            let _there = saves.lists.read().unwrap_or_else(PoisonError::into_inner);
            File::open(&path)
        });
        let mut file = match opened {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut start = Vec::new();
        Read::by_ref(&mut file).take(64).read_to_end(&mut start)?;
        Ok(Some((file, start)))
    }

    /// Reads the list for a window, with the ids of the conversations whose file is gone or was cut
    /// short. Files the list does not name go: a save that was cut short made them, or one that
    /// took their place could not remove them.
    pub fn open(&self, root: &Path) -> io::Result<(Found, HashSet<String>)> {
        let mut listed = match self.read(root)? {
            Found::Listed(listed) => listed,
            found => return Ok((found, HashSet::new())),
        };
        let folder = root.join(self.folder);
        let held = files(&folder)?;
        let there = |chat: &Entry| is_there(&folder, &held, chat);
        let mut lost = HashSet::new();
        for chat in listed.chats.iter().filter(|chat| !there(chat)) {
            lost.insert(chat.id.clone());
            // What is left of it stays, under a name nothing else takes.
            let _ = std::fs::rename(
                folder.join(&chat.file),
                folder.join(format!("{}.damaged", chat.file)),
            );
        }
        let mut ids: HashSet<String> = listed.chats.iter().map(|chat| chat.id.clone()).collect();
        for chat in std::mem::take(&mut listed.missing) {
            if !there(&chat) {
                listed.missing.push(chat);
            } else if ids.insert(chat.id.clone()) {
                listed.chats.push(chat);
            }
        }
        let named: HashSet<&str> = listed
            .chats
            .iter()
            .chain(&listed.missing)
            .map(|chat| chat.file.as_str())
            .collect();
        // Another file of a conversation that is lost may stand in for it (`newest`).
        let spared = lost.iter().chain(listed.gone());
        let spared: HashSet<String> = spared.map(|id| name(id)).collect();
        let goes = |file: &str| {
            let of = file.split('.').next().unwrap_or_default();
            !named.contains(file) && !spared.contains(of)
        };
        let added = self.additions(root)?;
        for file in held.keys().chain(added.keys()).filter(|file| goes(file)) {
            self.forget(root, file);
        }
        if self.light {
            light_chats::clear(root, &named);
        }
        Ok((Found::Listed(listed), lost))
    }

    /// Whether the file of any conversation the list names is gone or was cut short.
    pub fn lacks_any(&self, root: &Path, listed: &Listed) -> io::Result<bool> {
        let folder = root.join(self.folder);
        let held = files(&folder)?;
        let mut chats = listed.chats.iter();
        Ok(chats.any(|chat| !is_there(&folder, &held, chat)))
    }

    /// The newest text the folder has of a conversation whose file is gone, and which save it is. A list
    /// that was put back from before names files that others took the place of since, and a program that held
    /// one can have kept a save from removing it.
    pub fn newest(&self, root: &Path, id: &str) -> Option<(Saved, Box<RawValue>)> {
        let folder = root.join(self.folder);
        let start = format!("{}.", name(id));
        let mut held: Vec<String> = files(&folder)
            .ok()?
            .into_keys()
            .filter(|file| file.starts_with(&start))
            .collect();
        held.sort_by_key(|file| std::cmp::Reverse(number(file)));
        held.iter().find_map(|file| {
            let text = std::fs::read_to_string(folder.join(file)).ok()?;
            // A save that was cut short can have left part of it.
            let text = RawValue::from_string(text).ok()?;
            let number = number(file).filter(|_| parts::id(&text).as_deref() == Some(id))?;
            let (additions, added) = match self.added_to(root, file, u64::MAX) {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Some(((number, 0), text))
                }
                // What was added cannot be read now, and without it this is older than it says.
                added => added.ok()?,
            };
            // Where that is none of it, this is no later than its own file.
            let (text, all) = chat_additions::with(text.get().to_owned(), &additions);
            let save = (number, if all { added } else { 0 });
            Some((save, RawValue::from_string(text).ok()?))
        })
    }

    /// When a conversation was last saved, in milliseconds, or last added to.
    pub fn last_saved(&self, root: &Path) -> Option<u64> {
        let folders = [Some(self.folder), self.additions];
        let held = folders
            .into_iter()
            .flatten()
            .filter_map(|folder| std::fs::read_dir(root.join(folder)).ok())
            .flat_map(Iterator::flatten);
        held.filter(|file| {
            let name = file.file_name();
            let name = name.to_str().map(|name| name.trim_end_matches('l'));
            name.is_some_and(|name| number(name).is_some())
        })
        .filter_map(|file| file.metadata().ok()?.modified().ok())
        .max()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|at| at.as_millis() as u64)
    }

    /// Whether the folder holds conversations.
    pub fn holds_files(&self, root: &Path) -> bool {
        files(&root.join(self.folder)).is_ok_and(|held| !held.is_empty())
    }

    /// The file of a conversation.
    pub fn path(&self, root: &Path, chat: &Entry) -> PathBuf {
        root.join(self.folder).join(&chat.file)
    }

    /// A conversation's text, with all that was added to it.
    pub fn text(&self, root: &Path, chat: &Entry) -> io::Result<String> {
        let text = self.own_text(root, chat)?;
        if chat.added == 0 {
            return Ok(text);
        }
        let (additions, _) = self.added_to(root, &chat.file, chat.added)?;
        Ok(chat_additions::with(text, &additions).0)
    }

    /// What a conversation's own file holds.
    fn own_text(&self, root: &Path, chat: &Entry) -> io::Result<String> {
        let path = self.path(root, chat);
        let mut text = String::new();
        patiently(|| File::open(&path))?.read_to_string(&mut text)?;
        if text.len() as u64 == chat.bytes {
            Ok(text)
        } else {
            Err(ErrorKind::InvalidData.into())
        }
    }

    /// The part of it from one byte to another.
    fn own_part(&self, root: &Path, chat: &Entry, at: (usize, usize)) -> io::Result<String> {
        let path = self.path(root, chat);
        let mut file = patiently(|| File::open(&path))?;
        let (begins, ends) = (at.0 as u64, at.1 as u64);
        if file.metadata()?.len() != chat.bytes || begins > ends || ends > chat.bytes {
            return Err(ErrorKind::InvalidData.into());
        }
        file.seek(SeekFrom::Start(begins))?;
        let mut text = String::with_capacity(at.1 - at.0);
        file.take(ends - begins).read_to_string(&mut text)?;
        Ok(text)
    }

    /// What was added to the conversation of this file, as far as the first `upto` bytes of it tell, and
    /// how many of these are whole.
    fn added_to(&self, root: &Path, file: &str, upto: u64) -> io::Result<(Vec<Addition>, u64)> {
        let path = self.additions_of(root, file).ok_or(ErrorKind::NotFound)?;
        let mut lines = Vec::new();
        patiently(|| File::open(&path))?
            .take(upto)
            .read_to_end(&mut lines)?;
        Ok(chat_additions::read(&lines))
    }

    /// Saves a reply as it goes on: what `change` makes of its message as it is saved goes to the end of
    /// what was added to its conversation. `change` answers what changed (`chat_additions::differ`), or
    /// nothing where the conversation is to be written whole. What is added is on the disk once this
    /// returns. One that fails leaves everything as it was.
    pub fn add_to(
        &self,
        root: &Path,
        chat: &Entry,
        run: &str,
        change: impl FnOnce(&Map<String, Value>) -> Option<Vec<Change>>,
    ) -> io::Result<Added> {
        let Some(path) = self.additions_of(root, &chat.file) else {
            return Ok(Added::Not);
        };
        let (additions, whole) = match chat.added {
            0 => (Vec::new(), 0),
            added => self.added_to(root, &chat.file, added)?,
        };
        // Nobody would read what stands behind a line that a crash cut short, or that is damaged.
        if whole != chat.added {
            return Ok(Added::Not);
        }
        // Where its message stands in the conversation's file, which the first line of it has.
        let known = additions.iter().find(|addition| addition.run == run);
        let (at, own) = match known.map(|addition| addition.at) {
            Some(at) => (at, self.own_part(root, chat, at)?),
            None => {
                let text = self.own_text(root, chat)?;
                let Some(at) = chat_additions::place(&text, run) else {
                    return Ok(Added::NoReply);
                };
                (at, text[at.0..at.1].to_owned())
            }
        };
        let of = chat_additions::digest(&own);
        let of_it = additions.iter().filter(|addition| addition.at == at);
        let Some((Value::Object(message), true)) = chat_additions::message(&own, &of, of_it) else {
            return Ok(Added::Not);
        };
        let Some(changes) = change(&message) else {
            return Ok(Added::Not);
        };
        if changes.is_empty() {
            return Ok(Added::Nothing);
        }
        let run = run.to_owned();
        let line = Addition {
            run,
            at,
            of,
            changes,
        };
        let line = line.line()?;
        let added = chat.added + line.len() as u64;
        if added > (chat.bytes / 4).max(ADDED) {
            return Ok(Added::Not);
        }
        let folder = path.parent().unwrap_or(root);
        match std::fs::create_dir(folder) {
            Ok(()) => settle(root),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let mut options = File::options();
        options.write(true).create(true).truncate(false);
        // The user's alone, as the conversations' files are.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = patiently(|| options.open(&path))?;
        if file.seek(SeekFrom::End(0))? != chat.added {
            return Ok(Added::Not);
        }
        file.write_all(&line)
            .and_then(|()| file.sync_all())
            .inspect_err(|_| drop(file.set_len(chat.added)))?;
        if chat.added == 0 {
            settle(folder);
        }
        let saves = Self::saves(&root.join(self.list));
        saves.added.fetch_add(1, Ordering::SeqCst);
        Ok(Added::To(Entry {
            added,
            ..chat.clone()
        }))
    }

    /// The text of the conversation the list names by this id.
    pub fn find(&self, root: &Path, id: &str) -> io::Result<Option<String>> {
        let mut replaced: Option<String> = None;
        loop {
            let Found::Listed(listed) = self.read(root)? else {
                return Ok(None);
            };
            let Some(chat) = listed.chats.into_iter().find(|chat| chat.id == id) else {
                return Ok(None);
            };
            match self.text(root, &chat) {
                // A save gave it another file meanwhile, which the list now names.
                Err(error)
                    if error.kind() == ErrorKind::NotFound
                        && replaced.as_deref() != Some(&*chat.name()) =>
                {
                    replaced = Some(chat.name().into_owned())
                }
                text => return text.map(Some),
            }
        }
    }

    /// Hands every conversation the list names to `visit`, one saved meanwhile as it was or as it
    /// is, and returns everything else the list holds. `None` when the file is no list.
    pub fn each(
        &self,
        root: &Path,
        mut visit: impl FnMut(&str),
    ) -> io::Result<Option<Map<String, Value>>> {
        let Found::Listed(listed) = self.read(root)? else {
            return Ok(None);
        };
        for chat in &listed.chats {
            match self.text(root, chat) {
                Ok(text) => visit(&text),
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    if let Some(text) = self.find(root, &chat.id)? {
                        visit(&text);
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(Some(listed.rest))
    }

    /// Saves `rest` and these conversations, in this order: each as the text given with it, or else
    /// as it is saved. `kept` holds the conversations of a file that held them itself, which have no
    /// files yet. Files named by `reading` stay, for a window that still reads them.
    pub fn save(
        &self,
        root: &Path,
        rest: &Map<String, Value>,
        chats: &[(&str, Option<&RawValue>)],
        kept: &Chats,
        reading: &HashSet<String>,
    ) -> Result<(), Unsaved> {
        #[derive(Serialize)]
        struct List<'a> {
            // First, for `read` to tell it by.
            version: u64,
            saves: u64,
            chats: &'a [Entry],
            #[serde(skip_serializing_if = "<[_]>::is_empty")]
            missing: &'a [&'a Entry],
            rest: &'a Map<String, Value>,
        }
        let before = match self.read(root) {
            Ok(Found::Listed(listed)) => listed,
            Ok(Found::Nothing | Found::Whole) => Listed::default(),
            // A list that cannot be read completes nothing: a save that gives everything heals it.
            Err(error) if error.kind() == ErrorKind::InvalidData => Listed::default(),
            Err(error) => return Err(error.into()),
        };
        let saved: HashMap<&str, &Entry> = before
            .missing
            .iter()
            .chain(&before.chats)
            .map(|chat| (chat.id.as_str(), chat))
            .collect();
        if chats
            .iter()
            .any(|(id, text)| text.is_none() && !saved.contains_key(id) && !kept.contains_key(*id))
        {
            return Err(Unsaved::Unknown);
        }
        let folder = root.join(self.folder);
        std::fs::create_dir_all(&folder)?;
        let mut made = Made {
            store: self,
            root,
            folder: &folder,
            number: before.saves + 1,
            files: Vec::new(),
        };
        let mut entries = Vec::with_capacity(chats.len());
        for (id, text) in chats {
            let has = saved.get(id).copied();
            let text = match (text, has) {
                (Some(text), Some(entry)) if self.holds(root, entry, text.get()) => None,
                (Some(text), _) => Some(text.get()),
                (None, Some(_)) => None,
                (None, None) => kept.get(*id).map(|text| text.get()),
            };
            entries.push(match (text, has) {
                (Some(text), _) => made.add(id, text)?,
                (None, Some(entry)) => entry.clone(),
                (None, None) => return Err(Unsaved::Unknown),
            });
        }
        step()?;
        made.fill()?;
        settle(&folder);
        // Conversations this save leaves out whose files are gone.
        let mut ids: HashSet<&str> = chats.iter().map(|(id, _)| *id).collect();
        let missing: Vec<&Entry> = before
            .chats
            .iter()
            .filter(|chat| !ids.contains(chat.id.as_str()) && !folder.join(&chat.file).exists())
            .chain(&before.missing)
            .filter(|_| self.remembers)
            .collect();
        let missing: Vec<&Entry> = missing
            .into_iter()
            .filter(|chat| ids.insert(chat.id.as_str()))
            .collect();
        let mut list = tempfile::NamedTempFile::new_in(root)?;
        step()?;
        let mut out = io::BufWriter::with_capacity(1 << 20, list.as_file_mut());
        serde_json::to_writer(
            &mut out,
            &List {
                version: self.version,
                saves: made.number,
                chats: &entries,
                missing: &missing,
                rest,
            },
        )
        .map_err(io::Error::from)?;
        out.flush()?;
        drop(out);
        step()?;
        list.as_file().sync_all()?;
        step()?;
        let path = root.join(self.list);
        let saves = Self::saves(&path);
        replace_by(list, |list| {
            let mut saves = saves.lists.write().unwrap_or_else(PoisonError::into_inner);
            std::fs::rename(list, &path)?;
            *saves += 1;
            Ok(())
        })?;
        // Saved. What follows tidies up.
        let made: HashSet<String> = made.files.drain(..).map(|(file, _)| file).collect();
        settle(root);
        if self.light {
            let made = entries.iter().filter(|chat| made.contains(&chat.file));
            light_chats::saved(root, made.cloned());
        }
        let named: HashSet<&str> = entries.iter().map(|chat| chat.file.as_str()).collect();
        // One whose file was gone may come back, and what was added to it is for that.
        let gone: HashSet<&str> = missing.iter().map(|chat| chat.file.as_str()).collect();
        for chat in &before.chats {
            if !named.contains(chat.file.as_str())
                && !reading.contains(&chat.file)
                && step().is_ok()
            {
                if self.light {
                    light_chats::gone(root, &chat.file);
                }
                if chat.added > 0 && !gone.contains(chat.file.as_str()) {
                    self.forget(root, &chat.file);
                } else {
                    let _ = std::fs::remove_file(folder.join(&chat.file));
                }
            }
        }
        Ok(())
    }

    /// Whether a file that starts this way is a list: `save` writes its version first.
    fn is_list(&self, start: &[u8]) -> bool {
        let start: Vec<u8> = start
            .iter()
            .copied()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        (VERSION..=self.version)
            .any(|version| start.starts_with(format!(r#"{{"version":{version},"#).as_bytes()))
    }

    /// Whether a conversation's file holds exactly this text. One that was added to is written whole by
    /// every save that gives it.
    fn holds(&self, root: &Path, chat: &Entry, text: &str) -> bool {
        chat.length() == Some(text.len() as u64)
            && self.text(root, chat).is_ok_and(|saved| saved == text)
    }
}

/// The files a save has made, each with the text it is for. They go again when the save does not
/// end.
struct Made<'a> {
    store: &'a Store,
    root: &'a Path,
    folder: &'a Path,
    number: u64,
    files: Vec<(String, &'a str)>,
}

impl<'a> Made<'a> {
    /// Makes a file for a conversation.
    fn add(&mut self, id: &str, text: &'a str) -> io::Result<Entry> {
        let name = name(id);
        let file = loop {
            let file = format!("{name}.{}.json", self.number);
            step()?;
            let mut options = File::options();
            options.write(true).create_new(true);
            // The user's alone, as the files beside the folder are.
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            match options.open(self.folder.join(&file)) {
                Ok(_) => break file,
                // Left by a save that was cut short.
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    let last = files(self.folder)?
                        .keys()
                        .filter_map(|file| number(file))
                        .max();
                    self.number = last.unwrap_or(0).max(self.number) + 1;
                }
                Err(error) => return Err(error),
            }
        };
        self.files.push((file.clone(), text));
        // One of the same name can have been there before a list was put back.
        self.store.forget_additions(self.root, &file);
        Ok(Entry {
            id: id.into(),
            file,
            bytes: text.len() as u64,
            added: 0,
        })
    }

    /// Writes the texts through to the disk, several at once: each waits for the disk, and the first
    /// save of a workspace that held its conversations itself has a thousand.
    fn fill(&self) -> io::Result<()> {
        let next = AtomicUsize::new(0);
        let fill = || -> io::Result<()> {
            while let Some((file, text)) = self.files.get(next.fetch_add(1, Ordering::Relaxed)) {
                let path = self.folder.join(file);
                let mut out = patiently(|| File::options().write(true).open(&path))?;
                out.write_all(text.as_bytes())?;
                out.sync_all()?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let others: Vec<_> = (1..self.files.len().min(8))
                .map(|_| scope.spawn(fill))
                .collect();
            let mut filled = fill();
            for other in others {
                filled = filled.and(other.join().unwrap_or_else(|_| {
                    Err(io::Error::other("A conversation could not be written."))
                }));
            }
            filled
        })
    }
}

impl Drop for Made<'_> {
    fn drop(&mut self) {
        for (file, _) in &self.files {
            if step().is_ok() {
                let _ = std::fs::remove_file(self.folder.join(file));
            }
        }
    }
}

/// The name a conversation's files begin with: its id, or a UUID made from an id that is none.
fn name(id: &str) -> String {
    match uuid::Uuid::parse_str(id) {
        Ok(uuid) if uuid.to_string() == id => id.into(),
        _ => uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, id.as_bytes()).to_string(),
    }
}

/// The number in the name of a conversation's file, and `None` for any other name.
fn number(file: &str) -> Option<u64> {
    let (name, number) = file.strip_suffix(".json")?.split_once('.')?;
    uuid::Uuid::parse_str(name).ok()?;
    (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| number.parse().ok())
        .flatten()
}

/// Whether the file of a conversation is there, as long as it was saved, of those the folder `held`.
fn is_there(folder: &Path, held: &HashMap<String, u64>, chat: &Entry) -> bool {
    // What a folder says of a file's size can be behind the file.
    held.get(&chat.file) == Some(&chat.bytes)
        || std::fs::metadata(folder.join(&chat.file)).is_ok_and(|file| file.len() == chat.bytes)
}

/// The conversations' files in a folder, with their sizes.
fn files(folder: &Path) -> io::Result<HashMap<String, u64>> {
    let mut files = HashMap::new();
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(files),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if let Some(file) = entry.file_name().to_str().filter(|f| number(f).is_some()) {
            files.insert(file.into(), entry.metadata().map_or(0, |file| file.len()));
        }
    }
    Ok(files)
}

/// The conversation's file that a file of this name holds additions to, where it is one of these.
fn added_to_which(name: &OsStr) -> Option<&str> {
    let file = name.to_str()?.strip_suffix('l')?;
    number(file).map(|_| file)
}

/// Keeps the names in a folder through a power cut, where the system takes asking.
fn settle(folder: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = File::open(folder) {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}

/// Puts a written and flushed file in the place of another of the same folder. Commands read the
/// lists while a save replaces them, and a plain Windows replace fails while one has the file
/// open; `std::fs::rename` renames with POSIX semantics, and that reader keeps the file before.
pub fn replace(file: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    replace_by(file, |file| std::fs::rename(file, path))
}
fn replace_by(
    file: tempfile::NamedTempFile,
    rename: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let saved = file.into_temp_path().keep().map_err(|error| error.error)?;
    patiently(|| rename(&saved)).inspect_err(|_| {
        let _ = std::fs::remove_file(&saved);
    })
}

/// Tries for a while what Windows denies for a moment: a file that is being removed or replaced, or
/// that another program, such as a virus scanner, has open.
pub(crate) fn patiently<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    #[cfg(windows)]
    for _ in 0..20 {
        match work() {
            // Access denied, and a sharing violation.
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32)) => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            done => return done,
        }
    }
    work()
}

/// The conversations of a file that a window opened, for it to read a few at a time.
pub enum Reading {
    /// The files that hold them, by id.
    Files(HashMap<String, Entry>),
    /// The texts of a file that held them itself.
    Texts(Chats),
}

impl Reading {
    pub fn files(chats: Vec<Entry>) -> Self {
        Self::Files(chats.into_iter().map(|c| (c.id.clone(), c)).collect())
    }

    /// These conversations alone, for whoever reads them on once saves go on.
    pub fn of(&self, ids: &[String]) -> Self {
        match self {
            Self::Files(files) => {
                let chats = ids.iter().filter_map(|id| files.get(id));
                Self::files(chats.cloned().collect())
            }
            Self::Texts(texts) => {
                let texts = ids.iter().filter_map(|id| texts.get_key_value(id));
                Self::Texts(texts.map(|(id, text)| (id.clone(), text.clone())).collect())
            }
        }
    }

    /// The file that holds a conversation, where one does.
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        match self {
            Self::Files(files) => files.get(id),
            Self::Texts(_) => None,
        }
    }

    /// The JSON list of the conversations named, each as `with` makes it of its text.
    pub fn list(
        &self,
        store: &Store,
        root: &Path,
        ids: &[String],
        with: impl Fn(String) -> String + Sync,
    ) -> Result<Vec<u8>, String> {
        // Several at once: a window that reads its conversations light has each of them read
        // whole and its work taken out (light.rs), which for a large workspace is seconds of work.
        let texts = crate::light::each(ids, |id| self.text(store, root, id).map(&with));
        let texts = texts.into_iter().collect::<Result<Vec<_>, _>>()?;
        Ok(parts::joined(texts.iter().map(String::as_str)))
    }

    /// The text of one of the conversations.
    pub fn text(&self, store: &Store, root: &Path, id: &str) -> Result<String, String> {
        match self {
            Self::Texts(chats) => Ok(chats.get(id).ok_or(parts::MOVED)?.get().to_owned()),
            Self::Files(files) => {
                let chat = files.get(id).ok_or(parts::MOVED)?;
                store.text(root, chat).map_err(|error| match error.kind() {
                    // A save gave it another file meanwhile.
                    ErrorKind::NotFound => parts::MOVED.into(),
                    _ => "Cannot read a saved chat.".into(),
                })
            }
        }
    }

    /// The names of the files it reads.
    pub fn names(&self) -> HashSet<String> {
        match self {
            Self::Texts(_) => HashSet::new(),
            Self::Files(files) => files.values().map(|chat| chat.file.clone()).collect(),
        }
    }
}

/// Where a test cuts a save short, as a crash would: after that many of its steps, none works.
#[cfg(not(test))]
fn step() -> io::Result<()> {
    Ok(())
}
#[cfg(test)]
fn step() -> io::Result<()> {
    tests::STEPS.with(|steps| match steps.get() {
        0 => Err(io::Error::other("cut short")),
        left => {
            steps.set(left - 1);
            Ok(())
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;
    use std::sync::atomic::AtomicBool;

    thread_local! {
        pub static STEPS: Cell<usize> = const { Cell::new(usize::MAX) };
    }
    const A: &str = "a0000000-0000-4000-8000-000000000000";
    const B: &str = "b0000000-0000-4000-8000-000000000000";
    const C: &str = "c0000000-0000-4000-8000-000000000000";
    const D: &str = "d0000000-0000-4000-8000-000000000000";

    fn rest(value: &str) -> Map<String, Value> {
        json!({"version": 3, "preferences": {"x": value}})
            .as_object()
            .unwrap()
            .clone()
    }
    fn chat(id: &str, title: &str) -> Box<RawValue> {
        serde_json::value::to_raw_value(&json!({"id": id, "title": title})).unwrap()
    }
    /// Saves the conversations named, each with the title given or as it is saved.
    fn save(root: &Path, value: &str, chats: &[(&str, Option<&str>)]) -> Result<(), Unsaved> {
        let texts: Vec<_> = chats
            .iter()
            .map(|(id, title)| title.map(|title| chat(id, title)))
            .collect();
        let chats: Vec<_> = chats
            .iter()
            .zip(&texts)
            .map(|((id, _), text)| (*id, text.as_deref()))
            .collect();
        WORKSPACE.save(root, &rest(value), &chats, &Chats::new(), &HashSet::new())
    }
    fn listed(root: &Path) -> Listed {
        match WORKSPACE.read(root).unwrap() {
            Found::Listed(listed) => listed,
            found => panic!("{found:?}"),
        }
    }
    /// What is saved: the preference, and each conversation's id and title in their order.
    fn saved(root: &Path) -> (String, Vec<(String, String)>) {
        let listed = listed(root);
        let chats = listed.chats.iter().map(|entry| {
            let text: Value = serde_json::from_str(&WORKSPACE.text(root, entry).unwrap()).unwrap();
            assert_eq!(text["id"], entry.id);
            (entry.id.clone(), text["title"].as_str().unwrap().into())
        });
        let value = listed.rest["preferences"]["x"].as_str().unwrap().into();
        (value, chats.collect())
    }
    fn is(value: &str, chats: &[(&str, &str)]) -> (String, Vec<(String, String)>) {
        let chats = chats
            .iter()
            .map(|(id, title)| (id.to_string(), title.to_string()));
        (value.into(), chats.collect())
    }
    #[test]
    fn two_saves_within_a_tick_of_the_clock_are_told_apart() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        assert_eq!(WORKSPACE.stamp(root), None);
        save(root, "one", &[(A, Some("First"))]).unwrap();
        let first = WORKSPACE.stamp(root).unwrap();
        save(root, "two", &[(A, Some("Other"))]).unwrap();
        let list = File::options()
            .write(true)
            .open(root.join("workspace.json"));
        list.unwrap().set_modified(first.written).unwrap();
        let second = WORKSPACE.stamp(root).unwrap();
        assert_eq!((second.bytes, second.written), (first.bytes, first.written));
        assert_ne!(second, first);
        // Whoever read another folder's list goes on by that.
        let other = tempfile::tempdir().unwrap();
        save(other.path(), "one", &[(A, Some("First"))]).unwrap();
        assert_eq!(WORKSPACE.stamp(root), Some(second));
    }

    #[test]
    fn nobody_looks_for_a_list_while_it_gives_way_to_the_next() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        save(root, "one", &[(A, Some("First"))]).unwrap();
        let (list, aside) = (root.join(WORKSPACE.list), root.join("aside"));
        let saves = Store::saves(&list);
        std::thread::scope(|threads| {
            let between = saves.lists.write().unwrap();
            std::fs::rename(&list, &aside).unwrap();
            let reads = threads.spawn(|| WORKSPACE.read(root));
            let stamps = threads.spawn(|| WORKSPACE.stamp(root));
            std::thread::sleep(std::time::Duration::from_millis(100));
            std::fs::rename(&aside, &list).unwrap();
            drop(between);
            assert!(matches!(reads.join().unwrap(), Ok(Found::Listed(_))));
            assert!(stamps.join().unwrap().is_some());
        });
    }

    /// The names of the files in the folder, in order.
    fn names(root: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(root.join(WORKSPACE.folder))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    const RUN: &str = "d0000000-0000-4000-8000-0000000000d1";

    /// A conversation in which a reply runs that said this.
    fn replying(id: &str, said: &str) -> Box<RawValue> {
        let reply = json!({
            "id": "m", "role": "assistant", "runId": RUN, "status": "running",
            "blocks": [{"type": "markdown", "text": said}],
        });
        let chat = json!({"id": id, "title": "A", "messages": [reply]});
        serde_json::value::to_raw_value(&chat).unwrap()
    }
    /// Saves these conversations, each with the text given or as it is saved.
    fn keep(root: &Path, chats: &[(&str, Option<&RawValue>)]) -> Result<(), Unsaved> {
        WORKSPACE.save(root, &rest(""), chats, &Chats::new(), &HashSet::new())
    }
    fn entry(root: &Path, id: &str) -> Entry {
        let mut chats = listed(root).chats.into_iter();
        chats.find(|chat| chat.id == id).unwrap()
    }
    /// The reply goes on and says this now.
    fn says(root: &Path, id: &str, said: &str) -> io::Result<Added> {
        WORKSPACE.add_to(root, &entry(root, id), RUN, |message| {
            let mut now = message.clone();
            now["blocks"][0]["text"] = said.into();
            Some(chat_additions::differ(message, &now))
        })
    }
    fn said_in(text: &str) -> String {
        let chat: Value = serde_json::from_str(text).unwrap();
        let said = &chat["messages"][0]["blocks"][0]["text"];
        said.as_str().unwrap().into()
    }
    fn said(root: &Path, id: &str) -> String {
        said_in(&WORKSPACE.text(root, &entry(root, id)).unwrap())
    }
    /// The names of the files of additions, in order.
    fn additions(root: &Path) -> Vec<String> {
        let folder = std::fs::read_dir(root.join(WORKSPACE.additions.unwrap()));
        let files = folder.into_iter().flatten().flatten();
        let mut names: Vec<_> = files
            .map(|file| file.file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn what_a_reply_says_is_added_without_another_file_of_its_conversation_or_another_list() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(
            root,
            &[(A, Some(&replying(A, ""))), (B, Some(&chat(B, "b")))],
        )
        .unwrap();
        let list = std::fs::read(root.join(WORKSPACE.list)).unwrap();
        let (files, stamp) = (names(root), WORKSPACE.stamp(root));
        let first = entry(root, A);
        assert_eq!(first.length(), Some(first.size()));
        let (mut saves, mut seen) = (vec![first.clone()], WORKSPACE.stamp_of_all(root));
        for now in ["One", "One and two", "Another", ""] {
            let Added::To(entry) = says(root, A, now).unwrap() else {
                panic!("it says something else");
            };
            assert_eq!(entry, self::entry(root, A));
            assert_eq!(said(root, A), now);
            assert_eq!(entry.length(), None);
            assert!(entry.size() > first.size());
            // Nobody takes it for a save before.
            let names: HashSet<_> = saves.iter().map(Entry::name).collect();
            assert!(!names.contains(&entry.name()));
            assert!(saves.iter().all(|before| before.mark() != entry.mark()));
            let now = WORKSPACE.stamp_of_all(root);
            assert_ne!(now, seen);
            (seen, _) = (now, saves.push(entry));
        }
        assert_eq!(std::fs::read(root.join(WORKSPACE.list)).unwrap(), list);
        assert_eq!((names(root), WORKSPACE.stamp(root)), (files, stamp));
        assert_eq!(additions(root), [format!("{A}.1.jsonl")]);
        // Each save can be read as it was, as by a sync that began with it.
        for (save, was) in saves.iter().zip(["", "One", "One and two", "Another", ""]) {
            assert_eq!(said_in(&WORKSPACE.text(root, save).unwrap()), was);
        }
        // What is saved already is written no more, and there is nobody else to add to.
        assert_eq!(says(root, A, "").unwrap(), Added::Nothing);
        assert_eq!(WORKSPACE.stamp_of_all(root), seen);
        let nobody = |_: &Map<String, Value>| -> Option<Vec<Change>> { panic!("no such reply") };
        let added = WORKSPACE.add_to(root, &entry(root, B), RUN, nobody);
        assert_eq!(added.unwrap(), Added::NoReply);
        let added = WORKSPACE.add_to(root, &entry(root, A), "another", nobody);
        assert_eq!(added.unwrap(), Added::NoReply);
        let added = WORKSPACE.add_to(root, &entry(root, A), RUN, |_| None);
        assert_eq!(added.unwrap(), Added::Not);
        // All who read conversations read it so.
        assert_eq!(said_in(&WORKSPACE.find(root, A).unwrap().unwrap()), "");
        says(root, A, "Found").unwrap();
        assert_eq!(said_in(&WORKSPACE.find(root, A).unwrap().unwrap()), "Found");
        let mut all = Vec::new();
        WORKSPACE
            .each(root, |text| all.push(text.to_owned()))
            .unwrap();
        assert_eq!(said_in(&all[0]), "Found");
    }

    /// A start dates what cut the app off by the last save of a conversation (cut_off.rs).
    #[test]
    fn what_was_added_last_was_saved_last() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert_eq!(WORKSPACE.last_saved(root), None);
        keep(root, &[(A, Some(&replying(A, "")))]).unwrap();
        let dates = |path: PathBuf, minutes: u64| {
            let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(minutes * 60);
            let file = File::options().write(true).open(path).unwrap();
            file.set_modified(at).unwrap();
        };
        dates(WORKSPACE.path(root, &entry(root, A)), 5);
        assert_eq!(WORKSPACE.last_saved(root), Some(300_000));
        says(root, A, "One").unwrap();
        let added = root.join(WORKSPACE.additions.unwrap());
        dates(added.join(format!("{A}.1.jsonl")), 7);
        assert_eq!(WORKSPACE.last_saved(root), Some(420_000));
    }

    #[test]
    fn what_was_added_goes_as_its_conversation_is_written_whole_or_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(
            root,
            &[(A, Some(&replying(A, ""))), (B, Some(&replying(B, "")))],
        )
        .unwrap();
        says(root, A, "One").unwrap();
        says(root, B, "Two").unwrap();
        // A save of another conversation leaves it.
        keep(root, &[(A, None), (B, None), (C, Some(&chat(C, "c")))]).unwrap();
        assert_eq!([said(root, A), said(root, B)], ["One", "Two"]);
        assert_eq!(
            additions(root),
            [format!("{A}.1.jsonl"), format!("{B}.1.jsonl")]
        );
        // One that gives it writes it whole, also as it is saved.
        let text = RawValue::from_string(WORKSPACE.find(root, A).unwrap().unwrap()).unwrap();
        keep(root, &[(A, Some(&text)), (B, None)]).unwrap();
        assert_eq!([said(root, A), said(root, B)], ["One", "Two"]);
        assert_eq!(entry(root, A).file(), format!("{A}.3.json"));
        assert_eq!(additions(root), [format!("{B}.1.jsonl")]);
        // The reply goes on from there.
        says(root, A, "One and more").unwrap();
        assert_eq!(said(root, A), "One and more");
        keep(root, &[(A, None)]).unwrap();
        assert_eq!(additions(root), [format!("{A}.3.jsonl")]);
        keep(root, &[]).unwrap();
        assert!(additions(root).is_empty() && names(root).is_empty());
    }

    #[test]
    fn a_save_cut_short_anywhere_keeps_what_was_added() {
        for crashed in [true, false] {
            for steps in 0.. {
                let folder = tempfile::tempdir().unwrap();
                let root = folder.path();
                keep(
                    root,
                    &[(A, Some(&replying(A, ""))), (B, Some(&replying(B, "")))],
                )
                .unwrap();
                says(root, A, "One").unwrap();
                says(root, B, "Two").unwrap();
                STEPS.set(steps);
                let result = keep(root, &[(A, Some(&replying(A, "Whole"))), (B, None)]);
                let left = STEPS.replace(usize::MAX);
                let now = if result.is_ok() { "Whole" } else { "One" };
                assert_eq!(
                    [said(root, A), said(root, B)],
                    [now, "Two"],
                    "{steps} steps"
                );
                if crashed {
                    WORKSPACE.open(root).unwrap();
                    let files = listed(root).chats.into_iter();
                    let own: HashSet<_> = files.map(|chat| format!("{}l", chat.file)).collect();
                    assert!(additions(root).iter().all(|file| own.contains(file)));
                    assert_eq!([said(root, A), said(root, B)], [now, "Two"]);
                }
                // The reply goes on over what that left.
                says(root, A, "On").unwrap();
                assert_eq!([said(root, A), said(root, B)], ["On", "Two"]);
                if left > 0 {
                    break;
                }
            }
        }
    }

    /// The conversation is written whole then: what stood behind such a line nobody would read, and in its
    /// place it could be called what a save before was.
    #[test]
    fn nothing_is_added_behind_what_cannot_be_read() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(root, &[(A, Some(&replying(A, "")))]).unwrap();
        says(root, A, "One").unwrap();
        let place = root.join(WORKSPACE.additions.unwrap());
        let path = place.join(format!("{A}.1.jsonl"));
        let first = std::fs::read(&path).unwrap();
        says(root, A, "Two").unwrap();
        let both = std::fs::read(&path).unwrap();
        // A crash cut the last line short, or left nothing in its place.
        let mut left: Vec<Vec<u8>> = (first.len() + 1..both.len())
            .map(|cut| both[..cut].into())
            .collect();
        left.push([&first[..], &[0; 30]].concat());
        // A line that was saved is damaged: broken, and read and of no use.
        let broken = String::from_utf8(both.clone())
            .unwrap()
            .replacen("{", "[", 1);
        let other = String::from_utf8(both.clone())
            .unwrap()
            .replacen("blocks", "blanks", 1);
        for (lines, known) in left
            .iter()
            .map(|lines| (lines.clone(), "One"))
            .chain([(broken.into_bytes(), ""), (other.into_bytes(), "")])
        {
            std::fs::write(&path, &lines).unwrap();
            assert_eq!(said(root, A), known);
            assert_eq!(says(root, A, "Three").unwrap(), Added::Not);
            assert_eq!(std::fs::read(&path).unwrap(), lines);
        }
        // What was saved once and cannot be read any more stays, for whoever looks into it.
        std::fs::write(&path, [&b"[broken]\n"[..], &both].concat()).unwrap();
        keep(root, &[(A, Some(&replying(A, "Whole")))]).unwrap();
        assert_eq!(additions(root), [format!("{A}.1.jsonl.damaged")]);
        says(root, A, "On").unwrap();
        assert_eq!(said(root, A), "On");
        WORKSPACE.open(root).unwrap();
        assert_eq!(
            additions(root),
            [format!("{A}.1.jsonl.damaged"), format!("{A}.2.jsonl")]
        );
    }

    /// As where a folder was put back from before: the file is called the same and as long.
    #[test]
    fn what_was_added_to_a_file_is_for_no_other_in_its_place() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let text = |letter: &str| replying(A, &letter.repeat(42));
        keep(root, &[(A, Some(&text("a")))]).unwrap();
        says(root, A, &format!("{} and more", "a".repeat(42))).unwrap();
        let path = root.join(WORKSPACE.folder).join(format!("{A}.1.json"));
        std::fs::write(&path, text("b").get()).unwrap();
        assert_eq!(said(root, A), "b".repeat(42));
        assert_eq!(says(root, A, "On").unwrap(), Added::Not);
    }

    #[test]
    fn a_conversation_is_written_whole_before_too_much_was_added_to_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(root, &[(A, Some(&replying(A, "")))]).unwrap();
        let long = |letter: &str| letter.repeat(300_000);
        for letter in ["a", "b", "c"] {
            assert!(matches!(
                says(root, A, &long(letter)).unwrap(),
                Added::To(_)
            ));
        }
        let before = entry(root, A);
        assert_eq!(says(root, A, &long("d")).unwrap(), Added::Not);
        assert_eq!((entry(root, A), said(root, A)), (before, long("c")));
        // A large one takes a quarter of what it has.
        keep(root, &[(A, Some(&replying(A, &"x".repeat(8_000_000))))]).unwrap();
        for letter in ["a", "b", "c", "d", "e", "f"] {
            assert!(matches!(
                says(root, A, &long(letter)).unwrap(),
                Added::To(_)
            ));
        }
        assert_eq!(says(root, A, &long("g")).unwrap(), Added::Not);
    }

    #[test]
    fn opening_removes_additions_to_files_nothing_names() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(
            root,
            &[(A, Some(&replying(A, ""))), (B, Some(&replying(B, "")))],
        )
        .unwrap();
        says(root, A, "One").unwrap();
        let path = |name: &str| root.join(WORKSPACE.additions.unwrap()).join(name);
        // Those of a version that did not know of them, and some that are none of its business.
        for name in [format!("{B}.7.jsonl"), format!("{C}.1.jsonl")] {
            std::fs::write(path(&name), "{}").unwrap();
        }
        std::fs::write(path("notes.txt"), "").unwrap();
        WORKSPACE.open(root).unwrap();
        assert_eq!(
            additions(root),
            [format!("{A}.1.jsonl"), "notes.txt".into()]
        );
        assert_eq!([said(root, A), said(root, B)], ["One", ""]);
        // A file made anew begins with none, whatever had its name before.
        std::fs::write(path(&format!("{B}.2.jsonl")), "{}").unwrap();
        keep(root, &[(A, None), (B, Some(&replying(B, "New")))]).unwrap();
        assert_eq!(
            additions(root),
            [format!("{A}.1.jsonl"), "notes.txt".into()]
        );
    }

    #[test]
    fn a_conversation_that_was_gone_comes_back_with_what_was_added_to_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(
            root,
            &[(A, Some(&replying(A, ""))), (B, Some(&chat(B, "b")))],
        )
        .unwrap();
        says(root, A, "One").unwrap();
        // A virus scanner takes its file, and a save leaves it out.
        let path = root.join(WORKSPACE.folder).join(format!("{A}.1.json"));
        let text = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        keep(root, &[(B, None)]).unwrap();
        keep(root, &[(B, Some(&chat(B, "b3")))]).unwrap();
        WORKSPACE.open(root).unwrap();
        std::fs::write(&path, text).unwrap();
        let (Found::Listed(opened), _) = WORKSPACE.open(root).unwrap() else {
            panic!("the workspace is a list");
        };
        let back = opened.chats.iter().find(|chat| chat.id == A).unwrap();
        assert_eq!(said_in(&WORKSPACE.text(root, back).unwrap()), "One");
    }

    #[test]
    fn the_newest_file_of_a_conversation_counts_with_what_was_added_to_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        keep(root, &[(A, Some(&replying(A, "Old")))]).unwrap();
        let list = std::fs::read(root.join(WORKSPACE.list)).unwrap();
        keep(root, &[(A, Some(&replying(A, "Newer")))]).unwrap();
        says(root, A, "Newest").unwrap();
        // The list as it was, put back by hand.
        std::fs::write(root.join(WORKSPACE.list), list).unwrap();
        let (_, lost) = WORKSPACE.open(root).unwrap();
        assert_eq!(lost, HashSet::from([A.to_string()]));
        let (save, newest) = WORKSPACE.newest(root, A).unwrap();
        assert_eq!(said_in(newest.get()), "Newest");
        let path = root
            .join(WORKSPACE.additions.unwrap())
            .join(format!("{A}.2.jsonl"));
        assert_eq!(save, (2, std::fs::metadata(&path).unwrap().len()));
        // Without what was added it is an older one, and where that cannot be read it is none.
        let lines = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let is_older = || {
            let (older, newest) = WORKSPACE.newest(root, A).unwrap();
            assert_eq!((older, &*said_in(newest.get())), ((2, 0), "Newer"));
            assert!(older < save);
        };
        is_older();
        // So it is where what was added is none of it.
        let other = String::from_utf8(lines.clone()).unwrap();
        std::fs::write(&path, other.replace("blocks", "absent")).unwrap();
        is_older();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::write(&path, lines).unwrap();
            let _held = File::options()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap();
            assert!(WORKSPACE.newest(root, A).is_none());
        }
        #[cfg(not(windows))]
        drop(lines);
    }

    /// Windows removes no file that a program holds without letting others do so. What was added to it stays
    /// with it, and both go with the next start.
    #[cfg(windows)]
    #[test]
    fn a_file_that_a_program_holds_keeps_what_was_added_to_it() {
        use std::os::windows::fs::OpenOptionsExt;
        for lost in [false, true] {
            let folder = tempfile::tempdir().unwrap();
            let root = folder.path();
            keep(root, &[(A, Some(&replying(A, "")))]).unwrap();
            says(root, A, "One").unwrap();
            let file = |number: u64| {
                root.join(WORKSPACE.folder)
                    .join(format!("{A}.{number}.json"))
            };
            let (reads, writes) = (1, 2);
            let mut held = File::options();
            let held = held.read(true).share_mode(reads | writes).open(file(1));
            keep(root, &[(A, Some(&replying(A, "Two")))]).unwrap();
            assert_eq!(names(root), [format!("{A}.1.json"), format!("{A}.2.json")]);
            WORKSPACE.open(root).unwrap();
            drop(held.unwrap());
            if lost {
                std::fs::remove_file(file(2)).unwrap();
            }
            WORKSPACE.open(root).unwrap();
            let newest = WORKSPACE.newest(root, A);
            assert_eq!(
                newest.map(|(_, text)| said_in(text.get())).as_deref(),
                Some(if lost { "One" } else { "Two" })
            );
            assert_eq!(WORKSPACE.has_additions(root), lost);
        }
    }

    #[test]
    fn writes_the_conversations_that_changed_and_no_others() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert!(matches!(WORKSPACE.read(root).unwrap(), Found::Nothing));
        save(root, "1", &[(A, Some("a")), (B, Some("b")), (C, Some("c"))]).unwrap();
        assert_eq!(saved(root), is("1", &[(A, "a"), (B, "b"), (C, "c")]));
        assert_eq!(
            names(root),
            [
                format!("{A}.1.json"),
                format!("{B}.1.json"),
                format!("{C}.1.json")
            ]
        );
        // One changed: it alone gets a new file, and its old one goes.
        save(root, "2", &[(A, None), (B, Some("b2")), (C, None)]).unwrap();
        assert_eq!(saved(root), is("2", &[(A, "a"), (B, "b2"), (C, "c")]));
        assert_eq!(
            names(root),
            [
                format!("{A}.1.json"),
                format!("{B}.2.json"),
                format!("{C}.1.json")
            ]
        );
        // One added, one removed, the order another.
        save(root, "3", &[(D, Some("d")), (C, None), (B, None)]).unwrap();
        assert_eq!(saved(root), is("3", &[(D, "d"), (C, "c"), (B, "b2")]));
        assert_eq!(
            names(root),
            [
                format!("{B}.2.json"),
                format!("{C}.1.json"),
                format!("{D}.3.json")
            ]
        );
        // Everything given again, as a save that names nothing does: nothing is written again.
        save(
            root,
            "4",
            &[(D, Some("d")), (C, Some("c")), (B, Some("b3"))],
        )
        .unwrap();
        assert_eq!(saved(root), is("4", &[(D, "d"), (C, "c"), (B, "b3")]));
        assert_eq!(
            names(root),
            [
                format!("{B}.4.json"),
                format!("{C}.1.json"),
                format!("{D}.3.json")
            ]
        );
        // As long as before, but not the same.
        save(root, "5", &[(D, Some("D")), (C, None), (B, None)]).unwrap();
        assert_eq!(saved(root), is("5", &[(D, "D"), (C, "c"), (B, "b3")]));
        // No conversation at all.
        save(root, "6", &[]).unwrap();
        assert_eq!(saved(root), is("6", &[]));
        assert!(names(root).is_empty());
    }

    #[test]
    fn keeps_each_conversation_as_the_text_it_came_as() {
        let folder = tempfile::tempdir().unwrap();
        // Text a parser and a writer could change: key order, escapes, a long number, white space.
        let odd = r#"{"title":"\u00e9\/ 😀", "id":"x","n":1.0000000000000000000001 }"#;
        let text = RawValue::from_string(odd.into()).unwrap();
        let none = HashSet::new();
        let save = |chats: &[(&str, Option<&RawValue>)]| {
            WORKSPACE
                .save(folder.path(), &rest(""), chats, &Chats::new(), &none)
                .unwrap()
        };
        save(&[(A, Some(&text))]);
        save(&[(B, Some(&chat(B, "b"))), (A, None)]);
        let listed = listed(folder.path());
        assert_eq!(
            WORKSPACE.text(folder.path(), &listed.chats[1]).unwrap(),
            odd
        );
        assert_eq!(listed.chats[1].bytes, odd.len() as u64);
        assert_eq!(WORKSPACE.find(folder.path(), A).unwrap().unwrap(), odd);
        assert!(WORKSPACE.find(folder.path(), C).unwrap().is_none());
        // Handed over as it is.
        let reading = Reading::files(listed.chats);
        let list = |ids: &[&str]| {
            let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
            reading
                .list(&WORKSPACE, folder.path(), &ids, |text| text)
                .map(|bytes| String::from_utf8(bytes).unwrap())
        };
        assert_eq!(list(&[A]).unwrap(), format!("[{odd}]"));
        assert_eq!(list(&[A, B]).unwrap(), format!("[{odd},{}]", chat(B, "b")));
        assert_eq!(list(&[]).unwrap(), "[]");
        assert_eq!(list(&[C]).unwrap_err(), parts::MOVED);
        // A save since gave it another file.
        save(&[(A, Some(&chat(A, "a")))]);
        assert_eq!(list(&[A]).unwrap_err(), parts::MOVED);
    }

    #[test]
    fn saves_nothing_that_names_a_conversation_it_neither_gets_nor_has() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert!(matches!(
            save(root, "1", &[(A, Some("a")), (B, None)]),
            Err(Unsaved::Unknown)
        ));
        assert!(matches!(WORKSPACE.read(root).unwrap(), Found::Nothing));
        save(root, "1", &[(A, Some("a"))]).unwrap();
        assert!(matches!(
            save(root, "2", &[(A, Some("a2")), (B, None)]),
            Err(Unsaved::Unknown)
        ));
        assert_eq!(saved(root), is("1", &[(A, "a")]));
        assert_eq!(names(root), [format!("{A}.1.json")]);
    }

    #[test]
    fn a_save_cut_short_anywhere_changes_nothing() {
        let before = is("1", &[(A, "a"), (B, "b"), (C, "c")]);
        let after = is("2", &[(D, "d"), (B, "b2"), (A, "a")]);
        let mut cut = 0;
        for crashed in [true, false] {
            for steps in 0.. {
                let folder = tempfile::tempdir().unwrap();
                let root = folder.path();
                save(root, "1", &[(A, Some("a")), (B, Some("b")), (C, Some("c"))]).unwrap();
                STEPS.set(steps);
                let result = save(root, "2", &[(D, Some("d")), (B, Some("b2")), (A, None)]);
                let left = STEPS.replace(usize::MAX);
                // Whatever it did, what is saved is all of one save or all of the other.
                let now = if result.is_ok() { &after } else { &before };
                assert_eq!(&saved(root), now, "after {steps} steps");
                if crashed {
                    // The next start of the app finds it so, and nothing of the save that failed.
                    let (_, lost) = WORKSPACE.open(root).unwrap();
                    assert!(lost.is_empty());
                    let mut files: Vec<_> = listed(root)
                        .chats
                        .into_iter()
                        .map(|chat| chat.file)
                        .collect();
                    files.sort();
                    assert_eq!(names(root), files);
                }
                // A save after it works, over what the one before left.
                save(root, "3", &[(B, Some("b3")), (D, Some("d3")), (A, None)]).unwrap();
                assert_eq!(saved(root), is("3", &[(B, "b3"), (D, "d3"), (A, "a")]));
                if left > 0 {
                    break;
                }
                cut += 1;
            }
        }
        // Two files to make and to fill, the list's three steps and two files to remove: cut short
        // before each of the eight, and after the last.
        assert_eq!(cut, 2 * 9);
    }

    #[test]
    fn opening_finds_lost_conversations_and_removes_files_nothing_names() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(
            root,
            "1",
            &[
                (A, Some("a")),
                (B, Some("b")),
                (C, Some("c")),
                (D, Some("d")),
            ],
        )
        .unwrap();
        let file = |name: &str| root.join(WORKSPACE.folder).join(name);
        std::fs::remove_file(file(&format!("{A}.1.json"))).unwrap();
        std::fs::write(file(&format!("{B}.1.json")), "{").unwrap();
        // Two a save was cut short writing, and three that are none of its business.
        std::fs::write(file(&format!("{C}.7.json")), "{").unwrap();
        std::fs::write(file(&format!("{}.7.json", uuid::Uuid::new_v4())), "{}").unwrap();
        for other in ["notes.json", "a.1.json", "desktop.ini"] {
            std::fs::write(file(other), "").unwrap();
        }
        let (found, lost) = WORKSPACE.open(root).unwrap();
        assert!(matches!(found, Found::Listed(listed) if listed.chats.len() == 4));
        assert_eq!(lost, HashSet::from([A.to_string(), B.to_string()]));
        assert_eq!(
            names(root),
            [
                "a.1.json".to_string(),
                format!("{B}.1.json.damaged"),
                format!("{C}.1.json"),
                format!("{D}.1.json"),
                "desktop.ini".into(),
                "notes.json".into()
            ]
        );
        // What was left of it stays there.
        assert_eq!(WORKSPACE.open(root).unwrap().1, lost);
        assert_eq!(
            std::fs::read(file(&format!("{B}.1.json.damaged"))).unwrap(),
            b"{"
        );
        // A conversation given again, or left out, is lost no more.
        save(root, "2", &[(A, Some("a")), (C, None), (D, None)]).unwrap();
        assert!(WORKSPACE.open(root).unwrap().1.is_empty());
        assert_eq!(saved(root), is("2", &[(A, "a"), (C, "c"), (D, "d")]));
    }

    #[test]
    fn a_conversation_left_out_because_its_file_was_gone_is_there_again_with_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, "1", &[(A, Some("a")), (B, Some("b")), (C, Some("c"))]).unwrap();
        let opened = || match WORKSPACE.open(root).unwrap() {
            (Found::Listed(listed), lost) if lost.is_empty() => listed
                .chats
                .into_iter()
                .map(|chat| chat.id)
                .collect::<Vec<_>>(),
            opened => panic!("{opened:?}"),
        };
        let path = |id: &str| root.join(WORKSPACE.folder).join(format!("{id}.1.json"));
        let (a, c) = (
            std::fs::read(path(A)).unwrap(),
            std::fs::read(path(C)).unwrap(),
        );
        // A virus scanner takes one, and the user deletes another.
        std::fs::remove_file(path(A)).unwrap();
        save(root, "2", &[(B, None)]).unwrap();
        save(root, "3", &[(B, Some("b3"))]).unwrap();
        assert_eq!(opened(), [B]);
        // Both come back. The one that was deleted goes again.
        std::fs::write(path(A), &a).unwrap();
        std::fs::write(path(C), &c).unwrap();
        assert_eq!(opened(), [B, A]);
        assert!(!path(C).exists());
        assert_eq!(opened(), [B, A]);
        save(root, "4", &[(A, None), (B, None)]).unwrap();
        assert_eq!(saved(root), is("4", &[(A, "a"), (B, "b3")]));
        assert!(listed(root).missing.is_empty());
        // Once the conversation came from elsewhere, its file is of no use.
        std::fs::remove_file(path(A)).unwrap();
        save(root, "5", &[(B, None)]).unwrap();
        assert_eq!(listed(root).missing.len(), 1);
        save(root, "6", &[(B, None), (A, Some("a6"))]).unwrap();
        assert!(listed(root).missing.is_empty());
        std::fs::write(path(A), &a).unwrap();
        assert_eq!(opened(), [B, A]);
        assert_eq!(saved(root), is("6", &[(B, "b3"), (A, "a6")]));
        assert!(!path(A).exists());
        // Nothing comes back into the checkpoint.
        let (first, second) = (chat(A, "a"), chat(B, "b"));
        let none = HashSet::new();
        let write = |chats: &[(&str, Option<&RawValue>)]| {
            CHECKPOINT
                .save(root, &rest(""), chats, &Chats::new(), &none)
                .unwrap()
        };
        write(&[(A, Some(&first)), (B, Some(&second))]);
        let path = root.join(CHECKPOINT.folder).join(format!("{A}.1.json"));
        std::fs::remove_file(&path).unwrap();
        write(&[(B, None)]);
        std::fs::write(&path, first.get()).unwrap();
        let (found, lost) = CHECKPOINT.open(root).unwrap();
        assert!(matches!(found, Found::Listed(listed) if listed.chats.len() == 1));
        assert!(lost.is_empty() && !path.exists());
    }

    #[test]
    fn finds_the_newest_text_of_a_conversation_whose_file_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, "1", &[(A, Some("a")), (B, Some("b"))]).unwrap();
        let list = std::fs::read(root.join(WORKSPACE.list)).unwrap();
        for n in 2..12 {
            let title = format!("a{n}");
            save(root, "2", &[(A, Some(&title)), (B, None)]).unwrap();
        }
        // The list as it first was, put back by hand.
        std::fs::write(root.join(WORKSPACE.list), list).unwrap();
        // And part of one that a save was cut short writing.
        let part = root.join(WORKSPACE.folder).join(format!("{A}.99.json"));
        std::fs::write(part, "{").unwrap();
        let (_, lost) = WORKSPACE.open(root).unwrap();
        assert_eq!(lost, HashSet::from([A.to_string()]));
        let (save, newest) = WORKSPACE.newest(root, A).unwrap();
        assert_eq!((save, newest.get()), ((11, 0), chat(A, "a11").get()));
        assert!(WORKSPACE.newest(root, C).is_none());
    }

    #[test]
    fn a_list_that_cannot_be_read_is_replaced_by_a_save_that_gives_everything() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, "1", &[(A, Some("a"))]).unwrap();
        save(root, "2", &[(A, Some("a2")), (B, Some("b"))]).unwrap();
        let list = root.join(WORKSPACE.list);
        let text = std::fs::read_to_string(&list).unwrap();
        for broken in [
            text[..text.len() - 3].to_string(),
            text.replace(&format!("{A}.2.json"), "../drafts.json"),
            text.replace(&format!("{A}.2.json"), "a/b.2.json"),
            text.replace("\"saves\":2", "\"saves\":\"two\""),
        ] {
            assert_ne!(broken, text);
            std::fs::write(&list, &broken).unwrap();
            assert_eq!(
                WORKSPACE.read(root).unwrap_err().kind(),
                ErrorKind::InvalidData
            );
            assert_eq!(
                WORKSPACE.open(root).unwrap_err().kind(),
                ErrorKind::InvalidData
            );
            assert!(matches!(
                save(root, "3", &[(A, None)]),
                Err(Unsaved::Unknown)
            ));
            // Nothing went with it.
            assert!(names(root).contains(&format!("{B}.2.json")));
        }
        save(root, "3", &[(A, Some("a3")), (B, Some("b3"))]).unwrap();
        assert_eq!(saved(root), is("3", &[(A, "a3"), (B, "b3")]));
        assert!(WORKSPACE.open(root).unwrap().1.is_empty());
        assert_eq!(names(root).len(), 2);
    }

    #[test]
    fn names_files_after_ids_of_any_kind() {
        for (id, own) in [
            (A, true),
            ("A0000000-0000-4000-8000-000000000000", false),
            ("{a0000000-0000-4000-8000-000000000000}", false),
            ("a0000000000040008000000000000000", false),
            ("../../workspace", false),
            ("chat", false),
            ("", false),
        ] {
            let file = format!("{}.12.json", name(id));
            assert_eq!(number(&file), Some(12), "{id}");
            assert_eq!(name(id) == id, own, "{id}");
        }
        for file in [
            "workspace.json",
            "chat.1.json",
            &format!("{A}.json"),
            &format!("{A}..json"),
            &format!("{A}.+1.json"),
            &format!("{A}.1.json.damaged"),
            &format!("{A}.99999999999999999999.json"),
            &format!("../{A}.1.json"),
        ] {
            assert_eq!(number(file), None, "{file}");
        }
        // Conversations without ids of their own are saved all the same, each in its file.
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(
            root,
            "1",
            &[("", Some("x")), ("", Some("y")), ("odd/id", Some("z"))],
        )
        .unwrap();
        assert_eq!(
            saved(root),
            is("1", &[("", "x"), ("", "y"), ("odd/id", "z")])
        );
        assert_eq!(names(root).len(), 3);
    }

    #[test]
    fn tells_a_list_from_a_file_that_holds_its_conversations() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let list = root.join(WORKSPACE.list);
        for whole in [
            r#"{"conversations":[],"preferences":{},"version":3}"#,
            r#"{"version":3,"conversations":[]}"#,
            r#"{"version":40,"chats":[]}"#,
            r#"{"version":5,"chats":[]}"#,
            "[]",
            "",
        ] {
            std::fs::write(&list, whole).unwrap();
            assert!(
                matches!(WORKSPACE.read(root).unwrap(), Found::Whole),
                "{whole}"
            );
            assert!(WORKSPACE.is_whole(root), "{whole}");
        }
        std::fs::remove_file(&list).unwrap();
        assert!(!WORKSPACE.is_whole(root) && !WORKSPACE.holds_files(root));
        save(root, "1", &[(A, Some("a"))]).unwrap();
        assert!(!WORKSPACE.is_whole(root) && WORKSPACE.holds_files(root));
        // A release that knows no list takes this for a workspace of a version it does not know:
        // it opens versions 1 to 3 that hold their conversations.
        let text = std::fs::read_to_string(&list).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["version"], 4);
        assert!(value.get("conversations").is_none());
        assert!(serde_json::from_str::<parts::Split>(&text).is_err());
        // Laid out anew, it is a list still.
        std::fs::write(&list, serde_json::to_string_pretty(&value).unwrap()).unwrap();
        let first = std::fs::read_to_string(&list).unwrap();
        assert!(first.trim_start().starts_with('{'));
        std::fs::write(
            &list,
            text.replacen("{\"version\":4,", "{\n  \"version\": 4,\n", 1),
        )
        .unwrap();
        assert_eq!(saved(root), is("1", &[(A, "a")]));
    }

    #[test]
    fn files_a_window_reads_stay_while_it_reads_them() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, "1", &[(A, Some("a")), (B, Some("b"))]).unwrap();
        let reading = Reading::files(listed(root).chats);
        WORKSPACE
            .save(
                root,
                &rest("2"),
                &[(A, Some(&chat(A, "a2")))],
                &Chats::new(),
                &reading.names(),
            )
            .unwrap();
        let ids = [A.to_string(), B.to_string()];
        assert_eq!(
            reading.list(&WORKSPACE, root, &ids, |text| text).unwrap(),
            parts::joined([chat(A, "a").get(), chat(B, "b").get()].into_iter())
        );
        assert_eq!(saved(root), is("2", &[(A, "a2")]));
        // They go as the next window opens it.
        WORKSPACE.open(root).unwrap();
        assert_eq!(names(root), [format!("{A}.2.json")]);
    }

    #[test]
    fn reads_go_on_while_conversations_are_saved() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, "0", &[(A, Some("0")), (B, Some("0"))]).unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 1..150 {
                    let title = "x".repeat(n);
                    save(root, "", &[(A, Some(&title)), (B, Some(&title))]).unwrap();
                }
                done.store(true, Ordering::SeqCst);
            });
            for _ in 0..3 {
                scope.spawn(|| {
                    while !done.load(Ordering::SeqCst) {
                        let text = WORKSPACE.find(root, B).unwrap().unwrap();
                        let value: Value = serde_json::from_str(&text).unwrap();
                        assert_eq!(value["id"], B);
                        let mut seen = 0;
                        WORKSPACE.each(root, |_| seen += 1).unwrap().unwrap();
                        assert_eq!(seen, 2);
                    }
                });
            }
        });
        assert_eq!(names(root).len(), 2);
    }

    /// A reply goes on and its conversation is written whole now and then, while others read it: they
    /// find all it said, and never less than they had.
    #[test]
    fn reads_go_on_while_a_reply_does() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let text = |n: usize| format!("{n}{}", " word".repeat(n));
        let count = |said: &str| -> usize { said.split(' ').next().unwrap().parse().unwrap() };
        keep(
            root,
            &[(A, Some(&replying(A, &text(0)))), (B, Some(&chat(B, "b")))],
        )
        .unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for n in 1..400 {
                    if n % 7 == 0 {
                        keep(root, &[(A, Some(&replying(A, &text(n)))), (B, None)]).unwrap();
                    } else {
                        assert!(matches!(says(root, A, &text(n)).unwrap(), Added::To(_)));
                    }
                }
                done.store(true, Ordering::SeqCst);
            });
            for _ in 0..3 {
                scope.spawn(|| {
                    let mut last = 0;
                    while !done.load(Ordering::SeqCst) {
                        let found = WORKSPACE.find(root, A).unwrap().unwrap();
                        let said = said_in(&found);
                        let now = count(&said);
                        assert_eq!(said, text(now));
                        assert!(now >= last, "{now} after {last}");
                        last = now;
                        let mut seen = 0;
                        WORKSPACE.each(root, |_| seen += 1).unwrap().unwrap();
                        assert_eq!(seen, 2);
                    }
                });
            }
        });
        assert_eq!(said(root, A), text(399));
    }

    #[test]
    fn replaces_a_file_while_a_command_reads_it() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace.json");
        std::fs::write(&path, b"previous").unwrap();
        let reader = File::open(&path).unwrap();
        let mut file = tempfile::NamedTempFile::new_in(root.path()).unwrap();
        file.write_all(b"saved").unwrap();
        replace(file, &path).unwrap();
        drop(reader);
        assert_eq!(std::fs::read(&path).unwrap(), b"saved");
        // The written file took its place; no temporary file is left behind.
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
