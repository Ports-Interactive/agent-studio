//! The sync worker owns a Replica. Feed it explicit changes and poll from the background.
//! No poll ever waits for a user action, re-submits a provider command, or claims worker jobs.
use crate::{
    Binding, Error, Relay, Result, Revision,
    drafts::Drafts,
    images::message_hashes,
    light,
    merge::{self, Chat},
    metadata,
    transport::{Body, verify_id},
    wire,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
    time::Duration,
};
use web_time::Instant;

#[cfg(not(target_family = "wasm"))]
mod baseline;
mod checkpoint;
#[cfg(any(test, target_family = "wasm"))]
pub(crate) mod handoff;
#[cfg(not(target_family = "wasm"))]
pub use baseline::{Baseline, BaselineRead};
mod editor;
mod incremental;
pub use editor::EditorRow;
#[cfg(any(test, target_family = "wasm"))]
mod inline;
mod legacy;
#[cfg(target_family = "wasm")]
mod viewer;
mod visible;
pub use checkpoint::Checkpoint;
pub use visible::DisplaySource;

/// Updated records from a poll. Affected ids appear once, with their latest value.
/// A nonempty missing_images is a sync notice. The computer can still handle other work.
#[derive(Default)]
pub struct Changes {
    pub upsert: Vec<Arc<Value>>,
    /// Transient work for the displayed row, absent on all other rows.
    pub display: Option<Arc<Value>>,
    /// Sent only with a full body or its editor correction.
    pub display_source: Option<DisplaySource>,
    pub remove: Vec<String>,
    /// Prior rows for an asynchronous editor. These are in-memory pointers,
    /// never checkpointed or sent to the server.
    pub previous: BTreeMap<String, EditorRow>,
    pub meta: Option<Arc<Value>>,
    pub drafts: Vec<Value>,
    pub missing_images: Vec<String>,
    pub workflows: Option<u64>,
    /// There is another page to fetch or another patch ready for transmission.
    pub more: bool,
    /// A write lost a race. The new remote baseline will be merged on the next poll.
    pub retry: bool,
}

#[derive(Clone, Default)]
struct Row {
    /// Absent on first local publication.
    base: Option<Chat>,
    /// Absent on a pending local deletion.
    local: Option<Chat>,
    revision: Option<u64>,
}
#[derive(Default)]
struct Dirty {
    index: bool,
    rows: BTreeSet<String>,
}
impl Dirty {
    fn row(&mut self, id: &str) {
        self.index = true;
        self.rows.insert(id.into());
    }
}
#[derive(Default)]
struct Notices {
    work: Option<visible::Work>,
    correction: Option<String>,
    changed: BTreeSet<String>,
    previous: BTreeMap<String, EditorRow>,
    meta: bool,
    missing: BTreeSet<String>,
    workflows: Option<u64>,
    more: bool,
    retry: bool,
}

/// Locally saved edits waiting on the attachment store. These rows do not
/// prevent unrelated chats, other computers or relay jobs from progressing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageHold {
    /// Titles are for the Connections panel only, never diagnostics.
    pub titles: Vec<String>,
    pub queue: bool,
    pub old_relay: bool,
}
impl ImageHold {
    pub fn waiting(&self) -> bool {
        self.queue || !self.titles.is_empty()
    }
}

/// One verified private workspace. Keep one owner per replica and send it UI commands
/// in order. A clone of the associated Relay can independently send heartbeats and jobs.
pub struct Replica {
    binding: Binding,
    editor: Arc<()>,
    #[cfg(target_family = "wasm")]
    generation: String,
    #[cfg(target_family = "wasm")]
    cache_stamp: Option<String>,
    #[cfg(target_family = "wasm")]
    cache_origin: viewer::Pending,
    #[cfg(target_family = "wasm")]
    inline: BTreeSet<String>,
    base_meta: Arc<Value>,
    meta: Arc<Value>,
    meta_revision: Option<u64>,
    meta_dirty: bool,
    rows: BTreeMap<String, Row>,
    changed: BTreeSet<String>,
    revision: Option<u64>,
    remote_remaining: usize,
    held: ImageHold,
    fleet_conflict: bool,
    drafts: Drafts,
    unsaved: Dirty,
    notices: Notices,
    dead: merge::Interruptions,
    uploaded: HashSet<String>,
    light: bool,
    visible: Option<String>,
    pages: bool,
    legacy: bool,
    pace: BTreeMap<String, Instant>,
    delayed: BTreeMap<String, Instant>,
}

