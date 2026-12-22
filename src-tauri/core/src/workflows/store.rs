//! This computer's own workflow store (docs/WORKFLOWS.md), for a desktop without a relay that keeps
//! workflows: definitions and runs as documents with revisions, an append-only history per run, and
//! the lease of the computer driving each run, in app data `workflows/`. It is the store the relay
//! runs (src/lib/workflow-store.ts) over the same files, which a window kept until ticket 7 of
//! docs/RUST-MIGRATION.md: change both together.
//!
//! A document's file is the commit point of a write: history written past the `seq` it names, by a
//! write that never reached it, is ignored and later written over. The index holds what no
//! document can: the store's revision, removals and leases.
use super::model::{self, summarize, Doc, DocKind, Event, EventInput, Summary};
use crate::{reply_record::is_uuid, workflow_files as files};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// How many history entries one file of a run's history holds.
const EVENTS_PER_FILE: u64 = 1000;
const DAY: i64 = 24 * 60 * 60 * 1000;

/// The lease of the computer driving a run, in the store's clock.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub holder: String,
    pub expires_at: i64,
}

#[derive(Deserialize, Serialize)]
struct Index {
    version: u64,
    revision: u64,
    removed: BTreeMap<String, u64>,
    leases: BTreeMap<String, Lease>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            version: 1,
            revision: 0,
            removed: BTreeMap::new(),
            leases: BTreeMap::new(),
        }
    }
}

/// A document as stored: the store revision of its last change, and its last history entry.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    #[serde(flatten)]
    doc: Doc,
    changed_at: u64,
    seq: u64,
}

/// What the store knows of a document without its file.
struct Known {
    summary: Summary,
    changed_at: u64,
}

#[derive(Default)]
struct State {
    index: Index,
    known: BTreeMap<String, Known>,
}

/// A document to write.
#[derive(Clone, Debug, Deserialize)]
pub struct Write {
    pub id: String,
    pub kind: DocKind,
    /// The revision it replaces, or none for a new one.
    #[serde(default)]
    pub expected: Option<u64>,
    pub body: Value,
    #[serde(default)]
    pub events: Vec<EventInput>,
}

pub struct Store {
    root: PathBuf,
    now: fn() -> i64,
    /// What the files hold, read at the first use. One operation at a time: each reads what the one
    /// before wrote.
    state: Mutex<Option<State>>,
}

type Answer = Result<Value, String>;

impl Store {
    pub fn new(root: PathBuf) -> Self {
        Self::at(root, || crate::diagnostics::now_ms() as i64)
    }
    /// A store with a clock of its own.
    pub fn at(root: PathBuf, now: fn() -> i64) -> Self {
        Self {
            root,
            now,
            state: Mutex::new(None),
        }
    }

