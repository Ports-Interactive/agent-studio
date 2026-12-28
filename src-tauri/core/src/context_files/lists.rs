//! The skills Claude Code lists to its model at every start, as it says itself, with what each takes.
//! Some come with it and have no file.
use crate::providers::Executable;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// How long it may take to say so: it starts for it.
const WAITS: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    /// Whose it is, as Claude Code calls it: `userSettings`, `projectSettings`, `syncedSkills`,
    /// `plugin`, `built-in`.
    pub source: String,
    pub tokens: u64,
}

/// The skills of an answer to `get_context_usage`.
fn listed(answer: &Value) -> Vec<Listed> {
    let skills = answer["skills"]["skillFrontmatter"].as_array();
    let own = skills.into_iter().flatten().filter_map(|own| {
        Some(Listed {
            name: own["name"].as_str()?.to_owned(),
            source: own["source"].as_str().unwrap_or_default().to_owned(),
            tokens: own["tokens"].as_u64()?,
        })
    });
    own.collect()
}

/// Asks the Claude Code `exe`, which starts in `folder` for it, without a request to a model.
pub async fn ask(exe: &Executable, folder: &str) -> Result<Vec<Listed>, String> {
    let mut command = exe.command();
    match exe.wsl.is_some() {
        true => drop(command.args(["--agent-studio-cwd", folder])),
        false => drop(command.current_dir(Path::new(folder))),
    }
    let settings = json!({"cleanupPeriodDays": crate::retention::DAYS, "disableAllHooks": true});
    command
        .args([
            "--print",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--permission-mode",
            "dontAsk",
            "--settings",
            &settings.to_string(),
        ])
        .env_remove("CLAUDECODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|_| "Could not ask Claude Code for its skills")?;
    let mut input = child.stdin.take().ok_or("Missing query input")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("Missing query output")?).lines();
    let query = async {
        let asks = |id: &str, request: Value| {
            let request = json!({"type": "control_request", "request_id": id, "request": request});
            format!("{request}\n")
        };
        let first = asks("init", json!({"subtype": "initialize"}));
        let then = asks(
            "context",
            json!({"subtype": "get_context_usage", "detail": "summary"}),
        );
        input.write_all(first.as_bytes()).await.ok()?;
        while let Some(line) = lines.next_line().await.ok()? {
            let Ok(own) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let response = &own["response"];
            if own["type"] != "control_response" {
                continue;
            }
            if response["subtype"] == "error" {
                return None;
            }
            match response["request_id"].as_str() {
                Some("init") => input.write_all(then.as_bytes()).await.ok()?,
                Some("context") => return Some(listed(&response["response"])),
                _ => {}
            }
        }
        None
    };
    let answer = tokio::time::timeout(WAITS, query).await.ok().flatten();
    exe.finish(child, Some(input), Some(Box::new(lines.into_inner())));
    answer.ok_or("Claude Code did not say which skills it lists.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_says_what_each_skill_takes() {
        let answer = json!({"skills": {"totalSkills": 2, "tokens": 531, "skillFrontmatter": [
            {"name": "draw", "source": "userSettings", "path": "C:\\x", "tokens": 518},
            {"name": "init", "source": "built-in", "tokens": 13},
            {"name": "odd"},
        ]}});
        let own: Vec<_> = listed(&answer)
            .into_iter()
            .map(|own| (own.name, own.source, own.tokens))
            .collect();
        let of = |name: &str, source: &str, tokens| (name.to_owned(), source.to_owned(), tokens);
        assert_eq!(
            own,
            [of("draw", "userSettings", 518), of("init", "built-in", 13)]
        );
        assert!(listed(&json!({})).is_empty());
    }
}