impl Replica {
    pub fn new(relay: &Relay) -> Self {
        let meta = Arc::new(wire::empty());
        let light = cfg!(target_family = "wasm") && relay.initial_revision().light == 1;
        Self {
            binding: relay.binding().clone(),
            editor: Arc::new(()),
            #[cfg(target_family = "wasm")]
            generation: relay.epoch().into(),
            #[cfg(target_family = "wasm")]
            cache_stamp: None,
            #[cfg(target_family = "wasm")]
            cache_origin: viewer::Pending::default(),
            #[cfg(target_family = "wasm")]
            inline: BTreeSet::new(),
            base_meta: meta.clone(),
            meta,
            meta_revision: None,
            meta_dirty: false,
            rows: BTreeMap::new(),
            changed: BTreeSet::new(),
            revision: None,
            remote_remaining: 0,
            held: ImageHold::default(),
            fleet_conflict: false,
            drafts: Drafts::default(),
            unsaved: Dirty::default(),
            notices: Notices::default(),
            dead: BTreeSet::new(),
            uploaded: HashSet::new(),
            light,
            visible: None,
            pages: light && relay.initial_revision().pages == 1,
            legacy: false,
            pace: BTreeMap::new(),
            delayed: BTreeMap::new(),
        }
    }
    fn guard(&self, relay: &Relay) -> Result<()> {
        relay.ensure_current()?;
        if relay.binding() != &self.binding {
            return Err(Error::Replaced);
        }
        #[cfg(target_family = "wasm")]
        if relay.epoch() != self.generation {
            return Err(Error::WorkspaceChanged);
        }
        Ok(())
    }
    pub fn binding(&self) -> &Binding {
        &self.binding
    }
    pub fn meta(&self) -> &Value {
        &self.meta
    }
    pub fn chats(&self) -> impl Iterator<Item = &Value> {
        self.rows.values().filter_map(|v| v.local.as_deref())
    }
    pub fn chat(&self, id: &str) -> Option<&Value> {
        self.rows.get(id)?.local.as_deref()
    }
    pub fn chat_handle(&self, id: &str) -> Option<Arc<Value>> {
        self.rows.get(id)?.local.clone()
    }
    pub fn revision(&self) -> Option<u64> {
        self.revision
    }
    pub fn pending(&self) -> bool {
        self.meta_dirty || !self.changed.is_empty()
    }
    pub fn pending_chat(&self, id: &str) -> bool {
        self.changed.contains(id)
    }
    pub fn pending_meta(&self) -> bool {
        self.meta_dirty
    }
    /// A chat edited on both sides counts once.
    pub fn remaining(&self) -> usize {
        self.changed.len() + self.remote_remaining
    }
    pub fn image_hold(&self) -> &ImageHold {
        &self.held
    }
    /// Only a three-way fleet conflict enables the destructive recovery path.
    /// A CAS collision, stale browser transaction or chat conflict never does.
    pub fn fleet_conflict(&self) -> bool {
        self.fleet_conflict
    }
    /// Installation-only fields never cross the wire. Compare the same
    /// projection used by set_meta when checking a local recovery request.
    pub fn matches_fleet(&self, meta: Value) -> Result<bool> {
        Ok(wire::meta(meta)?["fleet"] == self.meta["fleet"])
    }
    /// Messages whose saved work may be absent from the local light copy.
    /// Do not ask for work for a new reply that has never reached the server.
    pub fn kept_messages(&self, id: &str) -> Vec<String> {
        if !self.light {
            return Vec::new();
        }
        let Some(row) = self.rows.get(id) else {
            return Vec::new();
        };
        let (Some(base), Some(local)) = (&row.base, &row.local) else {
            return Vec::new();
        };
        light::kept_messages(base, local)
    }
    pub fn is_light(&self) -> bool {
        self.light
    }
    pub fn drafts(&self) -> impl Iterator<Item = &Value> {
        self.drafts.iter()
    }
    pub fn draft_file(&self) -> Value {
        self.drafts.file()
    }
    pub fn restore_drafts(&mut self, file: &Value) -> Result<()> {
        self.drafts.restore(file)
    }
    pub fn put_draft(&mut self, key: &str, text: &str, details: &Value) -> Result<()> {
        self.drafts.put(key, text, details)
    }
    /// Keep the editor's timestamp unless a remote edit already advanced the clock.
    pub fn edit_draft(
        &mut self,
        key: &str,
        text: &str,
        details: &Value,
        updated_at: u64,
    ) -> Result<()> {
        self.drafts.edit(key, text, details, Some(updated_at))
    }
    pub fn set_meta(&mut self, meta: Value) -> Result<()> {
        self.apply_meta(wire::meta(meta)?);
        Ok(())
    }
    /// Apply a save from an editor which may still be displaying the workspace
    /// from before the last poll. Return true if it needs the merged projection
    /// after its ordered receipt. Ordinary chat saves skip reading the baseline.
    pub fn publish_meta(
        &mut self,
        edited: Value,
        baseline: impl FnOnce() -> Option<Value>,
    ) -> Result<bool> {
        let edited = wire::meta(edited)?;
        if metadata::equal(&self.meta, &edited) {
            return Ok(false);
        }
        let Some(base) = baseline() else {
            self.apply_meta(edited);
            return Ok(false);
        };
        let base = wire::meta(base)?;
        if metadata::equal(&self.meta, &base) {
            self.apply_meta(edited);
            return Ok(false);
        }
        if metadata::equal(&edited, &base) {
            self.notices.meta = true;
            return Ok(true);
        }
        let (merged, conflict) = match metadata::merge(&base, &edited, &self.meta) {
            Ok(merged) => (merged, false),
            Err(Error::Conflict) => {
                // The same account was edited on both devices. Keep the local
                // fleet for explicit recovery, merge other shared fields and
                // require the server to be read against the original ancestor
                // again before any upload, including after a restart.
                let mut remote = self.meta.as_ref().clone();
                remote["fleet"] = base["fleet"].clone();
                let merged = metadata::merge(&base, &edited, &remote)?;
                Arc::make_mut(&mut self.base_meta)["fleet"] = base["fleet"].clone();
                self.meta_revision = None;
                self.note_revision(None);
                (merged, true)
            }
            Err(e) => return Err(e),
        };
        let echo = !metadata::equal(&edited, &merged);
        self.apply_meta(merged);
        if conflict {
            self.fleet_conflict = true;
            self.meta_dirty = true;
            self.unsaved.index = true;
        }
        self.notices.meta |= echo;
        Ok(echo)
    }
    fn apply_meta(&mut self, next: Value) {
        if next["fleet"] != self.meta["fleet"] {
            self.fleet_conflict = false;
        }
        if !metadata::equal(&self.meta, &next) {
            self.meta_dirty = !metadata::equal(&self.base_meta, &next);
            self.meta = if self.meta_dirty {
                Arc::new(next)
            } else {
                self.base_meta.clone()
            };
            self.unsaved.index = true;
        }
    }
    /// An explicit change publishes at the next poll, even during a large reply.
    pub fn put_chat(&mut self, chat: Value) -> Result<()> {
        self.write_chat(chat, false, None)
    }
    /// Publish an editor snapshot. A subscriber of a remote job may have
    /// ignored an incoming update while its live message index was in use.
    pub fn publish_chat(&mut self, chat: Value) -> Result<()> {
        self.write_chat(chat, true, None)
    }
    fn write_chat(&mut self, chat: Value, editor: bool, prior: Option<EditorRow>) -> Result<()> {
        let mut chat = wire::chat(chat)?;
        let id = wire::id(&chat)?.to_owned();
        let prior = if editor {
            self.before_edit(&id, prior)?
        } else {
            None
        };
        #[cfg(target_family = "wasm")]
        if (!editor || !self.rows.contains_key(&id)) && inline::present(&chat) {
            self.inline.insert(id.clone());
        }
        if self.light
            && let Some(base) = self.rows.get(&id).and_then(|row| row.base.as_deref())
        {
            light::light(&mut chat, Some(base), self.pages);
        }
        if let Some(before) = prior {
            return self.edit_after_poll(&id, before, merge::settle(Arc::new(chat)));
        }
        let next = if editor
            && let Some(existing) = self.chat(&id)
            && let Some(merged) = merge::preserve_successors(existing, &chat, &self.dead)
        {
            // Even an unchanged replica needs to send the full row back to
            // the editor after the local save receipt frees its live index.
            self.notices.changed.insert(id.clone());
            merged
        } else {
            merge::settle(Arc::new(chat))
        };
        self.delayed.remove(&id);
        self.edit(&id, Some(next))
    }
    /// A stream checkpoint can wait for its turn, unlike an end, question or explicit edit.
    /// Quiet updates (elapsed time alone) need at most one upload every fifteen seconds.
    pub fn put_stream(&mut self, chat: Value, quiet: bool) -> Result<()> {
        self.write_stream(chat, quiet, None)
    }
    fn write_stream(&mut self, chat: Value, quiet: bool, prior: Option<EditorRow>) -> Result<()> {
        let id = wire::id(&chat)?.to_owned();
        let pending = self.changed.contains(&id);
        let previous = self.delayed.get(&id).copied();
        self.write_chat(chat, true, prior)?;
        if self.changed.contains(&id) && (!pending || previous.is_some()) {
            let now = Instant::now();
            let paced = self.pace.get(&id).copied().unwrap_or(now);
            let due = if quiet {
                paced.max(now + Duration::from_secs(15))
            } else {
                paced
            };
            self.delayed
                .insert(id, previous.map_or(due, |then| then.min(due)));
        }
        Ok(())
    }
    pub fn delete_chat(&mut self, id: &str) -> Result<()> {
        verify_id(id)?;
        self.delayed.remove(id);
        self.edit(id, None)?;
        self.remove_draft(id)
    }
    fn edit(&mut self, id: &str, value: Option<Chat>) -> Result<()> {
        let row = self.rows.entry(id.into()).or_default();
        if value == row.local {
            if row.local.is_none() && row.base.is_none() {
                self.rows.remove(id);
            }
            return Ok(());
        }
        if row.base == value {
            self.changed.remove(id);
            row.local = row.base.clone();
            if row.base.is_none() {
                self.rows.remove(id);
            }
        } else {
            row.local = value;
            self.changed.insert(id.into());
        }
        self.unsaved.row(id);
        Ok(())
    }
    fn remove_draft(&mut self, id: &str) -> Result<()> {
        let key = format!("chat:{id}");
        if self.drafts.has(&key) {
            self.drafts.put(&key, "", &Value::Null)?;
        }
        Ok(())
    }
    /// The native caller has checked the local process feed. Only this host
    /// may correct a stale checkpoint and only after checking the job as well.
    #[cfg(not(target_family = "wasm"))]
    pub fn interrupted_here(&mut self, relay: &Relay, chat: &str, run: &str) -> Result<()> {
        self.guard(relay)?;
        verify_id(run)?;
        let conversation = self.chat(chat).ok_or(Error::InvalidId)?;
        let reply = wire::array(&conversation["messages"])
            .iter()
            .rev()
            .find(|m| m["runId"] == run && m["role"] == "assistant")
            .ok_or(Error::InvalidId)?;
        if reply["error"] != merge::INTERRUPTED
            || reply["status"] != "cancelled"
            || !self.owns_reply(relay, conversation, reply)
        {
            return Err(Error::WrongHost);
        }
        let key = merge::interruption_id(conversation, reply).ok_or(Error::InvalidId)?;
        self.dead.insert(key);
        Ok(())
    }

