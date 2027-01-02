//! The saved chats as a start reads them, without the work of their replies and the pages these
//! showed (`light::listed`), kept beside them.
//!
//! Making 2,188 chats of 2 GB light took 7 seconds with their files in the system's memory and 19
//! without (2026-12-22, docs/decisions/a-file-for-each-chat.md), at each start and several times
//! over: to end the replies the last stop interrupted, for the window, and for what the app looks
//! out for in the chats. What is made of a chat is kept in a file of its own, named as the chat's,
//! so that a start reads these and makes only what changed since.
//!
//! It is a cache and nothing else reads the folder: a file is taken only where it says that it was made
//! of the chat as it stands, by the rules this version of the app has, and holds what it was written
//! with. One that is missing, cut short, damaged or of another version is made again. Nothing
//! waits for a write, and none that fails is told of. A file goes with the chat's own.
use crate::{
    chat_files::{Entry, Found, Reading, WORKSPACE},
    chat_images, light, parts,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt::Write as _,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime},
};

const FOLDER: &str = "light-chats";

/// What says how a chat is made light, by its source: a change of any of it has every chat made
/// again.
const RULES: u64 = hashed(
    hashed(
        hashed(0xcbf2_9ce4_8422_2325, include_bytes!("light.rs")),
        include_bytes!("light_chats.rs"),
    ),
    include_bytes!("chat_images.rs"),
);

/// How long a chat rests before it is made light again, and how many more bytes of it a second is
/// waited for: a reply saves its chat every few seconds for hours.
const RESTS: Duration = Duration::from_secs(30);
const BYTES_A_SECOND: u64 = 1 << 20;

/// `bytes` added to a hash (FNV-1a), worked out as the app is built.
const fn hashed(mut hash: u64, bytes: &[u8]) -> u64 {
    let mut at = 0;
    while at < bytes.len() {
        hash = (hash ^ bytes[at] as u64).wrapping_mul(0x0100_0000_01b3);
        at += 1;
    }
    hash
}

/// A chat without the work of its replies and the pages they showed.
#[derive(Debug, PartialEq)]
pub struct Light {
    pub text: String,
    /// The ids of the messages whose work was left out, as a JSON list.
    pub kept: String,
}

impl Light {
    /// Makes the chat of `text` light, with the images it holds inline moved into the image store.
    fn made(root: &Path, text: String) -> Self {
        light::listed(chat_images::stored(root, text)).into()
    }

    /// As an interface reads it: `{"chat": …, "kept": […]}`.
    fn answer(&self) -> String {
        format!(r#"{{"chat":{},"kept":{}}}"#, self.text, self.kept)
    }

    fn sum(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.kept.as_bytes());
        hash.update(self.text.as_bytes());
        let mut sum = String::with_capacity(64);
        for byte in hash.finalize() {
            let _ = write!(sum, "{byte:02x}");
        }
        sum
    }
}

impl From<light::Light> for Light {
    fn from(light: light::Light) -> Self {
        Self {
            kept: serde_json::to_string(&light.kept).unwrap_or_else(|_| "[]".into()),
            text: light.text,
        }
    }
}

/// The first line of what is made of a chat as it stands now, but for the sum of what follows that line:
/// by which rules, how long its file is and when it was written, and how much was added to it since.
fn mark(root: &Path, chat: &Entry) -> io::Result<String> {
    let file = std::fs::metadata(WORKSPACE.path(root, chat))?;
    let written = file.modified()?.duration_since(SystemTime::UNIX_EPOCH);
    let written = written.map_or(0, |since| since.as_nanos());
    let added = chat.added();
    Ok(format!("{RULES:016x} {} {written} {added} ", file.len()))
}

fn place(root: &Path, file: &str) -> PathBuf {
    root.join(FOLDER).join(file)
}

