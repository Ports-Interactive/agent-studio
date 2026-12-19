//! Native workflow supervision. Only the holder of a current lease can commit
//! work and dispatch host calls. The browser only edits the same revisioned documents.
use super::driver::{Catalogue, Driver, Effect, Host};
use super::*;

const TTL: u64 = 60_000;
const RENEW: u64 = 15_000;
const TICK: u64 = 2_000;
const NUDGE: u64 = 150;

#[derive(Default)]
pub(super) struct Runtime {
    pub wake: u64,
    pub tools: tools::Tools,
    automatic: triggers::Automatic,
    owned: BTreeMap<String, Owned>,
    /// A committed Stop can precede the reply to a dispatched command. Only
    /// its request, owner and environment are needed once the run retires.
    /// Rebinding drops this whole map with the rest of this session.
    retired_starts: HashMap<String, (String, String)>,
    retired_stops: HashSet<String>,
    catalogue: Catalogue,
}

struct Owned {
    owner: Arc<()>,
    driver: Driver,
    renewed: u64,
    expires: u64,
    suspended: bool,
    uncertain: bool,
}

pub(super) fn eligible(host: &Host<'_>, summary: &WorkflowSummary, lease: Option<&Lease>) -> bool {
    if let Some(lease) = lease {
        if lease.holder == host.local {
            return true;
        }
        if lease.expires_at > host.now {
            return false;
        }
    }
    let Some(preferred) = summary
        .preferred
        .as_deref()
        .filter(|p| !p.is_empty() && *p != host.local)
    else {
        return true;
    };
    if summary.elsewhere == Some(false)
        || summary
            .continue_on
            .as_ref()
            .is_some_and(|ids| !ids.iter().any(|id| id == host.local))
    {
        return false;
    }
    let since = host.now.saturating_sub(
        lease
            .map(|l| l.expires_at)
            .or_else(|| parse_time(&summary.updated_at))
            .unwrap_or(host.now),
    );
    if host.online(preferred) == Some(true) && since < 120_000 {
        return false;
    }
    host.server(host.local) || since >= 30_000
}

fn accepted(result: LeaseResult, local: &str) -> Option<u64> {
    let lease = result.lease?;
    if !result.granted || lease.holder != local || lease.expires_at <= result.now {
        return None;
    }
    Some(lease.expires_at - result.now)
}