    #[cfg(not(target_family = "wasm"))]
    fn owns_reply(&self, relay: &Relay, chat: &Value, reply: &Value) -> bool {
        let fleet = &self.meta["fleet"];
        let target = match reply["settings"]["connectionId"].as_str() {
            Some(id) => crate::job_target(fleet, "models", &json!({"connectionId":id})),
            None => {
                let location = &chat["location"];
                let Some(env) = location["executionEnvironmentId"]
                    .as_str()
                    .or_else(|| location["environmentId"].as_str())
                else {
                    return false;
                };
                crate::execution_host(fleet, env)
            }
        };
        target.is_ok_and(|id| id == relay.environment())
    }

    /// Only ask about a job when an incoming chat actually contradicts a
    /// known local interruption. The steady-state poll stays revision-only.
    #[cfg(not(target_family = "wasm"))]
    async fn check_interruptions(&mut self, relay: &Relay, incoming: &Value) -> Result<()> {
        if self.dead.is_empty() {
            return Ok(());
        }
        for m in wire::array(&incoming["messages"])
            .iter()
            .rev()
            .filter(|m| m["role"] == "assistant")
            .take_while(|m| m["status"] == "running")
        {
            let Some(key) = merge::interruption_id(incoming, m) else {
                continue;
            };
            if !self.dead.contains(&key) {
                continue;
            }
            let absent = self.owns_reply(relay, incoming, m)
                && match relay.job(&key.2).await {
                    Ok(job) => {
                        job.method == "run"
                            && job.target == relay.environment()
                            && job.status.terminal()
                    }
                    Err(Error::Http(404)) => true,
                    Err(error) => return Err(error),
                };
            if !absent {
                self.dead.remove(&key);
            }
        }
        Ok(())
    }

