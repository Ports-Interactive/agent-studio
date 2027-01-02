//! The saved chats as workflows read them: a chat a run follows, read whole once
//! for each save of it, and what the lists show of every chat, read once for each save of each.
//! A window held all of them in memory; the app reads them from their files (chat_files.rs), and what
//! a save of a chat is called tells it from the next (`Entry::name`).
//!
//! The first look of the app's life reads the copies kept of every chat without its work
//! (light_chats.rs): the files themselves came to 2.2 GB on 2026-12-25, for which the window's list of
//! workflows waited 57 seconds, and what is held of the chats agents started is a small part of them.
use super::{
    chat::{self, Chat},
    host::Listed,
};
use crate::{
    chat_files::{Entry, Found, Stamp, WORKSPACE},
    light, light_chats,
    relay_sync::json::text,
    sends::{letter, places::Place},
    started_chats,
};
use serde::Deserialize;
use serde_json::{json, value::RawValue, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How long a chat read whole is kept after it was last asked for.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// What tells the chats as they were read from any later state of theirs (`Store::stamp_of_all`).
type Seen = (Stamp, u64);

#[derive(Default)]
struct Index {
    stamp: Option<Seen>,
    /// The chats in the lists' order.
    chats: Vec<Entry>,
    /// Everything the workspace holds but its chats.
    rest: Arc<Map<String, Value>>,
    /// What the lists show of each chat, by what its save is called.
    heads: HashMap<String, Arc<Listed>>,
    /// The same as it was read last, by the chat's id: it may not be readable just now.
    known: HashMap<String, Arc<Listed>>,
    /// Chats read without the work of their replies, by id, with which save they came from.
    light: HashMap<String, (String, Arc<Value>)>,
    /// Chats read whole, by id: which save they came from, and when they were last asked for.
    whole: HashMap<String, (String, Arc<Value>, Instant)>,
}

/// The saved chats, kept for the app's life.
#[derive(Default)]
pub struct Chats {
    index: Mutex<Index>,
    /// Held by the one that reads the heads the index lacks, which others wait for rather than read
    /// them too. Nobody waits for it to learn the settings or one chat.
    reading: Mutex<()>,
}

impl Chats {
    fn lock(&self) -> MutexGuard<'_, Index> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The list as saved now.
    fn index<'a>(&'a self, root: &Path) -> MutexGuard<'a, Index> {
        let mut index = self.lock();
        let now = WORKSPACE.stamp_of_all(root);
        if now.is_none() || index.stamp != now {
            if let Ok(Found::Listed(listed)) = WORKSPACE.read(root) {
                index.chats = listed.chats;
                index.rest = Arc::new(listed.rest);
                index.stamp = now;
            }
        }
        index
    }

    /// Whether a chat of this id is saved, or none before the list could be read.
    pub fn saves(&self, root: &Path, id: &str) -> Option<bool> {
        let index = self.index(root);
        let is_saved = || index.chats.iter().any(|entry| entry.id == id);
        index.stamp.is_some().then(is_saved)
    }

    /// The saved chats that are not among these heads, since they cannot be read just now: each with what it was
    /// called when it last could, or an empty title.
    pub fn unread(&self, root: &Path, heads: &[Arc<Listed>]) -> Vec<(String, String)> {
        let read: HashSet<&str> = heads.iter().map(|head| head.id.as_str()).collect();
        let index = self.index(root);
        let entries = index.chats.iter();
        let unread = entries.filter(|entry| !read.contains(entry.id.as_str()));
        let unread = unread.map(|entry| {
            let known = index.known.get(&entry.id);
            let title = known.map_or_else(String::new, |known| known.title.clone());
            (entry.id.clone(), title)
        });
        unread.collect()
    }

    /// Everything the workspace holds but its chats: settings, preferences, the registry.
    pub fn rest(&self, root: &Path) -> Arc<Map<String, Value>> {
        self.index(root).rest.clone()
    }

    /// The chat of this id as saved, read whole.
    pub fn chat(&self, root: &Path, id: &str) -> Option<Arc<Value>> {
        let mut index = self.index(root);
        let entry = index.chats.iter().find(|entry| entry.id == id)?.clone();
        if let Some((save, body, used)) = index.whole.get_mut(id) {
            if *save == entry.name() {
                *used = Instant::now();
                return Some(body.clone());
            }
        }
        // A save may have replaced it since the list was read: the list read again names it.
        let text = WORKSPACE.text(root, &entry).ok().or_else(|| {
            drop(WORKSPACE.find(root, id));
            WORKSPACE.find(root, id).ok().flatten()
        })?;
        let body: Arc<Value> = Arc::new(serde_json::from_str(&text).ok()?);
        index.whole.retain(|_, (_, _, used)| used.elapsed() < KEPT);
        let save = entry.name().into_owned();
        index
            .whole
            .insert(id.into(), (save, body.clone(), Instant::now()));
        Some(body)
    }

    /// The chat of this id as saved, without the work of its replies and the pages they showed
    /// (light.rs): who wrote to it, what it says and how it stands.
    pub fn light(&self, root: &Path, id: &str) -> Option<Arc<Value>> {
        let (entry, runs) = {
            let index = self.index(root);
            let entry = index.chats.iter().find(|entry| entry.id == id)?;
            if let Some((save, body)) = index.light.get(id) {
                if *save == entry.name() {
                    return Some(body.clone());
                }
            }
            let head = index.heads.get(&*entry.name());
            (entry.clone(), head.is_none_or(|head| runs(head)))
        };
        let body: Value = if runs {
            // Its reply saves it every few seconds, of which no copy is kept.
            let saved = WORKSPACE.text(root, &entry).ok();
            let saved = saved.or_else(|| WORKSPACE.find(root, id).ok().flatten())?;
            serde_json::from_str(&light::listed(saved).text).ok()?
        } else {
            let light = light_chats::read(root, &entry).ok()?;
            serde_json::from_str(&light.text).ok()?
        };
        let body = Arc::new(body);
        let held = (entry.name().into_owned(), body.clone());
        self.lock().light.insert(id.into(), held);
        Some(body)
    }

    /// What the lists show of every chat, in their order. One that cannot be read just now is not among
    /// them, as while another program holds its file.
    pub fn heads(&self, root: &Path) -> Vec<Arc<Listed>> {
        self.heads_while(root, || {})
    }
    /// The same, telling `listed` each time the list was read and its chats are yet to be.
    fn heads_while(&self, root: &Path, listed: impl Fn()) -> Vec<Arc<Listed>> {
        let _reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let (heads, stamp) = self.heads_now(root, &listed);
            // A save took the place of a chat's file as that was read, where a newer list names it since.
            if heads.iter().all(Option::is_some) || self.index(root).stamp == stamp {
                return heads.into_iter().flatten().collect();
            }
        }
    }

    /// The same of each chat of the list as it was at that stamp, or none of one that could not be read.
    fn heads_now(
        &self,
        root: &Path,
        listed: impl Fn(),
    ) -> (Vec<Option<Arc<Listed>>>, Option<Seen>) {
        let (entries, unread, first, stamp) = {
            let mut index = self.index(root);
            let entries = index.chats.clone();
            let saves: HashSet<_> = entries.iter().map(Entry::name).collect();
            let ids: HashSet<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
            index.heads.retain(|save, _| saves.contains(save.as_str()));
            index.known.retain(|id, _| ids.contains(id.as_str()));
            index
                .light
                .retain(|_, (save, _)| saves.contains(save.as_str()));
            let unread = entries
                .iter()
                .filter(|entry| !index.heads.contains_key(&*entry.name()));
            let unread: Vec<Entry> = unread.cloned().collect();
            (entries, unread, index.heads.is_empty(), index.stamp)
        };
        listed();
        let read = light::each(&unread, |entry| {
            let head = read_head(root, entry, first)?;
            Some((entry.name().into_owned(), Arc::new(head)))
        });
        let mut index = self.lock();
        for (save, head) in read.into_iter().flatten() {
            index.known.insert(head.id.clone(), head.clone());
            index.heads.insert(save, head);
        }
        let heads = entries.iter().map(|entry| index.heads.get(&*entry.name()));
        (heads.map(|head| head.cloned()).collect(), stamp)
    }
}

