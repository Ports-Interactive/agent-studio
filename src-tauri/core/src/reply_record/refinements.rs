//! What the window's schemas check of a reply's records beyond what JSON Schema can say: zod's
//! refinements (`.refine` in src/lib), as the parts of an event the app records must keep them.
//! The window parses a whole workspace at its start and opens none that holds a chat breaking one
//! (`restoreWorkspace` in src/lib/domain.ts), so the app leaves such a part out, as the window's
//! `safeParse` of each event left it out when the window recorded replies.
//!
//! `refinements.txt` lists every refinement of a message, each at its place, as
//! src/lib/reply-record-refinements.test.ts finds them in the window's schemas; that test fails when
//! they change, and a test here when one is neither followed (`FOLLOWED`) nor of a part the app never
//! records (`NEVER_RECORDED`).
use crate::relay_sync::json::{get, list, text};
use serde_json::Value;
use std::collections::HashSet;

/// Whether JavaScript's `trim` takes this character away: its white space and line ends.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `!!s.trim()`.
fn filled(s: &str) -> bool {
    !s.chars().all(js_space)
}

/// Whether `text` begins as a command does. A reply keeps no record of having been told such words as it ran
/// (`steeringInputSchema`), so they are no steering.
pub fn is_command(text: &str) -> bool {
    text.trim_start_matches(js_space).starts_with('/')
}

/// `/[\u0000-\u001f\u007f]/.test(s)`.
fn controls(s: &str) -> bool {
    s.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
}

/// `(s) => !!s.trim() && !s.includes("\0")`: a question's text, a visual's source.
pub fn written(s: &str) -> bool {
    filled(s) && !s.contains('\0')
}

/// `(s) => !!s.trim() && !/[\u0000-\u001f\u007f]/.test(s)`: a title, a caption, a label.
fn one_line(s: &str) -> bool {
    filled(s) && !controls(s)
}

/// A text field, where present, keeps `rule`.
fn field_keeps(part: &Value, key: &str, rule: fn(&str) -> bool) -> bool {
    match part.get(key) {
        None => true,
        Some(Value::String(s)) => rule(s),
        Some(_) => false,
    }
}

/// `(items) => new Set(items.map((i) => i.id)).size === items.length`.
fn unique(items: &[Value]) -> bool {
    let mut seen = HashSet::new();
    items
        .iter()
        .all(|item| seen.insert(item.get("id").map(Value::to_string)))
}

/// A diff hunk's lines count what its header says (`diffHunkSchema`).
fn hunk(hunk: &Value) -> bool {
    let lines = list(hunk, "lines");
    let (mut old, mut next) = (0u64, 0u64);
    for (index, line) in lines.iter().enumerate() {
        let line = line.as_str().unwrap_or("");
        if line == "\\ No newline at end of file" {
            let before = index
                .checked_sub(1)
                .and_then(|at| lines[at].as_str())
                .and_then(|line| line.chars().next());
            if !matches!(before, Some(' ' | '+' | '-')) {
                return false;
            }
        } else if line.starts_with(' ') {
            old += 1;
            next += 1;
        } else if line.starts_with('-') {
            old += 1;
        } else if line.starts_with('+') {
            next += 1;
        } else {
            return false;
        }
    }
    hunk.get("oldLines").and_then(Value::as_u64) == Some(old)
        && hunk.get("newLines").and_then(Value::as_u64) == Some(next)
}

/// A reply's file changes: each edit once, each path without control characters, each hunk whole.
fn file_changes(changes: &Value) -> bool {
    let edits = list(changes, "edits");
    unique(edits) && edits.iter().flat_map(|edit| list(edit, "files")).all(patch)
}

/// What became of one file: its paths without control characters, each hunk whole.
fn patch(file: &Value) -> bool {
    field_keeps(file, "path", |s| !controls(s))
        && field_keeps(file, "previousPath", |s| !controls(s))
        && list(file, "hunks").iter().all(hunk)
}

