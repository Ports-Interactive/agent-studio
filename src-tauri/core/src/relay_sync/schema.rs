//! Whether a conversation or the replicated settings are what the window can read: checked against
//! the schemas the window validates them with, exported from zod into `shared.schema.json`
//! (src/lib/sync-schema.test.ts), and a few of the rules zod checks besides. The sync takes in
//! nothing that fails, since the window refuses to open a workspace holding one such chat, and
//! saves nothing it merged that fails either.
use super::json::{id, list, text};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// One schema, compiled: what each keyword of it asks. Workflows read theirs with it too
/// (workflows/model.rs).
#[derive(Default)]
pub(crate) struct Rule {
    types: Option<Vec<String>>,
    constant: Option<Value>,
    choices: Option<Vec<Value>>,
    any_of: Vec<Rule>,
    one_of: Vec<Rule>,
    properties: Vec<(String, Rule)>,
    required: Vec<String>,
    /// `None` takes any other field, `Some(None)` none, `Some(Some(rule))` those that pass it.
    additional: Option<Option<Box<Rule>>>,
    names: Option<Box<Rule>>,
    items: Option<Box<Rule>>,
    min_items: Option<usize>,
    max_items: Option<usize>,
    min_length: Option<usize>,
    max_length: Option<usize>,
    minimum: Option<f64>,
    maximum: Option<f64>,
    above: Option<f64>,
    below: Option<f64>,
    pattern: Option<Regex>,
    /// What zod fills in for a field that is absent (`.default`).
    default: Option<Value>,
}

pub(crate) fn compile(schema: &Value) -> Result<Rule, String> {
    let Some(schema) = schema.as_object() else {
        return Ok(Rule::default());
    };
    let mut rule = Rule::default();
    for (keyword, value) in schema {
        match keyword.as_str() {
            "type" => {
                rule.types = Some(match value {
                    Value::String(one) => vec![one.clone()],
                    Value::Array(many) => many
                        .iter()
                        .filter_map(|t| t.as_str().map(str::to_owned))
                        .collect(),
                    _ => return Err(format!("type {value}")),
                })
            }
            "const" => rule.constant = Some(value.clone()),
            "enum" => rule.choices = value.as_array().cloned(),
            "anyOf" => rule.any_of = rules(value)?,
            "oneOf" => rule.one_of = rules(value)?,
            "properties" => {
                for (name, schema) in value.as_object().into_iter().flatten() {
                    rule.properties.push((name.clone(), compile(schema)?));
                }
            }
            "required" => {
                rule.required = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n.as_str().map(str::to_owned))
                    .collect()
            }
            "additionalProperties" => {
                rule.additional = Some(match value {
                    // Any other field, kept as it is.
                    Value::Bool(true) => Some(Box::default()),
                    Value::Bool(false) => None,
                    other => Some(Box::new(compile(other)?)),
                })
            }
            "propertyNames" => rule.names = Some(Box::new(compile(value)?)),
            "items" => rule.items = Some(Box::new(compile(value)?)),
            "minItems" => rule.min_items = value.as_u64().map(|n| n as usize),
            "maxItems" => rule.max_items = value.as_u64().map(|n| n as usize),
            "minLength" => rule.min_length = value.as_u64().map(|n| n as usize),
            "maxLength" => rule.max_length = value.as_u64().map(|n| n as usize),
            "minimum" => rule.minimum = value.as_f64(),
            "maximum" => rule.maximum = value.as_f64(),
            "exclusiveMinimum" => rule.above = value.as_f64(),
            "exclusiveMaximum" => rule.below = value.as_f64(),
            "pattern" => {
                let source = value.as_str().ok_or("pattern")?;
                rule.pattern =
                    Some(Regex::new(source).map_err(|e| format!("pattern {source}: {e}"))?);
            }
            // What a schema names or describes, and checks whose pattern says the same.
            "default" => rule.default = Some(value.clone()),
            "$schema" | "format" | "description" | "title" => {}
            other => return Err(format!("the keyword {other}")),
        }
    }
    Ok(rule)
}
fn rules(value: &Value) -> Result<Vec<Rule>, String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(compile)
        .collect()
}

fn is_type(value: &Value, kind: &str) -> bool {
    match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64()
                || value.is_u64()
                || value
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n.fract() == 0.0)
        }
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "null" => value.is_null(),
        _ => false,
    }
}

/// Where in a value a check is, as a path of its fields and places.
fn place(at: &[String]) -> String {
    format!("/{}", at.join("/"))
}

