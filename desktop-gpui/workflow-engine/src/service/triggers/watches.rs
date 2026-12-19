//! Watch commands use the same host job API as static steps. Poll only the job header
//! while it runs, then read the whole result once after it stops.
use super::super::driver::screens::{command_request, job_output, outcome, screen_args, wait_text};
use super::super::history::Observation;
use super::*;

#[derive(Default)]
pub(super) struct Watches {
    loaded: bool,
    pub status: BTreeMap<String, WatchStatus>,
    pub changed: bool,
    jobs: BTreeMap<String, Running>,
    requests: HashMap<String, (String, Part)>,
    replies: Vec<(String, Part, Result<Value, String>)>,
}
struct Running {
    definition: String,
    node: String,
    signature: String,
    job: CommandJob,
    poll_at: Option<u64>,
}
enum Part {
    Start,
    Peek,
    Read,
}

impl Watches {
    pub(super) fn answer(&mut self, id: &str, result: Result<Value, String>) {
        if let Some((key, kind)) = self.requests.remove(id) {
            self.replies.push((key, kind, result));
        }
    }
    pub(super) async fn observe(&mut self, tick: &mut Tick<'_>, recipes: &[&Recipe]) -> u64 {
        if !self.loaded {
            self.loaded = true;
            for (key, seen) in &tick.history.record.watches {
                if seen.checked_at.is_some() {
                    self.show(key, seen);
                }
            }
        }
        for (key, part, response) in std::mem::take(&mut self.replies) {
            let Some(mut active) = self.jobs.remove(&key) else {
                continue;
            };
            let Some(recipe) = tick.recipes.get(&active.definition) else {
                self.changed |= self.status.remove(&key).is_some();
                continue;
            };
            let Some(point) = recipe
                .point(&active.node)
                .filter(|p| p.kind == "watch" && watch_signature(&p.config) == active.signature)
            else {
                self.changed |= self.status.remove(&key).is_some();
                continue;
            };
            match response.and_then(|result| self.received(tick, &key, &mut active, part, result)) {
                Ok(Some(response)) => {
                    let timeout = point.config["timeout"].as_u64().unwrap_or_default();
                    let output = if response["job"]["state"] == "interrupted" {
                        Err("Its command was stopped.".into())
                    } else {
                        outcome(&response, timeout)
                    };
                    match output {
                        Ok(out) => {
                            self.items(tick, recipe, point, active, out.text.unwrap_or_default())
                                .await
                        }
                        Err(error) => self.failed(tick, key, active.signature, error),
                    }
                }
                Ok(None) => {
                    self.jobs.insert(key, active);
                }
                Err(error) => self.failed(tick, key, active.signature, error),
            }
        }
        let now = millis();
        let mut wake = u64::MAX;
        for (key, active) in &mut self.jobs {
            let Some(at) = active.poll_at else {
                continue;
            };
            if at > now {
                wake = wake.min(at);
                continue;
            }
            active.poll_at = None;
            let id = tick.emit("screens", job_output(&active.definition, &active.job, true));
            self.requests.insert(id, (key.clone(), Part::Peek));
        }
        let observed_at = tick.host.now;
        for recipe in recipes {
            for point in recipe
                .points
                .iter()
                .filter(|p| p.kind == "watch" && recipe.allowed(p, observed_at))
            {
                let watch = &point.config;
                let key = format!("{}:{}", recipe.id, point.id);
                if text(&watch["script"]).trim().is_empty() || self.jobs.contains_key(&key) {
                    continue;
                }
                let signature = watch_signature(watch);
                let interval = watch["every"].as_u64().unwrap_or(5).saturating_mul(
                    if watch["unit"] == "hours" {
                        3_600_000
                    } else {
                        60_000
                    },
                );
                if tick
                    .history
                    .record
                    .watches
                    .get(&key)
                    .filter(|s| s.looked_with.as_ref() == Some(&signature))
                    .and_then(|s| s.checked_at.as_deref())
                    .and_then(parse_time)
                    .is_some_and(|at| tick.host.now.saturating_sub(at) < interval)
                {
                    continue;
                }
                let env = watch["location"]["environmentId"]
                    .as_str()
                    .unwrap_or(tick.host.local);
                let result = if tick.host.online(env) == Some(false) {
                    Err(format!("{} is offline.", tick.host.name(env)))
                } else {
                    command_request(&recipe.id, env, watch, json!({}))
                };
                match result {
                    Err(error) => self.failed(tick, key, signature, error),
                    Ok(request) => {
                        let id = tick.emit("screens", screen_args(env, request));
                        self.requests.insert(id, (key.clone(), Part::Start));
                        let shown = self.status.entry(key.clone()).or_default();
                        shown.looking = true;
                        shown.waiting = None;
                        self.changed = true;
                        self.jobs.insert(
                            key,
                            Running {
                                definition: recipe.id.clone(),
                                node: point.id.clone(),
                                signature,
                                job: CommandJob {
                                    environment_id: env.into(),
                                    id: String::new(),
                                },
                                poll_at: None,
                            },
                        );
                    }
                }
            }
        }
        if tick.index.revision > 0 {
            let stale = |key: &str| {
                key.split_once(':')
                    .is_some_and(|(id, _)| !tick.index.summaries.contains_key(id))
            };
            let records = &mut tick.history.record.watches;
            let before = records.len();
            records.retain(|key, _| !stale(key));
            tick.history.dirty |= records.len() != before;
            let count = self.status.len();
            self.status.retain(|key, _| !stale(key));
            self.changed |= count != self.status.len();
        }
        wake
    }
    fn received(
        &mut self,
        tick: &Tick<'_>,
        key: &str,
        active: &mut Running,
        part: Part,
        value: Value,
    ) -> Result<Option<Value>, String> {
        match part {
            Part::Start => {
                active.job.id = value["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .ok_or("The command did not return a job id.")?
                    .into();
                active.poll_at = Some(0);
            }
            Part::Peek if value["job"]["state"] == "running" => {
                let waiting = value["job"]["waiting"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(wait_text);
                let status = self.status.entry(key.to_owned()).or_default();
                self.changed |= status.waiting != waiting;
                status.waiting = waiting;
                active.poll_at = Some(millis().saturating_add(1_000));
            }
            Part::Peek => {
                let id = tick.emit(
                    "screens",
                    job_output(&active.definition, &active.job, false),
                );
                self.requests.insert(id, (key.into(), Part::Read));
            }
            Part::Read => return Ok(Some(value)),
        }
        Ok(None)
    }
    fn show(&mut self, key: &str, seen: &Observation) {
        self.changed = true;
        self.status.insert(
            key.into(),
            WatchStatus {
                checked_at: seen.checked_at.clone(),
                items: seen.items,
                error: seen.error.clone(),
                ..Default::default()
            },
        );
    }
    fn failed(&mut self, tick: &mut Tick<'_>, key: String, signature: String, error: String) {
        let seen = tick.history.record.watches.entry(key.clone()).or_default();
        seen.checked_at = Some(iso(tick.host.now));
        seen.looked_with = Some(signature);
        seen.error = Some(error);
        self.show(&key, seen);
        tick.history.dirty = true;
    }
    async fn items(
        &mut self,
        tick: &mut Tick<'_>,
        recipe: &Recipe,
        point: &StartPoint,
        active: Running,
        out: String,
    ) {
        let key = format!("{}:{}", active.definition, active.node);
        let config = &point.config;
        let batch = watch_items(&out, text(&config["id"]), text(&config["version"]));
        if batch.items.is_empty()
            && let Some(error) = batch.problem
        {
            self.failed(tick, key, active.signature, error);
            return;
        }
        let before = tick.history.record.watches.remove(&key);
        let seen = before
            .as_ref()
            .filter(|s| s.signature == active.signature)
            .map(|s| &s.seen);
        let mut next = BTreeMap::new();
        let mut error = batch.problem;
        let count = batch.items.len() as u64;
        for mut item in batch.items {
            let previous = seen.and_then(|records| records.get(&item.id));
            if seen.is_none() && config["initial"] != true || previous == Some(&item.version) {
                let (id, version) = item.into_versions();
                next.insert(id, version);
                continue;
            }
            let old = previous.map_or("", String::as_str);
            let change = format!("watch:{}:{old}>{}", item.id, item.version);
            let event = Event {
                kind: "watch".into(),
                key: Some(item.id.clone()),
                previous: Some(old.into()),
                text: crate::tree::format(&item.item, crate::tree::Style::Pretty),
                payload: Some(item.item.take().into()),
            };
            let job = Queued::from_event(recipe, point, tick.host.now, &change, event);
            match tick.accept(&job).await {
                Ok(OverlapVerdict::Queue | OverlapVerdict::Start) => {
                    let (id, version) = item.into_versions();
                    next.insert(id, version);
                    continue;
                }
                Ok(OverlapVerdict::Skip) => {}
                Err(e) => error = Some(format!("Could not start a run: {e}")),
            }
            if let Some(value) = previous {
                next.insert(item.into_versions().0, value.clone());
            }
        }
        let record = Observation {
            seen: next,
            items: Some(count),
            signature: active.signature.clone(),
            looked_with: Some(active.signature),
            checked_at: Some(iso(tick.host.now)),
            error,
        };
        self.show(&key, &record);
        tick.history.record.watches.insert(key, record);
        tick.history.dirty = true;
    }
}