/// Whether the latest reply of a chat runs.
fn runs(head: &Listed) -> bool {
    head.last.as_ref().is_some_and(|reply| reply.running)
}

/// What the lists show of a saved chat, for the first look from the copy kept of it. A reply that
/// runs asks the user by a call of its work, which only the chat itself has.
fn read_head(root: &Path, chat: &Entry, first: bool) -> Option<Listed> {
    if first {
        let light = light_chats::read(root, chat).ok();
        let known = light.and_then(|light| head(&light.text));
        if let Some(known) = known.filter(|known| !runs(known)) {
            return Some(known);
        }
    }
    head(&WORKSPACE.text(root, chat).ok()?)
}

/// The fields of a chat beside its messages that the lists read.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fields {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    settings: Value,
    #[serde(default)]
    location: Option<Place>,
    #[serde(default)]
    worktree: Option<Value>,
    #[serde(default)]
    updated_at: String,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    started_by: Option<Value>,
}

/// What the lists show of a chat, read from its text without building its messages.
fn head(saved: &str) -> Option<Listed> {
    let fields = light::fields(saved)?;
    let mut beside = String::from("{");
    for (name, value) in fields.iter().filter(|(name, _)| name != "messages") {
        if beside.len() > 1 {
            beside.push(',');
        }
        beside.push_str(&serde_json::to_string(name).ok()?);
        beside.push(':');
        beside.push_str(value.get());
    }
    beside.push('}');
    let read: Fields = serde_json::from_str(&beside).ok()?;
    let messages = light::field(&fields, "messages")
        .and_then(|messages| light::list(messages.get()))
        .unwrap_or_default();
    // The latest reply, which the state of the chat and the accounts' activity read.
    let role = |raw: &serde_json::value::RawValue| {
        let fields = light::fields(raw.get())?;
        let role = light::field(&fields, "role")?;
        serde_json::from_str::<String>(role.get()).ok()
    };
    let at = messages
        .iter()
        .rposition(|message| role(message).as_deref() == Some("assistant"));
    let last_is_reply = at.is_some_and(|at| at + 1 == messages.len());
    let reply: Option<Value> = at.and_then(|at| serde_json::from_str(messages[at].get()).ok());
    let status = reply
        .as_ref()
        .filter(|_| last_is_reply)
        .map_or("idle", chat::status);
    let state = chat::state(reply.as_slice());
    let (stands, works_for) = ending(&messages, read.started_by.as_ref());
    // As a field of a message is written: the same word in what somebody wrote has its quotes escaped.
    let is_for_agents =
        read.started_by.is_some() || saved.contains(concat!("\"", "answerTo", "\""));
    let runs = match is_for_agents {
        true => runs_in(saved),
        false => Vec::new(),
    };
    let first = messages.first().and_then(|first| letter::head(first));
    let by_workflow = first.is_some_and(|first| text(&first, "sentBy") == Some("workflow"));
    let project = match (&read.location, &read.worktree) {
        (Some(_), Some(worktree)) => text(worktree, "folder").map(str::to_owned),
        (Some(place), None) => Some(place.path.clone()),
        _ => None,
    };
    let last = reply.as_ref().map(|reply| {
        let settings = &reply["settings"];
        super::host::LastReply {
            run: text(reply, "runId").unwrap_or_default().to_owned(),
            connection: text(settings, "connectionId")
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            running: chat::status(reply) == "running",
            created_at: text(reply, "createdAt").unwrap_or_default().to_owned(),
        }
    });
    let worktree = read.worktree.as_ref().and_then(|own| text(own, "id"));
    Some(Listed {
        worktree: worktree.map(str::to_owned),
        id: read.id,
        title: read.title,
        settings: read.settings,
        location: read.location,
        project,
        updated_at: read.updated_at,
        archived: read.archived,
        status: status.into(),
        state,
        last,
        started_by: read.started_by,
        stands,
        works_for,
        runs,
        by_workflow,
    })
}

