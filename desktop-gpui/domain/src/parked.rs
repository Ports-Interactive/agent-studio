//! Durable events from parked native processes. A host can report more work
//! after the reply that started it has finished, or start a new turn itself.
use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PeerReply {
    pub conversation_id: String,
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peer: Option<Peer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    report: Option<Report>,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Peer {
    chat_id: Option<String>,
    name: String,
    text: String,
    at: u64,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
struct Report {
    kind: Option<String>,
    text: String,
    at: u64,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Adoption {
    /// Window already attached or the reply finished before the notification.
    AlreadyRecorded,
    /// A saved or newly added reply waiting for the host's event feed.
    Follow,
}

impl PeerReply {
    fn message(self) -> Result<(Message, u64), String> {
        let (mut message, at, field, info) = match (self.peer, self.report) {
            (Some(peer), None) => {
                let mut from = json!({"name":peer.name});
                if let Some(chat) = peer.chat_id.filter(|id| uuid(id).is_ok()) {
                    from["chatId"] = json!(chat)
                }
                (Message::user(peer.text, peer.at), peer.at, "fromChat", from)
            }
            (None, Some(event)) => {
                let kind = match event.kind.as_deref() {
                    Some("monitor") => "monitor",
                    Some("command") => "command",
                    _ => "work",
                };
                (
                    Message::user(event.text, event.at),
                    event.at,
                    "fromWork",
                    json!({"kind":kind}),
                )
            }
            _ => return Err("Expected one incoming message.".into()),
        };
        message.extra.insert(field.into(), info);
        Ok((message, at))
    }
}

impl Store {
    /// Bind to the process which answered the last message. A user may already
    /// have picked another connection for the next ordinary turn.
    pub fn adopt_peer(&mut self, peer: PeerReply, environment: &str) -> Result<Adoption, String> {
        let id = peer.conversation_id.clone();
        let run = peer.run_id.clone();
        uuid(&id)?;
        uuid(&run)?;
        if self.owner(&run).is_some_and(|owner| owner != id) {
            return Err("Run belongs to another chat.".into());
        }
        let original = self.get(&id).ok_or("Conversation unavailable.")?;
        if self.is_light(&id) {
            return Err("Loading saved work.".into());
        }
        let (message, at) = peer.message()?;
        let existing = original
            .messages
            .iter()
            .find(|m| m.run_id.as_deref() == Some(&run));
        let last = existing.or_else(|| {
            original
                .messages
                .iter()
                .rev()
                .find(|m| m.role == Role::Assistant && m.settings.is_some())
        });
        let settings = last
            .and_then(|m| m.settings.as_ref())
            .unwrap_or(&original.settings);
        if settings
            .connection_id
            .as_ref()
            .and_then(|c| self.meta.fleet.connection(c))
            .is_none_or(|c| self.meta.fleet.host_of(&c.environment_id) != environment)
        {
            return Err("The reply belongs to another computer.".into());
        }
        if let Some(m) = existing {
            if !m.running() || self.owner(&run).is_some() {
                return Ok(Adoption::AlreadyRecorded);
            }
        } else {
            let mut response = Message::reply(settings.clone(), at);
            response.run_id = Some(run.clone());
            response.extra.insert(
                "modelName".into(),
                json!(last.map_or("", |m| m.string("modelName"))),
            );
            if let Some(label) = last
                .map(|m| m.string("executionLabel"))
                .filter(|l| !l.is_empty())
            {
                response.extra.insert("executionLabel".into(), json!(label));
            }
            let chat = self.edit(&id).expect("loaded chat");
            chat.extra.remove("rewind");
            if chat.archived() {
                chat.extra.insert("archived".into(), json!(false));
            }
            if let Some(previous) = chat.messages.last_mut().filter(|m| {
                m.role == Role::Assistant
                    && m.get("usageLimit").is_object()
                    && m.get("autoContinue").is_object()
                    && m.get("autoContinue")["off"] != true
            }) {
                let recipe = &mut Arc::make_mut(previous).extra["autoContinue"];
                recipe["off"] = json!(true);
                recipe["changedAt"] = json!(message.created_at);
            }
            chat.updated_at.clone_from(&message.created_at);
            chat.messages.push(Arc::new(message));
            chat.messages.push(Arc::new(response));
        }
        self.follow(&id, &run)?;
        Ok(Adoption::Follow)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Outcome {
    Tool { tool: Value },
    Workflow { native_workflows: Value },
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaterWork {
    pub conversation_id: String,
    pub run_id: String,
    #[serde(flatten)]
    pub outcome: Outcome,
}
impl LaterWork {
    pub fn terminal(&self) -> bool {
        matches!(&self.outcome,Outcome::Tool{tool} if tool["parentId"].is_null()&&tool["status"]!="running")
    }
}
impl Store {
    /// No prose or request from the ordinary stream may mutate a completed
    /// answer. Only the host's recorded tool or workflow outcome belongs here.
    pub fn later_work(&mut self, record: LaterWork, environment: &str) -> Result<Update, String> {
        let LaterWork {
            conversation_id: id,
            run_id: run,
            mut outcome,
        } = record;
        if !outcome.normalize() {
            return Ok(Update::Ignored);
        }
        if self.is_light(&id) {
            return Err("Loading saved work.".into());
        }
        let Some(chat) = self.get(&id) else {
            return Ok(Update::Ignored);
        };
        let Some(index) = chat
            .messages
            .iter()
            .rposition(|m| m.role == Role::Assistant && m.run_id.as_deref() == Some(&run))
        else {
            return Ok(Update::Ignored);
        };
        let original = &chat.messages[index];
        let settings = original.settings.as_ref().unwrap_or(&chat.settings);
        if settings
            .connection_id
            .as_deref()
            .and_then(|c| self.meta.fleet.connection(c))
            .is_none_or(|c| self.meta.fleet.host_of(&c.environment_id) != environment)
        {
            return Err("The reply belongs to another computer.".into());
        }
        if self.owner(&run) == Some(id.as_str()) {
            return Ok(self.apply(
                &run,
                match outcome {
                    Outcome::Tool { tool } => Event::Tool { tool },
                    Outcome::Workflow { native_workflows } => {
                        Event::NativeWorkflow { native_workflows }
                    }
                },
            ));
        }
        let mut message = original.as_ref().clone();
        let result = Activity::from_message(&message).later(&mut message, outcome);
        if result.persisted() {
            self.edit(&id).expect("loaded chat").messages[index] = Arc::new(message);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn asleep() -> (Store, String, String, String, String) {
        let host = new_id();
        let conn = new_id();
        let mut store = Store::default();
        store.meta_mut().fleet.connections.push(Connection {
            id: conn.clone(),
            environment_id: host.clone(),
            account_id: new_id(),
            profile: "isolated".into(),
            extra: Fields::new(),
        });
        let previous = Settings {
            provider: Provider::Claude,
            connection_id: Some(conn.clone()),
            model: "opus".into(),
            ..Default::default()
        };
        let mut chat = Chat::new(
            Settings {
                provider: Provider::Codex,
                connection_id: Some(new_id()),
                ..Default::default()
            },
            None,
            1,
        );
        chat.extra.insert("archived".into(), json!(true));
        chat.extra.insert("rewind".into(), json!({}));
        let mut response = Message::reply(previous, 2);
        let run = response.run_id.clone().unwrap();
        response.extra.insert("modelName".into(), json!("Opus"));
        response
            .extra
            .insert("executionLabel".into(), json!("Test host"));
        response.finish(Status::Complete, None, Some(420));
        chat.messages.push(Arc::new(response));
        let id = chat.id.clone();
        store.insert(chat).unwrap();
        store.saved(store.revision());
        (store, host, id, run, conn)
    }
    #[test]
    fn peer_binds_old_account_once_and_preserves_next_choice() {
        let (mut store, host, id, _, conn) = asleep();
        let who = new_id();
        let run = new_id();
        let value = json!({"conversationId":id,"runId":run,"peer":{"at":2000,"name":"Analyst","text":"Ready","chatId":who}});
        let turn: PeerReply = decode(value).unwrap();
        assert!(store.adopt_peer(turn.clone(), &new_id()).is_err());
        assert!(!store.unsaved());
        assert_eq!(store.adopt_peer(turn.clone(), &host), Ok(Adoption::Follow));
        let chat = store.get(&id).unwrap();
        assert!(!chat.archived() && chat.get("rewind").is_null());
        assert_eq!(chat.settings.provider, Provider::Codex);
        assert_eq!(chat.messages[1].get("fromChat")["chatId"], who);
        assert_eq!(chat.messages[1].text(), "Ready");
        let reply = chat.running().unwrap();
        assert_eq!(
            reply.settings.as_ref().unwrap().connection_id.as_ref(),
            Some(&conn)
        );
        assert_eq!(reply.string("modelName"), "Opus");
        assert_eq!(reply.string("executionLabel"), "Test host");
        assert_eq!(
            store.adopt_peer(turn.clone(), &host),
            Ok(Adoption::AlreadyRecorded)
        );
        assert_eq!(
            store.apply(
                &run,
                Event::Text {
                    text: "Acknowledged".into()
                }
            ),
            Update::Changed
        );
        store.finish(&run, Status::Complete, None, Some(14), 2014);
        assert_eq!(store.adopt_peer(turn, &host), Ok(Adoption::AlreadyRecorded));
        assert_eq!(store.get(&id).unwrap().messages.len(), 3);
    }
    #[test]
    fn requires_one_trigger_and_names_a_monitor_turn() {
        let (mut store, host, id, _, _) = asleep();
        let mut data = json!({"conversationId":id,"runId":new_id(),"report":{"at":830,"text":"Watcher","kind":"monitor"},"peer":{"at":800,"name":"Unrelated","text":"Chat"}});
        assert!(
            store
                .adopt_peer(decode(data.clone()).unwrap(), &host)
                .is_err()
        );
        assert!(!store.unsaved());
        data["peer"] = Value::Null;
        store.adopt_peer(decode(data).unwrap(), &host).unwrap();
        let chat = store.get(&id).unwrap();
        assert_eq!(chat.messages[1].get("fromWork")["kind"], "monitor");
        assert_eq!(chat.messages[1].text(), "Watcher");
        assert_eq!(chat.updated_at, iso(830));
    }
    #[test]
    fn late_events_fix_only_the_original_activity() {
        let (mut store, host, id, run, _) = asleep();
        let task = |revision, status| {
            decode(json!({"kind":"tool","conversationId":id,"runId":run,"tool":{"id":"test","revision":revision,"category":"tool","name":"Bash","status":status,"background":true,"facts":[],"sources":[],"agents":[]}})).unwrap()
        };
        assert!(store.later_work(task(1, "running"), &new_id()).is_err());
        assert_eq!(
            store.later_work(task(1, "running"), &host),
            Ok(Update::Changed)
        );
        let copy = store.snapshot(&id).unwrap();
        assert_eq!(
            store.later_work(task(2, "complete"), &host),
            Ok(Update::Changed)
        );
        let before = store.revision();
        assert_eq!(
            store.later_work(task(1, "running"), &host),
            Ok(Update::Ignored)
        );
        assert_eq!(
            store.later_work(task(3, "running"), &host),
            Ok(Update::Ignored)
        );
        assert_eq!(store.revision(), before);
        assert_eq!(
            store.apply(
                &run,
                Event::Text {
                    text: "Lost".into()
                }
            ),
            Update::Ignored
        );
        assert_eq!(
            copy.messages[0].blocks[0].tool().unwrap()["status"],
            "running"
        );
        let chat = store.get(&id).unwrap();
        assert!(chat.archived() && chat.running().is_none());
        assert_eq!(chat.updated_at, iso(1));
        assert_eq!(
            chat.messages[0].blocks[0].tool().unwrap()["status"],
            "complete"
        );
        assert_eq!(chat.messages[0].get("durationMs"), 420);
    }
}
