//! Claude Code's own messages between sessions (requested 2026-12-07, after a chat asked to write
//! to another chat sent its message with SendMessage, and neither the sidebar nor the chat that
//! read it showed anything, while the answer it got back started a turn nobody saw). Each Claude
//! session takes other sessions' messages on a pipe of its own, which its `init` line names
//! (`messaging_socket_path`), and lists itself by name in its CLI's `sessions` folder, where
//! SendMessage finds the session a name means. So what a chat's CLI prints tells which session is
//! the chat's, which chat a message went to (the call's `to`: a name, or `uds:` and a pipe) and
//! when its reader took it: the CLI replays a message it takes as a user line of its own,
//! `origin.kind: "peer"`, as its model is about to read it. Of that folder, Agent Studio reads the
//! sessions' JSON files alone.

use super::Broker;
use crate::pool::OutputObserver;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// What follows a message's body when its sender handled content other people wrote, which the
/// CLI that takes it adds for its model alone.
const OTHERS_CONTENT: &str = "<artifact-content-authored-by-others/>";

/// A chat's Claude session, as its CLI's `init` line names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub session: String,
    /// The pipe it takes other sessions' messages on.
    pub socket: Option<String>,
}

/// A message from another session, as the CLI that takes it replays it.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    /// The id of the user line the CLI replays it as, which its transcript keeps too.
    pub uuid: String,
    /// Claude Code's id of the message, which its sender's call reported.
    pub id: String,
    /// The pipe of the session that sent it.
    pub from: Option<String>,
    /// That session's name.
    pub name: Option<String>,
    pub text: String,
}

/// A session a SendMessage call wrote to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// By the pipe it takes messages on.
    Socket(String),
    /// By its id.
    Session(String),
}

/// The session a chat's CLI runs and its pipe, from its `init` line.
pub fn session(value: &Value) -> Option<Peer> {
    if value["type"] != "system"
        || value["subtype"] != "init"
        || !value["parent_tool_use_id"].is_null()
    {
        return None;
    }
    Some(Peer {
        session: value["session_id"]
            .as_str()
            .filter(|id| !id.is_empty())?
            .into(),
        socket: value["messaging_socket_path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(Into::into),
    })
}

/// A message another session sent, from the user line the CLI replays it as.
pub fn received(value: &Value) -> Option<Received> {
    let origin = &value["origin"];
    if value["type"] != "user" || !value["parent_tool_use_id"].is_null() || origin["kind"] != "peer"
    {
        return None;
    }
    let content = &value["message"]["content"];
    let text = match origin["body"].as_str() {
        Some(body) => body.to_string(),
        None => tagged(content.as_str().or_else(|| content[0]["text"].as_str())?)?,
    };
    Some(Received {
        uuid: value["uuid"].as_str().filter(|id| !id.is_empty())?.into(),
        id: origin["msg_id"]
            .as_str()
            .filter(|id| !id.is_empty())?
            .into(),
        from: origin["from"]
            .as_str()
            .and_then(|from| from.strip_prefix("uds:"))
            .filter(|path| !path.is_empty())
            .map(Into::into),
        name: origin["name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(Into::into),
        text: body(&text),
    })
}

/// The body of the `<cross-session-message>` the CLI wraps a message in, for a line without its
/// origin's own copy.
fn tagged(content: &str) -> Option<String> {
    let start = content.find("<cross-session-message")?;
    let rest = &content[start..];
    let open = rest.find('>')? + 1;
    let close = rest.find("</cross-session-message>")?;
    (open <= close).then(|| rest[open..close].to_string())
}

/// A message's own words, without what the CLI adds for its model.
fn body(text: &str) -> String {
    let own = text.find(OTHERS_CONTENT).map_or(text, |at| &text[..at]);
    own.trim().to_string()
}

/// The SendMessage calls a line of the sender's CLI makes, by call id, with whom each writes to.
fn calls(value: &Value) -> Vec<(String, String)> {
    if value["type"] != "assistant" {
        return vec![];
    }
    let Some(content) = value["message"]["content"].as_array() else {
        return vec![];
    };
    content
        .iter()
        .filter(|item| item["type"] == "tool_use" && item["name"] == "SendMessage")
        .filter_map(|item| {
            let input = &item["input"];
            // SendMessage also writes to the session's own sub-agents and teammates.
            if input["recipient_kind"]
                .as_str()
                .is_some_and(|kind| kind != "name" && kind != "session")
            {
                return None;
            }
            let to = input["to"]
                .as_str()
                .or_else(|| input["recipient"].as_str())?;
            Some((item["id"].as_str()?.to_string(), to.trim().to_string()))
        })
        .collect()
}

/// The calls a line of the sender's CLI answers, each with the id Claude Code gave the message
/// it sent, none for a call that sent none.
fn answers(value: &Value) -> Vec<(String, Option<String>)> {
    if value["type"] != "user" {
        return vec![];
    }
    let Some(content) = value["message"]["content"].as_array() else {
        return vec![];
    };
    let result = &value["tool_use_result"];
    let id = (result["success"] == true)
        .then(|| result["msg_id"].as_str())
        .flatten()
        .filter(|id| !id.is_empty());
    content
        .iter()
        .filter(|item| item["type"] == "tool_result")
        .filter_map(|item| item["tool_use_id"].as_str())
        .map(|call| (call.to_string(), id.map(Into::into)))
        .collect()
}

/// The sessions a name means in a CLI's list of sessions (`sessions`), by their pipes, else ids.
pub fn lookup(sessions: &Path, name: &str) -> Vec<Target> {
    let Ok(entries) = std::fs::read_dir(sessions) else {
        return vec![];
    };
    let mut found = vec![];
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let Some(value) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            continue;
        };
        if value["name"].as_str().map(str::trim) != Some(name) {
            continue;
        }
        if let Some(socket) = value["messagingSocketPath"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            found.push(Target::Socket(socket.into()));
        } else if let Some(session) = value["sessionId"].as_str().filter(|s| !s.is_empty()) {
            found.push(Target::Session(session.into()));
        }
    }
    found
}