/// The runs that a chat's text names: those of its replies, also of the ones its user took back, and at most a few
/// others. Its messages are not taken apart for that, since a reply at work saves them every few seconds.
fn runs_in(saved: &str) -> Vec<String> {
    let named = saved.split(concat!("\"", "runId", "\"")).skip(1);
    let runs = named.filter_map(|rest| {
        let rest = rest.trim_start().strip_prefix(':')?;
        let rest = rest.trim_start().strip_prefix('"')?;
        Some(rest.split_once('"')?.0.to_owned())
    });
    runs.collect()
}

/// How a chat with these messages stands, as the lists agents read say it, and the chat whose agent hears
/// what comes of what it was asked last (`Listed::works_for`). Read from its end, without the work of its
/// replies.
fn ending(messages: &[&RawValue], started_by: Option<&Value>) -> (&'static str, Option<String>) {
    let chat = json!({ "startedBy": started_by });
    let mut end = Vec::new();
    let mut works_for = None;
    let mut replied = false;
    for message in messages.iter().rev() {
        let Some(message) = letter::head(message) else {
            continue;
        };
        let asked = started_chats::asks(&message);
        if asked {
            works_for = started_chats::works_for(&chat, &message).map(str::to_owned);
        }
        // What the app does by itself while a chat is at rest tells nothing of how that stands.
        replied |= started_chats::is_reply(&message);
        end.push(message);
        if asked && replied {
            break;
        }
    }
    end.reverse();
    (started_chats::stands(&end), works_for)
}

