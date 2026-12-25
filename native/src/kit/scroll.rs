//! What scrolls: an element whose sheet cuts what does not fit scrolls that by the wheel, the keys and
//! a thumb that lies over it and takes no room.
use super::El;
use crate::ui::{self, Scrolls};
use gpui_kit::{App, ElementId, InteractiveElement as _, ScrollHandle, Window};

fn within(own: El, scrolls: Scrolls) -> El {
    let Scrolls {
        handle,
        focus,
        hears,
        bars,
        keys,
    } = scrolls;
    let own = own.scrolls(&handle).beneath(hears);
    let own = own.track_focus(&focus).on_key_down(keys);
    bars.into_iter().fold(own, El::still)
}

/// `own`, known by `id`, scrolled down.
pub fn scrolled(id: impl Into<ElementId>, own: El, window: &mut Window, cx: &mut App) -> El {
    let scrolls = ui::scrolls(id.into(), [false, true], None, window, cx);
    within(own, scrolls)
}

/// The same by `handle`, which others read and move too.
pub fn scrolled_by(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    own: El,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let scrolls = ui::scrolls(id.into(), [false, true], Some(handle), window, cx);
    within(own, scrolls)
}

/// `own` scrolled sideways alone.
pub fn sideways(id: impl Into<ElementId>, own: El, window: &mut Window, cx: &mut App) -> El {
    let scrolls = ui::scrolls(id.into(), [true, false], None, window, cx);
    within(own, scrolls)
}
