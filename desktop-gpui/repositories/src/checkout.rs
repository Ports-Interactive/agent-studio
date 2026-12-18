use crate::{Result, nonempty, response};
use icu_normalizer::DecomposingNormalizer;
use icu_properties::{CodePointMapData, props::GeneralCategory};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{borrow::Cow, sync::Arc};
use studio_domain::{Chat, Fleet, Location, Properties, Role, Scratch, uuid};

pub fn location_key(location: &Location) -> String {
    format!(
        "{}/{}/{}/{}",
        location.computer_id,
        location.target(),
        location.environment_id,
        location.path
    )
}

pub fn execution_host<'a>(fleet: &'a Fleet, environment: &'a str) -> &'a str {
    fleet
        .environment(environment)
        .map(|env| env.string("discoveredOn"))
        .filter(|id| !id.is_empty())
        .unwrap_or(environment)
}

/// A folder command routes to its owner, even when the account runs on
/// Windows and its project is in WSL. The command keeps the distribution id.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub location: Location,
    pub key: String,
    pub host: String,
    pub local: bool,
    pub available: bool,
}

impl Folder {
    pub fn from_fleet(
        fleet: &Fleet,
        location: &Location,
        installation: Option<&str>,
        repositories: impl FnOnce(&str) -> bool,
    ) -> Result<Self> {
        let env = fleet
            .environment(&location.environment_id)
            .ok_or("Folder unavailable.")?;
        let execution = fleet
            .environment(location.target())
            .ok_or("Computer unavailable.")?;
        let host = execution_host(fleet, &env.id);
        if env.computer_id != location.computer_id
            || execution.computer_id != env.computer_id
            || (env.id != execution.id
                && !(env.platform == "wsl"
                    && execution.platform == "windows"
                    && host == execution.id))
            || fleet
                .environment(host)
                .is_none_or(|owner| owner.computer_id != location.computer_id)
        {
            return Err("Choose a folder on this computer.".into());
        }
        let local = Some(host) == installation;
        Ok(Self {
            key: location_key(location),
            location: location.clone(),
            local,
            available: !location.path.is_empty() && (local || repositories(host)),
            host: host.to_owned(),
        })
    }

    pub fn working<'a>(&self, chats: impl IntoIterator<Item = &'a Chat>) -> usize {
        chats
            .into_iter()
            .filter(|chat| {
                chat.location.as_ref().is_some_and(|location| {
                    location.environment_id == self.location.environment_id
                        && location.computer_id == self.location.computer_id
                        && location.path == self.location.path
                        && location.target() == self.location.target()
                }) && chat.running().is_some()
            })
            .count()
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct BranchChoice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<bool>,
}

