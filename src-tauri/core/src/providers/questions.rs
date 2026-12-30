//! Run-owned questions. Only an explicit answer command can resolve a pending call;
//! checkpoints and provider text can never submit an answer.
use crate::{protocol::RunEvent, runner::EventSink};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, oneshot};
mod draft;
mod plan_approval;
pub use draft::Draft;
pub use plan_approval::{refuse_tool, PlanApproval};

/// What a Claude chat's guidance says of studio_ask_user, whose description (`GUIDANCE`) says the
/// rest; a Codex chat has the tool loaded (requested 2026-12-17: "Reduce Agent Studio's injected instructions, removing duplication and loading specialized guidance when relevant").
pub const POINTER: &str = "When you need clarification or a decision from the user, call studio_ask_user (Claude: mcp__agent_studio__studio_ask_user), and never ask for passwords, tokens or other secrets.";
pub const GUIDANCE: &str = "When you need clarification or a decision from the user, call studio_ask_user (Claude: mcp__agent_studio__studio_ask_user). Ask concise questions with stable ids and optional choices. Set multiSelect=false for one answer (radio buttons), or true only when multiple answers are allowed (checkboxes), independently for each question. Multiple questions do not imply multiple answers per question. The tool waits for explicitly submitted answers or a skip; never assume a default was accepted. Use it only in the parent conversation. Do not request passwords, tokens or other secrets. Native request_user_input and AskUserQuestion are also supported.";
pub fn tool() -> Value {
    json!({"name":"studio_ask_user","description":GUIDANCE,"inputSchema":{
        "type":"object","properties":{"questions":{"type":"array","minItems":1,"items":{
            "type":"object","properties":{
                "id":{"type":"string","minLength":1},
                "header":{"type":"string"},
                "question":{"type":"string","minLength":1},
                "multiSelect":{"type":"boolean","description":"false: choose one answer using radio buttons. true: choose multiple answers using checkboxes. Set per question, regardless of how many questions are in this call."},
                "options":{"type":"array","items":{"type":"object","properties":{
                    "label":{"type":"string","minLength":1},"description":{"type":"string"}
                },"required":["label","description"],"additionalProperties":false}}
            },"required":["id","header","question","options","multiSelect"],"additionalProperties":false
        }}},"required":["questions"],"additionalProperties":false}})
}
pub fn codex_tool() -> Value {
    let mut value = tool();
    value["description"] = json!(format!("{GUIDANCE} In Persistent mode, ask with request_user_input_async instead unless nothing can go on without the answer: it lets you work on until the user is back."));
    value["type"] = json!("function");
    value["deferLoading"] = json!(false);
    value
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OptionItem {
    pub label: String,
    #[serde(default)]
    pub description: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<OptionItem>,
    pub multi_select: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AnswerItem {
    pub id: String,
    pub values: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Answer {
    pub request_id: String,
    pub answers: Vec<AnswerItem>,
    #[serde(default)]
    pub skipped: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub id: String,
    pub revision: u64,
    pub status: String,
    pub questions: Vec<Question>,
    #[serde(rename = "planApproval", skip_serializing_if = "Option::is_none")]
    pub plan_approval: Option<PlanApproval>,
    /// The agent works on meanwhile, and the answer reaches it as a message of the user's
    /// (Codex's `request_user_input_async`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nonblocking: bool,
    /// When it was asked: every device says since when it waits, also one that sees it only later.
    #[serde(rename = "askedAt", skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<Answer>,
}
/// Text with something in it and no NUL character.
fn filled(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0')
}
fn parse(args: &Value, native_claude: bool) -> Result<Vec<Question>, &'static str> {
    let invalid = "Questions must contain unique ids, text, and distinct choices. Secret input is unavailable.";
    let items = args["questions"].as_array().ok_or(invalid)?;
    if items.is_empty() {
        return Err(invalid);
    }
    let mut result = vec![];
    let mut ids = HashSet::new();
    let mut labels = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        if item["isSecret"] == true {
            return Err(invalid);
        }
        let question = item["question"]
            .as_str()
            .filter(|s| filled(s))
            .ok_or(invalid)?;
        let id = if native_claude {
            format!("q{}", index + 1)
        } else {
            item["id"]
                .as_str()
                .filter(|s| filled(s))
                .ok_or(invalid)?
                .into()
        };
        if !ids.insert(id.clone()) || (native_claude && !labels.insert(question)) {
            return Err(invalid);
        }
        let header = item["header"].as_str().unwrap_or_default();
        let options: Vec<OptionItem> = if item["options"].is_null() {
            vec![]
        } else {
            serde_json::from_value(item["options"].clone()).map_err(|_| invalid)?
        };
        if options
            .iter()
            .map(|o| &o.label)
            .collect::<HashSet<_>>()
            .len()
            != options.len()
            || options.iter().any(|o| !filled(&o.label))
        {
            return Err(invalid);
        }
        result.push(Question {
            id,
            header: header.into(),
            question: question.into(),
            options,
            multi_select: item["multiSelect"].as_bool().unwrap_or(false),
        });
    }
    Ok(result)
}
const UNANSWERED: &str =
    "Answer every question with a choice or your own text, or skip the questions.";
fn valid_answer(request: &Request, answer: &Answer) -> bool {
    if answer.request_id != request.id {
        return false;
    }
    if answer.skipped {
        return answer.answers.is_empty();
    }
    if request.plan_approval.is_some() {
        return answer.answers.len() == 1
            && answer.answers[0].id == "approval"
            && match answer.answers[0].values.as_slice() {
                [value] => matches!(value.as_str(), "Approve" | "Decline"),
                // Sent back with what should change.
                [value, words] => value == "Decline" && filled(words),
                _ => false,
            };
    }
    answer.answers.len() == request.questions.len()
        && request.questions.iter().all(|q| {
            let Some(a) = answer.answers.iter().find(|a| a.id == q.id) else {
                return false;
            };
            // Choices of the question and, at most, one answer in the user's own words.
            !a.values.is_empty()
                && (q.multi_select || a.values.len() == 1)
                && a.values.iter().all(|v| filled(v))
                && a.values.iter().collect::<HashSet<_>>().len() == a.values.len()
                && a.values
                    .iter()
                    .filter(|v| !q.options.iter().any(|o| &o.label == *v))
                    .count()
                    <= 1
        })
}

/// The questions of Codex's `request_user_input_async`, which asks without waiting: they arrive as
/// a message of the agent's with the questions beside its text. Each one's id is the one Codex's
/// own clients give it, which its answer names.
fn codex_nonblocking(item: &Value) -> Option<Vec<Question>> {
    let id = item["id"].as_str().filter(|id| filled(id))?;
    let questions: Vec<Question> = item["questions"]
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(index, asked)| {
            let question = asked["title"].as_str().filter(|title| filled(title))?;
            let mut options: Vec<OptionItem> = vec![];
            for label in asked["options"].as_array().into_iter().flatten() {
                let Some(label) = label.as_str().filter(|label| filled(label)) else {
                    continue;
                };
                if !options.iter().any(|option| option.label == label) {
                    options.push(OptionItem {
                        label: label.into(),
                        description: String::new(),
                    });
                }
            }
            Some(Question {
                id: json!(["request_user_input_async", id, index]).to_string(),
                header: String::new(),
                question: question.into(),
                options,
                multi_select: false,
            })
        })
        .collect();
    (!questions.is_empty()).then_some(questions)
}
/// An answer to such questions as the message Codex's own clients send for it: each question by
/// its id and the start of its text, with what the user chose or wrote.
fn codex_answer(request: &Request, answer: &Answer) -> String {
    let replies: Vec<Value> = request
        .questions
        .iter()
        .filter_map(|question| {
            let values = &answer.answers.iter().find(|a| a.id == question.id)?.values;
            let asked = &question.question;
            let end = asked.floor_char_boundary(asked.len().min(512));
            Some(json!({
                "answer": values.join(", "),
                "question": asked[..end].replace(['\n', '\r'], " "),
                "questionItemId": question.id,
            }))
        })
        .collect();
    format!(
        "<send_user_message_question_reply>\n{}\n</send_user_message_question_reply>",
        json!(replies)
    )
}

