//! Customize: how the window looks and what it does. A part of it is drawn over chats nobody has (`samples`), in the
//! window it belongs to or by itself, with its templates and all one can choose of it beside that (`bench.rs`, the
//! page's desk.js). What is chosen is the look (`look::Arranged`) and nothing else, and Undo takes any of it back.
//!
//! The frame says whether it is open and on which part (`Frame::edit`, `frame::customize`), and the shell gives it the
//! window's whole room.
mod alerting;
mod bars;
mod bench;
mod camera;
mod choices;
mod colors;
mod column;
mod draw;
mod keys;
mod letters;
mod looks;
mod order;
mod parts;
mod pictures;
mod rows;
mod samples;
mod shots;
mod stage;
mod templates;
#[cfg(test)]
mod tests;

pub use bars::is_above;
pub use bench::Bench;
pub use looks::{Looks, copy_look, keep_look, paste};

use crate::model::HasModel;
use gpui_kit::App;

/// What is chosen goes to the app from now on where that keeps it.
pub fn begin(cx: &mut App) {
    alerting::follow(cx);
    alerting::read(cx);
}

/// Opens it on the part `id` of the window, or where it was left for none.
pub fn open(id: &str, cx: &mut App) {
    let part = match id {
        "" => bench::last_part(cx),
        id => parts::part(id).id,
    };
    let frame = cx.model().frame.clone();
    if frame.read(cx).edit.is_none() {
        // Settings and another window of the app may have changed it meanwhile.
        alerting::read(cx);
    }
    frame.update(cx, |frame, cx| {
        frame.edit = Some(part);
        cx.notify();
    });
}

pub fn close(cx: &mut App) {
    let frame = cx.model().frame.clone();
    frame.update(cx, |frame, cx| {
        frame.edit = None;
        cx.notify();
    });
}