impl Runtime {
    fn publish_count(&self, context: &Context) {
        let count = self
            .owned
            .values()
            .filter(|entry| entry.driver.run.status == "running")
            .count();
        context.driven.store(count, Ordering::Release);
    }
    pub fn forget_usage(&mut self, id: &str) {
        self.automatic.forget_usage(id);
    }
    pub fn mark(&mut self, patch: &Patch) {
        self.automatic.mark(patch);
    }
    pub fn nudge(&mut self) {
        self.wake = self.wake.min(millis().saturating_add(NUDGE));
    }
    pub fn answer(
        &mut self,
        id: &str,
        result: Result<Value, String>,
        context: &Context,
        service: &Documents,
    ) {
        if let Some(entry) = self.owned.values_mut().find(|e| e.driver.owns_request(id)) {
            entry.driver.answer(id, result);
        } else if let Some((owner, environment)) = self.retired_starts.remove(id) {
            // Never infer the job from the newest run, current computer or
            // command text. Stop precisely what this one receipt identifies.
            if let Ok(reply) = result
                && let Some(job) = driver::screens::receipt(&reply)
                && service
                    .store
                    .as_ref()
                    .is_some_and(WorkflowStore::is_current)
            {
                let id = studio_domain::new_id();
                self.retired_stops.insert(id.clone());
                context.emit(WorkflowUpdate::Host {
                    id,
                    method: "screens".into(),
                    args: driver::screens::stop(&owner, &environment, &job),
                });
            }
        } else if self.retired_stops.remove(id) {
            if result.is_err()
                && service
                    .store
                    .as_ref()
                    .is_some_and(WorkflowStore::is_current)
            {
                context.error("The host could not confirm stopping the command.".into());
            }
        } else {
            self.automatic.answer(id, result);
        }
    }
    pub async fn close(&mut self, service: &mut Documents) {
        if let Some(store) = service.store.as_mut().filter(|s| s.is_current()) {
            for id in self.owned.keys() {
                let _ = store.lease(id, TTL, true).await;
            }
        }
    }
    pub async fn tick(&mut self, context: &Context, service: &mut Documents) {
        self.wake = millis().saturating_add(TICK);
        if !context.world.loaded || context.out.is_closed() || !service.ready {
            return;
        }
        if let Err(e) = self.tools.process(context, service, &self.catalogue).await {
            context.error(e);
        }
        match self
            .automatic
            .check(context, service, &self.catalogue)
            .await
        {
            Ok(next) => self.wake = self.wake.min(next),
            Err(e) => context.error(e),
        }
        let now = service.now();
        let Some(store) = service.store.as_mut().filter(|s| s.is_current()) else {
            return;
        };
        let index = &service.index;
        let mut changed = false;
        let mut nudge = false;
        self.owned
            .retain(|id, entry| index.summaries.contains_key(id) && millis() < entry.expires);
        for (id, entry) in &mut self.owned {
            if millis().saturating_sub(entry.renewed) >= RENEW || entry.suspended {
                entry.suspended = true;
                let started = millis();
                match store.lease(id, TTL, false).await {
                    Ok(result) => match accepted(result, context.environment()) {
                        Some(ttl) => {
                            entry.suspended = false;
                            entry.renewed = started;
                            entry.expires = started.saturating_add(ttl);
                        }
                        None => {
                            entry.expires = 0;
                            changed = true;
                        }
                    },
                    Err(e) => context.error(e),
                }
            }
        }
        self.owned.retain(|_, entry| entry.expires > millis());
        self.publish_count(context);
        let candidates = {
            let host = Host::new(&context.world, context.environment(), &self.catalogue, now);
            index
                .summaries
                .iter()
                .filter_map(|(id, s)| {
                    (s.kind == "run"
                        && s.active()
                        && !self.owned.contains_key(id)
                        && s.pending != Some(true)
                        && eligible(&host, s, index.leases.get(id)))
                    .then_some(id.clone())
                })
                .collect::<Vec<_>>()
        };
        for id in candidates {
            let started = millis();
            let lease = match store.lease(&id, TTL, false).await {
                Ok(lease) => lease,
                Err(e) => {
                    context.error(e);
                    continue;
                }
            };
            let Some(ttl) = accepted(lease, context.environment()) else {
                continue;
            };
            changed = true;
            let expires = started.saturating_add(ttl);
            let result = store
                .one(&id)
                .await
                .and_then(|d| d.ok_or("This run is no longer saved.".into()))
                .and_then(|doc| Ok((doc.run()?, doc.revision)));
            let (run, revision) = match result {
                Ok((run, revision)) if run.active() && run.pending != Some(true) => (run, revision),
                skipped => {
                    if let Err(e) = skipped {
                        context.error(e);
                    }
                    let _ = store.lease(&id, TTL, true).await;
                    continue;
                }
            };
            let mut driver = Driver::new(id.clone(), run, revision, now);
            if driver.run.status == "running" {
                let host = Host::new(&context.world, context.environment(), &self.catalogue, now);
                driver.event(
                    "driver",
                    format!("Driven by {}", host.name(host.local)),
                    None,
                );
                driver.events.last_mut().unwrap().environment_id = Some(host.local.into());
                // A subsequent lease or catalogue read can wait on another device.
                context.driven.fetch_add(1, Ordering::Release);
            }
            self.owned.insert(
                id,
                Owned {
                    owner: Arc::new(()),
                    driver,
                    renewed: started,
                    expires,
                    suspended: false,
                    uncertain: false,
                },
            );
        }
        for (id, entry) in &mut self.owned {
            if entry.suspended
                || !entry.uncertain && index.summaries[id].revision <= entry.driver.revision
            {
                continue;
            }
            match store.one(id).await {
                Ok(Some(doc)) => {
                    if let Err(e) = entry.absorb(&doc) {
                        entry.suspended = true;
                        context.error(e);
                    }
                }
                Ok(None) => {
                    entry.expires = 0;
                    changed = true;
                }
                Err(e) => {
                    entry.suspended = true;
                    context.error(e);
                }
            }
        }
        self.owned.retain(|_, entry| entry.expires > millis());
        self.publish_count(context);
        if let Err(e) = self.catalogue.load(&self.owned, store, index).await {
            context.error(e);
            return;
        }
        let definitions = self.tools.definitions(store).await;
        {
            let host = Host::new(
                &context.world,
                context.environment(),
                &self.catalogue,
                millis().saturating_add_signed(service.offset),
            );
            for entry in self
                .owned
                .values_mut()
                .filter(|e| !e.suspended && millis() < e.expires)
            {
                entry.driver.tick(&host);
                self.tools.run_calls(&host, &mut entry.driver, &definitions);
            }
            self.tools
                .check_owners(index, |id| self.owned.contains_key(id));
        }
        let mut retired = vec![];
        for (id, entry) in &mut self.owned {
            if !store.is_current() || entry.suspended || millis() >= entry.expires {
                continue;
            }
            if entry.driver.dirty {
                match entry.commit(store).await {
                    Ok(saved) => {
                        changed = true;
                        if !saved {
                            if entry.expires == 0 {
                                retired.push(id.clone());
                            } else {
                                nudge = true;
                            }
                            continue;
                        }
                    }
                    Err(e) => {
                        context.error(e);
                        continue;
                    }
                }
            }
            self.tools.committed(&mut entry.driver);
            match entry.dispatch(store, context).await {
                Ok(again) => {
                    changed |= again;
                    nudge |= again;
                }
                Err(e) => {
                    context.error(e);
                    continue;
                }
            }
            if !entry.driver.run.active() {
                for (request, env) in entry.driver.unconfirmed_jobs() {
                    self.retired_starts
                        .insert(request.into(), (id.clone(), env.into()));
                }
                retired.push(id.clone());
                let _ = store.lease(id, TTL, true).await;
                changed = true;
            }
        }
        for id in retired {
            self.owned.remove(&id);
        }
        self.publish_count(context);
        self.tools.deliver(context);
        if changed {
            if let Err(e) = service.refresh(context).await {
                context.error(e);
            }
            nudge = true;
        }
        if nudge {
            self.nudge();
        }
    }
}

