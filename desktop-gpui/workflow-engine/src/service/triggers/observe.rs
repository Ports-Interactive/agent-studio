//! Edges observed after the first sample. Initial workspace history is never played as events.
use super::*;
use studio_domain::{Account, Message, Properties, Role, Settings, Status};

#[derive(Default)]
pub(super) struct Changes {
    chats: HashMap<String, String>,
    track_chats: bool,
    touched: BTreeSet<String>,
    runs: HashMap<String, String>,
    online: HashMap<String, bool>,
    exhausted: HashMap<String, bool>,
    usage_asked: Option<u64>,
}

fn chat_state(chat: &Chat) -> (String, Option<(&'static str, &Message)>) {
    let Some(reply) = chat
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant)
    else {
        return (String::new(), None);
    };
    let event = match reply.status {
        Status::Running => {
            if !studio_alerts::requests_attention(reply) {
                return (format!("running:{}", reply.id), None);
            }
            let id = ["questions", "elicitations"]
                .into_iter()
                .flat_map(|key| reply.list(key))
                .find(|q| q["status"] == "pending")
                .and_then(|q| q["id"].as_str())
                .unwrap_or("tool");
            return (
                format!("question:{}:{id}", reply.id),
                Some(("question", reply)),
            );
        }
        Status::Complete => "completed",
        Status::Error => "failed",
        Status::Cancelled => "stopped",
    };
    (format!("{event}:{}", reply.id), Some((event, reply)))
}

fn folded(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}
fn filters(config: &Value, id: &str, account: &Account) -> bool {
    let connection = text(&config["connectionId"]);
    if !connection.is_empty() {
        return connection == id;
    }
    let provider = text(&config["provider"]);
    provider.is_empty() || provider == account.provider.id()
}

type Points<'a> = Vec<(&'a Recipe, &'a StartPoint)>;

impl Changes {
    /// Losing a reading when a login changes is not a quota reset.
    pub(super) fn forget_usage(&mut self, id: &str) {
        self.exhausted.remove(id);
    }

    fn quota_reset(&mut self, id: &str, exhausted: bool) -> bool {
        self.exhausted.insert(id.to_owned(), exhausted) == Some(true) && !exhausted
    }

