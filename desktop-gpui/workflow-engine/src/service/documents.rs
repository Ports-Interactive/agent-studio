//! Incremental lists and histories. A view asks for the events following its own cursor.
use super::*;

fn alert_time(s: &str) -> Option<u64> {
    s.parse::<jiff::Timestamp>()
        .ok()?
        .as_millisecond()
        .try_into()
        .ok()
}

#[cfg(target_family = "wasm")]
const ALERTS: &str = "agent-studio.workflow-alerts";

impl Documents {
    pub(super) async fn new(context: &Context, selected: Option<Relay>) -> Self {
        let mut service = Self::default();
        let remote = selected.filter(|s| s.initial_revision().workflows.is_some());
        #[cfg(not(target_family = "wasm"))]
        let mut migrated = false;
        #[cfg(not(target_family = "wasm"))]
        let local = WorkflowStore::desktop(
            context.platform.client.clone(),
            context.environment().into(),
        )
        .await;
        if let Some(remote) = remote {
            match WorkflowStore::remote(remote) {
                Ok(relay) => {
                    #[cfg(not(target_family = "wasm"))]
                    let mut relay = relay;
                    #[cfg(not(target_family = "wasm"))]
                    match local {
                        Ok(mut source) => match Self::migrate(&mut source, &mut relay).await {
                            Ok(changed) => migrated = changed,
                            Err(e) => context
                                .error(format!("Cannot move local workflows to the relay. {e}")),
                        },
                        Err(e) => context.error(e),
                    }
                    service.store = Some(relay)
                }
                Err(e) => context.error(e),
            }
        } else {
            #[cfg(not(target_family = "wasm"))]
            match local {
                Ok(store) => service.store = Some(store),
                Err(e) => context.error(e),
            }
        }
        let mode = service
            .store
            .as_ref()
            .map_or("unavailable", WorkflowStore::mode);
        Arc::make_mut(&mut service.index).mode = mode.into();
        if let Some(store) = service.store.as_ref() {
            #[cfg(not(target_family = "wasm"))]
            match history::History::load(context, store, migrated).await {
                Ok(mut history) => {
                    service.seen.clone_from(&history.record.alert_receipts);
                    if let Err(e) = history.save(context).await {
                        context.error(e);
                    }
                    service.history = Some(history);
                }
                Err(e) => context.error(e),
            }
            #[cfg(target_family = "wasm")]
            match Self::seen_alerts(store).await {
                Ok(records) => service.seen = records,
                Err(e) => context.error(e),
            }
        }
        service
    }

