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
//!
//! Not every message is taken, nor replayed under its own id (seen with Claude Code 2.1.339 on
//! 2026-12-08, while looking for an envelope that never left the sidebar). Several of one session's
//! that begin a turn are read together, under the id of the first. One sent between sessions in
//! different permission modes, as from a chat that builds to one that plans, is held for an
//! approval nobody can give here and expires after five minutes; a session can refuse them all; and
//! one that repeats the message before it is dropped. The reader's CLI says nothing of the last
//! two, but the sender's hears of each and prints it (`became`).

use super::Broker;
use crate::pool::OutputObserver;
use crate::providers::Executable;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// What follows a message's body when its sender handled content other people wrote, which the
/// CLI that takes it adds for its model alone.
const OTHERS_CONTENT: &str = "<artifact-content-authored-by-others/>";
/// How the line begins in which a sender's CLI tells what became of its messages (`became`).
const TOLD: &str = "Cross-session message";
/// How a call names a session by its pipe.
const PIPE: &str = "uds:";

/// A chat's Claude session, as its CLI's `init` line names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub session: String,
    /// The pipe it takes other sessions' messages on.
    pub socket: Option<String>,
}

/// A message from another session, as the CLI that takes it replays it, or several of that
/// session's that begin a turn together: the CLI replays each of those but the last on a line of
/// its own first, then them all on the line that begins the turn.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    /// The id of the user line the CLI replays it as, which its transcript keeps too.
    pub uuid: String,
    /// Claude Code's id of the message, the first of several, which its sender's call reported.
    pub id: String,
    /// The pipe of the session that sent it.
    pub from: Option<String>,
    /// That session's name.
    pub name: Option<String>,
    /// Its words, or those of each of several, in the order they were sent.
    pub texts: Vec<String>,
}
impl Received {
    /// All it says.
    pub fn text(&self) -> String {
        self.texts.join("\n\n")
    }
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

/// What another session sent, from the user line the CLI replays it as.
pub fn received(value: &Value) -> Option<Received> {
    let origin = &value["origin"];
    if value["type"] != "user" || !value["parent_tool_use_id"].is_null() || origin["kind"] != "peer"
    {
        return None;
    }
    let content = &value["message"]["content"];
    let mut texts: Vec<String> = match (origin["body"].as_str(), origin["members"].as_array()) {
        (Some(one), _) => vec![body(one)],
        (None, Some(several)) => several
            .iter()
            .filter_map(|message| message["body"].as_str().map(body))
            .collect(),
        (None, None) => vec![],
    };
    if texts.is_empty() {
        texts = tagged(content.as_str().or_else(|| content[0]["text"].as_str())?);
    }
    if texts.is_empty() {
        return None;
    }
    Some(Received {
        uuid: value["uuid"].as_str().filter(|id| !id.is_empty())?.into(),
        id: origin["msg_id"]
            .as_str()
            .filter(|id| !id.is_empty())?
            .into(),
        from: origin["from"]
            .as_str()
            .and_then(|from| from.strip_prefix(PIPE))
            .filter(|path| !path.is_empty())
            .map(Into::into),
        name: origin["name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(Into::into),
        texts,
    })
}

/// The body of each `<cross-session-message>` the CLI wraps a message in, for a line without its
/// origin's own copy.
fn tagged(content: &str) -> Vec<String> {
    const CLOSE: &str = "</cross-session-message>";
    let mut bodies = vec![];
    let mut rest = content;
    while let Some(start) = rest.find("<cross-session-message") {
        rest = &rest[start..];
        let (Some(open), Some(close)) = (rest.find('>'), rest.find(CLOSE)) else {
            break;
        };
        if open < close {
            bodies.push(body(&rest[open + 1..close]));
        }
        rest = &rest[close + CLOSE.len()..];
    }
    bodies
}

/// A message's own words, without what the CLI adds for its model.
fn body(text: &str) -> String {
    let own = text.find(OTHERS_CONTENT).map_or(text, |at| &text[..at]);
    own.trim().to_string()
}

/// Whom a SendMessage call writes to, where that can be another session: it also writes to the
/// session's own sub-agents and teammates.
pub fn recipient(input: &Value) -> Option<&str> {
    let its_own = input["recipient_kind"]
        .as_str()
        .is_some_and(|kind| kind != "name" && kind != "session");
    let to = input["to"]
        .as_str()
        .or_else(|| input["recipient"].as_str())?;
    Some(to.trim()).filter(|to| !its_own && !to.is_empty())
}

/// What the CLI says of the call that `line` answers, beside the answer its model reads: none of one that
/// failed, nor where the line answers several, for it says of one alone and not of which.
pub fn answered(line: &Value) -> Option<&Value> {
    let content = line["message"]["content"].as_array()?;
    let mut answers = content.iter().filter(|item| item["type"] == "tool_result");
    let only = answers.next().filter(|_| answers.next().is_none())?;
    (only["is_error"] != true).then(|| &line["tool_use_result"])
}

/// Claude Code's id of the message a SendMessage call sent another session, by what it was `answered`:
/// none for one to an agent of the session's own, which a name can mean too, nor for one nobody took.
pub fn message_id(answer: &Value) -> Option<&str> {
    let id = answer["msg_id"].as_str().filter(|id| !id.is_empty());
    id.filter(|_| answer["success"] == true)
}

/// The name a call has for a session: none where it goes by its pipe.
pub fn name(to: &str) -> Option<&str> {
    Some(to).filter(|to| !to.starts_with(PIPE))
}

/// A session that is no chat's here, as records of messages name it.
pub fn called(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("the Claude session \"{name}\""),
        None => "another Claude session".into(),
    }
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
            let to = recipient(&item["input"])?;
            Some((item["id"].as_str()?.to_string(), to.to_string()))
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
    let id = answered(value).and_then(message_id);
    content
        .iter()
        .filter(|item| item["type"] == "tool_result")
        .filter_map(|item| item["tool_use_id"].as_str())
        .map(|call| (call.to_string(), id.map(Into::into)))
        .collect()
}

/// What another session does with a message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fate {
    /// Its agent reads it, as far as anybody told.
    Read,
    /// It keeps it from its agent, as that of a chat in Plan does one from a chat in Build, until both
    /// are in one mode or five minutes have passed.
    Held,
    /// It refused or dropped it: nobody reads it.
    Lost,
}

