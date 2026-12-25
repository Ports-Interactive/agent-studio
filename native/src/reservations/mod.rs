//! Who holds the computer (docs/MIGRATION-2.0.md, ticket 16): reservations, turns, build slots and trains,
//! in a dialog, and what a chat waits for or runs, on its reply.
//!
//! The model holds how all of it stands (`cx.model().reservations`), as the app tells it. The sidebar
//! asks `marks` for each row, `messages` for what chats sent each other, and `button` for its foot.
//! A running reply ends with `pieces`, the first of which stands in place of the row of the call
//! `takes_row` names, and its heading says `live_label` in place of Responding.
mod active;
mod active_card;
mod drawn;
mod gauge;
pub mod history;
mod hold;
mod hold_card;
mod reply;
mod signs;
mod standing;
#[cfg(test)]
mod tests;
mod window;
pub mod words;

use crate::{
    look::HasLook,
    model::{HasModel, reservations},
    screens,
    ui::icon,
    workflows,
};
use gpui_kit::{AnyElement, App, ElementId, IntoElement, SharedString};
use signs::{Reading, Tool};
use words::Job;

pub use reply::{Live, LiveSign, live_label, pieces, takes_row};
pub use reservations::Message;
pub use standing::{Mark, MarkKind};
/// Opens the window of who holds the computer and what waits for it, as `/reservations` does.
pub use window::open;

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

/// The sign of `mark` at the end of its chat's row, as large and in the color the row has it. `id`
/// is the row's own: the sign moves on for as long as the row has one of its kind.
pub fn sign(id: impl Into<ElementId>, mark: &Mark, cx: &App) -> AnyElement {
    const SIDE: f32 = 14.;
    let look = cx.look();
    let id = ElementId::from((id.into(), "standing"));
    if let Some(tool) = Tool::of_mark(mark.kind) {
        return signs::work(id, tool, SIDE, look.accent_strong).into_any_element();
    }
    match mark.kind {
        MarkKind::Reserving if mark.measuring => {
            signs::gauge(id, Reading::Measuring, SIDE, look.accent_strong).into_any_element()
        }
        MarkKind::Reserving => {
            signs::gauge(id, Reading::Waiting, SIDE, look.warning).into_any_element()
        }
        MarkKind::Waiting => signs::hourglass(id, SIDE, look.warning).into_any_element(),
        _ => icon("flag", SIDE).color(look.text_muted).into_any_element(),
    }
}

/// The gauge while nothing is reserved, for native/pictures.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn still_gauge(id: &'static str, side: f32, color: gpui_kit::Hsla) -> AnyElement {
    signs::gauge(id, Reading::Still, side, color).into_any_element()
}

/// How many chats wait for the computer, a build slot or room.
pub fn waiting(cx: &App) -> usize {
    let now = cx.model().reservations.read(cx).now().clone();
    let slots = now.slots.iter().filter(|slot| !slot.granted);
    let slots = slots.map(|slot| slot.conversation_id.clone());
    let chats: std::collections::HashSet<_> = now.waiting.iter().cloned().chain(slots).collect();
    chats.len()
}

/// The messages between chats whose reader has not read them yet, the oldest first.
pub fn messages(cx: &App) -> Vec<Message> {
    cx.model().reservations.read(cx).now().messages.clone()
}

/// The cards a running reply of `chat` has while this computer is held as `now` says: what it waits
/// for, then what it has under way. For native/pictures, whose scenes have no replies.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn cards(
    name: &'static str,
    now: &reservations::Snapshot,
    chat: &str,
    cx: &App,
) -> Vec<AnyElement> {
    reply::cards(name, now, chat, cx)
}

/// The button at the sidebar's foot, in the color of what the computer is held for. It takes its
/// place in the row as the buttons beside it do: at most 34 pixels wide, and less where that is short.
pub fn button(cx: &mut App) -> Option<AnyElement> {
    let now = cx.model().reservations.read(cx).now().clone();
    let gauge = gauge::gauge_button("reservations-gauge", &now, cx);
    Some(gauge.into_any_element())
}

/// The button as it is while the computer stands as `now` has it, for native/pictures.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub fn gauge_of(id: impl Into<ElementId>, now: &reservations::Snapshot, cx: &App) -> AnyElement {
    gauge::gauge_button(id, now, cx).into_any_element()
}
