//! What a command printed that Claude Code keeps in a file of its own and only names in its lines:
//! all of what was too long for its agent, of which the result has the first 30,000 characters
//! (`persistedOutputPath`), and what a command in the background printed, which the notice of its
//! end names (`output_file`). Whoever watched the command (`live_output`) saw all of it, and its
//! result has it too: each such line is told how much the file holds (`NOTE`) before anything reads
//! it, so that the call's record says so and this computer's store takes the file's text.
//!
//! Probed 2026-12-26 with Claude Code 2.1.358. A sub-agent's call says only in its text where the
//! whole lies.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};

/// The field of a line that says what the file it names holds.
const NOTE: &str = "studio_output";
/// What a text begins with whose whole lies in a file, and what stands before that file's path.
const PERSISTED: &str = "<persisted-output>";
const SAVED_TO: &str = "Full output saved to: ";
/// What Claude Code writes after all a command in the background printed, with its exit code.
const EXITED: &str = "\n[exited with code ";
/// More than any such note takes.
const LONGEST: usize = 64;
/// How long a WSL distribution may take to say where a file of its is.
const ANSWERS: Duration = Duration::from_secs(10);

/// A file with all a command printed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Whole {
    pub path: PathBuf,
    /// How much of it the command printed: Claude Code may have written after that.
    pub bytes: u64,
    pub lines: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
}

impl Whole {
    /// What was noted in `line`.
    pub fn of(line: &Value) -> Option<Self> {
        Self::deserialize(line.get(NOTE)?).ok()
    }

    /// Writes what the command printed to `target`.
    pub fn copy(&self, target: &Path) -> std::io::Result<u64> {
        let from = std::fs::File::open(&self.path)?;
        let mut to = std::fs::File::create(target)?;
        std::io::copy(&mut from.take(self.bytes), &mut to)
    }
}

/// `line` of Claude Code's output, told what the file it names holds, where it names one.
pub async fn noted(line: String, distribution: Option<&str>) -> String {
    let notice =
        || line.contains("\"task_notification\"") && !line.contains("\"output_file\":\"\"");
    if !line.contains("persistedOutputPath") && !line.contains(PERSISTED) && !notice() {
        return line;
    }
    let Ok(mut value) = serde_json::from_str::<Value>(&line) else {
        return line;
    };
    let Some((path, ended)) = named(&value) else {
        return line;
    };
    let Some(path) = here(path, distribution).await else {
        return line;
    };
    let measured = crate::panics::spawn_blocking(move || measure(path, ended)).await;
    let whole = measured.ok().and_then(Result::ok);
    let Some(whole) = whole.and_then(|whole| serde_json::to_value(whole).ok()) else {
        return line;
    };
    value[NOTE] = whole;
    value.to_string()
}

/// The file a line names, and whether it is of a command in the background, which ended.
fn named(line: &Value) -> Option<(&str, bool)> {
    match line["type"].as_str()? {
        "system" if line["subtype"] == "task_notification" => {
            Some((line["output_file"].as_str()?, true))
        }
        "user" => {
            if let Some(path) = line["tool_use_result"]["persistedOutputPath"].as_str() {
                return Some((path, false));
            }
            let [result] = line["message"]["content"].as_array()?.as_slice() else {
                return None;
            };
            let text = match &result["content"] {
                Value::String(text) => text,
                blocks => blocks[0]["text"].as_str()?,
            };
            let said = text.trim_start().strip_prefix(PERSISTED)?;
            let after = &said[said.find(SAVED_TO)? + SAVED_TO.len()..];
            Some((after.lines().next()?.trim_end(), false))
        }
        _ => None,
    }
}

/// The file at `path` as this computer reads it, where it is one Claude Code keeps results in: a
/// text says where, and text can be anybody's.
async fn here(path: &str, distribution: Option<&str>) -> Option<PathBuf> {
    let (folder, name) = path.rsplit_once(['/', '\\'])?;
    let (own, extension) = name.rsplit_once('.')?;
    let plain = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    let keeps = matches!(
        folder.rsplit(['/', '\\']).next(),
        Some("tool-results" | "tasks")
    );
    if !keeps || !plain(own) || !matches!(extension, "txt" | "output") {
        return None;
    }
    let Some(distribution) = distribution else {
        return Some(PathBuf::from(path)).filter(|path| path.is_absolute());
    };
    let folder = crate::folders::windows_path(distribution, folder);
    let folder = tokio::time::timeout(ANSWERS, folder).await.ok()?.ok()?;
    Some(folder.join(name))
}

