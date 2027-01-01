//! The merge as the window's TypeScript makes it and as this module does, on the same copies: each
//! case of a file holds the three copies a call of `mergeShared` (src/lib/sync.ts) was given, what
//! the computer-dependent questions it asked answered, and what it gave
//! (docs/decisions/one-core.md). `node scripts/sync-merge-cases.mjs <file.jsonl>` records the
//! merges the window's unit tests make, and `src/lib/sync-cases.test.ts` merges built from a copy
//! of real chats; then `RELAY_SYNC_CASES=<file.jsonl> cargo test -p agent-studio-core differential
//! -- --ignored`.
use super::{chats, json::same, settings};
use crate::sends::queue;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::BufRead;

/// The ids the inputs hold, so a conflict copy's new one can be told apart.
fn input_ids(input: &Value) -> HashSet<String> {
    let mut ids = HashSet::new();
    for side in ["base", "local", "remote"] {
        for list in ["conversations", "workflows", "inputTemplates"] {
            if let Some(items) = input[side][list].as_array() {
                ids.extend(
                    items
                        .iter()
                        .filter_map(|item| item["id"].as_str().map(str::to_owned)),
                );
            }
        }
    }
    ids
}

/// A merged workspace with each new id named by its place, as conflict copies take random ones.
fn normalized(mut merged: Value, known: &HashSet<String>) -> Value {
    let mut names: HashMap<String, String> = HashMap::new();
    for list in ["conversations", "workflows", "inputTemplates"] {
        if let Some(items) = merged.get_mut(list).and_then(Value::as_array_mut) {
            for item in items {
                if let Some(id) = item.get("id").and_then(Value::as_str).map(str::to_owned) {
                    if !known.contains(&id) {
                        let count = names.len();
                        let name = names.entry(id).or_insert_with(|| format!("<new {count}>"));
                        item["id"] = Value::String(name.clone());
                    }
                }
            }
        }
    }
    merged
}

/// The Rust merge of one recorded case: the workspace, or the error it fails with.
pub fn rust_merge(case: &Value) -> Result<Value, String> {
    let input = &case["input"];
    let dead: HashMap<(String, String), bool> = case["dead"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            Some((
                (entry[0].as_str()?.to_owned(), entry[1].as_str()?.to_owned()),
                entry[2].as_bool()?,
            ))
        })
        .collect();
    let received: HashMap<String, bool> = case["received"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| Some((entry[0].as_str()?.to_owned(), entry[1].as_bool()?)))
        .collect();
    let dead_run = |conversation: &Value, message: &Value| {
        let key = (
            conversation["id"].as_str().unwrap_or("").to_owned(),
            message["id"].as_str().unwrap_or("").to_owned(),
        );
        dead.get(&key).copied().unwrap_or(false)
    };
    let received_here = |id: &str| received.get(id).copied().unwrap_or(false);
    let options = chats::Options {
        dead_run: (!dead.is_empty())
            .then_some(&dead_run as &(dyn Fn(&Value, &Value) -> bool + Sync)),
        received: (!received.is_empty())
            .then_some(&received_here as &(dyn Fn(&str) -> bool + Sync)),
        own_run: None,
        newer_here: case["newerHere"] == true,
    };
    let list = |side: &str| -> Vec<&Value> {
        input[side]["conversations"]
            .as_array()
            .map(|chats| chats.iter().collect())
            .unwrap_or_default()
    };
    let merge = if options.newer_here {
        settings::merge_since
    } else {
        settings::merge
    };
    let mut meta: Map<String, Value> = merge(&input["base"], &input["local"], &input["remote"])?;
    let conversations = chats::merge(&list("base"), &list("local"), &list("remote"), &options);
    // As a poll does with what the page's merges do themselves.
    let brought = queue::brought(&input["base"], &meta);
    let sent = queue::sent_before(&brought, &conversations, |chat, message| {
        let mut asked = case["holds"].as_array().into_iter().flatten();
        asked.any(|asked| asked[0] == *chat && asked[1] == *message && asked[2] == true)
    });
    if let Some(rest) = queue::without(&meta, &sent) {
        meta = rest;
    }
    meta.insert("conversations".into(), Value::Array(conversations));
    Ok(Value::Object(meta))
}

