//! The native channel and relay job carry the same events. An index belongs to
//! one live response, not to a selected conversation or a window.
use crate::{Block, Fields, Message, Properties, Revision};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

mod wire;

// A local show_artifact record is itself a request to open. Only the
// publishing tool has writes which should not bring a page forward.
fn open_record() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    SkillsChanged,
    Text {
        #[serde(default)]
        text: String,
    },
    Activity {
        #[serde(default)]
        text: String,
    },
    Usage {
        #[serde(flatten)]
        usage: Fields,
    },
    AccountUsage {
        account_usage: Value,
    },
    Error {
        text: String,
    },
    Tool {
        tool: Value,
    },
    Progress {
        id: String,
        revision: u64,
        text: String,
        interim: Option<String>,
    },
    Reasoning {
        id: String,
        revision: u64,
        text: String,
        truncated: bool,
    },
    Plan {
        plan: Value,
    },
    ProposedPlan {
        proposed_plan: Value,
    },
    FileChanges {
        file_changes: Value,
    },
    Visualization {
        visualization: Value,
    },
    Artifact {
        artifact: Value,
        #[serde(default = "open_record")]
        open: bool,
        #[serde(default)]
        live: bool,
    },
    PublishedArtifact {
        published_artifact: Value,
        #[serde(default)]
        open: bool,
        #[serde(default)]
        live: bool,
    },
    SentFiles {
        sent_files: Value,
    },
    Screen {
        screen: Value,
    },
    Question {
        question: Value,
        draft: Option<String>,
    },
    QuestionDraft {
        draft: Option<String>,
        question_draft: Option<Value>,
    },
    Elicitation {
        elicitation: Value,
    },
    Steering {
        steering: Value,
        at: Option<String>,
        #[serde(default)]
        images: Vec<Value>,
    },
    Compaction {
        compaction: Value,
    },
    Workflow {
        workflow: Value,
    },
    NativeWorkflow {
        native_workflows: Value,
    },
    BackgroundWait {
        wait: Option<u64>,
    },
    Takeover,
    UsageLimit {
        usage_limit: Value,
    },
    TimeSpent {
        time_spent: Value,
    },
    Rerouted {
        rerouted: Value,
    },
    Goal {
        goal: Value,
    },
}

#[derive(Default, Debug, PartialEq)]
pub enum Update {
    #[default]
    Ignored,
    Changed,
    Clock,
    SkillsChanged,
    Takeover,
    ShowArtifact {
        published: bool,
        id: String,
        live: bool,
    },
    QuestionDraft {
        draft: Option<String>,
        details: Option<Value>,
    },
}
impl Update {
    pub fn persisted(&self) -> bool {
        matches!(
            self,
            Self::Changed | Self::ShowArtifact { .. } | Self::Clock
        )
    }
}
fn changed(result: bool) -> Update {
    if result {
        Update::Changed
    } else {
        Update::Ignored
    }
}

#[derive(Default, Debug)]
pub struct Activity {
    run: String,
    answer: Option<usize>,
    tools: HashMap<String, usize>,
    progress: HashMap<String, usize>,
    reasoning: HashMap<String, usize>,
    comments: HashSet<String>,
    work: u64,
}
const FILE_KEYS: [&str; 3] = ["sentFiles", "extraSentFiles", "laterSentFiles"];

// Sections have different compatibility histories. A host numbers image,
// model and all other known output indices independently within a call.
enum FileKind {
    Image,
    Model,
    Document,
    Audio,
}

impl FileKind {
    fn index_space(&self) -> u8 {
        match self {
            Self::Image => 0,
            Self::Model => 1,
            Self::Document | Self::Audio => 2,
        }
    }
}

fn file_kind(media: &str) -> Option<FileKind> {
    Some(match media {
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" => FileKind::Image,
        "model/gltf-binary" | "model/gltf+json" | "model/obj" | "model/stl" | "model/fbx" => {
            FileKind::Model
        }
        "text/csv"
        | "text/tab-separated-values"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        | "application/vnd.ms-excel.sheet.macroEnabled.12"
        | "text/markdown"
        | "video/mp4"
        | "video/webm"
        | "video/quicktime" => FileKind::Document,
        "audio/mpeg" | "audio/mp4" | "audio/aac" | "audio/wav" | "audio/flac" | "audio/ogg"
        | "audio/webm" => FileKind::Audio,
        _ => return None,
    })
}

