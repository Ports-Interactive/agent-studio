//! Recreate the binding history consumed by sessions.rs. A reasoning or tool
//! block is never concatenated into the user's next prompt.
use crate::{Chat, Message, Meta, Properties, Provider, Role, Status};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};

pub const FILES_UNDONE: &str = "\n\n[The user undid this response’s recorded file edits after the response. Check the current files before continuing.]";
pub const DEFAULT_CLAUDE_INSTRUCTIONS: &str = "When you need a command's result before your work is done (tests, builds, type checks), run it in the foreground with a long enough timeout, so your turn ends only when the work is finished. Start a build, test suite or game run you expect to take more than a few minutes with run_in_background when other work does not need its result, go on with that work, and call await_background_tasks with its id before you finish. Never poll with sleep loops. Otherwise use run_in_background only for processes meant to keep running: dev servers, watchers, or an app for me to try.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_approval: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'static str>,
    questions: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    answers: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<&'a Value>,
}

fn question_history(message: &Message) -> String {
    let answered = message
        .list("questions")
        .iter()
        .filter(|q| q["status"] == "answered" && q["response"].is_object())
        .map(|q| {
            let plan_approval = q.get("planApproval").filter(|v| !v.is_null());
            Answer {
                plan_approval,
                note: plan_approval.map(
                    |_| "Historical decision for that reply only; not permission for this reply.",
                ),
                questions: q["questions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|v| json!({"id":v["id"],"question":v["question"]}))
                    .collect(),
                answers: q["response"].get("answers"),
                skipped: q["response"].get("skipped"),
            }
        })
        .collect::<Vec<_>>();
    if answered.is_empty() {
        return String::new();
    }
    format!(
        "\n\nUser question responses (earlier context):\n{}",
        serde_json::to_string(&answered).expect("serializable receipts")
    )
}

fn replay(m: &Message) -> Option<Value> {
    let assistant = m.role == Role::Assistant;
    let complete = m.status == Status::Complete;
    let questions = if assistant {
        question_history(m)
    } else {
        String::new()
    };
    let steering = m.list("steering");
    if assistant && !complete && questions.is_empty() && steering.is_empty() {
        return None;
    }
    let mut text = if assistant && !complete {
        String::new()
    } else {
        m.text()
    };
    if m.get("fromWork").is_object() {
        text = format!(
            "\n\nBackground work reported (earlier context):\n{}",
            json!({"text":m.text()})
        );
    } else if m.get("fromChat").is_object() {
        let mut peer = json!({"text":m.text()});
        if let Some(name) = m.get("fromChat")["name"].as_str().filter(|s| !s.is_empty()) {
            peer["from"] = json!(name);
        }
        text = format!("\n\nMessage from another chat (earlier context):\n{peer}");
    } else {
        if m.flag("filesUndone") {
            text += FILES_UNDONE;
        }
        if assistant {
            text += &questions;
            if !steering.is_empty() {
                text += "\n\nUser steering accepted during this reply (earlier context):\n";
                text += &json!(
                    steering
                        .iter()
                        .map(|s| json!({"text":s["text"]}))
                        .collect::<Vec<_>>()
                )
                .to_string();
            }
            if complete {
                let plans = m
                    .list("proposedPlans")
                    .iter()
                    .filter(|p| p["complete"] == true && p["truncated"] != true)
                    .filter_map(|p| p["text"].as_str().filter(|t| !t.trim().is_empty()))
                    .collect::<Vec<_>>();
                if !plans.is_empty() {
                    text +=
                        "\n\nPreviously proposed plans (context only, not approval to execute):\n";
                    text += &json!(plans).to_string();
                }
                for item in m.list("publishedArtifacts") {
                    if let (Some(title), Some(url)) = (item["title"].as_str(), item["url"].as_str())
                    {
                        text += &format!("\n\n[Artifact on claude.ai: {title} — {url}]");
                    }
                }
            }
        }
    }
    let mut entry = json!({"role":if assistant && complete {"assistant"}else{"user"}});
    let keys = if !assistant {
        &["images", "skills", "mentions"][..]
    } else if complete {
        &["visualizations", "artifacts"][..]
    } else {
        &[]
    };
    for &key in keys {
        if !m.list(key).is_empty() {
            entry[key] = m.get(key).clone();
        }
    }
    if text.trim().is_empty()
        && ["images", "visualizations", "artifacts"]
            .iter()
            .all(|k| entry[*k].is_null())
    {
        return None;
    }
    entry["text"] = Value::String(text);
    Some(entry)
}

pub fn history(messages: &[Arc<Message>]) -> Vec<Value> {
    let mut result = Vec::<Value>::new();
    let mut asked_at = None;
    for m in messages {
        if m.role == Role::User {
            asked_at = None;
        } else if let Some(index) = asked_at
            && !m.list("interim").is_empty()
        {
            let ids = m
                .list("interim")
                .iter()
                .filter_map(|s| s["id"].as_str())
                .collect::<HashSet<_>>();
            let texts = m
                .blocks
                .iter()
                .filter(|b| {
                    b.progress_id().is_some_and(|id| ids.contains(id))
                        && !b.text().trim().is_empty()
                })
                .map(|b| json!(b.text()))
                .collect::<Vec<_>>();
            if !texts.is_empty() {
                let question: &mut Value = &mut result[index];
                if let Some(stored) = question["interim"].as_array_mut() {
                    stored.extend(texts);
                } else {
                    question["interim"] = Value::Array(texts);
                }
            }
        }
        if let Some(item) = replay(m) {
            if m.role == Role::User {
                asked_at = Some(result.len());
            }
            result.push(item);
        }
    }
    result
}

pub fn estimated_tokens(instructions: &str, messages: &[Value]) -> u64 {
    let plain = messages
        .iter()
        .map(|m| json!({"role":m["role"],"text":m["text"]}))
        .collect::<Vec<_>>();
    let len = json!({"agent_instructions":instructions,"conversation":plain})
        .to_string()
        .len();
    85 + len.div_ceil(4) as u64
}

/// A run freezes both the conversation and the selected settings. Construct
/// the potentially large prompt on the worker after the pre-send save.
#[derive(Clone, Debug)]
pub struct Run {
    pub chat: Arc<Chat>,
    pub run_id: String,
    pub connection_id: String,
    pub environment_id: String,
    pub options: RunOptions,
    pub instructions: Option<String>,
}

/// A generated prompt must keep its origin on disk, during replay and in reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnSource {
    #[default]
    User,
    Workflow,
    Limit,
}
impl TurnSource {
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::User => None,
            Self::Workflow => Some("workflow"),
            Self::Limit => Some("limit"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RunOptions {
    pub compact: bool,
    pub idle: bool,
    pub rewound: bool,
    pub goal: Option<Value>,
    pub review: Option<Value>,
    pub mission: Option<Value>,
    pub workflow_assistant: bool,
    pub sent_by: TurnSource,
    pub takeover: Option<Box<crate::Takeover>>,
}
impl Meta {
    pub fn provider_instructions(&self, provider: Provider) -> Option<String> {
        let text = match provider {
            Provider::Claude => self
                .get("claudeInstructions")
                .as_str()
                .unwrap_or(DEFAULT_CLAUDE_INSTRUCTIONS),
            Provider::Codex => self.string("codexInstructions"),
            Provider::Gemini => "",
        };
        (!text.trim().is_empty()).then(|| text.to_string())
    }
}
impl Run {
    pub fn request(&self) -> Result<Value, String> {
        let chat = &self.chat;
        let mut provisional;
        let (reply, past) = if let Some(turn) = &self.options.takeover {
            // Materialize this private snapshot on the dispatch worker. There
            // is no terminal edit or new message on disk before acceptance.
            provisional = chat.messages.clone();
            let last = provisional.last_mut().ok_or("Missing background reply.")?;
            if chat.waiting_turn() != Some((&turn.run_id, turn.wait)) {
                return Err("The reply is no longer waiting.".into());
            }
            let [user, reply] = &turn.messages;
            turn.validate(last, &self.run_id, &reply.id)?;
            Arc::make_mut(last).finish(Status::Complete, None, None);
            provisional.push(user.clone());
            (reply, provisional.as_slice())
        } else {
            chat.messages.split_last().ok_or("Missing reply.")?
        };
        let agent = reply.settings.as_ref().ok_or("Missing settings.")?;
        if reply.run_id.as_deref() != Some(&self.run_id)
            || !reply.running()
            || agent.connection_id.as_deref() != Some(&self.connection_id)
        {
            return Err("Stale run.".into());
        }
        let mut request = json!({"runId":self.run_id,"agent":agent,"conversationId":chat.id,"assistantId":reply.id});
        request["messages"] = Value::Array(history(past));
        if let Some(loc) = &chat.location
            && !loc.path.is_empty()
        {
            request["location"] = json!(loc);
        }
        for key in ["historyRevision", "forked", "forkedFrom"] {
            if !chat.get(key).is_null() {
                request[key] = chat.get(key).clone();
            }
        }
        if past.iter().any(|m| {
            m.role == Role::Assistant
                && m.settings
                    .as_ref()
                    .and_then(|s| s.connection_id.as_ref())
                    .is_some_and(|id| *id != self.connection_id)
        }) {
            request["accountSwitch"] = json!(true);
        }
        if let Some(last) = past
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant && m.run_id.is_some())
        {
            request["lastReply"] = json!({"runId":last.run_id});
            if !last.list("steering").is_empty() {
                request["lastReply"]["steering"] = Value::Array(
                    last.list("steering")
                        .iter()
                        .map(|s| s["id"].clone())
                        .collect(),
                );
            }
        }
        if let Some(text) = &self.instructions {
            request[format!("{}Instructions", agent.provider.id())] = json!(text);
        }
        let opts = &self.options;
        for (key, include) in [
            ("rewound", opts.rewound),
            ("compact", opts.compact),
            ("workflowAssistant", opts.workflow_assistant),
        ] {
            if include {
                request[key] = json!(true);
            }
        }
        for (key, value) in [
            ("goal", &opts.goal),
            ("review", &opts.review),
            ("mission", &opts.mission),
        ] {
            if let Some(value) = value {
                request[key] = value.clone();
            }
        }
        if let Some(turn) = &opts.takeover {
            request["takeOver"] = json!(turn);
        }
        Ok(request)
    }
    pub fn args(&self) -> Result<Value, String> {
        let mut args = json!({"connectionId":self.connection_id});
        args["request"] = self.request()?;
        Ok(args)
    }
}
