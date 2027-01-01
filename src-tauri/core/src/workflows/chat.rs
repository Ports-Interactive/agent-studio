//! A chat as workflows read it: whether its last reply still runs, how a reply ended, what it asks
//! the user and its text, as src/lib/workflow-engine.ts and src/lib/workflow-triggers.ts read a
//! conversation.
use super::{js, markdown};
use crate::{
    devices::routed::UNREACHED,
    relay_sync::{
        chats::{COPIED, INTERRUPTED},
        json::{get, list, message_text, text},
    },
    reply_record::apply::asks_the_user,
    sends::places::Place,
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::{Arc, OnceLock};

/// A reply saved as running that its computer holds no run for (`abandonedReplyError`).
pub const ABANDONED: &str = "This response is no longer running.";

/// A question or form a running reply waits for you to answer, in a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub key: String,
    pub text: String,
}

/// A chat, as it was last saved.
#[derive(Clone)]
pub struct Chat {
    body: Arc<Value>,
    /// What its last reply asks now, while this computer runs it: the saved chat follows it later.
    live: Option<Vec<Request>>,
}

impl Chat {
    pub fn new(body: Arc<Value>) -> Self {
        Self { body, live: None }
    }
    pub fn asking(self, live: Option<Vec<Request>>) -> Self {
        Self { live, ..self }
    }
    pub fn body(&self) -> &Value {
        &self.body
    }
    pub fn id(&self) -> &str {
        text(&self.body, "id").unwrap_or_default()
    }
    pub fn title(&self) -> &str {
        text(&self.body, "title").unwrap_or_default()
    }
    pub fn settings(&self) -> &Value {
        &self.body["settings"]
    }
    pub fn setting(&self, name: &str) -> Option<&str> {
        text(self.settings(), name).filter(|value| !value.is_empty())
    }
    pub fn provider(&self) -> &str {
        self.setting("provider").unwrap_or("claude")
    }
    pub fn connection(&self) -> Option<&str> {
        self.setting("connectionId")
    }
    /// Its folder and the computer it runs on.
    pub fn place(&self) -> Option<Place> {
        Place::deserialize(get(&self.body, "location")?).ok()
    }
    pub fn field(&self, name: &str) -> Option<&Value> {
        get(&self.body, name)
    }
    pub fn messages(&self) -> &[Value] {
        list(&self.body, "messages")
    }
    pub fn message(&self, id: &str) -> Option<&Value> {
        self.messages()
            .iter()
            .rev()
            .find(|message| text(message, "id") == Some(id))
    }
    /// Its last message, while that is a reply that still runs.
    pub fn running(&self) -> Option<&Value> {
        self.messages().last().filter(|last| running(last))
    }
    /// What its running reply waits for you to answer.
    pub fn requests(&self) -> Vec<Request> {
        let Some(reply) = self.running() else {
            return Vec::new();
        };
        match &self.live {
            Some(requests) => requests.clone(),
            None => reply.as_object().map(open_requests).unwrap_or_default(),
        }
    }
}

pub fn assistant(message: &Value) -> bool {
    text(message, "role") == Some("assistant")
}
pub fn status(message: &Value) -> &str {
    text(message, "status").unwrap_or_default()
}
pub fn running(message: &Value) -> bool {
    assistant(message) && status(message) == "running"
}
pub fn error(message: &Value) -> Option<&str> {
    text(message, "error").filter(|error| !error.is_empty())
}
/// Whether a reply's settings run it in Codex's Persistent mode.
pub fn persists(settings: Option<&Value>) -> bool {
    settings.is_some_and(|settings| settings["persistent"] == true)
}

/// Whether a reply ended without an end of its own, so it runs again.
pub fn interrupted(message: &Value) -> bool {
    matches!(
        error(message),
        Some(INTERRUPTED | ABANDONED | COPIED | UNREACHED)
    )
}

