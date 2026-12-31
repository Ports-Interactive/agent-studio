//! What this device keeps of the repositories its chats work in: how each was read last, by its folder. The branch of a
//! chat and of a new one stands from the first frame after a start, where it came once Git had answered, on another
//! computer or in WSL some moments later. Never synced, and forgotten for folders no chat works in any more.
use super::repository::Repository;
use crate::model::{HasModel, Location};
use gpui_kit::{App, BorrowAppContext as _, Global};
use std::collections::{BTreeMap, HashSet};

pub const KEPT: &str = "agent-studio.repositories";

/// All of them, by their folders, read from the device once.
#[derive(Default)]
struct Kept(BTreeMap<String, Repository>);

impl Global for Kept {}

/// Does `with` with all that is kept.
fn all<R>(cx: &mut App, with: impl FnOnce(&mut BTreeMap<String, Repository>) -> R) -> R {
    if !cx.has_global::<Kept>() {
        let kept = cx.model().device.read(cx).read(KEPT);
        cx.set_global(Kept(kept.unwrap_or_default()));
    }
    cx.update_global(|kept: &mut Kept, _| with(&mut kept.0))
}

/// How the folder of this `key` was read last, before this start too.
pub fn last(key: &str, cx: &mut App) -> Option<Repository> {
    all(cx, |kept| kept.get(key).cloned())
}

/// Keeps `read` for the next start, as what `folder` is. Of its branches only those that show before it is read again
/// are kept: a repository has hundreds of them, and there is a folder for each worktree of it.
pub fn keep(folder: &Location, read: &Repository, cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let last = workspace.settings().preferences.last_branch(folder);
    let last = last.map(|last| last.branch);
    let shows = [&read.current, &read.default, &last];
    let shows = |name| shows.iter().any(|own| own.as_ref() == Some(name));
    let branches = read.branches.iter().filter(|own| shows(&own.name));
    let read = Repository {
        repository: read.repository,
        current: read.current.clone(),
        commit: read.commit.clone(),
        default: read.default.clone(),
        branches: branches.cloned().collect(),
        apart: read.apart.clone(),
    };
    let key = folder.key();
    if last_is(&key, &read, cx) {
        return;
    }
    let rows = model.workspace.read(cx).rows();
    let used: HashSet<String> = rows
        .filter_map(|row| Some(row.location.as_ref()?.key()))
        .collect();
    let kept = all(cx, |kept| {
        kept.retain(|key, _| used.contains(key));
        kept.insert(key, read);
        serde_json::to_string(kept).ok()
    });
    model
        .device
        .update(cx, |device, cx| device.set(KEPT, kept, cx));
}

fn last_is(key: &str, read: &Repository, cx: &mut App) -> bool {
    all(cx, |kept| kept.get(key) == Some(read))
}
