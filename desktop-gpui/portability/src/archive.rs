//! Serialize a captured workspace incrementally. Both the browser's download
//! and the native file use these exact JSON chunks. At most one full chat
//! and its attachments need to be assembled at a time.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

const CHANGED: &str = "The saved conversation changed. Try again.";
const INVALID: &str = "Cannot encode workspace export.";

fn keep(obj: &mut Value, fields: &[&str]) {
    if let Some(entries) = obj.as_object_mut() {
        entries.retain(|key, _| fields.contains(&key.as_str()));
    }
}

fn location(obj: &mut Value) {
    keep(
        obj,
        &[
            "computerId",
            "environmentId",
            "executionEnvironmentId",
            "path",
        ],
    );
}

fn settings(obj: &mut Value) {
    keep(
        obj,
        &[
            "provider",
            "model",
            "reasoning",
            "instructions",
            "connectionId",
            "maxThinkingTokens",
            "outputSchema",
            "fastMode",
            "fallbackModel",
            "planMode",
            "autoCompactTokens",
            "persistent",
        ],
    );
}

/// Project only the public v3 workspace fields. Keep user content, including
/// instructions and tool output, verbatim. Never copy unrelated host data,
/// drafts, queue entries, session bindings or an opaque profile credential.
fn metadata(mut all: Value, workflows: Option<Value>) -> Result<Value, String> {
    if all["version"] != 3 || !all["fleet"].is_object() || !all["preferences"].is_object() {
        return Err(INVALID.into());
    }
    keep(
        &mut all,
        &[
            "version",
            "fleet",
            "preferences",
            "legacyAgents",
            "workflows",
            "inputTemplates",
            "claudeInstructions",
            "codexInstructions",
            "autoCompactDefaults",
            "appSessions",
            "folderIcons",
            "accountColors",
            "snoozes",
            "pins",
            "sidebarOrder",
            "comparisons",
        ],
    );
    let prefs = &mut all["preferences"];
    keep(
        prefs,
        &[
            "recentLocations",
            "connectionByProvider",
            "lastProvider",
            "modelByProvider",
            "reasoningByProvider",
            "distributionAccounts",
            "balanceAccounts",
            "balanceExcludedConnections",
            "balanceExcluded",
            "idleCompactTokens",
            "worktreeFolders",
        ],
    );
    if let Some(places) = prefs
        .get_mut("recentLocations")
        .and_then(Value::as_array_mut)
    {
        places.iter_mut().for_each(location);
    }
    let fleet = &mut all["fleet"];
    keep(
        fleet,
        &["computers", "environments", "accounts", "connections"],
    );
    for (kind, fields) in [
        ("computers", &["id", "name"][..]),
        (
            "environments",
            &[
                "id",
                "computerId",
                "name",
                "platform",
                "distribution",
                "discoveredOn",
            ],
        ),
        ("accounts", &["id", "name", "provider", "purpose"]),
        (
            "connections",
            &[
                "id",
                "accountId",
                "environmentId",
                "profile",
                "sharedContextConnectionId",
                "sharedContext",
                "fromTerminalLogin",
            ],
        ),
    ] {
        if let Some(entries) = fleet.get_mut(kind).and_then(Value::as_array_mut) {
            for entry in entries {
                keep(entry, fields);
            }
        }
    }
    if let Some(agents) = all.get_mut("legacyAgents").and_then(Value::as_array_mut) {
        for agent in agents {
            keep(
                agent,
                &[
                    "id",
                    "name",
                    "description",
                    "provider",
                    "model",
                    "instructions",
                ],
            );
        }
    }
    if let Some(mut history) = workflows {
        if !history["docs"].is_array() || !history["events"].is_object() {
            return Err("Workflow export is incomplete.".into());
        }
        keep(&mut history, &["docs", "events"]);
        all["workflowStore"] = history;
    }
    Ok(all)
}

fn rows(document: &Value) -> impl Iterator<Item = &Value> {
    document["messages"].as_array().into_iter().flatten().chain(
        document["rewind"]["removed"]
            .as_array()
            .into_iter()
            .flatten(),
    )
}