/// Where two values first differ, for a failure to name.
fn first_difference(path: &str, a: &Value, b: &Value) -> Option<String> {
    if same(a, b) {
        return None;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys()) {
                let (p, q) = (x.get(key), y.get(key));
                match (p, q) {
                    (Some(p), Some(q)) => {
                        if let Some(found) = first_difference(&format!("{path}.{key}"), p, q) {
                            return Some(found);
                        }
                    }
                    _ => {
                        return Some(format!(
                            "{path}.{key}: rust {} / typescript {}",
                            p.map(|v| truncate(&v.to_string()))
                                .unwrap_or("absent".into()),
                            q.map(|v| truncate(&v.to_string()))
                                .unwrap_or("absent".into())
                        ))
                    }
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (p, q))| first_difference(&format!("{path}[{i}]"), p, q)),
        _ => Some(format!(
            "{path}: rust {} / typescript {}",
            truncate(&a.to_string()),
            truncate(&b.to_string())
        )),
    }
}
fn truncate(text: &str) -> String {
    if text.len() > 300 {
        let mut end = 300;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}… ({} bytes)", &text[..end], text.len())
    } else {
        text.to_owned()
    }
}

/// Compares every case of `path`, and returns how many there were and what differed.
pub fn compare_file(path: &str) -> (usize, Vec<String>) {
    let file = std::fs::File::open(path).expect("the recorded cases");
    let mut count = 0;
    let mut failures = Vec::new();
    for (line, text) in std::io::BufReader::new(file).lines().enumerate() {
        let text = text.expect("a line of cases");
        if text.trim().is_empty() {
            continue;
        }
        count += 1;
        let case: Value = serde_json::from_str(&text).expect("a recorded case");
        let known = input_ids(&case["input"]);
        let expected = case.get("error").and_then(Value::as_str);
        match (rust_merge(&case), expected) {
            (Err(rust), Some(ts)) if rust == ts => {}
            (Err(rust), Some(ts)) => {
                failures.push(format!("case {line}: errors differ: {rust} / {ts}"))
            }
            (Err(rust), None) => failures.push(format!("case {line}: rust failed: {rust}")),
            (Ok(_), Some(ts)) => failures.push(format!("case {line}: typescript failed: {ts}")),
            (Ok(merged), None) => {
                let (a, b) = (
                    normalized(merged, &known),
                    normalized(case["output"].clone(), &known),
                );
                if let Some(found) = first_difference("", &a, &b) {
                    failures.push(format!("case {line}: {found}"));
                }
            }
        }
    }
    (count, failures)
}

#[test]
#[ignore = "reads recorded cases from RELAY_SYNC_CASES"]
fn merges_as_the_window_does_on_recorded_cases() {
    let Ok(path) = std::env::var("RELAY_SYNC_CASES") else {
        return;
    };
    let (count, failures) = compare_file(&path);
    for failure in failures.iter().take(40) {
        eprintln!("{failure}");
    }
    assert!(
        failures.is_empty(),
        "{} of {count} cases differ",
        failures.len()
    );
    eprintln!("{count} cases merge alike");
}

/// Every chat of a copy of real files passes the schema check, as the window opened them all:
/// `RELAY_SYNC_REAL=<a copy of app data with chats/ and sync-chats/> cargo test -p agent-studio-core
/// real_chats -- --ignored`.
#[test]
#[ignore = "reads a copy of real chats from RELAY_SYNC_REAL"]
fn real_chats_pass_the_schema_check() {
    let Ok(root) = std::env::var("RELAY_SYNC_REAL") else {
        return;
    };
    let root = std::path::Path::new(&root);
    let started = std::time::Instant::now();
    let (mut count, mut bytes, mut failures) = (0, 0, Vec::new());
    for (list, folder) in [
        ("workspace.json", "chats"),
        ("sync-state.json", "sync-chats"),
    ] {
        let listed: Value =
            serde_json::from_slice(&std::fs::read(root.join(list)).unwrap()).unwrap();
        let rest = &listed["rest"];
        let settings = if folder == "chats" {
            rest.clone()
        } else {
            rest["base"].clone()
        };
        let mut shared = Map::new();
        for key in settings::FIELDS {
            if let Some(value) = settings.get(key) {
                shared.insert(key.into(), value.clone());
            }
        }
        if let Some(problem) = super::schema::settings_problem(&Value::Object(shared)) {
            failures.push(format!("{list}: {problem}"));
        }
        for chat in listed["chats"].as_array().unwrap() {
            let file = root.join(folder).join(chat["file"].as_str().unwrap());
            let text = std::fs::read(&file).unwrap();
            bytes += text.len();
            count += 1;
            match serde_json::from_slice::<Value>(&text) {
                Ok(value) => {
                    if let Some(problem) = super::schema::conversation_problem(&value) {
                        failures.push(format!("{}: {problem}", file.display()));
                    }
                }
                Err(error) => failures.push(format!("{}: unreadable: {error}", file.display())),
            }
        }
    }
    for failure in failures.iter().take(40) {
        eprintln!("{failure}");
    }
    eprintln!(
        "{count} chats, {} MB checked in {:?}",
        bytes / 1_000_000,
        started.elapsed()
    );
    assert!(failures.is_empty(), "{} chats fail", failures.len());
}
