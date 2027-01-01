//! Customize: how the window looks and what it does, which Settings has under Look and behavior. A part of the window is
//! drawn over chats nobody has (`samples`), in the window it belongs to or by itself, where a chat stands. Beside that,
//! where a chat has its side panel, are its templates and all one can choose of it (`bench.rs`, the page's desk.js), and
//! the parts are in the list of Settings. What is chosen is the look (`look::Arranged`) and nothing else, and Undo takes
//! any of it back.
//!
//! The frame says which part it is (`Frame::part`), and whether that shows (`frame::customized`).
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
mod room;
mod rows;
mod samples;
mod shots;
mod stage;
mod templates;
#[cfg(test)]
mod tests;

pub use bars::is_above;
pub use bench::{beside, left_on, opens_at, page};
pub use parts::{Named, entries, named_as, part};

use crate::{
    frame,
    kit::{El, ib},
};
use gpui_kit::App;

/// The button its reader can have in a bar of the window, which leads here and back.
pub fn brush(cx: &App) -> El {
    ib("paintbrush", "Customize")
        .key("customize")
        .class_if(frame::customized(cx).is_some(), "is-on")
        .press(|_, _, cx| frame::customize("", cx))
}

/// What is chosen goes to the app from now on where that keeps it.
pub fn begin(cx: &mut App) {
    alerting::follow(cx);
    alerting::read(cx);
}
