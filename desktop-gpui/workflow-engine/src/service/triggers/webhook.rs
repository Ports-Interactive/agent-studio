//! The relay authenticates the delivery and writes a pending document, keeping
//! the payload out of summary polls. A native driver acquires its lease and
//! snapshots the graph with a compare-and-set before any step can execute.
use super::*;

pub(super) struct Hold {
    revision: u64,
    definition_revision: u64,
    track: String,
}

impl Tick<'_> {
    pub(super) async fn webhooks(&mut self, held: &mut HashMap<String, Hold>) {
        held.retain(|id, _| {
            self.index
                .summaries
                .get(id)
                .is_some_and(|s| s.pending == Some(true))
        });
        let mut candidates = self
            .index
            .summaries
            .values()
            .filter(|s| {
                s.pending == Some(true)
                    && s.active()
                    && runtime::eligible(&self.host, s, self.index.leases.get(&s.id))
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        for summary in candidates {
            let id = &summary.id;
            let definition = summary
                .definition_id
                .as_ref()
                .and_then(|key| self.recipes.get(key));
            if held.get(id).is_some_and(|h| {
                h.revision == summary.revision
                    && definition.is_some_and(|d| d.revision == h.definition_revision)
                    && self.busy(&h.track)
            }) {
                continue;
            }
            held.remove(id);
            match self.prepare(summary, definition).await {
                Ok(Some(track)) => {
                    held.insert(
                        id.clone(),
                        Hold {
                            revision: summary.revision,
                            definition_revision: definition.map_or(0, |d| d.revision),
                            track,
                        },
                    );
                }
                Ok(None) => {}
                Err(e) => self.context.error(e),
            }
        }
    }
    async fn prepare(
        &mut self,
        summary: &WorkflowSummary,
        recipe: Option<&Recipe>,
    ) -> Result<Option<String>, String> {
        let id = &summary.id;
        let Some(doc) = self.store.one(id).await? else {
            self.changed = true;
            return Ok(None);
        };
        if summary.revision != doc.revision {
            self.changed = true;
            return Ok(None);
        }
        let mut pending = doc.run()?;
        if pending.pending != Some(true) {
            self.changed = true;
            return Ok(None);
        }
        let source = pending.trigger.as_ref().and_then(|trigger| {
            let recipe = recipe?;
            let point = recipe.point(&trigger.node_id)?;
            (point.kind == "webhook" && trigger.kind == "webhook")
                .then_some((recipe, point, trigger))
        });
        let created = parse_time(&pending.created_at).unwrap_or(self.host.now);
        let mut track = None;
        if let Some((recipe, point, _)) = source {
            let name = track_of(&recipe.id, &point.id, "");
            let busy = self.busy(&name)
                && self
                    .history
                    .record
                    .runs
                    .get(&name)
                    .is_some_and(|r| r.run_id != *id);
            if !recipe.allowed(point, created) || point.overlap == "skip" && busy {
                self.store.remove(id, doc.revision).await?;
                self.changed = true;
                return Ok(None);
            }
            if point.overlap == "queue" && busy {
                return Ok(Some(name));
            }
            if point.overlap != "parallel" {
                track = Some(name);
            }
        } else if summary
            .definition_id
            .as_ref()
            .is_some_and(|d| self.index.summaries.contains_key(d))
            && recipe.is_none()
        {
            // A partial read cannot decide whether the source was deleted.
            self.changed = true;
            return Ok(None);
        }
        let accepted = self.store.lease(id, 60_000, false).await?;
        if !accepted.granted
            || accepted
                .lease
                .is_none_or(|l| l.holder != self.host.local || l.expires_at <= accepted.now)
        {
            return Ok(None);
        }
        let mut events = vec![];
        let mut run = if let Some((recipe, _, trigger)) = source {
            let mut run = recipe.run(
                self.host.local,
                created,
                trigger.clone(),
                pending.created_by,
            )?;
            run.started_at = pending.started_at;
            run.created_at = pending.created_at;
            run.driver = pending.driver;
            run.commands = pending.commands;
            run.notes = pending.notes;
            run
        } else {
            let at = iso(self.host.now);
            pending.status = "failed".into();
            pending.detail = "Its workflow is no longer saved.".into();
            pending.ended_at = Some(at.clone());
            pending.updated_at = at.clone();
            events.push(WorkflowEvent {
                kind: "failed".into(),
                text: pending.detail.clone(),
                at,
                ..Default::default()
            });
            pending
        };
        run.pending = None;
        run.validate()?;
        match self
            .store
            .put(id, "run", Some(doc.revision), &json!(run), &events)
            .await?
        {
            PutResult::Written { .. } if run.active() => {
                if let Some(name) = track {
                    self.started(&name, id);
                }
                // The supervisor adopts the local lease on its next pass.
            }
            _ => {
                let _ = self.store.lease(id, 60_000, true).await;
            }
        }
        self.changed = true;
        Ok(None)
    }
}
