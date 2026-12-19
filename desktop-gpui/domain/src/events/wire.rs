//! Validate the input to the reducer before any chat, overlay or job gets
//! a reference to it. The ordinary workspace decoder deliberately remains
//! lossless for fields written by a future client.
use super::Event;
use crate::Outcome;
use serde_json::Value;
use std::collections::HashSet;

#[rustfmt::skip]
mod shapes;
use shapes::*;

enum Presence {
    Required,
    Optional,
    DefaultFalse,
    DefaultList,
}

type Fields = &'static [(&'static str, Presence, Rule)];
enum Rule {
    Record(Fields),
    Strict(Fields),
    Values(&'static Rule),
    Either(&'static [Rule]),
    List(&'static Rule),
    NonemptyList(&'static Rule),
    Choices(&'static [&'static str]),
    Text,
    NonemptyText,
    Uuid,
    LowerUuid,
    Currency,
    Identifier,
    PublishedUrl,
    MediaType,
    ImageHash,
    Null,
    Bool,
    Integer(i64, i64),
    Number(f64),
}

impl Rule {
    // A schema bounds traversal depth. It never follows untyped nested
    // content. Normalize the incoming record in place, including defaults.
    fn accepts(&self, value: &mut Value) -> bool {
        use Rule::*;
        match self {
            Record(fields) | Strict(fields) => {
                let Some(map) = value.as_object_mut() else {
                    return false;
                };
                let mut count = 0;
                for (key, presence, rule) in *fields {
                    if let Some(item) = map.get_mut(*key) {
                        if !rule.accepts(item) {
                            return false;
                        }
                    } else {
                        let default = match presence {
                            Presence::Optional => continue,
                            Presence::Required => return false,
                            Presence::DefaultFalse => Value::Bool(false),
                            Presence::DefaultList => Value::Array(vec![]),
                        };
                        map.insert((*key).into(), default);
                    }
                    count += 1;
                }
                if count != map.len() {
                    if matches!(self, Strict(_)) {
                        return false;
                    }
                    // Never copy unrecognized CLI fields, for example raw tool
                    // output, into history, the relay checkpoint or an export.
                    map.retain(|key, _| fields.iter().any(|(name, _, _)| name == key));
                }
                true
            }
            Values(rule) => value
                .as_object_mut()
                .is_some_and(|map| map.values_mut().all(|item| rule.accepts(item))),
            Either(rules) => rules.iter().any(|rule| rule.accepts(value)),
            List(rule) | NonemptyList(rule) => value.as_array_mut().is_some_and(|a| {
                (!a.is_empty() || matches!(self, List(_)))
                    && a.iter_mut().all(|item| rule.accepts(item))
            }),
            Choices(options) => value.as_str().is_some_and(|s| options.contains(&s)),
            Text => value.is_string(),
            NonemptyText => value.as_str().is_some_and(|s| !s.is_empty()),
            Uuid => value.as_str().is_some_and(uuid),
            LowerUuid => value.as_str().is_some_and(lower_uuid),
            Currency => value
                .as_str()
                .is_some_and(|s| s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase())),
            Identifier => value.as_str().is_some_and(identifier),
            PublishedUrl => value.as_str().is_some_and(published_url),
            MediaType => value.as_str().is_some_and(media_type),
            ImageHash => value
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(lower_hex)),
            Bool => value.is_boolean(),
            Null => value.is_null(),
            Number(max) => value.as_f64().is_some_and(|n| n >= 0. && n <= *max),
            Integer(min, max) => {
                if let Some(n) = value.as_i64() {
                    return (*min..=*max).contains(&n);
                }
                // In the 1.x wire format 1.0 and 1e0 are integers too.
                let Some(n) = value.as_f64() else {
                    return false;
                };
                if n.fract() != 0. || n < *min as f64 || n > *max as f64 {
                    return false;
                }
                *value = Value::from(n as i64);
                true
            }
        }
    }
}

fn lower_hex(b: u8) -> bool {
    b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
}

fn hyphenated(s: &str, digit: fn(u8) -> bool) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                digit(b)
            }
        })
}

fn lower_uuid(s: &str) -> bool {
    hyphenated(s, lower_hex)
}

