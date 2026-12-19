//! Native automatic starts. The Viewer edits definitions and controls runs through the
//! same relay, but never starts a command or claims a workflow driver lease.
use super::driver::{Catalogue, Host};
use super::history::{Event, History, Queued, Started};
use super::*;
use crate::summary::{list, text};
use studio_domain::{iso, millis, new_id};

mod observe;
mod watches;
mod webhook;

#[derive(Default)]
pub(super) struct Automatic {
    recipes: BTreeMap<String, Recipe>,
    slots: HashMap<(String, String), u64>,
    changes: observe::Changes,
    unstarted: Vec<Queued>,
    watches: watches::Watches,
    held_hooks: HashMap<String, webhook::Hold>,
}

struct Recipe {
    id: String,
    revision: u64,
    definition: WorkflowDefinition,
    points: Vec<StartPoint>,
}

struct StartPoint {
    id: String,
    kind: String,
    overlap: String,
    hours: Option<TriggerHours>,
    config: Value,
}

impl Recipe {
    fn read(doc: WorkflowDoc) -> Result<Self, String> {
        let definition = doc.definition()?;
        let mut points = vec![];
        for node in definition
            .graph
            .nodes
            .iter()
            .filter(|node| node.kind == "start")
        {
            let kind = trigger_of(node);
            if kind == "manual" {
                continue;
            }
            let mut config = node_config("start", &node.config)?;
            points.push(StartPoint {
                id: node.id.clone(),
                kind: kind.into(),
                overlap: text(&config["overlap"]).into(),
                hours: serde_json::from_value(config["hours"].take()).ok(),
                config: config[kind].take(),
            });
        }
        Ok(Self {
            id: doc.id.clone(),
            revision: doc.revision,
            definition,
            points,
        })
    }
    fn point(&self, id: &str) -> Option<&StartPoint> {
        self.points.iter().find(|p| p.id == id)
    }
    fn allowed(&self, point: &StartPoint, at: u64) -> bool {
        self.definition.automatic != Some(false) && within_hours(point.hours.as_ref(), at)
    }
    fn run(
        &self,
        local: &str,
        at: u64,
        trigger: RunTrigger,
        actor: Value,
    ) -> Result<WorkflowRun, String> {
        let def = &self.definition;
        let driver = RunDriverChoice {
            preferred: if def.runs_on.is_empty() {
                local.into()
            } else {
                def.runs_on.clone()
            },
            elsewhere: def.elsewhere,
            continue_on: def.continue_on.clone(),
        };
        crate::run::static_snapshot(
            (&self.id, self.revision),
            def.clone(),
            BTreeMap::new(),
            driver,
            actor,
            at,
            Some(trigger),
        )
    }
}

fn here(host: &Host<'_>, s: &WorkflowSummary) -> bool {
    let Some(owner) = s
        .runs_on
        .as_deref()
        .filter(|id| !id.is_empty() && *id != host.local)
    else {
        return true;
    };
    if host.online(owner) == Some(true) || s.elsewhere == Some(false) {
        return false;
    }
    s.continue_on.as_ref().map_or_else(
        || host.server(host.local),
        |ids| ids.iter().any(|id| id == host.local),
    )
}

struct Tick<'a> {
    host: Host<'a>,
    context: &'a Context,
    store: &'a mut WorkflowStore,
    index: &'a WorkflowIndex,
    history: &'a mut History,
    recipes: &'a BTreeMap<String, Recipe>,
    changed: bool,
}