    fn open(&self) -> Result<Open<'_>, String> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.is_none() {
            *state = Some(self.load()?);
        }
        Ok(Open { store: self, state })
    }

    fn load(&self) -> Result<State, String> {
        let mut state = State::default();
        if let Some(saved) = files::read(&self.root, "index.json")? {
            let saved = serde_json::from_str(&saved).ok();
            let saved = saved.and_then(|saved: Value| model::document("index", &saved).ok());
            state.index = saved.ok_or("The workflow store index is unreadable.")?;
        }
        for name in files::names(&self.root)? {
            let id = name
                .strip_prefix("doc-")
                .and_then(|rest| rest.strip_suffix(".json"))
                .filter(|id| is_uuid(id));
            if let Some(stored) = id.and_then(|id| self.read_stored(id).transpose()) {
                let stored = stored?;
                state.index.revision = state.index.revision.max(stored.changed_at);
                state.remember(&stored);
            }
        }
        Ok(state)
    }

    fn read_stored(&self, id: &str) -> Result<Option<Stored>, String> {
        let text = files::read(&self.root, &doc_name(id))?;
        let saved = text.and_then(|text| serde_json::from_str::<Value>(&text).ok());
        Ok(saved.and_then(|saved| model::document("stored", &saved).ok()))
    }

    fn read_events(&self, id: &str, after: u64, up_to: u64) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        if up_to <= after {
            return Ok(events);
        }
        for part in after / EVENTS_PER_FILE..=(up_to - 1) / EVENTS_PER_FILE {
            let found = self.read_part(id, part)?.into_iter();
            events.extend(found.filter(|event| event.seq > after && event.seq <= up_to));
        }
        events.sort_by_key(|event| event.seq);
        Ok(events)
    }
    fn read_part(&self, id: &str, part: u64) -> Result<Vec<Event>, String> {
        let text = files::read(&self.root, &events_name(id, part))?;
        let saved = text.and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok());
        let saved = saved.unwrap_or_default().into_iter();
        Ok(saved
            .filter_map(|event| model::document("event", &event).ok())
            .collect())
    }

    fn append_events(&self, id: &str, from: u64, events: Vec<Event>) -> Result<(), String> {
        let mut parts: BTreeMap<u64, Vec<Event>> = BTreeMap::new();
        for event in events {
            let part = (event.seq - 1) / EVENTS_PER_FILE;
            if let std::collections::btree_map::Entry::Vacant(free) = parts.entry(part) {
                // Entries a write left behind without committing are written over.
                let mut kept = self.read_part(id, part)?;
                kept.retain(|event| event.seq <= from);
                free.insert(kept);
            }
            parts.entry(part).or_default().push(event);
        }
        for (part, events) in parts {
            self.write(&events_name(id, part), &events)?;
        }
        Ok(())
    }

    fn write(&self, name: &str, value: &impl Serialize) -> Result<(), String> {
        let text = serde_json::to_string(value).map_err(|_| "Cannot write a workflow file")?;
        files::write(&self.root, name, &text)
    }

    /// What changed since `since`: summaries, removals and every current lease.
    pub fn list(&self, since: u64) -> Answer {
        let at = (self.now)();
        let mut open = self.open()?;
        let state = open.state();
        state
            .index
            .leases
            .retain(|_, lease| lease.expires_at > at - DAY);
        let docs = state.known.values();
        let docs: Vec<&Summary> = docs
            .filter(|known| known.changed_at > since)
            .map(|known| &known.summary)
            .collect();
        let removed = state.index.removed.iter();
        let removed: Vec<&String> = removed
            .filter(|(_, revision)| **revision > since)
            .map(|(id, _)| id)
            .collect();
        Ok(json!({
            "revision": state.index.revision,
            "now": at,
            "docs": docs,
            "removed": removed,
            "leases": state.index.leases,
        }))
    }

    /// Documents by id, with each run's history after the entry named in `after`.
    pub fn read(&self, ids: &[String], after: &BTreeMap<String, u64>) -> Answer {
        let mut open = self.open()?;
        let mut docs = Vec::new();
        let mut events = BTreeMap::new();
        let mut asked = HashSet::new();
        for id in ids.iter().filter(|id| asked.insert(*id)) {
            if !open.state().known.contains_key(id) {
                continue;
            }
            let Some(stored) = self.read_stored(id)? else {
                continue;
            };
            if let Some(after) = after.get(id) {
                events.insert(id, self.read_events(id, *after, stored.seq)?);
            }
            let mut doc = json!(stored.doc);
            doc["seq"] = stored.seq.into();
            docs.push(doc);
        }
        Ok(json!({
            "revision": open.state().index.revision,
            "now": (self.now)(),
            "docs": docs,
            "events": events,
        }))
    }

    /// Writes a document when `expected` is its current revision, or none for a new one, and adds
    /// events to its history. Otherwise answers with the current document.
    pub fn put(&self, input: Write) -> Answer {
        if !is_uuid(&input.id) {
            return Err("Invalid workflow id.".into());
        }
        let mut open = self.open()?;
        let current = open.current(&input.id)?;
        // A removed document stays removed: a schedule's slot names its run, and another computer's
        // late write of a deleted run must not bring it back.
        let removed = open.state().index.removed.contains_key(&input.id);
        let revision = current.as_ref().map(|current| current.doc.revision);
        let moved = revision != input.expected
            || current
                .as_ref()
                .is_some_and(|current| current.doc.kind != input.kind);
        if moved || removed && current.is_none() {
            return Ok(json!({"ok": false, "current": current.map(|current| current.doc)}));
        }
        let at = super::js::iso((self.now)());
        let changed_at = open.state().index.revision + 1;
        let seq = current.as_ref().map_or(0, |current| current.seq);
        let events: Vec<Event> = input
            .events
            .into_iter()
            .zip(seq + 1..)
            .map(|(event, seq)| Event {
                seq,
                at: event.at.unwrap_or_else(|| at.clone()),
                kind: event.kind,
                text: event.text,
                about: event.about,
            })
            .collect();
        let stored = Stored {
            doc: Doc {
                id: input.id.clone(),
                kind: input.kind,
                revision: revision.unwrap_or(0) + 1,
                updated_at: at,
                body: input.body,
            },
            changed_at,
            seq: seq + events.len() as u64,
        };
        if !events.is_empty() {
            self.append_events(&input.id, seq, events)?;
        }
        // The document's file commits the write.
        self.write(&doc_name(&input.id), &stored)?;
        let state = open.state();
        state.index.revision = changed_at;
        state.index.removed.remove(&input.id);
        state.remember(&stored);
        self.write("index.json", &state.index)?;
        Ok(done(changed_at, &stored))
    }

    pub fn remove(&self, id: &str, expected: u64) -> Answer {
        let mut open = self.open()?;
        let Some(current) = open.current(id)? else {
            return Ok(json!({"ok": false, "current": null}));
        };
        if current.doc.revision != expected {
            return Ok(json!({"ok": false, "current": current.doc}));
        }
        let state = open.state();
        let revision = state.index.revision + 1;
        state.index.revision = revision;
        state.index.removed.insert(id.into(), revision);
        state.index.leases.remove(id);
        self.write("index.json", &state.index)?;
        files::remove(&self.root, &doc_name(id))?;
        open.state().known.remove(id);
        for part in 0..=current.seq.saturating_sub(1) / EVENTS_PER_FILE {
            let _ = files::remove(&self.root, &events_name(id, part));
        }
        Ok(done(revision, &current))
    }

    /// Grants or renews the lease of the computer driving a run: when no one holds it, it lapsed,
    /// or `holder` holds it already. `release` gives it up.
    pub fn lease(&self, id: &str, holder: &str, ttl: i64, release: bool) -> Answer {
        if !is_uuid(id) || holder.is_empty() {
            return Err("Invalid lease request.".into());
        }
        let at = (self.now)();
        let mut open = self.open()?;
        let index = &mut open.state().index;
        let current = index.leases.get(id).cloned();
        let held = current.as_ref().is_some_and(|lease| lease.holder == holder);
        let answer = |granted: bool, index: &Index| {
            json!({
                "granted": granted,
                "lease": index.leases.get(id),
                "now": at,
                "revision": index.revision,
            })
        };
        if release {
            if held {
                index.leases.remove(id);
                index.revision += 1;
                self.write("index.json", index)?;
            }
            return Ok(answer(false, index));
        }
        if !held && current.is_some_and(|lease| lease.expires_at > at) {
            return Ok(answer(false, index));
        }
        let lease = Lease {
            holder: holder.into(),
            expires_at: at + ttl.max(1000),
        };
        index.leases.insert(id.into(), lease);
        // A new driver is news for everyone following the run; a renewal is not.
        if !held {
            index.revision += 1;
        }
        self.write("index.json", index)?;
        Ok(answer(true, index))
    }
}

