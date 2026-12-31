//! Who holds the computer: reservations, turns, build slots and trains,
//! in a dialog, and what a chat waits for or runs, on its reply.
//!
//! The model holds how all of it stands (`cx.model().reservations`), as the app tells it. The sidebar
//! asks `marks` for each row, `messages` for what chats sent each other, and `button` for its foot.
//! A running reply ends with `pieces`, the first of which stands in place of the row of the call
//! `takes_row` names, and its heading says `live_label` in place of Responding.
mod active;
pub mod history;
mod hold;
mod page;
mod record;
mod reply;
mod standing;
#[cfg(test)]
mod tests;
pub mod words;

use crate::{
    kit::{self, El},
    model::{HasModel, reservations},
    screens, workflows,
};
use gpui_kit::{App, SharedString};
use serde::de::IgnoredAny;
use words::Job;

pub use page::Kept;
pub use reply::{LiveSign, live_label, pieces};
pub use reservations::Message;
pub use standing::{Mark, MarkKind};

/// Shows who holds the computer and what waits for it, as `/reservations` does.
pub fn open(cx: &mut App) {
    crate::frame::go_usage("computer", cx);
}

/// The name of whoever goes by `id`: a chat, a repository's merge train, or the workflow or screen
/// whose command runs or waits here.
pub fn title(id: &str, cx: &App) -> SharedString {
    let chat = |id: &str| {
        let or = |title: SharedString, otherwise: &'static str| match title.is_empty() {
            true => otherwise.into(),
            false => title,
        };
        match words::job(id) {
            Some(Job::Workflow(owner)) => or(workflows::title(owner, cx), "A workflow"),
            Some(Job::Screen(owner)) => or(screens::title(owner, cx), "A screen"),
            None => {
                let row = cx.model().workspace.read(cx).row(id);
                or(
                    row.map(|row| row.title.clone()).unwrap_or_default(),
                    "Another chat",
                )
            }
        }
    };
    words::named(id, &chat)
}

/// Where these chats stand with this computer, what runs first: the runs of a comparison share one
/// row. It is read again as that changes.
pub fn marks(chats: &[&str], cx: &App) -> Vec<Mark> {
    let standing = cx.model().reservations.read(cx);
    if !chats.iter().any(|chat| standing.names(chat)) {
        return Vec::new();
    }
    standing::marks(standing.now(), chats, &|id| title(id, cx))
}

/// How many chats wait for the computer, a build slot or room.
pub fn waiting(cx: &App) -> usize {
    let now = cx.model().reservations.read(cx).now().clone();
    let slots = now.slots.iter().filter(|slot| !slot.granted);
    let slots = slots.map(|slot| slot.conversation_id.clone());
    let chats: std::collections::HashSet<_> = now.waiting.iter().cloned().chain(slots).collect();
    chats.len()
}

/// The button that has what the chat `chat` waits to build or run start at once, beside whatever runs:
/// none where it waits for something else, or for a measurement to end. Of several, the one that goes next.
pub fn run_it_now(chat: &str, key: impl Into<SharedString>, cx: &App) -> Option<El> {
    let now = cx.model().reservations.read(cx).now();
    let mut slots = now.slots.iter();
    let next = slots.find(|slot| slot.conversation_id == chat && !slot.granted)?;
    run_slot_now(next, key, cx)
}

/// The same for the one that waits in the place `slot`, and no other of its chat.
pub fn run_slot_now(
    slot: &reservations::Slot,
    key: impl Into<SharedString>,
    cx: &App,
) -> Option<El> {
    let now = cx.model().reservations.read(cx).now();
    let measured = now.reservations.iter();
    let mut measured = measured.filter(|own| own.phase == reservations::Phase::Open);
    let holds = |own: &reservations::Reservation| {
        let another = own.conversation_id != slot.conversation_id;
        another && own.scope == reservations::Scope::Computer
    };
    if slot.granted || slot.why == Some(reservations::Why::Computer) || measured.any(holds) {
        return None;
    }
    let id = Some(slot.id.clone()).filter(|id| !id.is_empty())?;
    let runs = move |_: &kit::Press, _: &mut gpui_kit::Window, cx: &mut App| {
        let asked = serde_json::json!({ "id": id });
        let asked = cx.model().client.call::<IgnoredAny>("pc_run_now", asked);
        cx.spawn(async move |cx| {
            if let Err(error) = asked.await {
                cx.update(|cx| kit::tell(error, cx));
            }
        })
        .detach();
    };
    Some(kit::soft("Run it now").key(key.into()).press(runs))
}

/// The messages between chats whose reader has not read them yet, the oldest first.
pub fn messages(cx: &App) -> Vec<Message> {
    cx.model().reservations.read(cx).now().messages.clone()
}
