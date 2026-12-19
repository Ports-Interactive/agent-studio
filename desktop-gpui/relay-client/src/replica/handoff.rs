//! A user-requested, read-only snapshot of the Svelte Viewer's unpublished
//! edits. Never infer a deletion or a running job from a previous browser.
use super::*;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
pub use browser::{Handoff, ViewerReview};

#[derive(Default)]
struct Source {
    index: Option<String>,
    whole: Option<String>,
    previous: Option<String>,
    drafts: Option<String>,
    rows: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Marks {
    chats: Vec<String>,
    meta: bool,
}
#[derive(Deserialize)]
struct Index {
    chats: Vec<String>,
    unpublished: Option<Marks>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Previous<'a> {
    url: String,
    workspace_id: Option<String>,
    instance_id: String,
    #[serde(borrow)]
    base: &'a RawValue,
    revisions: Option<Value>,
}

#[derive(Deserialize)]
struct Whole<'a> {
    #[serde(borrow)]
    conversations: Vec<&'a RawValue>,
    #[serde(flatten)]
    meta: Value,
}

#[derive(Deserialize)]
struct Identity {
    id: String,
}

fn parsed<'a, T: Deserialize<'a>>(raw: &'a str) -> Result<T> {
    serde_json::from_str(raw).map_err(|_| Error::Storage)
}

fn unique(ids: Vec<String>) -> Result<BTreeSet<String>> {
    let mut output = BTreeSet::new();
    for id in ids {
        if verify_id(&id).is_err() || !output.insert(id) {
            return Err(Error::Storage);
        }
    }
    Ok(output)
}

impl Index {
    fn selected(self) -> Result<(BTreeSet<String>, bool, usize)> {
        let ids = unique(self.chats)?;
        let Some(marks) = self.unpublished else {
            // Earlier indexes lack explicit marks. The three-way check below
            // still requires a change compared with the saved checkpoint.
            return Ok((ids, true, 0));
        };
        let pending = unique(marks.chats)?;
        let removed = pending.difference(&ids).count();
        Ok((
            pending.intersection(&ids).cloned().collect(),
            marks.meta,
            removed,
        ))
    }
}

impl Whole<'_> {
    fn chats(&self, wanted: Option<&BTreeSet<String>>) -> Result<BTreeMap<String, Value>> {
        let mut ids = HashSet::new();
        let mut items = BTreeMap::new();
        // The legacy checkpoint stores every chat in one JSON string. Decode
        // only selected rows, without materializing the rest as a JSON tree.
        for raw in &self.conversations {
            let Identity { id } = parsed(raw.get())?;
            verify_id(&id)?;
            if !ids.insert(id.clone()) {
                return Err(Error::Storage);
            }
            if wanted.is_none_or(|set| set.contains(&id)) {
                items.insert(id, wire::chat(parsed(raw.get())?)?);
            }
        }
        Ok(items)
    }
}