    /// Hydrate one chat for display, fork or export. A full copy never becomes a viewer
    /// checkpoint by accident. Local edits made since the relay last saw it are preserved.
    pub async fn full_chat(&self, relay: &Relay, id: &str) -> Result<Arc<Value>> {
        self.guard(relay)?;
        let row = self.rows.get(id).ok_or(Error::InvalidId)?;
        let local = row.local.as_ref().ok_or(Error::InvalidId)?;
        if !self.light || row.base.is_none() {
            return Ok(local.clone());
        }
        let full = relay.read_chat(id).await?.ok_or(Error::Conflict)?;
        let mut value = local.as_ref().clone();
        light::restore(&mut value, &full);
        Ok(Arc::new(value))
    }

    /// Save the latest local state to IndexedDB immediately before trying the network.
    /// On native the owner persists its own checkpoint and draft file off the window thread.
    async fn before_network(&mut self, relay: &Relay) -> Result<()> {
        self.guard(relay)?;
        #[cfg(target_family = "wasm")]
        self.save(relay).await?;
        Ok(())
    }
    pub async fn flush_drafts(&mut self, relay: &Relay) -> Result<Vec<Value>> {
        self.before_network(relay).await?;
        let revision = relay.revision().await?;
        let result = self.drafts.exchange(relay, revision.drafts.as_ref()).await;
        self.before_network(relay).await?;
        result?;
        Ok(self.drafts.drain())
    }
    /// One revision probe, at most one page of incoming conversations and one outgoing
    /// patch. Call again promptly while Changes.more. Keep heartbeats on an independent task.
    pub async fn poll(&mut self, relay: &Relay) -> Result<Changes> {
        self.before_network(relay).await?;
        let revision = relay.revision().await?;
        if revision.images != 1 {
            // A formerly known image is not evidence that an older server
            // can accept a reference. Recheck every hash on its next upgrade.
            self.uploaded.clear();
        }
        if (self.light && revision.light != 1) || (self.pages && revision.pages != 1) {
            return Err(Error::Unsupported);
        }
        #[cfg(target_family = "wasm")]
        if revision.images == 1 && !self.inline.is_empty() {
            self.reference_photos(relay).await?;
        }
        self.notices.workflows = revision.workflows;
        self.notices.more = false;
        self.notices.retry = false;
        let drafts = self.drafts.exchange(relay, revision.drafts.as_ref()).await;
        self.guard(relay)?;
        let result = if self.revision == Some(revision.revision)
            && !self.meta_dirty
            && !self.changed.iter().any(|id| self.ready(id))
        {
            Ok(())
        } else if self.legacy {
            self.whole(relay, &revision).await
        } else {
            self.incremental(relay, &revision).await
        };
        self.before_network(relay).await?;
        result?;
        drafts?;
        Ok(self.drain_changes())
    }
    /// Includes partial progress after a failed upload. A retry never needs to synthesize
    /// removals by comparing two snapshots of the workspace.
    pub fn drain_changes(&mut self) -> Changes {
        let notifications = std::mem::take(&mut self.notices);
        let mut result = Changes {
            previous: notifications.previous,
            meta: notifications.meta.then(|| self.meta.clone()),
            drafts: self.drafts.drain(),
            missing_images: notifications.missing.into_iter().collect(),
            workflows: notifications.workflows,
            more: notifications.more,
            retry: notifications.retry,
            ..Changes::default()
        };
        let mut work = notifications.work;
        for id in notifications.changed {
            if let Some(chat) = self.chat_handle(&id) {
                if self.visible.as_ref() == Some(&id) {
                    if let Some(held) = work.take_if(|w| w.for_row(&chat)) {
                        result.display = Some(held.body());
                        result.display_source = self.display_source(&id);
                    } else if notifications.correction.as_ref() == Some(&id) {
                        result.display_source = self.display_source(&id);
                    }
                }
                result.upsert.push(chat);
            } else {
                result.remove.push(id);
            }
        }
        result
    }