pub fn file_group_key(files: &Value) -> &'static str {
    let mut kind = 0;
    for file in files.as_array().into_iter().flatten() {
        kind = kind.max(
            match file_kind(file["mediaType"].as_str().unwrap_or_default()) {
                Some(FileKind::Image | FileKind::Model) => 0,
                Some(FileKind::Document) => 1,
                Some(FileKind::Audio) | None => 2,
            },
        );
    }
    FILE_KEYS[kind]
}

fn revision(value: &Value) -> Option<u64> {
    value["revision"].as_u64()
}
fn current(message: &Message, value: &Value) -> bool {
    message.run_id.is_some() && value["runId"].as_str() == message.run_id.as_deref()
}
fn newer(message: &mut Message, key: &str, value: Value) -> bool {
    if revision(&value).is_none() || revision(&value) <= revision(message.get(key)) {
        return false;
    }
    message.extra.insert(key.into(), value);
    true
}
fn rows<'a>(message: &'a mut Message, key: &str) -> Option<&'a mut Vec<Value>> {
    message
        .extra
        .entry(key)
        .or_insert_with(|| json!([]))
        .as_array_mut()
}
fn merge(message: &mut Message, key: &str, value: Value) -> bool {
    let Some(id) = value["id"].as_str() else {
        return false;
    };
    if id.is_empty() || revision(&value).is_none() {
        return false;
    }
    let Some(items) = rows(message, key) else {
        return false;
    };
    if let Some(item) = items.iter_mut().find(|item| item["id"] == id) {
        if revision(&value) <= revision(item)
            || (key == "proposedPlans" && item["complete"] == true)
            || (key == "elicitations"
                && (item["status"] != "pending" || item["runId"] != value["runId"]))
        {
            return false;
        }
        *item = value;
    } else {
        items.push(value);
    }
    true
}
fn sent(message: &mut Message, group: Value) -> bool {
    if !current(message, &group)
        || group["id"].as_str().is_none_or(str::is_empty)
        || group["files"].as_array().is_none_or(Vec::is_empty)
        || revision(&group).is_none()
    {
        return false;
    }
    if FILE_KEYS
        .iter()
        .flat_map(|key| message.list(key))
        .any(|v| v["id"] == group["id"] && revision(v) >= revision(&group))
    {
        return false;
    }
    let into = file_group_key(&group["files"]);
    for key in FILE_KEYS {
        if key != into
            && let Some(list) = message.extra.get_mut(key).and_then(Value::as_array_mut)
        {
            list.retain(|item| item["id"] != group["id"]);
        }
    }
    merge(message, into, group)
}
fn tool_clock(before: &Value, after: &Value) -> bool {
    if before["status"] != "running" || after["status"] != "running" {
        return false;
    }
    let (Some(a), Some(b)) = (before.as_object(), after.as_object()) else {
        return false;
    };
    a.keys().chain(b.keys()).all(|k| {
        matches!(
            k.as_str(),
            "revision" | "durationMs" | "elapsedMs" | "progress"
        ) || before[k] == after[k]
    })
}

impl Activity {
    pub fn from_message(message: &Message) -> Self {
        let mut index = Self {
            run: message.run_id.clone().unwrap_or_default(),
            ..Self::default()
        };
        for (i, block) in message.blocks.iter().enumerate() {
            match block.as_ref() {
                Block::Markdown { .. } => {
                    index.answer.get_or_insert(i);
                    continue;
                }
                Block::Reasoning { id, .. } => {
                    index.reasoning.insert(id.clone(), i);
                }
                Block::Activity {
                    tool: Some(tool), ..
                } => {
                    if let Some(id) = tool["id"].as_str() {
                        index.tools.insert(id.into(), i);
                    }
                }
                Block::Activity {
                    progress: Some(p), ..
                } => {
                    index.progress.insert(p.id.clone(), i);
                }
                Block::Activity { text, .. } => {
                    index.comments.insert(text.clone());
                }
            }
            index.work += 1;
        }
        index
    }
    pub(crate) fn later(&mut self, message: &mut Message, outcome: crate::Outcome) -> Update {
        match outcome {
            crate::Outcome::Tool { tool } => self.tool(message, tool),
            crate::Outcome::Workflow { native_workflows } => {
                changed(newer(message, "nativeWorkflows", native_workflows))
            }
        }
    }
    pub fn apply(&mut self, message: &mut Message, event: Event) -> Update {
        if !self.owns(message) {
            return Update::Ignored;
        }
        self.apply_current(event, || message)
    }

    pub(crate) fn owns(&self, message: &Message) -> bool {
        message.running() && message.run_id.as_deref() == Some(self.run.as_str())
    }