impl Owned {
    fn saved(&mut self, revision: u64) {
        let driver = &mut self.driver;
        driver.revision = revision;
        driver.base = driver.run.clone();
        driver.events.clear();
        driver.dirty = false;
        self.uncertain = false;
    }
    fn absorb(&mut self, doc: &WorkflowDoc) -> Result<(), String> {
        let run = doc.run()?;
        // A dropped response is ambiguous. Recognize the committed body on
        // re-read before sending an append again.
        if self.uncertain && doc.revision > self.driver.revision && run == self.driver.run {
            self.saved(doc.revision);
        } else {
            self.driver.absorb(run, doc.revision);
            self.uncertain = false;
        }
        Ok(())
    }
    async fn commit(&mut self, store: &mut WorkflowStore) -> Result<bool, String> {
        let driver = &self.driver;
        driver.run.validate()?;
        self.uncertain = true;
        let result = store
            .put_run(
                &driver.id,
                Some(driver.revision),
                &driver.run,
                &driver.events,
            )
            .await?;
        match result {
            PutResult::Written { doc, .. } => {
                self.saved(doc.revision);
                Ok(true)
            }
            PutResult::Conflict(Some(next)) if next.revision > driver.revision => {
                self.absorb(&next)?;
                // Process new commands before releasing any waiting effects.
                Ok(false)
            }
            PutResult::Conflict(_) => {
                self.expires = 0;
                Err("This run is no longer saved.".into())
            }
        }
    }
    async fn dispatch(
        &mut self,
        store: &mut WorkflowStore,
        context: &Context,
    ) -> Result<bool, String> {
        let driver = &mut self.driver;
        let mut created = false;
        let mut queue = std::collections::VecDeque::from(std::mem::take(&mut driver.effects));
        while let Some(effect) = queue.pop_front() {
            if !store.is_current() || millis() >= self.expires || context.out.is_closed() {
                driver.effects.push(effect);
                driver.effects.extend(queue);
                break;
            }
            let cleanup = matches!(
                &effect,
                Effect::Call {
                    method: "releaseChat" | "stopChat",
                    ..
                }
            ) || matches!(&effect,Effect::Call{method:"screens",args,..} if args["request"]["op"]=="stop");
            if driver.run.status != "running" && !cleanup {
                if driver.run.status == "paused" {
                    driver.effects.push(effect);
                }
                continue;
            }
            match effect {
                Effect::Match {
                    id,
                    left,
                    right,
                    ignore_case,
                } => {
                    // A backtracking expression can take arbitrarily long. Lease
                    // renewal, other runs, pause, stop and sign-out must still work.
                    // No expression is sent to GPUI or to a provider.
                    let replies = context.replies.clone();
                    let epoch = context.generation;
                    let owner = Arc::downgrade(&self.owner);
                    let slots = context.match_slots.clone();
                    tokio::spawn(async move {
                        let Ok(slot) = slots.acquire_owned().await else {
                            return;
                        };
                        if owner.upgrade().is_none() {
                            return;
                        }
                        let result = tokio::task::spawn_blocking(move || {
                            let _slot = slot;
                            condition_holds("matches", &left, &right, ignore_case)
                        })
                        .await
                        .map(Value::Bool)
                        .map_err(|_| "The condition could not be evaluated.".to_owned());
                        if owner.upgrade().is_some()
                            && let Some(inbox) = replies.upgrade()
                        {
                            let _ =
                                inbox.try_send((epoch, WorkflowAction::HostResult { id, result }));
                        }
                    });
                }
                Effect::Call { id, method, args } => {
                    driver.sent(&id);
                    context.emit(WorkflowUpdate::Host {
                        id,
                        method: method.into(),
                        args,
                    });
                }
                Effect::Create { id, child_id, run } => {
                    match store.create_run(&child_id, &run).await {
                        Ok(PutResult::Written { .. }) => driver.answer(&id, Ok(Value::Null)),
                        Ok(PutResult::Conflict(Some(doc)))
                            if doc
                                .run()
                                .is_ok_and(|existing| existing.parent == run.parent) =>
                        {
                            driver.answer(&id, Ok(Value::Null))
                        }
                        Ok(PutResult::Conflict(_)) => {
                            driver.answer(&id, Err("A different child run already exists.".into()))
                        }
                        Err(e) => {
                            driver.effects.push(Effect::Create { id, child_id, run });
                            driver.effects.extend(queue);
                            return Err(e);
                        }
                    }
                    created = true;
                }
            }
        }
        Ok(created)
    }
}

