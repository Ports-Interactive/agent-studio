//! Give visible popovers and horizontally scrollable content first refusal on
//! a navigation swipe. These intercept only the unclaimed touch *offer* on
//! the way out. Stopping its propagation leaves the GPUI pan recognizer active.
use super::*;

pub(crate) fn popover() -> Option<impl IntoElement> {
    guard(None)
}

pub(crate) fn horizontal(handle: &ScrollHandle) -> Option<impl IntoElement + use<>> {
    guard(Some(handle.clone()))
}

fn guard(scroll: Option<ScrollHandle>) -> Option<impl IntoElement> {
    cfg!(target_family = "wasm").then(|| {
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hit, w, _| {
                if !Studio::compact(w) {
                    return;
                }
                let keep = std::rc::Rc::new(move |at, w: &Window| {
                    scroll.as_ref().is_none_or(|scroll| {
                        hit.is_hovered_at(at, w)
                            && scrolls(scroll.max_offset().x, scroll.offset().x)
                    })
                });
                let touch = keep.clone();
                w.on_mouse_event(move |e: &TouchDragEvent, p, w, cx| {
                    if p == DispatchPhase::Bubble
                        && e.phase == TouchPhase::Started
                        && touch(e.start_position, w)
                    {
                        cx.stop_propagation();
                    }
                });
                // Catching an inertial scroll starts a new gesture directly
                // with a zero-distance scroll in place of a touch-drag offer.
                w.on_mouse_event(move |e: &ScrollEvent, p, w, cx| {
                    if p == DispatchPhase::Bubble && catches_fling(e) && keep(e.position, w) {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    })
}

pub(crate) fn catches_fling(e: &ScrollEvent) -> bool {
    e.source == ScrollSource::Touch
        && e.touch_phase == TouchPhase::Started
        && e.delta.pixel_delta(px(1.)) == Point::default()
}

fn scrolls(max: Pixels, x: Pixels) -> bool {
    max >= px(2.) && x < px(-1.)
}

#[cfg(test)]
mod tests {
    use super::{px, scrolls};
    #[test]
    fn rightward_pan_exhausts_inner_scroll_before_navigation() {
        assert!(scrolls(px(240.), px(-240.)));
        assert!(scrolls(px(200.), px(-1.1)));
        assert!(!scrolls(px(240.), px(-1.)));
        assert!(!scrolls(px(1.5), px(-1.5)));
        assert!(!scrolls(px(30.), px(0.)));
    }
}
