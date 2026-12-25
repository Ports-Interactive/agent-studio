//! What a held turn's note reads.
use super::words::sentence;
use crate::{
    look::Tokens,
    ui::{TextStyles, icon, spoken},
};
use gpui_kit::{ParentElement, Styled, prelude::*, px};

/// What a held turn's note reads, with a sign before one whose work may have stalled.
pub fn turn_says(
    note: &str,
    stalled: bool,
    sign: f32,
    look: &Tokens,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let color = match stalled {
        true => look.warning,
        false => look.text_secondary,
    };
    let note = sentence(note);
    spoken("note", note.clone())
        .flex()
        .items_center()
        .gap(px(5.))
        .text_color(color)
        .when(stalled, |note| {
            note.weight(600.)
                .child(icon("triangle-alert", sign).color(color))
        })
        .child(note)
}