    fn ready(&self, id: &str) -> bool {
        self.delayed.get(id).is_none_or(|at| *at <= Instant::now())
    }
    fn take_meta(&mut self, remote: Value, revision: Option<u64>) -> Result<()> {
        let mut remote = wire::meta(remote).map_err(|_| Error::InvalidResponse)?;
        let repair = metadata::reconcile_omissions(&self.base_meta, &mut remote, self.legacy);
        self.fleet_conflict = false;
        let merged = if self.meta_dirty || repair {
            Some(
                metadata::merge(&self.base_meta, &self.meta, &remote).inspect_err(|err| {
                    self.fleet_conflict = *err == Error::Conflict;
                })?,
            )
        } else {
            None
        };
        let base = Arc::new(remote);
        let next = match merged {
            Some(v) if !metadata::equal(&base, &v) => Arc::new(v),
            _ => base.clone(),
        };
        if !metadata::equal(&self.meta, &next) {
            self.notices.meta = true;
        }
        self.meta_dirty = !Arc::ptr_eq(&base, &next);
        self.base_meta = base;
        self.meta = next;
        self.meta_revision = revision;
        self.unsaved.index = true;
        Ok(())
    }
    async fn take_chat(
        &mut self,
        relay: &Relay,
        id: &str,
        remote: Option<Chat>,
        revision: Option<u64>,
    ) -> Result<()> {
        #[cfg(not(target_family = "wasm"))]
        if let Some(chat) = &remote {
            self.check_interruptions(relay, chat).await?;
        }
        #[cfg(target_family = "wasm")]
        let _ = relay;
        let row = self.rows.get(id);
        let local = row.and_then(|v| v.local.clone());
        let base = row.and_then(|v| v.base.clone());
        let received = self.light && !self.changed.contains(id);
        let result = if base.is_none() && local.is_none() {
            merge::Choice {
                original: remote.clone().map(merge::settle),
                copy: None,
            }
        } else {
            merge::choose(base, local.clone(), remote.clone(), received, &self.dead)
        };
        // A work-only change can have exactly the same Markdown projection.
        // It still needs to reach the open chat once.
        let display = self
            .notices
            .work
            .as_ref()
            .is_some_and(|w| remote.as_ref().is_some_and(|row| w.for_row(row)));
        if local != result.original || display {
            self.notices.project(&self.editor, id, local);
            if result.original.is_none() {
                self.remove_draft(id)?;
            }
        }
        let clean = remote == result.original;
        if clean {
            self.changed.remove(id);
        } else {
            self.changed.insert(id.into());
        }
        self.delayed.remove(id);
        self.unsaved.row(id);
        if remote.is_none() && result.original.is_none() {
            self.rows.remove(id);
            self.pace.remove(id);
        } else {
            self.rows.insert(
                id.into(),
                Row {
                    local: if clean {
                        remote.clone()
                    } else {
                        result.original
                    },
                    base: remote,
                    revision,
                },
            );
        }
        self.copy_conflict(result.copy)
    }
    fn note_revision(&mut self, revision: Option<u64>) {
        if self.revision != revision {
            self.unsaved.index = true;
            self.revision = revision;
        }
    }

