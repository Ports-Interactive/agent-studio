//! What a chat of each project begins with, by the records Claude Code and Codex keep of their
//! sessions: the tokens of the first request, and how much of these its skills, instructions and lists
//! of memories were. What is left is the agent itself: its own prompt, its tools and what this app adds.
//!
//! Only the beginning of a record is read, up to the first answer, some 400 KB of files of up to a
//! gigabyte, and each only once.
use super::{
    kinds::{slashed, Agent},
    ledger::Began,
    tokens::tokens,
};
use crate::workflows::js::parse_date;
use serde_json::Value;
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
};

/// How far into a record its first answer is looked for: past what a chat may be asked in one message.
const FAR: usize = 64 << 20;

/// The tokens a request took of a model's context, as Claude counts them.
fn asked(usage: &Value) -> u64 {
    let fields = [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ];
    fields.iter().filter_map(|name| usage[name].as_u64()).sum()
}

/// What the session of the record at `path` began with. None for one that never got an answer.
pub fn read(path: &Path, agent: Agent) -> Option<Began> {
    let mut lines = BufReader::with_capacity(1 << 16, File::open(path).ok()?);
    let (mut began, mut far) = (Began::default(), 0);
    let mut line = Vec::new();
    while far < FAR {
        line.clear();
        let read = lines.read_until(b'\n', &mut line).ok()?;
        if read == 0 {
            break;
        }
        far += read;
        let Ok(record) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        let done = match agent {
            Agent::Claude => claude(&record, &mut began),
            Agent::Codex => codex(&record, &mut began),
        };
        if done {
            return Some(began);
        }
    }
    None
}

/// Takes a line of a Claude record. Answers whether that was its first answer.
fn claude(record: &Value, began: &mut Began) -> bool {
    let own = &record["attachment"];
    match own["type"].as_str() {
        Some("instructions") => {
            for file in own["files"].as_array().into_iter().flatten() {
                let count = tokens(file["content"].as_str().unwrap_or_default(), Agent::Claude);
                match file["type"] == "AutoMem" {
                    true => began.lists += count,
                    false => began.instructions += count,
                }
            }
        }
        Some("skill_listing") => {
            began.skills += tokens(own["content"].as_str().unwrap_or_default(), Agent::Claude);
        }
        _ => {}
    }
    if record["type"] == "user" {
        let content = &record["message"]["content"];
        let parts = content.as_array().into_iter().flatten();
        let texts = parts.filter_map(|part| part["text"].as_str());
        let texts = texts.chain(content.as_str());
        began.asked += texts.map(|text| tokens(text, Agent::Claude)).sum::<u64>();
    }
    if let Some(folder) = record["cwd"].as_str().filter(|_| began.folder.is_empty()) {
        began.folder = slashed(folder);
    }
    let message = &record["message"];
    let total = asked(&message["usage"]);
    if record["type"] != "assistant" || total == 0 {
        return false;
    }
    began.total = total;
    began.model = message["model"].as_str().unwrap_or_default().to_owned();
    began.at = record["timestamp"]
        .as_str()
        .and_then(parse_date)
        .unwrap_or(0)
        / 1000;
    true
}

/// Takes a line of a Codex record, which holds what its model is told as messages: instructions name
/// their file, and skills and memories stand in blocks of their own.
fn codex(record: &Value, began: &mut Began) -> bool {
    let own = &record["payload"];
    match (record["type"].as_str(), own["type"].as_str()) {
        (Some("response_item"), Some("message")) if own["role"] != "assistant" => {
            for part in own["content"].as_array().into_iter().flatten() {
                let text = part["text"].as_str().unwrap_or_default();
                let count = tokens(text, Agent::Codex);
                let begins = text.trim_start();
                let is = |names: &[&str]| names.iter().any(|name| begins.starts_with(name));
                if is(&[
                    "# AGENTS.md",
                    "<user_instructions>",
                    "Automatically loaded project instructions",
                ]) {
                    began.instructions += count;
                } else if is(&["<skills_instructions>", "## Skills"]) {
                    began.skills += count;
                } else if is(&["## Memory"]) {
                    began.lists += count;
                }
            }
            false
        }
        (Some("event_msg"), Some("user_message")) => {
            began.asked += tokens(own["message"].as_str().unwrap_or_default(), Agent::Codex);
            false
        }
        // Its first line says where it works.
        (Some("session_meta"), _) => {
            began.folder = own["cwd"].as_str().map(slashed).unwrap_or_default();
            false
        }
        (Some("turn_context"), _) => {
            began.model = own["model"].as_str().unwrap_or_default().to_owned();
            false
        }
        (Some("event_msg"), Some("token_count")) => {
            let total = own["info"]["last_token_usage"]["input_tokens"].as_u64();
            began.total = total.unwrap_or(0);
            began.at = record["timestamp"]
                .as_str()
                .and_then(parse_date)
                .unwrap_or(0)
                / 1000;
            began.total > 0
        }
        _ => false,
    }
}

