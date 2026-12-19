use super::schema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// Only the live run's owner may construct an active target. An old receipt
/// without that owner is always read-only, even if its saved status is pending.
#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    Chat {
        conversation_id: String,
        run_id: String,
        connection_id: Option<String>,
    },
    Workflow {
        run_id: String,
    },
    Writing,
    History,
}
impl Target {
    pub fn chat(conversation_id: &str, run_id: &str, connection_id: Option<&str>) -> Self {
        Self::Chat {
            conversation_id: conversation_id.into(),
            run_id: run_id.into(),
            connection_id: connection_id.map(str::to_owned),
        }
    }
    pub fn workflow(run_id: &str) -> Self {
        Self::Workflow {
            run_id: run_id.into(),
        }
    }
    fn active(&self) -> bool {
        match self {
            Self::Chat {
                conversation_id,
                run_id,
                ..
            } => filled(conversation_id) && filled(run_id),
            Self::Workflow { run_id } => filled(run_id),
            _ => false,
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    pub conversation_id: String,
    pub run_id: String,
    pub connection_id: Option<String>,
    pub request_id: String,
    pub revision: u64,
    /// Opaque per-attempt identity. Retrying never revives an old callback.
    attempt: String,
}
#[derive(Clone)]
pub enum Response {
    AnswerChat {
        ticket: Ticket,
        answers: Vec<Value>,
        skipped: bool,
    },
    Fetch(Ticket),
    OpenPage {
        ticket: Ticket,
        url: String,
    },
    Elicitation {
        ticket: Ticket,
        action: &'static str,
        content: Option<Value>,
    },
}
/// A link belongs to the device that displays it. A provider request belongs
/// to the computer running that chat. A URL cannot turn into an RPC payload.
pub enum Destination<'a> {
    Page(&'a str),
    Request(&'static str, Value),
}
impl Response {
    pub fn ticket(&self) -> &Ticket {
        match self {
            Self::AnswerChat { ticket, .. }
            | Self::Fetch(ticket)
            | Self::OpenPage { ticket, .. }
            | Self::Elicitation { ticket, .. } => ticket,
        }
    }
    /// Keep arguments out of workspace saves, diagnostics and exports.
    pub fn destination(&self) -> Destination<'_> {
        let t = self.ticket();
        let mut args = json!({"runId":t.run_id});
        if let Some(id) = &t.connection_id {
            args["connectionId"] = id.clone().into()
        }
        match self {
            Self::AnswerChat {
                answers, skipped, ..
            } => {
                args["answer"] =
                    json!({"requestId":t.request_id,"answers":answers,"skipped":skipped});
                Destination::Request("answer_question", args)
            }
            Self::Fetch(_) | Self::Elicitation { .. } => {
                args["input"] = json!({"requestId":t.request_id});
                if let Self::Elicitation {
                    action, content, ..
                } = self
                {
                    args["input"]["action"] = (*action).into();
                    if let Some(content) = content {
                        args["input"]["content"] = content.clone()
                    }
                }
                Destination::Request("manage_elicitation", args)
            }
            Self::OpenPage { url, .. } => Destination::Page(url),
        }
    }
}
#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Question {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<Choice>,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default)]
    is_secret: bool,
}
#[derive(Clone, PartialEq, Deserialize)]
pub(super) struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: String,
}
#[derive(Default)]
pub(super) struct Answer {
    pub selected: Vec<String>,
    pub custom: String,
}
impl Answer {
    pub fn choose(&mut self, q: &Question, index: usize) {
        let Some(choice) = q.options.get(index) else {
            return;
        };
        if !q.multi_select {
            self.custom.clear();
            self.selected = vec![choice.label.clone()];
        } else if let Some(i) = self.selected.iter().position(|v| v == &choice.label) {
            self.selected.remove(i);
        } else {
            self.selected.push(choice.label.clone())
        }
    }
    pub fn enter(&mut self, q: &Question, text: String) {
        if !q.multi_select && !text.trim().is_empty() {
            self.selected.clear()
        }
        self.custom = text;
    }
    pub fn valid(&self) -> bool {
        !self.custom.contains('\0') && (!self.selected.is_empty() || !self.custom.trim().is_empty())
    }
    fn collect(&self, q: &Question) -> Option<Value> {
        if !self.valid() {
            return None;
        }
        let custom = self.custom.trim();
        let mut values = self.selected.clone();
        if !custom.is_empty() && !values.iter().any(|v| v == custom) {
            values.push(custom.into())
        }
        if (!q.multi_select && values.len() != 1)
            || values.iter().collect::<HashSet<_>>().len() != values.len()
            || self
                .selected
                .iter()
                .any(|v| !q.options.iter().any(|o| o.label == *v))
        {
            return None;
        }
        Some(json!({"id":q.id,"values":values}))
    }
}
#[derive(Default)]
pub(super) struct Questions {
    pub items: Vec<Question>,
    pub answers: Vec<Answer>,
    pub page: usize,
}
fn filled(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\0')
}
impl Questions {
    fn read(request: &Value, writing: bool) -> Option<Self> {
        let mut items: Vec<Question> = serde_json::from_value(request["questions"].clone()).ok()?;
        let mut seen = HashSet::new();
        if items.is_empty() && !writing {
            return None;
        }
        for (i, item) in items.iter_mut().enumerate() {
            if writing {
                item.id = format!("q{}", i + 1)
            }
            if item.is_secret
                || !filled(&item.id)
                || !seen.insert(item.id.clone())
                || (!writing && !filled(&item.question))
            {
                return None;
            }
            if !writing {
                let mut labels = HashSet::new();
                if item
                    .options
                    .iter()
                    .any(|o| !filled(&o.label) || !labels.insert(&o.label))
                {
                    return None;
                }
            }
        }
        Some(Self {
            answers: (0..items.len()).map(|_| Answer::default()).collect(),
            items,
            page: 0,
        })
    }
    pub fn last(&self) -> bool {
        self.page + 1 == self.items.len()
    }
    pub fn complete(&self) -> bool {
        !self.items.is_empty() && self.answers.iter().all(Answer::valid)
    }
    fn collect(&self) -> Option<Vec<Value>> {
        if !self.last() || self.items.len() != self.answers.len() {
            return None;
        }
        self.items
            .iter()
            .zip(&self.answers)
            .map(|(q, a)| a.collect(q))
            .collect()
    }
}
pub(super) struct Plan {
    pub enter: bool,
    pub text: String,
    pub decision: Option<bool>,
}
impl Plan {
    fn read(request: &Value, questions: &Questions) -> Option<Self> {
        let action = &request["planApproval"];
        let enter = match action["action"].as_str()? {
            "enter" => true,
            "exit" => false,
            _ => return None,
        };
        let text = action["text"].as_str().unwrap_or_default();
        if !enter && !filled(text) {
            return None;
        }
        let [q] = questions.items.as_slice() else {
            return None;
        };
        if q.id != "approval"
            || q.multi_select
            || !q
                .options
                .iter()
                .map(|o| o.label.as_str())
                .eq(["Approve", "Decline"])
        {
            return None;
        }
        let receipt = &request["response"];
        let decision = if request["status"] == "answered" && receipt["requestId"] == request["id"] {
            if receipt["skipped"] == true {
                Some(false)
            } else if receipt["answers"][0]["id"] == "approval" {
                match receipt["answers"][0]["values"][0].as_str() {
                    Some("Approve") => Some(true),
                    Some("Decline") => Some(false),
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };
        Some(Self {
            enter,
            text: text.into(),
            decision,
        })
    }
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Receipt {
    pub id: String,
    pub run_id: String,
    pub server_name: String,
    pub mode: String,
    pub revision: u64,
    pub status: String,
}
pub(super) struct Private {
    pub message: String,
    pub url: Option<String>,
    pub fields: Vec<schema::Field>,
    pub values: Map<String, Value>,
    pub opened: bool,
}
impl Private {
    fn read(mut result: Value, receipt: &Receipt) -> Result<Self, String> {
        let invalid = "Could not load this MCP request.";
        let actual: Receipt = Receipt::deserialize(&result).map_err(|_| invalid)?;
        if actual != *receipt || actual.status != "pending" {
            return Err("This MCP request has changed.".into());
        }
        let message = schema::text(&result["message"])?;
        let fields: Vec<schema::Field> =
            serde_json::from_value(result["fields"].take()).map_err(|_| invalid)?;
        let url = match receipt.mode.as_str() {
            "url" if fields.is_empty() => Some(schema::safe_url(&result["url"])?),
            "form" if result["url"].is_null() => None,
            _ => return Err(schema::INVALID.into()),
        };
        let mut keys = HashSet::new();
        let mut values = Map::new();
        for f in &fields {
            let mut ids = HashSet::new();
            if !filled(&f.key)
                || !filled(&f.title)
                || !keys.insert(&f.key)
                || !matches!(
                    f.kind.as_str(),
                    "string" | "boolean" | "integer" | "number" | "array"
                )
                || (f.kind == "array" && f.options.is_empty())
                || (!matches!(f.kind.as_str(), "string" | "array") && !f.options.is_empty())
                || f.options
                    .iter()
                    .any(|o| !filled(&o.label) || !filled(&o.value) || !ids.insert(&o.value))
                || f.format
                    .as_ref()
                    .is_some_and(|s| !matches!(s.as_str(), "email" | "date" | "date-time" | "uri"))
                || f.pattern
                    .as_ref()
                    .is_some_and(|pattern| regex::Regex::new(pattern).is_err())
                || f.minimum.zip(f.maximum).is_some_and(|(a, b)| a > b)
                || f.min_length.zip(f.max_length).is_some_and(|(a, b)| a > b)
                || f.min_items.zip(f.max_items).is_some_and(|(a, b)| a > b)
            {
                return Err(schema::INVALID.into());
            }
            if let Some(default) = &f.default {
                if !schema::valid_value(f, default) {
                    return Err(schema::INVALID.into());
                }
                values.insert(f.key.clone(), default.clone());
            }
        }
        Ok(Self {
            message,
            url,
            fields,
            values,
            opened: false,
        })
    }
    pub fn content(&self) -> Result<Value, (usize, String)> {
        let mut result = Map::new();
        for (index, field) in self.fields.iter().enumerate() {
            let raw = self
                .values
                .get(&field.key)
                .filter(|v| field.kind == "string" || v.as_str() != Some(""));
            let Some(raw) = raw else {
                if field.required {
                    return Err((index, format!("Enter {}.", field.title)));
                }
                continue;
            };
            let invalid = || {
                (
                    index,
                    format!("Check {} and its input limits.", field.title),
                )
            };
            let value = match field.kind.as_str() {
                "integer" | "number" if raw.is_string() => {
                    let parsed = raw
                        .as_str()
                        .unwrap_or_default()
                        .trim()
                        .parse::<f64>()
                        .map_err(|_| invalid())?;
                    if !parsed.is_finite() || parsed.abs() > 9_007_199_254_740_991. {
                        return Err(invalid());
                    }
                    if parsed.fract() == 0. {
                        Value::from(parsed as i64)
                    } else {
                        Value::from(parsed)
                    }
                }
                _ => raw.clone(),
            };
            if !schema::valid_value(field, &value) {
                return Err(invalid());
            }
            result.insert(field.key.clone(), value);
        }
        Ok(Value::Object(result))
    }
    pub fn toggle(&mut self, index: usize, option: usize) {
        let Some(field) = self.fields.get(index).filter(|f| f.kind == "array") else {
            return;
        };
        let Some(choice) = field.options.get(option) else {
            return;
        };
        let value = self
            .values
            .entry(&field.key)
            .or_insert_with(|| Value::Array(vec![]));
        if let Some(values) = value.as_array_mut() {
            if let Some(i) = values.iter().position(|v| v == &choice.value) {
                values.remove(i);
            } else {
                values.push(choice.value.clone().into())
            }
        }
    }
}
pub(super) enum Body {
    Questions(Questions),
    Approval(Plan),
    Mcp(Receipt, Option<Box<Private>>),
    Invalid,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Submit,
    Skip,
    Plan(bool),
    Fetch,
    Open,
    Accept,
    Decline,
    Cancel,
}
pub(super) struct Session {
    pub target: Target,
    pub id: String,
    pub revision: u64,
    pub status: String,
    pub body: Body,
    pub error: String,
    pub error_at: Option<usize>,
    pending: Option<(Ticket, Action)>,
    pub sent: bool,
    pub fetch_due: bool,
}
impl Session {
    pub fn new(target: Target, request: Value) -> Self {
        let id = request["id"].as_str().unwrap_or_default().to_string();
        let revision = request["revision"].as_u64().unwrap_or_default();
        let status = if target == Target::Writing {
            if request["closed"] == true {
                "cancelled"
            } else {
                "pending"
            }
        } else {
            request["status"].as_str().unwrap_or_default()
        }
        .to_owned();
        let body = Self::decode(&target, &request, &id, revision, &status).unwrap_or(Body::Invalid);
        let fetch_due = matches!(body, Body::Mcp(..)) && status == "pending" && target.active();
        Self {
            target,
            id,
            revision,
            status,
            body,
            error: String::new(),
            error_at: None,
            pending: None,
            sent: false,
            fetch_due,
        }
    }
    fn decode(
        target: &Target,
        request: &Value,
        id: &str,
        revision: u64,
        status: &str,
    ) -> Option<Body> {
        let writing = target == &Target::Writing;
        if !filled(id) || (!writing && studio_domain::uuid(id).is_err()) || revision == 0 {
            return None;
        }
        if request.get("serverName").is_some() {
            let receipt: Receipt = serde_json::from_value(request.clone()).ok()?;
            if !matches!(receipt.mode.as_str(), "form" | "url")
                || !matches!(status, "pending" | "accepted" | "declined" | "cancelled")
                || !filled(&receipt.server_name)
                || studio_domain::uuid(&receipt.run_id).is_err()
                || !matches!(target, Target::History)
                    && !matches!(target,Target::Chat{run_id,..} if *run_id==receipt.run_id)
            {
                return None;
            }
            return Some(Body::Mcp(receipt, None));
        }
        if !writing
            && (revision > 3
                || !matches!(status, "pending" | "answered" | "cancelled")
                || status == "pending" && request.get("response").is_some_and(|v| !v.is_null()))
        {
            return None;
        }
        let questions = Questions::read(request, writing)?;
        if request.get("planApproval").is_some_and(|v| !v.is_null()) {
            if !matches!(target, Target::Chat { .. } | Target::History) {
                return None;
            }
            return Plan::read(request, &questions).map(Body::Approval);
        }
        Some(Body::Questions(questions))
    }
    pub fn active(&self) -> bool {
        self.status == "pending"
            && self.target.active()
            && !self.sent
            && !matches!(self.body, Body::Invalid)
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn loading(&self) -> bool {
        self.fetch_due || matches!(self.pending, Some((_, Action::Fetch)))
    }
    pub fn editable(&self) -> bool {
        self.active() && !self.busy()
    }
    pub fn hidden(&self) -> bool {
        matches!(self.body, Body::Questions(_))
            && (self.sent
                || self.status == "answered"
                || (self.target == Target::Writing && self.status == "cancelled"))
    }
    /// A live receipt replacement is often a relay checkpoint carrying the
    /// same request. An ended request never becomes answerable again.
    pub fn replace(&mut self, target: Target, request: Value) -> bool {
        let same = request["id"] == self.id;
        if same && self.target != Target::Writing {
            let revision = request["revision"].as_u64().unwrap_or_default();
            // Never keep showing one server's private form under another
            // receipt. A changed identity cannot be a duplicate checkpoint.
            if let Body::Mcp(receipt, _) = &self.body
                && revision >= self.revision
                && (request["runId"] != receipt.run_id
                    || request["mode"] != receipt.mode
                    || request["serverName"] != receipt.server_name)
            {
                self.close();
                return true;
            }
            if target == self.target
                && revision <= self.revision
                && (self.status != "pending" || request["status"] == "pending")
            {
                return false;
            }
            if (self.status != "pending" || self.sent || self.target == Target::History)
                && request["status"] == "pending"
            {
                return false;
            }
            if target.active() && target != self.target {
                self.close();
                return true;
            }
        }
        if same
            && target == Target::Writing
            && self.target == Target::Writing
            && (self.status == "cancelled"
                || request["revision"].as_u64().unwrap_or_default() <= self.revision)
        {
            return false;
        }
        let mut next = Self::new(target, request);
        if same
            && next.target == self.target
            && next.active()
            && self.active()
            && let (Body::Questions(old), Body::Questions(new)) = (&mut self.body, &mut next.body)
            && old.items == new.items
        {
            new.answers = std::mem::take(&mut old.answers);
            new.page = old.page;
        }
        *self = next;
        true
    }
    pub fn close(&mut self) {
        self.target = Target::History;
        self.pending = None;
        self.fetch_due = false;
        self.error.clear();
        self.error_at = None;
        self.drop_input();
    }
    fn drop_input(&mut self) {
        match &mut self.body {
            Body::Questions(q) => q.answers.clear(),
            Body::Mcp(_, input) => *input = None,
            _ => {}
        }
    }
    pub fn issue(&mut self, action: Action) -> Option<Response> {
        if !self.editable() {
            return None;
        }
        let (conversation_id, run_id, connection_id) = match &self.target {
            Target::Chat {
                conversation_id,
                run_id,
                connection_id,
            } => (
                conversation_id.clone(),
                run_id.clone(),
                connection_id.clone(),
            ),
            Target::Workflow { run_id } => (String::new(), run_id.clone(), None),
            _ => return None,
        };
        let ticket = Ticket {
            conversation_id,
            run_id,
            connection_id,
            request_id: self.id.clone(),
            revision: self.revision,
            attempt: studio_domain::new_id(),
        };
        let event = match (&self.body, action) {
            (Body::Questions(q), Action::Submit) => Response::AnswerChat {
                ticket,
                answers: q.collect()?,
                skipped: false,
            },
            (Body::Questions(_), Action::Skip) => Response::AnswerChat {
                ticket,
                answers: vec![],
                skipped: true,
            },
            (Body::Approval(_), Action::Plan(yes)) => Response::AnswerChat {
                ticket,
                answers: vec![json!({"id":"approval","values":[if yes{"Approve"}else{"Decline"}]})],
                skipped: false,
            },
            (Body::Mcp(_, None), Action::Fetch) => Response::Fetch(ticket),
            (Body::Mcp(_, Some(input)), Action::Open) => Response::OpenPage {
                ticket,
                url: input.url.clone()?,
            },
            (Body::Mcp(_, Some(input)), Action::Accept) => {
                let content = if input.url.is_some() {
                    if !input.opened {
                        return None;
                    }
                    None
                } else {
                    match input.content() {
                        Ok(value) => Some(value),
                        Err((i, error)) => {
                            self.error = error;
                            self.error_at = Some(i);
                            return None;
                        }
                    }
                };
                Response::Elicitation {
                    ticket,
                    action: "accept",
                    content,
                }
            }
            (Body::Mcp(..), Action::Decline | Action::Cancel) => Response::Elicitation {
                ticket,
                action: if action == Action::Decline {
                    "decline"
                } else {
                    "cancel"
                },
                content: None,
            },
            _ => return None,
        };
        self.fetch_due = false;
        self.pending = Some((event.ticket().clone(), action));
        self.error.clear();
        self.error_at = None;
        Some(event)
    }
    pub fn current(&self, ticket: &Ticket) -> bool {
        self.active()
            && self
                .pending
                .as_ref()
                .is_some_and(|(held, _)| held == ticket)
    }
    pub fn settle(&mut self, ticket: &Ticket, result: Result<Value, String>) -> bool {
        if !self.current(ticket) {
            return false;
        }
        let Some((_, action)) = self.pending.take() else {
            return false;
        };
        match (action, result) {
            (Action::Fetch, result) => {
                if let Body::Mcp(receipt, body) = &mut self.body {
                    match result {
                        Ok(value) => match Private::read(value, receipt) {
                            Ok(input) => *body = Some(Box::new(input)),
                            Err(message) => self.error = message,
                        },
                        Err(_) => {
                            self.error = concat!(
                                "Could not load this MCP request. ",
                                "It may have ended, or its computer may be offline."
                            )
                            .into()
                        }
                    }
                }
            }
            (Action::Open, result) => {
                if result.is_ok()
                    && let Body::Mcp(_, Some(input)) = &mut self.body
                {
                    input.opened = true
                } else {
                    self.error = "Could not open the page. Try again.".into()
                }
            }
            (_, Err(message)) => {
                self.error = message.strip_prefix("Error: ").unwrap_or(&message).into()
            }
            (action, Ok(_)) => {
                self.sent = true;
                if let Action::Plan(approve) = action
                    && let Body::Approval(plan) = &mut self.body
                {
                    plan.decision = Some(approve)
                }
                self.drop_input()
            }
        }
        true
    }
}