impl Rule {
    /// What the schema asks of an object's field, and of a list's items.
    pub(crate) fn property(&self, name: &str) -> Option<&Rule> {
        self.properties
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, rule)| rule)
    }
    pub(crate) fn each(&self) -> Option<&Rule> {
        self.items.as_deref()
    }

    /// `value`, which keeps this schema, as zod's parse gives it: an object without fields of its
    /// own beyond those it names leaves out the others, and one it names with a default and that
    /// is absent holds the default. A union takes the first form that fits, as zod's does.
    pub(crate) fn parsed(&self, value: &Value) -> Value {
        let fits = |rule: &&Rule| rule.check(value, &mut Vec::new()).is_none();
        if let Some(form) = self
            .any_of
            .iter()
            .find(fits)
            .or_else(|| self.one_of.iter().find(fits))
        {
            return form.parsed(value);
        }
        match value {
            Value::Object(fields) if !self.properties.is_empty() || self.additional.is_some() => {
                let mut out = Map::new();
                for (name, rule) in &self.properties {
                    match fields.get(name) {
                        Some(field) => {
                            out.insert(name.clone(), rule.parsed(field));
                        }
                        None => {
                            if let Some(default) = &rule.default {
                                // An object that may be left out whole has the defaults within it.
                                out.insert(name.clone(), rule.parsed(default));
                            }
                        }
                    }
                }
                if let Some(Some(rule)) = &self.additional {
                    for (name, field) in fields {
                        if !out.contains_key(name) {
                            out.insert(name.clone(), rule.parsed(field));
                        }
                    }
                }
                Value::Object(out)
            }
            Value::Array(items) => match &self.items {
                Some(rule) => Value::Array(items.iter().map(|item| rule.parsed(item)).collect()),
                None => value.clone(),
            },
            _ => value.clone(),
        }
    }

    /// Where `value` breaks this schema first, or `None` when it keeps it.
    pub(crate) fn check(&self, value: &Value, at: &mut Vec<String>) -> Option<String> {
        if let Some(types) = &self.types {
            if !types.iter().any(|kind| is_type(value, kind)) {
                return Some(format!("{} is not {}", place(at), types.join(" or ")));
            }
        }
        if let Some(constant) = &self.constant {
            if !super::json::same(value, constant) {
                return Some(format!("{} is not {constant}", place(at)));
            }
        }
        if let Some(choices) = &self.choices {
            if !choices
                .iter()
                .any(|choice| super::json::same(value, choice))
            {
                return Some(format!("{} is none of its choices", place(at)));
            }
        }
        if !self.any_of.is_empty()
            && !self
                .any_of
                .iter()
                .any(|rule| rule.check(value, &mut at.clone()).is_none())
        {
            return Some(format!("{} fits none of its forms", place(at)));
        }
        if !self.one_of.is_empty()
            && self
                .one_of
                .iter()
                .filter(|rule| rule.check(value, &mut at.clone()).is_none())
                .count()
                != 1
        {
            return Some(format!("{} fits not exactly one of its forms", place(at)));
        }
        match value {
            Value::Object(fields) => {
                for name in &self.required {
                    if !fields.contains_key(name) {
                        return Some(format!("{} lacks {name}", place(at)));
                    }
                }
                for (name, field) in fields {
                    at.push(name.clone());
                    let found = match self.properties.iter().find(|(known, _)| known == name) {
                        Some((_, rule)) => rule.check(field, at),
                        None => match &self.additional {
                            Some(None) => Some(format!("{} is not a field it may have", place(at))),
                            Some(Some(rule)) => rule.check(field, at),
                            None => None,
                        },
                    }
                    .or_else(|| {
                        self.names
                            .as_ref()
                            .and_then(|rule| rule.check(&Value::String(name.clone()), at))
                    });
                    at.pop();
                    if found.is_some() {
                        return found;
                    }
                }
            }
            Value::Array(items) => {
                if self.min_items.is_some_and(|least| items.len() < least) {
                    return Some(format!("{} holds too few items", place(at)));
                }
                if self.max_items.is_some_and(|most| items.len() > most) {
                    return Some(format!("{} holds too many items", place(at)));
                }
                if let Some(rule) = &self.items {
                    for (index, item) in items.iter().enumerate() {
                        at.push(index.to_string());
                        let found = rule.check(item, at);
                        at.pop();
                        if found.is_some() {
                            return found;
                        }
                    }
                }
            }
            Value::String(text) => {
                // zod counts a text's UTF-16 units, as JavaScript does.
                let length = text.encode_utf16().count();
                if self.min_length.is_some_and(|least| length < least)
                    || self.max_length.is_some_and(|most| length > most)
                {
                    return Some(format!("{} has the wrong length", place(at)));
                }
                if self.pattern.as_ref().is_some_and(|p| !p.is_match(text)) {
                    return Some(format!("{} is not of its form", place(at)));
                }
            }
            Value::Number(number) => {
                let n = number.as_f64().unwrap_or(f64::NAN);
                if self.minimum.is_some_and(|least| n < least)
                    || self.maximum.is_some_and(|most| n > most)
                    || self.above.is_some_and(|least| n <= least)
                    || self.below.is_some_and(|most| n >= most)
                {
                    return Some(format!("{} is out of bounds", place(at)));
                }
            }
            _ => {}
        }
        None
    }
}