fn done(revision: u64, stored: &Stored) -> Value {
    json!({
        "ok": true,
        "revision": revision,
        "doc": {"id": stored.doc.id, "revision": stored.doc.revision},
        "seq": stored.seq,
    })
}
fn doc_name(id: &str) -> String {
    format!("doc-{id}.json")
}
fn events_name(id: &str, part: u64) -> String {
    format!("events-{id}-{part}.json")
}

impl State {
    fn remember(&mut self, stored: &Stored) {
        self.known.insert(
            stored.doc.id.clone(),
            Known {
                summary: summarize(&stored.doc),
                changed_at: stored.changed_at,
            },
        );
    }
}

/// The store, read, while one operation has it.
struct Open<'a> {
    store: &'a Store,
    state: MutexGuard<'a, Option<State>>,
}
impl Open<'_> {
    fn state(&mut self) -> &mut State {
        self.state.get_or_insert_default()
    }
    /// The document as its file holds it.
    fn current(&mut self, id: &str) -> Result<Option<Stored>, String> {
        if self.state().known.contains_key(id) {
            self.store.read_stored(id)
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    const RUN: &str = "8f0c2a4e-1b2c-4d5e-8f90-1234567890ab";
    const OTHER: &str = "8f0c2a4e-1b2c-4d5e-8f90-1234567890ac";
    static NOW: AtomicI64 = AtomicI64::new(1_800_000_000_000);

    fn store(root: &std::path::Path) -> Store {
        Store::at(root.into(), || NOW.load(Ordering::SeqCst))
    }
    fn write(id: &str, expected: Option<u64>, title: &str, events: usize) -> Write {
        Write {
            id: id.into(),
            kind: DocKind::Run,
            expected,
            body: json!({"title": title, "status": "running", "agents": []}),
            events: (0..events)
                .map(|at| EventInput::new("step", format!("{title} {at}")).about("nodeId", "n"))
                .collect(),
        }
    }

    #[test]
    fn a_document_is_written_over_the_revision_it_names() {
        let root = tempfile::tempdir().unwrap();
        let store = store(root.path());
        let made = store.put(write(RUN, None, "One", 2)).unwrap();
        assert_eq!(
            (&made["ok"], &made["doc"]["revision"]),
            (&json!(true), &json!(1))
        );
        let lost = store.put(write(RUN, None, "Two", 0)).unwrap();
        assert_eq!(lost["current"]["body"]["title"], "One");
        assert_eq!(store.put(write(RUN, Some(1), "Two", 1)).unwrap()["seq"], 3);
        // Another start of the app reads it all from its files.
        let store = super::tests::store(root.path());
        let list = store.list(0).unwrap();
        assert_eq!(
            (&list["revision"], &list["docs"][0]["title"]),
            (&json!(2), &json!("Two"))
        );
        assert_eq!(store.list(2).unwrap()["docs"], json!([]));
        let after = BTreeMap::from([(RUN.to_string(), 1)]);
        let read = store
            .read(&[RUN.into(), RUN.into(), OTHER.into()], &after)
            .unwrap();
        assert_eq!(
            (
                list["docs"].as_array().unwrap().len(),
                &read["docs"][0]["seq"]
            ),
            (1, &json!(3))
        );
        let texts: Vec<&str> = read["events"][RUN]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, ["One 1", "Two 0"]);
        assert_eq!(read["events"][RUN][0]["nodeId"], "n");
    }

    #[test]
    fn a_history_takes_a_file_for_each_thousand_entries() {
        let root = tempfile::tempdir().unwrap();
        let store = store(root.path());
        store.put(write(RUN, None, "a", 998)).unwrap();
        store.put(write(RUN, Some(1), "b", 1005)).unwrap();
        let names = files::names(root.path()).unwrap();
        assert!(names.contains(&events_name(RUN, 2)) && !names.contains(&events_name(RUN, 3)));
        let after = BTreeMap::from([(RUN.to_string(), 997)]);
        let read = store.read(&[RUN.into()], &after).unwrap();
        let events = read["events"][RUN].as_array().unwrap();
        assert_eq!((events.len(), &events[0]["text"]), (1006, &json!("a 997")));
        assert_eq!(events[1005]["seq"], 2003);
    }

    #[test]
    fn a_removed_document_never_comes_back() {
        let root = tempfile::tempdir().unwrap();
        let store = store(root.path());
        store.put(write(RUN, None, "One", 1)).unwrap();
        assert_eq!(store.remove(RUN, 7).unwrap()["ok"], false);
        assert_eq!(store.remove(RUN, 1).unwrap()["ok"], true);
        assert_eq!(
            store.put(write(RUN, None, "Late", 0)).unwrap(),
            json!({"ok": false, "current": null})
        );
        assert_eq!(store.list(0).unwrap()["removed"], json!([RUN]));
        assert!(files::names(root.path()).unwrap() == ["index.json"]);
        assert!(store.put(write("x", None, "", 0)).is_err());
    }

    #[test]
    fn one_computer_at_a_time_holds_a_run() {
        let root = tempfile::tempdir().unwrap();
        let store = store(root.path());
        let lease = |holder: &str, release: bool| {
            store.lease(RUN, holder, 60_000, release).unwrap()["granted"] == true
        };
        assert!(lease("one", false) && lease("one", false) && !lease("two", false));
        let revision = |store: &Store| store.list(0).unwrap()["revision"].as_u64().unwrap();
        assert_eq!(revision(&store), 1);
        assert!(!lease("two", true) && !lease("two", false));
        assert!(!lease("one", true) && lease("two", false));
        assert_eq!(revision(&store), 3);
        // One that lapsed goes to whoever asks.
        NOW.fetch_add(61_000, Ordering::SeqCst);
        assert!(lease("one", false));
        assert_eq!(store.list(0).unwrap()["leases"][RUN]["holder"], "one");
    }
}
