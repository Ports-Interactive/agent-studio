//! What scrolls: an element whose sheet cuts what does not fit scrolls that by the wheel, the keys and
//! a thumb that lies over it and takes no room.
use super::El;
use crate::ui::{self, Scrolls};
pub use crate::ui::ScrollsBy;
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
    scrolled_with(id, ScrollsBy::default(), own, window, cx)
}

/// The same with more that moves it.
pub fn scrolled_with(
    id: impl Into<ElementId>,
    by: ScrollsBy,
    own: El,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let scrolls = ui::scrolls(id.into(), [false, true], by, window, cx);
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
    let by = ScrollsBy {
        handle: Some(handle.clone()),
        ..ScrollsBy::default()
    };
    scrolled_with(id, by, own, window, cx)
}

/// `own` scrolled sideways alone.
pub fn sideways(id: impl Into<ElementId>, own: El, window: &mut Window, cx: &mut App) -> El {
    let by = ScrollsBy::default();
    let scrolls = ui::scrolls(id.into(), [true, false], by, window, cx);
    within(own, scrolls)
}
