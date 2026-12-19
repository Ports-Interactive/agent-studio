//! Compose only the edits recorded in the reply. Reported paths are labels,
//! never filesystem inputs. Large coordinates stay sparse even on wasm32.
mod combine;
mod index;
pub(super) use index::{Block as IndexBlock, Indexed};

use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    sync::LazyLock,
};
use studio_domain::{Message, Properties, Role};
use studio_usage::{file_change_base, relative_file_path};

pub(super) const UNAVAILABLE: &str = "A complete diff was not recorded for this file.";
const DISCONTINUOUS: &str =
    "These edits do not form a continuous diff. Review the individual responses.";
pub(super) const NO_NEWLINE: &str = "\\ No newline at end of file";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
#[cfg_attr(test, serde(rename_all = "lowercase"))]
pub(super) enum Kind {
    Added,
    Deleted,
    Modified,
    Renamed,
}
impl Kind {
    pub(super) fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "added" => Self::Added,
            "deleted" => Self::Deleted,
            "modified" => Self::Modified,
            "renamed" => Self::Renamed,
            _ => return None,
        })
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Deleted => "Deleted",
            Self::Modified => "Edited",
            Self::Renamed => "Renamed",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Hunk {
    pub old_start: u64,
    pub old_lines: u64,
    pub new_start: u64,
    pub new_lines: u64,
    pub lines: Vec<String>,
}

#[derive(Debug)]
#[cfg_attr(test, derive(serde::Serialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
pub(super) struct File {
    pub path: String,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub previous_path: Option<String>,
    pub kind: Kind,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub hunks: Option<Indexed>,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub added: Option<u64>,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub removed: Option<u64>,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub unavailable: Option<&'static str>,
}

#[derive(Debug, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct Summary {
    pub files: Vec<File>,
    pub limited: bool,
    pub recorded: bool,
}
impl Summary {
    pub fn totals(&self) -> (u64, u64) {
        let mut counts = (0, 0);
        for file in &self.files {
            if file.kind != Kind::Added {
                counts.0 += file.added.unwrap_or(0);
                counts.1 += file.removed.unwrap_or(0);
            }
        }
        counts
    }
}
#[derive(Debug, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct Changes {
    pub files: Summary,
    pub memory: Summary,
}

static MEMORY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)^((?:.*?/)?(?:projects/(?:-|[a-z]--)[a-z0-9-]*/memory|(?:\.claude|profiles/claude/[^/]+)/agent-memory(?:-local)?|(?:\.codex|profiles/codex/[^/]+)/memories))/",
).unwrap()
});
fn memory_relative(path: &str) -> Option<&str> {
    Some(&path[MEMORY.find(path)?.end()..])
}

