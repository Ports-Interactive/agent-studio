//! What a chat was (docs/MIGRATION-2.0.md, ticket 16): rewinding and forking it, taking back the files a
//! reply edited, and importing chats of other apps.
mod acts;
mod forks;
mod import_dialog;
mod imports;
mod rewind_dialog;
mod rewinds;
#[cfg(test)]
mod tests;
mod undo_dialog;

use crate::model::HasModel;
use gpui_kit::{App, Context, SharedString};

pub use acts::is_held;

/// Whether the history of the chat `chat` changes now, or it is being copied: nothing else changes it
/// meanwhile.
pub fn is_busy(chat: &str, cx: &App) -> bool {
    acts::is_busy(chat, cx)
}

/// Whether the chat `chat` is being rewound, or that taken back: a message would go to what it no
/// longer is.
pub fn is_changing(chat: &str, cx: &App) -> bool {
    acts::is_changing(chat, cx)
}

/// Whether the last message of the chat `chat` is about to be answered again: what failed may be gone from it, and
/// its next reply is not there yet.
pub fn is_answering(chat: &str, cx: &App) -> bool {
    acts::is_answering(chat, cx)
}

/// Has nothing else go to the chat `chat` or change it from now on, until its last message was `answered` again.
pub fn answers(chat: &SharedString, cx: &mut App) {
    acts::answers(chat, cx);
}

pub fn answered(chat: &SharedString, cx: &mut App) {
    acts::answered(chat, cx);
}

/// Copies the chat `chat` into a new one, up to the reply `message`, or whole, and opens that unless
/// the user went on elsewhere.
pub fn fork(chat: &SharedString, message: Option<&SharedString>, cx: &mut App) {
    acts::fork(chat, message, cx);
}

/// Takes the chat back to before its message `message`, which returns to the composer, or asks which
/// one it is.
pub fn rewind(chat: &SharedString, message: Option<&SharedString>, cx: &mut App) {
    if !rewind_dialog::has_choices(chat, cx) {
        return tell("There are no messages to rewind.", cx);
    }
    if acts::is_held(chat, cx) {
        let why = "Wait for the response and queued messages to finish before rewinding.";
        return tell(why, cx);
    }
    // One that was pressed is the one to return to, and Undo rewind takes that back.
    match message {
        Some(message) => acts::told(acts::rewind(chat, message, cx), cx),
        None => rewind_dialog::open(chat, cx),
    }
}

/// Takes back the last rewind of the chat `chat`, which goes on from where it was.
pub fn undo_rewind(chat: &SharedString, cx: &mut App) {
    if acts::is_held(chat, cx) {
        return tell("Wait for the response to finish before rewinding.", cx);
    }
    acts::told(acts::undo_rewind(chat, cx), cx);
}

/// Asks to take back the files the reply of `run` edited, or the last one that edited any.
pub fn undo_files(chat: &SharedString, run: Option<&SharedString>, cx: &mut App) {
    if acts::is_held(chat, cx) {
        return tell("Open an idle conversation before Undo.", cx);
    }
    let run = run.cloned().or_else(|| undo_dialog::last_edits(chat, cx));
    open_undo(chat, run, false, cx);
}

/// Asks to take back the files every reply of the chat edited.
pub fn undo_all(chat: &SharedString, cx: &mut App) {
    if acts::is_held(chat, cx) {
        return tell("Open an idle conversation before Undo.", cx);
    }
    let run = undo_dialog::last_edits(chat, cx);
    open_undo(chat, run, true, cx);
}

fn open_undo(chat: &SharedString, run: Option<SharedString>, whole: bool, cx: &mut App) {
    match run {
        Some(run) => undo_dialog::open(chat, run, whole, cx),
        None => tell("There are no recorded file edits to undo.", cx),
    }
}

/// Opens the import of other apps' chats.
pub fn import(cx: &mut App) {
    import_dialog::open(cx);
}

fn tell(what: impl Into<SharedString>, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.tell(what, cx));
}

/// Closes the dialog `name`.
fn close(name: &str, cx: &mut App) {
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.close(name, cx));
}

/// Has the dialog `name`, which is about the chat the window shows, close as the window goes
/// elsewhere.
pub fn close_elsewhere<V: 'static>(name: &'static str, cx: &mut Context<V>) {
    let nav = cx.model().nav.clone();
    let place = nav.read(cx).place().clone();
    cx.observe(&nav, move |_, nav, cx| {
        if *nav.read(cx).place() != place {
            // Not while the window is changing what lies over it.
            cx.defer(move |cx| close(name, cx));
        }
    })
    .detach();
}