/// A chat as saved, with what its last reply asks while this computer runs it.
pub fn chat(body: Arc<Value>, live: Option<Vec<chat::Request>>) -> Chat {
    Chat::new(body).asking(live)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::value::to_raw_value;

    /// Saves these chats and no others.
    fn save(root: &Path, chats: &[Value]) {
        let texts = chats.iter().map(|chat| to_raw_value(chat).unwrap());
        let texts: Vec<_> = texts.collect();
        let saved = chats.iter().zip(&texts);
        let saved = saved.map(|(chat, text)| (chat["id"].as_str().unwrap(), Some(&**text)));
        let rest = json!({ "version": 3 }).as_object().unwrap().clone();
        let (had, none) = (crate::parts::Chats::new(), HashSet::new());
        let saved: Vec<_> = saved.collect();
        WORKSPACE.save(root, &rest, &saved, &had, &none).unwrap();
    }

    #[test]
    fn a_first_look_reads_the_copies_without_work_and_the_chat_of_a_reply_that_runs() {
        const A: &str = "a0000000-0000-4000-8000-000000000000";
        const B: &str = "b0000000-0000-4000-8000-000000000000";
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let chat = |id: &str, status: &str| {
            json!({"id": id, "title": "Which map", "startedBy": {"chatId": "s"}, "messages": [
                {"id": "u", "role": "user", "blocks": []},
                {"id": "r", "role": "assistant", "status": status, "blocks": [
                    {"type": "activity", "tool": {"id": "t", "name": "AskUserQuestion"}},
                    {"type": "markdown", "text": "Which one?"},
                ]},
            ]})
        };
        save(root, &[chat(A, "complete"), chat(B, "running")]);
        let chats = Chats::default();
        let states = |chats: &Chats| -> Vec<String> {
            let heads = chats.heads(root).into_iter();
            heads.map(|head| head.state.state.clone()).collect()
        };
        // That a reply asks something, a call of it tells, which no copy without its work has.
        assert_eq!(states(&chats), ["completed:r", "question:r:tool"]);
        let blocks = |chat: &Value| chat["messages"][1]["blocks"].as_array().unwrap().len();
        for id in [A, B] {
            let light = chats.light(root, id).unwrap();
            assert_eq!(
                (blocks(&light), &light["startedBy"]["chatId"]),
                (1, &json!("s"))
            );
        }
        assert_eq!(blocks(&chats.chat(root, A).unwrap()), 2);
        // One was deleted, and the reply of the other has ended.
        save(root, &[chat(B, "complete")]);
        assert_eq!(states(&chats), ["completed:r"]);
        assert!(chats.light(root, A).is_none());
        let light = chats.light(root, B).unwrap();
        assert_eq!(
            (blocks(&light), &light["messages"][1]["status"]),
            (1, &json!("complete"))
        );
    }

    #[test]
    fn a_chat_s_head_is_read_without_its_messages() {
        let text = json!({
            "id": "c", "title": "Fix it", "settings": {"provider": "codex"},
            "location": {"computerId": "pc", "environmentId": "win", "path": "C:/work"},
            "worktree": {"folder": "C:/project"}, "updatedAt": "t", "archived": true,
            "messages": [
                {"id": "u", "role": "user", "blocks": []},
                {"id": "r", "role": "assistant", "status": "running", "createdAt": "then",
                 "settings": {"connectionId": "a"},
                 "questions": [{"id": "q", "status": "pending", "questions": [{"question": "Go?"}]}]},
            ],
        })
        .to_string();
        let head = head(&text).unwrap();
        assert_eq!((head.id.as_str(), head.title.as_str()), ("c", "Fix it"));
        assert_eq!(head.project.as_deref(), Some("C:/project"));
        assert!(head.archived && head.status == "running");
        assert_eq!(head.state.state, "question:r:q");
        let last = head.last.unwrap();
        assert_eq!(
            (last.connection.as_deref(), last.running),
            (Some("a"), true)
        );
        let idle = json!({"id": "d", "messages": [{"id": "u", "role": "user"}]}).to_string();
        let idle = super::head(&idle).unwrap();
        assert_eq!((idle.status.as_str(), idle.last.is_none()), ("idle", true));
        assert_eq!(
            (head.stands, idle.stands),
            ("waits for the user’s answer", "not started")
        );
    }

    #[test]
    fn no_chat_is_left_out_that_is_saved_as_the_chats_are_read() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let saves = |n: usize| {
            let chat = |id: &str| json!({"id": id, "title": n.to_string(), "messages": []});
            save(root, &[chat("a"), chat("b")]);
        };
        saves(0);
        // Twice another list takes the place of the one that was read, and the files that one named are gone.
        let saved = std::cell::Cell::new(0);
        let heads = Chats::default().heads_while(root, || {
            if saved.get() < 2 {
                saved.set(saved.get() + 1);
                saves(saved.get());
            }
        });
        let heads: Vec<_> = heads.iter().map(|head| (&*head.id, &*head.title)).collect();
        assert_eq!(heads, [("a", "2"), ("b", "2")]);
    }

    #[test]
    fn a_list_that_cannot_be_read_keeps_nobody_waiting() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let chat = |id: &str| json!({"id": id, "title": id, "messages": []});
        save(root, &[chat("a"), chat("b")]);
        let chats = Chats::default();
        assert_eq!(chats.saves(root, "b"), Some(true));
        // It was damaged since, and one of the chats it named is gone.
        let entry = chats.index(root).chats[1].clone();
        std::fs::remove_file(WORKSPACE.path(root, &entry)).unwrap();
        std::fs::write(root.join("workspace.json"), r#"{"version":4,"#).unwrap();
        let heads = chats.heads(root);
        assert_eq!(heads.len(), 1);
        assert_eq!(chats.unread(root, &heads), [("b".into(), String::new())]);
        assert_eq!(heads[0].id, "a");
    }

    #[test]
    fn a_chat_s_head_tells_how_it_stands_and_whose_answer_it_gave() {
        let user = json!({"id": "u", "role": "user", "blocks": []});
        let reply = |more: Value| {
            let mut reply =
                json!({"id": "r", "role": "assistant", "status": "complete", "blocks": []});
            let more = more.as_object().unwrap().clone();
            reply.as_object_mut().unwrap().extend(more);
            reply
        };
        let of = |messages: &[&Value]| {
            let head = head(&json!({"id": "c", "messages": messages}).to_string()).unwrap();
            (head.stands, head.works_for)
        };
        let mut asked = user.clone();
        asked["answerTo"] = "a".into();
        let done = reply(json!({}));
        assert_eq!(of(&[]), ("not started", None));
        assert_eq!(of(&[&user, &done]), ("finished", None));
        assert_eq!(
            of(&[&user, &done, &asked, &done]),
            ("finished", Some("a".into()))
        );
        assert_eq!(of(&[&asked, &done, &user, &done]), ("finished", None));
        // What the app does by itself tells of neither.
        let own = json!({"id": "i", "role": "user", "idleCompact": true, "blocks": []});
        let compacts = reply(json!({"idleCompact": true}));
        let failed = reply(json!({"status": "error", "error": "Overloaded"}));
        assert_eq!(
            of(&[&asked, &failed, &own, &compacts]),
            ("failed", Some("a".into()))
        );
        let limit = json!({"id": "l", "role": "user", "sentBy": "limit", "blocks": []});
        let runs = reply(json!({"status": "running"}));
        assert_eq!(
            of(&[&asked, &failed, &limit, &runs]),
            ("working", Some("a".into()))
        );
        let cut = reply(
            json!({"status": "cancelled", "cutOff": {"at": "2026-12-28T23:46:00.000Z", "by": "app"}}),
        );
        assert_eq!(of(&[&user, &cut]).0, "cut off by a stop, waits to go on");
    }

    #[test]
    fn a_chat_that_answers_agents_names_the_runs_of_all_its_replies() {
        let reply = |run: &str, words: &str| {
            json!({"id": run, "role": "assistant", "status": "complete", "runId": run,
                "blocks": [{"type": "markdown", "text": words}]})
        };
        let asked = json!({"id": "u", "role": "user", "answerTo": "a", "blocks": []});
        let user = json!({"id": "u", "role": "user", "blocks": []});
        let of = |asked: &Value| {
            // One that a reply speaks of is none of its own.
            let messages = [
                asked.clone(),
                reply("one", "It says \"runId\":\"none\"."),
                reply("two", ""),
            ];
            let back = json!({"removed": [reply("back", "")]});
            let chat = json!({"id": "c", "messages": messages, "rewind": back});
            let mut runs = head(&chat.to_string()).unwrap().runs;
            runs.sort();
            runs
        };
        assert_eq!(of(&asked), ["back", "one", "two"]);
        assert!(of(&user).is_empty(), "nobody but its user hears of it");
    }
}