/// What became of messages that went to another session.
#[derive(Debug, PartialEq)]
pub struct Became<'a> {
    /// That session, as a call that wrote to it names it.
    pub to: &'a str,
    /// How many of the messages it is about.
    pub count: usize,
    pub fate: Fate,
    /// They were held until now, which was told of before.
    pub were_held: bool,
    /// The CLI's own words for it.
    pub says: &'a str,
}

/// What became of messages, as the sender's CLI says once it hears, half a second after a send for those
/// their session turned away at once (Claude Code 2.1.358).
pub fn became(value: &Value) -> Option<Became<'_>> {
    if value["type"] != "system" || value["subtype"] != "informational" {
        return None;
    }
    let told = value["content"].as_str()?.strip_prefix(TOLD)?;
    // Of several it says "Cross-session messages (2) released after approval".
    let several = told.strip_prefix("s (").and_then(|own| own.split_once(')'));
    let (count, told) = match several {
        Some((count, told)) => (count.parse().ok()?, told),
        None => (1, told),
    };
    let (what, told) = told.split_once("(recipient: ")?;
    let what = what.split_whitespace().find_map(|word| match word {
        "held" => Some((Fate::Held, false)),
        "refused" | "dropped" => Some((Fate::Lost, false)),
        "expired" | "declined" => Some((Fate::Lost, true)),
        "released" => Some((Fate::Read, true)),
        _ => None,
    });
    let (fate, were_held) = what?;
    // As the call addressed it: by its pipe, or by its name after an @.
    let (to, says) = told.split_once(')')?;
    let (to, says) = (to.trim(), says.trim_start_matches(['.', ' ']).trim_end());
    Some(Became {
        to: to.strip_prefix('@').unwrap_or(to),
        count,
        fate,
        were_held,
        says: says.strip_prefix("and ").unwrap_or(says),
    })
}

/// The sessions a name means in a CLI's list of sessions (`sessions`), by their pipes, else ids.
pub fn lookup(sessions: &Path, name: &str) -> Vec<Target> {
    let Ok(entries) = std::fs::read_dir(sessions) else {
        return vec![];
    };
    let files = entries.flatten().map(|entry| entry.path());
    let files = files.filter(|path| path.extension().is_some_and(|own| own == "json"));
    let listed = files.filter_map(|path| std::fs::read(path).ok());
    listed.filter_map(|bytes| listed_as(&bytes, name)).collect()
}