impl Catalogue {
    async fn load(
        &mut self,
        owned: &BTreeMap<String, Owned>,
        store: &mut WorkflowStore,
        index: &WorkflowIndex,
    ) -> Result<(), String> {
        let mut needed = BTreeSet::new();
        let mut parents = vec![];
        for entry in owned.values() {
            let run = &entry.driver.run;
            if let Some(def) = &run.definition {
                needed.insert(def.id.clone());
            }
            for node in &run.graph.nodes {
                if node.kind == "workflow"
                    && let Some(id) = node.config["workflowId"].as_str()
                {
                    needed.insert(id.into());
                }
            }
            for child in &run.children {
                if matches!(child.status.as_str(), "running" | "paused") {
                    needed.insert(child.run_id.clone());
                }
            }
            if let Some(p) = &run.parent {
                parents.push(&p.run_id);
            }
        }
        let mut seen = HashSet::new();
        while let Some(parent) = parents.pop() {
            if !seen.insert(parent) {
                continue;
            }
            needed.insert(parent.clone());
            if let Some(summary) = index.summaries.get(parent) {
                if let Some(id) = &summary.definition_id {
                    needed.insert(id.clone());
                }
                if let Some(id) = &summary.parent {
                    parents.push(id);
                }
            }
        }
        let keep = |id: &String| needed.contains(id) && index.summaries.contains_key(id);
        self.definitions.retain(|id, _| keep(id));
        self.runs.retain(|id, _| keep(id));
        let stale = needed
            .into_iter()
            .filter(|id| {
                let Some(summary) = index.summaries.get(id) else {
                    return false;
                };
                let revision = self
                    .definitions
                    .get(id)
                    .map(|doc| doc.revision)
                    .or_else(|| self.runs.get(id).map(|(r, _)| *r))
                    .unwrap_or(0);
                summary.revision > revision
            })
            .collect::<Vec<_>>();
        if stale.is_empty() {
            return Ok(());
        }
        for ReadDoc { doc, .. } in store.read(&stale, &BTreeMap::new()).await?.docs {
            if doc.kind == "definition" {
                self.definitions.insert(doc.id.clone(), doc);
            } else {
                let run = doc.run()?;
                self.runs.insert(doc.id.clone(), (doc.revision, run));
            }
        }
        Ok(())
    }
}
