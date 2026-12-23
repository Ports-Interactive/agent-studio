//! What an agent is given (docs/MIGRATION-2.0.md, ticket 16): the model context, its instruction files,
//! plugins and MCP servers.
mod entries;
mod inspector;
mod parts;
mod plugins;
mod prompt;
mod servers;
mod sizes;
#[cfg(test)]
mod tests;

use crate::model::{HasModel, sources::Selection};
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

/// Opens the model context of the chat the window shows.
pub fn open(cx: &mut App) {
    inspector::open(cx);
}