impl Automatic {
    pub fn forget_usage(&mut self, id: &str) {
        self.changes.forget_usage(id);
    }
    pub fn mark(&mut self, patch: &Patch) {
        self.changes.mark(patch);
    }
    pub fn answer(&mut self, id: &str, result: Result<Value, String>) {
        self.watches.answer(id, result);
    }
    pub async fn check(
        &mut self,
        context: &Context,
        service: &mut Documents,
        catalogue: &Catalogue,
    ) -> Result<u64, String> {
        let now = service.now();
        let host = Host::new(&context.world, context.environment(), catalogue, now);
        let Some(store) = service.store.as_mut().filter(|s| s.is_current()) else {
            return Ok(u64::MAX);
        };
        if service.history.is_none() {
            let mut loaded = History::load(context, store, false).await?;
            loaded
                .record
                .alert_receipts
                .extend(service.seen.iter().cloned());
            service.seen.clone_from(&loaded.record.alert_receipts);
            service.history = Some(loaded);
        }
        let history = service.history.as_mut().expect("history loaded");
        let index = &service.index;
        let active: HashSet<_> = index
            .summaries
            .values()
            .filter(|s| {
                s.kind == "definition"
                    && (!s.triggers.is_empty() || !s.schedules.is_empty())
                    && here(&host, s)
            })
            .map(|s| &s.id)
            .collect();
        let mut needed = active.clone();
        needed.extend(history.record.queue.iter().map(|q| &q.definition_id));
        needed.extend(
            index
                .summaries
                .values()
                .filter(|s| s.pending == Some(true))
                .filter_map(|s| s.definition_id.as_ref()),
        );
        self.recipes.retain(|id, r| {
            needed.contains(id)
                && index
                    .summaries
                    .get(id)
                    .is_some_and(|s| s.revision == r.revision)
        });
        let missing = needed
            .iter()
            .filter(|id| index.summaries.contains_key(**id) && !self.recipes.contains_key(**id))
            .map(|id| (*id).clone())
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            for entry in store.read(&missing, &BTreeMap::new()).await?.docs {
                let recipe = Recipe::read(entry.doc)?;
                self.recipes.insert(recipe.id.clone(), recipe);
            }
        }
        let current = self
            .recipes
            .values()
            .filter(|r| active.contains(&r.id))
            .collect::<Vec<_>>();
        let mut tick = Tick {
            host,
            context,
            store,
            index,
            history,
            recipes: &self.recipes,
            changed: false,
        };
        tick.webhooks(&mut self.held_hooks).await;
        tick.schedules(&current, &mut self.slots).await;
        self.unstarted.extend(self.changes.observe(&tick, &current));
        let mut retry = vec![];
        for item in self.unstarted.drain(..) {
            if let Err(e) = tick.accept(&item).await {
                context.error(e);
                retry.push(item);
            }
        }
        self.unstarted = retry;
        let next = self.watches.observe(&mut tick, &current).await;
        tick.drain_queue().await;
        let changed = tick.changed;
        if let Err(e) = tick.history.save(context).await {
            context.error(e);
        }
        if self.watches.changed {
            self.watches.changed = false;
            Arc::make_mut(&mut service.index).watches = self.watches.status.clone();
            context.emit(WorkflowUpdate::Index(service.index.clone()));
        }
        if changed {
            service.refresh(context).await?;
        }
        Ok(next)
    }
}

impl Queued {
    fn from_event(
        recipe: &Recipe,
        point: &StartPoint,
        now: u64,
        key: &str,
        trigger: Event,
    ) -> Self {
        Self {
            track: track_of(
                &recipe.id,
                &point.id,
                trigger.key.as_deref().unwrap_or_default(),
            ),
            definition_id: recipe.id.clone(),
            node_id: point.id.clone(),
            run_id: event_run_id(&recipe.id, &point.id, key),
            trigger,
            actor: json!({"kind":"trigger","nodeId":point.id,"trigger":point.kind}),
            slot: None,
            at: iso(now),
        }
    }
}