    /// Only a durable event needs the writable message. A draft or signal
    /// must preserve a concurrent save's shared conversation and block list.
    pub(crate) fn apply_current<'a>(
        &mut self,
        event: Event,
        edit: impl FnOnce() -> &'a mut Message,
    ) -> Update {
        use Event::*;
        let m = match event {
            SkillsChanged => return Update::SkillsChanged,
            QuestionDraft {
                draft,
                question_draft,
            } => {
                return Update::QuestionDraft {
                    draft,
                    details: question_draft,
                };
            }
            Takeover => return Update::Takeover,
            // Reject a receipt for another reply before making the saved
            // message or its chat writable, including while replaying.
            TimeSpent {
                time_spent: ref receipt,
            }
            | SentFiles {
                sent_files: ref receipt,
            }
            | Elicitation {
                elicitation: ref receipt,
            }
            | AccountUsage {
                account_usage: ref receipt,
            }
            | Steering {
                steering: ref receipt,
                ..
            } if receipt["runId"].as_str() != Some(self.run.as_str()) => return Update::Ignored,
            _ => edit(),
        };
        match event {
            Text { text } => {
                if let Some(at) = self.answer {
                    if m.blocks[at].text() == text {
                        return Update::Ignored;
                    }
                    if let Block::Markdown { text: answer, .. } = Arc::make_mut(&mut m.blocks[at]) {
                        *answer = text;
                    }
                } else if !text.is_empty() {
                    self.answer = Some(m.blocks.len());
                    m.blocks.push(Arc::new(Block::markdown(text)));
                } else {
                    return Update::Ignored;
                }
                Update::Changed
            }
            Activity { text } => {
                if !self.comments.insert(text.clone()) {
                    return Update::Ignored;
                }
                m.blocks.push(Arc::new(Block::Activity {
                    text,
                    tool: None,
                    progress: None,
                    order: Some(m.blocks.len() as u64),
                    extra: Fields::new(),
                }));
                self.work += 1;
                Update::Changed
            }
            Tool { tool } => self.tool(m, tool),
            Progress {
                id,
                revision,
                text,
                interim,
            } => {
                let mut updated = false;
                if let Some(at) = interim
                    && let Some(items) = rows(m, "interim")
                {
                    if let Some(item) = items.iter_mut().find(|p| p["id"] == id) {
                        if item.get("at").is_none() && !at.is_empty() {
                            item["at"] = json!(at);
                            updated = true;
                        }
                    } else {
                        items.push(if at.is_empty() {
                            json!({"id":id})
                        } else {
                            json!({"id":id,"at":at})
                        });
                        updated = true;
                    }
                    if updated {
                        items.sort_by(|a, b| {
                            (a["at"].as_str(), a["id"].as_str())
                                .cmp(&(b["at"].as_str(), b["id"].as_str()))
                        });
                    }
                }
                if let Some(&i) = self.progress.get(&id) {
                    if let Block::Activity {
                        progress: Some(old),
                        ..
                    } = m.blocks[i].as_ref()
                        && revision <= old.revision
                    {
                        return changed(updated);
                    }
                    if let Block::Activity {
                        text: body,
                        progress: Some(old),
                        ..
                    } = Arc::make_mut(&mut m.blocks[i])
                    {
                        *body = text;
                        old.revision = revision;
                    }
                } else {
                    self.progress.insert(id.clone(), m.blocks.len());
                    m.blocks.push(Arc::new(Block::Activity {
                        text,
                        tool: None,
                        progress: Some(Revision { id, revision }),
                        order: Some(m.blocks.len() as u64),
                        extra: Fields::new(),
                    }));
                    self.work += 1;
                }
                Update::Changed
            }
            Reasoning {
                id,
                revision,
                text,
                truncated,
            } => {
                if text.is_empty() || id.is_empty() || id.bytes().any(|b| b.is_ascii_control()) {
                    return Update::Ignored;
                }
                let i = if let Some(&i) = self.reasoning.get(&id) {
                    if let Block::Reasoning { revision: old, .. } = m.blocks[i].as_ref()
                        && revision <= *old
                    {
                        return Update::Ignored;
                    }
                    i
                } else {
                    self.reasoning.insert(id.clone(), m.blocks.len());
                    self.work += 1;
                    m.blocks.len()
                };
                let part = Arc::new(Block::Reasoning {
                    id,
                    revision,
                    text,
                    extra: Fields::from_iter([("truncated".into(), json!(truncated))]),
                });
                if i < m.blocks.len() {
                    m.blocks[i] = part;
                } else {
                    m.blocks.push(part);
                }
                Update::Changed
            }
            Usage { mut usage } => {
                usage.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "revision"
                            | "input"
                            | "output"
                            | "cachedInput"
                            | "reasoningOutput"
                            | "contextInput"
                            | "contextWindow"
                            | "compactWindow"
                            | "compactAt"
                            | "cache"
                            | "costUsd"
                            | "costFrom"
                            | "scope"
                            | "sessionCredits"
                            | "sessionCostUsd"
                            | "own"
                            | "replyCredits"
                            | "model"
                    )
                });
                if let Some(previous) = revision(m.get("usage"))
                    && usage.get("revision").and_then(Value::as_u64) <= Some(previous)
                {
                    return Update::Ignored;
                }
                m.extra.insert("usage".into(), Value::Object(usage));
                Update::Changed
            }
            Error { text } => {
                m.extra.insert("error".into(), Value::String(text));
                Update::Changed
            }
            Plan { plan } => changed(plan["steps"].is_array() && newer(m, "plan", plan)),
            Workflow { workflow } => changed(newer(m, "workflow", workflow)),
            NativeWorkflow { native_workflows } => {
                changed(newer(m, "nativeWorkflows", native_workflows))
            }
            Goal { goal } => changed(newer(m, "goal", goal)),
            UsageLimit { usage_limit } => changed(newer(m, "usageLimit", usage_limit)),
            FileChanges { file_changes } => {
                changed(file_changes["edits"].is_array() && newer(m, "fileChanges", file_changes))
            }
            TimeSpent { time_spent } => {
                if current(m, &time_spent) && newer(m, "timeSpent", time_spent) {
                    Update::Clock
                } else {
                    Update::Ignored
                }
            }
            AccountUsage { account_usage } => {
                changed(current(m, &account_usage) && newer(m, "accountUsage", account_usage))
            }
            Elicitation { mut elicitation } => {
                if let Some(obj) = elicitation.as_object_mut() {
                    obj.retain(|k, _| {
                        matches!(
                            k.as_str(),
                            "id" | "runId" | "revision" | "status" | "mode" | "serverName"
                        )
                    });
                }
                changed(current(m, &elicitation) && merge(m, "elicitations", elicitation))
            }
            Question { question, .. } => changed(merge(m, "questions", question)),
            Visualization { visualization } => changed(merge(m, "visualizations", visualization)),
            Artifact {
                artifact,
                open,
                live,
            } => {
                let id = artifact["id"].as_str().unwrap_or_default().to_owned();
                if !merge(m, "artifacts", artifact) {
                    Update::Ignored
                } else if open {
                    Update::ShowArtifact {
                        id,
                        live,
                        published: false,
                    }
                } else {
                    Update::Changed
                }
            }
            PublishedArtifact {
                published_artifact,
                open,
                live,
            } => {
                let id = published_artifact["id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                if !merge(m, "publishedArtifacts", published_artifact) {
                    Update::Ignored
                } else if open {
                    Update::ShowArtifact {
                        id,
                        live,
                        published: true,
                    }
                } else {
                    Update::Changed
                }
            }
            ProposedPlan { proposed_plan } => changed(merge(m, "proposedPlans", proposed_plan)),
            Screen { screen } => changed(merge(m, "screens", screen)),
            SentFiles { sent_files } => changed(sent(m, sent_files)),
            Rerouted { rerouted } => {
                if !rerouted["from"].is_string() || !rerouted["to"].is_string() {
                    return Update::Ignored;
                }
                m.extra.insert("rerouted".into(), rerouted);
                Update::Changed
            }
            Compaction { mut compaction } => {
                if !compaction.is_object() || revision(&compaction).is_none() {
                    return Update::Ignored;
                }
                let place = compaction["after"].as_u64();
                let previous = m
                    .list("compactions")
                    .iter()
                    .position(|x| x["id"] == compaction["id"]);
                if let Some(index) = previous {
                    let old = &m.list("compactions")[index];
                    let first = old["after"].as_u64();
                    if revision(&compaction) <= revision(old) {
                        // An older snapshot may have seen more calls before
                        // the marker. Keep its place without regressing status.
                        if place > first {
                            m.extra["compactions"][index]["after"] = compaction["after"].take();
                            return Update::Changed;
                        }
                        return Update::Ignored;
                    }
                    if let Some(after) = place.max(first) {
                        compaction["after"] = json!(after);
                    }
                } else if place.is_none() {
                    compaction["after"] = json!(self.work);
                }
                let clear = compaction["status"] == "complete"
                    && revision(m.get("usage")).unwrap_or(0)
                        <= compaction["usageRevision"].as_u64().unwrap_or(0);
                if !merge(m, "compactions", compaction) {
                    return Update::Ignored;
                }
                if clear
                    && let Some(usage) = m.extra.get_mut("usage").and_then(Value::as_object_mut)
                {
                    usage.insert("contextInput".into(), Value::Null);
                }
                Update::Changed
            }
            Steering {
                steering,
                at,
                images,
            } => self.steer(m, steering, at, images),
            BackgroundWait { wait } => {
                if let Some(duration) = wait.filter(|v| *v != 0) {
                    m.extra.insert("backgroundWait".into(), json!(duration));
                } else {
                    m.extra.remove("backgroundWait");
                }
                Update::Changed
            }
            SkillsChanged | QuestionDraft { .. } | Takeover => unreachable!("transient event"),
        }
    }

    fn tool(&mut self, m: &mut Message, mut tool: Value) -> Update {
        if !crate::model::normalize_tool(&mut tool) {
            return Update::Ignored;
        }
        let (Some(id), Some(name), Some(rev)) =
            (tool["id"].as_str(), tool["name"].as_str(), revision(&tool))
        else {
            return Update::Ignored;
        };
        let place = self.tools.get(id).copied();
        let mut clock = false;
        if let Some(i) = place
            && let Some(old) = m.blocks[i].tool()
        {
            if Some(rev) <= revision(old)
                || (old["status"] != "running" && tool["status"] == "running")
            {
                return Update::Ignored;
            }
            clock = tool_clock(old, &tool);
        }
        if tool["operation"] == "rest" && tool["parentId"].is_null() {
            let start = 2 * tool["startMs"]
                .as_u64()
                .unwrap_or(0)
                .min(9_007_199_254_740_991);
            let mut rest = json!({"revision":start+1});
            if tool["status"] == "running" && tool["until"].as_u64().is_some() {
                rest = json!({"revision":start,"until":tool["until"]});
                if tool["detail"].as_str().is_some_and(|s| !s.is_empty()) {
                    rest["upNext"] = tool["detail"].clone();
                }
            }
            if revision(&rest) >= revision(m.get("resting")) {
                m.extra.insert("resting".into(), rest);
            }
        }
        let text = name.into();
        if let Some(i) = place {
            if let Block::Activity {
                text: body,
                tool: record,
                ..
            } = Arc::make_mut(&mut m.blocks[i])
            {
                *body = text;
                *record = Some(Arc::new(tool));
            }
        } else {
            self.tools.insert(id.into(), m.blocks.len());
            m.blocks.push(Arc::new(Block::Activity {
                text,
                tool: Some(Arc::new(tool)),
                progress: None,
                order: Some(m.blocks.len() as u64),
                extra: Fields::new(),
            }));
            self.work += 1;
        }
        if clock {
            Update::Clock
        } else {
            Update::Changed
        }
    }
    fn steer(
        &self,
        m: &mut Message,
        steering: Value,
        at: Option<String>,
        images: Vec<Value>,
    ) -> Update {
        if !current(m, &steering)
            || steering["id"].as_str().is_none_or(str::is_empty)
            || steering["sequence"].as_u64().is_none_or(|n| n == 0)
            || steering["text"].as_str().is_none_or(|s| {
                s.trim().is_empty() || s.trim_start().starts_with('/') || s.contains('\0')
            })
            || m.list("steering").iter().any(|s| s["id"] == steering["id"])
        {
            return Update::Ignored;
        }
        let mut place = json!({"id":steering["id"],"after":self.work});
        if let Some(at) = at.filter(|s| !s.is_empty()) {
            place["at"] = json!(at);
        }
        if let Some(list) = rows(m, "steering") {
            list.push(steering);
            list.sort_by_key(|s| s["sequence"].as_u64());
        }
        if !images.is_empty() && images.iter().all(|image| image["id"].is_string()) {
            place["images"] = json!(images.iter().map(|i| &i["id"]).collect::<Vec<_>>());
            if let Some(all) = rows(m, "images") {
                for image in images {
                    if !all.iter().any(|x| x["id"] == image["id"]) {
                        all.push(image);
                    }
                }
            }
        }
        if let Some(all) = rows(m, "steeringPlaces") {
            if let Some(existing) = all.iter_mut().find(|v| v["id"] == place["id"]) {
                existing["after"] = json!(
                    self.work
                        .max(existing["after"].as_u64().unwrap_or_default())
                );
                if let Some(at) = place["at"].as_str()
                    && existing["at"]
                        .as_str()
                        .is_none_or(|t| t.is_empty() || at < t)
                {
                    existing["at"] = place["at"].take();
                }
                if !place["images"].is_null() && existing["images"].is_null() {
                    existing["images"] = place["images"].take();
                }
            } else {
                all.push(place);
            }
            all.sort_unstable_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        }
        Update::Changed
    }
}
