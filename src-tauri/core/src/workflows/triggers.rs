//! Triggers that watch what happens (docs/WORKFLOWS.md), as src/lib/workflow-triggers.ts has them: a
//! chat's reply ending or asking, a run ending, a computer coming online or going offline, an
//! account whose usage limit reset. The computer that runs a workflow's triggered runs watches,
//! keeping what it saw last; what it saw when it began watching starts nothing, so a restart never
//! replays the past. Each event has a key naming it, and the run it starts an id derived from that
//! key, so two computers seeing one event start one run.
use super::{
    chat::{folded, lowered, Chat},
    host::{Host, Listed},
    model::{
        trigger_config, ChatTrigger, ComputerTrigger, Mode, RunStatus, Summary, SummaryTrigger,
        TriggerKind, UsageTrigger, WorkflowTrigger,
    },
};
use crate::relay_sync::json::{message_text, text};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// How often the accounts watched are read again, since readings age.
const READ_EVERY: i64 = 5 * 60_000;

/// An event that starts a run.
#[derive(Clone, Debug, PartialEq)]
pub struct Fire {
    pub definition: String,
    pub node: String,
    pub kind: TriggerKind,
    pub key: String,
    pub text: String,
    pub payload: Value,
}

/// What this computer's triggers saw last.
#[derive(Default)]
pub struct TriggerWatch {
    chats: HashMap<String, String>,
    runs: HashMap<String, RunStatus>,
    online: HashMap<String, bool>,
    exhausted: HashMap<String, bool>,
    usage_asked_at: i64,
}

/// A trigger watched, with its settings.
struct Watched<T> {
    definition: String,
    node: String,
    config: T,
}
impl<T> Watched<T> {
    fn fire(&self, kind: TriggerKind, key: String, text: String, payload: Value) -> Fire {
        Fire {
            definition: self.definition.clone(),
            node: self.node.clone(),
            kind,
            key,
            text,
            payload,
        }
    }
}
fn of<T: serde::de::DeserializeOwned + Default>(
    watched: &[&Summary],
    kind: TriggerKind,
) -> Vec<Watched<T>> {
    let triggers = watched.iter().flat_map(|summary| {
        summary
            .triggers
            .iter()
            .map(move |trigger| (summary, trigger))
    });
    triggers
        .filter(|(_, trigger)| trigger.kind == kind)
        .map(|(summary, trigger): (_, &SummaryTrigger)| Watched {
            definition: summary.id.clone(),
            node: trigger.node_id.clone(),
            config: trigger_config(kind.word(), &trigger.config),
        })
        .collect()
}

impl TriggerWatch {
    /// What fired since the last look among `watched`, the definitions whose triggers this computer
    /// runs. `hidden` are the chats workflows and other chats' agents started.
    pub fn observe(
        &mut self,
        host: &dyn Host,
        watched: &[&Summary],
        runs: &[&Summary],
        hidden: &HashSet<String>,
    ) -> Vec<Fire> {
        let mut fires = Vec::new();
        self.chats(host, &of(watched, TriggerKind::Chat), hidden, &mut fires);
        self.runs(&of(watched, TriggerKind::Workflow), runs, &mut fires);
        self.computers(host, &of(watched, TriggerKind::Computer), &mut fires);
        self.usage(host, &of(watched, TriggerKind::Usage), &mut fires);
        fires
    }

    fn chats(
        &mut self,
        host: &dyn Host,
        triggers: &[Watched<ChatTrigger>],
        hidden: &HashSet<String>,
        fires: &mut Vec<Fire>,
    ) {
        if triggers.is_empty() {
            return;
        }
        for chat in host.chats() {
            let state = &chat.state;
            let before = self.chats.insert(chat.id.clone(), state.state.clone());
            let Some((event, reply)) = &state.event else {
                continue;
            };
            if before.is_none_or(|before| before == state.state) {
                continue;
            }
            let matching: Vec<_> = triggers
                .iter()
                .filter(|trigger| chat_matches(&trigger.config, &chat, event, hidden))
                .collect();
            let Some(read) = (!matching.is_empty())
                .then(|| host.chat(&chat.id))
                .flatten()
            else {
                continue;
            };
            let (said, payload) = chat_payload(&chat, &read, event, reply);
            for trigger in matching {
                let key = format!("chat:{}", state.state);
                let (said, payload) = (said.clone(), payload.clone());
                fires.push(trigger.fire(TriggerKind::Chat, key, said, payload));
            }
        }
    }

    fn runs(
        &mut self,
        triggers: &[Watched<WorkflowTrigger>],
        runs: &[&Summary],
        fires: &mut Vec<Fire>,
    ) {
        for run in runs {
            let Some(status) = run.status.filter(|_| run.is_run()) else {
                continue;
            };
            let before = self.runs.insert(run.id.clone(), status);
            if before.is_none_or(|before| before == status) || status.active() {
                continue;
            }
            for trigger in triggers {
                let config = &trigger.config;
                let own = run.definition_id.as_deref() == Some(&trigger.definition);
                // Any workflow's runs, but never its own unless it names itself.
                let follows = if config.workflow_id.is_empty() {
                    !own
                } else {
                    run.definition_id.as_ref() == Some(&config.workflow_id)
                };
                let ends = config.statuses.iter().any(|known| known == status.word());
                if !follows || !ends {
                    continue;
                }
                let mut payload = json!({
                    "runId": run.id,
                    "title": run.title,
                    "status": status,
                    "mode": run.mode.unwrap_or(Mode::Static),
                });
                if let Some(definition) = &run.definition_id {
                    payload["workflowId"] = definition.as_str().into();
                }
                let key = format!("run:{}:{status}", run.id);
                fires.push(trigger.fire(TriggerKind::Workflow, key, run.detail.clone(), payload));
            }
        }
    }

