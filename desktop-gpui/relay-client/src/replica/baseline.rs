//! The 1.x desktop's sync_state file contains the common ancestor, not a second
//! working copy. Read and write it in independent batches via the host.
use super::*;

pub struct Baseline {
    pub value: Value,
    pub order: Vec<String>,
    pub upsert: Vec<Arc<Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Revisions {
    revision: u64,
    meta_revision: u64,
    chats: BTreeMap<String, u64>,
}

pub struct BaselineRead {
    replica: Replica,
    revisions: Option<Revisions>,
}

impl BaselineRead {
    /// Accept a 1.x whole checkpoint or its opened rest. Older checkpoints do not
    /// have a workspace id. The host has already verified their installation binding.
    pub fn open(relay: &Relay, mut checkpoint: Value) -> Result<Self> {
        relay.ensure_current()?;
        let binding = relay.binding();
        if checkpoint["url"] != binding.origin
            || checkpoint["instanceId"] != binding.instance_id
            || checkpoint
                .get("workspaceId")
                .is_some_and(|id| *id != binding.workspace_id)
        {
            return Err(Error::Replaced);
        }
        let revisions = checkpoint
            .get_mut("revisions")
            .map(Value::take)
            .and_then(|data| serde_json::from_value::<Revisions>(data).ok());
        let mut meta = checkpoint["base"].take();
        let chats = meta
            .as_object_mut()
            .ok_or(Error::Storage)?
            .remove("conversations");
        let mut replica = Replica::new(relay);
        replica.base_meta = Arc::new(wire::meta(meta).map_err(|_| Error::Storage)?);
        replica.meta = replica.base_meta.clone();
        replica.meta_revision = revisions.as_ref().map(|r| r.meta_revision);
        let mut read = Self { replica, revisions };
        if let Some(chats) = chats {
            let Value::Array(chats) = chats else {
                return Err(Error::Storage);
            };
            for chat in chats {
                read.row(chat)?;
            }
        }
        Ok(read)
    }

    /// Called incrementally. A duplicate id or invalid row invalidates the read.
    pub fn row(&mut self, chat: Value) -> Result<()> {
        let chat = Arc::new(wire::chat(chat).map_err(|_| Error::Storage)?);
        let id = wire::id(&chat)?.to_owned();
        let revision = self.revisions.as_mut().and_then(|r| r.chats.remove(&id));
        let row = Row {
            base: Some(chat.clone()),
            local: Some(chat),
            revision,
        };
        if self.replica.rows.insert(id, row).is_some() {
            return Err(Error::Storage);
        }
        Ok(())
    }
    pub fn finish(mut self, relay: &Relay) -> Result<Replica> {
        self.replica.guard(relay)?;
        if let Some(r) = self.revisions
            && r.chats.is_empty()
            && r.revision >= r.meta_revision
            && self
                .replica
                .rows
                .values()
                .all(|row| row.revision.is_some_and(|n| n <= r.revision))
        {
            self.replica.revision = Some(r.revision);
        }
        Ok(self.replica)
    }
}

impl Replica {
    /// Only the common ancestor reaches the v1 checkpoint. Local work and drafts have
    /// their own files. No checkpoint may get ahead of the durable local working copy.
    pub fn baseline(&self, full: bool) -> Option<Baseline> {
        if !full && !self.unsaved.index {
            return None;
        }
        let mut value = serde_json::to_value(&self.binding).expect("string-only binding");
        value["base"] = self.base_meta.as_ref().clone();
        let mut order = Vec::new();
        let mut revisions = BTreeMap::new();
        let mut upsert = Vec::new();
        for (id, row) in &self.rows {
            if let Some(base) = &row.base {
                order.push(id.clone());
                if let Some(r) = row.revision {
                    revisions.insert(id, r);
                }
                if full || self.unsaved.rows.contains(id) {
                    upsert.push(base.clone());
                }
            }
        }
        if let Some(meta) = self.meta_revision {
            value["revisions"] = json!({"revision":self.revision.unwrap_or(0),"metaRevision":meta,"chats":revisions});
        }
        Some(Baseline {
            value,
            order,
            upsert,
        })
    }
    /// Only call after save_sync_state succeeded and before applying another edit.
    pub fn baseline_saved(&mut self) {
        self.saved();
    }
}
