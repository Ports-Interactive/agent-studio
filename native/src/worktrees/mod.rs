//! Where a chat works (docs/promises/worktrees.md): the branch a new one starts from, a git
//! worktree of its own, and switching or removing them. The computer that has the folder does the
//! work, in the core's worktrees.rs, here or through the relay.
//!
//! The message box calls `starts` for what stands under it, `branches` for their menu, `preparing` for
//! its line while something is prepared, and `prepare` before a new chat's first message goes. The head
//! of a chat has the `chip` of its branch. The lists call `removable` and `ask_to_remove` for a chat's
//! menu, and `held_by` and `deleting` as one is deleted.
pub mod kept;
mod of_chat;
mod removal;
mod repository;
mod starts;
mod switch;
#[cfg(test)]
mod tests;
mod tool;

pub use of_chat::{chip, keep};
pub use repository::{Held, moved_mentions};
pub use starts::{Prepared, Preparing};
pub use tool::{apart, begin_in, branches, choose_apart, has_branches, look_again, starts};

use crate::model::Place;
use gpui_kit::{App, SharedString, Task};
use starts::Starts;

/// Whether the branch `place` shows is read for the first time, which is asked for: it is known from then on.
pub fn awaits(place: &Place, cx: &mut App) -> bool {
    match place {
        Place::NewChat => Starts::of(cx).read(cx).awaits(cx),
        Place::Chat(id) => of_chat::awaits(id, cx),
        _ => false,
    }
}

/// Prepares where the chat the window shows starts, as its composer shows, before the first message
/// `text` goes: its worktree is made, or its folder put on the branch chosen. Answers where it then
/// starts, none when the user turned back, or why it could not, which keeps what is written. A chat
/// that needs nothing prepared answers at once with its own folder.
///
/// The user may leave the chat meanwhile: it then starts out of sight, with the draft it was asked
/// for, and a failure is told atop the window ("A new chat could not start: …").
pub fn prepare(text: &str, cx: &mut App) -> Task<Result<Option<Prepared>, String>> {
    let starts = Starts::of(cx);
    starts.update(cx, |starts, cx| starts.prepare(text, cx))
}

/// New worktrees go to another folder from now on, which their computer tells with each repository.
pub fn moved(cx: &mut App) {
    let starts = Starts::of(cx);
    starts.update(cx, |starts, cx| starts.forget_places(cx));
}

/// What is being prepared for the new chat the window shows. Until it is over, that chat's text,
/// tools, folder and send button wait.
pub fn preparing(cx: &App) -> Option<Preparing> {
    Starts::preparing(cx)
}

/// Turns back from what is being prepared for the new chat the window shows, as its Cancel does.
pub fn give_up(cx: &mut App) {
    let starts = Starts::of(cx);
    starts.update(cx, |starts, cx| starts.give_up(cx));
}

/// Whether the worktree of the chat `chat` can be removed now, for its menu's Remove worktree: not
/// while a reply runs in it. None where the menu has no such item.
pub fn removable(chat: &str, cx: &App) -> Option<bool> {
    removal::removable(chat, cx)
}

/// Asks whether to remove the worktree of the chat `chat`.
pub fn ask_to_remove(chat: &SharedString, cx: &mut App) {
    removal::ask(chat, cx);
}

/// What the worktree of `chat` holds, for the question before it is deleted along with `others`:
/// none where no worktree goes with it. The task answers none when its computer cannot say.
pub fn held_by(chat: &str, others: &[SharedString], cx: &mut App) -> Option<Task<Option<Held>>> {
    removal::held_by(chat, others, cx)
}

/// Whether a worktree goes with `chat` as that is deleted along with `others`.
pub fn has_one(chat: &str, others: &[SharedString], cx: &App) -> bool {
    removal::goes_with(chat, others, cx).is_some()
}

/// Says that the user deletes `chat` here, having seen what its worktree holds (`seen`), before
/// `Workspace::delete_chats` takes it away. Its worktree then goes with it, unless another chat works
/// there or it came to hold work since, which the window tells. Without this only a worktree that
/// holds nothing goes, as one of a chat deleted on another device.
pub fn deleting(chat: &SharedString, seen: Option<Held>, cx: &mut App) {
    let lost = seen.filter(|held| held.lost().is_some());
    let starts = Starts::of(cx);
    starts.update(cx, |starts, _| starts.leaving.agree(chat, lost));
}

/// `chat` could not be deleted: what its user agreed to lose of its worktree stays theirs, also once
/// another device deletes it.
pub fn stays(chat: &SharedString, cx: &mut App) {
    let starts = Starts::of(cx);
    starts.update(cx, |starts, _| starts.leaving.stays(chat));
}
