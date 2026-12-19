//! One-pass workflow templates. Replacement values are data, including placeholders
//! inside an agent's reply or a webhook's payload.
use crate::*;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock},
};
use studio_domain::{Chat, Role, Status, iso};

pub(crate) mod ecma;

// Use JavaScript's \s for the three static template expressions, too.
fn pattern(source: &str) -> Regex {
    Regex::new(&source.replace(r"\s", ecma::SPACE)).expect("workflow template expression")
}

pub static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| pattern(r"\{\{\s*([^{}]*?)\s*\}\}"));
pub fn template_paths(text: &str) -> Vec<&str> {
    let mut seen = HashSet::new();
    PLACEHOLDER
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|s| ecma::trim(s.as_str())))
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .collect()
}
pub fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => crate::tree::format(value, crate::tree::Style::Pretty),
    }
}
pub fn render_template(text: &str, mut resolve: impl FnMut(&str) -> Value) -> String {
    PLACEHOLDER
        .replace_all(text, |c: &regex::Captures<'_>| {
            let value = resolve(ecma::trim(&c[1]));
            let text = value_text(&value);
            crate::tree::discard(value);
            text
        })
        .into_owned()
}
pub fn value_at<'a>(mut value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    for part in path {
        value = match value {
            Value::Array(items) => {
                let index = ecma::number(part)?;
                if index.fract() != 0.0 {
                    return None;
                }
                let index = index as isize;
                let index = if index < 0 {
                    items.len().checked_add_signed(index)?
                } else {
                    index as usize
                };
                items.get(index)?
            }
            Value::Object(object) => object.get(*part)?,
            _ => return None,
        }
    }
    Some(value)
}
pub fn reply_json(text: &str) -> Option<Value> {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)```(?:json)?\s*\n(.*?)\n```"));
    if let Ok(v) = crate::tree::read(ecma::trim(text)) {
        return Some(v);
    }
    if let Some(found) = FENCE.captures(text)
        && let Ok(v) = crate::tree::read(&found[1])
    {
        return Some(v);
    }
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(first), Some(last)) = (text.find(open), text.rfind(close))
            && first < last
            && let Ok(v) = crate::tree::read(&text[first..=last])
        {
            return Some(v);
        }
    }
    None
}
pub fn loop_items(value: Value) -> Vec<Value> {
    static BULLET: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*(?:[-*•]|[0-9]+[.)])\s+"));
    let unwrap = |v: Value| -> Result<Vec<Value>, Value> {
        match v {
            Value::Array(a) => Ok(a),
            Value::Object(m) if m.values().filter(|i| i.is_array()).count() == 1 => {
                let mut items = vec![];
                for value in m.into_values() {
                    if let Value::Array(a) = value {
                        items = a;
                    } else {
                        crate::tree::discard(value);
                    }
                }
                Ok(items)
            }
            v => Err(v),
        }
    };
    if value.is_array() || value.is_object() {
        return unwrap(value).unwrap_or_else(|v| vec![v]);
    }
    let text = value_text(&value);
    if let Some(parsed) = reply_json(&text) {
        match unwrap(parsed) {
            Ok(items) => return items,
            Err(value) => crate::tree::discard(value),
        }
    }
    text.lines()
        .map(|line| ecma::trim(&BULLET.replace(line, "")).to_string())
        .filter(|s| !s.is_empty())
        .map(Value::String)
        .collect()
}
/// Matching untrusted expressions is a background operation. The workflow
/// runtime dispatches this branch outside both GPUI and the lease supervisor.
pub fn condition_holds(op: &str, left: &str, right: &str, ignore_case: bool) -> bool {
    let number = |v: &str| {
        let trimmed = ecma::trim(v);
        if trimmed.is_empty() {
            return None;
        }
        ecma::number(&trimmed.replace(',', ""))
    };
    match op {
        "matches" => ecma::matches(left, right, ignore_case),
        "greater" | "less" => number(left)
            .zip(number(right))
            .is_some_and(|(a, b)| if op == "greater" { a > b } else { a < b }),
        "empty" => ecma::trim(left).is_empty(),
        "notEmpty" => !ecma::trim(left).is_empty(),
        "true" => !matches!(
            ecma::trim(left).to_lowercase().as_str(),
            "" | "false" | "no" | "0" | "null" | "undefined" | "off"
        ),
        "contains" | "notContains" | "equals" | "notEquals" => {
            let mut a = left;
            let mut b = right;
            let folded;
            if ignore_case {
                folded = (a.to_lowercase(), b.to_lowercase());
                a = &folded.0;
                b = &folded.1;
            }
            if matches!(op, "equals" | "notEquals") {
                (ecma::trim(a) == ecma::trim(b)) == (op == "equals")
            } else {
                a.contains(b) == (op == "contains")
            }
        }
        _ => false,
    }
}
pub fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}
pub fn chat_text(chat: &Chat, what: &str, count: usize) -> String {
    if what == "reply" {
        return chat
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant && m.status == Status::Complete)
            .map(|m| m.text())
            .unwrap_or_default();
    }
    let start = if what == "chat" {
        0
    } else {
        chat.messages.len().saturating_sub(count)
    };
    chat.messages[start..]
        .iter()
        .map(|m| {
            let role = if m.role == Role::User {
                "User"
            } else {
                "Assistant"
            };
            format!("{role}:\n{}", m.text())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
pub fn child_scope(loop_step: &Activation, index: u64) -> String {
    if loop_step.scope.is_empty() {
        format!("{}#{index}", loop_step.id)
    } else {
        format!("{}/{}#{index}", loop_step.scope, loop_step.id)
    }
}
pub fn latest<'a>(
    run: &'a WorkflowRun,
    node_id: &str,
    scope: &str,
    filter: impl Fn(&Activation) -> bool,
) -> Option<&'a Activation> {
    let mut fallback = None;
    let mut parent = None;
    for a in run
        .activations
        .iter()
        .rev()
        .filter(|a| a.node_id == node_id && filter(a))
    {
        if a.scope == scope {
            return Some(a);
        }
        if fallback.is_none() {
            fallback = Some(a);
        }
        if (a.scope.is_empty()
            || scope
                .strip_prefix(&a.scope)
                .is_some_and(|s| s.starts_with('/')))
            && parent.is_none_or(|prev: &Activation| prev.scope.len() < a.scope.len())
        {
            parent = Some(a);
        }
    }
    parent.or(fallback)
}

