//! What every part of the window is made of, as the design's page has it
//! (docs/standards/native-window.md): elements by their tag and classes, which the window's sheets
//! (native/look) lay out and color, and the small controls all parts share (its kit.js). A part
//! writes no color, size or space of its own.
mod afloat;
mod asks;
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
    Child, Computed, El, Hooks, Ink, Press, Seen, Title, around, at_times, el, el_of, fitted,
    leave_rooms, rooms_changed, scaled, standing, stands_as, svg, watch_rooms,
};
pub use asks::{asks, told};
pub use dialog::{
    Dialog, Opens, cancel, dialog, go, goes_on, holds_tab, open_dialog, shut_dialog, sure,
};
pub use drawings::{Sign, folder_icon, has_icon, icon, print, signed};
pub use field::{area, field, renames, typed, typed_area};
pub use grip::{grip, grip_held};
pub use kept::{
    apart, fills, keeps, keeps_in, kept, kept_but_for, slides, slides_but_for, slides_in, sliding,
    sliding_but_for, tells_shown,
};
pub use marks::{
    Tab, Tone, css, danger, dot, error, figure, ib, ib_of, in_sight, meter, nums, opt, row, soft,
    state_dot, stepper, switch, tabs, tabs_marked, tabs_within,
};
pub use menu::{
    Item, MenuAt, close_menu, item, menu, menu_at, menu_here, open_menu, out_of_sight,
    with_keyboard,
};
pub use name::name;
pub use over::{copy, over, tell, tell_undo, tell_with};
pub use pick::{Choice, pick};
pub use rich::rich;
pub use scroll::{
    ScrollsBy, across, middle, scrolled, scrolled_by, scrolled_with, sideways, sideways_by,
};
pub use slider::{follows, slider};
pub use words::{dollars, many, minus, time, tokens};

use crate::{
    look::{Arranged, HasLook, Mode},
    ui,
};
use gpui_kit::{App, Bounds, ElementId, Pixels};

/// The window's outermost element, whose attributes say how it is arranged: rules of the sheets go by
/// those.
pub fn page(cx: &App) -> El {
    let own = cx.own();
    let calm = !cx.reduce_motion();
    page_of(&own, cx.look().mode, calm).key("window")
}

/// The outermost element of a window that is arranged as `own`, in the dark or in the light, where things move
/// by themselves or not.
pub fn page_of(own: &Arranged, mode: Mode, calm: bool) -> El {
    let page = el("div.as")
        .class_if(own.is_pixels(), "px")
        .attr(
            "data-base",
            match mode {
                Mode::Dark => "dark",
                Mode::Light => "light",
            },
        )
        .attr("data-game", if own.is_pixels() { "1" } else { "0" })
        .attr("data-lines", own.lines.word())
        .attr("data-frame", own.frame.word())
        .attr("data-density", own.density.word())
        .attr("data-motion", if calm { "calm" } else { "off" })
        .attr("data-side", own.side.at.word())
        .attr("data-panel", own.panel.at.word());
    let ways = own.row.way.attributes().into_iter();
    ways.fold(page, |page, (name, words)| page.attr(name, words))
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
    asks::init(cx);
}