/// The session that `listed`, what a CLI keeps of one, is about, where that goes by `name`.
fn listed_as(listed: &[u8], name: &str) -> Option<Target> {
    let value: Value = serde_json::from_slice(listed).ok()?;
    if value["name"].as_str().map(str::trim) != Some(name) {
        return None;
    }
    let given = |key: &str| Some(value[key].as_str().filter(|own| !own.is_empty())?.into());
    given("messagingSocketPath")
        .map(Target::Socket)
        .or_else(|| given("sessionId").map(Target::Session))
}

/// The sessions that `to` can mean in a SendMessage call of the CLI `exe`, by the list the CLI of the
/// selected profile keeps: a separate account's keeps one of its own, whatever else it shares
/// (`linking::SHARED_DIRS`). Sessions that are gone stay in it, and a name can be that of several.
pub async fn targets(exe: &Executable, to: &str) -> Vec<Target> {
    if let Some(socket) = to.strip_prefix(PIPE) {
        return vec![Target::Socket(socket.into())];
    }
    if let Some(wsl) = &exe.wsl {
        let profile = crate::profiles::current();
        let listed = crate::wsl::claude_sessions(&wsl.distribution, &profile, to).await;
        let listed = listed.unwrap_or_default();
        let sessions = listed.lines().map(str::as_bytes);
        return sessions.filter_map(|own| listed_as(own, to)).collect();
    }
    let Some(folder) = crate::profiles::claude_config_dir() else {
        return vec![];
    };
    let name = to.to_string();
    let found = crate::panics::spawn_blocking(move || lookup(&folder.join("sessions"), &name));
    found.await.unwrap_or_default()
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
        sent: Mutex::default(),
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
    /// The messages it sent, in order: whom each went to, as its call said, and its id.
    sent: Mutex<Vec<(String, String)>>,
}

