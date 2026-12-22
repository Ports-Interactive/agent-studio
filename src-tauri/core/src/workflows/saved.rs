//! The saved chats as workflows read them (docs/WORKFLOWS.md): a chat a run follows, read whole once
//! for each save of it, and what the lists show of every chat, read once for each save of each.
//! A window held all of them in memory; the app reads them from their files (chat_files.rs), which a
//! save never writes over, so a file's name tells one save of a chat from the next.
use super::{
    chat::{self, Chat},
    host::Listed,
};
use crate::{
    chat_files::{Entry, Found, WORKSPACE},
    light,
    relay_sync::json::text,
    sends::places::Place,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant, SystemTime},
};

/// How long a chat read whole is kept after it was last asked for.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// What tells a workspace file from the one that replaces it: its size and when it was written.
type Stamp = (u64, SystemTime);

fn stamp(root: &Path) -> Option<Stamp> {
    let file = std::fs::metadata(root.join("workspace.json")).ok()?;
    Some((file.len(), file.modified().ok()?))
}

#[derive(Default)]
struct Index {
    stamp: Option<Stamp>,
    /// The chats in the lists' order.
    chats: Vec<Entry>,
    /// Everything the workspace holds but its chats.
    rest: Arc<Map<String, Value>>,
    /// What the lists show of each chat, by its file.
    heads: HashMap<String, Arc<Listed>>,
    /// Chats read whole, by id: the file they came from, and when they were last asked for.
    whole: HashMap<String, (String, Arc<Value>, Instant)>,
}

/// The saved chats, kept for the app's life.
#[derive(Default)]
pub struct Chats(Mutex<Index>);

impl Chats {
    fn lock(&self) -> MutexGuard<'_, Index> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The list as saved now.
    fn index<'a>(&'a self, root: &Path) -> MutexGuard<'a, Index> {
        let mut index = self.lock();
        let now = stamp(root);
        if now.is_none() || index.stamp != now {
            if let Ok(Found::Listed(listed)) = WORKSPACE.read(root) {
                index.chats = listed.chats;
                index.rest = Arc::new(listed.rest);
                index.stamp = now;
            }
        }
        index
    }

    /// The ids of the saved chats, or none before the list could be read.
    pub fn ids(&self, root: &Path) -> Option<HashSet<String>> {
        let index = self.index(root);
        let ids = index.chats.iter().map(|entry| entry.id.clone());
        index.stamp.is_some().then(|| ids.collect())
    }

    /// Everything the workspace holds but its chats: settings, preferences, the registry.
    pub fn rest(&self, root: &Path) -> Arc<Map<String, Value>> {
        self.index(root).rest.clone()
    }

    /// The chat of this id as saved, read whole.
    pub fn chat(&self, root: &Path, id: &str) -> Option<Arc<Value>> {
        let mut index = self.index(root);
        let entry = index.chats.iter().find(|entry| entry.id == id)?.clone();
        if let Some((file, body, used)) = index.whole.get_mut(id) {
            if *file == entry.file {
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
        index
            .whole
            .insert(id.into(), (entry.file, body.clone(), Instant::now()));
        Some(body)
    }

    /// What the lists show of every chat, in their order.
    pub fn heads(&self, root: &Path) -> Vec<Arc<Listed>> {
        let mut index = self.index(root);
        let entries = index.chats.clone();
        let files: HashSet<&str> = entries.iter().map(|entry| entry.file.as_str()).collect();
        index.heads.retain(|file, _| files.contains(file.as_str()));
        let mut heads = Vec::with_capacity(entries.len());
        for entry in &entries {
            if let Some(head) = index.heads.get(&entry.file) {
                heads.push(head.clone());
                continue;
            }
            let Some(head) = WORKSPACE
                .text(root, entry)
                .ok()
                .and_then(|saved| head(&saved))
            else {
                continue;
            };
            let head = Arc::new(head);
            index.heads.insert(entry.file.clone(), head.clone());
            heads.push(head);
        }
        heads
    }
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
    let reply = messages
        .iter()
        .rposition(|message| role(message).as_deref() == Some("assistant"));
    let last_is_reply = reply.is_some_and(|at| at + 1 == messages.len());
    let reply: Option<Value> = reply.and_then(|at| serde_json::from_str(messages[at].get()).ok());
    let status = reply
        .as_ref()
        .filter(|_| last_is_reply)
        .map_or("idle", chat::status);
    let state = chat::state(reply.as_slice());
    let project = match (&read.location, &read.worktree) {
        (Some(_), Some(worktree)) => text(worktree, "folder").map(str::to_owned),
        (Some(place), None) => Some(place.path.clone()),
        _ => None,
    };
    let last = reply.as_ref().map(|reply| {
        let settings = &reply["settings"];
        super::host::LastReply {
            connection: text(settings, "connectionId")
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            running: chat::status(reply) == "running",
            created_at: text(reply, "createdAt").unwrap_or_default().to_owned(),
        }
    });
    Some(Listed {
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
    })
}

/// A chat as saved, with what its last reply asks while this computer runs it.
pub fn chat(body: Arc<Value>, live: Option<Vec<chat::Request>>) -> Chat {
    Chat::new(body).asking(live)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    }
}