    /// Image availability is per connection. Do not block unrelated chats when a computer
    /// holding the only copy of one attachment has not connected yet.
    async fn hold_images(
        &mut self,
        relay: &Relay,
        head: &Revision,
        ids: &[String],
        meta: bool,
    ) -> Result<Held> {
        let mut by_id = BTreeMap::new();
        let mut hashes = BTreeSet::new();
        for id in ids {
            let Some(chat) = self.chat(id) else { continue };
            let mut images = message_hashes(&chat["messages"]);
            images.extend(message_hashes(&chat["rewind"]["removed"]));
            hashes.extend(images.iter().copied());
            if !images.is_empty() {
                by_id.insert(id.clone(), images);
            }
        }
        let queue = if meta {
            message_hashes(&self.meta["queuedMessages"])
        } else {
            BTreeSet::new()
        };
        hashes.extend(queue.iter().copied());
        let check: Vec<_> = hashes
            .into_iter()
            .filter(|hash| !self.uploaded.contains(*hash))
            .collect();
        let missing: BTreeSet<String> = if head.images == 1 {
            relay.missing_images(&check).await?.into_iter().collect()
        } else {
            check.iter().map(|s| s.to_string()).collect()
        };
        let held = |hashes: &BTreeSet<&str>| hashes.iter().any(|hash| missing.contains(*hash));
        let chats: BTreeSet<String> = by_id
            .into_iter()
            .filter_map(|(id, v)| held(&v).then_some(id))
            .collect();
        let meta = held(&queue);
        let known: Vec<_> = check
            .into_iter()
            .filter(|s| !missing.contains(*s))
            .map(str::to_owned)
            .collect();
        self.uploaded.extend(known);
        self.notices.missing = missing;
        self.held = ImageHold {
            titles: chats
                .iter()
                .filter_map(|id| self.chat(id))
                .map(|v| v["title"].as_str().unwrap_or("Conversation").to_owned())
                .collect(),
            queue: meta,
            old_relay: head.images != 1 && (!chats.is_empty() || meta),
        };
        Ok(Held { chats, meta })
    }
}

