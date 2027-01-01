//! Triggers that watch what happens, as src/lib/workflow-triggers.ts has them: a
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
use crate::{
    relay_sync::json::{message_text, text},
    started_chats::{through, Asker},
};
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
    /// runs. `hidden` are the chats workflows started.
    pub fn observe(
        &mut self,
        host: &dyn Host,
        watched: &[&Summary],
        runs: &[&Summary],
        hidden: &HashSet<String>,
    ) -> Vec<Fire> {
        let mut fires = Vec::new();
        let triggers = of(watched, TriggerKind::Chat);
        self.chats(host, &triggers, runs, hidden, &mut fires);
        self.runs(&of(watched, TriggerKind::Workflow), runs, &mut fires);
        self.computers(host, &of(watched, TriggerKind::Computer), &mut fires);
        self.usage(host, &of(watched, TriggerKind::Usage), &mut fires);
        fires
    }

    fn chats(
        &mut self,
        host: &dyn Host,
        triggers: &[Watched<ChatTrigger>],
        runs: &[&Summary],
        hidden: &HashSet<String>,
        fires: &mut Vec<Fire>,
    ) {
        if triggers.is_empty() {
            return;
        }
        let chats = host.chats();
        for chat in &chats {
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
                .filter(|trigger| chat_matches(&trigger.config, chat, event, hidden))
                .collect();
            let Some(read) = (!matching.is_empty())
                .then(|| host.chat(&chat.id))
                .flatten()
            else {
                continue;
            };
            let had = had_done(&read, reply);
            let (said, payload) = chat_payload(chat, &read, event, reply);
            let matching = matching.into_iter();
            for trigger in matching.filter(|own| !did_itself(&own.definition, &had, runs)) {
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
    // Nor is it the user's news what a chat does for another chat's agent.
    let is_theirs = chat.works_for.is_none() && !hidden.contains(&chat.id);
    config.events.iter().any(|known| known == event)
        && (config.workflow_chats || is_theirs)
        && (config.environment_id.is_empty()
            || config.environment_id == environment.unwrap_or_default())
        // A chat in a git worktree is a chat of the folder it was started in.
        && (config.path.is_empty() || folded(project).starts_with(&folded(&config.path)))
        && (config.provider.is_empty()
            || Some(config.provider.as_str()) == text(&chat.settings, "provider"))
        && (title.is_empty() || chat.title.to_lowercase().contains(&title))
}

/// The chats through whose agents a reply of one came to be, that one first, and the workflow whose step asked for
/// it: the message it answers names them, whatever became of those chats since (`hadDone`).
fn had_done(chat: &Chat, reply: &str) -> Vec<String> {
    let asked = Asker::replying(chat.body(), Some(reply)).message;
    let above = asked.map(|asked| through(chat.body(), Some(&asked)));
    let mut had = vec![chat.id().to_owned()];
    had.extend(above.into_iter().flatten());
    had
}
/// Whether a run of this workflow had that done which a chat ended: by a step of its own, or through the agent of a
/// chat of its. It would start again by it, run after run, and a workflow sets off itself only by a trigger that
/// names it (`didItself`).
fn did_itself(definition: &str, had: &[String], runs: &[&Summary]) -> bool {
    let had = |id: &str| had.iter().any(|own| own == id);
    let runs = runs.iter().filter(|run| run.is_run());
    let mut its = runs.filter(|run| run.definition_id.as_deref() == Some(definition));
    had(definition) || its.any(|run| run.owned_chats().any(|own| had(own)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::model::{summarize, Doc, DocKind};
    use std::sync::Arc;

    fn chat(id: &str, works_for: Option<&str>) -> Arc<Listed> {
        Arc::new(Listed {
            id: id.into(),
            works_for: works_for.map(str::to_owned),
            ..Listed::default()
        })
    }

    #[test]
    fn a_chat_trigger_takes_what_a_chat_does_for_an_agent_only_where_asked_to() {
        let config = |workflow_chats: bool| ChatTrigger {
            events: vec!["completed".into()],
            workflow_chats,
            ..ChatTrigger::default()
        };
        let its_own = HashSet::from(["w".to_owned()]);
        let takes = |chat: &Listed, workflow_chats: bool| {
            chat_matches(&config(workflow_chats), chat, "completed", &its_own)
        };
        for (chat, theirs) in [
            (chat("b", None), true),
            (chat("w", None), false),
            (chat("b", Some("a")), false),
        ] {
            assert_eq!((takes(&chat, false), takes(&chat, true)), (theirs, true));
        }
    }

    #[test]
    fn a_workflow_is_not_set_off_by_what_its_own_runs_had_done() {
        let run = |definition: &str, chat: &str| {
            let doc = Doc {
                id: format!("run of {definition}"),
                kind: DocKind::Run,
                revision: 1,
                updated_at: String::new(),
                body: json!({
                    "mode": "static", "title": "Report", "status": "running",
                    "definition": {"id": definition},
                    "agents": [{"conversationId": chat}],
                }),
            };
            summarize(&doc)
        };
        let runs = [run("this", "its"), run("other", "theirs")];
        let runs: Vec<&Summary> = runs.iter().collect();
        assert_eq!(runs[0].owned_chats().collect::<Vec<_>>(), ["its"]);
        // Each with how it was asked last what it answered.
        let chat = |id: &str, asked: Value| {
            let mut message = json!({"id": "asked", "role": "user"});
            let more = asked.as_object().unwrap().clone();
            message.as_object_mut().unwrap().extend(more);
            let reply = json!({"id": "last", "role": "assistant"});
            Chat::new(Arc::new(json!({"id": id, "messages": [message, reply]})))
        };
        // What the agent of a chat writes to another, and through whose agents that had come to it.
        let wrote = |through: &[&str]| json!({"senders": [{"chatId": through[0]}], "askedThrough": through});
        let needs = |through: &[&str]| {
            let mut asked = wrote(through);
            asked["answerTo"] = through[0].into();
            asked
        };
        let chats = [
            chat("its", json!({})),
            chat("asked by its", needs(&["its"])),
            chat("notes", json!({})),
            chat("written to by its", wrote(&["its"])),
            chat(
                "written to by a step",
                json!({"sentBy": "workflow", "askedThrough": ["this"]}),
            ),
            chat(
                "written to by another's",
                json!({"sentBy": "workflow", "askedThrough": ["other"]}),
            ),
            chat("asked in turn", needs(&["asked by its", "its"])),
            chat("through one that was deleted", needs(&["gone", "its"])),
            // What another user of the same chat has it do is none of the run's.
            chat("for its user", needs(&["asked by its"])),
            chat("asked by theirs", needs(&["theirs"])),
        ];
        let did: Vec<&str> = chats
            .iter()
            .filter(|chat| did_itself("this", &had_done(chat, "last"), &runs))
            .map(Chat::id)
            .collect();
        assert_eq!(
            did,
            [
                "its",
                "asked by its",
                "written to by its",
                "written to by a step",
                "asked in turn",
                "through one that was deleted"
            ]
        );
    }
}