struct Schemas {
    conversation: Rule,
    settings: Rule,
    /// Each field of a message, and of each list field the items, which what a reply records is
    /// checked against as it comes (reply_record.rs).
    fields: HashMap<String, Rule>,
    items: HashMap<String, Rule>,
}
fn schemas() -> &'static Result<Schemas, String> {
    static SCHEMAS: OnceLock<Result<Schemas, String>> = OnceLock::new();
    SCHEMAS.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!("shared.schema.json"))
            .map_err(|e| format!("The sync schemas are unreadable: {e}"))?;
        let message = &value["conversation"]["properties"]["messages"]["items"]["properties"];
        let mut fields = HashMap::new();
        let mut items = HashMap::new();
        for (name, schema) in message.as_object().into_iter().flatten() {
            if let Some(item) = schema.get("items") {
                items.insert(name.clone(), compile(item)?);
            }
            fields.insert(name.clone(), compile(schema)?);
        }
        Ok(Schemas {
            conversation: compile(&value["conversation"])?,
            settings: compile(&value["settings"])?,
            fields,
            items,
        })
    })
}

/// Where `value` is not what the window reads as the message field `field`: what a reply records
/// is checked as it comes, as the window's schemas check each event's part (`safeParse` in
/// src/lib/activity.ts), so the message it goes into stays one the window reads.
pub fn message_field_problem(field: &str, value: &Value) -> Option<String> {
    let schemas = match schemas() {
        Ok(schemas) => schemas,
        Err(error) => return Some(error.clone()),
    };
    match schemas.fields.get(field) {
        Some(rule) => rule.check(value, &mut vec![field.to_owned()]),
        None => Some(format!("A message has no field {field}")),
    }
}

/// Where `item` is not what the window reads as an item of the message's list field `field`: a
/// block of `blocks`, a question of `questions`.
pub fn message_item_problem(field: &str, item: &Value) -> Option<String> {
    let schemas = match schemas() {
        Ok(schemas) => schemas,
        Err(error) => return Some(error.clone()),
    };
    match schemas.items.get(field) {
        Some(rule) => rule.check(item, &mut vec![field.to_owned()]),
        None => Some(format!("A message has no list {field}")),
    }
}

/// `value` as the window's schema for the message field `field` parses it (`safeParse(...).data`),
/// or `None` where that schema refuses it.
pub fn message_field(field: &str, value: &Value) -> Option<Value> {
    let rule = schemas().as_ref().ok()?.fields.get(field)?;
    rule.check(value, &mut Vec::new())
        .is_none()
        .then(|| rule.parsed(value))
}

/// `item` as the window's schema for an item of the message's list field `field` parses it, or
/// `None` where that schema refuses it.
pub fn message_item(field: &str, item: &Value) -> Option<Value> {
    let rule = schemas().as_ref().ok()?.items.get(field)?;
    rule.check(item, &mut Vec::new())
        .is_none()
        .then(|| rule.parsed(item))
}

/// Where a message is not one the window reads, its own rules included.
pub fn message_problem(message: &Value) -> Option<String> {
    let schemas = match schemas() {
        Ok(schemas) => schemas,
        Err(error) => return Some(error.clone()),
    };
    let Value::Object(fields) = message else {
        return Some("A message is not an object".into());
    };
    for (name, value) in fields {
        let found = match schemas.fields.get(name) {
            Some(rule) => rule.check(value, &mut vec![name.clone()]),
            None => None,
        };
        if found.is_some() {
            return found;
        }
    }
    message_rules(message).map(str::to_owned)
}