struct Held {
    chats: BTreeSet<String>,
    meta: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    instance_id: String,
    workspace_id: Option<String>,
    revision: u64,
    meta_revision: u64,
    chats: BTreeMap<String, u64>,
}
impl Manifest {
    async fn check(&self, relay: &Relay) -> Result<()> {
        relay
            .verify_binding(&self.instance_id, self.workspace_id.as_deref())
            .await?;
        if self.meta_revision > self.revision
            || self
                .chats
                .iter()
                .any(|(id, rev)| *rev > self.revision || verify_id(id).is_err())
        {
            return Err(Error::InvalidResponse);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    instance_id: String,
    workspace_id: Option<String>,
    revision: u64,
    meta_revision: u64,
    chat_revisions: BTreeMap<String, u64>,
    chats: Vec<Value>,
    #[serde(default)]
    rest: Vec<String>,
}
impl Page {
    async fn checked(
        self,
        relay: &Relay,
        ids: &[String],
    ) -> Result<(Manifest, BTreeMap<String, Chat>)> {
        let manifest = Manifest {
            instance_id: self.instance_id,
            workspace_id: self.workspace_id,
            revision: self.revision,
            meta_revision: self.meta_revision,
            chats: self.chat_revisions,
        };
        manifest.check(relay).await?;
        let mut expected: BTreeSet<_> = ids
            .iter()
            .filter(|id| manifest.chats.contains_key(*id))
            .map(String::as_str)
            .collect();
        let mut chats = BTreeMap::new();
        for value in self.chats {
            let chat = wire::chat(value).map_err(|_| Error::InvalidResponse)?;
            let id = wire::id(&chat)?;
            if !expected.remove(id) {
                return Err(Error::InvalidResponse);
            }
            chats.insert(id.into(), Arc::new(chat));
        }
        if chats.is_empty() && !self.rest.is_empty() {
            return Err(Error::InvalidResponse);
        }
        for id in self.rest {
            if !expected.remove(id.as_str()) {
                return Err(Error::InvalidResponse);
            }
        }
        if !expected.is_empty() {
            return Err(Error::InvalidResponse);
        }
        Ok((manifest, chats))
    }
}
impl Relay {
    /// Read one complete conversation without changing sync state.
    pub async fn read_chat(&self, id: &str) -> Result<Option<Value>> {
        verify_id(id)?;
        let ids = [id.to_owned()];
        let page: Page = self
            .post("v1/state/chats", &json!({"ids":ids,"full":ids}))
            .await?;
        let (_, mut chats) = page.checked(self, &ids).await?;
        Ok(chats.remove(id).map(Arc::unwrap_or_clone))
    }
}