/// Validate the binding of the heavy rows before merging. A concurrent
/// terminal turn, rename or appended message can coexist with this snapshot.
/// Never substitute a different chat, run, account or execution environment.
pub fn check_source(local: &Value, source: &Value, expected: &[String]) -> Result<(), String> {
    for key in ["id", "createdAt"] {
        if local[key].as_str().is_none() || local[key] != source[key] {
            return Err(CHANGED.into());
        }
    }
    for key in [
        "computerId",
        "environmentId",
        "executionEnvironmentId",
        "path",
    ] {
        if local["location"][key] != source["location"][key] {
            return Err(CHANGED.into());
        }
    }
    let mut by_id = HashMap::new();
    for row in rows(source) {
        let id = row["id"].as_str().ok_or(CHANGED)?;
        if by_id.insert(id, row).is_some() {
            return Err(CHANGED.into());
        }
    }
    let mut needed: HashSet<_> = expected.iter().map(String::as_str).collect();
    for row in rows(local) {
        let id = row["id"].as_str().ok_or(CHANGED)?;
        let Some(whole) = by_id.get(id) else {
            continue;
        };
        if ["role", "createdAt", "runId"]
            .iter()
            .any(|key| row[*key] != whole[*key])
            || row["settings"]["connectionId"] != whole["settings"]["connectionId"]
        {
            return Err(CHANGED.into());
        }
        needed.remove(id);
    }
    if needed.is_empty() {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

fn each_mut<'a>(doc: &'a mut Value, mut visit: impl FnMut(&'a mut Value)) {
    for (key, part) in doc.as_object_mut().into_iter().flatten() {
        let list = match key.as_str() {
            "messages" => part.as_array_mut(),
            "rewind" => part.get_mut("removed").and_then(Value::as_array_mut),
            _ => continue,
        };
        list.into_iter().flatten().for_each(&mut visit);
    }
}

/// Group repeated occurrences of a stored picture within a chat so each
/// hash needs one lookup, including those attached to steering messages
/// and undo history. Existing inline pictures need no lookup.
pub fn pictures(chat: &mut Value) -> impl Iterator<Item = PictureGroup<'_>> {
    let mut by_hash: BTreeMap<String, Vec<&mut Value>> = BTreeMap::new();
    each_mut(chat, |m| {
        if let Some(images) = m.get_mut("images").and_then(Value::as_array_mut) {
            for image in images {
                if let Some(hash) = image["hash"].as_str() {
                    by_hash.entry(hash.to_owned()).or_default().push(image);
                }
            }
        }
    });
    by_hash
        .into_iter()
        .map(|(hash, images)| PictureGroup { hash, images })
}

pub struct PictureGroup<'a> {
    hash: String,
    images: Vec<&'a mut Value>,
}
impl PictureGroup<'_> {
    /// Number of references to this image in the original document.
    pub fn occurrences(&self) -> usize {
        self.images.len()
    }
    pub fn hash(&self) -> &str {
        &self.hash
    }
    /// A mismatched, unreadable or missing image stays as its stable reference.
    /// The final count includes each occurrence, as in the 1.x exporter.
    pub fn inline(self, bytes: &[u8]) {
        let Some(media_type) = crate::image_type(bytes) else {
            return;
        };
        if format!("{:x}", Sha256::digest(bytes)) != self.hash {
            return;
        }
        let encoded = STANDARD.encode(bytes);
        for image in self.images {
            if image["mediaType"] == media_type {
                *image = json!({"id":image["id"], "name":image["name"], "mediaType":media_type, "data":encoded});
            }
        }
    }
}

pub struct Archive {
    pending: std::vec::IntoIter<String>,
    written: usize,
    missing: usize,
}
pub const FOOTER: &[u8] = b"\n  ]\n}\n";
impl Archive {
    pub fn start(
        index: Value,
        workflows: Option<Value>,
        order: Vec<String>,
    ) -> Result<(Self, Vec<u8>), String> {
        Self::header(metadata(index, workflows)?, None, order)
    }