/// Of the newest sessions of a project the one in the middle: what was asked first differs.
pub fn middle(mut began: Vec<Began>) -> Option<Began> {
    began.sort_by_key(|own| own.total);
    let at = began.len().checked_sub(1)? / 2;
    began.into_iter().nth(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(lines: &[Value]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(file.path(), text.join("\n")).unwrap();
        file
    }

    #[test]
    fn a_session_of_claude_tells_what_it_began_with() {
        let file = record(&[
            json!({"type": "user", "cwd": "C:\\work\\app", "message": {"role": "user", "content": "Hi"}, "timestamp": "2026-12-01T10:00:00.000Z"}),
            json!({"attachment": {"type": "skill_listing", "content": "- draw: draws", "names": ["draw"]}}),
            json!({"attachment": {"type": "instructions", "files": [
                {"path": "C:/app/CLAUDE.md", "type": "Project", "content": "One two three"},
                {"path": "C:/m/MEMORY.md", "type": "AutoMem", "content": "One"},
            ]}}),
            json!({"type": "assistant", "timestamp": "2026-12-01T10:00:09.000Z", "message": {"model": "claude-opus-5-6", "usage": {"input_tokens": 10, "cache_creation_input_tokens": 50_000, "cache_read_input_tokens": 9_990}}}),
            json!({"type": "assistant", "message": {"model": "claude-opus-5-6", "usage": {"input_tokens": 999_999}}}),
        ]);
        let own = read(file.path(), Agent::Claude).unwrap();
        assert_eq!(
            (own.total, own.model.as_str(), own.at),
            (60_000, "claude-opus-5-6", 1_796_119_209)
        );
        assert_eq!(
            (own.instructions, own.lists, own.folder.as_str()),
            (3, 1, "C:/work/app")
        );
        assert!(own.skills > 2);
        // One that was closed before anything came of it tells nothing.
        let none = record(&[json!({"type": "user", "message": {"content": "Hi"}})]);
        assert_eq!(read(none.path(), Agent::Claude), None);
        assert_eq!(read(Path::new("nowhere.jsonl"), Agent::Claude), None);
    }

    #[test]
    fn a_thread_of_codex_tells_the_same() {
        let text = |text: &str| json!({"type": "response_item", "payload": {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": text}]}});
        let file = record(&[
            json!({"type": "session_meta", "payload": {"cwd": "C:\\work\\app"}}),
            text("# AGENTS.md instructions for C:\\work\\app"),
            text("## Memory\nYou have a memory folder"),
            text("<skills_instructions>\nSkills"),
            json!({"type": "turn_context", "payload": {"model": "gpt-6.3-astra"}}),
            json!({"type": "event_msg", "timestamp": "2026-12-01T10:00:09.000Z", "payload": {"type": "token_count", "info": null}}),
            json!({"type": "event_msg", "timestamp": "2026-12-01T10:00:09.000Z", "payload": {"type": "token_count", "info": {"last_token_usage": {"input_tokens": 33_544}}}}),
        ]);
        let own = read(file.path(), Agent::Codex).unwrap();
        assert_eq!((own.total, own.model.as_str()), (33_544, "gpt-6.3-astra"));
        assert!(own.instructions > 0 && own.lists > 0 && own.skills > 0);
        assert_eq!(own.folder, "C:/work/app");
    }

    #[test]
    fn the_one_in_the_middle_stands_for_a_project() {
        let of = |total| Began {
            total,
            ..Began::default()
        };
        assert_eq!(middle(vec![of(9), of(1), of(5)]), Some(of(5)));
        assert_eq!(middle(vec![of(9), of(1)]), Some(of(1)));
        assert_eq!(middle(vec![]), None);
    }
}
