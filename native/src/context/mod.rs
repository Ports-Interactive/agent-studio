//! What an agent is given (docs/MIGRATION-2.0.md, ticket 16): its instruction files, skills, MCP servers,
//! memories, hooks and plugins, and the instructions its session recorded. Each is a list that opens
//! inside the side panel (`panel/details.rs`), over what `Reads` keeps while they show.
mod parts;
mod plugins;
mod prompt;
mod reads;
mod servers;
mod sizes;
#[cfg(test)]
mod tests;

pub use parts::trouble;
pub use reads::{List, Reads};

use crate::model::{
    HasModel,
    sources::{Inventory, Kind, Selection, Standing},
};
use gpui_kit::App;

/// How the badge of the toolbar's Model context button reads: whether instructions are cut short, and
/// why.
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub cut: bool,
    pub note: String,
}

pub fn badge(cx: &App) -> Option<Badge> {
    let model = cx.model();
    let selection = Selection::next(model.workspace.read(cx), model.next.read(cx), cx)?;
    let sources = model.sources.read(cx);
    let warnings = sizes::shown(sources.measured(&selection)?, &selection, cx);
    let cut = warnings.iter().any(|warning| warning.cut.is_some());
    let note = if cut {
        "Instruction files cut"
    } else {
        "Large instruction files"
    };
    (!warnings.is_empty()).then(|| Badge {
        cut,
        note: note.into(),
    })
}

/// About how many tokens the instruction files and memories of an inventory take, those the agent reads
/// only as it needs them left out.
pub fn tokens_of(inventory: &Inventory) -> f64 {
    let loaded = inventory.entries.iter().filter(|entry| {
        matches!(entry.kind, Kind::Instructions | Kind::Memories)
            && entry.scoped != Some(true)
            && matches!(entry.status, Standing::Discovered | Standing::Reported)
    });
    loaded.map(|entry| sizes::tokens(entry.chars.unwrap_or(0))).sum()
}

/// Shows what the agent of the chat the window shows is given.
pub fn open(cx: &mut App) {
    if let Some(chat) = cx.model().nav.read(cx).chat().cloned() {
        crate::panel::show_details(&chat, cx);
    }
}

/// Whether a reply of the chat runs.
fn is_running(chat: Option<&str>, cx: &App) -> bool {
    let row = chat.and_then(|chat| cx.model().workspace.read(cx).row(chat));
    row.is_some_and(|row| row.running().is_some())
}
