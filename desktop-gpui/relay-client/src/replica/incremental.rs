use super::*;
use std::cmp::Reverse;

// Batch goal, never a refusal. A single bigger conversation is sent on its own.
const PATCH_TARGET: usize = 48_000_000;
#[derive(Deserialize)]
struct Settings {
    #[serde(flatten)]
    manifest: Manifest,
    meta: Value,
}

struct Patch {
    body: Vec<u8>,
    rows: Vec<(String, usize)>,
    meta: bool,
    more: bool,
}
fn append(body: &mut Vec<u8>, v: &impl serde::Serialize) -> Result<()> {
    serde_json::to_writer(body, v).map_err(|_| Error::InvalidRequest)
}
impl Patch {
    fn build(
        replica: &Replica,
        revision: u64,
        meta: bool,
        ids: &[String],
        held: &Held,
        target: usize,
    ) -> Result<Option<Self>> {
        let meta = meta && !held.meta;
        let mut rows = Vec::new();
        let mut body = format!("{{\"revision\":{revision}").into_bytes();
        if meta {
            body.extend_from_slice(b",\"meta\":");
            append(&mut body, &replica.meta)?;
        }
        body.extend_from_slice(b",\"upsert\":[");
        let mut removed = Vec::new();
        let mut comma = false;
        let mut more = false;
        for id in ids.iter().filter(|id| !held.chats.contains(*id)) {
            let start = body.len();
            let chat = replica.chat(id);
            if let Some(chat) = chat {
                if comma {
                    body.push(b',');
                }
                append(&mut body, &chat)?;
            }
            // Include the JSON ids of removals in the target. A large metadata document
            // likewise goes out first and yields to the remaining rows on the next poll.
            if (meta || !rows.is_empty())
                && body
                    .len()
                    .saturating_add(39 * (removed.len() + usize::from(chat.is_none())))
                    > target
            {
                body.truncate(start);
                more = true;
                break;
            }
            if chat.is_none() {
                removed.push(id);
            } else {
                comma = true;
            }
            rows.push((id.clone(), body.len() - start));
        }
        if rows.is_empty() && !meta {
            return Ok(None);
        }
        body.extend_from_slice(b"],\"remove\":");
        append(&mut body, &removed)?;
        body.push(b'}');
        Ok(Some(Self {
            body,
            rows,
            meta,
            more,
        }))
    }
}

