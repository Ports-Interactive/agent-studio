//! Files, lists and API responses observed by a workflow's Watch trigger.
//! The version text is part of the v1 deterministic run id, including its key ordering.
use crate::{derived_id, summary::text, value_at};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WatchItem {
    pub id: String,
    pub version: String,
    pub item: Value,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct WatchBatch {
    pub items: Vec<WatchItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

fn number(n: &serde_json::Number) -> String {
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

fn sorted(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            // JSON.stringify enumerates array indexes first and other keys in
            // insertion order, here the order of JavaScript's UTF-16 sort.
            let mut entries = map.iter().collect::<Vec<_>>();
            entries.sort_unstable_by(|a, b| {
                index(a.0)
                    .cmp(&index(b.0))
                    .then_with(|| a.0.encode_utf16().cmp(b.0.encode_utf16()))
            });
            out.push('{');
            for (i, (k, v)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).expect("JSON string"));
                out.push(':');
                sorted(v, out);
            }
            out.push('}');
        }
        Value::Array(array) => {
            out.push('[');
            for (i, v) in array.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                sorted(v, out);
            }
            out.push(']');
        }
        Value::Number(n) => out.push_str(&number(n)),
        _ => out.push_str(&value.to_string()),
    }
}

pub fn stable_text(value: &Value) -> String {
    if let Some(s) = value.as_str() {
        return s.to_owned();
    }
    let mut out = String::new();
    sorted(value, &mut out);
    out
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
    if value.trim().is_empty() {
        vec![]
    } else {
        value.trim().split('.').collect()
    }
}
fn item_id(item: &Value, path: &[&str]) -> Option<String> {
    match value_at(item, path)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        Value::Number(n) => Some(number(n)),
        _ => None,
    }
}
fn entries(input: &str, id: &[&str]) -> Option<Vec<Value>> {
    match serde_json::from_str(input) {
        Ok(Value::Array(items)) => Some(items),
        Ok(object @ Value::Object(_)) if item_id(&object, id).is_some() => Some(vec![object]),
        Ok(Value::Object(m)) => {
            let mut lists = m.into_iter().filter_map(|(_, v)| {
                if let Value::Array(items) = v {
                    Some(items)
                } else {
                    None
                }
            });
            let first = lists.next()?;
            lists.next().is_none().then_some(first)
        }
        Ok(_) => None,
        Err(_) => input
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()
            .ok(),
    }
}

pub fn watch_items(stdout: &str, id_path: &str, version_path: &str) -> WatchBatch {
    let input = stdout.trim();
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
            continue;
        };
        if !ids.insert(key.clone()) {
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