/// A message as the window's schema parses it, or `None` where that schema or the message's own
/// rules refuse it.
pub fn message(message: &Value) -> Option<Value> {
    const HELD: [&str; 5] = ["id", "role", "blocks", "status", "createdAt"];
    let fields = message.as_object()?;
    if HELD.iter().any(|name| !fields.contains_key(*name)) || message_problem(message).is_some() {
        return None;
    }
    let rules = &schemas().as_ref().ok()?.fields;
    Some(Value::Object(
        fields
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), rules.get(name)?.parsed(value))))
            .collect(),
    ))
}

/// What names an item of a list, for telling whether one is named twice.
type Key<'a> = &'a dyn Fn(&Value) -> Option<String>;

/// Whether each item of a list has an id of its own.
fn unique(items: &[Value], key: impl Fn(&Value) -> Option<String>) -> bool {
    let mut seen = HashSet::new();
    items.iter().all(|item| seen.insert(key(item)))
}
fn by_id(item: &Value) -> Option<String> {
    id(item).map(str::to_owned)
}

/// The rules zod checks of a message beyond its schema (`messageSchema` in src/lib/domain.ts):
/// what a reply recorded belongs to its own run, and each list names an item once.
fn message_rules(message: &Value) -> Option<&'static str> {
    let assistant = text(message, "role") == Some("assistant");
    let run = text(message, "runId");
    if let Some(usage) = message.get("accountUsage").filter(|v| !v.is_null()) {
        if !assistant || text(usage, "runId") != run {
            return Some("Account observation does not match its response run");
        }
    }
    for field in [
        "steering",
        "elicitations",
        "sentFiles",
        "extraSentFiles",
        "laterSentFiles",
    ] {
        let items = list(message, field);
        if !items.is_empty() && (!assistant || items.iter().any(|item| text(item, "runId") != run))
        {
            return Some("A reply's record does not match its response run");
        }
    }
    for field in [
        "steering",
        "elicitations",
        "sentFiles",
        "extraSentFiles",
        "laterSentFiles",
        "artifacts",
        "screens",
        "questions",
    ] {
        if !unique(list(message, field), by_id) {
            return Some("A reply's record is listed twice");
        }
    }
    None
}

/// Where a conversation from the relay, or one a merge made, is not one the window can read.
pub fn conversation_problem(conversation: &Value) -> Option<String> {
    let schemas = match schemas() {
        Ok(schemas) => schemas,
        Err(error) => return Some(error.clone()),
    };
    if let Some(found) = schemas.conversation.check(conversation, &mut Vec::new()) {
        return Some(found);
    }
    let removed = conversation
        .get("rewind")
        .map(|rewind| list(rewind, "removed"))
        .unwrap_or(&[]);
    list(conversation, "messages")
        .iter()
        .chain(removed)
        .find_map(message_rules)
        .map(str::to_owned)
}

