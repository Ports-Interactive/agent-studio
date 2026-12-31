//! What the core tells of the worktrees of this computer's chats (its worktrees/tending.rs), and the words for
//! it.
use crate::{format, kit::many};
use gpui_kit::SharedString;
use serde::Deserialize;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Overview {
    /// How much stays free on their disks, in GB, and how many days free ones stay.
    pub keep_free: u64,
    pub days: u64,
    /// The user agreed to a first clean-up, since which they go by themselves.
    pub agreed: bool,
    /// All of them were read since the app began, so that it is known what a clean-up takes.
    pub has_read: bool,
    /// A clean-up goes on.
    pub cleans: bool,
    /// Why none of them is taken or removed by itself now.
    #[serde(default)]
    pub stuck: Option<SharedString>,
    /// Each line of one has what it does told by its project.
    pub projects: Vec<Arc<Project>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Project {
    pub environment_id: SharedString,
    /// Its own git folder, which names it to the core.
    pub repository: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub distribution: Option<SharedString>,
    #[serde(default)]
    pub folder: Option<SharedString>,
    /// Its chats have worktrees by turns.
    pub reuses: bool,
    pub worktrees: Vec<Tree>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum State {
    Used,
    Closed,
    Holds,
    Finished,
    Free,
    /// A new chat begins in it that was not sent yet.
    Next,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tree {
    /// What names it, as one chats have by turns and as a chat's.
    #[serde(default)]
    pub slot: Option<SharedString>,
    #[serde(default)]
    pub id: Option<SharedString>,
    #[serde(default)]
    pub number: Option<u32>,
    pub path: SharedString,
    #[serde(default)]
    pub branch: Option<SharedString>,
    pub state: State,
    pub kept: bool,
    /// A clean-up takes it.
    pub goes: bool,
    pub chats: Vec<SharedString>,
    #[serde(default)]
    pub since: Option<i64>,
    #[serde(default)]
    pub after: Option<SharedString>,
    #[serde(flatten)]
    pub holds: Holds,
    /// What it takes, and what of that stays with its chat, once that is known.
    #[serde(default)]
    pub bytes: Option<u64>,
    #[serde(default)]
    pub own: Option<u64>,
}

/// What of somebody's work is in a worktree alone, or that nobody can tell.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Holds {
    files: usize,
    commits: usize,
    /// Something is begun there beside these.
    #[serde(default)]
    begun: bool,
    /// A submodule was brought there, which may hold anything.
    #[serde(default)]
    submodules: bool,
    /// Git cannot tell what it holds.
    broken: bool,
}

impl Holds {
    fn is_none(&self) -> bool {
        self.files == 0 && self.commits == 0 && !self.begun && !self.submodules && !self.broken
    }

    pub fn says(&self) -> String {
        let files = (self.files > 0).then(|| many(self.files, "file", "files"));
        let commits = (self.commits > 0).then(|| many(self.commits, "commit", "commits"));
        match (files, commits) {
            (Some(files), Some(commits)) => format!("{files} not committed, {commits} not pushed"),
            (Some(files), None) => format!("{files} not committed"),
            (None, Some(commits)) => format!("{commits} not pushed"),
            (None, None) if self.broken => "Git cannot read it".into(),
            (None, None) if self.submodules && !self.begun => "It has a submodule".into(),
            (None, None) => "Its work is not finished".into(),
        }
    }
}

/// How long something rests: 29m, 3h, 4d.
pub(super) fn rests(ms: i64) -> String {
    let minutes = ms.max(0) / 60_000;
    match minutes {
        ..60 => format!("{}m", minutes.max(1)),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

impl Tree {
    /// What a clean-up frees with it.
    pub fn frees(&self) -> u64 {
        let own = self.own.unwrap_or_default();
        self.bytes.unwrap_or_default().saturating_sub(own)
    }

    /// Whether no chat works in it, nor did since it was left. One may by its own folder, which its user chose for
    /// it by hand.
    pub fn is_free(&self) -> bool {
        self.id.is_none() && self.chats.is_empty()
    }

    /// What of its work is there alone, if that is known.
    pub fn holds(&self) -> Option<String> {
        // One that is kept is told of as such also where it holds nothing.
        let is_told = self.state == State::Holds && !(self.holds.is_none() && self.kept);
        is_told.then(|| self.holds.says())
    }
}

impl Project {
    /// Whether the one `slot` names is one of its.
    pub fn has(&self, slot: &SharedString) -> bool {
        let mut slots = self.worktrees.iter().filter_map(|tree| tree.slot.as_ref());
        slots.any(|own| own == slot)
    }

    pub fn key(&self) -> SharedString {
        format!("{}/{}", self.environment_id, self.repository).into()
    }

    /// Those a clean-up takes.
    pub fn finished(&self) -> impl Iterator<Item = &Tree> {
        self.worktrees.iter().filter(|tree| tree.goes)
    }

    /// How many there are, how many of them are free or finished, and what they take.
    pub fn in_short(&self) -> String {
        let count = self.worktrees.len();
        if count == 0 {
            return "No worktrees".into();
        }
        let mut said = vec![many(count, "worktree", "worktrees")];
        let free = self
            .worktrees
            .iter()
            .filter(|tree| tree.state == State::Free);
        match (self.reuses, free.count(), self.finished().count()) {
            (true, 0, _) => said.push("none free".into()),
            (true, free, _) => said.push(format!("{free} free")),
            (_, _, 0) => {}
            (.., finished) => said.push(format!("{finished} finished")),
        }
        let sizes = self.worktrees.iter().filter_map(|tree| tree.bytes);
        let bytes: u64 = sizes.sum();
        if bytes > 0 {
            said.push(format::bytes(bytes));
        }
        if let Some(distribution) = &self.distribution {
            said.push(distribution.to_string());
        }
        said.join(", ")
    }
}

impl Overview {
    pub fn is_reused(&self) -> bool {
        self.projects.iter().any(|project| project.reuses)
    }

    /// How many a clean-up takes, and what that frees.
    pub fn finished(&self) -> (usize, u64) {
        let all = self.projects.iter().flat_map(|own| own.finished());
        all.fold((0, 0), |(count, bytes), tree| {
            (count + 1, bytes + tree.frees())
        })
    }

    /// Those, as the core knows them.
    pub fn named(&self) -> Vec<&SharedString> {
        let all = self.projects.iter().flat_map(|own| own.finished());
        all.filter_map(|tree| tree.id.as_ref().or(tree.slot.as_ref()))
            .collect()
    }

    /// What of their chats' own stays with them, and with how many.
    pub fn stays(&self) -> (usize, u64) {
        let all = self.projects.iter().flat_map(|own| own.finished());
        let own = all.filter_map(|tree| tree.own.filter(|own| *own > 0));
        own.fold((0, 0), |(count, bytes), own| (count + 1, bytes + own))
    }
}
