//! What this device keeps of the repositories its chats work in: how each was read last, by its folder. The branch of a
//! chat and of a new one stands from the first frame after a start, where it came once Git had answered, on another
//! computer or in WSL some moments later. Never synced, and forgotten for folders no chat works in any more.
use super::repository::Repository;
use crate::model::{HasModel, Location};
use gpui_kit::App;
use std::collections::{BTreeMap, HashSet};

pub const KEPT: &str = "agent-studio.repositories";

type Kept = BTreeMap<String, Repository>;

/// How the folder of this `key` was read last, before this start too.
pub fn last(key: &str, cx: &App) -> Option<Repository> {
    let mut kept = cx.model().device.read(cx).read::<Kept>(KEPT)?;
    kept.remove(key)
}

/// Keeps `read` for the next start, as what `folder` is.
pub fn keep(folder: &Location, read: &Repository, cx: &mut App) {
    let model = cx.model().clone();
    let key = folder.key();
    let mut kept: Kept = model.device.read(cx).read(KEPT).unwrap_or_default();
    if kept.get(&key) == Some(read) {
        return;
    }
    let rows = model.workspace.read(cx).rows();
    let used: HashSet<String> = rows
        .filter_map(|row| Some(row.location.as_ref()?.key()))
        .collect();
    kept.retain(|key, _| used.contains(key));
    kept.insert(key, read.clone());
    model
        .device
        .update(cx, |device, cx| device.write(KEPT, &kept, cx));
}
