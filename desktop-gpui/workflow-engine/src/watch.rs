//! Files, lists and API responses observed by a workflow's Watch trigger.
//! The version text is part of the v1 deterministic run id, including its key ordering.
use crate::templates::ecma::trim;
use crate::tree::{self, Style, discard};
use crate::{derived_id, summary::text, value_at};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, PartialEq, Serialize)]
pub struct WatchItem {
    pub id: String,
    pub version: String,
    pub item: Value,
}

impl Clone for WatchItem {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            version: self.version.clone(),
            item: tree::copy(&self.item),
        }
    }
}
impl WatchItem {
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn into_versions(mut self) -> (String, String) {
        (
            std::mem::take(&mut self.id),
            std::mem::take(&mut self.version),
        )
    }
}
impl Drop for WatchItem {
    fn drop(&mut self) {
        discard(self.item.take());
    }
}
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct WatchBatch {
    pub items: Vec<WatchItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

pub(crate) fn number(n: &serde_json::Number) -> String {
    let Some(x) = n.as_f64() else {
        return n.to_string();
    };
    if x == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&x.abs()) {
        return x.to_string();
    }
    let s = format!("{x:e}");
    if x.abs() >= 1e21 {
        s.replace('e', "e+")
    } else {
        s
    }
}

fn index(key: &str) -> u32 {
    if key.starts_with('0') && key.len() > 1 || !key.as_bytes().iter().all(u8::is_ascii_digit) {
        return u32::MAX;
    }
    key.parse().unwrap_or(u32::MAX)
}

pub(crate) fn order(a: &str, b: &str) -> std::cmp::Ordering {
    // JS enumerates array indices first; other keys are UTF-16 sorted.
    index(a)
        .cmp(&index(b))
        .then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

pub fn stable_text(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| tree::format(value, Style::Watch), str::to_owned)
}

pub fn watch_signature(watch: &Value) -> String {
    stable_text(&json!([
        text(&watch["location"]["environmentId"]),
        text(&watch["location"]["path"]),
        text(&watch["shell"]),
        text(&watch["script"]),
        text(&watch["id"]),
        text(&watch["version"])
    ]))
}

fn path(value: &str) -> Vec<&str> {
    if trim(value).is_empty() {
        vec![]
    } else {
        trim(value).split('.').collect()
    }
}
fn item_id(item: &Value, path: &[&str]) -> Option<String> {
    match value_at(item, path)? {
        Value::String(s) if !trim(s).is_empty() => Some(trim(s).to_owned()),
        Value::Number(n) => Some(number(n)),
        _ => None,
    }
}
fn entries(input: &str, id: &[&str]) -> Option<Vec<Value>> {
    match tree::read(input) {
        Ok(Value::Array(items)) => Some(items),
        Ok(object @ Value::Object(_)) if item_id(&object, id).is_some() => Some(vec![object]),
        Ok(Value::Object(m)) => {
            let mut found = None;
            let mut duplicate = false;
            for v in m.into_values() {
                if found.is_none() && v.is_array() {
                    found = Some(v);
                } else {
                    duplicate |= v.is_array();
                    discard(v);
                }
            }
            match found? {
                Value::Array(items) if !duplicate => Some(items),
                other => {
                    discard(other);
                    None
                }
            }
        }
        Ok(_) => None,
        Err(_) => {
            let mut items = Vec::new();
            for line in input.lines().filter(|s| !trim(s).is_empty()) {
                match tree::read(line) {
                    Ok(v) => items.push(v),
                    Err(_) => {
                        discard(Value::Array(items));
                        return None;
                    }
                }
            }
            Some(items)
        }
    }
}

pub fn watch_items(stdout: &str, id_path: &str, version_path: &str) -> WatchBatch {
    let input = trim(stdout);
    if input.is_empty() {
        return WatchBatch::default();
    }
    let id = path(id_path);
    let version = path(version_path);
    let Some(list) = entries(input, &id) else {
        return WatchBatch {
            items: vec![],
            problem: Some("Its output is not a JSON list.".into()),
        };
    };
    let mut ids = HashSet::new();
    let mut missing = 0;
    let mut items = vec![];
    for item in list {
        let Some(key) = item_id(&item, &id) else {
            missing += 1;
            discard(item);
            continue;
        };
        if !ids.insert(key.clone()) {
            discard(item);
            continue;
        }
        let version = value_at(&item, &version)
            .filter(|v| !v.is_null())
            .map(stable_text)
            .unwrap_or_default();
        items.push(WatchItem {
            id: key,
            version,
            item,
        });
    }
    let problem = (missing > 0).then(|| {
        let label = if missing == 1 {
            "item has"
        } else {
            "items have"
        };
        let name = if id_path.is_empty() { "id" } else { id_path };
        format!("{missing} {label} no {name}.")
    });
    WatchBatch { items, problem }
}

/// The previous version is empty for newly discovered items.
pub fn watch_changes<'a>(
    seen: Option<&'a BTreeMap<String, String>>,
    items: &'a [WatchItem],
    initial: bool,
) -> impl Iterator<Item = (&'a WatchItem, &'a str)> {
    items.iter().filter_map(move |item| {
        if seen.is_none() && !initial {
            return None;
        }
        let before = seen.and_then(|map| map.get(&item.id));
        (before != Some(&item.version)).then_some((item, before.map_or("", String::as_str)))
    })
}

pub fn event_run_id(definition_id: &str, node_id: &str, key: &str) -> String {
    derived_id(&format!(
        "agent-studio-workflow-event:{definition_id}:{node_id}:{key}"
    ))
}

pub fn track_of(definition_id: &str, node_id: &str, item: &str) -> String {
    format!("{definition_id}:{node_id}:{item}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlapVerdict {
    Start,
    Queue,
    Skip,
}

pub fn overlap_verdict(overlap: &str, going: bool, waiting: bool) -> OverlapVerdict {
    match overlap {
        "parallel" => OverlapVerdict::Start,
        "queue" if going || waiting => OverlapVerdict::Queue,
        _ if going => OverlapVerdict::Skip,
        _ => OverlapVerdict::Start,
    }
}