fn says(cell: &'static OnceLock<regex::Regex>, pattern: &str, message: &Value) -> bool {
    cell.get_or_init(|| regex::Regex::new(pattern).expect("the pattern is valid"))
        .is_match(error(message).unwrap_or_default())
}
/// Whether a reply's requester lost touch with it, so it may still be running on its computer.
pub fn uncertain(message: &Value) -> bool {
    static LOST: OnceLock<regex::Regex> = OnceLock::new();
    const PATTERN: &str = "(?i)relay|disconnected|request expired|will not be replayed|no longer available|connection lost";
    says(&LOST, PATTERN, message)
}
/// Whether a usage limit stopped a reply.
pub fn at_a_limit(message: &Value) -> bool {
    static LIMIT: OnceLock<regex::Regex> = OnceLock::new();
    get(message, "usageLimit").is_some()
        || says(&LIMIT, "(?i)usage limit|rate limit|hit your", message)
}

/// The questions and forms a running reply waits for you to answer, in a line each
/// (`openRequests`).
pub fn open_requests(reply: &Map<String, Value>) -> Vec<Request> {
    let pending = |field: &str| {
        let items = reply.get(field).and_then(Value::as_array);
        items
            .into_iter()
            .flatten()
            .filter(|item| item["status"] == "pending")
    };
    let id = |item: &Value| text(item, "id").unwrap_or_default().to_owned();
    let questions = pending("questions").map(|question| Request {
        key: format!("q:{}", id(question)),
        text: if crate::relay_sync::json::truthy(question.get("planApproval")) {
            "A plan to approve".into()
        } else {
            let asked = question["questions"][0]["question"].as_str();
            let asked = markdown::text(asked.unwrap_or_default());
            if asked.is_empty() {
                "A question".into()
            } else {
                asked
            }
        },
    });
    let forms = pending("elicitations").map(|form| Request {
        key: format!("e:{}", id(form)),
        text: "A form to fill in".into(),
    });
    questions.chain(forms).collect()
}

/// Whether a running reply waits for its reader (`requestsAttention`).
fn requests_attention(message: &Value) -> bool {
    let pending = |field: &str| {
        list(message, field)
            .iter()
            .any(|item| item["status"] == "pending")
    };
    if pending("elicitations") {
        return true;
    }
    if !list(message, "questions").is_empty() {
        return pending("questions");
    }
    list(message, "blocks").iter().any(|block| {
        let tool = &block["tool"];
        block["type"] == "activity"
            && text(tool, "parentId").is_none_or(str::is_empty)
            && text(tool, "name").is_some_and(asks_the_user)
    })
}

/// How a chat stands, as triggers read it (`chatState`): what names its latest reply and how that
/// is, and the event it is, if any, with the reply's id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub state: String,
    pub event: Option<(&'static str, String)>,
}

pub fn state(messages: &[Value]) -> State {
    let Some(reply) = messages.iter().rev().find(|message| assistant(message)) else {
        return State::default();
    };
    let id = text(reply, "id").unwrap_or_default().to_owned();
    if status(reply) == "running" {
        if !requests_attention(reply) {
            return State {
                state: format!("running:{id}"),
                event: None,
            };
        }
        let pending = |field: &str| {
            let items = list(reply, field).iter();
            items
                .filter(|item| item["status"] == "pending")
                .find_map(|item| text(item, "id"))
        };
        let question = pending("questions")
            .or_else(|| pending("elicitations"))
            .unwrap_or("tool");
        return State {
            state: format!("question:{id}:{question}"),
            event: Some(("question", id)),
        };
    }
    let event = match status(reply) {
        "complete" => "completed",
        "cancelled" => "stopped",
        _ => "failed",
    };
    State {
        state: format!("{event}:{id}"),
        event: Some((event, id)),
    }
}

