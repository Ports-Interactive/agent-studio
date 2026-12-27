//! What scrolls: an element whose sheet cuts what does not fit scrolls that by the wheel, the keys and
//! a thumb that lies over it and takes no room.
use super::El;
pub use crate::ui::ScrollsBy;
use crate::ui::{self, Mover, Scrolls};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, MouseButton,
    ParentElement as _, Pixels, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};

fn within(own: El, scrolls: Scrolls) -> El {
    let Scrolls {
        handle,
        focus,
        hears,
        bars,
        keys,
        ..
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

/// `own` scrolled sideways by `handle`, whichever way the wheel turns, with nothing that shows how far; what
/// hears the wheel, to be laid over all that keeps the pointer from what is beneath; and what moves it beside
/// that. What comes into view in it stands `clear` of its ends.
pub fn across(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    clear: Pixels,
    own: El,
    window: &mut Window,
    cx: &mut App,
) -> (El, AnyElement, Mover) {
    let by = ScrollsBy {
        handle: Some(handle.clone()),
        across: true,
        clear,
        ..ScrollsBy::default()
    };
    let scrolls = ui::scrolls(id.into(), [true, false], by, window, cx);
    (own.scrolls(&scrolls.handle), scrolls.hears, scrolls.mover)
}

/// `own` does `pressed` at a click of the middle button, by which nothing around it begins to scroll.
pub fn middle(own: El, pressed: impl Fn(&mut Window, &mut App) + 'static) -> El {
    own.on_mouse_down(MouseButton::Middle, |_, window, cx| {
        window.prevent_default();
        cx.stop_propagation();
    })
    .on_aux_click(move |event, window, cx| {
        if event.is_middle_click() {
            pressed(window, cx);
        }
    })
}

/// `own` scrolled sideways alone. Its bar comes with the pointer: one under every wide thing in sight would
/// be all one sees.
pub fn sideways(id: impl Into<ElementId>, own: El, window: &mut Window, cx: &mut App) -> El {
    sideways_with(id.into(), ScrollsBy::default(), own, window, cx)
}

/// The same by `handle`, which others read and move too.
pub fn sideways_by(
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
    sideways_with(id.into(), by, own, window, cx)
}

fn sideways_with(id: ElementId, by: ScrollsBy, own: El, window: &mut Window, cx: &mut App) -> El {
    let group = SharedString::from(format!("{id:?}/sideways"));
    let mut scrolls = ui::scrolls(id, [true, false], by, window, cx);
    let bars = std::mem::take(&mut scrolls.bars).into_iter().map(|bar| {
        let own = div().absolute().inset_0().invisible();
        let own = own.group_hover(group.clone(), |own| own.visible());
        own.child(bar).into_any_element()
    });
    scrolls.bars = bars.collect();
    within(own.group(group.clone()), scrolls)
}
