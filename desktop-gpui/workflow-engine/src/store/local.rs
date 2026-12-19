//! The 1.x workflow directory. The index commits removal and lease changes. The document
//! commits its own change and its event cursor, so a crashed append can be safely retried.
use super::*;
use crate::summarize;
use serde_json::json;
use std::collections::HashSet;
use studio_domain::{iso, millis};
use studio_host::{Client, Reply};

pub(crate) async fn host_call(
    client: &Client,
    command: &str,
    args: Value,
) -> Result<Value, String> {
    let result = client.request(command, args);
    tokio::task::spawn_blocking(move || {
        while let Ok(reply) = result.recv() {
            if let Reply::Done(out) = reply {
                return out;
            }
        }
        Err("The native host stopped.".to_string())
    })
    .await
    .map_err(|_| "The native request failed.".to_string())?
}
pub(crate) async fn read_file(client: &Client, name: &str) -> Result<Option<String>, String> {
    match host_call(client, "workflow_file_read", json!({"name":name})).await? {
        Value::String(text) => Ok(Some(text)),
        Value::Null => Ok(None),
        _ => Err("Cannot read workflow file.".into()),
    }
}
pub(crate) async fn write_file<T: Serialize + ?Sized>(
    client: &Client,
    name: &str,
    item: &T,
) -> Result<(), String> {
    let data = serde_json::to_string(item).map_err(|_| "Cannot encode workflow file.")?;
    let mut args = json!({"name":name});
    args["text"] = Value::String(data);
    host_call(client, "workflow_file_write", args).await?;
    Ok(())
}
async fn remove_file(client: &Client, name: &str) -> Result<(), String> {
    host_call(client, "workflow_file_remove", json!({"name":name})).await?;
    Ok(())
}
fn doc_name(id: &str) -> String {
    format!("doc-{id}.json")
}
fn event_name(id: &str, part: u64) -> String {
    format!("events-{id}-{part}.json")
}
#[derive(Clone, Serialize, Deserialize)]
struct Index {
    version: u64,
    revision: u64,
    #[serde(default)]
    removed: BTreeMap<String, u64>,
    #[serde(default)]
    leases: BTreeMap<String, Lease>,
}
struct Stored {
    doc: WorkflowDoc,
    changed_at: u64,
    seq: u64,
}
#[derive(Clone)]
struct Entry {
    changed_at: u64,
    summary: WorkflowSummary,
}
#[derive(Clone)]
pub(super) struct Local {
    client: Client,
    environment_id: String,
    index: Index,
    entries: BTreeMap<String, Entry>,
}
fn invalid_file() -> String {
    "A workflow file is unreadable. It was left in place.".into()
}
fn next(n: u64) -> Result<u64, String> {
    n.checked_add(1)
        .ok_or_else(|| "Invalid workflow revision.".into())
}
impl Local {
    pub(super) async fn open(client: Client, environment_id: String) -> Result<Self, String> {
        let index = match read_file(&client, "index.json").await? {
            Some(data) => serde_json::from_str(&data)
                .map_err(|_| "The workflow store index is unreadable.")?,
            None => Index {
                version: 1,
                revision: 0,
                removed: BTreeMap::new(),
                leases: BTreeMap::new(),
            },
        };
        if index.version != 1 {
            return Err("Unsupported workflow store version.".into());
        }
        let names: Vec<String> =
            studio_domain::decode(host_call(&client, "workflow_file_names", json!({})).await?)?;
        let mut local = Self {
            index,
            client,
            environment_id,
            entries: BTreeMap::new(),
        };
        for name in names {
            let Some(id) = name
                .strip_prefix("doc-")
                .and_then(|n| n.strip_suffix(".json"))
                .filter(|id| uuid(id))
            else {
                continue;
            };
            // A crash between writing the tombstone and cleaning up the old files must
            // never resurrect a deleted run.
            if local.index.removed.contains_key(id) {
                continue;
            }
            if let Some(stored) = local.stored(id).await? {
                local.remember(&stored);
            }
        }
        Ok(local)
    }
    fn remember(&mut self, stored: &Stored) {
        self.index.revision = self.index.revision.max(stored.changed_at);
        self.entries.insert(
            stored.doc.id.clone(),
            Entry {
                changed_at: stored.changed_at,
                summary: summarize(&stored.doc),
            },
        );
    }
    async fn stored(&self, id: &str) -> Result<Option<Stored>, String> {
        if self.index.removed.contains_key(id) {
            return Ok(None);
        }
        let Some(text) = read_file(&self.client, &doc_name(id)).await? else {
            return Ok(None);
        };
        let record: super::wire::Record =
            serde_json::from_str(&text).map_err(|_| invalid_file())?;
        let item = Stored {
            changed_at: record.changed_at.ok_or_else(invalid_file)?,
            seq: record.seq.unwrap_or_default(),
            doc: record.document(),
        };
        if item.doc.id != id || !item.doc.valid() {
            return Err(invalid_file());
        }
        Ok(Some(item))
    }
    async fn part(&self, id: &str, part: u64) -> Result<Vec<WorkflowEvent>, String> {
        match read_file(&self.client, &event_name(id, part)).await? {
            None => Ok(Vec::new()),
            Some(text) => serde_json::from_str(&text).map_err(|_| invalid_file()),
        }
    }
    async fn events(&self, id: &str, after: u64, seq: u64) -> Result<Vec<WorkflowEvent>, String> {
        let mut events = Vec::new();
        if after < seq {
            for part in (after / EVENTS_PER_FILE)..=((seq - 1) / EVENTS_PER_FILE) {
                events.extend(
                    self.part(id, part)
                        .await?
                        .into_iter()
                        .filter(|e| e.seq > after && e.seq <= seq),
                );
            }
            events.sort_by_key(|e| e.seq);
        }
        Ok(events)
    }
    async fn append(
        &self,
        id: &str,
        from: u64,
        mut events: &[WorkflowEvent],
    ) -> Result<u64, String> {
        let mut seq = from;
        while !events.is_empty() {
            let part = seq / EVENTS_PER_FILE;
            let room = (EVENTS_PER_FILE - (seq % EVENTS_PER_FILE)) as usize;
            let (batch, rest) = events.split_at(room.min(events.len()));
            events = rest;
            let mut page = if room == EVENTS_PER_FILE as usize {
                Vec::new()
            } else {
                self.part(id, part).await?
            };
            page.retain(|e| e.seq <= from);
            for event in batch {
                seq = next(seq)?;
                page.push(WorkflowEvent {
                    seq,
                    ..event.clone()
                });
            }
            write_file(&self.client, &event_name(id, part), &page).await?;
        }
        Ok(seq)
    }
    pub(super) fn list(&mut self, since: u64) -> ListResult {
        let now = millis();
        self.index
            .leases
            .retain(|_, lease| lease.expires_at > now.saturating_sub(86_400_000));
        ListResult {
            revision: self.index.revision,
            now,
            docs: self
                .entries
                .values()
                .filter(|e| e.changed_at > since)
                .map(|e| e.summary.clone())
                .collect(),
            removed: self
                .index
                .removed
                .iter()
                .filter(|(_, rev)| **rev > since)
                .map(|(id, _)| id.clone())
                .collect(),
            leases: self.index.leases.clone(),
        }
    }
    pub(super) async fn read(
        &self,
        ids: &[String],
        after: &BTreeMap<String, u64>,
    ) -> Result<ReadResult, String> {
        let mut seen = HashSet::new();
        let mut docs = Vec::new();
        let mut events = BTreeMap::new();
        for id in ids {
            if !seen.insert(id) || !self.entries.contains_key(id) {
                continue;
            }
            if let Some(stored) = self.stored(id).await? {
                if let Some(cursor) = after.get(id) {
                    events.insert(id.clone(), self.events(id, *cursor, stored.seq).await?);
                }
                docs.push(ReadDoc {
                    doc: stored.doc,
                    seq: stored.seq,
                });
            }
        }
        Ok(ReadResult {
            revision: self.index.revision,
            now: millis(),
            docs,
            events,
        })
    }
    pub(super) async fn put(
        &mut self,
        id: &str,
        kind: &str,
        expected: Option<u64>,
        body: &Value,
        events: &[WorkflowEvent],
    ) -> Result<PutResult, String> {
        if self.index.removed.contains_key(id) {
            return Ok(PutResult::Conflict(None));
        }
        let current = self.stored(id).await?;
        if current.as_ref().map(|s| s.doc.revision) != expected
            || current.as_ref().is_some_and(|s| s.doc.kind != kind)
        {
            return Ok(PutResult::Conflict(current.map(|s| s.doc)));
        }
        let revision = next(self.index.revision)?;
        let updated_at = iso(millis());
        let doc_revision = next(expected.unwrap_or_default())?;
        let seq = self
            .append(id, current.as_ref().map_or(0, |s| s.seq), events)
            .await?;
        let stored = Stored {
            doc: WorkflowDoc {
                id: id.into(),
                kind: kind.into(),
                revision: doc_revision,
                updated_at,
                body: crate::tree::copy(body),
            },
            changed_at: revision,
            seq,
        };
        write_file(
            &self.client,
            &doc_name(id),
            &super::wire::Snapshot::new(&stored.doc, revision, seq),
        )
        .await?;
        self.remember(&stored);
        write_file(&self.client, "index.json", &self.index).await?;
        Ok(PutResult::Written {
            revision,
            doc: Written {
                id: id.into(),
                revision: doc_revision,
            },
            seq,
        })
    }
    pub(super) async fn remove(&mut self, id: &str, expected: u64) -> Result<PutResult, String> {
        let Some(current) = self.stored(id).await? else {
            return Ok(PutResult::Conflict(None));
        };
        if current.doc.revision != expected {
            return Ok(PutResult::Conflict(Some(current.doc)));
        }
        let revision = next(self.index.revision)?;
        let mut index = self.index.clone();
        index.revision = revision;
        index.removed.insert(id.into(), revision);
        index.leases.remove(id);
        write_file(&self.client, "index.json", &index).await?;
        self.index = index;
        self.entries.remove(id);
        remove_file(&self.client, &doc_name(id)).await?;
        for part in 0..=current.seq.saturating_sub(1) / EVENTS_PER_FILE {
            remove_file(&self.client, &event_name(id, part)).await?;
        }
        Ok(PutResult::Written {
            revision,
            doc: Written {
                id: id.into(),
                revision: expected,
            },
            seq: current.seq,
        })
    }
    pub(super) async fn lease(
        &mut self,
        id: &str,
        ttl_ms: u64,
        release: bool,
    ) -> Result<LeaseResult, String> {
        let now = millis();
        let current = self.index.leases.get(id);
        let own = current.is_some_and(|l| l.holder == self.environment_id);
        if !own && (release || current.is_some_and(|l| l.expires_at > now)) {
            return Ok(LeaseResult {
                granted: false,
                lease: current.cloned(),
                now,
                revision: self.index.revision,
            });
        }
        let mut index = self.index.clone();
        if release {
            index.leases.remove(id);
        } else {
            index.leases.insert(
                id.into(),
                Lease {
                    holder: self.environment_id.clone(),
                    expires_at: now.saturating_add(ttl_ms.max(1000)),
                },
            );
        }
        if release || !own {
            index.revision = next(index.revision)?;
        }
        write_file(&self.client, "index.json", &index).await?;
        self.index = index;
        Ok(LeaseResult {
            granted: !release,
            lease: self.index.leases.get(id).cloned(),
            now,
            revision: self.index.revision,
        })
    }
}