    fn computers(
        &mut self,
        host: &dyn Host,
        triggers: &[Watched<ComputerTrigger>],
        fires: &mut Vec<Fire>,
    ) {
        if triggers.is_empty() {
            return;
        }
        for computer in host.computers() {
            let Some(online) = computer.online else {
                continue;
            };
            let before = self.online.insert(computer.environment.clone(), online);
            if before.is_none_or(|before| before == online) {
                continue;
            }
            let event = if online { "online" } else { "offline" };
            for trigger in triggers {
                let wanted = &trigger.config.environment_id;
                if trigger.config.event != event
                    || !wanted.is_empty() && *wanted != computer.environment
                {
                    continue;
                }
                let minute = host.now().div_euclid(60_000);
                let key = format!("computer:{}:{event}:{minute}", computer.environment);
                let text = format!("{} is {event}", computer.name);
                let payload = json!({
                    "environmentId": computer.environment,
                    "computer": computer.name,
                    "event": event,
                });
                fires.push(trigger.fire(TriggerKind::Computer, key, text, payload));
            }
        }
    }

    fn usage(
        &mut self,
        host: &dyn Host,
        triggers: &[Watched<UsageTrigger>],
        fires: &mut Vec<Fire>,
    ) {
        if triggers.is_empty() {
            return;
        }
        let now = host.now();
        let takes = |config: &UsageTrigger, account: &super::host::Account| {
            if config.connection_id.is_empty() {
                config.provider.is_empty() || config.provider == account.provider
            } else {
                config.connection_id == account.connection
            }
        };
        let mut accounts = host.accounts();
        accounts.retain(|account| {
            triggers
                .iter()
                .any(|trigger| takes(&trigger.config, account))
        });
        if now - self.usage_asked_at > READ_EVERY {
            self.usage_asked_at = now;
            for account in &accounts {
                host.refresh_usage(Some(&account.connection), &account.provider);
            }
        }
        for account in &accounts {
            let reading = host.usage(Some(&account.connection), &account.provider);
            let until =
                reading.and_then(|reading| reading.exhausted_until(&account.provider, "", now));
            let exhausted = until.is_some();
            let before = self.exhausted.insert(account.connection.clone(), exhausted);
            if before != Some(true) || exhausted {
                continue;
            }
            for trigger in triggers
                .iter()
                .filter(|trigger| takes(&trigger.config, account))
            {
                let minute = now.div_euclid(60_000);
                let key = format!("usage:{}:{minute}", account.connection);
                let text = format!("{} has room again", account.name);
                let payload = json!({
                    "connectionId": account.connection,
                    "account": account.name,
                    "provider": account.provider,
                });
                fires.push(trigger.fire(TriggerKind::Usage, key, text, payload));
            }
        }
    }
}

fn chat_matches(
    config: &ChatTrigger,
    chat: &Listed,
    event: &str,
    hidden: &HashSet<String>,
) -> bool {
    let place = chat.location.as_ref();
    let environment = place.map(|place| {
        let execution = place.execution_environment_id.as_ref();
        execution.unwrap_or(&place.environment_id).as_str()
    });
    let title = lowered(&config.title);
    let project = chat.project.as_deref().unwrap_or_default();
    config.events.iter().any(|known| known == event)
        && (config.workflow_chats || !hidden.contains(&chat.id))
        && (config.environment_id.is_empty()
            || config.environment_id == environment.unwrap_or_default())
        // A chat in a git worktree is a chat of the folder it was started in.
        && (config.path.is_empty() || folded(project).starts_with(&folded(&config.path)))
        && (config.provider.is_empty()
            || Some(config.provider.as_str()) == text(&chat.settings, "provider"))
        && (title.is_empty() || chat.title.to_lowercase().contains(&title))
}

/// What a chat's event hands the run it starts: the reply's text, or its error.
fn chat_payload(chat: &Listed, read: &Chat, event: &str, reply: &str) -> (String, Value) {
    let message = read.message(reply).unwrap_or(&Value::Null);
    let error = text(message, "error");
    let said = if event == "failed" {
        error.unwrap_or_default().to_owned()
    } else {
        message_text(message)
    };
    let place = chat.location.clone().unwrap_or_default();
    let model = text(&message["settings"], "model").or(text(&chat.settings, "model"));
    let mut payload = json!({
        "event": event,
        "conversationId": chat.id,
        "messageId": reply,
        "title": chat.title,
        "reply": said,
        "provider": text(&chat.settings, "provider"),
        "model": model.unwrap_or_default(),
        "folder": place.path,
        "environmentId": place.execution_environment_id.unwrap_or(place.environment_id),
    });
    if let Some(error) = error.filter(|error| !error.is_empty()) {
        payload["error"] = error.into();
    }
    (said, payload)
}

/// The id of the run an event starts: the same on every computer that sees it.
pub fn run_id(fire: &Fire) -> String {
    super::model::event_run_id(&fire.definition, &fire.node, &fire.key)
}

/// What a Watch trigger's change names itself by.
pub fn change_key(item: &super::watch::Item, previous: &str) -> String {
    format!("watch:{}:{previous}>{}", item.id, item.version)
}