/// Follows what `conversation`'s CLI prints about these messages, whether a reply reads its output
/// or its process waits parked between replies, before `inner` sees each line. `sessions` is its
/// CLI's list of sessions, where a call's name for a session is looked up: none for a CLI whose
/// list this computer does not read (inside WSL), whose messages are known once read. The broker
/// hears when the CLI has gone, once its process drops its output reader and with it this.
pub fn observer(
    broker: Arc<Broker>,
    conversation: String,
    sessions: Option<PathBuf>,
    inner: Option<OutputObserver>,
) -> OutputObserver {
    let follow = Follow {
        broker,
        conversation,
        sessions,
        socket: Mutex::default(),
        calls: Mutex::default(),
    };
    Arc::new(move |line: &str| {
        if let Some(inner) = &inner {
            inner(line);
        }
        follow.line(line);
    })
}

/// What one CLI of a chat printed about messages between sessions.
struct Follow {
    broker: Arc<Broker>,
    conversation: String,
    sessions: Option<PathBuf>,
    /// The pipe its `init` line named.
    socket: Mutex<Option<String>>,
    /// Its SendMessage calls not answered yet, with whom each writes to.
    calls: Mutex<HashMap<String, String>>,
}

impl Follow {
    fn line(&self, line: &str) {
        // Most lines are none of these.
        if !line.contains("messaging_socket_path")
            && !line.contains("SendMessage")
            && !line.contains("msg_id")
        {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if let Some(peer) = session(&value) {
            *self.socket.lock().unwrap_or_else(PoisonError::into_inner) = peer.socket.clone();
            self.broker.peer(&self.conversation, peer);
            return;
        }
        if let Some(received) = received(&value) {
            self.broker.native_read(&self.conversation, &received);
            return;
        }
        let mut pending = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        pending.extend(calls(&value));
        for (call, message) in answers(&value) {
            let (Some(to), Some(message)) = (pending.remove(&call), message) else {
                continue;
            };
            match to.strip_prefix("uds:") {
                Some(socket) => self.broker.native_sent(
                    &self.conversation,
                    &message,
                    &[Target::Socket(socket.into())],
                ),
                // Its list of sessions is read off the output reader's thread.
                None => {
                    if let Some(folder) = self.sessions.clone() {
                        let (broker, from) = (self.broker.clone(), self.conversation.clone());
                        tauri::async_runtime::spawn_blocking(move || {
                            broker.native_sent(&from, &message, &lookup(&folder, &to));
                        });
                    }
                }
            }
        }
    }
}

impl Drop for Follow {
    fn drop(&mut self) {
        let socket = self
            .socket
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        self.broker
            .peer_ended(&self.conversation, socket.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A message as the CLI that takes it while idle replays it (Claude Code 2.1.337).
    pub(crate) fn idle_message() -> Value {
        json!({"type":"user","message":{"role":"user","content":"Another Claude session sent a message:\n<cross-session-message from=\"uds:\\\\.\\pipe\\LOCAL\\cc-msg-19dd\" from-name=\"peer-probe-sender-09\" from-mode=\"bypass\">\nprobe two, reply with OK\n</cross-session-message>\n\nThis came from another Claude session."},"session_id":"4db1","parent_tool_use_id":null,"uuid":"a50e6b38-acd6-4d5a-8e6a-5547dc26f41d","isReplay":true,"isSynthetic":true,"origin":{"kind":"peer","from":"uds:\\\\.\\pipe\\LOCAL\\cc-msg-19dd","msg_id":"2a07d722","name":"peer-probe-sender-09","fromMode":"bypass","body":"probe two, reply with OK","verifiedLocal":true}})
    }

    #[test]
    fn reads_a_sessions_pipe_and_the_messages_it_takes() {
        let init = json!({"type":"system","subtype":"init","session_id":"b347","messaging_socket_path":"\\\\.\\pipe\\LOCAL\\cc-msg-19dd","parent_tool_use_id":null});
        assert_eq!(
            session(&init),
            Some(Peer {
                session: "b347".into(),
                socket: Some(r"\\.\pipe\LOCAL\cc-msg-19dd".into())
            })
        );
        let message = received(&idle_message()).unwrap();
        assert_eq!(message.uuid, "a50e6b38-acd6-4d5a-8e6a-5547dc26f41d");
        assert_eq!(message.id, "2a07d722");
        // The sender's pipe, as its own init line names it.
        assert_eq!(message.from.as_deref(), Some(r"\\.\pipe\LOCAL\cc-msg-19dd"));
        assert_eq!(message.name.as_deref(), Some("peer-probe-sender-09"));
        assert_eq!(message.text, "probe two, reply with OK");
        // A message taken during a turn comes without the preamble, in the same shape.
        let during = json!({"type":"user","message":{"role":"user","content":"<cross-session-message from=\"uds:x\" from-name=\"s\" from-mode=\"bypass\">\nprobe one\n</cross-session-message>"},"parent_tool_use_id":null,"uuid":"6e8f","origin":{"kind":"peer","from":"uds:x","msg_id":"1457","name":"s"}});
        let during = received(&during).unwrap();
        assert_eq!(
            (during.text.as_str(), during.from.as_deref()),
            ("probe one", Some("x"))
        );
        // What the CLI adds for its model when the sender handled others' content stays out.
        let mut marked = idle_message();
        marked["origin"]["body"] = json!("Here it is.\n\n<artifact-content-authored-by-others/>\nThe session that sent this message has handled Artifact content");
        assert_eq!(received(&marked).unwrap().text, "Here it is.");
        // Nothing else is a message from another session: the user's own, a sub-agent's.
        let mut human = idle_message();
        human["origin"] = json!({"kind":"human"});
        assert_eq!(received(&human), None);
        let mut child = idle_message();
        child["parent_tool_use_id"] = json!("toolu_1");
        assert_eq!(received(&child), None);
    }

    #[test]
    fn pairs_a_send_with_the_id_its_answer_gives() {
        let call = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_01YY","name":"SendMessage","input":{"to":"peer-probe-receiver-aa","message":"probe one","summary":"probe one","type":"message","recipient":"peer-probe-receiver-aa","recipient_kind":"name","content":"probe one"}}]},"parent_tool_use_id":null});
        assert_eq!(
            calls(&call),
            vec![(
                "toolu_01YY".to_string(),
                "peer-probe-receiver-aa".to_string()
            )]
        );
        let answer = json!({"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_01YY","type":"tool_result","content":[{"type":"text","text":"{\"success\":true}"}]}]},"parent_tool_use_id":null,"tool_use_result":{"success":true,"message":"“probe one” → peer-probe-receiver-aa","msg_id":"14574887"}});
        assert_eq!(
            answers(&answer),
            vec![("toolu_01YY".to_string(), Some("14574887".to_string()))]
        );
        let mut failed = answer.clone();
        failed["tool_use_result"] = json!({"success":false,"message":"No session named that"});
        assert_eq!(answers(&failed), vec![("toolu_01YY".to_string(), None)]);
    }

    #[test]
    fn finds_a_session_by_name_in_the_clis_list_alone() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder.path().join("32344.json"),
            r#"{"pid":32344,"sessionId":"4db1","name":"peer-probe-receiver-aa","messagingSocketPath":"\\\\.\\pipe\\LOCAL\\cc-msg-2734"}"#,
        )
        .unwrap();
        std::fs::write(
            folder.path().join("29440.json"),
            r#"{"pid":29440,"sessionId":"b347","name":"peer-probe-sender-09"}"#,
        )
        .unwrap();
        // Only the sessions' JSON files are read.
        std::fs::write(folder.path().join("32344.key"), "peer-probe-receiver-aa").unwrap();
        assert_eq!(
            lookup(folder.path(), "peer-probe-receiver-aa"),
            vec![Target::Socket(r"\\.\pipe\LOCAL\cc-msg-2734".into())]
        );
        assert_eq!(
            lookup(folder.path(), "peer-probe-sender-09"),
            vec![Target::Session("b347".into())]
        );
        assert!(lookup(folder.path(), "nobody").is_empty());
        assert!(lookup(&folder.path().join("missing"), "nobody").is_empty());
    }
}