/// A question the reply asked (`questionRequestSchema`).
fn question(request: &Value) -> bool {
    let questions = list(request, "questions");
    let asked = unique(questions)
        && questions.iter().all(|question| {
            field_keeps(question, "id", written)
                && field_keeps(question, "question", written)
                && list(question, "options")
                    .iter()
                    .all(|option| field_keeps(option, "label", written))
        });
    let response = get(request, "response");
    let answered = response.is_none_or(|response| {
        let answers = list(response, "answers");
        unique(answers)
            && answers.iter().all(|answer| {
                field_keeps(answer, "id", written)
                    && list(answer, "values")
                        .iter()
                        .all(|value| value.as_str().is_some_and(written))
            })
    });
    let approval = get(request, "planApproval").is_none_or(|approval| {
        text(approval, "action") == Some("enter") || text(approval, "text").is_some_and(filled)
    });
    let status = if text(request, "status") == Some("answered") {
        response.is_some_and(|response| response.get("requestId") == request.get("id"))
    } else {
        response.is_none()
    };
    asked && answered && approval && status
}

/// Each kind a shown file is numbered within (`numbering` in src/lib/sent-files.ts): images,
/// models, other files, and a kind a later release added, which is not numbered here.
fn numbering(file: &Value) -> &'static str {
    const IMAGES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];
    const MODELS: [&str; 5] = [
        "model/gltf-binary",
        "model/gltf+json",
        "model/obj",
        "model/stl",
        "model/fbx",
    ];
    const OTHERS: [&str; 15] = [
        "text/csv",
        "text/tab-separated-values",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.ms-excel.sheet.macroEnabled.12",
        "text/markdown",
        "video/mp4",
        "video/webm",
        "video/quicktime",
        "audio/mpeg",
        "audio/mp4",
        "audio/aac",
        "audio/wav",
        "audio/flac",
        "audio/ogg",
        "audio/webm",
    ];
    let kind = text(file, "mediaType").unwrap_or("");
    if IMAGES.contains(&kind) {
        "image"
    } else if MODELS.contains(&kind) {
        "model"
    } else if OTHERS.contains(&kind) {
        "other"
    } else {
        "unknown"
    }
}

/// A group of files a reply showed (`sentFilesSchema`).
fn sent_files(group: &Value) -> bool {
    let files = list(group, "files");
    let mut places = HashSet::new();
    let numbered = files
        .iter()
        .filter(|file| numbering(file) != "unknown")
        .all(|file| places.insert((numbering(file), file.get("index").map(Value::to_string))));
    numbered
        && field_keeps(group, "caption", one_line)
        && files
            .iter()
            .all(|file| field_keeps(file, "label", one_line))
}

/// Whether a part of a reply's message, as the window's schemas parsed it, keeps their
/// refinements: `field` names the message's field, and `part` its value or, for a list field, the
/// item an event brings.
pub fn kept(field: &str, part: &Value) -> bool {
    match field {
        "blocks" => match text(part, "type") {
            Some("reasoning") => field_keeps(part, "id", |s| !controls(s)),
            _ => true,
        },
        "fileChanges" => file_changes(part),
        "memory" => list(part, "wrote")
            .iter()
            .all(|own| own.get("file").is_none_or(patch)),
        "questions" => question(part),
        "visualizations" | "artifacts" => {
            field_keeps(part, "source", written) && field_keeps(part, "title", one_line)
        }
        "publishedArtifacts" | "screens" => field_keeps(part, "title", one_line),
        "sentFiles" | "extraSentFiles" | "laterSentFiles" => sent_files(part),
        "steering" => field_keeps(part, "text", |s| written(s) && !is_command(s)),
        // A reply keeps references to its images alone (`storedImageSchema`), never their bytes.
        "images" => part.get("data").is_none(),
        _ => true,
    }
}