impl Replica {
    /// Read the relay's current fleet without accepting it as the new common
    /// ancestor. The caller backs up local data first and saves the reviewed
    /// fleet through the usual publishing path. A subsequent competing edit
    /// must go through three-way merging again.
    pub async fn recovery_fleet(&self, relay: &Relay) -> Result<Value> {
        self.guard(relay)?;
        if !self.fleet_conflict {
            return Err(Error::Conflict);
        }
        let remote = match relay.get::<Settings>("v1/state/meta").await {
            Ok(response) => {
                response.manifest.check(relay).await?;
                response.meta
            }
            Err(Error::Http(404)) => legacy::workspace(relay).await?,
            Err(error) => return Err(error),
        };
        self.guard(relay)?;
        let mut meta = wire::meta(remote).map_err(|_| Error::InvalidResponse)?;
        Ok(meta["fleet"].take())
    }
    fn changed_there(&self, m: &Manifest, id: &str) -> bool {
        let row = self.rows.get(id);
        match m.chats.get(id) {
            Some(revision) => row.is_none_or(|r| r.revision != Some(*revision) || r.base.is_none()),
            None => row.is_some_and(|r| r.base.is_some()),
        }
    }
    fn revision_if_complete(&mut self, m: &Manifest) {
        // Count pending downloads only on manifest changes. Unchanged polls
        // still transfer just the revision and never walk the workspace.
        let mut outstanding = self.meta_revision != Some(m.meta_revision);
        let mut remaining = 0;
        for id in m.chats.keys().filter(|id| self.changed_there(m, id)).chain(
            self.rows.iter().filter_map(|(id, row)| {
                (row.base.is_some() && !m.chats.contains_key(id)).then_some(id)
            }),
        ) {
            outstanding = true;
            remaining += usize::from(!self.changed.contains(id));
        }
        self.remote_remaining = remaining;
        self.notices.more |= outstanding;
        self.note_revision((!outstanding).then_some(m.revision));
    }
    pub(super) fn received_upload(
        &mut self,
        id: &str,
        revision: Option<u64>,
        bytes: usize,
        took: Duration,
    ) {
        self.changed.remove(id);
        self.delayed.remove(id);
        let row = self.rows.get_mut(id).unwrap();
        if let Some(chat) = &mut row.local {
            if self.light {
                light::light(Arc::make_mut(chat), None, self.pages);
            }
            row.base = Some(chat.clone());
            row.revision = revision;
            // Let a long streaming upload spend at most a third of the time sending, and
            // approximately half a megabyte per second. Explicit changes always go immediately.
            let interval = Duration::from_secs_f64(bytes as f64 / 512_000.0);
            let rest = interval.saturating_sub(took).max(took.saturating_mul(2));
            if let Some(due) = Instant::now().checked_add(rest) {
                self.pace.insert(id.into(), due);
            }
        } else {
            self.rows.remove(id);
            self.pace.remove(id);
        }
        self.unsaved.row(id);
    }
    pub(super) async fn incremental(&mut self, relay: &Relay, head: &Revision) -> Result<()> {
        let mut manifest: Manifest = match relay.get("v1/state/manifest").await {
            Err(Error::Http(404)) if !self.light => {
                self.legacy = true;
                return self.whole(relay, head).await;
            }
            Err(Error::Http(404)) => return Err(Error::Unsupported),
            manifest => manifest?,
        };
        manifest.check(relay).await?;
        if self.meta_revision != Some(manifest.meta_revision) {
            let response: Settings = relay.get("v1/state/meta").await?;
            response.manifest.check(relay).await?;
            manifest = response.manifest;
            self.take_meta(response.meta, Some(manifest.meta_revision))?;
        }
        let mut ids: Vec<_> = manifest
            .chats
            .keys()
            .filter(|id| self.changed_there(&manifest, id))
            .cloned()
            .collect();
        ids.sort_by_key(|id| (!self.changed.contains(id), Reverse(manifest.chats[id])));
        if !ids.is_empty() {
            let page: Page = relay
                .post(
                    "v1/state/chats",
                    &json!({"ids":ids,"light":self.light,"pages":self.pages}),
                )
                .await?;
            let (latest, chats) = page.checked(relay, &ids).await?;
            manifest = latest;
            for (id, chat) in chats {
                #[cfg(target_family = "wasm")]
                if head.images != 1 && inline::present(&chat) {
                    self.inline.insert(id.clone());
                }
                self.take_chat(relay, &id, Some(chat), Some(manifest.chats[&id]))
                    .await?;
            }
        }
        let removed: Vec<_> = self
            .rows
            .iter()
            .filter(|(id, row)| row.base.is_some() && !manifest.chats.contains_key(*id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in removed {
            self.take_chat(relay, &id, None, None).await?;
        }
        // Do not publish a change based on a conversation still waiting on another page.
        // A manifest returned after the metadata read may also carry a newer meta revision.
        let meta = self.meta_dirty && self.meta_revision == Some(manifest.meta_revision);
        let ids: Vec<_> = self
            .changed
            .iter()
            .filter(|id| self.ready(id) && !self.changed_there(&manifest, id))
            .cloned()
            .collect();
        self.revision_if_complete(&manifest);
        let held = self.hold_images(relay, head, &ids, meta).await?;
        let Some(patch) = Patch::build(self, manifest.revision, meta, &ids, &held, PATCH_TARGET)?
        else {
            return Ok(());
        };
        let started = Instant::now();
        let response = relay
            .request("POST", "v1/state/patch", Body::Json(patch.body))
            .await?;
        if response.status == 409 {
            let newer: Manifest = response.json()?;
            newer.check(relay).await?;
            self.notices.retry = true;
            self.notices.more = true;
            self.note_revision(None);
            return Ok(());
        }
        let saved: Manifest = response.checked()?.json()?;
        saved.check(relay).await?;
        if saved.revision <= manifest.revision
            || patch
                .rows
                .iter()
                .any(|(id, _)| self.chat(id).is_some() != saved.chats.contains_key(id))
        {
            return Err(Error::InvalidResponse);
        }
        let elapsed = started.elapsed();
        for (id, bytes) in patch.rows {
            self.received_upload(&id, saved.chats.get(&id).copied(), bytes, elapsed);
        }
        if patch.meta {
            self.base_meta = self.meta.clone();
            self.meta_dirty = false;
            self.meta_revision = Some(saved.meta_revision);
            self.unsaved.index = true;
        }
        self.notices.more = patch.more;
        self.revision_if_complete(&saved);
        Ok(())
    }
}