    /// A workflow can contain command results nested much deeper than a
    /// conversation index. Keep those validated JSON sections intact and
    /// discard private service fields before appending the conversation list.
    pub fn start_encoded(
        index: Value,
        workflows: Option<&str>,
        order: Vec<String>,
    ) -> Result<(Self, Vec<u8>), String> {
        Self::header(metadata(index, None)?, workflows, order)
    }
    fn header(
        head: Value,
        workflows: Option<&str>,
        order: Vec<String>,
    ) -> Result<(Self, Vec<u8>), String> {
        let mut opening = serde_json::to_vec_pretty(&head).map_err(|_| INVALID)?;
        if !opening.ends_with(b"\n}") || order.iter().collect::<HashSet<_>>().len() != order.len() {
            return Err(INVALID.into());
        }
        opening.truncate(opening.len() - 2);
        if let Some(text) = workflows {
            #[derive(serde::Deserialize)]
            struct Sections<'a> {
                #[serde(borrow)]
                docs: &'a serde_json::value::RawValue,
                #[serde(borrow)]
                events: &'a serde_json::value::RawValue,
            }
            let failure = "Workflow export is incomplete.";
            let sections: Sections<'_> = serde_json::from_str(text).map_err(|_| failure)?;
            let (docs, events) = (sections.docs.get(), sections.events.get());
            if !docs.starts_with('[') || !events.starts_with('{') {
                return Err(failure.into());
            }
            opening.extend_from_slice(b",\n  \"workflowStore\": {\n    \"docs\": ");
            opening.extend_from_slice(docs.as_bytes());
            opening.extend_from_slice(b",\n    \"events\": ");
            opening.extend_from_slice(events.as_bytes());
            opening.extend_from_slice(b"\n  }");
        }
        opening.extend_from_slice(b",\n  \"conversations\": [");
        Ok((
            Self {
                pending: order.into_iter(),
                written: 0,
                missing: 0,
            },
            opening,
        ))
    }

    /// Validate identity and order against the original capture. Never
    /// silently substitute a skeleton because its file went missing.
    pub fn push(&mut self, mut chat: Value) -> Result<Vec<u8>, String> {
        let wanted = self.pending.as_slice().first().ok_or(CHANGED)?;
        if chat["id"] != *wanted || !chat["messages"].is_array() {
            return Err(CHANGED.into());
        }
        keep(
            &mut chat,
            &[
                "id",
                "forked",
                "forkedFrom",
                "location",
                "worktree",
                "archived",
                "settings",
                "title",
                "titleStatus",
                "titleSource",
                "createdAt",
                "updatedAt",
                "messages",
                "historyRevision",
                "rewind",
            ],
        );
        if let Some(place) = chat.get_mut("location") {
            location(place);
        }
        if let Some(config) = chat.get_mut("settings") {
            settings(config);
        }
        each_mut(&mut chat, |message| {
            if let Some(config) = message.get_mut("settings") {
                settings(config);
            }
            if let Some(images) = message.get_mut("images").and_then(Value::as_array_mut) {
                for image in images {
                    keep(image, &["id", "name", "mediaType", "hash", "bytes", "data"]);
                    self.missing += usize::from(!image["data"].is_string());
                }
            }
        });
        let mut bytes = if self.written == 0 {
            b"\n    ".to_vec()
        } else {
            b",\n    ".to_vec()
        };
        serde_json::to_writer_pretty(&mut Indented(&mut bytes), &chat).map_err(|_| INVALID)?;
        self.written += 1;
        self.pending.next();
        Ok(bytes)
    }

    pub fn finish(self) -> Result<usize, String> {
        if self.pending.len() != 0 {
            return Err(CHANGED.into());
        }
        Ok(self.missing)
    }
}

struct Indented<'a>(&'a mut Vec<u8>);
impl std::io::Write for Indented<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        for part in buf.split_inclusive(|b| *b == b'\n') {
            self.0.extend_from_slice(part);
            if part.ends_with(b"\n") {
                self.0.extend_from_slice(b"    ");
            }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