/// How much the file at `path` holds, without what Claude Code wrote after what a command that
/// `ended` printed.
fn measure(path: PathBuf, ended: bool) -> std::io::Result<Whole> {
    let mut file = std::fs::File::open(&path)?;
    let known = file.metadata()?;
    if !known.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = known.len();
    let mut exit_code = None;
    if ended {
        file.seek(SeekFrom::Start(bytes.saturating_sub(LONGEST as u64)))?;
        let mut end = Vec::new();
        file.read_to_end(&mut end)?;
        if let Some((own, code)) = exited(&end) {
            (bytes, exit_code) = (bytes - own as u64, Some(code));
        }
        file.seek(SeekFrom::Start(0))?;
    }
    let mut read = std::io::BufReader::with_capacity(1 << 20, file.take(bytes));
    let (mut lines, mut last) = (0, b'\n');
    let mut some = [0; 1 << 16];
    loop {
        let count = read.read(&mut some)?;
        if count == 0 {
            break;
        }
        lines += some[..count].iter().filter(|byte| **byte == b'\n').count() as u64;
        last = some[count - 1];
    }
    Ok(Whole {
        path,
        bytes,
        lines: lines + u64::from(last != b'\n'),
        exit_code,
    })
}

/// How many bytes at the end of what a file holds are Claude Code's note of how its command ended, and the
/// code that tells.
pub fn exited(text: &[u8]) -> Option<(usize, i64)> {
    let end = String::from_utf8_lossy(&text[text.len().saturating_sub(LONGEST)..]);
    let at = end.rfind(EXITED)?;
    let code = end[at + EXITED.len()..].trim_end().strip_suffix(']')?;
    Some((end.len() - at, code.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(folder: &Path, name: &str, text: &str) -> PathBuf {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    async fn told(line: Value) -> Option<Whole> {
        let line = noted(line.to_string(), None).await;
        Whole::of(&serde_json::from_str(&line).unwrap())
    }

    #[tokio::test]
    async fn a_result_too_long_for_its_agent_is_told_of_whole() {
        let folder = tempfile::tempdir().unwrap();
        let path = file(folder.path(), "s1/tool-results/b1.txt", "one\ntwo\nthree");
        let result = |more: Value| {
            let mut line = json!({"type":"user","message":{"content":[{"type":"tool_result",
                "tool_use_id":"call","content":"one"}]}});
            line.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            line
        };
        let whole = Whole {
            path: path.clone(),
            bytes: 13,
            lines: 3,
            exit_code: None,
        };
        let structured = json!({"stdout":"one","persistedOutputPath":path});
        let told_of = told(result(json!({"tool_use_result":structured}))).await;
        assert_eq!(told_of, Some(whole.clone()));
        // A sub-agent's call has its text alone.
        let text = format!(
            "<persisted-output>\nOutput too large (1KB). Full output saved to: {}\n\nPreview:\none",
            path.display()
        );
        let said = json!({"message":{"content":[{"type":"tool_result","content":text}]}});
        assert_eq!(told(result(said)).await, Some(whole));
        // What names nothing stays the line it was.
        let plain = result(json!({})).to_string();
        assert_eq!(noted(plain.clone(), None).await, plain);
    }

    #[tokio::test]
    async fn a_command_in_the_background_is_told_of_as_it_ends() {
        let folder = tempfile::tempdir().unwrap();
        let notice = |path: &Path| {
            json!({"type":"system","subtype":"task_notification","task_id":"b1",
                "status":"completed","output_file":path})
        };
        let ended = "bg 1\nbg 2\n\n[exited with code 3]\n";
        let path = file(folder.path(), "tasks/b1.output", ended);
        let whole = told(notice(&path)).await.unwrap();
        assert_eq!(
            (whole.bytes, whole.lines, whole.exit_code),
            (10, 2, Some(3))
        );
        let kept = folder.path().join("stdout.txt");
        assert_eq!(whole.copy(&kept).unwrap(), 10);
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "bg 1\nbg 2\n");
        // One that printed nothing, and one whose end says nothing.
        let quiet = file(folder.path(), "tasks/b2.output", "\n[exited with code 0]\n");
        let quiet = told(notice(&quiet)).await.unwrap();
        assert_eq!((quiet.bytes, quiet.lines, quiet.exit_code), (0, 0, Some(0)));
        let cut = file(folder.path(), "tasks/b3.output", "half a li");
        let cut = told(notice(&cut)).await.unwrap();
        assert_eq!((cut.bytes, cut.lines, cut.exit_code), (9, 1, None));
    }

    #[tokio::test]
    async fn only_files_claude_code_keeps_results_in_are_read() {
        let folder = tempfile::tempdir().unwrap();
        for name in [
            "secrets/b1.txt",
            "tool-results/b1.env",
            "tool-results/b 1.txt",
        ] {
            let path = file(folder.path(), name, "PRIVATE");
            let text = format!(
                "<persisted-output>\nFull output saved to: {}",
                path.display()
            );
            let line = json!({"type":"user","message":{"content":[{"type":"tool_result",
                "content":text}]}});
            assert_eq!(told(line).await, None, "{name}");
        }
        for path in ["tool-results/b1.txt", "", "nothing"] {
            let line = json!({"type":"system","subtype":"task_notification","output_file":path});
            assert_eq!(told(line).await, None, "{path}");
        }
    }
}