impl BranchChoice {
    pub fn read(scratch: &Scratch) -> Self {
        Self {
            branch: scratch
                .extra
                .get("branch")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from),
            worktree: scratch.extra.get("worktree").and_then(Value::as_bool),
        }
    }

    pub fn json(&self) -> Value {
        json!(self)
    }

    pub fn write(&self, scratch: &mut Scratch) {
        scratch.extra.remove("branch");
        scratch.extra.remove("worktree");
        if let Some(name) = &self.branch {
            scratch.extra.insert("branch".into(), json!(name));
        }
        if let Some(apart) = self.worktree {
            scratch.extra.insert("worktree".into(), json!(apart));
        }
    }

    pub fn preference(location: &Location, preferences: &Value) -> bool {
        let key = location_key(location);
        preferences["worktreeFolders"]
            .as_array()
            .is_some_and(|folders| folders.iter().any(|entry| entry == &key))
    }

    pub fn remember(&self, location: &Location, preferences: &mut Value) {
        let Some(worktree) = self.worktree else {
            return;
        };
        let key = location_key(location);
        let mut folders = preferences
            .get_mut("worktreeFolders")
            .and_then(Value::as_array_mut)
            .map(std::mem::take)
            .unwrap_or_default();
        folders.retain(|entry| entry != &key);
        if worktree {
            folders.push(Value::String(key));
        }
        preferences["worktreeFolders"] = Value::Array(folders);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

impl Branch {
    pub fn note<'a>(&'a self, repository: &Repository) -> &'a str {
        if repository.current.as_deref() == Some(&self.name) {
            "Current"
        } else if self.worktree.is_some() {
            "Worktree"
        } else {
            self.remote.as_deref().unwrap_or_default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub repository: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    pub branches: Vec<Branch>,
}

impl Repository {
    pub fn read(value: Value) -> Result<Self> {
        let mut repo: Self = response(value)?;
        for name in [&repo.current, &repo.commit, &repo.default]
            .into_iter()
            .flatten()
        {
            nonempty(name)?;
        }
        for branch in &repo.branches {
            nonempty(&branch.name)?;
            if let Some(path) = &branch.worktree {
                nonempty(path)?;
            }
        }
        // Stable partitioning retains the host's recency order.
        repo.branches.sort_by_key(|branch| {
            if Some(&branch.name) == repo.current.as_ref() {
                0
            } else if Some(&branch.name) == repo.default.as_ref() {
                1
            } else {
                2
            }
        });
        Ok(repo)
    }

    pub fn find(&self, choice: &BranchChoice) -> Option<&Branch> {
        let name = choice.branch.as_ref()?;
        self.branches.iter().find(|branch| &branch.name == name)
    }

    pub fn starting(&self, choice: &BranchChoice) -> Option<&str> {
        self.find(choice)
            .map(|b| b.name.as_str())
            .or(self.current.as_deref())
    }

    pub fn tip(&self, choice: &BranchChoice, apart: bool) -> String {
        let branch = self.starting(choice);
        let reference = branch.or(self.commit.as_deref()).unwrap_or_default();
        if apart {
            format!("Worktree from {reference}")
        } else if branch.is_some() {
            format!("Branch · {reference}")
        } else {
            format!("Commit · {reference}")
        }
    }

    pub fn json(&self) -> Value {
        json!(self)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatWorktree {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub folder: String,
    pub branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

impl ChatWorktree {
    pub fn read(chat: &Chat) -> Option<Self> {
        let tree: Self = response(chat.get("worktree").clone()).ok()?;
        if let Some(id) = &tree.id {
            uuid(id).ok()?;
        }
        nonempty(&tree.folder).ok()?;
        nonempty(&tree.branch).ok()?;
        Some(tree)
    }

    pub fn json(&self) -> Value {
        json!(self)
    }

    pub fn write(&self, chat: &mut Chat) {
        chat.extra.insert("worktree".into(), self.json());
    }

    pub fn shared_by(&self, chat: &Chat) -> bool {
        self.id
            .as_deref()
            .is_some_and(|id| chat.get("worktree")["id"] == id)
    }
}

/// Sidebar grouping and the next new chat use the source folder. Execution
/// and continuation always use the original location saved with this chat.
pub fn project_location(chat: &Chat) -> Option<Cow<'_, Location>> {
    let location = chat.location.as_ref()?;
    let Some(folder) = chat.get("worktree")["folder"]
        .as_str()
        .filter(|p| !p.is_empty())
    else {
        return Some(Cow::Borrowed(location));
    };
    Some(Cow::Owned(Location {
        path: folder.to_string(),
        ..location.clone()
    }))
}

/// Called after releasing the CLI. A live prompt cache would let idle
/// compaction recreate the worktree just removed.
pub fn clear_prompt_cache(chat: &mut Chat) -> bool {
    let Some(message) = chat
        .messages
        .iter_mut()
        .rev()
        .find(|msg| msg.role == Role::Assistant)
    else {
        return false;
    };
    if message.get("usage").get("cache").is_none() {
        return false;
    }
    Arc::make_mut(message)
        .extra
        .get_mut("usage")
        .and_then(Value::as_object_mut)
        .and_then(|usage| usage.remove("cache"))
        .is_some()
}

/// File mentions are rooted at the copy of the selected folder. Other mentions
/// and adjacent names such as app-extra stay untouched.
pub fn moved_mentions(mentions: &mut [Value], from: &str, to: &str) {
    let windows = from.starts_with(r"\\")
        || (from.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && from.as_bytes().get(1) == Some(&b':'));
    let folder = from.trim_end_matches(['/', '\\']);
    let destination = to.trim_end_matches(['/', '\\']);
    let normalized = |path: &str| path.replace('\\', "/").to_lowercase();
    let key = windows.then(|| (normalized(folder), folder.matches(['/', '\\']).count()));
    for mention in mentions {
        if mention["kind"] != "file" {
            continue;
        }
        let Some(path) = mention["path"].as_str() else {
            continue;
        };
        let rest = if let Some((ref key, depth)) = key {
            let Some((end, _)) = path
                .char_indices()
                .filter(|(_, ch)| matches!(ch, '/' | '\\'))
                .nth(depth)
                .filter(|(at, _)| normalized(&path[..*at]) == *key)
            else {
                continue;
            };
            &path[end..]
        } else if let Some(suffix) = path
            .strip_prefix(folder)
            .filter(|suffix| suffix.starts_with('/'))
        {
            suffix
        } else {
            continue;
        };
        mention["path"] = Value::String(format!("{destination}{rest}"));
    }
}

/// This is the 1.x branch/directory slug. It never shortens the prompt.
pub fn worktree_name(text: &str) -> String {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let mut slug = String::new();
    let mut word = String::new();
    let chars = DecomposingNormalizer::new_nfkd()
        .normalize_iter(text.chars())
        .filter(|c| {
            !matches!(
                categories.get(*c),
                GeneralCategory::NonspacingMark
                    | GeneralCategory::EnclosingMark
                    | GeneralCategory::SpacingMark
            )
        })
        .flat_map(char::to_lowercase)
        .chain(std::iter::once(' '));
    for c in chars {
        if c.is_ascii_alphanumeric() {
            if slug.len() + word.len() + usize::from(!slug.is_empty()) == 30 {
                if slug.is_empty() {
                    return word;
                }
                break;
            }
            word.push(c);
        } else if !word.is_empty() {
            if !slug.is_empty() {
                slug.push('-')
            }
            slug.push_str(&word);
            if slug.len() >= 29 {
                break;
            }
            word.clear();
        }
    }
    if slug.is_empty() { "chat".into() } else { slug }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Held {
    pub files: u64,
    pub commits: u64,
    pub kept: bool,
}

impl Held {
    pub fn lost_work(&self) -> String {
        let mut parts = vec![];
        if self.files > 0 {
            parts.push(format!(
                "{} uncommitted file{}",
                self.files,
                if self.files == 1 { "" } else { "s" }
            ));
        }
        if self.commits > 0 {
            parts.push(format!(
                "{} commit{} on no branch",
                self.commits,
                if self.commits == 1 { "" } else { "s" }
            ));
        }
        parts.join(" and ")
    }
    pub fn dirty(&self) -> bool {
        self.files > 0 || self.commits > 0
    }
}
