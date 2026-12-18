//! Plain text substitutions and compare-and-swap edits to workspace templates.
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::LazyLock,
};
use studio_domain::{new_id, uuid};

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
pub(super) struct Template {
    pub id: String,
    pub name: String,
    pub body: String,
}
impl Template {
    pub(super) fn new(base: Option<&Self>, name: &str, body: &str) -> Result<Self, String> {
        let item = Self {
            id: base.map_or_else(new_id, |v| v.id.clone()),
            name: name.trim().into(),
            body: body.into(),
        };
        item.validate()?;
        Ok(item)
    }
    fn validate(&self) -> Result<(), String> {
        uuid(&self.id)?;
        if self.name.trim().is_empty() {
            return Err("Enter a template name.".into());
        }
        if self.body.trim().is_empty() {
            return Err("Enter template text.".into());
        }
        parse(&self.body)?;
        Ok(())
    }
}
pub(super) fn library(rows: &[Value]) -> Result<Vec<Template>, String> {
    let mut seen = HashSet::new();
    rows.iter()
        .map(|row| {
            let item: Template =
                serde_json::from_value(row.clone()).map_err(|_| "Invalid template.")?;
            if !seen.insert(item.id.clone()) {
                return Err("Template IDs must be unique.".into());
            }
            item.validate()?;
            Ok(item)
        })
        .collect()
}
pub(super) fn edit(
    rows: &[Value],
    was: Option<&Template>,
    next: Option<Template>,
) -> Result<Value, String> {
    let items = library(rows)?;
    let id = was
        .or(next.as_ref())
        .ok_or("Choose a template.")?
        .id
        .clone();
    let index = items.iter().position(|item| item.id == id);
    if index.map(|i| &items[i]) != was || next.as_ref().is_some_and(|n| n.id != id) {
        return Err(
            "This template changed on another device. Reopen it from the library before editing."
                .into(),
        );
    }
    // Preserve extension data written by newer clients and leave the
    // order and payload of every untouched template intact.
    let mut output = rows.to_vec();
    if let Some(item) = next {
        item.validate()?;
        if let Some(index) = index {
            output[index]["name"] = Value::String(item.name);
            output[index]["body"] = Value::String(item.body);
        } else {
            output.push(json!(item));
        }
    } else if let Some(index) = index {
        output.remove(index);
    }
    Ok(Value::Array(output))
}

#[derive(Debug, Default)]
pub(super) struct Pattern {
    pub names: Vec<String>,
    occurrences: Vec<(Range<usize>, usize)>,
}
impl Pattern {
    pub(super) fn render(&self, body: &str, mut value: impl FnMut(usize) -> String) -> String {
        let mut result = String::new();
        let mut at = 0;
        for (range, i) in &self.occurrences {
            result.push_str(&body[at..range.start]);
            result.push_str(&value(*i));
            at = range.end;
        }
        result.push_str(&body[at..]);
        result
    }
    pub(super) fn next_name(&self) -> String {
        let used = self
            .names
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        let mut index = 1;
        loop {
            let name = format!("input {index}");
            if !used.contains(name.as_str()) {
                return name;
            }
            index += 1;
        }
    }
}
pub(super) fn parse(body: &str) -> Result<Pattern, String> {
    static PLACEHOLDER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\{\{([^{}]*)\}\}").unwrap());
    static VALID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[\p{L}\p{N}][\p{L}\p{N} _-]*\z").unwrap());
    let mut pattern = Pattern::default();
    let mut names = HashMap::new();
    let mut residue = String::new();
    let mut at = 0;
    for hit in PLACEHOLDER.captures_iter(body) {
        let field = hit.get(1).unwrap().as_str().trim();
        if !VALID.is_match(field) {
            return Err(
                "Use field names of letters, numbers, spaces, underscores or hyphens.".into(),
            );
        }
        let i = *names.entry(field).or_insert_with(|| {
            let i = pattern.names.len();
            pattern.names.push(field.to_string());
            i
        });
        let range = hit.get(0).unwrap().range();
        residue.push_str(&body[at..range.start]);
        at = range.end;
        pattern.occurrences.push((range, i));
    }
    residue.push_str(&body[at..]);
    if residue.contains("{{") || residue.contains("}}") {
        return Err("Close each field with two braces, for example {{topic}}.".into());
    }
    Ok(pattern)
}
pub(super) fn append(draft: &str, text: &str) -> String {
    let gap = if draft.is_empty() || draft.ends_with("\n\n") {
        ""
    } else {
        "\n\n"
    };
    format!("{draft}{gap}{text}")
}
