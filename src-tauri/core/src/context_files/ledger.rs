//! What all saved chats read, wrote and used, kept beside them.
//!
//! Every chat has to be read whole for it: 2.2 GB of the user's, some ten seconds. So what each tells is
//! kept by the file it was read from, and a look reads only the chats saved anew since. What a chat used
//! stays once it is deleted, without its name and its words: a memory is no less used for that.
use super::uses::{self, Chat};
use crate::{
    chat_files::{Entry, Found, WORKSPACE},
    light,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io,
    path::Path,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const FILE: &str = "context-uses.json";
/// What is kept is made again by another version of `uses`.
const VERSION: u32 = 3;
/// How long a chat rests before it is read again, and how many bytes more of it a second is waited for: a
/// reply saves its chat every few seconds for hours.
const RESTS: Duration = Duration::from_secs(20);
const BYTES_A_SECOND: u64 = 4 << 20;

/// A chat, and which of its files that is of. None for one that is deleted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(flatten)]
    pub chat: Chat,
}

/// What a session began with, by its own record.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Began {
    /// Where it worked.
    pub folder: String,
    pub at: i64,
    pub model: String,
    /// The tokens of its first request.
    pub total: u64,
    /// How much of these its skills, its instructions and the lists of its memories were.
    pub skills: u64,
    pub instructions: u64,
    pub lists: u64,
    /// And what its user asked first.
    pub asked: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    version: u32,
    /// Every chat there was has been read once, but for those that nobody can read.
    pub counted: bool,
    pub chats: BTreeMap<String, Kept>,
    /// The project of each folder chats worked in, by its environment: a worktree that is gone is still
    /// one of its project.
    pub mains: BTreeMap<String, BTreeMap<String, String>>,
    /// The sessions whose beginning was read, by their environment and their files: two distributions may have
    /// one of the same path.
    pub began: BTreeMap<String, BTreeMap<String, Option<Began>>>,
    /// The skills that come with the Claude Code of each environment, with what it last said each takes of a
    /// start: it says nothing of one that is off.
    pub built_in: BTreeMap<String, BTreeMap<String, u64>>,
    /// The chats that could not be read, and how often that was tried.
    #[serde(skip)]
    unread: HashMap<String, u32>,
    /// Which of all that were made in this run of the app it is: what is worked out of one goes by that.
    #[serde(skip)]
    pub turn: u64,
    #[serde(skip)]
    read: HashMap<String, Instant>,
    #[serde(skip)]
    pub changed: bool,
}

/// How many of the chats that are read now were.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub of: AtomicUsize,
}

impl Ledger {
    pub fn load(root: &Path) -> Self {
        let text = std::fs::read(root.join(FILE)).ok();
        let kept = text.and_then(|text| serde_json::from_slice::<Self>(&text).ok());
        let own = kept.filter(|kept| kept.version == VERSION);
        own.unwrap_or(Self {
            version: VERSION,
            ..Self::default()
        })
        .anew()
    }

    /// The same as another than any before.
    pub fn anew(mut self) -> Self {
        static TURNS: AtomicU64 = AtomicU64::new(1);
        self.turn = TURNS.fetch_add(1, Ordering::Relaxed);
        self
    }

    pub fn save(&mut self, root: &Path) -> io::Result<()> {
        if !std::mem::take(&mut self.changed) {
            return Ok(());
        }
        let mut file = tempfile::Builder::new().prefix(".tmp").tempfile_in(root)?;
        serde_json::to_writer(io::BufWriter::new(&mut file), self)?;
        file.persist(root.join(FILE)).map_err(|error| error.error)?;
        Ok(())
    }

    /// Whether a chat that was saved anew has rested since it was read last.
    fn is_due(&self, chat: &Entry, now: Instant) -> bool {
        let known = self.chats.get(&chat.id);
        if known.is_some_and(|known| known.file.as_deref() == Some(&*chat.name())) {
            return false;
        }
        // One nobody can read is tried ever more seldom.
        let tries = self.unread.get(&chat.id).map_or(0, |tries| (*tries).min(6));
        let rests = (RESTS + Duration::from_secs(chat.size() / BYTES_A_SECOND)) * (1 << tries);
        let read = self.read.get(&chat.id);
        read.is_none_or(|read| now.duration_since(*read) >= rests)
    }