/// Where the replicated settings from the relay, or those a merge made, are not what the window
/// can read.
pub fn settings_problem(settings: &Value) -> Option<String> {
    let schemas = match schemas() {
        Ok(schemas) => schemas,
        Err(error) => return Some(error.clone()),
    };
    if let Some(found) = schemas.settings.check(settings, &mut Vec::new()) {
        return Some(found);
    }
    let chat = |item: &Value| text(item, "conversationId").map(str::to_owned);
    let checks: [(&str, Key); 6] = [
        ("appSessions", &by_id),
        ("pins", &chat),
        ("snoozes", &chat),
        ("comparisons", &by_id),
        ("queuedMessages", &by_id),
        ("accountColors", &|item: &Value| {
            text(item, "accountId").map(str::to_owned)
        }),
    ];
    for (field, key) in checks {
        if !unique(list(settings, field), key) {
            return Some(format!("{field} names an item twice"));
        }
    }
    if !unique(list(settings, "folderIcons"), |icon| {
        Some(super::settings::folder_key(icon))
    }) {
        return Some("Each folder has one icon.".into());
    }
    let runs: Vec<Value> = list(settings, "comparisons")
        .iter()
        .flat_map(|comparison| list(comparison, "runs").iter().cloned())
        .collect();
    if !unique(&runs, |run| text(run, "conversationId").map(str::to_owned)) {
        return Some("Each chat runs in one comparison.".into());
    }
    if let Some(order) = settings.get("sidebarOrder") {
        for space in ["chats", "pinned", "folders", "computers"] {
            if !unique(list(order, space), by_id) {
                return Some("Each item has one rank.".into());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CHAT: &str = "a0000000-0000-4000-8000-000000000000";
    const MESSAGE: &str = "b0000000-0000-4000-8000-000000000000";
    const RUN: &str = "c0000000-0000-4000-8000-000000000000";

    fn chat(messages: Value) -> Value {
        json!({
            "id": CHAT,
            "settings": {"provider": "claude", "model": "opus", "reasoning": "", "instructions": ""},
            "title": "A chat",
            "createdAt": "2026-12-20T00:00:00.000Z",
            "updatedAt": "2026-12-20T00:00:00.000Z",
            "messages": messages,
        })
    }

    #[test]
    fn the_schemas_compile() {
        assert!(schemas().is_ok(), "{:?}", schemas().as_ref().err());
    }

    #[test]
    fn a_chat_the_window_reads_passes_and_one_it_refuses_does_not() {
        let reply = json!({
            "id": MESSAGE, "role": "assistant", "blocks": [{"type": "markdown", "text": "Hi"}],
            "status": "complete", "createdAt": "2026-12-20T00:00:00.000Z", "runId": RUN,
        });
        assert_eq!(conversation_problem(&chat(json!([reply.clone()]))), None);
        // A field the window does not know is left alone, as zod leaves it.
        let mut newer = reply.clone();
        newer["laterField"] = json!({"any": 1});
        assert_eq!(conversation_problem(&chat(json!([newer]))), None);
        // A status a later release added is refused, as zod refuses it.
        let mut status = reply.clone();
        status["status"] = "paused".into();
        assert!(conversation_problem(&chat(json!([status]))).is_some());
        // A message id that is no id, and a missing title.
        let mut bad = reply.clone();
        bad["id"] = "not-an-id".into();
        assert!(conversation_problem(&chat(json!([bad]))).is_some());
        let mut untitled = chat(json!([]));
        untitled.as_object_mut().unwrap().remove("title");
        assert!(conversation_problem(&untitled).is_some());
        // What a reply recorded for another run.
        let mut other = reply;
        other["steering"] = json!([{"id": "d0000000-0000-4000-8000-000000000000", "text": "x", "runId": CHAT, "sequence": 1}]);
        assert!(conversation_problem(&chat(json!([other]))).is_some());
    }

    #[test]
    fn a_message_is_taken_as_the_window_parses_it() {
        let said = json!({
            "id": MESSAGE, "role": "user", "blocks": [{"type": "markdown", "text": "Hi", "later": 1}],
            "status": "complete", "createdAt": "2026-12-20T00:00:00.000Z", "laterField": {"any": 1},
        });
        let taken = message(&said).unwrap();
        assert_eq!(taken["blocks"], json!([{"type": "markdown", "text": "Hi"}]));
        assert!(taken.get("laterField").is_none());
        // A field left out stays out, whatever one the window cannot read is taken for.
        let mut written = said.clone();
        written["senders"] = json!([{"chatId": CHAT, "name": "Fix the login"}]);
        assert_eq!(message(&written).unwrap()["senders"], written["senders"]);
        written["senders"][0]["result"] = "limited".into();
        assert_eq!(message(&written).unwrap()["senders"], written["senders"]);
        let mut undated = said.clone();
        undated.as_object_mut().unwrap().remove("createdAt");
        assert!(message(&undated).is_none());
        let mut unnamed = said;
        unnamed["id"] = "no-id".into();
        assert!(message(&unnamed).is_none());
    }

    #[test]
    fn a_case_insensitive_pattern_stays_so() {
        let reply = json!({
            "id": MESSAGE, "role": "assistant", "blocks": [], "status": "complete",
            "createdAt": "2026-12-20T00:00:00.000Z", "runId": RUN,
            "sentFiles": [{"id": "g", "revision": 1, "runId": RUN, "toolId": "t",
                "files": [{"index": 0, "name": "a.png", "mediaType": "Image/PNG", "bytes": 1}]}],
        });
        assert_eq!(conversation_problem(&chat(json!([reply]))), None);
    }

    #[test]
    fn settings_name_each_item_once() {
        let fleet = json!({"computers": [], "environments": [], "accounts": [], "connections": []});
        assert_eq!(settings_problem(&json!({"fleet": fleet})), None);
        let pin = json!({"conversationId": CHAT, "at": "2026-12-20T00:00:00.000Z"});
        assert_eq!(
            settings_problem(&json!({"fleet": fleet, "pins": [pin]})),
            None
        );
        assert!(settings_problem(&json!({"fleet": fleet, "pins": [pin, pin]})).is_some());
        assert!(settings_problem(&json!({"pins": []})).is_some());
    }
}