impl Source {
    fn changed_workspace(&self) -> Result<bool> {
        if let Some(index) = &self.index {
            let (ids, meta, removed) = parsed::<Index>(index)?.selected()?;
            return Ok(meta || removed > 0 || !ids.is_empty());
        }
        Ok(self.whole.is_some())
    }
    fn stamp(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        let mut field = |text: &str| {
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text.as_bytes());
        };
        for item in [&self.index, &self.whole, &self.previous, &self.drafts] {
            field(item.as_deref().unwrap_or_default());
        }
        for (key, value) in &self.rows {
            field(key);
            field(value);
        }
        hash.finalize().into()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportKind {
    NewChat,
    UpdateChat,
    Draft,
    Setting,
    Skipped,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportItem {
    pub kind: ImportKind,
    pub label: String,
}

#[derive(Default)]
struct Plan {
    chats: BTreeMap<String, Value>,
    meta: Option<Value>,
    drafts: Vec<Value>,
    items: Vec<ImportItem>,
}

fn complete(chat: &Value) -> bool {
    let mut ids = HashSet::new();
    wire::array(&chat["messages"])
        .iter()
        .chain(wire::array(&chat["rewind"]["removed"]))
        .all(|m| {
            matches!(
                m["status"].as_str(),
                Some("complete" | "cancelled" | "error")
            ) && !m["backgroundWait"].is_number()
                && (!m["autoContinue"].is_object() || m["autoContinue"]["off"] == true)
                && m["id"].as_str().is_some_and(|id| ids.insert(id))
        })
}

fn title(chat: &Value) -> String {
    chat["title"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("Untitled chat")
        .into()
}

impl Plan {
    fn note(&mut self, kind: ImportKind, label: impl Into<String>) {
        self.items.push(ImportItem {
            kind,
            label: label.into(),
        })
    }
    fn collect(source: &Source, viewer: &Replica) -> Result<Self> {
        let mut plan = Self::default();
        if source.changed_workspace()? {
            let previous: Previous<'_> = parsed(source.previous.as_deref().ok_or(Error::Storage)?)?;
            if previous.instance_id != viewer.binding.instance_id
                || previous.url != viewer.binding.origin
                || previous
                    .workspace_id
                    .as_ref()
                    .is_some_and(|id| id != &viewer.binding.workspace_id)
            {
                return Err(Error::WorkspaceChanged);
            }
            let base: Whole<'_> = parsed(previous.base.get())?;
            let (mine, local_meta) = match &source.index {
                Some(raw) => {
                    let (wanted, meta, removed) = parsed::<Index>(raw)?.selected()?;
                    if removed > 0 {
                        plan.note(ImportKind::Skipped, format!("Deleted chats ({removed})"));
                    }
                    let mut mine = BTreeMap::new();
                    for id in wanted {
                        if let Some(value) = source.rows.get(&id) {
                            let row = wire::chat(parsed(value)?)?;
                            if wire::id(&row)? != id {
                                return Err(Error::Storage);
                            }
                            mine.insert(id, row);
                        } else {
                            plan.note(ImportKind::Skipped, "Missing chat");
                        }
                    }
                    (mine, meta.then(|| parsed::<Value>(raw)).transpose()?)
                }
                None => {
                    let whole: Whole<'_> = parsed(source.whole.as_deref().ok_or(Error::Storage)?)?;
                    (whole.chats(None)?, Some(whole.meta))
                }
            };
            let wanted = mine.keys().cloned().collect::<BTreeSet<_>>();
            let mut original = base.chats(Some(&wanted))?;
            let aligned = viewer.revision.is_some_and(|revision| {
                previous
                    .revisions
                    .as_ref()
                    .and_then(|v| v["revision"].as_u64())
                    == Some(revision)
            });
            for (id, mut row) in mine {
                let mut baseline = original.remove(&id);
                if viewer.light
                    && let Some(prior) = &mut baseline
                {
                    light::light(prior, None, viewer.pages);
                    light::light(&mut row, Some(prior), viewer.pages);
                }
                // Earlier releases kept photos in the message. Compare the
                // same bytes in either representation without uploading any
                // part of the previous workspace during review.
                let (Ok(current), Ok(baseline), Ok(candidate)) = (
                    viewer.chat(&id).map(inline::comparable).transpose(),
                    baseline.as_ref().map(inline::comparable).transpose(),
                    inline::comparable(&row),
                ) else {
                    plan.note(ImportKind::Skipped, title(&row));
                    continue;
                };
                if baseline.as_ref() == Some(&candidate) || current.as_ref() == Some(&candidate) {
                    continue;
                }
                let new = current.is_none() && baseline.is_none();
                let can_replace = match (&current, &baseline) {
                    (None, None) => aligned,
                    (Some(active), Some(old)) if active == old => {
                        // Never remove existing messages, replace a native run
                        // or change its execution location during a handoff.
                        let earlier = wire::array(&old["messages"]);
                        wire::array(&candidate["messages"]).starts_with(earlier)
                            && candidate["location"] == old["location"]
                            && candidate["worktree"] == old["worktree"]
                            && candidate["rewind"] == old["rewind"]
                            && candidate["settings"]["provider"] == old["settings"]["provider"]
                            && candidate["settings"]["connectionId"]
                                == old["settings"]["connectionId"]
                    }
                    _ => false,
                };
                let connected = row["settings"].get("connectionId").is_none_or(|id| {
                    wire::array(&viewer.meta()["fleet"]["connections"])
                        .iter()
                        .any(|c| c["id"] == *id)
                });
                let queued = wire::array(&viewer.meta()["queuedMessages"])
                    .iter()
                    .any(|entry| entry["conversationId"] == id);
                if queued
                    || !can_replace
                    || !connected
                    || !complete(&row)
                    || wire::array(&row["messages"]).is_empty()
                {
                    plan.note(ImportKind::Skipped, title(&row));
                    continue;
                }
                plan.note(
                    if new {
                        ImportKind::NewChat
                    } else {
                        ImportKind::UpdateChat
                    },
                    title(&row),
                );
                plan.chats.insert(id, row);
            }
            if let Some(local_meta) = local_meta {
                plan.settings(
                    viewer.meta(),
                    wire::meta(base.meta)?,
                    wire::meta(local_meta)?,
                )?;
            }
        }
        if let Some(raw) = &source.drafts {
            plan.drafts(viewer, parsed(raw)?)?;
        }
        Ok(plan)
    }

    fn settings(&mut self, current: &Value, base: Value, local: Value) -> Result<()> {
        let mut updates = None;
        for key in wire::META {
            let before = base.get(key);
            let Some(value) = local.get(key) else {
                continue;
            };
            if Some(value) == before || current.get(key) == Some(value) {
                continue;
            }
            let (label, safe) = match key {
                "inputTemplates" => ("Templates", true),
                "claudeInstructions" => ("Claude instructions", true),
                "codexInstructions" => ("Codex instructions", true),
                "autoCompactDefaults" => ("Auto-compaction", true),
                "folderIcons" => ("Folder icons", true),
                "accountColors" => ("Account colors", true),
                "pins" => ("Pinned chats", true),
                "snoozes" => ("Snoozed chats", true),
                "sidebarOrder" => ("Sidebar order", true),
                "queuedMessages" => ("Queued messages", false),
                "comparisons" => ("Comparisons", false),
                "appSessions" => ("Sessions", false),
                "fleet" => ("Computer and account settings", false),
                _ => ("Workflows", false),
            };
            if !safe || current.get(key) != before {
                self.note(ImportKind::Skipped, label);
            } else {
                self.note(ImportKind::Setting, label);
                updates.get_or_insert_with(|| current.clone())[key] = value.clone();
            }
        }
        self.meta = updates.map(wire::meta).transpose()?;
        Ok(())
    }

    fn drafts(&mut self, viewer: &Replica, raw: Value) -> Result<()> {
        let mut loaded = Drafts::default();
        loaded.restore(&raw)?;
        for item in loaded.iter() {
            let key = item["key"].as_str().ok_or(Error::Storage)?;
            let Some((kind, id)) = key.split_once(':') else {
                return Err(Error::Storage);
            };
            let saved = loaded.save(key).ok_or(Error::Storage)?;
            if saved["shared"] == saved["updatedAt"] {
                continue;
            }
            let row = self.chats.get(id).or_else(|| viewer.chat(id));
            let name = if kind == "scratch" {
                "New conversation".into()
            } else {
                row.map(title).unwrap_or_else(|| "Deleted chat".into())
            };
            if let Some(present) = viewer.drafts.save(key) {
                if present["text"] != item["text"] {
                    self.note(ImportKind::Skipped, name);
                }
                continue;
            }
            if (kind == "chat" && row.is_none()) || saved.get("shared").is_some() {
                self.note(ImportKind::Skipped, name);
                continue;
            }
            self.note(ImportKind::Draft, name);
            self.drafts.push(item.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