fn is_memory(path: &str) -> bool {
    let path = relative_file_path(path, None);
    let name = path.rsplit('/').next().unwrap_or_default();
    name.eq_ignore_ascii_case("claude.md")
        || name.eq_ignore_ascii_case("claude.local.md")
        || memory_relative(&path).is_some()
}
pub(super) fn label(path: &str, base: Option<&str>) -> String {
    let normal = relative_file_path(path, None);
    memory_relative(&normal)
        .map(str::to_owned)
        .unwrap_or_else(|| relative_file_path(path, base))
}
pub(super) fn key(path: &str) -> String {
    let normalized = relative_file_path(path, None);
    if normalized.starts_with("//")
        || (normalized
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && normalized.as_bytes().get(1..3) == Some(b":/"))
    {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

impl Changes {
    pub fn base(&self, folder: Option<&str>) -> Option<String> {
        let paths = self
            .files
            .files
            .iter()
            .chain(&self.memory.files)
            .filter(|file| memory_relative(&relative_file_path(&file.path, None)).is_none())
            .flat_map(|file| file.previous_path.iter().chain(std::iter::once(&file.path)))
            .collect::<Vec<_>>();
        file_change_base(&paths, folder)
    }
    pub fn for_scope(&self, memory: bool) -> &Summary {
        if memory { &self.memory } else { &self.files }
    }
}

#[derive(Clone, Copy)]
struct Patch<'a> {
    path: &'a str,
    previous: Option<&'a str>,
    kind: Kind,
    hunks: Option<&'a [Value]>,
}
fn valid(path: &str) -> bool {
    !path.is_empty() && !path.chars().any(|ch| ch <= '\x1f' || ch == '\x7f')
}
impl<'a> Patch<'a> {
    fn recorded(file: &'a Value) -> Option<Self> {
        let path = file["path"].as_str().filter(|p| valid(p))?;
        let previous = file["previousPath"].as_str().filter(|p| valid(p));
        let kind = file["kind"].as_str().and_then(Kind::parse);
        let partial = kind.is_none() || (file.get("previousPath").is_some() && previous.is_none());
        Some(Self {
            path,
            previous,
            kind: kind.unwrap_or(Kind::Modified),
            hunks: if partial {
                None
            } else {
                file["hunks"].as_array().map(Vec::as_slice)
            },
        })
    }
}

#[derive(Default)]
struct Chains<'a> {
    by_path: BTreeMap<String, Vec<Patch<'a>>>,
    limited: bool,
    recorded: bool,
}
impl<'a> Chains<'a> {
    fn add(&mut self, mut patch: Patch<'a>) {
        let old = key(patch.previous.unwrap_or(patch.path));
        let destination = key(patch.path);
        let mut chain = self.by_path.remove(&old).unwrap_or_default();
        if old != destination && self.by_path.contains_key(&destination) {
            // An ambiguous rename cannot inherit another file's baseline.
            patch.hunks = None;
        }
        chain.push(patch);
        self.by_path.insert(destination, chain);
    }
    fn legacy(&mut self, path: &'a str) {
        if valid(path) {
            self.add(Patch {
                path,
                previous: None,
                kind: Kind::Modified,
                hunks: None,
            });
        }
    }
    fn message(&mut self, message: &'a Message) {
        if message.role != Role::Assistant {
            return;
        }
        let changes = message.get("fileChanges");
        if changes.is_object() {
            self.recorded = true;
            self.limited |= changes["limited"] == true;
            let mut seen = HashSet::new();
            let mut duplicate = HashSet::new();
            let edits = changes["edits"].as_array().map_or(&[][..], Vec::as_slice);
            for edit in edits {
                let id = edit["id"].as_str().unwrap_or_default();
                if id.is_empty() || !seen.insert(id) {
                    duplicate.insert(id);
                }
            }
            for edit in edits {
                let id = edit["id"].as_str().unwrap_or_default();
                for mut patch in edit["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Patch::recorded)
                {
                    if duplicate.contains(id) {
                        patch.hunks = None;
                    }
                    self.add(patch);
                }
            }
        } else {
            // Legacy activity can name a file, never reconstruct its contents.
            for tool in message
                .blocks
                .iter()
                .filter_map(|b| b.tool())
                .filter(|t| t["operation"] == "edit" && t["status"] == "complete")
            {
                if let Some(path) = tool["path"].as_str() {
                    self.legacy(path);
                }
                for fact in tool["facts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|f| f["label"] == "Files")
                {
                    for path in fact["value"].as_str().unwrap_or_default().split('\n') {
                        self.legacy(path);
                    }
                }
            }
        }
    }
    fn finish(self) -> Changes {
        let blank = || Summary {
            files: Vec::new(),
            limited: self.limited,
            recorded: self.recorded,
        };
        let mut result = Changes {
            files: blank(),
            memory: blank(),
        };
        for chain in self.by_path.into_values() {
            let Some(file) = combine::chain(&chain) else {
                continue;
            };
            if is_memory(&file.path) {
                result.memory.files.push(file);
            } else {
                result.files.files.push(file);
            }
        }
        result
    }
}

pub(super) fn summarize<'a>(messages: impl IntoIterator<Item = &'a Message>) -> Changes {
    let mut chains = Chains::default();
    for message in messages {
        chains.message(message);
    }
    chains.finish()
}
