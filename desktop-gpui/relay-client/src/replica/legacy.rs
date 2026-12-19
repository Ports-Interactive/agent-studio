//! Compatibility for a relay that predates per-chat manifests. Never selected by a light
//! Viewer, even if the relay temporarily loses one of its routes.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    instance_id: String,
    workspace_id: Option<String>,
    revision: u64,
    meta_revision: Option<u64>,
    chat_revisions: Option<BTreeMap<String, u64>>,
    workspace: Value,
}

pub(super) async fn workspace(relay: &Relay) -> Result<Value> {
    let state: State = relay.get("v1/state").await?;
    state.check(relay)?;
    Ok(state.workspace)
}
impl State {
    fn check(&self, relay: &Relay) -> Result<()> {
        relay.verify_instance(&self.instance_id)?;
        if self
            .workspace_id
            .as_deref()
            .is_some_and(|id| id != relay.binding().workspace_id)
        {
            return Err(Error::WorkspaceChanged);
        }
        Ok(())
    }
    fn apply(mut self, replica: &mut Replica) -> Result<()> {
        let Some(Value::Array(list)) = self
            .workspace
            .as_object_mut()
            .and_then(|v| v.remove("conversations"))
        else {
            return Err(Error::InvalidResponse);
        };
        let mut rows = BTreeMap::new();
        for item in list {
            let chat = wire::chat(item).map_err(|_| Error::InvalidResponse)?;
            if rows
                .insert(wire::id(&chat)?.to_owned(), Arc::new(chat))
                .is_some()
            {
                return Err(Error::InvalidResponse);
            }
        }
        replica.take_meta(self.workspace, self.meta_revision)?;
        let removed: Vec<_> = replica
            .rows
            .iter()
            .filter_map(|(id, row)| {
                (row.base.is_some() && !rows.contains_key(id)).then_some(id.clone())
            })
            .collect();
        for id in removed {
            replica.take_chat(&id, None, None)?;
        }
        for (id, chat) in rows {
            let revision = self
                .chat_revisions
                .as_ref()
                .and_then(|map| map.get(&id))
                .copied();
            replica.take_chat(&id, Some(chat), revision)?;
        }
        replica.note_revision(Some(self.revision));
        Ok(())
    }
}

impl Replica {
    pub(super) async fn whole(&mut self, relay: &Relay, head: &Revision) -> Result<()> {
        if self.light {
            return Err(Error::Unsupported);
        }
        if self.revision != Some(head.revision) {
            let state: State = relay.get("v1/state").await?;
            state.check(relay)?;
            state.apply(self)?;
        }
        if !self.pending() {
            self.held = ImageHold::default();
            return Ok(());
        }
        let ids: Vec<_> = self.changed.iter().cloned().collect();
        let held = self.hold_images(relay, head, &ids, self.meta_dirty).await?;
        let upload_meta = self.meta_dirty && !held.meta;
        if !upload_meta
            && ids
                .iter()
                .all(|id| held.chats.contains(id) || !self.ready(id))
        {
            return Ok(());
        }
        let mut meta = if upload_meta {
            self.meta.as_ref()
        } else {
            self.base_meta.as_ref()
        }
        .clone();
        let mut body = format!(
            "{{\"revision\":{},\"workspace\":",
            self.revision.ok_or(Error::InvalidResponse)?
        )
        .into_bytes();
        let Some(map) = meta.as_object_mut() else {
            return Err(Error::InvalidRequest);
        };
        map.remove("conversations");
        serde_json::to_writer(&mut body, &map).map_err(|_| Error::InvalidRequest)?;
        body.pop();
        body.extend_from_slice(b",\"conversations\":[");
        let mut comma = false;
        let mut writes = Vec::new();
        for (id, row) in &self.rows {
            let publishing =
                self.changed.contains(id) && !held.chats.contains(id) && self.ready(id);
            let chat = if publishing {
                row.local.as_ref()
            } else {
                row.base.as_ref()
            };
            let start = body.len();
            if let Some(chat) = chat {
                if comma {
                    body.push(b',');
                }
                serde_json::to_writer(&mut body, chat).map_err(|_| Error::InvalidRequest)?;
                comma = true;
            }
            if publishing {
                writes.push((id.clone(), body.len() - start));
            }
        }
        body.extend_from_slice(b"]}}");
        let started = Instant::now();
        let response = relay.request("PUT", "v1/state", Body::Json(body)).await?;
        if response.status == 409 {
            let next: State = response.json()?;
            next.check(relay)?;
            next.apply(self)?;
            self.notices.retry = true;
            self.notices.more = true;
            return Ok(());
        }
        let answer: State = response.checked()?.json()?;
        answer.check(relay)?;
        if Some(answer.revision) <= self.revision || !answer.workspace["conversations"].is_array() {
            return Err(Error::InvalidResponse);
        }
        let took = started.elapsed();
        let returned: HashSet<_> = wire::array(&answer.workspace["conversations"])
            .iter()
            .map(wire::id)
            .collect::<Result<_>>()?;
        if writes
            .iter()
            .any(|(id, _)| self.chat(id).is_some() != returned.contains(id.as_str()))
        {
            return Err(Error::InvalidResponse);
        }
        for (id, bytes) in writes {
            let revision = answer
                .chat_revisions
                .as_ref()
                .and_then(|m| m.get(&id))
                .copied();
            self.received_upload(&id, revision, bytes, took);
        }
        if upload_meta {
            self.meta_dirty = false;
            self.base_meta = self.meta.clone();
            self.meta_revision = answer.meta_revision;
        }
        // A v1 whole-state save is conditional on its revision. The relay echoes the exact
        // state we just sent, though older parsers can omit fields unknown to that release.
        // Keep the validated records in hand, including those fields.
        self.note_revision(Some(answer.revision));
        Ok(())
    }
}