impl Follow {
    fn line(&self, line: &str) {
        // Most lines are none of these.
        if !line.contains("messaging_socket_path")
            && !line.contains("SendMessage")
            && !line.contains("msg_id")
            && !line.contains(TOLD)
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
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(told) = became(&value) {
            // One that was held left the window as it was, and travels once it is read after all.
            let turned_away = if told.were_held { 0 } else { told.count };
            let ids: Vec<&str> = sent
                .iter()
                .filter(|(recipient, _)| recipient == told.to)
                .map(|(_, id)| id.as_str())
                .collect();
            for _ in 0..turned_away {
                self.broker.native_turned_away(&ids);
            }
            return;
        }
        let mut pending = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        pending.extend(calls(&value));
        for (call, message) in answers(&value) {
            let (Some(to), Some(message)) = (pending.remove(&call), message) else {
                continue;
            };
            sent.push((to.clone(), message.clone()));
            match to.strip_prefix(PIPE) {
                Some(socket) => self.broker.native_sent(
                    &self.conversation,
                    &message,
                    &[Target::Socket(socket.into())],
                ),
                // Its list of sessions is read off the output reader's thread.
                None => {
                    if let Some(folder) = self.sessions.clone() {
                        let (broker, from) = (self.broker.clone(), self.conversation.clone());
                        crate::panics::spawn_blocking(move || {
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
        assert_eq!(message.texts, ["probe two, reply with OK"]);
        // A message taken during a turn comes without the preamble, in the same shape.
        let during = json!({"type":"user","message":{"role":"user","content":"<cross-session-message from=\"uds:x\" from-name=\"s\" from-mode=\"bypass\">\nprobe one\n</cross-session-message>"},"parent_tool_use_id":null,"uuid":"6e8f","origin":{"kind":"peer","from":"uds:x","msg_id":"1457","name":"s"}});
        let during = received(&during).unwrap();
        assert_eq!(
            (during.text().as_str(), during.from.as_deref()),
            ("probe one", Some("x"))
        );
        // What the CLI adds for its model when the sender handled others' content stays out.
        let mut marked = idle_message();
        marked["origin"]["body"] = json!("Here it is.\n\n<artifact-content-authored-by-others/>\nThe session that sent this message has handled Artifact content");
        assert_eq!(received(&marked).unwrap().text(), "Here it is.");
        // Nothing else is a message from another session: the user's own, a sub-agent's.
        let mut human = idle_message();
        human["origin"] = json!({"kind":"human"});
        assert_eq!(received(&human), None);
        let mut child = idle_message();
        child["parent_tool_use_id"] = json!("toolu_1");
        assert_eq!(received(&child), None);
    }

    /// Two messages of one session that begin a turn together, as the CLI replays them (Claude Code
    /// 2.1.339): the first by itself, then both under the first one's id.
    fn together() -> [Value; 2] {
        let tag = |text: &str| {
            format!("<cross-session-message from=\"uds:\\\\.\\pipe\\LOCAL\\cc-msg-bench\" from-name=\"bench-e1\" from-mode=\"bypass\">\n{text}\n</cross-session-message>")
        };
        let origin = json!({"kind":"peer","from":"uds:\\\\.\\pipe\\LOCAL\\cc-msg-bench","msg_id":"m-alpha","name":"bench-e1","fromMode":"bypass","verifiedLocal":true});
        let mut alone = origin.clone();
        alone["body"] = json!("alpha");
        let mut both = origin;
        both["members"] = json!([{"body":"alpha"},{"body":"beta"}]);
        let line = |uuid: &str, origin: Value, content: String| json!({"type":"user","message":{"role":"user","content":content},"parent_tool_use_id":null,"uuid":uuid,"isReplay":true,"origin":origin});
        [
            line("u-alpha", alone, tag("alpha")),
            line(
                "u-beta",
                both,
                format!(
                    "Another Claude session sent a message:\n{}\n{}\n\nThis came from another Claude session",
                    tag("alpha"),
                    tag("beta")
                ),
            ),
        ]
    }

    #[test]
    fn reads_every_message_a_turn_begins_with() {
        let [alone, both] = together();
        assert_eq!(received(&alone).unwrap().texts, ["alpha"]);
        let read = received(&both).unwrap();
        assert_eq!(
            (read.uuid.as_str(), read.id.as_str()),
            ("u-beta", "m-alpha")
        );
        assert_eq!(read.texts, ["alpha", "beta"]);
        assert_eq!(read.text(), "alpha\n\nbeta");
        // As much from the line's text, where its origin lists none.
        let mut bare = both;
        bare["origin"].as_object_mut().unwrap().remove("members");
        assert_eq!(received(&bare).unwrap().texts, ["alpha", "beta"]);
    }

    /// What the sender's CLI prints about a message its session turned away, word for word.
    fn told(what: &str) -> Value {
        json!({"type":"system","subtype":"informational","content":what,"level":"warning","uuid":"x","session_id":"s-bench"})
    }

    #[test]
    fn hears_what_became_of_a_message() {
        for (what, to, fate, were_held) in [
            ("Cross-session message held by the receiving session (recipient: uds:\\\\.\\pipe\\LOCAL\\cc-msg-ui). Claude in that session hasn't seen it. The usual cause is that the two sessions are in different permission modes", r"uds:\\.\pipe\LOCAL\cc-msg-ui", Fate::Held, false),
            ("Cross-session message refused (recipient: @ui-b5). That session is not accepting cross-session messages (the feature is off there, or a setting or policy there refuses them); it was not delivered.", "ui-b5", Fate::Lost, false),
            ("Cross-session message was dropped at the recipient session's inbox (recipient: uds:/tmp/cc-msg-ui.sock) and not delivered \u{2014} it repeated your previous message.", "uds:/tmp/cc-msg-ui.sock", Fate::Lost, false),
            // Its hold was told of before.
            ("Cross-session message expired without approval (recipient: @ui-b5). It was never approved, so it wasn't delivered and nothing is waiting in that session.", "ui-b5", Fate::Lost, true),
        ] {
            let line = told(what);
            let told = became(&line).expect(what);
            assert_eq!((told.to, told.count), (to, 1), "{what}");
            assert_eq!((told.fate, told.were_held), (fate, were_held), "{what}");
        }
        // As that of a chat in Plan says of two, once its plan is approved (Claude Code 2.1.358).
        let released = told("Cross-session messages (2) released after approval (recipient: @ui-b5). It was approved and released to that session (final delivery is up to their queue).");
        let let_through = Became {
            to: "ui-b5",
            count: 2,
            fate: Fate::Read,
            were_held: true,
            says: "It was approved and released to that session (final delivery is up to their queue).",
        };
        assert_eq!(became(&released), Some(let_through));
        let says = |what: &str| became(&told(what)).unwrap().says.to_string();
        assert_eq!(says("Cross-session message refused (recipient: @ui-b5). That session is not accepting messages (the feature is off there); it was not delivered."), "That session is not accepting messages (the feature is off there); it was not delivered.");
        assert_eq!(says("Cross-session message was dropped at the recipient session's inbox (recipient: uds:x) and not delivered \u{2014} it repeated your previous message."), "not delivered \u{2014} it repeated your previous message.");
        // Nothing else tells of one.
        assert_eq!(became(&told("Context left until auto-compact: 10%")), None);
        let mut other = told("Cross-session message refused (recipient: @ui-b5).");
        other["subtype"] = json!("status");
        assert_eq!(became(&other), None);
    }

    /// A chat's SendMessage call and its answer, as its CLI prints them.
    fn send(call: &str, to: &str, id: &str) -> [String; 2] {
        [
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":call,"name":"SendMessage","input":{"to":to,"message":"x","type":"message","recipient":to,"recipient_kind":if to.starts_with("uds:") { "session" } else { "name" }}}]},"parent_tool_use_id":null}).to_string(),
            json!({"type":"user","message":{"role":"user","content":[{"tool_use_id":call,"type":"tool_result","content":[]}]},"parent_tool_use_id":null,"tool_use_result":{"success":true,"msg_id":id}}).to_string(),
        ]
    }

    /// Two chats' CLIs as Agent Studio follows them, and how many messages the sidebar shows unread.
    struct Chats {
        broker: Arc<Broker>,
        bench: OutputObserver,
        ui: OutputObserver,
        /// The list of sessions `bench`'s CLI finds a name in.
        _sessions: tempfile::TempDir,
    }
    impl Chats {
        fn new() -> Self {
            let sessions = tempfile::tempdir().unwrap();
            std::fs::write(
                sessions.path().join("1.json"),
                r#"{"sessionId":"s-ui","name":"ui-b5","messagingSocketPath":"\\\\.\\pipe\\LOCAL\\cc-msg-ui"}"#,
            )
            .unwrap();
            let broker = Broker::new(
                Box::new(|_| {}),
                Box::new(|_| None),
                Box::new(Vec::new),
                None,
            );
            let follow = |chat: &str| {
                let seen = observer(
                    broker.clone(),
                    chat.into(),
                    Some(sessions.path().into()),
                    None,
                );
                seen(&json!({"type":"system","subtype":"init","session_id":format!("s-{chat}"),"messaging_socket_path":format!(r"\\.\pipe\LOCAL\cc-msg-{chat}"),"parent_tool_use_id":null}).to_string());
                seen
            };
            let (bench, ui) = (follow("bench"), follow("ui"));
            broker.run_started("run-bench", "bench");
            broker.run_started("run-ui", "ui");
            Self {
                broker,
                bench,
                ui,
                _sessions: sessions,
            }
        }
        fn sends(&self, call: &str, to: &str, id: &str) {
            for line in send(call, to, id) {
                (self.bench)(&line);
            }
        }
        /// The messages the sidebar shows once it shows `count`, or after a second.
        async fn shown(&self, count: usize) -> usize {
            for _ in 0..100 {
                if self.broker.snapshot().messages.len() == count {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            self.broker.snapshot().messages.len()
        }
    }

    #[tokio::test]
    async fn messages_read_together_all_leave_the_sidebar() {
        let chats = Chats::new();
        let to = r"uds:\\.\pipe\LOCAL\cc-msg-ui";
        chats.sends("call-1", to, "m-alpha");
        chats.sends("call-2", to, "m-beta");
        assert_eq!(chats.shown(2).await, 2);
        for line in together() {
            (chats.ui)(&line.to_string());
        }
        assert_eq!(chats.shown(0).await, 0);
    }

    #[tokio::test]
    async fn a_message_its_session_turns_away_leaves_the_sidebar() {
        let chats = Chats::new();
        // By its pipe, held: the chat plans while the one that wrote to it builds.
        chats.sends("call-1", r"uds:\\.\pipe\LOCAL\cc-msg-ui", "m-1");
        assert_eq!(chats.shown(1).await, 1);
        let held = told("Cross-session message held by the receiving session (recipient: uds:\\\\.\\pipe\\LOCAL\\cc-msg-ui). Claude in that session hasn't seen it.");
        (chats.bench)(&held.to_string());
        assert_eq!(chats.shown(0).await, 0);
        // By its name, refused, which is told of the first one still unread alone.
        chats.sends("call-2", "ui-b5", "m-2");
        chats.sends("call-3", "ui-b5", "m-3");
        assert_eq!(chats.shown(2).await, 2);
        let refused = told("Cross-session message refused (recipient: @ui-b5). That session is not accepting cross-session messages").to_string();
        (chats.bench)(&refused);
        assert_eq!(chats.shown(1).await, 1);
        (chats.bench)(&refused);
        assert_eq!(chats.shown(0).await, 0);
        // Two at once, of which the line tells together.
        chats.sends("call-5", "ui-b5", "m-5");
        chats.sends("call-6", "ui-b5", "m-6");
        assert_eq!(chats.shown(2).await, 2);
        let both = told("Cross-session messages (2) held by the receiving session (recipient: @ui-b5). Claude in that session hasn't seen them.");
        (chats.bench)(&both.to_string());
        assert_eq!(chats.shown(0).await, 0);
        // The first one's hold expires: nothing is left to tell of.
        chats.sends("call-4", r"uds:\\.\pipe\LOCAL\cc-msg-ui", "m-4");
        assert_eq!(chats.shown(1).await, 1);
        (chats.bench)(&told("Cross-session message expired without approval (recipient: uds:\\\\.\\pipe\\LOCAL\\cc-msg-ui). It was never approved").to_string());
        assert_eq!(chats.broker.snapshot().messages.len(), 1);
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
        // What it says is of one call: not of one that failed, nor of any of several.
        assert_eq!(answered(&answer).and_then(message_id), Some("14574887"));
        let results = answer["message"]["content"].as_array().unwrap();
        let mut wrong = answer.clone();
        wrong["message"]["content"][0]["is_error"] = json!(true);
        assert_eq!(answered(&wrong), None);
        let mut several = answer.clone();
        several["message"]["content"] =
            json!([results[0], {"tool_use_id":"toolu_02","type":"tool_result","content":[]}]);
        assert_eq!(answered(&several), None);
        assert!(answers(&several).iter().all(|(_, id)| id.is_none()));
    }

    #[tokio::test]
    async fn a_message_went_to_the_chat_whose_session_its_call_means() {
        let chats = Chats::new();
        let sessions = chats._sessions.path();
        let went = |targets: &[Target]| chats.broker.addressee("bench", targets);
        let ui = Some("another chat (id ui)".to_string());
        assert_eq!(went(&lookup(sessions, "ui-b5")), ui);
        let pipe = |of: &str| [Target::Socket(format!(r"\\.\pipe\LOCAL\cc-msg-{of}"))];
        assert_eq!(went(&pipe("ui")), ui);
        // No chat's here, its own, and none that it can be.
        assert_eq!(went(&pipe("elsewhere")), None);
        assert_eq!(went(&pipe("bench")), None);
        assert_eq!(went(&lookup(sessions, "nobody")), None);
        // The list keeps sessions that are gone, one of which may have had the same name.
        let lists = |file: &str, session: &str| {
            let session = json!({"sessionId":session,"name":"ui-b5"}).to_string();
            std::fs::write(sessions.join(file), session).unwrap();
        };
        lists("2.json", "s-gone");
        assert_eq!(went(&lookup(sessions, "ui-b5")), ui);
        // Of two chats that go by one name nobody says which of them it was.
        let art = |socket: Option<&str>| Peer {
            session: "s-art".into(),
            socket: socket.map(Into::into),
        };
        chats.broker.peer("art", art(None));
        lists("3.json", "s-art");
        assert_eq!(went(&lookup(sessions, "ui-b5")), None);
        // Nor of two whose sockets have one path, each in a WSL distribution of its own.
        chats
            .broker
            .peer("art", art(Some(r"\\.\pipe\LOCAL\cc-msg-ui")));
        assert_eq!(went(&pipe("ui")), None);
    }

    /// What a WSL distribution answers with (`wsl-sessions.sh`): what each file holds, a line for each.
    #[test]
    fn a_session_is_known_by_what_its_cli_keeps_of_it() {
        let listed = concat!(
            r#"{"pid":7,"sessionId":"s-1","name":"olympus-59","messagingSocketPath":"/run/user/1000/cc-socks/7.sock"}"#,
            "\n",
            r#"{"pid":8,"sessionId":"s-2","name":"olympus-59"}"#,
            "\n",
            r#"{"pid":9,"sessionId":"s-3","name":"Look at olympus-59"}"#,
            "\nnothing\n",
        );
        let known = listed
            .lines()
            .map(|own| listed_as(own.as_bytes(), "olympus-59"));
        let socket = Target::Socket("/run/user/1000/cc-socks/7.sock".into());
        let session = Target::Session("s-2".into());
        assert_eq!(
            known.collect::<Vec<_>>(),
            [Some(socket), Some(session), None, None]
        );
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
