//! The gauge at the sidebar's foot: always there, in the warning color while chats wait on this
//! computer and in the accent while one measures, it says on hover who holds the computer and what
//! waits, and opens the Reservations window.
use super::{
    signs::{self, Reading},
    standing::{is_busy, says},
    title,
};
use crate::{
    look::HasLook,
    model::reservations::{Phase, Snapshot},
    ui::{FootButton, Tones, foot_button, part},
};
use gpui_kit::{App, ElementId, IntoElement, transparent_black};

/// The gauge while the computer stands as `now` has it.
pub fn gauge_button(id: impl Into<ElementId>, now: &Snapshot, cx: &App) -> FootButton {
    let look = cx.look();
    let id = id.into();
    let busy = is_busy(now);
    let first = now.reservations.first();
    let measures = first.is_some_and(|first| first.phase == Phase::Open);
    let (tones, reading) = match (busy, measures) {
        (_, true) => {
            let hovered = [look.accent_soft_hover, look.accent_hover];
            let tones = Tones {
                rest: [look.accent_soft, look.accent_text],
                hovered,
                pressed: hovered,
            };
            (tones, Reading::Measuring)
        }
        (true, _) => {
            let tones = Tones {
                rest: [transparent_black(), look.warning],
                ..Tones::quiet(&look)
            };
            (tones, Reading::Still)
        }
        _ => (Tones::quiet(&look), Reading::Still),
    };
    let says = says(now, &|id| title(id, cx));
    let mark = part(&id, "mark");
    foot_button(id, says, move |color| {
        signs::gauge(mark, reading, 17., color).into_any_element()
    })
    .tones(tones)
    .on_click(|_, _, cx| super::open(cx))
}