fn uuid(s: &str) -> bool {
    matches!(
        s,
        "00000000-0000-0000-0000-000000000000" | "ffffffff-ffff-ffff-ffff-ffffffffffff"
    ) || (hyphenated(s, |b| b.is_ascii_hexdigit())
        && matches!(s.as_bytes()[14], b'1'..=b'8')
        && matches!(s.as_bytes()[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B'))
}

fn media_type(s: &str) -> bool {
    s.split_once('/').is_some_and(|(group, sub)| {
        !group.is_empty()
            && group.bytes().all(|b| b.is_ascii_alphabetic())
            && sub
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && sub
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
    })
}

fn published_url(s: &str) -> bool {
    s.strip_prefix("https://claude.ai/code/artifact/")
        .is_some_and(lower_uuid)
        || s.strip_prefix("https://claude.ai/artifact/")
            .is_some_and(|id| {
                id.len() == 22
                    && id.bytes().all(|b| {
                        b.is_ascii_alphanumeric() && !matches!(b, b'0' | b'I' | b'O' | b'l')
                    })
            })
}

// Refinements from the 1.x schemas that cannot be expressed as simple
// field shapes. Call only after structurally validating the event.
fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn unique_ids(entries: &[Value]) -> bool {
    let mut seen = HashSet::new();
    entries.iter().all(|v| seen.insert(string(&v["id"])))
}

fn no_controls(s: &str) -> bool {
    !s.bytes().any(|b| b.is_ascii_control())
}

fn whitespace(c: char) -> bool {
    // ECMAScript TrimString also recognizes the byte order mark.
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

fn line(value: &Value) -> bool {
    let s = string(value);
    !s.trim_matches(whitespace).is_empty() && no_controls(s)
}

fn content(value: &Value) -> bool {
    let s = string(value);
    !s.trim_matches(whitespace).is_empty() && !s.contains('\0')
}

fn hunk(h: &Value) -> bool {
    let (mut old, mut new) = (0_u64, 0_u64);
    let mut can_end = false;
    for v in list(&h["lines"]) {
        let s = string(v);
        match s.as_bytes().first() {
            Some(b' ') => {
                old += 1;
                new += 1;
            }
            Some(b'-') => old += 1,
            Some(b'+') => new += 1,
            _ if can_end && s == "\\ No newline at end of file" => {
                can_end = false;
                continue;
            }
            _ => return false,
        }
        can_end = true;
    }
    h["oldLines"] == old && h["newLines"] == new
}

fn edits(changes: &Value) -> bool {
    let items = list(&changes["edits"]);
    unique_ids(items)
        && items.iter().all(|e| {
            list(&e["files"]).iter().all(|file| {
                no_controls(string(&file["path"]))
                    && no_controls(string(&file["previousPath"]))
                    && list(&file["hunks"]).iter().all(hunk)
            })
        })
}

fn question(request: &Value) -> bool {
    let questions = list(&request["questions"]);
    if !unique_ids(questions)
        || !questions.iter().all(|q| {
            content(&q["id"])
                && content(&q["question"])
                && list(&q["options"]).iter().all(|o| content(&o["label"]))
        })
    {
        return false;
    }
    if let Some(plan) = request.get("planApproval")
        && plan["action"] == "exit"
        && string(&plan["text"]).trim_matches(whitespace).is_empty()
    {
        return false;
    }
    let Some(response) = request.get("response") else {
        return request["status"] != "answered";
    };
    let answers = list(&response["answers"]);
    request["status"] == "answered"
        && response["requestId"] == request["id"]
        && unique_ids(answers)
        && answers
            .iter()
            .all(|a| content(&a["id"]) && list(&a["values"]).iter().all(content))
}

fn sent_files(group: &Value) -> bool {
    if group.get("caption").is_some_and(|v| !line(v)) {
        return false;
    }
    let mut held = HashSet::new();
    for file in list(&group["files"]) {
        if file.get("label").is_some_and(|v| !line(v)) {
            return false;
        }
        // A later format may have its own numbering scheme.
        let Some(kind) = super::file_kind(string(&file["mediaType"])) else {
            continue;
        };
        if !held.insert((kind.index_space(), file["index"].as_u64())) {
            return false;
        }
    }
    true
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

const MAX_EXACT: u64 = (1 << 53) - 1;

impl Event {
    /// A saved display record must meet the same 1.x rules as a live event.
    /// Borrow only these fields. In particular, do not clone a potentially
    /// large source or strip unrecognized fields from stored conversations.
    pub fn display_revision(field: &str, item: &Value) -> Option<u64> {
        let id = item["id"].as_str()?;
        let revision = item["revision"].as_f64()?;
        if !(1.0..=MAX_EXACT as f64).contains(&revision)
            || revision.fract() != 0.
            || !line(&item["title"])
        {
            return None;
        }
        let ok = match field {
            "artifacts" | "visualizations" => {
                identifier(id)
                    && (field == "visualizations"
                        || matches!(item["language"].as_str(), Some("html" | "svg")))
                    && content(&item["source"])
            }
            "publishedArtifacts" => uuid(id) && item["url"].as_str().is_some_and(published_url),
            _ => false,
        };
        ok.then_some(revision as u64)
    }
    /// Shared admission path for CLI streams, observer replay and remote
    /// jobs. Reject malformed payloads before buffering a pending takeover.
    /// Error text must not include arbitrary values from the provider.
    pub fn from_wire(mut value: Value) -> Result<Self, String> {
        // Some 1.x producers explicitly write null for a missing field.
        // Ignore malformed optional display metadata in the same places as
        // applyRunEvent. A valid steer must still be shown exactly once.
        if let Some(fields) = value.as_object_mut() {
            match fields.get("kind").and_then(Value::as_str) {
                Some("steering") => {
                    if fields.get("at").is_some_and(|v| !v.is_string()) {
                        fields.remove("at");
                    }
                    if fields.get("images").is_some_and(|v| !v.is_array()) {
                        fields.remove("images");
                    }
                }
                Some("progress") if fields.get("interim").is_some_and(|v| !v.is_string()) => {
                    fields.remove("interim");
                }
                Some("activity" | "text") if fields.get("text").is_some_and(Value::is_null) => {
                    fields.remove("text");
                }
                _ => {}
            }
        }
        let mut event: Self = crate::decode(value).map_err(|_| "Invalid event format.")?;
        if event.normalize() {
            Ok(event)
        } else {
            Err("Invalid event data.".into())
        }
    }

    fn normalize(&mut self) -> bool {
        use Event::*;
        match self {
            Text { .. } | Activity { .. } | Error { .. } | SkillsChanged | Takeover => true,
            Usage { usage } => {
                let mut value = Value::Object(std::mem::take(usage));
                if !TOKEN_USAGE.accepts(&mut value) {
                    return false;
                }
                let Value::Object(kept) = value else {
                    return false;
                };
                *usage = kept;
                true
            }
            AccountUsage { account_usage } => ACCOUNT_USAGE.accepts(account_usage),
            Tool { tool } => TOOL_ACTIVITY.accepts(tool),
            Progress { revision, .. } => *revision <= MAX_EXACT,
            Reasoning {
                id, revision, text, ..
            } => !id.is_empty() && no_controls(id) && *revision <= MAX_EXACT && !text.is_empty(),
            Plan { plan } => PLAN.accepts(plan),
            ProposedPlan { proposed_plan } => PROPOSED_PLAN.accepts(proposed_plan),
            FileChanges { file_changes } => {
                FILE_CHANGES.accepts(file_changes) && edits(file_changes)
            }
            Visualization {
                visualization: item,
            } => VISUALIZATION.accepts(item) && line(&item["title"]) && content(&item["source"]),
            Artifact { artifact: item, .. } => {
                ARTIFACT_RECORD.accepts(item) && line(&item["title"]) && content(&item["source"])
            }
            PublishedArtifact {
                published_artifact: item,
                ..
            } => PUBLISHED_ARTIFACT.accepts(item) && line(&item["title"]),
            SentFiles { sent_files: group } => SENT_FILES.accepts(group) && sent_files(group),
            Screen { screen } => SCREEN_CARD.accepts(screen) && line(&screen["title"]),
            Question {
                question: request, ..
            } => QUESTION_REQUEST.accepts(request) && question(request),
            QuestionDraft { question_draft, .. } => question_draft
                .as_mut()
                .is_none_or(|v| QUESTION_DRAFT.accepts(v)),
            Elicitation { elicitation } => ELICITATION_RECEIPT.accepts(elicitation),
            Steering {
                steering, images, ..
            } => {
                if !STEERING_RECEIPT.accepts(steering)
                    || !content(&steering["text"])
                    || string(&steering["text"])
                        .trim_start_matches(whitespace)
                        .starts_with('/')
                {
                    return false;
                }
                // 1.x keeps the receipt but drops the entire image list
                // if even one entry is malformed.
                if !images.iter_mut().all(|image| STORED_IMAGE.accepts(image)) {
                    images.clear();
                }
                true
            }
            Compaction { compaction } => COMPACTION.accepts(compaction),
            Workflow { workflow } => WORKFLOW_PROGRESS.accepts(workflow),
            NativeWorkflow { native_workflows } => NATIVE_WORKFLOWS.accepts(native_workflows),
            BackgroundWait { wait } => wait.is_none_or(|n| n <= MAX_EXACT),
            UsageLimit { usage_limit } => USAGE_LIMIT.accepts(usage_limit),
            TimeSpent { time_spent } => TIME_SPENT.accepts(time_spent),
            Rerouted { rerouted } => REROUTED.accepts(rerouted),
            Goal { goal } => GOAL_SNAPSHOT.accepts(goal),
        }
    }
}

impl Outcome {
    pub(crate) fn normalize(&mut self) -> bool {
        match self {
            Self::Tool { tool } => TOOL_ACTIVITY.accepts(tool),
            Self::Workflow { native_workflows } => NATIVE_WORKFLOWS.accepts(native_workflows),
        }
    }
}