/// The refinements of a message this module follows, as `refinements.txt` lists them. The lists
/// of a reply each name an item once by the merges that make them, and the records of a reply
/// belong to its run by the checks `apply` makes.
#[cfg(test)]
pub const FOLLOWED: &[&str] = &[
    "message :: (message) => !message.accountUsage || message.role === \"assistant\" && message.accountUsage.runId === message.runId",
    "message :: (message) => !message.elicitations?.length || message.role === \"assistant\" && message.elicitations.every((e) => e.runId === message.runId)",
    "message :: (message) => !message.extraSentFiles?.length || message.role === \"assistant\" && message.extraSentFiles.every((group) => group.runId === message.runId)",
    "message :: (message) => !message.laterSentFiles?.length || message.role === \"assistant\" && message.laterSentFiles.every((group) => group.runId === message.runId)",
    "message :: (message) => !message.sentFiles?.length || message.role === \"assistant\" && message.sentFiles.every((group) => group.runId === message.runId)",
    "message :: (message) => !message.steering?.length || message.role === \"assistant\" && message.steering.every((s) => s.runId === message.runId)",
    "message.artifacts :: (items) => new Set(items.map((a) => a.id)).size === items.length",
    "message.artifacts[].source :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.artifacts[].title :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.blocks[]|0.id :: (id) => !/[\\u0000-\\u001f\\u007f]/.test(id)",
    "message.elicitations :: (items) => new Set(items.map((i) => i.id)).size === items.length",
    "message.extraSentFiles :: (groups) => new Set(groups.map((g) => g.id)).size === groups.length",
    "message.extraSentFiles[] :: (group) => filesField(group) !== \"laterSentFiles\"",
    "message.extraSentFiles[].caption :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.extraSentFiles[].files :: (files) => { const known = files.filter((file) => numbering(file) !== \"unknown\"); return new Set(known.map((file) => `${numbering(file)}:${file.index}`)).size === known.length; }",
    "message.extraSentFiles[].files[].label :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.fileChanges :: (s) => new Set(s.edits.map((e) => e.id)).size === s.edits.length",
    "message.fileChanges.edits[].files[].hunks[] :: (h) => { let old = 0, next = 0; for (const [i, line] of h.lines.entries()) { if (line === \"\\\\ No newline at end of file\") { if (!i || !/^[ +\\-]/.test(h.lines[i - 1])) return false; } else if (line.startsWith(\" \")) { old++; next++; } else if (line.startsWith(\"-\")) old++; else if (line.startsWith(\"+\")) next++; else return false; }; return old === h.oldLines && next === h.newLines; }",
    "message.fileChanges.edits[].files[].path :: (s) => !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.fileChanges.edits[].files[].previousPath :: (s) => !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.laterSentFiles :: (groups) => new Set(groups.map((g) => g.id)).size === groups.length",
    "message.laterSentFiles[].caption :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.laterSentFiles[].files :: (files) => { const known = files.filter((file) => numbering(file) !== \"unknown\"); return new Set(known.map((file) => `${numbering(file)}:${file.index}`)).size === known.length; }",
    "message.laterSentFiles[].files[].label :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.memory.wrote[].file.hunks[] :: (h) => { let old = 0, next = 0; for (const [i, line] of h.lines.entries()) { if (line === \"\\\\ No newline at end of file\") { if (!i || !/^[ +\\-]/.test(h.lines[i - 1])) return false; } else if (line.startsWith(\" \")) { old++; next++; } else if (line.startsWith(\"-\")) old++; else if (line.startsWith(\"+\")) next++; else return false; }; return old === h.oldLines && next === h.newLines; }",
    "message.memory.wrote[].file.path :: (s) => !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.memory.wrote[].file.previousPath :: (s) => !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.proposedPlans :: (items) => new Set(items.map((p) => p.id)).size === items.length",
    "message.publishedArtifacts :: (items) => new Set(items.map((item) => item.id)).size === items.length",
    "message.publishedArtifacts[].title :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.questions :: (items) => new Set(items.map((q) => q.id)).size === items.length",
    "message.questions[] :: (q) => q.status === \"answered\" ? q.response?.requestId === q.id : !q.response",
    "message.questions[].planApproval :: (p) => p.action === \"enter\" || !!p.text?.trim()",
    "message.questions[].questions :: (items) => new Set(items.map((q) => q.id)).size === items.length",
    "message.questions[].questions[].id :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.questions[].questions[].options[].label :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.questions[].questions[].question :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.questions[].response.answers :: (items) => new Set(items.map((q) => q.id)).size === items.length",
    "message.questions[].response.answers[].id :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.questions[].response.answers[].values[] :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.screens :: (cards) => new Set(cards.map((card) => card.id)).size === cards.length",
    "message.screens[].title :: (s) => !!s.trim() && !controls.test(s)",
    "message.sentFiles :: (groups) => new Set(groups.map((g) => g.id)).size === groups.length",
    "message.sentFiles[] :: (group) => filesField(group) === \"sentFiles\"",
    "message.sentFiles[].caption :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.sentFiles[].files :: (files) => { const known = files.filter((file) => numbering(file) !== \"unknown\"); return new Set(known.map((file) => `${numbering(file)}:${file.index}`)).size === known.length; }",
    "message.sentFiles[].files[].label :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
    "message.steering :: (items) => new Set(items.map((i) => i.id)).size === items.length",
    "message.steering[].text :: (v) => !!v.trim() && !v.includes(\"\\0\") && !v.trimStart().startsWith(\"/\")",
    "message.visualizations :: (items) => new Set(items.map((v) => v.id)).size === items.length",
    "message.visualizations[].source :: (s) => !!s.trim() && !s.includes(\"\\0\")",
    "message.visualizations[].title :: (s) => !!s.trim() && !/[\\u0000-\\u001f\\u007f]/.test(s)",
];

