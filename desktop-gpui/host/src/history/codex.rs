//! Build previews from the rollout headers. Running app-server with the
//! desktop user's CODEX_HOME would also give it the user's login and settings.
//! Only the selected rollout and its validated ancestry go to a temporary,
//! otherwise empty CODEX_HOME for thread/read and thread/turns/list.
use super::*;
use crate::imports::codex::{thread, Thread};
use std::{
    fs,
    io::{BufRead, BufReader},
    time::UNIX_EPOCH,
};

fn records(input: fs::File, mut visit: impl FnMut(Value) -> bool) -> Result<()> {
    for line in BufReader::new(input).split(b'\n') {
        let line = line.map_err(|_| UNAVAILABLE)?;
        let Ok(value) = serde_json::from_slice(&line) else {
            continue;
        };
        if !visit(value) {
            break;
        }
    }
    Ok(())
}

fn names(root: &Path) -> Result<HashMap<String, String>> {
    let mut names = HashMap::new();
    let index = root.join("session_index.jsonl");
    if let Ok(file) = open(&index) {
        records(file, |v| {
            if let (Some(id), Some(name)) = (v["id"].as_str(), v["thread_name"].as_str()) {
                names.insert(id.into(), name.into());
            }
            true
        })?;
    }
    Ok(names)
}

fn filename(name: &str) -> Option<&str> {
    let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    let prefix = stem.len().checked_sub(36)?;
    let id = stem.get(prefix..)?;
    (stem[..prefix].ends_with('-') && Uuid::parse_str(id).is_ok()).then_some(id)
}

fn prompt(payload: &Value) -> Option<&str> {
    match payload["type"].as_str()? {
        "user_message" => payload["message"].as_str(),
        "message" if payload["role"] == "user" => payload["content"]
            .as_array()?
            .iter()
            .filter_map(|v| v["text"].as_str())
            .find(|text| {
                !text.starts_with("# AGENTS.md instructions")
                    && !text.starts_with("<environment_context>")
                    && !text.starts_with("<permissions instructions>")
            }),
        _ => None,
    }
}

fn summary(
    file: &Entry,
    id: &str,
    name: Option<&String>,
    archived: bool,
) -> Result<Option<Thread>> {
    let mut row = None;
    records(file.open()?, |v| {
        let payload = &v["payload"];
        if row.is_none() {
            if v["type"] != "session_meta" || payload["id"] != id {
                return false;
            }
            let created = payload["timestamp"]
                .as_str()
                .or_else(|| v["timestamp"].as_str())
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|t| t.timestamp());
            let updated = file
                .modified
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|d| d.as_secs());
            row = Some(
                json!({"id":id, "name":name, "cwd":payload["cwd"], "source":payload["source"],
                "originator":payload["originator"], "createdAt":created, "updatedAt":updated, "model":payload["model"]}),
            );
            return true;
        }
        let current = row.as_mut().unwrap();
        if v["type"] == "turn_context" && payload["model"].is_string() {
            current["model"] = payload["model"].clone();
        }
        if let Some(text) = prompt(payload) {
            current["preview"] = json!(text);
            return false;
        }
        true
    })?;
    Ok(row.and_then(|value| thread(&value, archived)))
}

impl Browser {
    pub fn codex_threads(&self) -> Result<Vec<Thread>> {
        let root = &self.roots.codex;
        Roots::root(root)?;
        if !paths::available(root)? {
            return Ok(vec![]);
        }
        let names = names(root)?;
        let mut files = HashMap::new();
        let mut rows = HashMap::new();
        let mut duplicates = HashSet::new();
        for (sub, archived) in [("sessions", false), ("archived_sessions", true)] {
            let dir = root.join(sub);
            if !paths::available(&dir)? {
                continue;
            }
            let mut queue = vec![(dir, 0u8)];
            while let Some((dir, depth)) = queue.pop() {
                for entry in fs::read_dir(dir).map_err(|_| UNAVAILABLE)? {
                    let entry = entry.map_err(|_| UNAVAILABLE)?;
                    let path = entry.path();
                    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    // Codex stores rollouts directly or under YYYY/MM/DD.
                    if depth < 3
                        && name.len() == if depth == 0 { 4 } else { 2 }
                        && name.bytes().all(|b| b.is_ascii_digit())
                        && directory(&path)
                    {
                        queue.push((path, depth + 1));
                        continue;
                    }
                    let Some(id) = filename(name) else {
                        continue;
                    };
                    if duplicates.contains(id) {
                        continue;
                    }
                    let Ok(file) = Entry::read(&path) else {
                        continue;
                    };
                    let Some(row) = summary(&file, id, names.get(id), archived)? else {
                        continue;
                    };
                    let key = ("codex".to_string(), id.to_string());
                    if files.remove(&key).is_some() {
                        // Never guess which of two conflicting records owns
                        // a session or an ancestor named by the selection.
                        rows.remove(id);
                        duplicates.insert(id.to_string());
                        continue;
                    }
                    files.insert(key, file);
                    if !matches!(row.source.as_str(), "subAgent" | "subagent" | "sub_agent") {
                        rows.insert(id.to_string(), row);
                    }
                }
            }
        }
        self.files.lock().map_err(|_| UNAVAILABLE)?.extend(files);
        *self.codex_names.lock().map_err(|_| UNAVAILABLE)? = rows
            .values()
            .filter_map(|row| Some((row.id.clone(), row.name.clone()?)))
            .collect();
        Ok(rows.into_values().collect())
    }
}
