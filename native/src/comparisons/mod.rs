//! One task by several runs (docs/COMPARISONS.md): choosing the runs, seeing them side by side, and
//! taking the changes of one. Each run is a chat of its own; there is no judge, the user reads the
//! runs and picks one at most.
//!
//! The composer calls `comparing`, `toggle`, `chips` and `notice` for a new chat, and `send_with` in
//! place of sending it. The chat's page puts `grid` in the chat's place, and leads back to it with
//! `open` where a run shows alone. The lists call `show` as one goes to a chat, and `deleted` once a
//! comparison's chats are gone.
mod chips;
mod dialog;
mod draft;
mod grid;
mod list;
mod names;
mod numbers;
mod send;
mod stack;
#[cfg(test)]
mod tests;

use crate::{
    client::Host,
    kit::El,
    model::{ChatSettings, HasModel, Image, Place},
};
use draft::Comparing;
use gpui_kit::{AnyView, App, AppContext as _, SharedString, Task, Window};
use grid::Grid;

/// The runs of the comparison the chat `chat` belongs to, side by side in the chat's place, or none
/// where the chat shows alone.
pub fn grid(chat: &str, _: &mut Window, cx: &mut App) -> Option<AnyView> {
    let comparing = Comparing::of(cx);
    let shown = Comparing::shown_for(chat, cx);
    let held = comparing.read(cx).grid.clone();
    let grid = match (shown, held) {
        (Some(id), Some((held, grid))) if held == id => Some((id, grid)),
        (Some(id), _) => Some((id.clone(), cx.new(|cx| Grid::new(id, cx)))),
        // Its runs are held whole only while it shows.
        (None, _) => None,
    };
    comparing.update(cx, |comparing, _| comparing.grid = grid.clone());
    grid.map(|(_, grid)| grid.into())
}

/// Shows the runs of the comparison `id` side by side again, from the one that shows alone.
pub fn open(id: &str, cx: &mut App) {
    let model = cx.model().clone();
    let settings = model.workspace.read(cx).settings();
    let mut comparisons = settings.comparisons.iter();
    let comparison = comparisons.find(|comparison| comparison.id == id);
    let Some(lead) = comparison.and_then(list::lead).cloned() else {
        return;
    };
    show(&lead, cx);
    model
        .nav
        .update(cx, |nav, cx| nav.go(Place::Chat(lead), cx));
}

/// Shows the comparison `chat` is the first run of whole, rather than that run by itself: whatever
/// goes to a chat calls it first, as a row of the sidebar and an alert do, since the window may show
/// that run already.
pub fn show(chat: &str, cx: &mut App) {
    Comparing::show(chat, cx);
}

/// The chat that stands for `chat` where chats are gone to: the first run's of the comparison it is
/// a run of, or itself. An alert about a run opens its comparison so, after `show`.
pub fn listed_by(chat: &SharedString, cx: &App) -> SharedString {
    let settings = cx.model().workspace.read(cx).settings();
    let lead = list::of(&settings.comparisons, chat).and_then(list::lead);
    lead.unwrap_or(chat).clone()
}

/// The chats on screen while the window shows `chat`: every run of its comparison where they stand in
/// its place, or itself. None of them needs an alert of its own.
pub fn on_screen_with(chat: &SharedString, cx: &App) -> Vec<SharedString> {
    let settings = cx.model().workspace.read(cx).settings();
    let whole = Comparing::shown_for(chat, cx).is_some();
    let comparison = list::of(&settings.comparisons, chat).filter(|_| whole);
    let runs = comparison.map(|comparison| {
        let runs = comparison.runs.iter();
        runs.map(|run| run.conversation_id.clone()).collect()
    });
    runs.unwrap_or_else(|| vec![chat.clone()])
}

/// Whether the run `chat` stands beside the others of its comparison now, rather than alone.
pub fn stands_beside(chat: &SharedString, cx: &App) -> bool {
    let shown = cx.model().nav.read(cx).chat();
    let runs = shown.map(|shown| on_screen_with(shown, cx));
    runs.is_some_and(|runs| runs.len() > 1 && runs.contains(chat))
}

/// What can be done with the comparison of the chat `chat` as a whole, for its head.
pub fn acts(chat: &str, cx: &App) -> Vec<El> {
    let settings = cx.model().workspace.read(cx).settings();
    let comparison = list::of(&settings.comparisons, chat);
    comparison
        .map(|comparison| Grid::acts(comparison, cx))
        .unwrap_or_default()
}

/// The runs over the message's text while a new chat compares.
pub fn chips(cx: &mut App) -> Option<El> {
    chips::chips(cx)
}

/// What the run `id` of the new chat being written goes with.
pub fn run(id: &str, cx: &App) -> Option<ChatSettings> {
    Comparing::run(id, cx)
}

pub fn change_run(id: &str, settings: ChatSettings, cx: &mut App) {
    Comparing::change_run(id, settings, cx);
}

/// Whether the new chat being written goes to several runs.
pub fn comparing(cx: &App) -> bool {
    Comparing::draft(cx).is_some()
}

/// Whether the runs of the new chat being written are being prepared. Until they are, its Compare
/// and its send button wait.
pub fn preparing(cx: &App) -> bool {
    Comparing::is_preparing(cx)
}

/// What the message box says of the new chat being written: its runs are being prepared, or why its
/// task did not go, which is an alert.
pub fn notice(cx: &App) -> Option<(SharedString, bool)> {
    if Comparing::is_preparing(cx) {
        return Some(("Prepares the runs…".into(), false));
    }
    Some((Comparing::trouble(cx)?, true))
}

/// Turns comparing on or off for the new chat being written.
pub fn toggle(cx: &mut App) {
    Comparing::toggle(cx);
}

/// Sends the task of a comparison.
pub fn send(text: SharedString, cx: &mut App) {
    send_with(text, Vec::new(), cx).detach();
}

/// Sends the task of a comparison with its images, which the image store holds. Answers whether its
/// runs began: the window then shows them, and what was written is no longer needed. Otherwise it
/// stays, and `notice` says why.
pub fn send_with(text: SharedString, images: Vec<Image>, cx: &mut App) -> Task<bool> {
    send::send(&text, images, cx)
}

/// Forgets the comparison the chat `lead` was the first run of, once the user deleted all of its
/// chats (`Workspace::delete_chats`), and has this computer remove the worktrees it made for it.
pub fn deleted(lead: &str, cx: &mut App) {
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let comparison = list::of(&workspace.settings().comparisons, lead).cloned();
    let Some(comparison) = comparison else { return };
    let made_here = comparison.location.as_ref().is_some_and(|location| {
        workspace.host_of_environment(&location.environment_id) == Host::Here
    });
    model.workspace.update(cx, |workspace, cx| {
        workspace.change_settings(|raw| list::forget(raw, &comparison.id), cx);
    });
    if comparison.isolation != "worktree" || comparison.removed.is_some() || !made_here {
        return;
    }
    let removed = dialog::remove(&comparison.id, cx);
    cx.spawn(async move |cx| {
        if let Err(error) = removed.await {
            let told = format!("The comparison's worktrees were kept: {error}");
            model.nav.update(cx, |nav, cx| nav.tell(told, cx));
        }
    })
    .detach();
}
