//! What every part of the window is made of, as the design's page has it
//! (docs/standards/native-window.md): elements by their tag and classes, which the window's sheets
//! (native/look) lay out and color, and the small controls all parts share (its kit.js). A part
//! writes no color, size or space of its own.
mod afloat;
mod dialog;
mod drawings;
mod field;
mod grip;
#[allow(clippy::all)]
mod icons;
mod kept;
mod marks;
mod menu;
mod name;
mod over;
mod pick;
#[allow(clippy::all)]
mod prints;
mod rich;
mod scroll;
mod slider;
#[cfg(test)]
mod tests;
mod words;

pub use afloat::afloat;
pub use agent_studio_markup::{
    Child, Computed, El, Hooks, Ink, Press, Title, around, el, el_of, standing, stands_as, svg,
};
pub use dialog::{Dialog, cancel, dialog, go, goes_on, holds_tab, open_dialog, shut_dialog, sure};
pub use drawings::{Sign, folder_icon, has_icon, icon, print, signed};
pub use field::{area, field, typed, typed_area};
pub use grip::{grip, grip_held};
pub use kept::{
    apart, fills, keeps, kept, kept_but_for, slides, slides_but_for, slides_in, sliding,
    sliding_but_for, tells_shown,
};
pub use marks::{
    Tab, Tone, css, danger, dot, error, figure, ib, ib_of, meter, nums, opt, soft, state_dot,
    switch, tabs, tabs_marked, tabs_within, tone,
};
pub use menu::{Item, MenuAt, close_menu, item, menu, menu_at, menu_here, open_menu};
pub use name::name;
pub use over::{copy, over, tell, tell_with};
pub use pick::{Choice, pick};
pub use rich::rich;
pub use scroll::{
    ScrollsBy, across, middle, scrolled, scrolled_by, scrolled_with, sideways, sideways_by,
};
pub use slider::{follows, slider};
pub use words::{dollars, many, minus, time, tokens};

use crate::{
    look::{HasLook, Mode},
    ui,
};
use gpui_kit::{App, Bounds, ElementId, Pixels};

/// The window's outermost element, whose attributes say how it is arranged: rules of the sheets go by
/// those.
pub fn page(cx: &App) -> El {
    let own = cx.own();
    el("div.as")
        .key("window")
        .class_if(own.is_pixels(), "px")
        .attr(
            "data-base",
            match cx.look().mode {
                Mode::Dark => "dark",
                Mode::Light => "light",
            },
        )
        .attr("data-game", if own.is_pixels() { "1" } else { "0" })
        .attr("data-lines", own.lines.word())
        .attr("data-frame", own.frame.word())
        .attr("data-density", own.density.word())
        .attr(
            "data-motion",
            if cx.reduce_motion() { "off" } else { "calm" },
        )
        .attr("data-side", own.side.at.word())
        .attr("data-fade", own.row.fade.word())
        .attr_if(own.row.dim, "data-dim")
        .attr_if(own.row.lit, "data-lit")
        .attr("data-panel", own.panel.at.word())
}

/// Whether the window is drawn in pixels.
pub fn in_pixels() -> bool {
    crate::look::vars::in_pixels()
}

/// Has every element answer as those of the window do: what shows under a resting pointer, what comes
/// into view as the keyboard reaches it, and what tests and pictures find by its name.
pub fn init(cx: &mut App) {
    fn lies(id: &ElementId, bounds: Bounds<Pixels>, focused: bool, cx: &mut App) {
        ui::measure(|| ui::name_of(id), bounds, cx);
        if focused {
            ui::measure(|| format!("focus on {}", ui::name_of(id)), bounds, cx);
        }
    }
    cx.set_global(Hooks {
        title: |title: Title, _, cx| ui::hint_view(title, cx),
        into_view: ui::has_the_keyboard,
        lies,
    });
    over::init(cx);
}