/// The revision of a question answered after its reply was cut off: one its own reply had the answer to
/// has the second, and no version of the app takes more than three.
const LATE: u64 = 3;

/// Takes the user's answer to a question whose reply ended before they gave it (sends/after_stop.rs):
/// `asked`, the question as the reply keeps it, is answered with it. Refuses one that is none of the
/// question's.
pub fn answered_late(asked: &mut Value, answer: &Answer) -> Result<(), String> {
    let questions = serde_json::from_value(asked["questions"].clone())
        .map_err(|_| "This question could not be read.")?;
    let request = Request {
        id: asked["id"].as_str().unwrap_or_default().into(),
        revision: 1,
        status: "pending".into(),
        questions,
        plan_approval: None,
        nonblocking: false,
        asked_at: None,
        response: None,
    };
    if !valid_answer(&request, answer) {
        return Err(UNANSWERED.into());
    }
    asked["status"] = "answered".into();
    asked["revision"] = LATE.into();
    asked["response"] = json!(answer);
    Ok(())
}

/// What a user answered to a saved question after its reply was cut off, as the agent that goes on reads
/// it, or none where its own reply had the answer.
pub fn late_answer(asked: &Value) -> Option<String> {
    if asked["status"] != "answered" || asked["revision"] != LATE {
        return None;
    }
    let questions: Vec<Question> = serde_json::from_value(asked["questions"].clone()).ok()?;
    let answer: Answer = serde_json::from_value(asked["response"].clone()).ok()?;
    let said = questions.iter().map(|question| {
        let given = answer.answers.iter().find(|given| given.id == question.id);
        let values = given.map_or("They skipped it: decide yourself.".into(), |given| {
            format!("Their answer: {}", given.values.join(", "))
        });
        format!("{}\n{values}", question.question)
    });
    Some(said.collect::<Vec<_>>().join("\n\n"))
}

