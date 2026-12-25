//! What opens beside the chat (docs/MIGRATION-2.0.md, ticket 11): an artifact, a claude.ai page, a
//! sub-agent's work. Each chat keeps its own open, docked beside it as a card where the window has
//! the room (row.rs), and in a drawer over it or large over the window otherwise (`ui::sheet`).
//!
//! What a chat shows is held for the app's life (side_panels.rs, by the rules of sides.rs), and so is
//! what draws it (artifact.rs, page.rs, file.rs, subagent.rs): a chat shown again has it as its reader
//! left it. What its replies open by themselves is in reports.rs, by the rules of opens.rs, and the
//! cards that open it in a reply are in cards.rs.
mod artifact;
mod cards;
mod file;
mod found;
mod frame;
mod opens;
mod page;
mod reports;
mod row;
mod side_panels;
mod sides;
mod subagent;
#[cfg(test)]
mod tests;

pub use cards::{Made, artifact_card, card, cards, writing_card};
pub use row::{Panels, beside};

use crate::model::PublishedArtifact;
#[cfg(any(feature = "pictures", feature = "checks"))]
use crate::web::WebPage;
#[cfg(any(feature = "pictures", feature = "checks"))]
use gpui_kit::Entity;
use gpui_kit::{App, SharedString};
use side_panels::SidePanels;
use sides::Mode;

/// Something that opens beside a chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Beside {
    /// A sub-agent's work, of the call of a message that runs or ran it.
    Subagent {
        message: SharedString,
        agent: SharedString,
    },
    /// A page a reply showed, by its id, or one of its answer's own code blocks.
    Artifact {
        message: SharedString,
        id: SharedString,
    },
    /// A visual of a reply, by its id.
    Visual {
        message: SharedString,
        id: SharedString,
    },
    /// An artifact on claude.ai.
    Page {
        message: SharedString,
        page: PublishedArtifact,
    },
    /// A file a reply showed: the group it came in, and its place there.
    File {
        message: SharedString,
        group: SharedString,
        place: usize,
    },
}

/// Opens `what` beside the chat `chat`.
pub fn open(chat: &SharedString, what: Beside, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.open(chat, what, Mode::Panel, cx));
}

/// Opens `what` large over the window, from where the reader can have it beside the chat. A sub-agent
/// has no such place, and opens beside it.
pub fn open_large(chat: &SharedString, what: Beside, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.open(chat, what, Mode::Large, cx));
}

/// Closes the sub-agent open beside the chat `chat`, as its × does.
#[cfg(any(test, feature = "checks"))]
pub fn close(chat: &SharedString, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.close_subagent(chat, cx));
}

/// Whether `what` is what the chat `chat` has open.
pub fn is_open(chat: &str, what: &Beside, cx: &App) -> bool {
    let sides = SidePanels::get(cx);
    sides.is_some_and(|sides| sides.read(cx).is_open(chat, what, cx))
}

/// Whether a panel is docked beside the chat `chat` now, which has less room at its sides then.
pub fn docked(chat: &str, cx: &App) -> bool {
    let sides = SidePanels::get(cx);
    sides.is_some_and(|sides| sides.read(cx).is_docked(chat, cx))
}

/// The chat `chat` was rewound, or its rewind taken back: its artifact closes as it changes.
pub fn rewound(chat: &SharedString, cx: &mut App) {
    let sides = SidePanels::of(cx);
    sides.update(cx, |sides, cx| sides.rewound(chat, cx));
}

/// The page shown beside the chat of the window, or over it.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn page_beside(cx: &App) -> Option<Entity<WebPage>> {
    SidePanels::get(cx)?.read(cx).page(cx)
}

/// Begins again with nothing open, over the app a picture stages.
#[cfg(any(test, feature = "pictures", feature = "checks"))]
pub fn begin(cx: &mut App) {
    SidePanels::begin(cx);
}
