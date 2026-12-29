//! What stops the chats of a computer from outside, and what their user does about it (asked for on
//! 2026-12-28, after a restart of the computer, and picked as 1E, 2B and 3C of the ways drawn for it;
//! docs/BACKGROUND.md, After a restart): the card at the end of a chat that a stop cut off, which has it
//! go on from there, alone or with all the others (`cut_off`); the card below a command that waits for
//! PowerShell, which does not start (`powershell`); and the restart of the computer, before which every
//! chat saves where it stands (`restart`, `dialog`).
//!
//! The rules are the core's (its cut_off.rs, powershell.rs and restart.rs): the window shows what it
//! tells (`model::computer`) and asks it for each step.
mod cut_off;
mod dialog;
mod powershell;
mod restart;
#[cfg(test)]
mod tests;

pub use cut_off::{answers, asks_again, card, go_on, go_on_from_row, was_doing};
pub use powershell::{HANGS, STARTS, acts_of, pieces, stop_waiting};
pub use restart::{Restart, State, ask_to_restart, coming, restart, says};

use crate::model::HasModel;
use gpui_kit::{App, SharedString};

/// What the window says of something that went wrong.
fn tell(says: impl Into<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.tell(says, cx));
}