pub struct TemplateContext<'a> {
    pub id: &'a str,
    pub run: &'a WorkflowRun,
    pub chats: &'a HashMap<String, Arc<Chat>>,
    pub now: u64,
}
impl TemplateContext<'_> {
    pub fn output_text(&self, output: Option<&StepOutput>) -> String {
        let Some(output) = output else {
            return String::new();
        };
        if let Some(text) = &output.text {
            return text.clone();
        }
        if let Some(reference) = &output.reference
            && let Some(chat) = self.chats.get(&reference.conversation_id)
            && let Some(message) = chat.messages.iter().find(|m| m.id == reference.message_id)
        {
            return message.text();
        }
        output.json.as_deref().map(value_text).unwrap_or_default()
    }
    pub fn raw(&self, template: &str, activation: &Activation) -> Value {
        let text = ecma::trim(template);
        if let Some(c) = PLACEHOLDER.captures(text)
            && c[0] == *text
            && !c[1].is_empty()
        {
            return self.resolve(ecma::trim(&c[1]), activation);
        }
        Value::String(self.render(template, activation))
    }
    pub fn render(&self, template: &str, activation: &Activation) -> String {
        render_template(template, |path| self.resolve(path, activation))
    }
    fn field(&self, output: Option<&StepOutput>, path: &[&str]) -> Value {
        match path {
            [] | ["output", ..] => self.output_text(output).into(),
            ["json", remaining @ ..] => {
                if let Some(v) = output.and_then(|o| o.json.as_ref()) {
                    return value_at(v, remaining)
                        .map(crate::tree::copy)
                        .unwrap_or_default();
                }
                reply_json(&self.output_text(output))
                    .and_then(|v| {
                        let found = value_at(&v, remaining).map(crate::tree::copy);
                        crate::tree::discard(v);
                        found
                    })
                    .unwrap_or_default()
            }
            ["chat", ..] => json!(
                output
                    .and_then(|o| o.reference.as_ref())
                    .map(|r| &r.conversation_id)
            ),
            _ => Value::Null,
        }
    }
    pub fn resolve(&self, path: &str, activation: &Activation) -> Value {
        let mut parts = path.split('.');
        let head = parts.next().unwrap_or_default();
        let rest: Vec<_> = parts.collect();
        let part = |v: &Value| {
            value_at(v, &rest)
                .map(crate::tree::copy)
                .unwrap_or_default()
        };
        let run = self.run;
        match head {
            "input" => match rest.as_slice() {
                [] => json!(run.inputs),
                [key] => json!(run.inputs.get(*key)),
                _ => Value::Null,
            },
            "run" => part(&json!({"id":self.id,"title":run.title})),
            "now" => iso(self.now).into(),
            "item" | "index" => {
                let Some((controller, index)) = activation
                    .scope
                    .rsplit('/')
                    .next()
                    .and_then(|p| p.split_once('#'))
                else {
                    return Value::Null;
                };
                let Some(state) = run
                    .activations
                    .iter()
                    .find(|a| a.id == controller)
                    .and_then(|a| a.iteration.as_ref())
                else {
                    return Value::Null;
                };
                let Ok(i) = index.parse::<usize>() else {
                    return Value::Null;
                };
                if head == "index" {
                    return json!(i);
                }
                state
                    .items
                    .get(i)
                    .map(|item| part(item))
                    .unwrap_or_default()
            }
            "previous" => self.field(activation.input.as_ref(), &rest),
            "trigger" => {
                let Some(t) = &run.trigger else {
                    return Value::Null;
                };
                match rest.as_slice() {
                    ["kind", ..] => t.kind.clone().into(),
                    ["id", ..] => t.key.clone().unwrap_or_default().into(),
                    ["previous", ..] => t.previous.clone().unwrap_or_default().into(),
                    ["headers", remaining @ ..] => {
                        let headers = t
                            .headers
                            .as_ref()
                            .map(|h| json!(h))
                            .unwrap_or_else(|| json!({}));
                        value_at(&headers, remaining).cloned().unwrap_or_default()
                    }
                    _ => self.field(
                        run.activations
                            .iter()
                            .find(|a| a.node_id == t.node_id && a.scope.is_empty())
                            .and_then(|a| a.output.as_ref()),
                        &rest,
                    ),
                }
            }
            _ => {
                let Some(node) = run.graph.nodes.iter().find(|n| n.key == head) else {
                    return Value::Null;
                };
                let Some(source) = latest(run, &node.id, &activation.scope, |a| a.status == "done")
                else {
                    return Value::Null;
                };
                match rest.first() {
                    Some(&"chat") => json!(source.conversation_id),
                    Some(&"run") => json!(source.child_run_id),
                    _ => self.field(source.output.as_ref(), &rest),
                }
            }
        }
    }
}