/// A chat's text as Read steps and agents read it (`chatText`): its last completed reply, its last
/// `count` messages or all of them.
pub fn chat_text(chat: &Chat, what: super::model::Reads, count: usize) -> String {
    use super::model::Reads;
    let messages = chat.messages();
    let messages = match what {
        Reads::Reply => {
            let reply = messages
                .iter()
                .rev()
                .find(|message| assistant(message) && status(message) == "complete");
            return reply.map(message_text).unwrap_or_default();
        }
        Reads::Messages => &messages[messages.len().saturating_sub(count)..],
        Reads::Chat => messages,
    };
    let texts = messages.iter().map(|message| {
        let who = if text(message, "role") == Some("user") {
            "User"
        } else {
            "Assistant"
        };
        format!("{who}:\n{}", message_text(message))
    });
    texts.collect::<Vec<_>>().join("\n\n")
}

/// A folder as triggers compare them: its separators alike, without case.
pub fn folded(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// The words of a title's text without the spaces around them, in lower case.
pub fn lowered(text: &str) -> String {
    js::trim(text).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::model::Reads;
    use serde_json::json;

    fn chat(messages: Value) -> Chat {
        Chat::new(Arc::new(json!({
            "id": "c", "title": "Chat", "settings": {"provider": "codex", "connectionId": ""},
            "messages": messages,
        })))
    }
    fn reply(status: &str, text: &str) -> Value {
        json!({"id": "r", "role": "assistant", "status": status,
               "blocks": [{"type": "markdown", "text": text}]})
    }

    #[test]
    fn a_chat_is_read_as_steps_read_it() {
        let user =
            json!({"id": "u", "role": "user", "blocks": [{"type": "markdown", "text": "Go"}]});
        let read = chat(json!([
            user,
            reply("complete", "Done"),
            user,
            reply("error", "Half")
        ]));
        assert_eq!(chat_text(&read, Reads::Reply, 5), "Done");
        assert_eq!(
            chat_text(&read, Reads::Messages, 2),
            "User:\nGo\n\nAssistant:\nHalf"
        );
        assert!(chat_text(&read, Reads::Chat, 1).starts_with("User:\nGo\n\nAssistant:\nDone"));
        assert!(read.running().is_none() && read.connection().is_none());
        assert_eq!((read.provider(), read.id()), ("codex", "c"));
    }

    #[test]
    fn what_a_running_reply_asks_is_read_from_it_or_from_what_runs_here() {
        let mut asking = reply("running", "");
        asking["questions"] = json!([
            {"id": "1", "status": "answered", "questions": [{"question": "Old?"}]},
            {"id": "2", "status": "pending", "questions": [{"question": "Which **one**?"}]},
        ]);
        asking["elicitations"] = json!([{"id": "3", "status": "pending"}]);
        let asking = chat(json!([asking]));
        let requests = asking.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            (requests[0].key.as_str(), requests[0].text.as_str()),
            ("q:2", "Which one?")
        );
        assert_eq!(requests[1].text, "A form to fill in");
        assert_eq!(state(asking.messages()).state, "question:r:2");
        assert!(asking.asking(Some(Vec::new())).requests().is_empty());
        let ended = chat(json!([reply("complete", "x")]));
        assert_eq!(
            state(ended.messages()).event,
            Some(("completed", "r".into()))
        );
    }

    #[test]
    fn how_a_reply_ended_says_whether_it_runs_again() {
        let failed = |error: &str| {
            let mut reply = reply("error", "");
            reply["error"] = json!(error);
            reply
        };
        assert!(interrupted(&failed(INTERRUPTED)) && interrupted(&failed(ABANDONED)));
        assert!(uncertain(&failed("The relay request expired.")));
        assert!(at_a_limit(&failed("You've hit your session limit")));
        assert!(!at_a_limit(&failed("Broken")) && !uncertain(&failed("Broken")));
        let mut limited = failed("Stopped");
        limited["usageLimit"] = json!({"text": "x"});
        assert!(at_a_limit(&limited));
    }
}