    /// Whether chats were saved, or deleted, since the last look.
    pub fn is_behind(&self, root: &Path) -> bool {
        let Ok(Found::Listed(listed)) = WORKSPACE.read(root) else {
            return false;
        };
        let now = Instant::now();
        let there: HashSet<&str> = listed.chats.iter().map(|chat| chat.id.as_str()).collect();
        let gone =
            |(id, kept): (&String, &Kept)| kept.file.is_some() && !there.contains(id.as_str());
        !self.counted
            || listed.chats.iter().any(|chat| self.is_due(chat, now))
            || self.chats.iter().any(gone)
    }

    /// Reads the chats that were saved since the last look.
    pub fn follow(&mut self, root: &Path, fleet: &Value, progress: &Progress) {
        let Ok(Found::Listed(listed)) = WORKSPACE.read(root) else {
            return;
        };
        let now = Instant::now();
        let due = listed.chats.iter().filter(|chat| self.is_due(chat, now));
        let due: Vec<Entry> = due.cloned().collect();
        progress.done.store(0, Ordering::Relaxed);
        progress.of.store(due.len(), Ordering::Relaxed);
        let environments = environments(fleet);
        let environment_of = |id: &str| environments.get(id).cloned();
        let reads = |due: &[Entry]| {
            light::each(due, |chat| {
                let text = WORKSPACE.text(root, chat).ok();
                let own = text.and_then(|text| uses::read(&text, &environment_of));
                progress.done.fetch_add(1, Ordering::Relaxed);
                own
            })
        };
        let read = reads(&due);
        let (mut read, missed): (Vec<_>, Vec<_>) = due
            .into_iter()
            .zip(read)
            .partition(|(_, own)| own.is_some());
        // All of them take seconds the first time, in which one that goes on is saved again, and what was
        // listed is not there any more: it is read at once by what it is called now.
        let again = match missed.is_empty() {
            true => None,
            false => WORKSPACE.read(root).ok(),
        };
        match again {
            Some(Found::Listed(listed)) => {
                let missed: HashSet<&str> =
                    missed.iter().map(|(chat, _)| chat.id.as_str()).collect();
                let again = listed.chats.into_iter();
                let again: Vec<Entry> = again
                    .filter(|chat| missed.contains(chat.id.as_str()))
                    .collect();
                progress.of.fetch_add(again.len(), Ordering::Relaxed);
                let own = reads(&again);
                read.extend(again.into_iter().zip(own));
            }
            _ => read.extend(missed),
        }
        let mut unread = std::mem::take(&mut self.unread);
        for (chat, own) in read {
            self.read.insert(chat.id.clone(), now);
            // One nobody can read now is read with a later look.
            let Some(own) = own else {
                *unread.entry(chat.id.clone()).or_default() += 1;
                continue;
            };
            unread.remove(&chat.id);
            let kept = Kept {
                file: Some(chat.name().into_owned()),
                chat: own,
            };
            self.chats.insert(chat.id.clone(), kept);
            self.changed = true;
        }
        let there: HashMap<&str, ()> = listed
            .chats
            .iter()
            .map(|chat| (chat.id.as_str(), ()))
            .collect();
        unread.retain(|id, _| there.contains_key(id.as_str()));
        // One that could not be read twice will not be: nothing waits for it for ever.
        let read = unread.values().all(|tries| *tries > 1);
        self.unread = unread;
        if read && !std::mem::replace(&mut self.counted, true) {
            self.changed = true;
        }
        for (id, kept) in &mut self.chats {
            if kept.file.is_some() && !there.contains_key(id.as_str()) {
                kept.file = None;
                kept.chat.title.clear();
                for part in &mut kept.chat.parts {
                    part.asked.clear();
                    part.ids.clear();
                    part.wrote.iter_mut().for_each(|own| own.asked = None);
                }
                self.changed = true;
            }
        }
    }