    #[cfg(not(target_family = "wasm"))]
    async fn migrate(
        source: &mut WorkflowStore,
        relay: &mut WorkflowStore,
    ) -> Result<bool, String> {
        let docs = source.list(0).await?.docs;
        let moved = !docs.is_empty();
        for summary in docs {
            let id = summary.id;
            let mut read = source
                .read(
                    std::slice::from_ref(&id),
                    &BTreeMap::from([(id.clone(), 0)]),
                )
                .await?;
            let Some(doc) = read.docs.pop() else { continue };
            let events = read.events.remove(&id).unwrap_or_default();
            if events.len() as u64 != doc.seq {
                return Err("A local history is incomplete.".into());
            }
            let sent = relay
                .put(&id, &doc.doc.kind, None, &doc.doc.body, &events)
                .await;
            match sent {
                Ok(PutResult::Written { seq, .. }) if seq == doc.seq => {}
                // Cleanup may have stopped after a successful move, or its PUT
                // acknowledgement may have been lost. Verify body and complete
                // event history together in the same read before removing anything.
                Ok(PutResult::Conflict(Some(_))) | Err(_) => {
                    let remote = relay
                        .read(
                            std::slice::from_ref(&id),
                            &BTreeMap::from([(id.clone(), 0)]),
                        )
                        .await?;
                    if !remote.docs.first().is_some_and(|entry| {
                        entry.seq == doc.seq
                            && entry.doc.kind == doc.doc.kind
                            && crate::store::wire_equal(&entry.doc.body, &doc.doc.body)
                    }) {
                        return Err(sent.err().unwrap_or_else(|| {
                            "A different version exists. The local copy was kept.".into()
                        }));
                    }
                    if !remote.events.get(&id).is_some_and(|saved| {
                        saved.len() == events.len()
                            && saved.iter().zip(&events).all(|(actual, expected)| {
                                actual == expected
                                    || crate::store::wire_equal(&json!(actual), &json!(expected))
                            })
                    }) {
                        return Err("Local and remote histories differ.".into());
                    }
                }
                _ => return Err("A different version exists. The local copy was kept.".into()),
            }
            if !relay.is_current() {
                return Err("The workspace changed. The local copy was kept.".into());
            }
            if !matches!(
                source.remove(&id, summary.revision).await?,
                PutResult::Written { .. }
            ) {
                return Err("The local copy changed meanwhile.".into());
            }
        }
        Ok(moved)
    }
    pub(super) fn now(&self) -> u64 {
        millis().saturating_add_signed(self.offset)
    }
    pub(super) async fn refresh(&mut self, context: &Context) -> Result<(), String> {
        let Some(store) = self.store.as_mut() else {
            if !self.ready {
                self.ready = true;
                context.emit(WorkflowUpdate::Index(self.index.clone()));
            }
            return Ok(());
        };
        let mut list = store.list(self.index.revision).await?;
        if list.revision < self.index.revision {
            // The store was restored to an earlier revision. Never mix event cursors.
            self.index = Arc::new(WorkflowIndex {
                mode: store.mode().into(),
                ..Default::default()
            });
            self.opened.clear();
            self.ready = false;
            context.emit(WorkflowUpdate::Clear);
            list = store.list(0).await?;
        }
        self.offset =
            (list.now as i128 - millis() as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let changed = !self.ready
            || !list.removed.is_empty()
            || !list.docs.is_empty()
            || self.index.revision != list.revision
            || self.index.leases != list.leases;
        let mut receipts_changed = false;
        if changed {
            let index = Arc::make_mut(&mut self.index);
            index.revision = list.revision;
            index.leases = list.leases;
            for summary in list.docs {
                for alert in &summary.alerts {
                    let Some(at) = alert_time(&alert.at) else {
                        continue;
                    };
                    if at > list.now.saturating_sub(600_000)
                        && at < list.now.saturating_add(60_000)
                        && self.seen.insert(alert.id.clone())
                    {
                        receipts_changed = true;
                        context.emit(WorkflowUpdate::Alert {
                            run_id: summary.id.clone(),
                            alert: alert.clone(),
                        });
                    }
                }
                index.summaries.insert(summary.id.clone(), summary);
            }
            for id in list.removed {
                index.summaries.remove(&id);
                self.opened.remove(&id);
            }
            self.ready = true;
            context.emit(WorkflowUpdate::Index(self.index.clone()));
        }
        if receipts_changed && let Err(e) = self.save_receipts(context).await {
            context.error(e)
        }
        self.load(context).await
    }
    pub(super) async fn watch(
        &mut self,
        context: &Context,
        ids: Vec<String>,
    ) -> Result<(), String> {
        if ids.iter().any(|id| !crate::validation::uuid(id)) {
            return Err("Invalid workflow id.".into());
        }
        self.watched = ids.into_iter().collect();
        self.opened.retain(|id, _| self.watched.contains(id));
        self.load(context).await
    }
    async fn load(&mut self, context: &Context) -> Result<(), String> {
        let Some(store) = self.store.as_mut() else {
            return Ok(());
        };
        let stale: Vec<_> = self
            .watched
            .iter()
            .filter(|id| {
                self.index.summaries.get(*id).is_some_and(|s| {
                    self.opened
                        .get(*id)
                        .is_none_or(|d| d.doc.revision < s.revision)
                })
            })
            .cloned()
            .collect();
        if stale.is_empty() {
            return Ok(());
        }
        let after = stale
            .iter()
            .map(|id| (id.clone(), self.opened.get(id).map_or(0, |d| d.seq)))
            .collect();
        let mut read = store.read(&stale, &after).await?;
        for entry in read.docs {
            let id = entry.doc.id.clone();
            let open = self.opened.entry(id.clone()).or_default();
            let fresh = Arc::make_mut(open);
            if entry.doc.revision < fresh.doc.revision {
                continue;
            }
            let mut cursor = fresh.seq;
            let new = read.events.remove(&id).unwrap_or_default();
            for event in &new {
                if event.seq != cursor + 1 || event.seq > entry.seq {
                    return Err("The workflow history is incomplete.".into());
                }
                cursor = event.seq;
            }
            if cursor != entry.seq {
                return Err("The workflow history is incomplete.".into());
            }
            fresh.events.extend(new);
            fresh.seq = cursor;
            fresh.doc = entry.doc;
            context.emit(WorkflowUpdate::Opened(open.clone()));
        }
        Ok(())
    }
    pub(super) async fn change(
        &mut self,
        context: &Context,
        action: WorkflowAction,
    ) -> Result<(), String> {
        let Some(id) = action.document_id().map(str::to_owned) else {
            return Err("Invalid workflow action.".into());
        };
        let now = self.now();
        let result = match self.store.as_mut() {
            Some(store) => store.action(action, context.environment(), now).await,
            None => Err("Workflows are unavailable.".into()),
        };
        context.emit(WorkflowUpdate::Response { id, result });
        self.refresh(context).await
    }

    #[cfg(not(target_family = "wasm"))]
    async fn save_receipts(&mut self, context: &Context) -> Result<(), String> {
        let Some(history) = &mut self.history else {
            return Err("The workflow history is unavailable.".into());
        };
        history.record.alert_receipts.clone_from(&self.seen);
        history.dirty = true;
        history.save(context).await
    }
    #[cfg(target_family = "wasm")]
    async fn seen_alerts(store: &WorkflowStore) -> Result<HashSet<String>, String> {
        let relay = store.relay().ok_or("No workflow session.")?;
        Ok(relay
            .read_preference(ALERTS)
            .await
            .map_err(|e| e.to_string())?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default())
    }
    #[cfg(target_family = "wasm")]
    async fn save_receipts(&self, _: &Context) -> Result<(), String> {
        let relay = self
            .store
            .as_ref()
            .and_then(WorkflowStore::relay)
            .ok_or("No workflow session.")?;
        relay
            .write_preference(ALERTS, Some(&json!(self.seen).to_string()))
            .await
            .map_err(|e| e.to_string())
    }
}