/// What was kept of a chat, where it is still that of its file: a line that says what it was made of,
/// one that lists the messages whose work was left out, and the chat.
fn kept(root: &Path, chat: &Entry, mark: &str) -> Option<Light> {
    let mut text = std::fs::read_to_string(place(root, chat.file())).ok()?;
    let mut lines = text.splitn(3, '\n');
    let sum = lines.next()?.strip_prefix(mark)?.to_owned();
    let kept = lines.next()?.to_owned();
    let begins = text.len() - lines.next()?.len();
    text.drain(..begins);
    let light = Light { text, kept };
    (sum == light.sum()).then_some(light)
}

/// Writes what was made of a chat. The data folder itself is never made here: one that is gone stays so.
fn keep(root: &Path, file: &str, mark: &str, light: &Light) -> io::Result<()> {
    let folder = root.join(FOLDER);
    if let Err(error) = std::fs::create_dir(&folder) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
    }
    let mut made = tempfile::Builder::new()
        .prefix(".tmp")
        .tempfile_in(&folder)?;
    writeln!(made, "{mark}{}\n{}", light.sum(), light.kept)?;
    made.write_all(light.text.as_bytes())?;
    made.persist(folder.join(file))
        .map_err(|error| error.error)?;
    Ok(())
}

/// A saved chat light: as it was kept, or made now and then kept.
pub fn read(root: &Path, chat: &Entry) -> io::Result<Arc<Light>> {
    let mark = mark(root, chat)?;
    if let Some(light) = lock(&KEEPER.state).waits_for(root, chat, &mark) {
        return Ok(light);
    }
    if let Some(light) = kept(root, chat, &mark) {
        return Ok(light.into());
    }
    let text = WORKSPACE.text(root, chat)?;
    // The images such a chat holds itself go into the store with each reading, which lets go of
    // what no saved chat names there.
    let stays = !chat_images::holds_inline(&text);
    let light = Arc::new(Light::made(root, text));
    if !stays {
        return Ok(light);
    }
    KEEPER.take(Kept {
        root: root.into(),
        file: chat.file().into(),
        mark,
        light: light.clone(),
    });
    Ok(light)
}

/// The chats `ids` names of those a window opened, as the bytes of a JSON list that holds each as
/// `Light::answer` has it. Files that a save replaced meanwhile are told as `parts::MOVED`. An
/// interface that holds them so and saves what it holds, as 1.x's page does, reads them `with_pages`,
/// which are never kept.
pub fn list(
    root: &Path,
    opened: &Reading,
    ids: &[String],
    with_pages: bool,
) -> Result<Vec<u8>, String> {
    let whole = |text| Light::from(light::light(chat_images::stored(root, text))).answer();
    let texts = light::each(ids, |id| match opened.entry(id) {
        Some(chat) => match with_pages {
            true => WORKSPACE.text(root, chat).map(whole),
            false => read(root, chat).map(|light| light.answer()),
        }
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => parts::MOVED.to_owned(),
            _ => "Cannot read a saved chat.".into(),
        }),
        // The text of a workspace that holds its chats itself.
        None => opened
            .text(&WORKSPACE, root, id)
            .map(|text| match with_pages {
                true => whole(text),
                false => Light::made(root, text).answer(),
            }),
    });
    let texts = texts.into_iter().collect::<Result<Vec<_>, _>>()?;
    Ok(parts::joined(texts.iter().map(String::as_str)))
}

/// What `look` makes of the light text of each saved chat, in their order, and everything else the
/// workspace holds: `None` unless all of it could be read, since what was not must never pass for
/// gone.
pub fn each<R: Send>(
    root: &Path,
    look: impl Fn(&str) -> R + Sync,
) -> Option<(Vec<R>, Map<String, Value>)> {
    let listed = match WORKSPACE.read(root).ok()? {
        Found::Listed(listed) => listed,
        // A workspace that holds its chats itself.
        _ => {
            let mut looked = Vec::new();
            let look = |text: &str| look(&light::listed(text.to_owned()).text);
            let rest = crate::saved::each(root, |text| looked.push(look(text)));
            return Some((looked, rest?));
        }
    };
    let looked = light::each(&listed.chats, |chat| match read(root, chat) {
        Ok(light) => Some(Some(look(&light.text))),
        // A save gave it another file meanwhile, or let it go.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let text = WORKSPACE.find(root, &chat.id).ok()?;
            Some(text.map(|text| look(&light::listed(text).text)))
        }
        Err(_) => None,
    });
    let looked = looked.into_iter().collect::<Option<Vec<_>>>()?;
    Some((looked.into_iter().flatten().collect(), listed.rest))
}