    /// Whether all of a chat was read as it is saved now, or it is there no more, or will not be read. Not where nobody
    /// can say now which chats there are.
    pub fn knows(&self, root: &Path, chat: &str) -> bool {
        let listed = match WORKSPACE.read(root) {
            Ok(Found::Listed(listed)) => listed,
            Ok(_) => return true,
            Err(_) => return false,
        };
        let own = listed.chats.iter().find(|own| own.id == chat);
        let known = self.chats.get(chat).and_then(|known| known.file.as_deref());
        let is_given_up = self.unread.get(chat).is_some_and(|tries| *tries > 1);
        own.is_none_or(|own| known == Some(&*own.name()) || is_given_up)
    }

    /// Notes the project of a folder of `environment`.
    pub fn is_of(&mut self, environment: &str, folder: &str, main: &str) {
        let known = self.mains.entry(environment.to_owned()).or_default();
        if known.get(folder).is_none_or(|known| known != main) {
            known.insert(folder.to_owned(), main.to_owned());
            self.changed = true;
        }
    }
}

/// The environment of each account's connection.
fn environments(fleet: &Value) -> HashMap<String, String> {
    let connections = fleet["connections"].as_array().into_iter().flatten();
    let own = connections.filter_map(|own| {
        let of = own["environmentId"].as_str()?.to_owned();
        Some((own["id"].as_str()?.to_owned(), of))
    });
    own.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::Chats;
    use serde_json::{json, value::RawValue, Map};
    use std::collections::HashSet;

    fn save(root: &Path, chats: &[(&str, &str)]) {
        let of = |(id, note): &(&str, &str)| {
            let path = format!("C:/Users/me/.claude/projects/C--work-app/memory/{note}.md");
            let chat = json!({
                "id": id, "title": id, "location": {"computerId": "pc", "environmentId": "win", "path": "C:/work/app"},
                "settings": {"provider": "claude"},
                "messages": [
                    {"id": "u", "role": "user", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": [{"type": "markdown", "text": "Do it"}]},
                    {"id": "r", "role": "assistant", "createdAt": "2026-12-01T10:00:00.000Z", "blocks": [
                        {"type": "activity", "text": "", "tool": {"id": "t", "revision": 1, "category": "tool", "name": "Read", "status": "complete", "operation": "read", "path": path}}
                    ], "fileChanges": {"revision": 1, "edits": [{"id": "e", "files": [{"path": path, "kind": "updated"}]}]}},
                ],
            });
            RawValue::from_string(chat.to_string()).unwrap()
        };
        let texts: Vec<_> = chats.iter().map(of).collect();
        let named: Vec<_> = chats
            .iter()
            .zip(&texts)
            .map(|((id, _), text)| (*id, Some(&**text)))
            .collect();
        WORKSPACE
            .save(
                root,
                &Map::new(),
                &named,
                &Chats::default(),
                &HashSet::new(),
            )
            .unwrap();
    }

    fn notes(ledger: &Ledger, id: &str) -> Vec<String> {
        let paths = ledger.chats[id]
            .chat
            .parts
            .iter()
            .flat_map(|part| &part.paths);
        paths
            .map(|path| path.rsplit('/').next().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn a_look_reads_what_was_saved_since_the_last_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        save(root, &[("one", "a"), ("two", "b")]);
        let (mut ledger, progress) = (Ledger::load(root), Progress::default());
        assert!(ledger.is_behind(root) && !ledger.counted);
        ledger.follow(root, &Value::Null, &progress);
        assert!(!ledger.is_behind(root) && ledger.counted);
        assert_eq!(
            (progress.done.into_inner(), progress.of.into_inner()),
            (2, 2)
        );
        assert_eq!(
            (notes(&ledger, "one"), notes(&ledger, "two")),
            (vec!["a.md".to_owned()], vec!["b.md".to_owned()])
        );
        ledger.is_of("win", "c:/trees/one", "C:/work/app");
        ledger.save(root).unwrap();
        // It is read from its own file from then on.
        let mut ledger = Ledger::load(root);
        assert!(!ledger.is_behind(root) && ledger.counted);
        assert_eq!(ledger.mains["win"]["c:/trees/one"], "C:/work/app");
        let progress = Progress::default();
        ledger.follow(root, &Value::Null, &progress);
        assert_eq!(progress.of.into_inner(), 0);
        save(root, &[("one", "c"), ("two", "b")]);
        assert!(ledger.is_behind(root));
        let progress = Progress::default();
        ledger.follow(root, &Value::Null, &progress);
        assert_eq!(
            (notes(&ledger, "one"), progress.of.into_inner()),
            (vec!["c.md".to_owned()], 1)
        );
        // One that is saved over and over rests for a while.
        save(root, &[("one", "d"), ("two", "b")]);
        assert!(!ledger.is_behind(root));
        ledger.follow(root, &Value::Null, &Progress::default());
        assert_eq!(notes(&ledger, "one"), ["c.md"]);
    }

    /// A chat that could not be read just now may be the one that used a file: until it was, or will not be,
    /// nobody says what was never used.
    #[test]
    fn a_chat_that_cannot_be_read_is_tried_once_more() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        save(root, &[("one", "a"), ("two", "b")]);
        let chats = std::fs::read_dir(root.join("chats")).unwrap();
        let broken = chats.map(|own| own.unwrap().path()).min().unwrap();
        let text = std::fs::read(&broken).unwrap();
        std::fs::remove_file(&broken).unwrap();
        let mut ledger = Ledger::load(root);
        ledger.follow(root, &Value::Null, &Progress::default());
        assert!(!ledger.counted && ledger.chats.len() == 1 && ledger.is_behind(root));
        // Nothing is due meanwhile, which says nothing of it.
        ledger.follow(root, &Value::Null, &Progress::default());
        assert!(!ledger.counted);
        let mut other = ledger.clone();
        ledger.read.clear();
        ledger.follow(root, &Value::Null, &Progress::default());
        assert!(ledger.counted && ledger.chats.len() == 1);
        // It came back in time.
        std::fs::write(&broken, text).unwrap();
        other.read.clear();
        other.follow(root, &Value::Null, &Progress::default());
        assert!(other.counted && other.chats.len() == 2);
        // All of a chat is known once it was read as it is saved now.
        assert!(other.knows(root, "one") && other.knows(root, "gone"));
        save(root, &[("one", "c"), ("two", "b")]);
        assert!(!other.knows(root, "one") && other.knows(root, "two"));
        assert_ne!(Ledger::load(root).turn, Ledger::load(root).turn);
    }

    #[test]
    fn what_a_deleted_chat_used_stays_without_its_words() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        save(root, &[("one", "a"), ("two", "b")]);
        let mut ledger = Ledger::load(root);
        ledger.follow(root, &Value::Null, &Progress::default());
        assert_eq!(ledger.chats["one"].chat.parts[0].asked, ["Do it"]);
        save(root, &[("two", "b")]);
        assert!(ledger.is_behind(root));
        ledger.follow(root, &Value::Null, &Progress::default());
        assert!(!ledger.is_behind(root));
        let kept = &ledger.chats["one"];
        assert_eq!((kept.file.as_ref(), kept.chat.title.as_str()), (None, ""));
        let part = &kept.chat.parts[0];
        assert_eq!(
            (part.reads.len(), part.wrote.len(), part.wrote[0].asked),
            (1, 1, None)
        );
        assert!(part.asked.is_empty() && part.ids.is_empty());
        // One of another version of the app is made anew.
        std::fs::write(root.join(FILE), r#"{"version":0,"chats":{"x":{}}}"#).unwrap();
        assert!(Ledger::load(root).chats.is_empty());
    }
}