#[derive(Clone)]
enum Wire {
    Codex(Value, bool),
    /// Questions Codex does not wait for, answered by a message to its turn.
    CodexMessage,
    Claude(Value, bool),
    ClaudePlan(Value),
}
impl Wire {
    fn response(
        &self,
        request: Option<&Request>,
        answer: Option<&Answer>,
        error: Option<&str>,
    ) -> Value {
        let values: serde_json::Map<String, Value> = answer
            .into_iter()
            .flat_map(|a| &a.answers)
            .map(|a| (a.id.clone(), json!({"answers":a.values})))
            .collect();
        let result = json!({"answers":values,"skipped":answer.is_some_and(|a| a.skipped)});
        match self {
            Self::ClaudePlan(value) => plan_approval::response(value, answer, error),
            // No request waits for it (`Wire::message`).
            Self::CodexMessage => Value::Null,
            Self::Codex(value, dynamic) => {
                if *dynamic {
                    json!({"id":value["id"],"result":{"success":error.is_none(),"contentItems":[{"type":"inputText","text":error.map(String::from).unwrap_or_else(|| result.to_string())}]}})
                } else if let Some(error) = error {
                    json!({"id":value["id"],"error":{"code":-32602,"message":error}})
                } else {
                    json!({"id":value["id"],"result":{"answers":values}})
                }
            }
            Self::Claude(value, native) => {
                let response = if *native {
                    if error.is_some() || answer.is_some_and(|a| a.skipped) {
                        json!({"behavior":"deny","message":error.unwrap_or("The user skipped these questions. Continue without assuming an answer.")})
                    } else {
                        let mut input = value["request"]["input"].clone();
                        let answers: serde_json::Map<String, Value> = request
                            .into_iter()
                            .flat_map(|r| &r.questions)
                            .map(|q| {
                                let values = answer
                                    .unwrap()
                                    .answers
                                    .iter()
                                    .find(|a| a.id == q.id)
                                    .unwrap();
                                (q.question.clone(), json!(values.values.join(", ")))
                            })
                            .collect();
                        input["answers"] = json!(answers);
                        json!({"behavior":"allow","updatedInput":input})
                    }
                } else {
                    json!({"mcp_response":{"jsonrpc":"2.0","id":value["request"]["message"]["id"],"result":{"isError":error.is_some(),"content":[{"type":"text","text":error.map(String::from).unwrap_or_else(|| result.to_string())}]}}})
                };
                json!({"type":"control_response","response":{"subtype":"success","request_id":value["request_id"],"response":response}})
            }
        }
    }
    /// The message to the running turn that carries an answer, for questions no request waits for.
    /// Skipped ones send nothing.
    fn message(&self, request: &Request, answer: &Answer) -> Option<String> {
        (matches!(self, Self::CodexMessage) && !answer.skipped)
            .then(|| codex_answer(request, answer))
    }
}
struct Entry {
    request: Request,
    wire: Wire,
    submitted: Option<Answer>,
}
struct Run {
    connection: Option<String>,
    entries: HashMap<String, Entry>,
    tx: mpsc::UnboundedSender<Delivery>,
}
#[derive(Default, Clone)]
pub struct Questions(
    Arc<Mutex<HashMap<String, Run>>>,
    pub super::steering::Hub,
    pub super::elicitation::Hub,
    pub super::take_over::Hub,
    pub super::workflow_calls::Hub,
);
pub struct Delivery {
    /// The line for the CLI's input, or null when no request of its waits for the answer.
    pub payload: Value,
    /// The answer as a message to the running turn (`Request::nonblocking`), for the caller to send.
    pub message: Option<String>,
    request: Request,
    ack: oneshot::Sender<Result<(), String>>,
}
pub struct Session {
    approvals: plan_approval::Tracker,
    drafts: draft::Drafts,
    pub steering: super::steering::Session,
    pub elicitation: super::elicitation::Session,
    pub take_over: super::take_over::Session,
    pub workflow: super::workflow_calls::Session,
    /// The tools that reserve this computer for a measurement, and the gate before commands, in a
    /// saved Claude or Codex conversation with tools (`reservations::tools`).
    pub pc: Option<crate::reservations::tools::Session>,
    hub: Questions,
    run_id: String,
    channel: EventSink,
    pub rx: mpsc::UnboundedReceiver<Delivery>,
    parents: HashMap<String, Value>,
    consumed: HashSet<String>,
}
impl Questions {
    pub fn open(
        &self,
        run_id: &str,
        connection: Option<String>,
        channel: EventSink,
    ) -> Result<Session, String> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut runs = self
            .0
            .lock()
            .map_err(|_| "Question registry is unavailable")?;
        if runs.contains_key(run_id) {
            return Err("This run already exists".into());
        }
        runs.insert(
            run_id.into(),
            Run {
                connection: connection.clone(),
                entries: HashMap::new(),
                tx,
            },
        );
        Ok(Session {
            approvals: plan_approval::Tracker::default(),
            drafts: draft::Drafts::default(),
            elicitation: self.2.open(run_id, connection.clone(), channel.clone()),
            take_over: self.3.open(run_id, connection.clone()),
            workflow: self.4.open(run_id, connection.clone()),
            steering: self.1.open(run_id, connection, channel.clone()),
            pc: None,
            hub: self.clone(),
            run_id: run_id.into(),
            channel,
            rx,
            parents: HashMap::new(),
            consumed: HashSet::new(),
        })
    }
    pub async fn answer(
        &self,
        run_id: &str,
        connection: Option<&str>,
        answer: Answer,
    ) -> Result<(), String> {
        let rx = {
            let mut runs = self
                .0
                .lock()
                .map_err(|_| "Question registry is unavailable")?;
            let run = runs
                .get_mut(run_id)
                .ok_or("This run is no longer waiting. Its answers were not sent.")?;
            if run.connection.as_deref() != connection {
                return Err("This question belongs to another connection.".into());
            }
            let entry = run
                .entries
                .get_mut(&answer.request_id)
                .ok_or("This question is no longer available.")?;
            if !valid_answer(&entry.request, &answer) {
                return Err(UNANSWERED.into());
            }
            if entry.request.status == "answered"
                && entry.request.response.as_ref() == Some(&answer)
            {
                return Ok(());
            }
            if entry.request.status != "pending" || entry.submitted.is_some() {
                return Err("This question was already answered or is no longer waiting.".into());
            }
            let (tx, rx) = oneshot::channel();
            let payload = entry
                .wire
                .response(Some(&entry.request), Some(&answer), None);
            let message = entry.wire.message(&entry.request, &answer);
            let mut request = entry.request.clone();
            request.status = "answered".into();
            request.revision = 2;
            request.response = Some(answer.clone());
            entry.submitted = Some(answer);
            run.tx
                .send(Delivery {
                    payload,
                    message,
                    request,
                    ack: tx,
                })
                .map_err(|_| "The provider is no longer waiting.")?;
            rx
        };
        rx.await.map_err(|_| {
            "The run ended before confirming the answer. Check the saved reply.".to_string()
        })?
    }
}
impl Session {
    pub fn can_deliver(&self, delivery: &Delivery) -> bool {
        self.hub
            .0
            .lock()
            .ok()
            .and_then(|runs| {
                runs.get(&self.run_id)
                    .and_then(|r| r.entries.get(&delivery.request.id))
                    .map(|e| {
                        e.request.status == "pending" && e.submitted == delivery.request.response
                    })
            })
            .unwrap_or(false)
    }
    pub fn close(&self) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                for entry in run
                    .entries
                    .values_mut()
                    .filter(|e| e.request.status == "pending")
                {
                    entry.request.status = "cancelled".into();
                    entry.request.revision = 3;
                    let _ = self.channel.send(RunEvent::Question {
                        question: entry.request.clone(),
                        draft: None,
                    });
                }
            }
        }
    }
    #[cfg(test)]
    pub fn pending(&self) -> bool {
        self.hub
            .0
            .lock()
            .ok()
            .and_then(|runs| {
                runs.get(&self.run_id)
                    .map(|r| r.entries.values().any(|e| e.request.status == "pending"))
            })
            .unwrap_or(false)
    }
    pub fn delivered(&self, delivery: Delivery, result: Result<(), String>) {
        if result.is_ok() {
            if let Ok(mut runs) = self.hub.0.lock() {
                if let Some(entry) = runs
                    .get_mut(&self.run_id)
                    .and_then(|r| r.entries.get_mut(&delivery.request.id))
                {
                    entry.request = delivery.request.clone();
                }
            }
            let _ = self.channel.send(RunEvent::Question {
                question: delivery.request,
                draft: None,
            });
        } else if delivery.request.nonblocking {
            // The turn refused the message that carried it and goes on: it can be sent again.
            if let Ok(mut runs) = self.hub.0.lock() {
                if let Some(entry) = runs
                    .get_mut(&self.run_id)
                    .and_then(|r| r.entries.get_mut(&delivery.request.id))
                {
                    entry.submitted = None;
                }
            }
        }
        let _ = delivery.ack.send(result);
    }
    /// Records a question, or returns the provider's refusal. `draft` names the call whose
    /// draft the recorded question replaces.
    fn submit(
        &mut self,
        wire: Wire,
        args: &Value,
        native: bool,
        parent: bool,
        draft: Option<String>,
    ) -> Option<Value> {
        let parsed = if parent {
            parse(args, native)
        } else {
            Err("Only the parent conversation can ask the user questions.")
        };
        let questions = match parsed {
            Ok(q) => q,
            Err(e) => return Some(wire.response(None, None, Some(e))),
        };
        self.ask(wire, questions, draft);
        None
    }
    /// Records a question and shows it.
    fn ask(&mut self, wire: Wire, questions: Vec<Question>, draft: Option<String>) {
        let request = Request {
            plan_approval: None,
            id: uuid::Uuid::new_v4().to_string(),
            revision: 1,
            status: "pending".into(),
            questions,
            nonblocking: matches!(wire, Wire::CodexMessage),
            asked_at: crate::protocol::moment(None),
            response: None,
        };
        let Ok(mut runs) = self.hub.0.lock() else {
            return;
        };
        let Some(run) = runs.get_mut(&self.run_id) else {
            return;
        };
        run.entries.insert(
            request.id.clone(),
            Entry {
                request: request.clone(),
                wire,
                submitted: None,
            },
        );
        let _ = self.channel.send(RunEvent::Question {
            question: request,
            draft,
        });
    }
    /// Whether a line is a message of the conversation's own agent that asks without waiting
    /// (`request_user_input_async`), whose questions this records in its place.
    pub fn codex_message(&mut self, value: &Value, root: &str) -> bool {
        let params = &value["params"];
        let item = &params["item"];
        if root.is_empty()
            || value["method"] != "item/completed"
            || params["threadId"] != root
            || item["type"] != "agentMessage"
        {
            return false;
        }
        let Some(questions) = codex_nonblocking(item) else {
            return false;
        };
        // Their ids carry the message's, so a message reported again asks nothing twice.
        let asked = self
            .consumed
            .insert(item["id"].as_str().unwrap_or_default().into());
        if asked {
            self.ask(Wire::CodexMessage, questions, None);
        }
        true
    }
    pub fn codex(&mut self, value: &Value, root: &str) -> Option<Option<Value>> {
        let p = &value["params"];
        let dynamic = value["method"] == "item/tool/call" && p["tool"] == "studio_ask_user";
        if !dynamic
            && value["method"] != "item/tool/requestUserInput"
            && value["method"] != "tool/requestUserInput"
        {
            return None;
        }
        let parent =
            !root.is_empty() && p["threadId"] == root && (!dynamic || p["namespace"].is_null());
        Some(self.submit(
            Wire::Codex(value.clone(), dynamic),
            if dynamic { &p["arguments"] } else { p },
            false,
            parent,
            None,
        ))
    }
    pub fn observe_claude(&mut self, value: &Value) {
        self.observe_plan(value);
        for draft in self.drafts.observe(value) {
            let _ = self.channel.send(RunEvent::QuestionDraft {
                question_draft: draft,
            });
        }
        if value["type"] == "control_cancel_request" {
            if let Ok(mut runs) = self.hub.0.lock() {
                if let Some(run) = runs.get_mut(&self.run_id) {
                    for entry in run.entries.values_mut() {
                        if matches!(&entry.wire, Wire::Claude(v, _) | Wire::ClaudePlan(v) if v["request_id"] == value["request_id"])
                            && entry.request.status == "pending"
                        {
                            entry.request.status = "cancelled".into();
                            entry.request.revision = 3;
                            let _ = self.channel.send(RunEvent::Question {
                                question: entry.request.clone(),
                                draft: None,
                            });
                        }
                    }
                }
            }
            return;
        }
        if value["type"] != "assistant" || !value["parent_tool_use_id"].is_null() {
            return;
        }
        for block in value["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use"
                && matches!(
                    block["name"].as_str(),
                    Some("AskUserQuestion" | "mcp__agent_studio__studio_ask_user")
                )
            {
                if let Some(id) = block["id"].as_str().filter(|s| filled(s)) {
                    self.parents.insert(id.into(), block["input"].clone());
                }
            }
        }
    }
    pub fn claude(&mut self, value: &Value) -> Option<Option<Value>> {
        let r = &value["request"];
        let native = r["subtype"] == "can_use_tool" && r["tool_name"] == "AskUserQuestion";
        let mcp = r["subtype"] == "mcp_message"
            && r["server_name"] == "agent_studio"
            && r["message"]["method"] == "tools/call"
            && r["message"]["params"]["name"] == "studio_ask_user";
        if !native && !mcp {
            return None;
        }
        let args = if native {
            &r["input"]
        } else {
            &r["message"]["params"]["arguments"]
        };
        let parent = if native {
            r["tool_use_id"]
                .as_str()
                .filter(|id| self.parents.get(*id) == Some(args) && !self.consumed.contains(*id))
                .map(String::from)
        } else {
            self.parents
                .iter()
                .find(|(id, input)| *input == args && !self.consumed.contains(*id))
                .map(|(id, _)| id.clone())
        };
        if let Some(id) = &parent {
            self.consumed.insert(id.clone());
        }
        // The question replaces the draft its call wrote, in the same event; a refused call
        // closes its draft at once.
        let draft = parent.as_deref().and_then(|id| self.drafts.take(id));
        let response = self.submit(
            Wire::Claude(value.clone(), native),
            args,
            native,
            parent.is_some(),
            draft.as_ref().map(|d| d.id.clone()),
        );
        if let (Some(_), Some(draft)) = (&response, draft) {
            let _ = self.channel.send(RunEvent::QuestionDraft {
                question_draft: draft.closing(),
            });
        }
        Some(response)
    }
    pub fn resolved_codex(&self, value: &Value, root: &str) {
        if value["method"] != "serverRequest/resolved" || value["params"]["threadId"] != root {
            return;
        }
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.get_mut(&self.run_id) {
                for entry in run.entries.values_mut() {
                    if matches!(&entry.wire, Wire::Codex(v, _) if v["id"] == value["params"]["requestId"])
                        && entry.request.status == "pending"
                    {
                        entry.request.status = "cancelled".into();
                        entry.request.revision = 3;
                        let _ = self.channel.send(RunEvent::Question {
                            question: entry.request.clone(),
                            draft: None,
                        });
                    }
                }
            }
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(mut runs) = self.hub.0.lock() {
            if let Some(run) = runs.remove(&self.run_id) {
                for mut entry in run
                    .entries
                    .into_values()
                    .filter(|e| e.request.status == "pending")
                {
                    entry.request.status = "cancelled".into();
                    entry.request.revision = 3;
                    let _ = self.channel.send(RunEvent::Question {
                        question: entry.request,
                        draft: None,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args() -> Value {
        json!({"questions":[{"id":"format","header":"Format","question":"Choose format","options":[{"label":"Brief","description":"Short"},{"label":"Detailed","description":"Long"}],"multiSelect":false}]})
    }
    fn sink() -> EventSink {
        EventSink::new(|_| Ok(()))
    }
    fn pending(session: &Session) -> Request {
        session.hub.0.lock().unwrap()[&session.run_id]
            .entries
            .values()
            .next()
            .unwrap()
            .request
            .clone()
    }
    #[tokio::test]
    async fn answers_are_validated_bound_to_connection_and_delivered_once() {
        let hub = Questions::default();
        let mut session = hub.open("run", Some("connection".into()), sink()).unwrap();
        let call = json!({"id":19,"method":"item/tool/requestUserInput","params":{"threadId":"root","questions":args()["questions"]}});
        assert_eq!(session.codex(&call, "root"), Some(None));
        let request = pending(&session);
        let answer = Answer {
            request_id: request.id.clone(),
            skipped: false,
            answers: vec![AnswerItem {
                id: "format".into(),
                values: vec!["My own literal $(answer)".into()],
            }],
        };
        assert!(hub
            .answer("run", Some("other"), answer.clone())
            .await
            .is_err());
        let mut invalid = answer.clone();
        invalid.answers[0].id = "unknown".into();
        assert!(hub
            .answer("run", Some("connection"), invalid)
            .await
            .is_err());
        let answer2 = answer.clone();
        let (result, ()) = tokio::join!(
            hub.answer("run", Some("connection"), answer.clone()),
            async {
                let delivery = session.rx.recv().await.unwrap();
                assert_eq!(
                    delivery.payload,
                    json!({"id":19,"result":{"answers":{"format":{"answers":["My own literal $(answer)"]}}}})
                );
                assert!(hub
                    .answer("run", Some("connection"), answer2)
                    .await
                    .is_err());
                session.delivered(delivery, Ok(()));
            }
        );
        assert!(result.is_ok());
        assert!(!session.pending());
        assert!(hub
            .answer("run", Some("connection"), answer.clone())
            .await
            .is_ok());
        assert!(session.rx.try_recv().is_err());
        drop(session);
        assert!(hub.answer("run", Some("connection"), answer).await.is_err());
    }
    #[test]
    fn bounds_secret_fields_child_calls_and_resolved_requests_fail_closed() {
        let hub = Questions::default();
        let mut session = hub.open("run", None, sink()).unwrap();
        let mut call = json!({"id":"call","method":"item/tool/call","params":{"threadId":"child","tool":"studio_ask_user","arguments":args()}});
        assert_eq!(
            session.codex(&call, "root").unwrap().unwrap()["result"]["success"],
            false
        );
        call["params"]["threadId"] = json!("root");
        call["params"]["arguments"]["questions"][0]["isSecret"] = json!(true);
        assert!(session.codex(&call, "root").unwrap().is_some());
        call["params"]["arguments"] = args();
        assert_eq!(session.codex(&call, "root"), Some(None));
        assert!(session.pending());
        session.resolved_codex(&json!({"method":"serverRequest/resolved","params":{"threadId":"root","requestId":"call"}}), "root");
        assert!(!session.pending());
        let mut duplicates = args();
        duplicates["questions"]
            .as_array_mut()
            .unwrap()
            .push(args()["questions"][0].clone());
        assert!(parse(&duplicates, false).is_err());
        // Any number of questions and choices of any length, past the 4 questions of 2,000
        // characters with 12 choices earlier releases took.
        let many: Vec<Value> = (0..6)
            .map(|i| json!({"id":format!("q{i}"),"header":"h".repeat(150),"question":"a".repeat(3000),"options":(0..15).map(|o| json!({"label":format!("{o}{}", "l".repeat(250)),"description":"d".repeat(1500)})).collect::<Vec<_>>(),"multiSelect":true}))
            .collect();
        let parsed = parse(&json!({ "questions": many }), false).unwrap();
        assert_eq!((parsed.len(), parsed[5].options.len()), (6, 15));
    }
    #[tokio::test]
    async fn claude_native_and_sdk_tools_return_user_answers_without_approving_other_tools() {
        for native in [true, false] {
            let hub = Questions::default();
            let mut session = hub.open("run", None, sink()).unwrap();
            let input = args();
            session.observe_claude(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"parent-tool","name":if native {"AskUserQuestion"} else {"mcp__agent_studio__studio_ask_user"},"input":input}]}}));
            let request = if native {
                json!({"subtype":"can_use_tool","tool_name":"AskUserQuestion","tool_use_id":"parent-tool","input":input})
            } else {
                json!({"subtype":"mcp_message","server_name":"agent_studio","message":{"id":17,"method":"tools/call","params":{"name":"studio_ask_user","arguments":input}}})
            };
            let call = json!({"type":"control_request","request_id":"control-7","request":request});
            assert_eq!(session.claude(&call), Some(None));
            let question = pending(&session);
            let answer = Answer {
                request_id: question.id,
                answers: vec![AnswerItem {
                    id: if native { "q1" } else { "format" }.into(),
                    values: vec!["Brief".into()],
                }],
                skipped: false,
            };
            let (result, ()) = tokio::join!(hub.answer("run", None, answer), async {
                let delivery = session.rx.recv().await.unwrap();
                assert_eq!(delivery.payload["response"]["request_id"], "control-7");
                if native {
                    assert_eq!(
                        delivery.payload["response"]["response"]["updatedInput"]["answers"]
                            ["Choose format"],
                        "Brief"
                    );
                } else {
                    assert_eq!(
                        delivery.payload["response"]["response"]["mcp_response"]["id"],
                        17
                    );
                }
                session.delivered(delivery, Ok(()));
            });
            assert!(result.is_ok());
            assert!(
                session.claude(&call).unwrap().is_some(),
                "duplicate calls cannot ask again"
            );
            assert!(session
                .claude(&json!({"request":{"subtype":"can_use_tool","tool_name":"Bash"}}))
                .is_none());
        }
    }
    #[test]
    fn claude_shows_a_question_as_it_is_written_until_its_call_records_or_refuses_it() {
        let hub = Questions::default();
        let (tx, mut events) = mpsc::unbounded_channel();
        let mut session = hub
            .open(
                "run",
                None,
                EventSink::new(move |e| tx.send(e).map_err(|e| e.to_string())),
            )
            .unwrap();
        let stream =
            |event: Value| json!({"type":"stream_event","parent_tool_use_id":null,"event":event});
        let mut ask = |session: &mut Session, id: &str, input: &Value| {
            let text = input.to_string();
            let cut = text.find("Choose").map_or(text.len() / 2, |at| at + 3);
            session.observe_claude(&stream(json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":id,"name":"mcp__agent_studio__studio_ask_user","input":{}}})));
            for part in [&text[..cut], &text[cut..]] {
                session.observe_claude(&stream(json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":part}})));
            }
            // Claude Code 2.1.286 calls the tool before it ends the streamed block.
            session.observe_claude(&json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":id,"name":"mcp__agent_studio__studio_ask_user","input":input}]}}));
            let call = json!({"type":"control_request","request_id":id,"request":{"subtype":"mcp_message","server_name":"agent_studio","message":{"id":3,"method":"tools/call","params":{"name":"studio_ask_user","arguments":input}}}});
            let response = session.claude(&call).unwrap();
            session.observe_claude(&stream(json!({"type":"content_block_stop","index":0})));
            let mut seen = vec![];
            while let Ok(event) = events.try_recv() {
                seen.push(event);
            }
            (response, seen)
        };
        let (response, seen) = ask(&mut session, "asked", &args());
        assert!(response.is_none());
        let texts: Vec<String> = seen
            .iter()
            .filter_map(|e| match e {
                RunEvent::QuestionDraft { question_draft } => Some(
                    question_draft
                        .questions
                        .first()
                        .map(|q| q.question.clone())
                        .unwrap_or_default(),
                ),
                _ => None,
            })
            .collect();
        assert_eq!(texts, ["", "Cho", "Choose format"]);
        // The page reads these names.
        let wire = serde_json::to_value(&seen[2]).unwrap();
        assert_eq!(wire["kind"], "questiondraft");
        assert_eq!(wire["questionDraft"]["id"], "asked");
        assert_eq!(wire["questionDraft"]["questions"][0]["multiSelect"], false);
        assert!(wire["questionDraft"].get("closed").is_none());
        assert_eq!(
            serde_json::to_value(seen.last().unwrap()).unwrap()["draft"],
            "asked"
        );
        let Some(RunEvent::Question { question, draft }) = seen.last() else {
            panic!("the recorded question follows its drafts")
        };
        assert_eq!(
            (question.status.as_str(), draft.as_deref()),
            ("pending", Some("asked"))
        );
        // Invalid input is refused, and its draft closes with the refusal.
        let (response, seen) = ask(&mut session, "refused", &json!({"questions":[]}));
        assert!(response.is_some());
        let Some(RunEvent::QuestionDraft { question_draft }) = seen.last() else {
            panic!("the refused call closes its draft")
        };
        assert!(question_draft.closed && question_draft.id == "refused");
        assert!(!seen.iter().any(|e| matches!(e, RunEvent::Question { .. })));
    }
    #[test]
    fn multi_select_and_explicit_skip_are_preserved() {
        let mut request = Request {
            plan_approval: None,
            id: "request".into(),
            revision: 1,
            status: "pending".into(),
            questions: parse(&args(), false).unwrap(),
            nonblocking: false,
            asked_at: None,
            response: None,
        };
        let mut answer = Answer {
            request_id: "request".into(),
            skipped: false,
            answers: vec![AnswerItem {
                id: "format".into(),
                values: vec!["Brief".into(), "Detailed".into()],
            }],
        };
        assert!(!valid_answer(&request, &answer));
        request.questions[0].multi_select = true;
        assert!(valid_answer(&request, &answer));
        answer.skipped = true;
        assert!(!valid_answer(&request, &answer));
        answer.answers.clear();
        assert!(valid_answer(&request, &answer));
        let wire = Wire::Claude(json!({"request_id":1}), true);
        assert_eq!(
            wire.response(Some(&request), Some(&answer), None)["response"]["response"]["behavior"],
            "deny"
        );
    }
    #[tokio::test]
    async fn questions_codex_does_not_wait_for_are_answered_by_a_message_to_its_turn() {
        let hub = Questions::default();
        let mut session = hub.open("run", None, sink()).unwrap();
        let item = |id: &str, questions: Value| json!({"method":"item/completed","params":{"threadId":"root","turnId":"t","item":{"type":"agentMessage","id":id,"text":"Asked","phase":"final_answer","delivery":"async","questions":questions}}});
        let long = format!("Which\nregion? {}", "é".repeat(400));
        let asked = item(
            "m1",
            json!([{"title":long,"options":["Europe","Europe"," ","Asia"]},{"title":" ","options":null},{"title":"Anything else?","options":null}]),
        );
        // Only a finished message of the conversation's own agent asks, and once.
        let mut child = asked.clone();
        child["params"]["threadId"] = json!("child");
        let mut started = asked.clone();
        started["method"] = json!("item/started");
        for other in [
            &child,
            &started,
            &item("m2", json!([])),
            &item("m3", Value::Null),
        ] {
            assert!(!session.codex_message(other, "root"));
        }
        assert!(session.codex_message(&asked, "root"));
        assert!(session.codex_message(&asked, "root"));
        assert_eq!(hub.0.lock().unwrap()["run"].entries.len(), 1);
        let request = pending(&session);
        assert!(request.nonblocking);
        let wire = serde_json::to_value(&request).unwrap();
        let asked = wire["askedAt"].as_str().unwrap();
        let asked = chrono::DateTime::parse_from_rfc3339(asked).unwrap();
        let now = crate::protocol::now_ms().unwrap() as i64;
        let passed = now - asked.timestamp_millis();
        assert!((0..60_000).contains(&passed), "{passed}");
        assert_eq!(wire["nonblocking"], true);
        let ids: Vec<&str> = request.questions.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                r#"["request_user_input_async","m1",0]"#,
                r#"["request_user_input_async","m1",2]"#
            ]
        );
        let labels: Vec<&str> = request.questions[0]
            .options
            .iter()
            .map(|o| o.label.as_str())
            .collect();
        assert_eq!(labels, ["Europe", "Asia"]);
        assert!(request.questions[1].options.is_empty());
        let answer = Answer {
            request_id: request.id.clone(),
            skipped: false,
            answers: vec![
                AnswerItem {
                    id: request.questions[0].id.clone(),
                    values: vec!["Asia".into()],
                },
                AnswerItem {
                    id: request.questions[1].id.clone(),
                    values: vec!["No, \"go on\"".into()],
                },
            ],
        };
        // The turn refuses the message that carries the answer, which can then be sent again.
        for (result, accepted) in [(Err("Refused".into()), false), (Ok(()), true)] {
            let (answered, ()) = tokio::join!(hub.answer("run", None, answer.clone()), async {
                let delivery = session.rx.recv().await.unwrap();
                assert!(session.can_deliver(&delivery) && delivery.payload.is_null());
                let text = delivery.message.clone().unwrap();
                let replies: Value = serde_json::from_str(
                    text.strip_prefix("<send_user_message_question_reply>\n")
                        .and_then(|t| t.strip_suffix("\n</send_user_message_question_reply>"))
                        .unwrap(),
                )
                .unwrap();
                // Codex's own clients cut a long question to 512 bytes, on one line.
                let question = replies[0]["question"].as_str().unwrap();
                assert!(question.starts_with("Which region? é") && question.len() == 512);
                assert_eq!(replies[0]["answer"], "Asia");
                assert_eq!(replies[0]["questionItemId"], ids[0]);
                assert_eq!(replies[1]["answer"], "No, \"go on\"");
                session.delivered(delivery, result);
            });
            assert_eq!(answered.is_ok(), accepted);
            assert_eq!(session.pending(), !accepted);
        }
        // Skipped questions are closed without a word to the agent.
        assert!(session.codex_message(
            &item("m4", json!([{"title":"Now?","options":null}])),
            "root"
        ));
        let request = hub.0.lock().unwrap()["run"]
            .entries
            .values()
            .find(|e| e.request.status == "pending")
            .unwrap()
            .request
            .clone();
        let skip = Answer {
            request_id: request.id,
            skipped: true,
            answers: vec![],
        };
        let (skipped, ()) = tokio::join!(hub.answer("run", None, skip), async {
            let delivery = session.rx.recv().await.unwrap();
            assert!(delivery.payload.is_null() && delivery.message.is_none());
            session.delivered(delivery, Ok(()));
        });
        assert!(skipped.is_ok() && !session.pending());
        assert!(serde_json::to_value(pending_blocking()).unwrap()["nonblocking"].is_null());
    }
    /// A question that a reply waits for, as earlier releases read every question.
    fn pending_blocking() -> Request {
        let hub = Questions::default();
        let mut session = hub.open("run", None, sink()).unwrap();
        let call = json!({"id":1,"method":"item/tool/requestUserInput","params":{"threadId":"root","questions":args()["questions"]}});
        assert_eq!(session.codex(&call, "root"), Some(None));
        pending(&session)
    }
    #[test]
    fn claude_cancelled_control_requests_close_only_the_matching_question() {
        let hub = Questions::default();
        let mut session = hub.open("run", None, sink()).unwrap();
        session.observe_claude(&json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"tool","name":"AskUserQuestion","input":args()}]}}));
        let call = json!({"type":"control_request","request_id":"control","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","tool_use_id":"tool","input":args()}});
        assert_eq!(session.claude(&call), Some(None));
        session.observe_claude(&json!({"type":"control_cancel_request","request_id":"other"}));
        assert!(session.pending());
        session.observe_claude(&json!({"type":"control_cancel_request","request_id":"control"}));
        assert!(!session.pending());
        assert_eq!(pending(&session).status, "cancelled");
    }
    #[tokio::test]
    async fn a_reply_takes_any_number_of_questions_and_answers_of_any_length() {
        use std::{
            future::Future,
            task::{Context, Poll, Waker},
        };
        // Past the 16 calls and 256 KB of questions and answers a reply earlier releases kept.
        let hub = Questions::default();
        let mut session = hub.open("run", None, sink()).unwrap();
        let questions: Vec<Value> = (0..4).map(|i| json!({"id":format!("q{i}"),"header":"","question":"q".repeat(2000),"options":[],"multiSelect":false})).collect();
        for id in 0..20 {
            assert_eq!(session.codex(&json!({"id":id,"method":"item/tool/requestUserInput","params":{"threadId":"root","questions":questions}}), "root"), Some(None));
        }
        let requests: Vec<Request> = hub.0.lock().unwrap()["run"]
            .entries
            .values()
            .map(|e| e.request.clone())
            .collect();
        let mut waiting = vec![];
        let mut rejected = 0;
        for request in requests {
            let answer = Answer {
                request_id: request.id,
                skipped: false,
                answers: request
                    .questions
                    .into_iter()
                    .map(|q| AnswerItem {
                        id: q.id,
                        values: vec!["a".repeat(5000)],
                    })
                    .collect(),
            };
            let mut future = Box::pin(hub.answer("run", None, answer));
            match future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
            {
                Poll::Pending => waiting.push(future),
                Poll::Ready(result) => {
                    assert!(result.is_ok());
                    rejected += 1;
                }
            }
        }
        assert_eq!((rejected, waiting.len()), (0, 20));
        while let Ok(delivery) = session.rx.try_recv() {
            session.delivered(delivery, Ok(()));
        }
        for future in waiting {
            assert!(future.await.is_ok());
        }
    }
}
