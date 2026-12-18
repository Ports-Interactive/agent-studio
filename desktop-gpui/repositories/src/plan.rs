use crate::{
    BranchChoice, ChatWorktree, Comparison, Folder, Isolation, Result, Run, moved_mentions,
    nonempty, worktree_name,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use studio_domain::{
    Chat, Fields, Fleet, Location, Properties, Scratch, Settings, iso, new_id, uuid,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub settings: Settings,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Runs {
    pub choices: Vec<Choice>,
    pub one_at_a_time: bool,
}

fn same(left: &Settings, right: &Settings) -> bool {
    left.provider == right.provider
        && left.connection_id.as_deref().unwrap_or_default()
            == right.connection_id.as_deref().unwrap_or_default()
        && left.model == right.model
        && left.reasoning == right.reasoning
        && left.flag("persistent") == right.flag("persistent")
        && left.flag("fastMode") == right.flag("fastMode")
}

impl Runs {
    pub fn new(settings: &Settings) -> Self {
        Self {
            choices: vec![Choice {
                id: new_id(),
                settings: settings.clone(),
                count: 1,
            }],
            one_at_a_time: false,
        }
    }

    pub fn json(&self) -> Value {
        json!(self)
    }

    pub fn total(&self) -> usize {
        self.choices
            .iter()
            .fold(0usize, |n, c| n.saturating_add(c.count))
    }

    pub fn add(&mut self, settings: &Settings) {
        if let Some(choice) = self
            .choices
            .iter_mut()
            .find(|c| same(&c.settings, settings))
        {
            choice.count = choice.count.saturating_add(1);
        } else {
            self.choices.push(Choice {
                id: new_id(),
                settings: settings.clone(),
                count: 1,
            });
        }
    }

    pub fn set_count(&mut self, id: &str, count: usize) {
        if count == 0 {
            self.choices.retain(|c| c.id != id);
        } else if let Some(choice) = self.choices.iter_mut().find(|c| c.id == id) {
            choice.count = count;
        }
    }
}

/// The composer state relevant to a start. Run choices stay in the current
/// window. Only BranchChoice is written into a scratch draft.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scope {
    pub draft: String,
    pub settings: Settings,
    pub folder: Option<Folder>,
    pub choice: BranchChoice,
    pub default_worktree: bool,
    pub runs: Option<Runs>,
    pub working: usize,
}

impl Scope {
    pub fn new(draft: impl Into<String>, settings: Settings) -> Self {
        Self {
            draft: draft.into(),
            settings,
            ..Self::default()
        }
    }
    pub fn with_folder(mut self, folder: Folder, preferences: &Value) -> Self {
        self.default_worktree = BranchChoice::preference(&folder.location, preferences);
        self.folder = Some(folder);
        self
    }
    pub fn with_scratch(mut self, scratch: &Scratch) -> Self {
        self.choice = BranchChoice::read(scratch);
        self
    }
    pub fn start_folder(&self) -> Option<&Folder> {
        self.folder
            .as_ref()
            .filter(|f| self.runs.is_none() && f.available)
    }
    pub fn apart(&self) -> bool {
        self.start_folder().is_some() && self.choice.worktree.unwrap_or(self.default_worktree)
    }
    pub fn location(&self) -> Option<&Location> {
        self.folder.as_ref().map(|f| &f.location)
    }
    pub fn selections(&self) -> impl Iterator<Item = &Settings> {
        self.runs
            .iter()
            .flat_map(|runs| runs.choices.iter().map(|c| &c.settings))
            .chain(self.runs.is_none().then_some(&self.settings))
    }
    /// Validate every run, including choices made before switching computers.
    pub fn validate(&self, fleet: &Fleet, ready: impl Fn(&Settings) -> Result<()>) -> Result<()> {
        self.check()?;
        for settings in self.selections() {
            fleet.validate_selection(settings, self.location())?;
            ready(settings)?;
        }
        Ok(())
    }
    pub(crate) fn check(&self) -> Result<()> {
        nonempty(&self.draft)?;
        if let Some(runs) = &self.runs {
            if runs.total() < 2 {
                return Err("Add another run.".into());
            }
            if self
                .folder
                .as_ref()
                .is_some_and(|f| !f.location.path.is_empty() && !f.local)
            {
                return Err(
                    "Compare in a project folder from Agent Studio on its computer.".into(),
                );
            }
            let mut ids = HashSet::new();
            for choice in &runs.choices {
                if choice.count == 0 || !ids.insert(&choice.id) {
                    return Err("Invalid run choice.".into());
                }
            }
        } else if (self.choice.worktree == Some(true) || self.choice.branch.is_some())
            && self
                .folder
                .as_ref()
                .is_some_and(|f| !f.available && !f.location.path.is_empty())
        {
            return Err("The folder's computer is unavailable.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Start {
    pub id: String,
    pub scope: Scope,
    pub name: String,
}

impl Start {
    pub fn new(scope: &Scope, text: &str) -> Self {
        Self {
            id: new_id(),
            scope: scope.clone(),
            name: worktree_name(text),
        }
    }
    pub fn draft(&self) -> &str {
        &self.scope.draft
    }
    pub fn status(&self) -> String {
        if self.scope.runs.is_some() {
            "Making the worktrees…".into()
        } else if self.scope.apart() {
            "Making the worktree…".into()
        } else if let Some(branch) = &self.scope.choice.branch {
            format!("Switching to {branch}…")
        } else {
            String::new()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatPlan {
    pub id: String,
    pub settings: Settings,
    pub location: Option<Location>,
    pub worktree: Option<ChatWorktree>,
    pub start: bool,
}

impl ChatPlan {
    pub fn chat(&self, now: u64) -> Chat {
        let mut chat = Chat::new(self.settings.clone(), self.location.clone(), now);
        chat.id.clone_from(&self.id);
        if let Some(tree) = &self.worktree {
            tree.write(&mut chat);
        }
        chat
    }
    pub fn move_mentions(&self, source: Option<&Location>, mentions: &mut [Value]) {
        if let (Some(from), Some(to)) = (source, &self.location)
            && from.environment_id == to.environment_id
            && !from.path.is_empty()
            && !to.path.is_empty()
            && from.path != to.path
        {
            moved_mentions(mentions, &from.path, &to.path);
        }
    }
}

/// Bind every chat and save its first message before starting the indicated runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub source: Option<Location>,
    pub chats: Vec<ChatPlan>,
    pub comparison: Option<Comparison>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Made {
    pub path: String,
    pub branch: String,
    pub base: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Snapshot {
    pub snapshot: String,
    pub worktrees: Vec<Made>,
}

impl Plan {
    pub(crate) fn single(start: &Start, tree: Option<(Made, Option<String>)>) -> Result<Self> {
        let source = start.scope.location().cloned();
        let mut location = source.clone();
        let worktree = if let Some((made, id)) = tree {
            nonempty(&made.path)?;
            nonempty(&made.branch)?;
            if let Some(id) = &id {
                uuid(id)?;
            }
            let location = location.as_mut().ok_or("Folder unavailable.")?;
            let folder = std::mem::replace(&mut location.path, made.path);
            Some(ChatWorktree {
                id,
                folder,
                branch: made.branch,
                base: made.base,
            })
        } else {
            None
        };
        Ok(Self {
            source,
            chats: vec![ChatPlan {
                id: start.id.clone(),
                settings: start.scope.settings.clone(),
                location,
                worktree,
                start: true,
            }],
            comparison: None,
        })
    }

    pub(crate) fn multiple(start: &Start, snapshot: Option<Snapshot>, now: u64) -> Result<Self> {
        let choices = start.scope.runs.as_ref().ok_or("No comparison.")?;
        let source = start.scope.location().cloned();
        let total = choices.total();
        let worktrees = if let Some(snapshot) = &snapshot {
            nonempty(&snapshot.snapshot)?;
            if snapshot.worktrees.len() != total {
                return Err("The comparison did not get all its worktrees.".into());
            }
            let mut paths = HashSet::new();
            for tree in &snapshot.worktrees {
                nonempty(&tree.branch)?;
                nonempty(&tree.path)?;
                if !paths.insert(&tree.path) {
                    return Err("The comparison needs a separate worktree for each run.".into());
                }
            }
            Some(&snapshot.worktrees)
        } else {
            None
        };
        let mut chats = vec![];
        let mut runs = vec![];
        chats
            .try_reserve(total)
            .map_err(|_| "Not enough memory for those runs.")?;
        runs.try_reserve(total)
            .map_err(|_| "Not enough memory for those runs.")?;
        for choice in &choices.choices {
            for _ in 0..choice.count {
                let n = chats.len();
                let id = new_id();
                let tree = worktrees.map(|list| &list[n]);
                let mut location = source.clone();
                if let Some(tree) = tree {
                    location
                        .as_mut()
                        .ok_or("Folder unavailable.")?
                        .path
                        .clone_from(&tree.path);
                }
                runs.push(Run {
                    conversation_id: id.clone(),
                    worktree: tree.map(|_| n),
                    branch: tree.map(|tree| tree.branch.clone()),
                    extra: Fields::new(),
                });
                chats.push(ChatPlan {
                    id,
                    settings: choice.settings.clone(),
                    location,
                    worktree: None,
                    start: !choices.one_at_a_time || n == 0,
                });
            }
        }
        let comparison = Comparison {
            id: start.id.clone(),
            created_at: iso(now),
            at: iso(now),
            location: source.clone(),
            isolation: if snapshot.is_some() {
                Isolation::Worktree
            } else {
                Isolation::Standalone
            },
            runs,
            one_at_a_time: choices.one_at_a_time,
            picked: None,
            applied: None,
            removed: None,
            extra: Fields::new(),
        };
        comparison.validate()?;
        Ok(Self {
            source,
            chats,
            comparison: Some(comparison),
        })
    }
}
