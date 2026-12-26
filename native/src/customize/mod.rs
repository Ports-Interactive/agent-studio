//! Customize: how the window looks and what it does, chosen beside the window, which goes on as always
//! meanwhile (the page's studio.js). A part of it is chosen on a small drawing of the window, or in the
//! window itself with the picker, and shows how it looks and what it does; the buttons of its bars can be
//! dragged, and Undo takes any of it back. What is chosen is the look (`look::Arranged`) and nothing else.
//!
//! The frame says whether it is open and on what (`Frame::edit`, `frame::customize`), the shell gives it its
//! place and lays `Over` over the window. A part of the window that can be picked is told by `part`, and a
//! bar whose buttons can be arranged is drawn by `bar`.
mod alerting;
mod bars;
mod choices;
mod colors;
mod draw;
mod keys;
mod letters;
mod looks;
mod map;
mod order;
mod over;
mod parts;
mod pictures;
mod studio;
#[cfg(test)]
mod tests;

pub use bars::{Bar, above, bar, is_above};
pub use looks::{Looks, copy_look, keep_look, paste};
pub use over::Over;
pub use parts::{note_fit, of, part};
pub use studio::Studio;

use crate::{
    frame::{Edit, Fit},
    look::{HasLook, arranged::SideKind},
    model::{HasModel, Place},
    sidebar,
};
use gpui_kit::App;

/// What is chosen goes to the app from now on where that keeps it.
pub fn begin(cx: &mut App) {
    alerting::follow(cx);
    alerting::read(cx);
}

/// The frame opened Customize, closed it or turned to something else in it: what the window draws of that
/// is drawn anew.
pub fn follow(cx: &mut App) {
    let frame = cx.model().frame.read(cx);
    let edit = frame
        .edit
        .as_ref()
        .filter(|edit| edit.look && edit.tab == "parts");
    let arranges = edit
        .filter(|_| !frame.picking)
        .and_then(|edit| Bar::of_part(&edit.part));
    let edits = frame.edit.is_some();
    let picking = frame.picking;
    let opens = edits && !parts::edits();
    if parts::turn(edits, arranges) {
        cx.refresh_windows();
    }
    if opens {
        alerting::read(cx);
    }
    if !picking {
        over::point_out(None, cx);
    }
}

/// Chooses the part `id` of the window to customize, and shows it where it is not in sight.
pub fn choose(id: &str, cx: &mut App) {
    let id = choices::part(id).id;
    let model = cx.model().clone();
    let fit = parts::fit();
    let nav = model.nav.read(cx);
    match id {
        "header" | "messages" | "composer" | "panel" if nav.chat().is_none() => {
            let behind = nav.behind().clone();
            let chat = match behind {
                Place::Chat(_) => Some(behind),
                _ => sidebar::active_chats(cx)
                    .into_iter()
                    .next()
                    .map(Place::Chat),
            };
            let chat = chat.unwrap_or(Place::NewChat);
            model.nav.update(cx, |nav, cx| nav.go(chat, cx));
        }
        "now" if *nav.place() != Place::Now => {
            model.nav.update(cx, |nav, cx| nav.go(Place::Now, cx));
        }
        _ => {}
    }
    let chat = model.nav.read(cx).chat().cloned();
    let hidden = cx.own().side.kind == SideKind::Hidden;
    model.frame.update(cx, |frame, cx| {
        let of_list = matches!(id, "sidebar" | "row" | "footer");
        if let Some(chat) = chat.filter(|_| id == "panel" && !fit.slim()) {
            frame.change_panel(&chat, |panel| (panel.open, panel.shut) = (true, false), cx);
        }
        if of_list && hidden {
            frame.drawer = true;
        }
        if fit.phone() {
            frame.deep = !of_list;
        }
        if fit.slim() {
            frame.sheet = id == "panel";
        }
        let beside = frame.edit.as_ref().is_some_and(|edit| edit.beside);
        frame.edit = Some(Edit {
            look: true,
            tab: "parts".into(),
            part: id.into(),
            beside,
        });
        frame.picking = false;
        cx.notify();
    });
    over::point_out(None, cx);
}

/// Closes Customize.
pub fn close(cx: &mut App) {
    let frame = cx.model().frame.clone();
    frame.update(cx, |frame, cx| {
        frame.edit = None;
        frame.picking = false;
        cx.notify();
    });
    crate::look::show_first(false, cx);
    over::point_out(None, cx);
}

/// Has a press choose a part of the window, or no longer.
fn pick(on: bool, cx: &mut App) {
    let frame = cx.model().frame.clone();
    frame.update(cx, |frame, cx| {
        frame.picking = on;
        cx.notify();
    });
    over::point_out(None, cx);
}

/// How large the window is, by which its parts show beside one another or over one another.
fn fit() -> Fit {
    parts::fit()
}