    pub(super) fn mark(&mut self, patch: &Patch) {
        if self.track_chats {
            self.touched
                .extend(patch.upsert.iter().map(|c| c.id.clone()));
        }
    }
    pub(super) fn observe(&mut self, tick: &Tick<'_>, active: &[&Recipe]) -> Vec<Queued> {
        let of = |kind: &str| {
            active
                .iter()
                .flat_map(|r| {
                    r.points
                        .iter()
                        .filter(move |p| p.kind == kind)
                        .map(|p| (*r, p))
                })
                .collect::<Points<'_>>()
        };
        let mut fires = vec![];
        self.chat_events(tick, &of("chat"), &mut fires);
        self.run_events(tick, &of("workflow"), &mut fires);
        self.computer_events(tick, &of("computer"), &mut fires);
        self.usage_events(tick, &of("usage"), &mut fires);
        fires
    }
    fn chat_events(&mut self, tick: &Tick<'_>, points: &Points<'_>, fires: &mut Vec<Queued>) {
        if points.is_empty() {
            self.track_chats = false;
            self.touched.clear();
            return;
        }
        let world = tick.host.world;
        if !self.track_chats {
            self.track_chats = true;
            self.touched.extend(world.order.iter().cloned());
        }
        if self.touched.is_empty() {
            return;
        }
        let mut hidden: Option<HashSet<&str>> = None;
        for id in std::mem::take(&mut self.touched) {
            let Some(chat) = tick.host.chat(&id) else {
                self.chats.remove(&id);
                continue;
            };
            let (state, output) = chat_state(chat);
            if self.chats.get(&id) == Some(&state) {
                continue;
            }
            let first = self.chats.insert(id, state.clone()).is_none();
            let Some((event, reply)) = output.filter(|_| !first) else {
                continue;
            };
            let env = chat.location.as_ref().map_or("", |l| l.target());
            let folder = chat.location.as_ref().map_or("", |l| l.path.as_str());
            let project = chat.get("worktree")["folder"].as_str().unwrap_or(folder);
            for (recipe, point) in points {
                let c = &point.config;
                if !list(&c["events"]).iter().any(|v| v == event) {
                    continue;
                }
                if c["workflowChats"] != true
                    && hidden
                        .get_or_insert_with(|| {
                            let mut set = HashSet::new();
                            for s in tick.index.summaries.values() {
                                set.extend(s.conversations.iter().map(String::as_str));
                                if s.kind == "run" && s.mode.as_deref() != Some("dynamic") {
                                    set.extend(s.listed.iter().map(String::as_str));
                                }
                            }
                            set
                        })
                        .contains(chat.id.as_str())
                {
                    continue;
                }
                let target = text(&c["environmentId"]);
                let required = text(&c["provider"]);
                let title = text(&c["title"]).trim();
                let path = text(&c["path"]);
                if !target.is_empty() && target != env
                    || !required.is_empty() && required != chat.settings.provider.id()
                    || !title.is_empty()
                        && !chat.title.to_lowercase().contains(&title.to_lowercase())
                    || !path.is_empty() && !folded(project).starts_with(&folded(path))
                {
                    continue;
                }
                let body = if event == "failed" {
                    reply.string("error").to_owned()
                } else {
                    reply.text()
                };
                let model = &reply.settings.as_ref().unwrap_or(&chat.settings).model;
                let mut payload = json!({"event":event,"conversationId":chat.id,"messageId":reply.id,"title":chat.title,
                  "reply":body,"provider":chat.settings.provider,"model":model,"folder":folder,"environmentId":env});
                if !reply.string("error").is_empty() {
                    payload["error"] = reply.get("error").clone();
                }
                fires.push(Queued::from_event(
                    recipe,
                    point,
                    tick.host.now,
                    &format!("chat:{state}"),
                    Event {
                        kind: "chat".into(),
                        text: body,
                        payload: Some(payload.into()),
                        ..Default::default()
                    },
                ));
            }
        }
        if self.chats.len() > world.chats.len() {
            self.chats.retain(|id, _| world.chats.contains_key(id));
        }
    }
    fn run_events(&mut self, tick: &Tick<'_>, points: &Points<'_>, fires: &mut Vec<Queued>) {
        for run in tick.index.summaries.values().filter(|s| s.kind == "run") {
            let Some(status) = run.status.as_ref() else {
                continue;
            };
            if self.runs.get(&run.id) == Some(status) {
                continue;
            }
            let before = self.runs.insert(run.id.clone(), status.clone());
            if before.is_none() || !matches!(status.as_str(), "completed" | "failed" | "stopped") {
                continue;
            }
            for (recipe, point) in points {
                let c = &point.config;
                if !list(&c["statuses"]).iter().any(|s| s == status) {
                    continue;
                }
                let id = text(&c["workflowId"]);
                if if id.is_empty() {
                    run.definition_id.as_ref() == Some(&recipe.id)
                } else {
                    run.definition_id.as_deref() != Some(id)
                } {
                    continue;
                }
                let mut payload = json!({"runId":run.id,"title":run.title,"status":status,
                    "mode":if run.mode.as_deref()==Some("dynamic"){"dynamic"}else{"static"}});
                if let Some(id) = &run.definition_id {
                    payload["workflowId"] = json!(id);
                }
                fires.push(Queued::from_event(
                    recipe,
                    point,
                    tick.host.now,
                    &format!("run:{}:{status}", run.id),
                    Event {
                        kind: "workflow".into(),
                        text: run.detail.clone(),
                        payload: Some(payload.into()),
                        ..Default::default()
                    },
                ));
            }
        }
        self.runs
            .retain(|id, _| tick.index.summaries.contains_key(id));
    }
    fn computer_events(&mut self, tick: &Tick<'_>, points: &Points<'_>, fires: &mut Vec<Queued>) {
        if points.is_empty() {
            return;
        }
        let host = &tick.host;
        for env in &host.fleet().environments {
            let Some(online) = host.online(&env.id) else {
                continue;
            };
            if self
                .online
                .insert(env.id.clone(), online)
                .is_none_or(|prev| prev == online)
            {
                continue;
            }
            let event = if online { "online" } else { "offline" };
            for (recipe, point) in points {
                let c = &point.config;
                let target = text(&c["environmentId"]);
                if c["event"] != event || !target.is_empty() && target != env.id {
                    continue;
                }
                let name = host.name(&env.id);
                let payload = json!({"environmentId":env.id,"computer":name,"event":event});
                fires.push(Queued::from_event(
                    recipe,
                    point,
                    host.now,
                    &format!("computer:{}:{event}:{}", env.id, host.now / 60_000),
                    Event {
                        kind: "computer".into(),
                        text: format!("{name} is {event}"),
                        payload: Some(payload.into()),
                        ..Default::default()
                    },
                ));
            }
        }
    }
    fn usage_events(&mut self, tick: &Tick<'_>, points: &Points<'_>, fires: &mut Vec<Queued>) {
        if points.is_empty() {
            return;
        }
        let host = &tick.host;
        let refresh = self
            .usage_asked
            .is_none_or(|at| host.now.saturating_sub(at) > 300_000);
        if refresh {
            self.usage_asked = Some(host.now);
        }
        for c in &host.fleet().connections {
            let Some(a) = host.fleet().account(&c.account_id) else {
                continue;
            };
            if !points.iter().any(|(_, p)| filters(&p.config, &c.id, a)) {
                continue;
            }
            if refresh || !self.exhausted.contains_key(&c.id) {
                tick.emit(
                    "refreshUsage",
                    json!({"connectionId":c.id,"provider":a.provider}),
                );
            }
            let s = Settings {
                provider: a.provider,
                connection_id: Some(c.id.clone()),
                ..Default::default()
            };
            let exhausted = host.exhausted(&s).is_some_and(|at| at > host.now);
            if !self.quota_reset(&c.id, exhausted) {
                continue;
            }
            for (recipe, point) in points.iter().filter(|(_, p)| filters(&p.config, &c.id, a)) {
                let payload = json!({"connectionId":c.id,"account":a.name,"provider":a.provider});
                fires.push(Queued::from_event(
                    recipe,
                    point,
                    host.now,
                    &format!("usage:{}:{}", c.id, host.now / 60_000),
                    Event {
                        kind: "usage".into(),
                        text: format!("{} has room again", a.name),
                        payload: Some(payload.into()),
                        ..Default::default()
                    },
                ));
            }
        }
    }
}

#[cfg(test)]
mod usage_tests {
    use super::Changes;

    #[test]
    fn replacing_a_limited_account_cannot_fire_a_quota_reset() {
        let mut seen = Changes::default();
        assert!(!seen.quota_reset("changed", true));
        assert!(!seen.quota_reset("kept", true));
        seen.forget_usage("changed");
        assert!(!seen.quota_reset("changed", false));
        assert!(seen.quota_reset("kept", false));
        assert!(!seen.quota_reset("kept", false));
        assert!(!seen.quota_reset("changed", true));
        assert!(seen.quota_reset("changed", false));
    }
}