/// A save gave these chats new files, which it wrote, in place of others.
pub(crate) fn saved(root: &Path, chats: impl Iterator<Item = Entry>) {
    KEEPER.follow(root, chats);
}

/// A chat's file has gone.
pub(crate) fn gone(root: &Path, file: &str) {
    lock(&KEEPER.state).drops(root, file);
    let _ = std::fs::remove_file(place(root, file));
}

/// Removes what is kept of files the list names no longer, and what a write that was cut short left.
pub(crate) fn clear(root: &Path, named: &HashSet<&str>) {
    for entry in std::fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
    {
        if entry
            .file_name()
            .to_str()
            .is_none_or(|file| !named.contains(file))
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What was made of a chat and waits to be written.
struct Kept {
    root: PathBuf,
    file: String,
    mark: String,
    light: Arc<Light>,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Kept>,
    /// The chats saved since they were last made light, by their folder and id, with their files and
    /// when they will have rested.
    changed: HashMap<(PathBuf, String), (Entry, Instant)>,
    /// Its thread runs.
    works: bool,
}

impl State {
    fn waits_for(&self, root: &Path, chat: &Entry, mark: &str) -> Option<Arc<Light>> {
        let mut waiting = self.waiting.iter();
        let is = |kept: &&Kept| kept.file == chat.file() && kept.mark == mark && kept.root == root;
        waiting.find(is).map(|kept| kept.light.clone())
    }

    fn drops(&mut self, root: &Path, file: &str) {
        self.waiting
            .retain(|kept| kept.file != file || kept.root != root);
    }
}

/// Writes what is made of the chats on a thread of its own, which ends once nothing waits for it.
#[derive(Default)]
struct Keeper {
    state: Mutex<State>,
    comes: Condvar,
}

static KEEPER: LazyLock<Keeper> = LazyLock::new(Keeper::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Keeper {
    /// Has what was made of a chat written.
    fn take(&'static self, kept: Kept) {
        let mut state = lock(&self.state);
        state.waiting.push_back(kept);
        self.goes_on(&mut state);
    }

    /// Has the chats made light again once each has rested.
    fn follow(&'static self, root: &Path, chats: impl Iterator<Item = Entry>) {
        let now = Instant::now();
        let mut state = lock(&self.state);
        for chat in chats {
            let rested = now + RESTS + Duration::from_secs(chat.size() / BYTES_A_SECOND);
            state
                .changed
                .insert((root.into(), chat.id.clone()), (chat, rested));
        }
        if !state.changed.is_empty() {
            self.goes_on(&mut state);
        }
    }

    /// Tells its thread that something waits, or starts it. A test does its work itself (`work`).
    fn goes_on(&'static self, state: &mut State) {
        self.comes.notify_one();
        if state.works || cfg!(test) {
            return;
        }
        let thread = std::thread::Builder::new().name("light-chats".into());
        state.works = thread
            .spawn(move || while self.work(Instant::now()) {})
            .is_ok();
    }

    /// Does what waits next, or waits for a chat to have rested: whether there is more to come.
    fn work(&self, now: Instant) -> bool {
        let mut state = lock(&self.state);
        if let Some(Kept {
            root,
            file,
            mark,
            light,
        }) = state.waiting.pop_front()
        {
            drop(state);
            let _ = keep(&root, &file, &mark, &light);
            return true;
        }
        let next = state.changed.iter().min_by_key(|(_, (_, rested))| *rested);
        let Some((which, rested)) = next.map(|(which, (_, rested))| (which.clone(), *rested))
        else {
            state.works = false;
            return false;
        };
        if rested > now {
            let wait = self.comes.wait_timeout(state, rested - now);
            drop(wait.unwrap_or_else(PoisonError::into_inner));
            return true;
        }
        let chat = state.changed.remove(&which);
        drop(state);
        if let Some((chat, _)) = chat {
            // It goes into the line, to be written next.
            let _ = read(&which.0, &chat);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::Chats;
    use serde_json::{json, value::to_raw_value, Value};

    const A: &str = "a0000000-0000-4000-8000-000000000000";
    const B: &str = "b0000000-0000-4000-8000-000000000000";

    fn chat(id: &str, said: &str) -> Value {
        json!({ "id": id, "messages": [{ "id": "m", "blocks": [
            { "type": "activity", "tool": { "id": "t" } },
            { "type": "markdown", "text": said },
        ] }] })
    }

    /// Saves these chats and no others.
    fn save(root: &Path, chats: &[Value]) {
        let texts: Vec<_> = chats
            .iter()
            .map(|chat| to_raw_value(chat).unwrap())
            .collect();
        let chats: Vec<_> = chats
            .iter()
            .zip(&texts)
            .map(|(chat, text)| (chat["id"].as_str().unwrap(), Some(&**text)))
            .collect();
        let rest = json!({ "version": 3 }).as_object().unwrap().clone();
        let none = HashSet::new();
        WORKSPACE
            .save(root, &rest, &chats, &Chats::new(), &none)
            .unwrap();
    }

    fn entry(root: &Path, id: &str) -> Entry {
        let Found::Listed(listed) = WORKSPACE.read(root).unwrap() else {
            panic!("no list");
        };
        listed.chats.into_iter().find(|chat| chat.id == id).unwrap()
    }

    /// What was said in a chat, read light.
    fn said(root: &Path, id: &str) -> String {
        let light = read(root, &entry(root, id)).unwrap();
        let chat: Value = serde_json::from_str(&light.text).unwrap();
        assert_eq!(light.kept, r#"["m"]"#);
        let blocks = chat["messages"][0]["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 1);
        blocks[0]["text"].as_str().unwrap().to_owned()
    }

    /// Writes what waits of this folder's chats, as the keeper's thread does.
    fn write(root: &Path) {
        let mut state = lock(&KEEPER.state);
        let (own, others): (VecDeque<Kept>, VecDeque<Kept>) =
            state.waiting.drain(..).partition(|kept| kept.root == root);
        state.waiting = others;
        drop(state);
        for Kept {
            root,
            file,
            mark,
            light,
        } in own
        {
            keep(&root, &file, &mark, &light).unwrap();
        }
    }

    fn files(root: &Path) -> Vec<String> {
        let files = std::fs::read_dir(root.join(FOLDER))
            .into_iter()
            .flatten()
            .flatten();
        let mut files: Vec<_> = files
            .map(|file| file.file_name().into_string().unwrap())
            .collect();
        files.sort();
        files
    }

    #[test]
    fn a_chat_is_made_light_once() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, &[chat(A, "one"), chat(B, "two")]);
        assert_eq!([said(root, A), said(root, B)], ["one", "two"]);
        // It comes from memory until it is written.
        let chat = entry(root, A);
        let mark = mark(root, &chat).unwrap();
        let waits = || lock(&KEEPER.state).waits_for(root, &chat, &mark).is_some();
        assert!(waits());
        write(root);
        assert_eq!(files(root), [format!("{A}.1.json"), format!("{B}.1.json")]);
        let from = kept(root, &chat, &mark).unwrap();
        assert_eq!(*read(root, &chat).unwrap(), from);
        assert!(!waits());
    }

    #[test]
    fn what_is_kept_is_taken_only_as_it_was_written() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, &[chat(A, "one")]);
        let file = root.join(FOLDER).join(format!("{A}.1.json"));
        said(root, A);
        write(root);
        let whole = std::fs::read_to_string(&file).unwrap();
        let rules = format!("{RULES:016x}");
        for damaged in [
            // Cut short, changed, of other rules, or nothing of it left.
            whole[..whole.len() - 3].to_owned(),
            whole.replace("one", "uno"),
            whole.replace(r#"["m"]"#, r#"["n"]"#),
            whole.replace(&rules, "0123456789abcdef"),
            "\0".repeat(whole.len()),
            String::new(),
        ] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(said(root, A), "one");
            write(root);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), whole);
        }
        // Another file of the same name and length, as a list put back from before comes to have.
        let path = WORKSPACE.path(root, &entry(root, A));
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("one", "two");
        std::fs::write(&path, text).unwrap();
        let later = SystemTime::now() + Duration::from_secs(9);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert_eq!(said(root, A), "two");
        // A folder that cannot be written changes nothing.
        write(root);
        std::fs::remove_dir_all(root.join(FOLDER)).unwrap();
        std::fs::write(root.join(FOLDER), "").unwrap();
        assert_eq!(said(root, A), "two");
        // Other tests' chats wait in the same line.
        let mut state = lock(&KEEPER.state);
        let at = state.waiting.iter().position(|kept| kept.root == root);
        let waits = at.and_then(|at| state.waiting.remove(at));
        drop(state);
        assert!(
            waits.is_none_or(|kept| keep(&kept.root, &kept.file, &kept.mark, &kept.light).is_err())
        );
    }

    /// What a running reply adds beside its chat counts too, though the chat's own file stays as it was.
    #[test]
    fn a_chat_that_was_added_to_is_made_light_as_it_is_now() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut replying = chat(A, "one");
        replying["messages"][0]["role"] = "assistant".into();
        replying["messages"][0]["runId"] = "run".into();
        save(root, &[replying]);
        assert_eq!(said(root, A), "one");
        write(root);
        for now in ["two", "three"] {
            let added = WORKSPACE.add_to(root, &entry(root, A), "run", |message| {
                let mut later = message.clone();
                later["blocks"][1]["text"] = now.into();
                Some(crate::chat_additions::differ(message, &later))
            });
            assert!(matches!(added, Ok(crate::chat_files::Added::To(_))));
            assert_eq!(said(root, A), now);
            write(root);
            assert_eq!(said(root, A), now);
            assert_eq!(files(root), [format!("{A}.1.json")]);
        }
    }

    #[test]
    fn what_is_kept_goes_with_its_chat() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, &[chat(A, "one"), chat(B, "two")]);
        said(root, A);
        said(root, B);
        write(root);
        // One changes and the other is deleted.
        save(root, &[chat(A, "three")]);
        assert_eq!(files(root), Vec::<String>::new());
        assert_eq!(said(root, A), "three");
        write(root);
        // What a save that was cut short left goes as a window opens the chats.
        std::fs::write(root.join(FOLDER).join(format!("{B}.9.json")), "").unwrap();
        std::fs::write(root.join(FOLDER).join(".tmpAbc123"), "").unwrap();
        WORKSPACE.open(root).unwrap();
        assert_eq!(files(root), [format!("{A}.2.json")]);
    }

    #[test]
    fn a_chat_that_changed_is_made_light_once_it_rests() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, &[chat(A, "one")]);
        save(root, &[chat(A, "two")]);
        let which = (root.to_path_buf(), A.to_owned());
        let rests = || lock(&KEEPER.state).changed.get(&which).cloned();
        let (saved, rested) = rests().unwrap();
        assert_eq!(saved, entry(root, A));
        assert!(rested > Instant::now() + RESTS - Duration::from_secs(5));
        let keeper = Keeper::default();
        lock(&keeper.state).changed.insert(which, (saved, rested));
        assert!(keeper.work(rested));
        write(root);
        assert_eq!(files(root), [format!("{A}.2.json")]);
        assert!(!keeper.work(rested));
    }

    #[test]
    fn every_chat_is_looked_at_or_none() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        save(root, &[chat(A, "one"), chat(B, "two")]);
        let ids = |text: &str| serde_json::from_str::<Value>(text).unwrap()["id"].clone();
        let (looked, rest) = each(root, ids).unwrap();
        assert_eq!(looked, [A, B]);
        assert_eq!(rest["version"], 3);
        std::fs::write(WORKSPACE.path(root, &entry(root, B)), "{").unwrap();
        assert!(each(root, ids).is_none());
    }
}