/// The places of a message's refinements the app never records: what a user's message, a reply's
/// settings and images kept inline hold, which come from the window as it wrote them.
#[cfg(test)]
pub const NEVER_RECORDED: &[&str] = &[
    "message.mentions",
    "message.skills",
    "message.settings",
    "message.images[]|1",
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_refinement_of_a_message_is_followed_or_never_recorded() {
        let listed = include_str!("refinements.txt").replace("\r\n", "\n");
        let unknown: Vec<&str> = listed
            .lines()
            .filter(|line| !line.is_empty())
            .filter(|line| {
                let place = line.split(" :: ").next().unwrap_or("");
                !FOLLOWED.contains(line)
                    && !NEVER_RECORDED.iter().any(|never| {
                        place == *never
                            || place.starts_with(&format!("{never}."))
                            || place.starts_with(&format!("{never}["))
                    })
            })
            .collect();
        assert!(
            unknown.is_empty(),
            "follow these refinements of the window's schemas in reply_record/refinements.rs: {unknown:#?}"
        );
        assert!(
            FOLLOWED
                .iter()
                .all(|line| listed.lines().any(|known| known == *line)),
            "FOLLOWED names a refinement the window's schemas no longer have"
        );
    }

    #[test]
    fn texts_keep_the_window_s_rules() {
        assert!(!written(" \u{FEFF} "), "JavaScript trims a byte order mark");
        assert!(written("\u{85}"), "and not a next line");
        assert!(!written("a\0b"));
        assert!(!one_line("Title\n"));
        assert!(one_line("Title"));
        assert!(!kept(
            "blocks",
            &json!({"type": "reasoning", "id": "a\u{0}b"})
        ));
        assert!(kept("blocks", &json!({"type": "reasoning", "id": "ab"})));
        assert!(!kept("steering", &json!({"text": "  /compact"})));
        assert!(kept("steering", &json!({"text": "Also this"})));
        assert!(!kept("images", &json!({"id": "x", "data": "AAAA"})));
    }

    #[test]
    fn a_hunk_counts_what_its_header_says() {
        let good = json!({"oldLines": 2, "newLines": 2, "lines": [" a", "-b", "+c", "\\ No newline at end of file"]});
        assert!(hunk(&good));
        let short = json!({"oldLines": 3, "newLines": 2, "lines": [" a", "-b", "+c"]});
        assert!(!hunk(&short));
        let stray =
            json!({"oldLines": 0, "newLines": 0, "lines": ["\\ No newline at end of file"]});
        assert!(!hunk(&stray));
        assert!(!file_changes(
            &json!({"edits": [{"id": "e", "files": [{"path": "a\nb"}]}]})
        ));
        assert!(!file_changes(
            &json!({"edits": [{"id": "e", "files": []}, {"id": "e", "files": []}]})
        ));
    }

    #[test]
    fn a_question_answered_names_its_request() {
        let id = "a0000000-0000-4000-8000-000000000000";
        let asked = |status: &str, response: Option<Value>| {
            let mut request = json!({"id": id, "status": status, "questions": [{"id": "q", "question": "Which?", "options": [{"label": "A"}]}]});
            if let Some(response) = response {
                request["response"] = response;
            }
            request
        };
        assert!(question(&asked("pending", None)));
        assert!(!question(&asked("answered", None)));
        assert!(question(&asked(
            "answered",
            Some(json!({"requestId": id, "answers": [{"id": "q", "values": ["A"]}]}))
        )));
        assert!(!question(&asked(
            "answered",
            Some(json!({"requestId": id, "answers": [{"id": "q", "values": [" "]}]}))
        )));
        assert!(!question(&asked(
            "pending",
            Some(json!({"requestId": id, "answers": []}))
        )));
    }
}