impl Tick<'_> {
    fn emit(&self, method: &str, args: Value) -> String {
        let id = new_id();
        self.context.emit(WorkflowUpdate::Host {
            id: id.clone(),
            method: method.into(),
            args,
        });
        id
    }
    fn busy(&self, track: &str) -> bool {
        self.history
            .record
            .runs
            .get(track)
            .is_some_and(|r| r.active(self.index, self.host.now))
    }
    fn started(&mut self, track: &str, id: &str) {
        self.history.record.runs.insert(
            track.into(),
            Started {
                run_id: id.into(),
                at: iso(self.host.now),
            },
        );
        self.history.dirty = true;
    }
    async fn create(&mut self, item: &Queued, queued: bool) -> Result<(), String> {
        let recipe = self
            .recipes
            .get(&item.definition_id)
            .ok_or("The workflow is no longer available.")?;
        let mut run = recipe.run(
            self.host.local,
            self.host.now,
            item.trigger.trigger(&item.node_id),
            item.actor.clone(),
        )?;
        run.slot = item.slot.clone();
        let kind = &item.trigger.kind;
        let text = if queued {
            "Started once the run before it ended".into()
        } else if kind == "schedule" {
            "Started by its schedule".into()
        } else {
            let label = TRIGGERS
                .iter()
                .find(|(k, _)| k == kind)
                .map_or(kind.as_str(), |(_, name)| name);
            format!("Started by its {} trigger", label.to_lowercase())
        };
        let event = WorkflowEvent {
            at: iso(self.host.now),
            kind: "started".into(),
            text,
            ..Default::default()
        };
        // Identity belongs to the observed event. A rival or a lost response can
        // leave a winning document or a tombstone, neither should be overwritten.
        self.store
            .put_run(&item.run_id, None, &run, &[event])
            .await?;
        self.changed = true;
        Ok(())
    }
    async fn accept(&mut self, item: &Queued) -> Result<OverlapVerdict, String> {
        let Some(recipe) = self.recipes.get(&item.definition_id) else {
            return Ok(OverlapVerdict::Skip);
        };
        let Some(point) = recipe
            .point(&item.node_id)
            .filter(|p| p.kind == item.trigger.kind && recipe.allowed(p, self.host.now))
        else {
            return Ok(OverlapVerdict::Skip);
        };
        let going = self.busy(&item.track);
        let waiting = self
            .history
            .record
            .queue
            .iter()
            .any(|q| q.track == item.track);
        let verdict = overlap_verdict(&point.overlap, going, waiting);
        match verdict {
            OverlapVerdict::Queue => {
                if !self
                    .history
                    .record
                    .queue
                    .iter()
                    .any(|q| q.run_id == item.run_id)
                    && self
                        .history
                        .record
                        .runs
                        .get(&item.track)
                        .is_none_or(|r| r.run_id != item.run_id)
                {
                    self.history.record.queue.push(item.clone());
                    self.history.dirty = true;
                }
            }
            OverlapVerdict::Start => {
                self.create(item, false).await?;
                if point.overlap != "parallel" {
                    self.started(&item.track, &item.run_id);
                }
            }
            OverlapVerdict::Skip => {}
        }
        Ok(verdict)
    }
    async fn schedules(&mut self, active: &[&Recipe], fired: &mut HashMap<(String, String), u64>) {
        let now = self.host.now;
        fired.retain(|(id, _), _| self.index.summaries.contains_key(id));
        for recipe in active {
            let Some(summary) = self.index.summaries.get(&recipe.id) else {
                continue;
            };
            for s in &summary.schedules {
                let schedule = Schedule {
                    id: s.id.clone(),
                    every: s.every.clone(),
                    interval: s.interval,
                    at: s.at.clone(),
                    days: s.days.clone(),
                    timezone: s.timezone.clone(),
                    since: s.since.clone(),
                    enabled: true,
                };
                let Some(slot) = latest_slot(&schedule, now) else {
                    continue;
                };
                let key = (recipe.id.clone(), s.id.clone());
                if fired.get(&key).is_some_and(|last| *last >= slot) {
                    continue;
                }
                let point = s
                    .node_id
                    .as_deref()
                    .and_then(|id| recipe.point(id))
                    .or_else(|| recipe.points.iter().find(|p| p.kind == "schedule"));
                let Some(point) = point
                    .filter(|p| now.saturating_sub(slot) <= 86_400_000 && recipe.allowed(p, slot))
                else {
                    fired.insert(key, slot);
                    continue;
                };
                let at = iso(slot);
                let item = Queued {
                    track: track_of(&recipe.id, &point.id, ""),
                    definition_id: recipe.id.clone(),
                    node_id: point.id.clone(),
                    run_id: slot_run_id(&recipe.id, &s.id, slot),
                    trigger: Event {
                        kind: "schedule".into(),
                        text: at.clone(),
                        payload: Some(json!({"scheduledFor":at}).into()),
                        ..Default::default()
                    },
                    actor: json!({"kind":"schedule","scheduleId":s.id}),
                    slot: Some(ScheduleSlot {
                        schedule_id: s.id.clone(),
                        at,
                    }),
                    at: iso(now),
                };
                match self.accept(&item).await {
                    Ok(_) => {
                        fired.insert(key, slot);
                    }
                    Err(e) => self.context.error(e),
                }
            }
        }
    }
    async fn drain_queue(&mut self) {
        if self.index.revision == 0 {
            return;
        }
        let state = &mut self.history.record;
        let pending = state
            .queue
            .iter()
            .map(|q| q.track.as_str())
            .collect::<HashSet<_>>();
        let before = state.runs.len();
        state.runs.retain(|key, started| {
            pending.contains(key.as_str()) || started.active(self.index, self.host.now)
        });
        self.history.dirty |= state.runs.len() != before;
        let events = std::mem::take(&mut state.queue);
        let mut tracks = HashSet::new();
        for item in events {
            if !self.index.summaries.contains_key(&item.definition_id) {
                self.history.dirty = true;
                continue;
            }
            let allowed = self.recipes.get(&item.definition_id).is_some_and(|recipe| {
                recipe.point(&item.node_id).is_some_and(|point| {
                    point.kind == item.trigger.kind && recipe.allowed(point, self.host.now)
                })
            });
            if !tracks.insert(item.track.clone()) || self.busy(&item.track) || !allowed {
                self.history.record.queue.push(item);
                continue;
            }
            match self.create(&item, true).await {
                Ok(()) => self.started(&item.track, &item.run_id),
                Err(e) => {
                    self.context.error(e);
                    self.history.record.queue.push(item);
                }
            }
        }
    }
}
